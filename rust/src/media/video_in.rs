//! Um vídeo recebido: abre cada quadro e mostra na hora certa.
//! A internet entrega os quadros em soquinhos; aqui eles esperam uma folga mínima (que se ajusta sozinha)
//! para o movimento sair no mesmo ritmo em que foi capturado.
use super::{decode::{Decoder, Picture}, gpu::Gpu, present::{Presenter, Slot}};
use crate::net::rtc::Codec;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{self, RecvTimeoutError, Sender}},
    time::{Duration, Instant},
};
use windows::Win32::System::{Com::{COINIT_MULTITHREADED, CoInitializeEx}, Threading::AvSetMmThreadCharacteristicsW};

pub struct Frame { pub codec: Codec, pub key: bool, pub intact: bool, pub ts90: u64, pub at: Instant, pub data: Arc<[u8]> }

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats { pub shown: u64, pub decoded: u64, pub late: u64, pub bytes: u64, pub keys_asked: u32, pub delay_ms: f32, pub size: (u32, u32), pub hevc: bool }

pub struct VideoIn { tx: Option<Sender<Frame>>, thread: Option<std::thread::JoinHandle<()>>, pub slot: Arc<Slot>, visible: Arc<AtomicBool>, stats: Arc<Mutex<Stats>>, dead: Arc<AtomicBool> }

impl VideoIn {
    /// `want_key` pede um quadro completo para quem transmite.
    pub fn start(slot: Arc<Slot>, want_key: Arc<dyn Fn() + Send + Sync>) -> VideoIn {
        let (tx, rx) = mpsc::channel();
        let (visible, stats) = (Arc::new(AtomicBool::new(true)), Arc::<Mutex<Stats>>::default());
        let dead = Arc::new(AtomicBool::new(false));
        let (s, v, st, d) = (slot.clone(), visible.clone(), stats.clone(), dead.clone());
        let thread = std::thread::Builder::new().name("assistindo".into()).stack_size(512 << 10).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let mut task = 0;
                let _ = AvSetMmThreadCharacteristicsW(windows::core::w!("Playback"), &mut task);
            }
            // A placa pode sumir por um instante (atualização do driver, por exemplo): recomeça algumas vezes antes de desistir.
            for t in 1..=6 {
                match run(&rx, &s, &v, &st, &*want_key) { Ok(()) => return, Err(e) => crate::log(&format!("[assistindo] {e} (tentativa {t})")) }
                std::thread::sleep(Duration::from_millis(150 * t));
                while rx.try_recv().is_ok() {}
            }
            d.store(true, Ordering::Relaxed);
        }).ok();
        VideoIn { tx: Some(tx), thread, slot, visible, stats, dead }
    }
    pub fn push(&self, f: Frame) { if let Some(t) = &self.tx { let _ = t.send(f); } }
    /// Janela minimizada ou quadro escondido: continua abrindo, mas não gasta a placa mostrando.
    pub fn visible(&self, v: bool) { self.visible.store(v, Ordering::Relaxed); }
    pub fn stats(&self) -> Stats { *self.stats.lock().unwrap() }
    /// Desistiu: este PC não consegue abrir este vídeo.
    pub fn dead(&self) -> bool { self.dead.load(Ordering::Relaxed) }
}
impl Drop for VideoIn {
    fn drop(&mut self) { self.tx = None; if let Some(t) = self.thread.take() { let _ = t.join(); } }
}

/// Relógio de quem transmite → relógio daqui, com a folga medida pela oscilação da chegada.
/// `recent`: quando chegou, quanto demorou no caminho e quanto passou da base.
struct Pace { base: f64, recent: VecDeque<(Instant, f64, f64)>, extra: f64, t0: Instant, last: f64 }
impl Pace {
    fn due(&mut self, ts90: u64, at: Instant) -> Instant {
        let sent = ts90 as f64 / 90_000.0;
        let step = (sent - self.last).clamp(0.0, 0.1);
        self.last = sent;
        let d = at.saturating_duration_since(self.t0).as_secs_f64() - sent;
        while self.recent.front().is_some_and(|x| at.saturating_duration_since(x.0) > Duration::from_secs(6)) { self.recent.pop_front(); }
        let min = self.recent.iter().fold(d, |a, x| a.min(x.1));
        // A base anda devagar: mudar de repente apareceria como um tranco na imagem. Atrasado, alcança mostrando 15% mais rápido.
        let k = min - self.base;
        self.base = if self.base == f64::MAX || k.abs() > 0.2 { min } else { self.base + k.clamp(-0.15 * step, 0.03 * step) };
        self.recent.push_back((at, d, (d - self.base).max(0.0)));
        let mut late: Vec<f64> = self.recent.iter().map(|x| x.2).collect();
        let k = late.len() * 97 / 100;
        let want = (*late.select_nth_unstable_by(k.min(self.recent.len() - 1), f64::total_cmp).1 + 0.002).clamp(0.004, 0.15);
        self.extra = if want > self.extra { self.extra + (want - self.extra).min(0.004) } else { self.extra + (want - self.extra) * 0.01 };
        self.t0 + Duration::from_secs_f64((sent + self.base + self.extra).max(0.0))
    }
}

/// Quadros já abertos esperando a hora. São poucos porque ocupam a memória do decodificador; os outros esperam comprimidos.
const AHEAD: usize = 4;

fn run(rx: &mpsc::Receiver<Frame>, slot: &Arc<Slot>, visible: &AtomicBool, stats: &Mutex<Stats>, want_key: &dyn Fn()) -> windows::core::Result<()> {
    let gpu = Gpu::get()?;
    let mut dec: Option<Decoder> = None;
    let mut show = Presenter::new(&gpu, slot, (3840, 2160));
    let mut packed: VecDeque<(Instant, Frame)> = VecDeque::new();
    let mut queue: VecDeque<(Instant, Picture)> = VecDeque::new();
    let mut pace = Pace { base: f64::MAX, recent: VecDeque::new(), extra: 0.006, t0: Instant::now().checked_sub(Duration::from_secs(1)).unwrap(), last: 0.0 };
    let mut waiting_key = true;
    let mut asked: Option<Instant> = None;
    let mut out = vec![];
    let mut errors = 0;
    loop {
        // Espera um quadro novo ou a hora de mostrar o próximo (sem nada para mostrar, dorme).
        let wait = if queue.len() < AHEAD && !packed.is_empty() { Duration::ZERO } else { queue.front().map_or(Duration::from_secs(60), |q| q.0.saturating_duration_since(Instant::now())) };
        let mut f = if wait.is_zero() { rx.try_recv().map_err(|e| if e == mpsc::TryRecvError::Disconnected { RecvTimeoutError::Disconnected } else { RecvTimeoutError::Timeout }) } else { rx.recv_timeout(wait) };
        loop {
            let g = match f { Ok(g) => g, Err(RecvTimeoutError::Disconnected) => return Ok(()), Err(RecvTimeoutError::Timeout) => break };
            { let mut s = stats.lock().unwrap(); s.bytes += g.data.len() as u64; s.hevc = g.codec == Codec::Hevc; }
            // Perdeu um pedaço: só dá para continuar a partir de um quadro completo.
            waiting_key = !g.key && (waiting_key || !g.intact);
            if waiting_key {
                if asked.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) { asked = Some(Instant::now()); stats.lock().unwrap().keys_asked += 1; want_key(); }
            } else {
                asked = None;
                packed.push_back((pace.due(g.ts90, g.at), g));
            }
            f = rx.try_recv().map_err(|e| if e == mpsc::TryRecvError::Disconnected { RecvTimeoutError::Disconnected } else { RecvTimeoutError::Timeout });
        }
        while queue.len() < AHEAD {
            let Some((due, f)) = packed.pop_front() else { break };
            if dec.as_ref().is_none_or(|d| d.codec != f.codec) { queue.clear(); dec = Some(Decoder::new(&gpu, f.codec)?); }
            out.clear();
            if let Err(e) = dec.as_mut().unwrap().decode(&f.data, f.ts90 as i64, &mut out) {
                crate::log(&format!("[assistindo] quadro com defeito: {e}"));
                errors += 1;
                if errors > 20 { return Err(e); }
                dec = None;
                waiting_key = true;
                packed.clear();
                break;
            }
            { let mut s = stats.lock().unwrap(); s.decoded += out.len() as u64; s.delay_ms = (pace.extra * 1000.0) as f32; if let Some(p) = out.last() { s.size = p.size; } }
            for p in out.drain(..) { queue.push_back((due, p)); }
        }
        // Mostra o que já deu a hora; se dois venceram juntos, fica só o mais novo.
        let now = Instant::now() + Duration::from_micros(300);
        let mut pic = None;
        while queue.front().is_some_and(|q| q.0 <= now) { if pic.is_some() { stats.lock().unwrap().late += 1; } pic = queue.pop_front(); }
        if let Some((_, p)) = pic {
            if visible.load(Ordering::Relaxed) || slot.get().is_none() {
                show.show(&p.tex, p.index, p.size)?;
                stats.lock().unwrap().shown += 1;
            }
        }
    }
}
