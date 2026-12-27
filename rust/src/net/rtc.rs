//! Uma conexão direta com outra pessoa (WebRTC, pela str0m), rodando sozinha numa tarefa.
//! Serve para os recados da sala (canal de dados) e para as transmissões (vídeo e som).
use super::{relay, sdp, stun, turn::{Got, Turn}};
use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    pin::pin,
    sync::{Arc, Mutex, Weak, atomic::{AtomicU32, AtomicU64, Ordering::Relaxed}},
    task::Poll,
    time::{Duration, Instant},
};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc,
    bwe::{Bitrate, BweKind},
    change::{SdpAnswer, SdpOffer, SdpPendingOffer},
    channel::{ChannelConfig, ChannelId, Reliability},
    format::Codec as RtcCodec,
    media::{Direction, Frequency, KeyframeRequestKind, MediaKind, MediaTime, Mid, Pt},
    net::{Protocol, Receive},
    rtp::{RawPacket, rtcp::Rtcp},
};
use tokio::{io::ReadBuf, net::UdpSocket, sync::mpsc};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Codec { Hevc, H264 }

/// Quadro já codificado. É o mesmo para todos que assistem: ninguém copia nem codifica de novo.
pub struct VideoFrame { pub track: usize, pub codec: Codec, pub key: bool, pub at: Instant, pub ts90: u64, pub data: Arc<[u8]> }
/// 20 ms de som em Opus.
pub struct AudioFrame { pub at: Instant, pub ts48: u64, pub data: Arc<[u8]> }

pub enum Kind {
    DataOut { label: String },
    DataIn { offer: String },
    /// Uma das conexões por onde vem um arquivo grande (os blocos chegam em qualquer ordem).
    FileOut,
    /// Transmitindo: um vídeo por monitor e, se tiver som, um áudio. `max` = bits por segundo no total.
    MediaOut { videos: usize, audio: bool, hevc: bool, max: u64 },
    MediaIn { offer: String, hevc: bool },
    /// Para uma página deste mesmo PC (a fonte do OBS): H.264, endereços já dentro da oferta e nada de internet.
    Local { videos: usize, audio: bool },
}

pub enum Cmd {
    Answer(String),
    Candidate(String),
    Send(Vec<u8>),
    Video(Arc<VideoFrame>),
    Audio(Arc<AudioFrame>),
    /// Quem assiste perdeu o fio da imagem: pede um quadro completo do vídeo `n`.
    WantKey(usize),
    /// Abre a faixa do eco: sem reenvio, só para medir a fila da internet (dos dois lados, com o mesmo número).
    Echo,
    EchoSend(Vec<u8>),
    Close,
}

pub enum Ev {
    Sdp { offer: bool, sdp: String },
    Candidate(String),
    /// Conectou. Para quem transmite, com o codec que a outra pessoa aceitou.
    Connected { codec: Option<Codec> },
    Open,
    Data(Vec<u8>),
    Echo(Vec<u8>),
    /// Vídeo recebido: `intact` = nada se perdeu desde o quadro anterior.
    Video { track: usize, codec: Codec, key: bool, intact: bool, ts90: u64, at: Instant, data: Arc<[u8]> },
    Audio { ts48: u64, at: Instant, data: Arc<[u8]> },
    /// A outra pessoa precisa de um quadro completo do vídeo `n`.
    KeyWanted(usize),
    /// Quanto cabe na internet até essa pessoa (bits por segundo).
    Bitrate(u64),
    /// A internet dessa pessoa engasgou de repente: o vídeo dela para até a fila esvaziar (a velocidade nova vem em `Bitrate`).
    Stuck,
    Rtt(u32),
    Closed(&'static str),
}

pub type Sink = Arc<dyn Fn(Ev) + Send + Sync>;

#[derive(Clone)]
pub struct Handle(mpsc::UnboundedSender<Cmd>);
impl Handle {
    pub fn send(&self, cmd: Cmd) -> bool { self.0.send(cmd).is_ok() }
}

pub fn spawn(kind: Kind, sink: Sink) -> Handle {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let why = match Conn::start(kind, &sink).await {
            Ok(mut c) => { let why = c.run(rx, &sink).await; c.give_back(); why }
            Err(e) => { crate::log(&format!("[rtc] não começou: {e}")); "error" }
        };
        sink(Ev::Closed(why));
    });
    Handle(tx)
}

/// Uma transmissão minha indo para alguém: quem manda arquivo olha aqui para não atrapalhar a imagem.
#[derive(Default)]
pub struct Flow { /** quanto a internet deixa (bits por segundo) */ pub give: AtomicU64, /** bytes que já foram */ pub sent: AtomicU64, pub max: u64, /** quantas vezes a internet dela engasgou */ pub jams: AtomicU32 }
static FLOWS: Mutex<Vec<Weak<Flow>>> = Mutex::new(vec![]);
/// As transmissões ligadas agora.
pub fn flows() -> Vec<Arc<Flow>> { let mut l = FLOWS.lock().unwrap(); l.retain(|f| f.strong_count() > 0); l.iter().filter_map(Weak::upgrade).collect() }

/// Velocidade suposta até a primeira medida (que sai no primeiro segundo).
pub const START: u64 = 8_000_000;
const MTU: usize = 2000;
/// No mesmo PC não tem internet para medir.
const LOCAL: u64 = 400_000_000;
const BURST: Duration = Duration::from_micros(1500);
/// Sem conectar nesse tempo, desiste. Conectado e sem resposta por esse tempo, considera caído.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const LOST_TIMEOUT: Duration = Duration::from_secs(12);

/// Internet ruim de mentira para os testes: bits por segundo (0 = normal) e o tamanho da fila em ms. Vale para tudo que chega.
#[cfg(feature = "teste")]
pub static SLOW: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64) = (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(400));
#[cfg(feature = "teste")]
#[derive(Default)]
struct Slow { free: Option<Instant>, line: VecDeque<(Instant, usize, SocketAddr, Vec<u8>)> }
#[cfg(feature = "teste")]
impl Slow {
    /// `true` = o pacote ficou na fila (ou se perdeu, com ela cheia).
    fn hold(&mut self, i: usize, from: SocketAddr, data: &[u8]) -> bool {
        let (bps, max, now) = (SLOW.0.load(Relaxed), SLOW.1.load(Relaxed), Instant::now());
        if bps == 0 && self.line.is_empty() { return false; }
        // SP_FILA=1: a internet de mentira é uma só para tudo que chega neste app (vídeo e arquivo disputam a mesma fila).
        static ONE: Mutex<Option<Instant>> = Mutex::new(None);
        static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("SP_FILA").is_some());
        let mut one = ONE.lock().unwrap();
        if *ON { self.free = *one; }
        let end = self.free.unwrap_or(now).max(now) + Duration::from_secs_f64(data.len() as f64 * 8.0 / bps.max(1_000) as f64).min(Duration::from_secs(if bps == 0 { 0 } else { 9 }));
        if end - now < Duration::from_millis(max) { self.free = Some(end); self.line.push_back((end, i, from, data.to_vec())); *one = self.free; }
        true
    }
}

/// A fila da internet até quem assiste, pelos recibos que ele manda a cada 50 ms. A str0m só lembra dos últimos 1000 pacotes:
/// se a internet da pessoa despenca, a fila passa disso em décimos de segundo e a conta dela para (continuaria mandando demais
/// para sempre). Aqui dá para perceber a tempo, parar o vídeo até a fila esvaziar e recomeçar na velocidade que passa de fato.
#[derive(Default)]
struct Road { sent: VecDeque<(u16, Instant, u64)>, total: u64, got: VecDeque<(Instant, u64, u32, u32)>, base: Option<Duration>, late: Option<Instant>, jam: Option<Instant> }
enum Look { Same, /** engasgou; passando `n` bits por segundo */ Jam(Option<u64>), Clear }
impl Road {
    fn sent(&mut self, seq: u16, size: usize) {
        self.total += size as u64;
        self.sent.push_back((seq, Instant::now(), self.total));
        if self.sent.len() > 50_000 { self.sent.pop_front(); }
    }
    /// Recibo de `n` pacotes até o `seq`, dos quais `ok` chegaram.
    fn receipt(&mut self, seq: u16, n: u32, ok: u32) {
        let Some(i) = self.sent.front().map(|f| seq.wrapping_sub(f.0) as usize).filter(|i| *i < self.sent.len()) else { return };
        let (now, (_, at, bytes)) = (Instant::now(), self.sent[i]);
        self.sent.drain(..=i);
        self.base = Some(self.base.map_or(now - at, |b| b.min(now - at)));
        self.got.push_back((now, bytes, n, ok));
        while self.got.len() > 2 && now - self.got[1].0 > Duration::from_millis(300) { self.got.pop_front(); }
    }
    fn look(&mut self) -> Look {
        const fn ms(n: u64) -> Duration { Duration::from_millis(n) }
        let (Some(base), Some(&(last, got, ..)), Some(&(first, got0, ..))) = (self.base, self.got.back(), self.got.front()) else { return Look::Same };
        let now = Instant::now();
        let waiting = self.sent.front().map_or(Duration::ZERO, |s| now - s.1);   // idade do pacote mais velho sem recibo
        if let Some(t) = self.jam {
            let empty = waiting <= base + ms(120);
            // Nenhum recibo há tempos (os últimos pacotes se perderam): tenta de novo do zero.
            if !empty && now - last.max(t) < ms(1000) { return Look::Same; }
            if !empty { self.sent.clear(); }
            self.got.clear();
            (self.jam, self.late) = (None, None);
            return Look::Clear;
        }
        let (n, ok) = self.got.iter().skip(1).fold((0, 0), |s, g| (s.0 + g.2, s.1 + g.3));
        let rate = (last - first > ms(100)).then(|| ((got - got0) as f64 * 8.0 / (last - first).as_secs_f64() * ok as f64 / n.max(1) as f64) as u64);
        let flowing = now - last < ms(200);
        // Os recibos vêm atrasados (fila comprida no caminho), a maior parte dos pacotes se perde (fila curta) ou não vem mais nada.
        let bad = if flowing { waiting > base + ms(300) && rate.is_some_and(|r| (self.total - got) * 8 * 10 > r * 6) || n > 60 && ok * 10 < n * 6 } else { waiting > base + ms(800) };
        if !bad { self.late = None; return Look::Same; }
        if self.late.get_or_insert(now).elapsed() < ms(120) { return Look::Same; }
        self.jam = Some(now);
        Look::Jam(rate.filter(|_| flowing))
    }
}

struct Conn {
    rtc: Rtc,
    socks: Vec<(UdpSocket, SocketAddr)>,
    pending: Option<SdpPendingOffer>,
    early: Vec<Candidate>,            // candidatos que chegaram antes da resposta
    channel: Option<ChannelId>,
    out: VecDeque<Vec<u8>>,           // recados esperando o canal aceitar
    videos: Vec<(Mid, Option<Pt>)>,
    audio: Option<(Mid, Option<Pt>)>,
    sending: bool,
    local: bool,
    want: Vec<bool>,                  // vídeo n: só volta a mandar a partir de um quadro completo
    wait: VecDeque<Arc<VideoFrame>>,  // quadros esperando a vez de sair
    asked: Instant,                   // quando pedi o último quadro completo
    skipped: Option<Instant>,         // quando joguei a fila fora pela última vez
    est: u64,                         // quanto cabe na internet (bits por segundo)
    cap: u64,                         // teto do vídeo depois de perder pacotes: os reenvios também ocupam a internet
    road: Road,
    echo: Option<ChannelId>,
    flow: Option<Arc<Flow>>,
    max: u64,
    #[cfg(feature = "teste")]
    slow: Slow,
    resolved: mpsc::UnboundedSender<Candidate>,
    resolved_rx: Option<mpsc::UnboundedReceiver<Candidate>>,
    stun_id: [u8; 12],
    stun_seen: Vec<SocketAddr>,
    /// Endereço emprestado no servidor de ajuda, e por qual socket falo com ele.
    turn: Option<(usize, Turn)>,
}

/// Só nos testes: finge que a internet daqui não deixa ligar direto.
fn only_relay() -> bool { cfg!(feature = "teste") && std::env::var_os("SP_SO_RELE").is_some() }

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    crate::util::random(&mut b);
    b
}

/// Um socket por endereço deste PC (cabo, Wi-Fi, IPv6 público…).
async fn sockets() -> Vec<(UdpSocket, SocketAddr)> {
    let mut out: Vec<(UdpSocket, SocketAddr)> = vec![];
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        let ok = match i.ip() {
            IpAddr::V4(v) => !v.is_loopback() && !v.is_link_local() && !v.is_unspecified(),
            IpAddr::V6(v) => v.segments()[0] & 0xe000 == 0x2000,   // só endereços globais
        };
        if !ok || out.len() >= 8 || out.iter().any(|(_, a)| a.ip() == i.ip()) {
            continue;
        }
        if let Ok(s) = UdpSocket::bind((i.ip(), 0)).await {
            let r = socket2::SockRef::from(&s);
            let _ = r.set_recv_buffer_size(2 << 20);
            let _ = r.set_send_buffer_size(1 << 20);
            if let Ok(a) = s.local_addr() { out.push((s, a)); }
        }
    }
    out
}

impl Conn {
    async fn start(kind: Kind, sink: &Sink) -> Result<Self, String> {
        let socks = sockets().await;
        if socks.is_empty() { return Err("sem rede".into()); }
        let hevc = matches!(kind, Kind::MediaOut { hevc: true, .. } | Kind::MediaIn { hevc: true, .. });
        let local = matches!(kind, Kind::Local { .. });
        let media = local || matches!(kind, Kind::MediaOut { .. } | Kind::MediaIn { .. });
        let max = if let Kind::MediaOut { max, .. } = kind { max } else { 0 };
        let mut cfg = Rtc::builder().clear_codecs().set_stats_interval(Some(Duration::from_millis(500)));
        if !media { cfg = cfg.set_sctp_max_buffered_amount(1 << 20); }
        if media {
            cfg = cfg.enable_opus(true, false).enable_h265(hevc).enable_h264(true).set_reordering_size_video(200)
                .set_send_buffer_video(3000);
        }
        if max > 0 { cfg = cfg.enable_bwe(Some(Bitrate::bps(START))).set_bwe_smoothing(false).enable_raw_packets(true); }
        let mut rtc = cfg.build(Instant::now());
        if local || !only_relay() {
            for (_, a) in &socks { if let Ok(c) = Candidate::host(*a, "udp") { rtc.add_local_candidate(c); } }
        }
        if max > 0 { rtc.bwe().set_bitrate(Bitrate::bps(0), Bitrate::bps(max + max / 4)); }
        let (resolved, resolved_rx) = mpsc::unbounded_channel();
        let mut c = Conn {
            rtc, socks, pending: None, early: vec![], channel: None, out: VecDeque::new(), videos: vec![], audio: None,
            sending: max > 0 || local, local, want: vec![], wait: VecDeque::new(), asked: Instant::now(), skipped: None, est: if local { LOCAL } else { START }, cap: u64::MAX, road: Road::default(), echo: None, flow: None, max,
            #[cfg(feature = "teste")]
            slow: Slow::default(),
            resolved, resolved_rx: Some(resolved_rx), stun_id: random(), stun_seen: vec![], turn: None,
        };
        match kind {
            Kind::DataOut { label } => {
                let mut api = c.rtc.sdp_api();
                api.add_channel(label);
                let done = api_apply(api)?;
                c.offer(done, sink, false);
            }
            Kind::FileOut => {
                let mut api = c.rtc.sdp_api();
                api.add_channel_with_config(ChannelConfig { label: "f".into(), ordered: false, ..Default::default() });
                let done = api_apply(api)?;
                c.offer(done, sink, false);
            }
            Kind::MediaOut { videos, audio, .. } | Kind::Local { videos, audio } => {
                // Mesma "stream" para tudo: a versão em Electron espera o vídeo e o som juntos.
                let stream = "screenplay".to_string();
                let mut api = c.rtc.sdp_api();
                for i in 0..videos.max(1) {
                    c.videos.push((api.add_media(MediaKind::Video, Direction::SendOnly, Some(stream.clone()), Some(format!("tela{i}")), None), None));
                }
                if audio {
                    c.audio = Some((api.add_media(MediaKind::Audio, Direction::SendOnly, Some(stream), Some("som".into()), None), None));
                }
                if !local { api.add_channel("undefined".into()); }   // o PeerJS usa este canal para avisar que a ligação fechou
                let done = api_apply(api)?;
                c.want = vec![true; c.videos.len()];
                c.offer(done, sink, true);
            }
            Kind::DataIn { offer } | Kind::MediaIn { offer, .. } => {
                let offer = SdpOffer::from_sdp_string(&offer).map_err(|e| format!("oferta: {e}"))?;
                let answer = c.rtc.sdp_api().accept_offer(offer).map_err(|e| format!("oferta: {e}"))?;
                sink(Ev::Sdp { offer: false, sdp: sdp::tune(&answer.to_sdp_string(), false) });
            }
        }
        Ok(c)
    }

    fn offer(&mut self, (offer, pending): (SdpOffer, SdpPendingOffer), sink: &Sink, prefer: bool) {
        self.pending = Some(pending);
        sink(Ev::Sdp { offer: true, sdp: sdp::tune(&offer.to_sdp_string(), prefer) });
    }

    async fn run(&mut self, mut cmds: mpsc::UnboundedReceiver<Cmd>, sink: &Sink) -> &'static str {
        let born = Instant::now();
        let mut connected = false;
        let mut lost: Option<Instant> = None;
        let mut buf = vec![0u8; MTU];
        let mut resolved = self.resolved_rx.take().unwrap();
        let (stun_tx, mut stun_rx) = mpsc::unbounded_channel::<Vec<SocketAddr>>();
        if !self.local { tokio::spawn(async move {
            let mut all = vec![];
            for s in stun::SERVERS { if let Ok(l) = tokio::net::lookup_host(s).await { all.extend(l); } }
            let _ = stun_tx.send(all);
        }); }
        let (turn_tx, mut turn_rx) = mpsc::unbounded_channel();
        if !self.local { tokio::spawn(async move { if let Some(x) = relay::server().await { let _ = turn_tx.send(x); } }); }
        let mut stun_to: Vec<SocketAddr> = vec![];
        let mut stun_next: Option<Instant> = None;
        let mut stun_tries = 0;
        let mut closing = false;

        loop {
            if !self.out.is_empty() { self.flush(); }
            // Entrega tudo que a conexão tem para mandar ou contar.
            let wake = loop {
                match self.rtc.poll_output() {
                    Ok(Output::Timeout(t)) => break t,
                    Ok(Output::Transmit(t)) => {
                        if let Some((i, turn)) = self.turn.as_mut().filter(|(_, x)| x.addr == Some(t.source)) {
                            if let Some(m) = turn.wrap(t.destination, &t.contents, Instant::now()) { let _ = self.socks[*i].0.try_send_to(&m, turn.server); }
                            continue;
                        }
                        if let Some((s, _)) = self.socks.iter().find(|(_, a)| *a == t.source) {
                            let _ = s.try_send_to(&t.contents, t.destination);
                        }
                    }
                    Ok(Output::Event(e)) => {
                        if let Event::IceConnectionStateChange(s) = &e {
                            match s {
                                IceConnectionState::Disconnected => { lost.get_or_insert(Instant::now()); }
                                IceConnectionState::Connected | IceConnectionState::Completed => lost = None,
                                _ => {}
                            }
                        }
                        if matches!(e, Event::Connected) { connected = true; }
                        if matches!(e, Event::Closed) { closing = true; }
                        self.event(e, sink);
                    }
                    Err(e) => { crate::log(&format!("[rtc] {e}")); return "error"; }
                }
            };
            if !self.rtc.is_alive() || (closing && !connected) { return "closed"; }
            if self.sending { self.traffic(sink); }
            let now = Instant::now();
            if !connected && now - born > CONNECT_TIMEOUT { return "timeout"; }
            if lost.is_some_and(|t| now - t > LOST_TIMEOUT) { return "lost"; }
            if stun_next.is_some_and(|t| t <= now) {
                stun_tries += 1;
                stun_next = (stun_tries < 4 && self.stun_seen.is_empty()).then(|| now + Duration::from_millis(300 * stun_tries));
                let req = stun::request(&self.stun_id);
                for (s, a) in &self.socks {
                    for to in stun_to.iter().filter(|t| t.is_ipv4() == a.is_ipv4()) { let _ = s.try_send_to(&req, *to); }
                }
            }
            let mut until = wake.min(now + Duration::from_millis(500));
            if let Some((i, turn)) = &mut self.turn {
                while let Some(m) = turn.poll(now) { let _ = self.socks[*i].0.try_send_to(&m, turn.server); }
                if let Some(t) = turn.due() { until = until.min(t); }
            }
            if let Some(t) = stun_next { until = until.min(t); }
            #[cfg(feature = "teste")]
            if let Some((t, ..)) = self.slow.line.front() {
                if *t <= now {
                    let (_, i, from, data) = self.slow.line.pop_front().unwrap();
                    if let Ok(contents) = data.as_slice().try_into() {
                        let r = Receive { proto: Protocol::Udp, source: from, destination: self.socks[i].1, contents };
                        if self.rtc.handle_input(Input::Receive(now, r)).is_err() { return "error"; }
                    }
                    continue;
                }
                until = until.min(*t);
            }

            // O Windows só acorda o programa de 1 em 1 ms: o que está para sair nesse intervalo sai já, numa rajadinha
            // (senão seria um pacote por soneca, e a velocidade não passaria de uns 7 Mbps).
            let soon = until <= now + BURST;
            tokio::select! {
                biased;
                (i, n, from) = recv_any(&self.socks, &mut buf) => {
                    let data = &buf[..n];
                    #[cfg(feature = "teste")]
                    if self.slow.hold(i, from, data) { continue; }
                    if let Some(me) = stun::response(data, &self.stun_id) {
                        self.public_address(i, me, sink);
                    } else if self.turn.as_ref().is_some_and(|(k, t)| *k == i && t.server == from) {
                        if !self.lent(data, sink) { return "error"; }
                    } else if let Ok(contents) = data.try_into() {
                        let r = Receive { proto: Protocol::Udp, source: from, destination: self.socks[i].1, contents };
                        if let Err(e) = self.rtc.handle_input(Input::Receive(Instant::now(), r)) { crate::log(&format!("[rtc] {e}")); return "error"; }
                    }
                }
                cmd = cmds.recv() => {
                    if !self.command(cmd.unwrap_or(Cmd::Close), sink) { closing = true; connected = true; let _ = self.rtc.close(); }
                }
                Some(c) = resolved.recv() => self.rtc.add_remote_candidate(c),
                Some(l) = stun_rx.recv(), if !only_relay() => { stun_to = l; stun_next = Some(now); }
                Some((to, p)) = turn_rx.recv() => {
                    let i = self.way(to);
                    self.turn = Some((i, Turn::new(to, &p.user, &p.pass, now)));
                }
                _ = tokio::time::sleep_until(until.into()), if !soon => {
                    if let Err(e) = self.rtc.handle_input(Input::Timeout(Instant::now())) { crate::log(&format!("[rtc] {e}")); return "error"; }
                }
                _ = std::future::ready(()), if soon => {
                    if let Err(e) = self.rtc.handle_input(Input::Timeout(until.max(now))) { crate::log(&format!("[rtc] {e}")); return "error"; }
                }
            }
        }
    }

    /// Por qual socket se chega nesse servidor (quem decide é o Windows, pela rota).
    fn way(&self, to: SocketAddr) -> usize {
        let ip = std::net::UdpSocket::bind(("0.0.0.0", 0)).and_then(|s| { s.connect(to)?; s.local_addr() }).map(|a| a.ip()).ok();
        self.socks.iter().position(|(_, a)| Some(a.ip()) == ip).or_else(|| self.socks.iter().position(|(_, a)| a.is_ipv4() == to.is_ipv4())).unwrap_or(0)
    }
    /// Chegou alguma coisa do servidor de ajuda. `false` = a ligação quebrou.
    fn lent(&mut self, data: &[u8], sink: &Sink) -> bool {
        let Some((i, turn)) = &mut self.turn else { return true };
        match turn.input(data, Instant::now()) {
            Got::Nothing => {}
            Got::Ready(a) => if let Ok(c) = Candidate::relayed(a, self.socks[*i].1, "udp") {
                let text = c.to_sdp_string();
                self.rtc.add_local_candidate(c);
                sink(Ev::Candidate(text));
            },
            Got::Data(from, d) => if let (Some(me), Ok(contents)) = (turn.addr, d.try_into()) {
                let r = Receive { proto: Protocol::Udp, source: from, destination: me, contents };
                if let Err(e) = self.rtc.handle_input(Input::Receive(Instant::now(), r)) { crate::log(&format!("[rtc] {e}")); return false; }
            },
        }
        true
    }
    /// Devolve o endereço emprestado.
    fn give_back(&mut self) { if let Some((i, t)) = self.turn.take() { if let Some(m) = t.bye() { let _ = self.socks[i].0.try_send_to(&m, t.server); } } }

    fn public_address(&mut self, sock: usize, me: SocketAddr, sink: &Sink) {
        if self.stun_seen.contains(&me) || self.socks.iter().any(|(_, a)| *a == me) { return; }
        self.stun_seen.push(me);
        if let Ok(c) = Candidate::server_reflexive(me, self.socks[sock].1, "udp") {
            let text = c.to_sdp_string();
            self.rtc.add_local_candidate(c);
            sink(Ev::Candidate(text));
        }
    }

    /// `false` = fechar a conexão.
    fn command(&mut self, cmd: Cmd, sink: &Sink) -> bool {
        match cmd {
            Cmd::Answer(s) => {
                let Some(pending) = self.pending.take() else { return true };
                let ok = SdpAnswer::from_sdp_string(&s).map_err(|e| e.to_string())
                    .and_then(|a| self.rtc.sdp_api().accept_answer(pending, a).map_err(|e| e.to_string()));
                if let Err(e) = ok { crate::log(&format!("[rtc] resposta: {e}")); return false; }
                for c in std::mem::take(&mut self.early) { self.rtc.add_remote_candidate(c); }
            }
            Cmd::Candidate(s) => self.remote_candidate(&s),
            Cmd::Send(data) => { self.out.push_back(data); self.flush(); }
            Cmd::Echo => if self.echo.is_none() {
                self.echo = Some(self.rtc.direct_api().create_data_channel(ChannelConfig { label: "eco".into(), ordered: false, reliability: Reliability::MaxRetransmits { retransmits: 0 }, negotiated: Some(500), protocol: String::new() }));
            },
            Cmd::EchoSend(b) => if let Some(mut ch) = self.echo.and_then(|id| self.rtc.channel(id)) { let _ = ch.write(true, &b); },
            Cmd::Video(f) => self.video(f, sink),
            Cmd::Audio(f) => {
                if let Some((mid, Some(pt))) = self.audio {
                    if let Some(w) = self.rtc.writer(mid) {
                        let _ = w.write(pt, f.at, MediaTime::new(f.ts48, Frequency::FORTY_EIGHT_KHZ), f.data.clone());
                    }
                }
            }
            Cmd::WantKey(i) => {
                if let Some((mid, _)) = self.videos.get(i) {
                    if let Some(mut w) = self.rtc.writer(*mid) { let _ = w.request_keyframe(None, KeyframeRequestKind::Pli); }
                }
            }
            Cmd::Close => return false,
        }
        true
    }

    fn remote_candidate(&mut self, s: &str) {
        let s = s.trim().trim_start_matches("a=");
        let parts: Vec<&str> = s.split(' ').collect();
        if parts.len() < 8 || !parts[2].eq_ignore_ascii_case("udp") { return; }
        if parts[4].ends_with(".local") {
            // O Chromium esconde o endereço da rede local atrás de um nome ".local": pergunta para a rede quem é.
            let (tx, text, host) = (self.resolved.clone(), s.to_string(), parts[4].to_string());
            tokio::spawn(async move {
                let Ok(list) = tokio::net::lookup_host((host.as_str(), 9)).await else { return };
                for a in list { if let Ok(c) = Candidate::from_sdp_string(&text.replace(&host, &a.ip().to_string())) { let _ = tx.send(c); } }
            });
            return;
        }
        let Ok(c) = Candidate::from_sdp_string(s) else { return };
        if self.pending.is_some() { self.early.push(c); } else { self.rtc.add_remote_candidate(c); }
    }

    fn flush(&mut self) {
        let Some(id) = self.channel else { return };
        while let Some(m) = self.out.front() {
            let Some(mut ch) = self.rtc.channel(id) else { return };
            match ch.write(true, m) {
                Ok(true) => { self.out.pop_front(); }
                _ => return,
            }
        }
    }

    /// Quanto o vídeo pode gastar.
    fn room(&self) -> u64 { self.est.min(self.cap) }
    /// Joga fora o que não saiu e recomeça de um quadro completo.
    fn restart(&mut self, sink: &Sink) {
        self.wait.clear();
        self.want.fill(true);
        self.ask(sink);
    }
    fn ask(&mut self, sink: &Sink) {
        self.asked = Instant::now();
        for (i, w) in self.want.iter().enumerate() { if *w { sink(Ev::KeyWanted(i)); } }
    }

    fn traffic(&mut self, sink: &Sink) {
        if let Some(f) = &self.flow { f.give.store(self.room(), Relaxed); f.sent.store(self.road.total, Relaxed); }
        match self.road.look() {
            Look::Same => {}
            Look::Jam(rate) => {
                let to = rate.map_or(self.est / 2, |r| r * 4 / 5).clamp(300_000, self.est.max(300_000));
                crate::log(&format!("[rtc] a internet engasgou: {:.1} → {:.1} Mbps", self.est as f64 / 1e6, to as f64 / 1e6));
                self.est = to;
                if let Some(f) = &self.flow { f.jams.fetch_add(1, Relaxed); }
                self.rtc.bwe().reset(Bitrate::bps(to));
                self.wait.clear();
                sink(Ev::Stuck);
                sink(Ev::Bitrate(self.room()));
            }
            Look::Clear => self.restart(sink),
        }
        if self.road.jam.is_some() { return; }
        // O quadro completo que pedi não veio (o codificador podia estar ocupado): pede de novo.
        if self.asked.elapsed() > Duration::from_millis(500) && self.want.contains(&true) { self.ask(sink); }
        self.feed(sink);
    }

    /// Passa os quadros para a biblioteca aos poucos: lá dentro fica só o que sai nos próximos 30 ms. O que entra nela não tem
    /// volta, e com mais de 2 s de fila ela acelera por conta própria, o que entope de vez a internet de quem assiste.
    fn feed(&mut self, sink: &Sink) {
        if self.wait.is_empty() { return; }
        let mut inside: usize = {
            let mut api = self.rtc.direct_api();
            self.videos.iter().filter_map(|(m, _)| api.stream_tx_by_mid(*m, None)?.queue_info().map(|q| q.byte_size())).sum()
        };
        // Vai levar tempo demais para sair (a internet dela caiu): joga fora e recomeça, em vez de acumular atraso.
        let patience = if self.skipped.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { 1.0 } else { 0.5 };
        let bytes = inside + self.wait.iter().map(|f| f.data.len()).sum::<usize>();
        if bytes > 60_000 && !self.wait[0].key && bytes as f64 * 8.0 > self.room() as f64 * patience {
            self.skipped = Some(Instant::now());
            self.restart(sink);
            return;
        }
        while inside <= (self.est / 8 * 30 / 1000) as usize {
            let Some(f) = self.wait.pop_front() else { return };
            let Some(&(mid, Some(pt))) = self.videos.get(f.track) else { continue };
            let Some(w) = self.rtc.writer(mid) else { continue };
            inside += f.data.len();
            if let Err(e) = w.write(pt, f.at, MediaTime::new(f.ts90, Frequency::NINETY_KHZ), f.data.clone()) { crate::log(&format!("[rtc] {e}")); self.want[f.track] = true; }
        }
    }

    fn video(&mut self, f: Arc<VideoFrame>, sink: &Sink) {
        if !matches!(self.videos.get(f.track), Some((_, Some(_)))) || self.road.jam.is_some() { return; }
        if self.want[f.track] {
            if !f.key { return; }
            self.want[f.track] = false;
        }
        self.wait.push_back(f);
        self.feed(sink);
    }

    fn event(&mut self, e: Event, sink: &Sink) {
        match e {
            Event::Connected => {
                let mut codec = None;
                if self.sending {
                    let f = Arc::new(Flow { max: self.max, ..Default::default() });
                    FLOWS.lock().unwrap().push(Arc::downgrade(&f));
                    self.flow = Some(f);
                    for i in 0..self.videos.len() {
                        let (pt, c) = self.pick(self.videos[i].0);
                        self.videos[i].1 = pt;
                        codec = codec.or(c);
                    }
                    if let Some((mid, pt)) = &mut self.audio {
                        *pt = self.rtc.media(*mid).and_then(|m| m.remote_pts().first().copied());
                    }
                }
                sink(Ev::Connected { codec });
            }
            Event::MediaAdded(m) if !self.sending => {
                match m.kind {
                    MediaKind::Video => self.videos.push((m.mid, None)),
                    MediaKind::Audio => self.audio = Some((m.mid, None)),
                }
            }
            Event::MediaData(d) => match d.params.spec().codec {
                RtcCodec::Opus => sink(Ev::Audio { ts48: d.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer(), at: d.network_time, data: d.data }),
                c @ (RtcCodec::H264 | RtcCodec::H265) => {
                    let key = d.is_keyframe();
                    let Some(track) = self.videos.iter().position(|(m, _)| *m == d.mid) else { return };
                    let codec = if c == RtcCodec::H265 { Codec::Hevc } else { Codec::H264 };
                    sink(Ev::Video { track, codec, key, intact: d.contiguous, ts90: d.time.rebase(Frequency::NINETY_KHZ).numer(), at: d.network_time, data: d.data });
                }
                _ => {}
            },
            Event::KeyframeRequest(r) => {
                if let Some(i) = self.videos.iter().position(|(m, _)| *m == r.mid) { sink(Ev::KeyWanted(i)); }
            }
            Event::ChannelOpen(id, _) if self.echo == Some(id) || self.channel.is_some() => {}
            Event::ChannelOpen(id, _) => { self.channel = Some(id); sink(Ev::Open); self.flush(); }
            Event::ChannelData(d) if self.echo == Some(d.id) => sink(Ev::Echo(d.data)),
            Event::ChannelData(d) => sink(Ev::Data(d.data)),
            Event::ChannelBufferedAmountLow(_) => self.flush(),
            Event::ChannelClose(id) if self.channel == Some(id) => { let _ = self.rtc.close(); }
            Event::EgressBitrateEstimate(BweKind::Twcc { estimate, .. }) => { self.est = estimate.as_u64(); sink(Ev::Bitrate(self.room())); }
            Event::RawPacket(p) => match *p {
                RawPacket::RtpTx(h, b) => if let Some(s) = h.ext_vals.transport_cc { self.road.sent(s, b.len()); },
                RawPacket::RtcpRx(Rtcp::Twcc(t)) => self.road.receipt(t.base_seq.wrapping_add(t.status_count).wrapping_sub(1), t.status_count as u32, t.delta.len() as u32),
                _ => {}
            },
            Event::PeerStats(s) => {
                self.flush();
                if self.sending {
                    // Perdendo pacotes, baixa o teto; parou de perder, sobe aos poucos até não fazer mais diferença.
                    let (loss, before) = (s.egress_loss_fraction.unwrap_or(0.0) as f64, self.room());
                    if loss > 0.06 { self.cap = ((before as f64 * (1.0 - loss)) as u64).max(self.est / 2).max(300_000); }
                    else if loss < 0.02 && self.cap != u64::MAX { self.cap = if self.cap > self.est { u64::MAX } else { self.cap / 100 * 108 }; }
                    if self.room() != before { sink(Ev::Bitrate(self.room())); }
                }
                let rtt = s.selected_candidate_pair.and_then(|p| p.current_round_trip_time).or(s.rtt);
                if let Some(r) = rtt { sink(Ev::Rtt((r.as_secs_f64() * 1000.0).round().max(1.0) as u32)); }
            }
            _ => {}
        }
    }

    /// O codec combinado para mandar neste vídeo: o primeiro da lista da outra pessoa que eu também sei fazer.
    fn pick(&mut self, mid: Mid) -> (Option<Pt>, Option<Codec>) {
        let pts: Vec<Pt> = self.rtc.media(mid).map(|m| m.remote_pts().to_vec()).unwrap_or_default();
        let list = self.rtc.codec_config().params().to_vec();
        for want in [RtcCodec::H265, RtcCodec::H264] {
            for pt in &pts {
                let Some(p) = list.iter().find(|p| p.pt() == *pt && p.spec().codec == want) else { continue };
                if want == RtcCodec::H264 && p.spec().format.packetization_mode != Some(1) { continue; }
                return (Some(*pt), Some(if want == RtcCodec::H265 { Codec::Hevc } else { Codec::H264 }));
            }
        }
        (None, None)
    }
}

fn api_apply(api: str0m::change::SdpApi<'_>) -> Result<(SdpOffer, SdpPendingOffer), String> {
    api.apply().ok_or_else(|| "nada para oferecer".to_string())
}

/// Espera um pacote em qualquer um dos sockets.
async fn recv_any(socks: &[(UdpSocket, SocketAddr)], buf: &mut [u8]) -> (usize, usize, SocketAddr) {
    let mut turn = 0usize;
    let f = std::future::poll_fn(|cx| {
        for k in 0..socks.len() {
            let i = (k + turn) % socks.len();
            // O Windows devolve erro aqui quando um envio anterior bateu numa porta fechada: não é problema deste pacote.
            for _ in 0..32 {
                let mut rb = ReadBuf::new(buf);
                match socks[i].0.poll_recv_from(cx, &mut rb) {
                    Poll::Ready(Ok(from)) => { turn = i + 1; return Poll::Ready((i, rb.filled().len(), from)); }
                    Poll::Ready(Err(_)) => continue,
                    Poll::Pending => break,
                }
            }
        }
        Poll::Pending
    });
    pin!(f).await
}
