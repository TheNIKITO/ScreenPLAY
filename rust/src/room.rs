//! Uma sala de transmissão: entrar, cuidar da sala quando for a minha vez, transmitir e assistir.
//! Fala o mesmo protocolo da versão em Electron (2.1.0): amigos das duas versões se veem.
//! Tudo mora numa thread só (`Actor`): a tela, a rede e a placa mandam recados para ela, e ela responde com
//! retratos prontos (`Snap`). Nada aqui segura a tela.
use crate::{
    data::{self, Db},
    fb::{http, jwt::{self, Who}},
    media::{audio_in::mixer, audio_out::{AudioOut, Sound}, camera::{self, Camera}, capture::{self, Source}, decode, encode, present::Slot, video_in::{Frame, VideoIn}, video_out::{LayerId, Quality, VideoOut}},
    net::{peer::{Conn, Fail, Incoming, Peer, PeerEv}, rtc::{self, AudioFrame, Cmd, Codec, Ev as Net, Kind, VideoFrame}},
    obs,
    sfx::Sfx,
    util,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak, atomic::{AtomicU64, Ordering::Relaxed}, mpsc::{self, RecvTimeoutError, Sender}},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    Media::{timeBeginPeriod, timeEndPeriod},
    System::{Com::{COINIT_MULTITHREADED, CoInitializeEx}, Threading::*},
    UI::WindowsAndMessaging::IsWindow,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone { Info, Warn, Err }
#[derive(Clone)]
pub enum Ev {
    /// Mudou alguma coisa: o retrato inteiro da sala (a tela só desenha o último).
    Snap(Arc<Snap>),
    Toast(String, Tone),
    Sfx(Sfx),
    /// Reação subindo na tela. `target` = de quem é a transmissão (posso ser eu).
    React { target: String, emoji: String, who: String },
    /// Acabou: a tela sai da sala. Com texto = o motivo, para mostrar como erro.
    Over(Option<String>),
}
/// Chamado de qualquer thread.
pub type OnEv = Arc<dyn Fn(Ev) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Snap {
    pub gid: String, pub cid: String,
    /// `false` = ainda entrando.
    pub entered: bool,
    /// "Conectando…", "Conectado", "Reconectando à sala…"
    pub net: String, pub net_ok: bool,
    pub me: String, pub owner: String,
    /// Por ordem de chegada; inclui eu.
    pub people: Vec<Person>,
    /// O que estou assistindo, na ordem em que abri.
    pub watching: Vec<Watch>,
    pub mine: Option<Mine>,
    /// Hora (ms) em que entrei.
    pub since: i64,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Person { pub pid: String, pub uid: String, pub name: String, pub sharing: bool, pub seq: u64, pub audio: bool, pub cam: bool, /** só o áudio de um programa: a imagem é um cartão parado */ pub only: bool, pub screens: u32, pub order: u64, /** ms; `None` = sem ligação direta */ pub ping: Option<u32> }
#[derive(Clone)]
pub struct Watch {
    pub pid: String, pub seq: u64,
    /// Um por monitor; vazio = "Conectando…". A imagem de cada um chega quando `slot.get()` deixa de ser `None`.
    pub tiles: Vec<Tile>,
    pub audio: bool, pub volume: f32, pub muted: bool,
    /// Hora (ms) em que pedi para assistir.
    pub since: i64,
}
#[derive(Clone)]
pub struct Tile { pub label: String, pub slot: Arc<Slot> }
#[derive(Clone)]
pub struct Mine {
    pub seq: u64,
    /// Prévia de cada monitor (poucos quadros por segundo, imagem pequena).
    pub screens: Vec<Tile>,
    /// Quem está vendo de fato (pid).
    pub viewers: Vec<String>,
    /// "system" (PC sem Discord) | "app" (só a janela) | "mic" (o microfone, com a câmera) | "only" (só o áudio de um programa) | "none"
    pub audio: &'static str,
    /// É a minha câmera, não a tela.
    pub cam: bool,
    /// "HEVC" | "H.264" | "" (ninguém assistindo ainda)
    pub codec: &'static str, pub hardware: bool, pub quality: Quality, pub since: i64,
}
pub struct Share { pub sources: Vec<(Source, String)>, pub quality: Quality, pub audio: bool, /** a câmera já aberta e o microfone (vazio = sem). No lugar de `sources` e `audio`. */ pub camera: Option<(Arc<Camera>, String)> }

/// Soltar = sair da sala (sem esperar). Ao fechar o app, use `finish`: ele espera os últimos recados saírem.
pub struct Room { tx: Sender<In>, thread: Option<std::thread::JoinHandle<()>> }
impl Room {
    /// Entra na sala (ou cria, se não houver ninguém). Volta na hora; o resto chega por `on`.
    pub fn join(db: Arc<Db>, gid: &str, cid: &str, on: OnEv) -> Room {
        let (tx, rx) = mpsc::channel();
        let (t, gid, cid) = (tx.clone(), gid.to_string(), cid.to_string());
        let thread = std::thread::Builder::new().name("sala".into()).stack_size(1 << 20).spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            Actor::new(t, Door { db }, gid, cid, on).run(rx);
        }).ok();
        Room { tx, thread }
    }
    /// Sala de mentira, só nos testes das telas: quem responde aos pedidos é `f`.
    #[cfg(feature = "teste")]
    pub fn fake(mut f: impl FnMut(Do) + Send + 'static) -> Room {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || for i in rx { match i { In::Do(d) => f(d), In::Probe(t) => { let _ = t.send(json!({})); } _ => {} } });
        Room { tx, thread: None }
    }
    fn go(&self, d: Do) { let _ = self.tx.send(In::Do(d)); }
    pub fn watch(&self, pid: &str, muted: bool) { self.go(Do::Watch(pid.into(), muted)); }
    pub fn unwatch(&self, pid: &str) { self.go(Do::Unwatch(pid.into())); }
    pub fn sound(&self, pid: &str, volume: f32, muted: bool) { self.go(Do::Sound(pid.into(), volume, muted)); }
    /// Monitor escondido ou janela minimizada: não gasta a placa mostrando.
    pub fn visible(&self, pid: &str, tile: usize, on: bool) { self.go(Do::Visible(pid.into(), tile, on)); }
    pub fn share(&self, s: Share) { self.go(Do::Share(s)); }
    pub fn stop(&self) { self.go(Do::Stop); }
    pub fn react(&self, target: &str, emoji: &str) { self.go(Do::React(target.into(), emoji.into())); }
    /// Troquei o nick: conta para a sala.
    pub fn renamed(&self) { self.go(Do::Renamed); }
    /// Quem está no grupo, pelo que o app já sabe: quando eu cuido da sala, evita perguntar ao banco a cada um que entra.
    pub fn members(&self, uids: &[String]) { self.go(Do::Members(uids.to_vec())); }
    /// Sai e espera (no máximo `max`) os últimos recados saírem. Para usar ao fechar o app.
    pub fn finish(mut self, max: Duration) {
        self.go(Do::Leave);
        let (Some(t), end) = (self.thread.take(), Instant::now() + max) else { return };
        while !t.is_finished() && Instant::now() < end { std::thread::sleep(Duration::from_millis(5)); }
    }
    /// Números da sala (quadros, camadas, velocidade): para os testes e para procurar defeito.
    pub fn numbers(&self) -> Value {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.send(In::Probe(tx));
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
    }
}
impl Drop for Room { fn drop(&mut self) { self.go(Do::Leave); } }

// ---------------- recados ----------------
pub enum Do { Watch(String, bool), Unwatch(String), Sound(String, f32, bool), Visible(String, usize, bool), Share(Share), Stop, React(String, String), Renamed, Members(Vec<String>), Leave }
enum In {
    Do(Do),
    /// Meu endereço no servidor de encontro.
    Me(PeerEv),
    /// O endereço da sala, quando sou eu que cuido dela.
    Host(u64, PeerEv),
    /// Minha ligação com quem cuida da sala.
    Link(u64, Net),
    /// A ligação de um participante comigo (eu cuidando).
    Guest(u64, Net),
    /// Minha tela indo para alguém.
    Out(u64, Net),
    /// A tela de alguém vindo para mim (só os avisos: imagem e som vão direto).
    View(u64, Net),
    /// Minha credencial ficou pronta para a ligação `link` (`hello`: apresentação; senão, só troquei de nome).
    Token { link: u64, token: String, hello: bool },
    /// Conferi a credencial de um participante.
    Checked { guest: u64, who: Option<Who>, hello: Option<Value> },
    /// O banco diz se a sala está vazia.
    Empty(bool),
    /// Captura ou codificador com novidade.
    Note,
    Dirty,
    /// Uma fonte do OBS pede algo da minha câmera (`None`) ou da ligação `id` com um amigo.
    Obs(Option<u64>, obs::Ask),
    Probe(Sender<Value>),
}

const PREFIX: &str = "screenplay-v3-";
/// Sinal de vida a cada 5 s; quem fica 20 s calado saiu (PC travou, internet caiu).
const ALIVE: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(20);
/// Quem cuida da sala avisa no banco "ainda estamos aqui". Aviso mais velho que `FRESH` = sala vazia.
const BEAT: Duration = Duration::from_secs(120);
const FRESH_MS: i64 = 5 * 60 * 1000;
const REACTIONS: [&str; 5] = ["😂", "🔥", "👍", "😮", "❤️"];
/// A minha câmera para o OBS deste PC: não passa pela internet, então vai folgada.
const OBS_BITS: u32 = 20_000_000;
const OBS: LayerId = LayerId { codec: Codec::H264, low: false, local: true };
/// Som (160 kbps) com as sobras dos pacotes.
const SOUND_BITS: u64 = 200_000;
const fn ms(n: u64) -> Duration { Duration::from_millis(n) }

/// Bits por segundo de um monitor nesta qualidade (os mesmos da versão em Electron).
fn bitrate(q: Quality) -> u64 {
    match (q.h, q.fps) {
        (720, 30) => 6_000_000, (1080, 30) => 12_000_000, (1080, 60) => 20_000_000,
        _ => (20e6 * (q.w as f64 * q.h as f64 * q.fps as f64 / 124_416_000.0).powf(0.75)).clamp(3e6, 40e6) as u64,
    }
}
/// Dois monitores não dobram o upload: cada um leva um pouco menos que um sozinho.
fn per_screen(q: Quality, n: usize) -> u64 { let k = match n { 0 | 1 => 100, 2 => 75, _ => 60 }; bitrate(q) * k / 100 }

fn num(v: &Value) -> u64 { v.as_u64().or(v.as_f64().map(|f| f.max(0.0) as u64)).or(v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0) }
fn clean(name: &str) -> String { match data::one_line(name, 24) { n if n.is_empty() => "Anônimo".into(), n => n } }
fn truthy(v: &Value) -> bool { !matches!(v, Value::Null | Value::Bool(false)) && *v != json!(0) && *v != json!("") }
impl Person {
    /// `sharing`, `seq`… do recado de alguém. O nome e a conta nunca vêm daqui: vêm da credencial conferida.
    fn state(&mut self, v: &Value) {
        (self.sharing, self.seq, self.audio, self.cam, self.only) = (truthy(&v["sharing"]), num(&v["seq"]), truthy(&v["audio"]), truthy(&v["cam"]), truthy(&v["only"]));
        self.screens = num(&v["screens"]).clamp(1, 8) as u32;
    }
    fn read(v: &Value) -> Option<Person> {
        let mut p = Person { pid: v["id"].as_str()?.into(), uid: v["uid"].as_str().unwrap_or("").into(), name: clean(v["name"].as_str().unwrap_or("")), order: num(&v["order"]), ..Default::default() };
        p.state(v);
        Some(p)
    }
    fn json(&self) -> Value { json!({ "id": self.pid, "name": self.name, "uid": self.uid, "sharing": self.sharing, "seq": self.seq, "audio": self.audio, "cam": self.cam, "only": self.only, "screens": self.screens, "order": self.order }) }
}

/// O que a sala precisa da conta. Nos testes pode ser de mentira: SP_CONTA=<uid>.<nome> (nada fala com o Firebase).
#[derive(Clone)]
struct Door { db: Arc<Db> }
fn test_env(k: &str) -> Option<String> { if cfg!(feature = "teste") { std::env::var(k).ok() } else { None } }
/// O que teria ido para a lista do grupo (só nos testes).
pub static PUBLISHED: Mutex<Vec<String>> = Mutex::new(vec![]);
impl Door {
    fn fake() -> Option<(String, String)> { test_env("SP_CONTA").and_then(|v| v.split_once('.').map(|(a, b)| (a.into(), b.into()))) }
    fn me(&self) -> (String, String) { Self::fake().unwrap_or_else(|| self.db.me().map(|m| (m.uid, m.nick)).unwrap_or_default()) }
    async fn token(&self) -> String {
        if let Some((uid, name)) = Self::fake() { return test_env("SP_CREDENCIAL").unwrap_or_else(|| format!("mock.{uid}.{}", http::encode(&name))); }
        for t in 0..3 {
            if t > 0 { tokio::time::sleep(ms(700)).await; }
            if let Ok(t) = self.db.auth.token().await { return t; }
        }
        String::new()
    }
    async fn member(&self, gid: &str, uid: &str) -> bool {
        if Self::fake().is_some() { return test_env("SP_GRUPO").is_none_or(|g| g.split(',').any(|x| x == uid)); }
        self.db.is_member(gid, uid).await
    }
    async fn publish(&self, gid: &str, cid: &str, people: Vec<data::Person>) {
        if Self::fake().is_some() { PUBLISHED.lock().unwrap().push(people.iter().map(|p| format!("{}{}", p.name, if p.live { "*" } else { "" })).collect::<Vec<_>>().join(",")); return; }
        if let Err(e) = self.db.set_room(gid, cid, &people).await { crate::log(&format!("[sala] lista: {e}")); }
    }
    /// `None` = não consegui saber.
    async fn empty(&self, gid: &str, cid: &str) -> Option<bool> {
        if Self::fake().is_some() { return test_env("SP_VAZIA").map(|v| v == "1"); }
        let d = self.db.store.get(&format!("groups/{gid}/rooms/{cid}")).await.ok()?;
        Some(d.is_none_or(|d| d.data.get("people").list().is_empty() || util::now_ms() - d.data.get("at").ms() > FRESH_MS))
    }
}

// ---------------- PC no passo certo ----------------
/// Relógio do Windows de 1 em 1 ms enquanto há vídeo passando.
struct Tick;
impl Tick {
    fn new() -> Tick {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| unsafe {
            // Com o app minimizado (jogando), o Windows 11 ignoraria o relógio fino e seguraria o processador.
            let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, StateMask: 0 };
            let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s as *const _ as _, size_of_val(&s) as u32);
        });
        unsafe { timeBeginPeriod(1); }
        Tick
    }
}
impl Drop for Tick { fn drop(&mut self) { unsafe { timeEndPeriod(1); } } }
/// Transmitindo: prioridade um pouco acima do normal, para um jogo pesado não travar a transmissão.
struct Boost(#[allow(dead_code)] Tick);
impl Boost { fn new() -> Boost { unsafe { let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS); } Boost(Tick::new()) } }
impl Drop for Boost { fn drop(&mut self) { unsafe { let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS); } } }
/// Fechar captura e vídeo espera as threads deles: faz isso longe daqui.
fn trash<T: Send + 'static>(x: T) { let _ = std::thread::Builder::new().name("fechando".into()).stack_size(256 << 10).spawn(move || drop(x)); }

// ---------------- minha transmissão ----------------
#[derive(Clone, Copy, Default)]
struct Lane { now: Option<LayerId>, next: Option<LayerId> }
struct Seat { id: u64, conn: Conn, lanes: Vec<Lane> }
/// Distribui cada quadro codificado para quem está naquela camada. Roda na thread do codificador, sem passar pela sala.
#[derive(Default)]
struct Fan { seats: Mutex<Vec<Seat>>, /** posição na chamada → número da captura */ place: Mutex<Vec<usize>>, /** bytes que saíram na camada normal de cada formato */ heavy: [AtomicU64; 2], /** a minha câmera para o OBS */ obs: OnceLock<obs::Live> }
impl Fan {
    fn video(&self, l: LayerId, f: Arc<VideoFrame>) {
        if !l.low && !l.local { self.heavy[l.codec as usize].fetch_add(f.data.len() as u64, Relaxed); }
        let Some(i) = self.place.lock().unwrap().iter().position(|t| *t == f.track) else { return };
        let mine = if i == f.track { f } else { Arc::new(VideoFrame { track: i, codec: f.codec, key: f.key, at: f.at, ts90: f.ts90, data: f.data.clone() }) };
        if l.local { if let Some(o) = self.obs.get() { o.0.video(&mine, true); } return; }
        for s in self.seats.lock().unwrap().iter_mut() {
            let Some(lane) = s.lanes.get_mut(i) else { continue };
            if lane.next == Some(l) && mine.key { lane.now = lane.next.take(); }   // só troca de camada num quadro completo
            if lane.now == Some(l) { s.conn.cmd(Cmd::Video(mine.clone())); }
        }
    }
    fn audio(&self, f: Arc<AudioFrame>) { for s in self.seats.lock().unwrap().iter() { s.conn.cmd(Cmd::Audio(f.clone())); } }
    fn leave(&self, id: u64) { self.seats.lock().unwrap().retain(|s| s.id != id); }
    fn to(&self, id: u64, l: LayerId) { if let Some(s) = self.seats.lock().unwrap().iter_mut().find(|s| s.id == id) { for x in &mut s.lanes { x.next = (x.now != Some(l)).then_some(l); } } }
}
struct Track { id: usize, source: Source, /** segura a câmera ligada */ cam: Option<Arc<Camera>>, label: String, video: VideoOut, slot: Arc<Slot>, restarts: u32, missing: u32 }
impl Track { fn there(&self) -> bool { match self.source { Source::Camera(_) => self.cam.as_ref().is_some_and(|c| c.on()), Source::Sound(_) => !self.video.gone(), Source::Screen(h) => capture::screens().iter().any(|s| s.handle == h), Source::Window(h) => unsafe { IsWindow(Some(HWND(h as _))).as_bool() } } } }
/// Alguém recebendo a minha tela.
struct Out { id: u64, conn: Conn, codec: Option<Codec>, est: u64, since: Option<Instant>, low: bool, turn: Option<Instant>, /** a internet dela acabou de engasgar */ stuck: bool, /** quantas vezes já caiu para a camada lenta */ falls: u32, tries: u32, rtt: u32 }
struct Starting { tracks: Vec<Track>, fan: Arc<Fan>, quality: Quality, audio: bool, /** qual microfone, com a câmera (vazio = sem) */ mic: Option<String>, until: Instant, boost: Boost }
struct Sharing {
    since: i64, quality: Quality, tracks: Vec<Track>, fan: Arc<Fan>,
    audio: Option<AudioOut>, mode: &'static str,
    wanted: Vec<String>, watchers: Vec<String>, calls: HashMap<String, Out>, retry: Vec<(Instant, String, u32)>,
    news: Vec<String>, news_at: Option<Instant>,
    check: Instant, planned: Instant, keys: HashMap<(usize, LayerId), Instant>, slow: u32, told: bool,
    /// Bits por segundo que a camada normal de cada formato está gastando de fato (e a conta anterior).
    heavy: [u64; 2], heavy_at: (Instant, [u64; 2]),
    _boost: Boost,
}

// ---------------- o que eu assisto ----------------
/// O som de uma transmissão. Sem som (mudo) nem chega a ser aberto.
struct Tap { s: Mutex<(Option<u32>, f32, bool)> }
impl Tap {
    fn new(volume: f32, muted: bool) -> Arc<Tap> { Arc::new(Tap { s: Mutex::new((None, Self::level(volume), muted)) }) }
    /// Cópia de teste não faz barulho.
    fn level(v: f32) -> f32 { if test_env("SP_MUDO").is_some() { 0.0 } else { v } }
    fn push(&self, ts48: u64, at: Instant, data: &[u8]) {
        let mut s = self.s.lock().unwrap();
        if s.2 { return; }
        if s.0.is_none() { s.0 = mixer().add(s.1); }
        if let Some(id) = s.0 { mixer().push(id, ts48, at, data); }
    }
    fn set(&self, volume: f32, muted: bool) {
        let mut s = self.s.lock().unwrap();
        (s.1, s.2) = (Self::level(volume), muted);
        match s.0 { Some(id) if muted => { mixer().remove(id); s.0 = None; } Some(id) => mixer().volume(id, s.1), None => {} }
    }
}
impl Drop for Tap { fn drop(&mut self) { if let Some(id) = self.s.lock().unwrap().0 { mixer().remove(id); } } }
struct InCall { id: u64, seq: u64, conn: Conn, videos: Arc<Vec<VideoIn>>, tiles: Vec<Tile>, tap: Arc<Tap>, _obs: Option<obs::Live>, _tick: Tick }
struct View { pid: String, seq: u64, asked: Instant, since: i64, volume: f32, muted: bool, /** esta transmissão está no OBS, que só abre H.264 */ plain: bool, call: Option<InCall> }

// ---------------- cuidando da sala ----------------
struct Guest { conn: Conn, pid: String, ok: bool, seen: Instant }
struct Host { id: u64, peer: Peer, open: bool, guests: HashMap<u64, Guest>, roster: HashMap<String, Person>, order: u64, rebuild: Option<Instant>, shout: Option<Instant>, publish: Option<Instant>, beat: Instant, sweep: Instant }
/// `Local`: eu mesmo cuido da sala, então falo comigo direto, sem dar a volta pela internet.
enum Link { Local, Far { conn: Conn, id: u64, seen: Instant, alive: Instant } }
enum Step { Peer, Link { conn: Conn, id: u64, until: Instant }, Host, Rest(Instant) }
/// Entrando (`turn: None`) ou trocando de dono (`turn`: quantos estão na minha frente para assumir).
struct Flow { until: Instant, turn: Option<usize>, attempt: usize, step: Step }

struct Actor {
    tx: Sender<In>, on: OnEv, door: Door, gid: String, cid: String, room: String,
    me: String, peer: Peer, peer_up: bool, ids: u64,
    flow: Option<Flow>, link: Option<Link>, host: Option<Host>, empty: Option<bool>,
    entered: bool, since: i64, net: (&'static str, bool),
    view: Vec<Person>, ready: bool, owner: String, lost: String, again: bool, known: Vec<String>,
    seq: u64, starting: Option<Starting>, mine: Option<Sharing>, views: Vec<View>, no_hevc: bool, view_check: Instant,
    rtt: HashMap<String, (u32, Instant)>, pings: Vec<(String, u32)>, pings_at: Instant,
    reacted: Option<Instant>, dirty: bool, emitted: Instant, over: bool,
    publishing: Arc<tokio::sync::Mutex<()>>,
}

impl Actor {
    fn new(tx: Sender<In>, door: Door, gid: String, cid: String, on: OnEv) -> Actor {
        let room = format!("{PREFIX}{cid}");
        let me = format!("{room}-{}", util::code(8));
        let t = tx.clone();
        let peer = Peer::open(me.clone(), Arc::new(move |e| { let _ = t.send(In::Me(e)); }));
        let now = Instant::now();
        let long_ago = now.checked_sub(Duration::from_secs(5)).unwrap_or(now);
        let (uid, name) = door.me();
        // Enquanto conecto, já descubro o que este PC abre e se a sala está vazia.
        std::thread::spawn(|| { decode::hevc_ok(); encode::hevc_ok(); });
        let (t, d, g, c) = (tx.clone(), door.clone(), gid.clone(), cid.clone());
        crate::rt().spawn(async move { if let Some(e) = d.empty(&g, &c).await { let _ = t.send(In::Empty(e)); } });
        Actor {
            tx, on, door, gid, cid, room, peer, peer_up: false, ids: 0,
            flow: Some(Flow { until: now + Duration::from_secs(60), turn: None, attempt: 0, step: Step::Peer }), link: None, host: None, empty: None,
            entered: false, since: 0, net: ("Conectando…", false),
            view: vec![Person { pid: me.clone(), uid, name: clean(&name), screens: 1, ..Default::default() }], me, ready: false, owner: String::new(), lost: String::new(), again: false, known: vec![],
            seq: 0, starting: None, mine: None, views: vec![], no_hevc: false, view_check: now,
            rtt: HashMap::new(), pings: vec![], pings_at: now, reacted: None, dirty: true, emitted: long_ago, over: false, publishing: Arc::default(),
        }
    }

    fn run(mut self, rx: mpsc::Receiver<In>) {
        while !self.over {
            let wait = self.next().saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) { Ok(m) => self.input(m), Err(RecvTimeoutError::Timeout) => {} Err(RecvTimeoutError::Disconnected) => break }
            for _ in 0..64 { if self.over { return; } match rx.try_recv() { Ok(m) => self.input(m), Err(_) => break } }
            if !self.over { self.tick(); }
        }
    }
    /// Quando preciso acordar de novo, mesmo sem recado.
    fn next(&self) -> Instant {
        let mut t = Instant::now() + ALIVE;
        let mut at = |x: Instant| t = t.min(x);
        if self.dirty { at(self.emitted + ms(100)); }
        if let Some(f) = &self.flow { match &f.step { Step::Peer | Step::Host => at(f.until), Step::Link { until, .. } => at(*until), Step::Rest(u) => at(*u) } }
        if let Some(Link::Far { alive, .. }) = &self.link { at(*alive); }
        if let Some(h) = &self.host { at(h.sweep); at(h.beat); for x in [h.shout, h.publish].into_iter().flatten() { at(x); } }
        if let Some(s) = &self.starting { at(s.until); }
        if let Some(m) = &self.mine { at(m.check); if let Some(x) = m.news_at { at(x); } for r in &m.retry { at(r.0); } }
        for v in &self.views { if v.call.is_none() { at(v.asked + Duration::from_secs(15)); } else { at(self.view_check); } }
        t
    }
    fn input(&mut self, m: In) {
        match m {
            In::Do(d) => self.command(d),
            In::Me(e) => self.my_peer(e),
            In::Host(id, e) => if self.host.as_ref().is_some_and(|h| h.id == id) { self.host_peer(e) },
            In::Link(id, e) => self.link_event(id, e),
            In::Guest(id, e) => self.guest_event(id, e),
            In::Out(id, e) => self.out_event(id, e),
            In::View(id, e) => self.view_event(id, e),
            In::Token { link, token, hello } => self.present(link, token, hello),
            In::Checked { guest, who, hello } => self.checked(guest, who, hello),
            In::Empty(e) => {
                self.empty = Some(e);
                // Estava esperando alguém responder numa sala que está vazia: assumo já (se tiver gente, o endereço está ocupado).
                if e && self.host.is_none() && matches!(&self.flow, Some(Flow { turn: None, step: Step::Link { .. }, .. })) { self.step_failed(true); }
            }
            In::Note => { self.started(); self.check_share(); self.dirty = true; }
            In::Dirty => self.dirty = true,
            In::Obs(id, a) => self.obs_ask(id, a),
            In::Probe(tx) => { let _ = tx.send(self.numbers()); }
        }
    }
    fn command(&mut self, d: Do) {
        match d {
            Do::Watch(p, muted) => self.watch(&p, muted),
            Do::Unwatch(p) => self.unwatch(&p),
            Do::Sound(p, volume, muted) => if let Some(v) = self.views.iter_mut().find(|v| v.pid == p) {
                (v.volume, v.muted) = (volume.clamp(0.0, 1.0), muted);
                if let Some(c) = &v.call { c.tap.set(v.volume, muted); }
                self.dirty = true;
            },
            Do::Visible(p, i, on) => if let Some(x) = self.views.iter().find(|v| v.pid == p).and_then(|v| v.call.as_ref()).and_then(|c| c.videos.get(i)) { x.visible(on); },
            Do::Share(s) => self.share(s),
            Do::Stop => { if let Some(s) = self.starting.take() { trash(s); } self.stop_share(false); }
            Do::React(target, emoji) => {
                if !REACTIONS.contains(&emoji.as_str()) || self.reacted.is_some_and(|t| t.elapsed() < ms(250)) { return; }
                self.reacted = Some(Instant::now());
                self.say(Ev::React { target: target.clone(), emoji: emoji.clone(), who: self.name_of(&self.me) });
                self.send(json!({ "t": "cast", "msg": { "t": "react", "target": target, "emoji": emoji } }));
            }
            Do::Renamed => match &self.link {
                Some(Link::Local) => {
                    let name = clean(&self.door.me().1);
                    if let Some(p) = self.host.as_mut().and_then(|h| h.roster.get_mut(&self.me)) { p.name = name; }
                    self.broadcast();
                }
                Some(Link::Far { id, .. }) => self.ask_token(*id, false),
                None => {}
            },
            Do::Members(l) => self.known = l,
            Do::Leave => self.leave(None, false),
        }
    }
    fn tick(&mut self) {
        let now = Instant::now();
        // Entrando ou trocando de dono.
        match self.flow.as_ref().map(|f| (&f.step, f.until, f.turn)) {
            Some((Step::Link { until, .. }, ..)) if now >= *until => self.step_failed(false),
            Some((Step::Rest(until), end, turn)) if now >= *until => { if now >= end { self.give_up(); } else { self.link_start(if turn.is_some() { 4 } else { 8 }); } }
            Some((Step::Peer, end, _)) if now >= end => self.give_up(),
            _ => {}
        }
        if self.over { return; }
        // Sinal de vida.
        let mut silent = false;
        if let Some(Link::Far { conn, seen, alive, .. }) = &mut self.link {
            if now >= *alive {
                *alive = now + ALIVE;
                if seen.elapsed() > SILENCE { conn.close(); silent = true; } else { conn.json(&json!({ "t": "alive" })); }
            }
        }
        if silent { self.link_lost(); }   // quem cuidava da sala sumiu sem avisar
        self.host_tick(now);
        self.started();
        self.share_tick(now);
        self.views_tick(now);
        if self.dirty && self.emitted.elapsed() >= ms(100) {
            (self.dirty, self.emitted) = (false, now);
            let s = self.snap();
            self.say(Ev::Snap(Arc::new(s)));
        }
    }

    // ---------------- miudezas ----------------
    fn id(&mut self) -> u64 { self.ids += 1; self.ids }
    fn say(&self, e: Ev) { (self.on)(e); }
    fn toast(&self, t: impl Into<String>, tone: Tone) { self.say(Ev::Toast(t.into(), tone)); }
    fn status(&mut self, text: &'static str, ok: bool) { if self.net != (text, ok) { self.net = (text, ok); self.dirty = true; } }
    fn person(&self, pid: &str) -> Option<&Person> { self.view.iter().find(|p| p.pid == pid) }
    fn name_of(&self, pid: &str) -> String { self.person(pid).map_or("Alguém".into(), |p| p.name.clone()) }
    fn ping(&mut self, pid: &str, v: u32) { self.rtt.insert(pid.into(), (v, Instant::now())); if self.pings_at.elapsed() > Duration::from_secs(2) { self.pings_at = Instant::now(); if self.fresh_pings() != self.pings { self.dirty = true; } } }
    fn fresh_pings(&self) -> Vec<(String, u32)> { self.view.iter().filter(|p| p.pid != self.me).filter_map(|p| self.rtt.get(&p.pid).filter(|r| r.1.elapsed() < ms(5000)).map(|r| (p.pid.clone(), r.0))).collect() }
    fn snap(&mut self) -> Snap {
        self.pings = self.fresh_pings();
        let mut people = self.view.clone();
        people.sort_by_key(|p| p.order);
        for p in &mut people { p.ping = self.pings.iter().find(|x| x.0 == p.pid).map(|x| x.1); }
        let watching = self.views.iter().map(|v| Watch {
            pid: v.pid.clone(), seq: v.seq, tiles: v.call.as_ref().map(|c| c.tiles.clone()).unwrap_or_default(), audio: self.person(&v.pid).is_some_and(|p| p.audio), volume: v.volume, muted: v.muted, since: v.since,
        }).collect();
        let mine = self.mine.as_ref().map(|m| Mine {
            seq: self.seq, screens: m.tracks.iter().map(|t| Tile { label: t.label.clone(), slot: t.slot.clone() }).collect(), viewers: m.watchers.clone(), audio: m.mode, cam: m.tracks.iter().any(|t| t.cam.is_some()),
            codec: if m.calls.values().any(|c| c.codec == Some(Codec::Hevc)) { "HEVC" } else if m.calls.values().any(|c| c.codec == Some(Codec::H264)) { "H.264" } else { "" },
            hardware: m.tracks.iter().all(|t| t.video.hardware() != Some(false)), quality: m.quality, since: m.since,
        });
        Snap { gid: self.gid.clone(), cid: self.cid.clone(), entered: self.entered, net: self.net.0.into(), net_ok: self.net.1, me: self.me.clone(), owner: self.owner.clone(), people, watching, mine, since: self.since }
    }
    fn numbers(&self) -> Value {
        let layer = |l: Option<LayerId>| l.map(|l| format!("{:?}{}", l.codec, if l.low { " lenta" } else if l.local { " obs" } else { "" }));
        json!({
            "eu": self.me, "dono": self.owner, "cuido": self.host.as_ref().is_some_and(|h| h.open), "convidados": self.host.as_ref().map(|h| h.guests.len()), "publicado": *PUBLISHED.lock().unwrap(),
            "saindo": self.mine.as_ref().map(|m| json!({
                "telas": m.tracks.iter().map(|t| json!({ "nome": t.label, "tamanho": t.video.size(), "voltas": t.video.frames(), "placa": t.video.hardware(), "previa": t.slot.get().map(|s| s.size), "recomecos": t.restarts })).collect::<Vec<_>>(),
                "para": m.calls.iter().map(|(p, c)| json!({ "quem": self.name_of(p), "codec": c.codec.map(|c| format!("{c:?}")), "mbps": c.est as f64 / 1e6, "lenta": c.low, "rtt": c.rtt, "tentativas": c.tries,
                    "camadas": m.fan.seats.lock().unwrap().iter().find(|s| s.id == c.id).map(|s| s.lanes.iter().map(|l| layer(l.now)).collect::<Vec<_>>()) })).collect::<Vec<_>>(),
            })),
            "obs": obs::numbers(),
            "vendo": self.views.iter().map(|v| json!({ "quem": self.name_of(&v.pid), "seq": v.seq, "som": v.call.as_ref().and_then(|c| c.tap.s.lock().unwrap().0).map(|i| { let s = mixer().stats(i); json!({ "pacotes": s.packets, "perdidos": s.lost, "falhas": s.gaps, "folga_ms": s.buffer_ms, "pico": s.peak }) }),
                "telas": v.call.as_ref().map(|c| c.videos.iter().zip(&c.tiles).map(|(x, t)| { let s = x.stats(); json!({ "nome": t.label, "mostrados": s.shown, "abertos": s.decoded, "atrasados": s.late, "completos_pedidos": s.keys_asked, "tamanho": s.size, "hevc": s.hevc, "mbytes": s.bytes as f64 / 1e6, "folga_ms": s.delay_ms }) }).collect::<Vec<_>>()) })).collect::<Vec<_>>(),
        })
    }

    // ---------------- entrar e sair ----------------
    fn my_peer(&mut self, e: PeerEv) {
        match e {
            PeerEv::Open => {
                self.peer_up = true;
                if matches!(&self.flow, Some(Flow { step: Step::Peer, .. })) {
                    if let Some(f) = &mut self.flow { f.until = Instant::now() + Duration::from_secs(40); }
                    if self.empty == Some(true) { self.host_start(); } else { self.link_start(8); }
                } else {   // voltei para o servidor de encontro
                    if self.link.is_some() { self.status("Conectado", true); }
                    self.sync_calls();
                }
            }
            PeerEv::Disconnected => { self.peer_up = false; self.status("Reconectando ao servidor…", false); }
            PeerEv::Failed(f) => {
                let t = if f == Fail::Taken { "Esse código já está em uso. Tente de novo." } else { "Não consegui falar com o servidor de salas. Confira sua internet e tente de novo." };
                self.leave(Some(t.into()), true);
            }
            PeerEv::Missing(id) => if id == self.room && matches!(&self.flow, Some(Flow { step: Step::Link { .. }, .. })) { self.step_failed(true); },
            PeerEv::Incoming(i) => if i.media { self.incoming(i) } else { self.peer.refuse(&i.conn) },
        }
    }
    fn link_start(&mut self, secs: u64) {
        let (id, tx) = (self.id(), self.tx.clone());
        let conn = self.peer.connect(&self.room, Arc::new(move |e| { let _ = tx.send(In::Link(id, e)); }));
        if let Some(f) = &mut self.flow { f.step = Step::Link { conn, id, until: Instant::now() + Duration::from_secs(secs) }; }
    }
    /// Não deu para entrar na sala que existe (`missing`: ela nem está no servidor).
    fn step_failed(&mut self, missing: bool) {
        let Some(f) = &mut self.flow else { return };
        if let Step::Link { conn, .. } = &f.step { conn.close(); }
        let mine = match f.turn { None => missing, Some(t) => f.attempt >= t };
        // Sala vazia, ou chegou a minha vez de assumir: passo a cuidar dela. (Se outra pessoa assumiu junto, entro na dela.)
        if mine && self.host.is_none() { self.host_start(); } else { self.rest(1000); }
    }
    fn rest(&mut self, wait: u64) { if let Some(f) = &mut self.flow { f.attempt += 1; f.step = Step::Rest(Instant::now() + ms(if f.turn.is_some() { 1500 } else { wait })); } }
    fn give_up(&mut self) {
        let t = if self.flow.as_ref().is_some_and(|f| f.turn.is_some()) { "A sala caiu e não deu para reconectar." } else {
            "Não consegui me conectar com quem está na sala. Se acontecer sempre com a mesma pessoa, vocês dois podem usar Configurações → Transmissão → Testar conexão." };
        self.leave(Some(t.into()), !self.entered);
    }
    fn link_event(&mut self, id: u64, e: Net) {
        // Ainda conectando?
        if let Some(Flow { step: Step::Link { id: cur, conn, .. }, .. }) = &self.flow {
            if *cur == id {
                match e { Net::Open => { let now = Instant::now(); let l = Link::Far { conn: conn.clone(), id, seen: now, alive: now + ALIVE }; self.attach(l); } Net::Closed(_) => self.step_failed(false), _ => {} }
                return;
            }
        }
        let Some(Link::Far { id: cur, seen, .. }) = &mut self.link else { return };
        if *cur != id { return; }
        match e {
            Net::Data(b) => { *seen = Instant::now(); if let Ok(v) = serde_json::from_slice::<Value>(&b) { self.from_room(&v); } }
            Net::Rtt(r) => { let o = self.owner.clone(); if !o.is_empty() { self.ping(&o, r); } }
            Net::Closed(why) => { crate::log(&format!("[sala] a ligação com a sala fechou: {why}")); self.link_lost(); }
            _ => {}
        }
    }
    fn attach(&mut self, l: Link) {
        self.flow = None;
        self.again = true;
        if !self.entered { (self.entered, self.since) = (true, util::now_ms()); self.say(Ev::Sfx(Sfx::Join)); }
        self.status("Conectado", true);
        self.dirty = true;
        let far = if let Link::Far { id, .. } = &l { Some(*id) } else { None };
        self.link = Some(l);
        match far {
            // Leva a credencial da conta: quem cuida da sala confere e usa o nick que está nela.
            Some(id) => self.ask_token(id, true),
            None => {
                let mut me = self.state();
                let most = self.view.iter().map(|p| p.order).max().unwrap_or(0);
                let Some(h) = &mut self.host else { return };
                h.order = h.order.max(most);
                if me.order == 0 { h.order += 1; me.order = h.order; }
                h.roster.insert(me.pid.clone(), me);
                self.broadcast();
            }
        }
    }
    fn ask_token(&self, link: u64, hello: bool) {
        let (tx, door) = (self.tx.clone(), self.door.clone());
        crate::rt().spawn(async move { let token = door.token().await; let _ = tx.send(In::Token { link, token, hello }); });
    }
    fn present(&mut self, link: u64, token: String, hello: bool) {
        let me = self.state();
        let Some(Link::Far { conn, id, .. }) = &self.link else { return };
        if *id != link { return; }
        let mut v = me.json();
        v.as_object_mut().unwrap().retain(|k, _| ["sharing", "seq", "audio", "cam", "only", "screens"].contains(&k.as_str()));
        (v["t"], v["token"]) = (if hello { "hello" } else { "state" }.into(), token.into());
        if hello { v["name"] = me.name.clone().into(); if me.order > 0 { v["order"] = me.order.into(); } }
        conn.json(&v);
    }
    /// Como eu apareço na lista agora.
    fn state(&self) -> Person {
        let (uid, name) = self.door.me();
        let m = self.mine.as_ref();
        Person { pid: self.me.clone(), uid, name: clean(&name), sharing: m.is_some(), seq: self.seq, audio: m.is_some_and(|m| m.audio.is_some()), cam: m.is_some_and(|m| m.tracks.iter().any(|t| t.cam.is_some())), only: m.is_some_and(|m| m.mode == "only"), screens: m.map_or(1, |m| m.tracks.len().max(1) as u32), order: self.person(&self.me).map_or(0, |p| p.order), ping: None }
    }
    /// Recado para quem cuida da sala (que pode ser eu).
    fn send(&mut self, v: Value) -> bool {
        match &self.link { Some(Link::Local) => { let me = self.me.clone(); self.heard(&me, &v); true } Some(Link::Far { conn, .. }) => conn.json(&v), None => false }
    }
    fn send_state(&mut self) {
        let p = self.state();
        self.send(json!({ "t": "state", "sharing": p.sharing, "seq": p.seq, "audio": p.audio, "cam": p.cam, "only": p.only, "screens": p.screens }));
    }
    fn relay(&mut self, to: &str, msg: Value) -> bool { self.send(json!({ "t": "relay", "to": to, "msg": msg })) }
    fn from_room(&mut self, v: &Value) {
        match v["t"].as_str().unwrap_or("") {
            "roster" => if let Some(l) = v["list"].as_array() { let l = l.iter().filter_map(Person::read).collect(); self.roster(l, v["owner"].as_str().unwrap_or(""), truthy(&v["merge"])); },
            "relayed" => if let Some(from) = v["from"].as_str() { self.relayed(from, &v["msg"]); },
            "denied" => self.leave(Some("Não consegui confirmar sua conta. Saia da conta e entre de novo.".into()), false),
            _ => {}
        }
    }

    /// Caiu a ligação com a sala: o dono saiu (ou a internet piscou). Alguém assume.
    fn link_lost(&mut self) {
        self.link = None;
        self.lost = self.owner.clone();
        self.status("Reconectando à sala…", false);
        // Quem assume primeiro: o próximo por ordem de chegada (sem o dono que saiu).
        let mut order: Vec<&Person> = self.view.iter().filter(|p| p.pid != self.lost).collect();
        order.sort_by_key(|p| p.order);
        let turn = order.iter().position(|p| p.pid == self.me).unwrap_or(0);
        self.migrate(turn);
    }
    fn migrate(&mut self, turn: usize) {
        if self.flow.is_some() { return; }
        self.flow = Some(Flow { until: Instant::now() + Duration::from_secs(75), turn: Some(turn), attempt: 0, step: Step::Host });
        // Quem não é o próximo espera um instante: um pedido feito já cairia no endereço de quem acabou de sair.
        if turn == 0 && self.host.is_none() { self.host_start(); } else if let Some(f) = &mut self.flow { f.step = Step::Rest(Instant::now() + ms(600)); }
    }
    fn leave(&mut self, why: Option<String>, quiet: bool) {
        if self.over { return; }
        self.over = true;
        if !quiet && self.entered { self.say(Ev::Sfx(Sfx::Leave)); }
        if let Some(s) = self.starting.take() { trash(s); }
        self.stop_share(true);
        for v in self.views.drain(..) { if let Some(c) = v.call { c.conn.close(); trash(c); } }
        if let Some(Flow { step: Step::Link { conn, .. }, .. }) = self.flow.take() { conn.close(); }
        if let Some(Link::Far { conn, .. }) = self.link.take() { conn.close(); }
        let last = self.host.as_ref().is_some_and(|h| h.open && h.roster.len() <= 1);
        if let Some(h) = self.host.take() { h.peer.destroy(); }   // se eu cuidava da sala, a próxima pessoa assume
        self.peer.destroy();
        if let Some(w) = why { self.say(Ev::Over(Some(w))); }
        // Eu cuidava da sala e era o último: quem olha de fora já vê a sala vazia.
        if last { let f = self.publish(vec![]); crate::rt().block_on(async { let _ = tokio::time::timeout(Duration::from_secs(3), f).await; }); }
        std::thread::sleep(ms(150));   // o aviso de "saí" ainda está indo para a rede
    }

    // ---------------- cuidar da sala ----------------
    fn host_start(&mut self) {
        let (id, tx, now) = (self.id(), self.tx.clone(), Instant::now());
        let peer = Peer::open(self.room.clone(), Arc::new(move |e| { let _ = tx.send(In::Host(id, e)); }));
        self.host = Some(Host { id, peer, open: false, guests: HashMap::new(), roster: HashMap::new(), order: 0, rebuild: None, shout: None, publish: None, beat: now + BEAT, sweep: now + ALIVE });
        if let Some(f) = &mut self.flow { f.step = Step::Host; }
    }
    fn host_peer(&mut self, e: PeerEv) {
        let changing = self.flow.as_ref().is_some_and(|f| f.turn.is_some());
        let Some(h) = &mut self.host else { return };
        match e {
            PeerEv::Open if !h.open => {
                h.open = true;
                // Troca de dono: a lista ainda está sendo remontada, então por 6 s ninguém é removido.
                if changing { let now = Instant::now(); (h.rebuild, h.shout) = (Some(now + ms(6000)), Some(now + ms(6200))); }
                self.attach(Link::Local);
            }
            PeerEv::Failed(f) => {
                let was = h.open;
                h.peer.destroy();
                self.host = None;
                if was {
                    // Fiquei sem internet e outra pessoa assumiu a sala: entro na dela.
                    crate::log("[sala] outra pessoa assumiu a sala");
                    self.link = None;
                    self.lost.clear();
                    self.status("Reconectando à sala…", false);
                    self.migrate(3);
                } else if !changing && f == Fail::Taken { self.link_start(8); } else { self.rest(1500); }
            }
            PeerEv::Incoming(i) => {
                if i.media || !i.from.starts_with(&format!("{}-", self.room)) { h.peer.refuse(&i.conn); return; }
                self.ids += 1;
                let (id, tx) = (self.ids, self.tx.clone());
                if let Some(conn) = h.peer.accept(&i.conn, true, Arc::new(move |e| { let _ = tx.send(In::Guest(id, e)); })) {
                    h.guests.insert(id, Guest { conn, pid: i.from, ok: false, seen: Instant::now() });
                }
            }
            _ => {}
        }
    }
    fn guest_event(&mut self, id: u64, e: Net) {
        let Some(g) = self.host.as_mut().and_then(|h| h.guests.get_mut(&id)) else { return };
        match e {
            Net::Data(b) => {
                g.seen = Instant::now();
                let (pid, ok, Ok(v)) = (g.pid.clone(), g.ok, serde_json::from_slice::<Value>(&b)) else { return };
                if v["t"] == "hello" { self.check(id, v["token"].as_str().unwrap_or("").into(), Some(v)); }
                else if ok {   // recados só de quem já foi conferido
                    // Trocou o nick: vale o que está na credencial nova (e só se for a mesma conta).
                    if v["t"] == "state" { if let Some(t) = v["token"].as_str() { self.check(id, t.into(), None); } }
                    self.heard(&pid, &v);
                }
            }
            Net::Rtt(r) => { let p = g.pid.clone(); self.ping(&p, r); }
            Net::Closed(_) => self.drop_guest(id),
            _ => {}
        }
    }
    fn drop_guest(&mut self, id: u64) {
        let Some(h) = &mut self.host else { return };
        let Some(g) = h.guests.remove(&id) else { return };
        g.conn.close();
        if g.ok && h.roster.remove(&g.pid).is_some() { self.broadcast(); }
    }
    /// Confere a conta (credencial assinada pelo Google) e se a pessoa é mesmo do grupo.
    fn check(&self, guest: u64, token: String, hello: Option<Value>) {
        let (tx, door, gid, known) = (self.tx.clone(), self.door.clone(), self.gid.clone(), self.known.clone());
        crate::rt().spawn(async move {
            let who = match jwt::verify(&token).await { Some(w) if !w.name.trim().is_empty() && (known.contains(&w.uid) || door.member(&gid, &w.uid).await) => Some(w), _ => None };
            let _ = tx.send(In::Checked { guest, who, hello });
        });
    }
    fn checked(&mut self, id: u64, who: Option<Who>, hello: Option<Value>) {
        let Some(h) = &mut self.host else { return };
        let Some(g) = h.guests.get_mut(&id) else { return };
        let pid = g.pid.clone();
        match (who, hello) {
            (None, Some(_)) => {
                g.conn.json(&json!({ "t": "denied" }));
                let c = g.conn.clone();
                crate::rt().spawn(async move { tokio::time::sleep(ms(300)).await; c.close(); });
            }
            (Some(w), Some(v)) => {
                g.ok = true;
                h.guests.retain(|i, x| { let old = *i != id && x.pid == pid; if old { x.conn.close(); } !old });   // a ligação antiga da mesma pessoa
                let mut p = Person { pid: pid.clone(), uid: w.uid, name: clean(&w.name), order: num(&v["order"]), ..Default::default() };
                p.state(&v);
                if p.order > 0 { h.order = h.order.max(p.order); } else { h.order += 1; p.order = h.order; }
                h.roster.insert(pid, p);
                self.broadcast();
            }
            (Some(w), None) => { let same = h.roster.get_mut(&pid).filter(|p| p.uid == w.uid); if let Some(p) = same { p.name = clean(&w.name); self.broadcast(); } }
            (None, None) => {}
        }
    }
    /// Recado de quem está na lista (inclusive eu).
    fn heard(&mut self, pid: &str, v: &Value) {
        let Some(h) = &mut self.host else { return };
        match v["t"].as_str().unwrap_or("") {
            "state" => if let Some(p) = h.roster.get_mut(pid) { p.state(v); self.broadcast(); },
            "relay" => {
                let to = v["to"].as_str().unwrap_or("");
                if to == self.me { self.relayed(pid, &v["msg"]); }
                else if let Some(g) = h.guests.values().find(|g| g.ok && g.pid == to) { g.conn.json(&json!({ "t": "relayed", "from": pid, "msg": v["msg"] })); }
            }
            "cast" => {
                let m = json!({ "t": "relayed", "from": pid, "msg": v["msg"] });
                for g in h.guests.values().filter(|g| g.ok && g.pid != pid) { g.conn.json(&m); }
                if pid != self.me { self.relayed(pid, &v["msg"]); }
            }
            _ => {}
        }
    }
    fn broadcast(&mut self) {
        let Some(h) = &mut self.host else { return };
        let mut l: Vec<Person> = h.roster.values().cloned().collect();
        l.sort_by_key(|p| p.order);
        let merge = h.rebuild.is_some_and(|t| Instant::now() < t);
        let msg = json!({ "t": "roster", "list": l.iter().map(Person::json).collect::<Vec<_>>(), "owner": self.me, "merge": merge });
        for g in h.guests.values().filter(|g| g.ok) { g.conn.json(&msg); }
        h.publish = Some(Instant::now() + ms(1500));
        let me = self.me.clone();
        self.roster(l, &me, merge);
    }
    fn host_tick(&mut self, now: Instant) {
        let Some(h) = &mut self.host else { return };
        if !h.open { return; }
        if now >= h.sweep {   // sinal de vida para todo mundo, e sai da sala quem ficou calado demais
            h.sweep = now + ALIVE;
            let mut quiet = vec![];
            for (id, g) in &h.guests { if g.seen.elapsed() > SILENCE { quiet.push(*id); } else if g.ok { g.conn.json(&json!({ "t": "alive" })); } }
            for id in quiet { self.drop_guest(id); }
        }
        let Some(h) = &mut self.host else { return };
        if h.shout.is_some_and(|t| now >= t) { (h.shout, h.rebuild) = (None, None); self.broadcast(); }
        let Some(h) = &mut self.host else { return };
        if now >= h.beat || h.publish.is_some_and(|t| now >= t) {
            (h.beat, h.publish) = (now + BEAT, None);
            let mut l: Vec<&Person> = h.roster.values().collect();
            l.sort_by_key(|p| p.order);
            let l = l.into_iter().map(|p| data::Person { uid: p.uid.clone(), name: p.name.clone(), live: p.sharing }).collect();
            crate::rt().spawn(self.publish(l));
        }
    }
    /// Uma gravação por vez, na ordem: a lista vazia de quem saiu não pode ser passada para trás por uma mais velha.
    fn publish(&self, l: Vec<data::Person>) -> impl Future<Output = ()> + Send + 'static {
        let (one, door, gid, cid) = (self.publishing.clone(), self.door.clone(), self.gid.clone(), self.cid.clone());
        async move { let _g = one.lock().await; door.publish(&gid, &cid, l).await; }
    }

    // ---------------- lista da sala ----------------
    fn roster(&mut self, mut next: Vec<Person>, owner: &str, merge: bool) {
        // Durante a troca de dono a lista ainda está chegando: mantém quem já estava (menos quem saiu).
        if merge { for p in &self.view { if p.pid != self.lost && !next.iter().any(|n| n.pid == p.pid) { next.push(p.clone()); } } }
        if !owner.is_empty() { self.owner = owner.into(); }
        if self.ready {
            // Um som só por atualização, do mais importante para o menos.
            let mut news: Vec<(String, Sfx)> = vec![];
            for p in next.iter().filter(|p| p.pid != self.me) {
                match self.person(&p.pid) {
                    None => news.push((format!("{} entrou na sala", p.name), Sfx::Join)),
                    Some(o) if p.sharing && !o.sharing => news.push((if p.cam { format!("{} ligou a câmera", p.name) } else if p.only { format!("{} começou a transmitir só o áudio", p.name) } else if p.screens > 1 { format!("{} começou a transmitir {} monitores", p.name, p.screens) } else { format!("{} começou a transmitir", p.name) }, Sfx::Live)),
                    Some(o) if !p.sharing && o.sharing => news.push((format!("{} parou de transmitir", p.name), Sfx::LiveEnd)),
                    _ => {}
                }
            }
            for o in self.view.iter().filter(|o| o.pid != self.me && !next.iter().any(|n| n.pid == o.pid)) { news.push((format!("{} saiu da sala", o.name), Sfx::Leave)); }
            for (t, _) in &news { self.toast(t.clone(), Tone::Info); }
            if let Some(s) = [Sfx::Live, Sfx::Join, Sfx::LiveEnd, Sfx::Leave].into_iter().find(|s| news.iter().any(|n| n.1 == *s)) { self.say(Ev::Sfx(s)); }
        }
        (self.view, self.ready) = (next, true);
        // Some a tela de quem saiu ou parou de transmitir (o `seq` evita apagar uma transmissão nova que chegou antes da lista).
        let view = &self.view;
        self.views.retain_mut(|v| {
            let keep = match (view.iter().find(|p| p.pid == v.pid), &v.call) { (None, _) => false, (Some(p), Some(c)) => p.sharing || p.seq < c.seq, (Some(p), None) => p.sharing && p.seq <= v.seq };
            if !keep { if let Some(c) = v.call.take() { c.conn.close(); trash(c); } }
            keep
        });
        self.rtt.retain(|k, _| view.iter().any(|p| p.pid == *k));
        // Voltei para a sala (ou ela trocou de dono): repete os pedidos que ficaram sem resposta.
        if self.again && self.view.iter().any(|p| p.pid == self.me && p.order > 0) {
            self.again = false;
            for (pid, seq) in self.views.iter().filter(|v| v.call.is_none()).map(|v| (v.pid.clone(), v.seq)).collect::<Vec<_>>() { self.relay(&pid, json!({ "t": "watch", "on": true, "seq": seq })); }
        }
        self.sync_calls();
        self.dirty = true;
    }
    /// Recados de outras pessoas (repassados pela sala).
    fn relayed(&mut self, from: &str, m: &Value) {
        match m["t"].as_str().unwrap_or("") {
            "watch" if truthy(&m["on"]) => {
                let (seq, known) = (num(&m["seq"]), self.person(from).is_some());
                let cur = self.seq;
                let Some(s) = &mut self.mine else { return };
                if seq != 0 && seq != cur || !known { return; }
                if !s.wanted.iter().any(|w| w == from) { s.wanted.push(from.into()); }
                self.sync_calls();
            }
            "watch" => if let Some(s) = &mut self.mine {
                s.wanted.retain(|w| w != from);
                s.retry.retain(|r| r.1 != from);
                self.sync_calls();
                self.dirty = true;
            },
            "react" => {
                let (Some(e), Some(t)) = (m["emoji"].as_str(), m["target"].as_str()) else { return };
                if !REACTIONS.contains(&e) || t != self.me && !self.views.iter().any(|v| v.pid == t && v.call.is_some()) { return; }
                self.say(Ev::React { target: t.into(), emoji: e.into(), who: self.name_of(from) });
            }
            _ => {}
        }
    }

    // ---------------- assistir ----------------
    fn watch(&mut self, pid: &str, muted: bool) {
        let Some(p) = self.person(pid) else { return };
        if !p.sharing || pid == self.me || self.views.iter().any(|v| v.pid == pid) { return; }
        let seq = p.seq;
        if !self.relay(pid, json!({ "t": "watch", "on": true, "seq": seq })) { self.toast("Sem conexão com a sala agora — tente de novo em instantes.", Tone::Warn); return; }
        self.views.push(View { pid: pid.into(), seq, asked: Instant::now(), since: util::now_ms(), volume: 1.0, muted, plain: false, call: None });
        self.dirty = true;
    }
    fn unwatch(&mut self, pid: &str) {
        let Some(i) = self.views.iter().position(|v| v.pid == pid) else { return };
        let v = self.views.remove(i);
        self.relay(pid, json!({ "t": "watch", "on": false }));
        if let Some(c) = v.call { c.conn.close(); trash(c); }
        self.dirty = true;
    }
    /// Alguém está me mandando a tela. Só aceita desta sala e de quem eu pedi para assistir.
    fn incoming(&mut self, i: Incoming) {
        let (screens, uid, sound) = self.person(&i.from).map_or((1, String::new(), false), |p| (p.screens as usize, p.uid.clone(), p.audio));
        let (id, seq) = (self.id(), num(&i.metadata["seq"]));
        let ok = i.from.starts_with(&format!("{}-", self.room));
        let Some(v) = self.views.iter_mut().find(|v| ok && v.pid == i.from && v.call.as_ref().is_none_or(|c| c.seq <= seq)) else { self.peer.refuse(&i.conn); return };
        if let Some(old) = v.call.take() { old.conn.close(); trash(old); }
        // Quem transmite manda o nome de cada monitor junto da chamada ("Tela 1", "Tela 2").
        let names: Vec<String> = i.metadata["screens"].as_array().map(|l| l.iter().take(8).map(|n| data::cut(n.as_str().unwrap_or(""), 40)).collect()).unwrap_or_default();
        let n = if names.is_empty() { screens } else { names.len() };
        let (link, wake) = (Arc::new(OnceLock::<Conn>::new()), { let tx = self.tx.clone(); Arc::new(move || { let _ = tx.send(In::Dirty); }) });
        let tiles: Vec<Tile> = (0..n).map(|k| Tile { label: names.get(k).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("Tela {}", k + 1)), slot: Slot::new(wake.clone()) }).collect();
        let videos: Arc<Vec<VideoIn>> = Arc::new(tiles.iter().enumerate().map(|(k, t)| { let l = link.clone(); VideoIn::start(t.slot.clone(), Arc::new(move || { if let Some(c) = l.get() { c.cmd(Cmd::WantKey(k)); } })) }).collect());
        let tap = Tap::new(v.volume, v.muted);
        // Os mesmos quadros também vão para os links do OBS desta pessoa, sem abrir nem codificar de novo.
        let tx = self.tx.clone();
        let live = (!uid.is_empty()).then(|| obs::publish(format!("u/{uid}"), n, sound, move |a| { let _ = tx.send(In::Obs(Some(id), a)); }));
        let feed = live.as_ref().map(|l| l.0.clone());
        let hevc = !self.no_hevc && !v.plain && decode::hevc_ok() && !obs::watched().contains(&uid);
        let (to, sound, tx): (Weak<Vec<VideoIn>>, _, _) = (Arc::downgrade(&videos), tap.clone(), self.tx.clone());
        let sink = Arc::new(move |e: Net| match e {
            Net::Video { track, codec, key, intact, ts90, at, data } => {
                if let Some(f) = feed.as_ref().filter(|f| f.wanted()) { f.video(&Arc::new(VideoFrame { track, codec, key, at, ts90, data: data.clone() }), intact); }
                if let Some(l) = to.upgrade() { if let Some(x) = l.get(track) { x.push(Frame { codec, key, intact, ts90, at, data }); } }
            }
            Net::Audio { ts48, at, data } => { if let Some(f) = &feed { f.audio(|| AudioFrame { at, ts48, data: data.clone() }); } sound.push(ts48, at, &data); }
            e => { let _ = tx.send(In::View(id, e)); }
        });
        let Some(conn) = self.peer.accept(&i.conn, hevc, sink) else { trash(videos); return };
        let _ = link.set(conn.clone());
        v.call = Some(InCall { id, seq, conn, videos, tiles, tap, _obs: live, _tick: Tick::new() });
        self.view_check = Instant::now() + ms(1000);
        self.dirty = true;
    }
    fn view_event(&mut self, id: u64, e: Net) {
        let Some(v) = self.views.iter_mut().find(|v| v.call.as_ref().is_some_and(|c| c.id == id)) else { return };
        match e {
            Net::Rtt(r) => { let p = v.pid.clone(); self.ping(&p, r); }
            Net::Closed(why) => {
                crate::log(&format!("[assistindo] a ligação fechou: {why}"));
                if let Some(c) = v.call.take() { trash(c); }
                v.asked = Instant::now();   // se a pessoa segue transmitindo, a chamada volta sozinha
                let (pid, seq) = (v.pid.clone(), v.seq);
                if self.person(&pid).is_none_or(|p| !p.sharing || p.seq > seq) { self.views.retain(|v| v.pid != pid); }
                self.dirty = true;
            }
            _ => {}
        }
    }
    /// Uma fonte de navegador do OBS deste PC entrou, saiu ou precisa de algo.
    fn obs_ask(&mut self, id: Option<u64>, a: obs::Ask) {
        match (id, a) {
            (None, obs::Ask::Key(_)) => {
                let Some(m) = &mut self.mine else { return };
                let Some(t) = m.tracks.first() else { return };
                if m.keys.get(&(t.id, OBS)).is_some_and(|x| x.elapsed() < ms(250)) { return; }
                m.keys.insert((t.id, OBS), Instant::now());
                t.video.key(OBS);
            }
            (None, _) => { self.plan(); self.dirty = true; }
            (Some(id), a) => {
                let Some(v) = self.views.iter_mut().find(|v| v.call.as_ref().is_some_and(|c| c.id == id)) else { return };
                match a {
                    obs::Ask::Key(i) => if let Some(c) = &v.call { c.conn.cmd(Cmd::WantKey(i)); },
                    obs::Ask::Count(_) => {}
                    // Está chegando HEVC: fecha, a pessoa chama de novo sozinha e desta vez eu peço H.264.
                    obs::Ask::Plain => {
                        crate::log("[obs] o OBS não abre HEVC: peço H.264");
                        v.plain = true;
                        if let Some(c) = v.call.take() { c.conn.close(); trash(c); }
                        v.asked = Instant::now();
                        self.dirty = true;
                    }
                }
            }
        }
    }
    fn views_tick(&mut self, now: Instant) {
        let late: Vec<String> = self.views.iter().filter(|v| v.call.is_none() && now >= v.asked + Duration::from_secs(15)).map(|v| v.pid.clone()).collect();
        for p in late {
            self.toast(format!("Não consegui abrir a transmissão de {}.", self.name_of(&p)), Tone::Warn);
            self.views.retain(|v| v.pid != p);
            self.relay(&p, json!({ "t": "watch", "on": false }));
            self.dirty = true;
        }
        if now < self.view_check { return; }
        self.view_check = now + ms(1000);
        for v in &mut self.views {
            let Some(c) = &v.call else { continue };
            if !c.videos.iter().any(|x| x.dead()) { continue; }
            // Este PC não abriu o vídeo. Se era HEVC, fecha: a pessoa chama de novo sozinha e desta vez eu peço H.264.
            if c.videos.iter().any(|x| x.dead() && x.stats().hevc) { crate::log("[assistindo] HEVC não abre neste PC: peço H.264"); self.no_hevc = true; }
            c.conn.close();
            if let Some(c) = v.call.take() { trash(c); }
            v.asked = now;
            self.dirty = true;
        }
    }

    // ---------------- transmitir ----------------
    fn open_track(&mut self, source: Source, label: String, cam: Option<Arc<Camera>>, q: Quality, fan: &Arc<Fan>, restarts: u32) -> Track {
        let id = self.id() as usize;
        let (f, a, b) = (fan.clone(), self.tx.clone(), self.tx.clone());
        let slot = Slot::new(Arc::new(move || { let _ = a.send(In::Dirty); }));
        let video = VideoOut::open(id, source, q, Arc::new(move |l, x| f.video(l, x)), Some(slot.clone()), Arc::new(move || { let _ = b.send(In::Note); }));
        Track { id, source, cam, label, video, slot, restarts, missing: 0 }
    }
    fn share(&mut self, s: Share) {
        if self.mine.is_some() || self.starting.is_some() || !self.entered || s.sources.is_empty() && s.camera.is_none() { return; }
        let fan = Arc::new(Fan::default());
        let (cam, mic) = s.camera.unzip();
        let tracks = match cam {
            Some(c) => vec![self.open_track(Source::Camera(c.serial), String::new(), Some(c), s.quality, &fan, 0)],
            None => s.sources.into_iter().take(8).map(|(src, label)| self.open_track(src, label, None, s.quality, &fan, 0)).collect(),
        };
        // Espera a primeira imagem de cada um antes de avisar a sala.
        self.starting = Some(Starting { tracks, fan, quality: s.quality, audio: s.audio, mic, until: Instant::now() + Duration::from_secs(4), boost: Boost::new() });
    }
    /// As capturas pedidas já responderam?
    fn started(&mut self) {
        let Some(st) = &self.starting else { return };
        if Instant::now() < st.until && st.tracks.iter().any(|t| !t.video.gone() && t.video.size().0 == 0) { return; }
        let mut st = self.starting.take().unwrap();
        let only = st.tracks.iter().find_map(|t| match t.source { Source::Sound(pid) => Some(pid), _ => None });
        let (mut lost, mut error) = (vec![], String::new());
        st.tracks.retain(|t| {
            if !t.video.gone() { return true; }
            lost.push(if t.label.is_empty() { "um dos monitores".into() } else { t.label.clone() });
            error = match t.source { _ if t.there() => t.video.error().unwrap_or_default(), Source::Window(_) => "a janela fechou.".into(), _ => "o monitor foi desligado.".into() };
            false
        });
        if st.tracks.is_empty() && st.mic.is_some() { self.toast(camera::GONE, Tone::Err); return; }
        if only.is_some_and(|pid| st.tracks.is_empty() || !AudioOut::hears(pid)) { self.toast("Não consegui pegar o som desse programa. Veja se ele ainda está aberto e tente de novo.", Tone::Err); trash(st); return; }
        if st.tracks.is_empty() { self.toast(format!("Não foi possível capturar a tela: {error}"), Tone::Err); return; }
        for l in lost { self.toast(format!("Não consegui capturar {l} — transmitindo sem ele."), Tone::Warn); }
        // O som: do PC inteiro sem o Discord, ou só do programa da janela. O microfone só vai com a câmera, e só se a pessoa escolher um.
        let (sound, mode) = match st.tracks[0].source { Source::Window(h) => (Sound::Window(h), "app"), Source::Sound(pid) => (Sound::Program(pid), "only"), _ => (Sound::Computer, "system") };
        let screen = st.audio && st.mic.is_none();
        let works = screen && AudioOut::works();
        if screen && !works { self.toast("Não consegui pegar o som do PC — transmitindo sem som.", Tone::Warn); }
        let f = st.fan.clone();
        let (audio, mode) = match st.mic.as_deref() {
            None => (works.then(|| AudioOut::start(sound, Arc::new(move |a| f.audio(a)))), mode),
            Some("") => (None, "none"),
            Some(m) => match AudioOut::mic(m, Arc::new(move |a| f.audio(a))) {
                Ok(a) => (Some(a), "mic"),
                Err(e) => { crate::log(&format!("[microfone] {e}")); self.toast("Não consegui abrir o microfone — transmitindo a câmera sem som.", Tone::Warn); (None, "none") }
            },
        };
        if st.mic.is_some() {   // a câmera também fica disponível para o OBS deste PC
            let tx = self.tx.clone();
            let _ = st.fan.obs.set(obs::publish("eu".into(), 1, false, move |a| { let _ = tx.send(In::Obs(None, a)); }));
        }
        *st.fan.place.lock().unwrap() = st.tracks.iter().map(|t| t.id).collect();
        let now = Instant::now();
        self.seq += 1;
        self.mine = Some(Sharing {
            since: util::now_ms(), quality: st.quality, tracks: st.tracks, fan: st.fan, mode: if audio.is_some() { mode } else { "none" }, audio, wanted: vec![], watchers: vec![], calls: HashMap::new(), retry: vec![],
            news: vec![], news_at: None, check: now + ms(500), planned: now, keys: HashMap::new(), slow: 0, told: false, heavy: [0; 2], heavy_at: (now, [0; 2]), _boost: st.boost,
        });
        self.send_state();
        self.say(Ev::Sfx(Sfx::Live));
        self.dirty = true;
    }
    fn stop_share(&mut self, silent: bool) {
        let Some(m) = self.mine.take() else { return };
        for c in m.calls.values() { c.conn.close(); }
        trash(m);
        if !silent { self.send_state(); self.say(Ev::Sfx(Sfx::LiveEnd)); }
        self.dirty = true;
    }
    /// Um dos monitores (ou a janela) parou de dar imagem?
    fn check_share(&mut self) {
        let Some(m) = &mut self.mine else { return };
        let mut gone = vec![];
        for (i, t) in m.tracks.iter_mut().enumerate() {
            if t.video.gone() { gone.push(i); continue; }
            // Monitor desligado sem o Windows avisar: confere duas vezes, para não cair numa troca de resolução.
            t.missing = if t.there() { 0 } else { t.missing + 1 };
            if t.missing >= 3 { gone.push(i); }
        }
        for i in gone.into_iter().rev() {
            let Some(m) = &mut self.mine else { return };
            let t = m.tracks.remove(i);
            let (error, there) = (t.video.error(), t.there());
            if error.is_some() && there && t.restarts < 3 {
                // A captura falhou com a tela ainda lá (o driver da placa reiniciou, por exemplo): recomeça sozinha, na mesma ligação.
                let (source, label, cam, n, q, fan) = (t.source, t.label.clone(), t.cam.clone(), t.restarts + 1, m.quality, m.fan.clone());
                trash(t);
                let new = self.open_track(source, label, cam, q, &fan, n);
                let Some(m) = &mut self.mine else { return };
                fan.place.lock().unwrap()[i] = new.id;
                for s in fan.seats.lock().unwrap().iter_mut() { if let Some(l) = s.lanes.get_mut(i) { l.next = l.next.or(l.now); l.now = None; } }
                m.tracks.insert(i, new);
                self.plan();
                continue;
            }
            let label = if t.label.is_empty() { "Um monitor".to_string() } else { t.label.clone() };
            let (cam, sound) = (t.cam.is_some(), matches!(t.source, Source::Sound(_)));
            trash(t);
            if m.tracks.is_empty() {
                self.stop_share(false);
                if cam { self.toast(camera::GONE, Tone::Warn); }
                else if sound { self.toast(format!("{label} fechou — a transmissão do áudio terminou."), Tone::Warn); }
                else if there { self.toast("A captura da tela parou sozinha. Clique em Transmitir para voltar.", Tone::Warn); }
                return;
            }
            // Segue com os que sobraram: refaz as chamadas com um monitor a menos.
            m.fan.place.lock().unwrap().remove(i);
            for (_, c) in m.calls.drain() { m.fan.leave(c.id); c.conn.close(); }
            self.sync_calls();
            self.send_state();
            self.toast(format!("{label} foi desconectado — a transmissão segue com o resto."), Tone::Warn);
            self.dirty = true;
        }
    }
    /// Manda minha tela só para quem pediu para assistir (e ainda está na sala).
    fn sync_calls(&mut self) {
        let (view, me) = (&self.view, &self.me);
        let Some(m) = &mut self.mine else { return };
        m.wanted.retain(|w| view.iter().any(|p| p.pid == *w));
        let (wanted, fan) = (&m.wanted, &m.fan);
        m.calls.retain(|k, c| { let keep = wanted.contains(k); if !keep { fan.leave(c.id); c.conn.close(); } keep });
        let before = m.watchers.len();
        m.watchers.retain(|w| wanted.contains(w));
        if m.watchers.len() != before { self.dirty = true; }
        let new: Vec<String> = m.wanted.iter().filter(|w| *w != me && !m.calls.contains_key(*w) && !m.retry.iter().any(|r| r.1 == **w)).cloned().collect();
        for w in new { self.call(&w, 0); }
    }
    fn call(&mut self, pid: &str, tries: u32) {
        if !self.peer_up { return; }   // sem servidor de encontro: tenta quando ele voltar
        let (id, tx, seq) = (self.id(), self.tx.clone(), self.seq);
        let Some(m) = &mut self.mine else { return };
        let (n, audio) = (m.tracks.len(), m.audio.is_some());
        let kind = Kind::MediaOut { videos: n, audio, hevc: encode::hevc_ok(), max: per_screen(m.quality, n) * n as u64 + if audio { SOUND_BITS } else { 0 } };
        let meta = json!({ "seq": seq, "screens": m.tracks.iter().map(|t| t.label.as_str()).collect::<Vec<_>>() });
        let conn = self.peer.call(pid, meta, kind, Arc::new(move |e| { let _ = tx.send(In::Out(id, e)); }));
        m.calls.insert(pid.into(), Out { id, conn, codec: None, est: rtc::START, since: None, low: false, turn: None, stuck: false, falls: 0, tries, rtt: 0 });
    }
    fn out_event(&mut self, id: u64, e: Net) {
        let Some(m) = &mut self.mine else { return };
        let Some(pid) = m.calls.iter().find(|c| c.1.id == id).map(|c| c.0.clone()) else { return };
        let o = m.calls.get_mut(&pid).unwrap();
        match e {
            Net::Connected { codec } => {
                let Some(codec) = codec else { crate::log("[transmissão] a outra pessoa não abre nenhum formato meu"); m.wanted.retain(|w| *w != pid); self.sync_calls(); return };
                // A imagem está pesada demais para quem acabou de chegar (ainda não sei até onde a internet dele vai):
                // começa na camada lenta e passa para a normal assim que a medida dele subir.
                o.low = m.heavy[codec as usize] > rtc::START;
                (o.codec, o.since) = (Some(codec), Some(Instant::now()));
                let l = LayerId { codec, low: o.low, local: false };
                m.fan.seats.lock().unwrap().push(Seat { id, conn: o.conn.clone(), lanes: vec![Lane { now: None, next: Some(l) }; m.tracks.len()] });
                self.plan();
                if let Some(m) = &mut self.mine { for t in &m.tracks { t.video.key(l); } }
                self.announce(&pid);
            }
            Net::Stuck => o.stuck = true,
            Net::Bitrate(b) => { o.est = b; if o.stuck || m.planned.elapsed() > ms(100) { self.plan(); } }
            Net::Rtt(r) => o.rtt = r,
            Net::KeyWanted(i) => {
                let now = m.fan.seats.lock().unwrap().iter().find(|s| s.id == id).and_then(|s| s.lanes.get(i)).and_then(|l| l.now.or(l.next));
                let (Some(l), Some(t)) = (now, m.tracks.get(i)) else { return };
                // Vários pedindo juntos: um quadro completo serve para todos.
                if m.keys.get(&(t.id, l)).is_some_and(|x| x.elapsed() < ms(250)) { return; }
                m.keys.insert((t.id, l), Instant::now());
                t.video.key(l);
            }
            Net::Closed(why) => {
                crate::log(&format!("[transmissão] a ligação com {pid} fechou: {why}"));
                let tries = o.tries;
                m.calls.remove(&pid);
                m.fan.leave(id);
                m.watchers.retain(|w| *w != pid);
                if tries < 3 { m.retry.push((Instant::now() + ms(2000), pid, tries + 1)); }
                self.plan();
                self.dirty = true;
            }
            _ => {}
        }
    }
    /// Quem está em cada camada e com quantos bits. Normalmente é uma só: o mesmo quadro codificado serve para todos.
    /// Quem tem internet bem pior que a dos outros vai para a camada lenta, para não estragar a imagem de ninguém.
    fn plan(&mut self) {
        let Some(m) = &mut self.mine else { return };
        let now = Instant::now();
        m.planned = now;
        let (n, sound) = (m.tracks.len().max(1), if m.audio.is_some() { SOUND_BITS } else { 0 });
        let cap = per_screen(m.quality, n);
        let fits = |est: u64| ((est * 9 / 10).saturating_sub(sound) / n as u64).clamp(400_000, cap);
        let (mut layers, mut turned) = (HashMap::new(), vec![]);
        for codec in [Codec::Hevc, Codec::H264] {
            let mut l: Vec<&mut Out> = m.calls.values_mut().filter(|c| c.codec == Some(codec)).collect();
            if l.is_empty() { continue; }
            // Acabou de conectar: a medida da internet dele ainda está subindo, não vale para decidir nada.
            let old = |c: &Out| c.since.is_some_and(|t| t.elapsed() > ms(1500));
            // O primeiro quadro sai menor que o normal, para a imagem aparecer logo.
            let fits = |c: &Out| if c.since.is_some_and(|t| t.elapsed() < ms(600)) { fits(c.est) / 2 } else { fits(c.est) };
            let best = l.iter().map(|c| fits(c)).max().unwrap_or(0);
            let alone = l.iter().all(|c| c.low);
            for c in &mut l {
                let r = fits(c);
                let low = if c.low { !alone && r * 10 < best * 7 } else { r * 2 < best && (old(c) || c.stuck) };
                let stuck = std::mem::take(&mut c.stuck);
                if low == c.low { c.turn = None; continue; }
                // Desce logo; para subir, precisa ficar bem por um tempo (cada vez maior, para não ficar indo e voltando).
                let wait = if low { if stuck { ms(0) } else { ms(400) } } else if alone { ms(0) } else if c.falls == 0 { ms(500) } else { ms(4000 << (c.falls - 1).min(4)) };
                if c.turn.get_or_insert(now).elapsed() >= wait { (c.low, c.turn) = (low, None); if low { c.falls += 1; } turned.push((c.id, LayerId { codec, low, local: false })); }
            }
            for low in [false, true] {
                // Quem acabou de chegar, ou está para mudar de camada, não puxa a qualidade dos outros para baixo.
                let settled = l.iter().filter(|c| c.low == low && (low || old(c) && c.turn.is_none())).map(|c| fits(c)).min();
                if let Some(r) = settled.or_else(|| l.iter().filter(|c| c.low == low).map(|c| fits(c)).min()) { layers.insert(LayerId { codec, low, local: false }, r as u32); }
            }
        }
        if m.fan.obs.get().is_some_and(|o| o.0.wanted()) { layers.insert(OBS, OBS_BITS); }
        for t in &m.tracks { t.video.set_layers(layers.clone()); }
        for (id, l) in turned { crate::log(&format!("[transmissão] {id} foi para {l:?}")); m.fan.to(id, l); for t in &m.tracks { t.video.key(l); } }
    }
    fn announce(&mut self, pid: &str) {
        let name = self.name_of(pid);
        let Some(m) = &mut self.mine else { return };
        if m.watchers.iter().any(|w| w == pid) { return; }
        m.watchers.push(pid.into());
        m.news.push(name);
        m.news_at = Some(Instant::now() + ms(700));   // vários de uma vez: um aviso só
        self.dirty = true;
    }
    fn share_tick(&mut self, now: Instant) {
        let Some(m) = &mut self.mine else { return };
        if m.news_at.is_some_and(|t| now >= t) {
            m.news_at = None;
            let (names, only) = (std::mem::take(&mut m.news), m.mode == "only");
            let text = match &names[..] { [] => None, [a] => Some(if only { format!("{a} está ouvindo seu áudio") } else { format!("{a} está assistindo sua tela") }), [l @ .., z] => Some(format!("{} e {z} estão {}", l.join(", "), if only { "ouvindo seu áudio" } else { "assistindo sua tela" })) };
            if let Some(t) = text { self.toast(t, Tone::Info); self.say(Ev::Sfx(Sfx::Viewer)); }
        }
        let Some(m) = &mut self.mine else { return };
        let due: Vec<(Instant, String, u32)> = m.retry.extract_if(.., |r| now >= r.0).collect();
        for (_, pid, tries) in due {
            let Some(m) = &self.mine else { return };
            if m.wanted.contains(&pid) && !m.calls.contains_key(&pid) && self.person(&pid).is_some() { self.call(&pid, tries); }
        }
        let Some(m) = &mut self.mine else { return };
        if now < m.check { return; }
        m.check = now + ms(500);
        let (t, old) = m.heavy_at;
        let sum = [0, 1].map(|i| m.fan.heavy[i].load(Relaxed));
        m.heavy = [0, 1].map(|i| ((sum[i] - old[i]) as f64 * 8.0 / t.elapsed().as_secs_f64().max(0.1)) as u64);
        m.heavy_at = (now, sum);
        // Codificando no processador e sem dar conta: avisa uma vez por transmissão.
        if m.tracks.iter().any(|t| t.video.hardware() == Some(false)) {
            m.slow = if m.tracks.iter().map(|t| t.video.load()).sum::<f32>() > 0.9 { m.slow + 1 } else { 0 };
            if !m.told && m.slow >= 12 { m.told = true; self.toast("O processador não está dando conta de codificar e a transmissão pode travar. Escolha uma qualidade menor em Configurações → Transmissão.", Tone::Warn); }
        }
        self.plan();
        self.check_share();
    }
}
