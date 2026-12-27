//! O som das transmissões que estou assistindo: abre, segura uma folguinha contra as oscilações da internet, mistura e toca.
use super::{audio, opus};
use crate::sfx::{self, Sfx};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicU32, Ordering}},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::{Com::{COINIT_MULTITHREADED, CoInitializeEx}, Threading::{AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject}},
};

struct Stream {
    dec: opus::Decoder,
    buf: VecDeque<f32>,
    next: Option<u64>,
    playing: bool,
    pos: f64,                 // posição entre duas amostras (ajuste fino de velocidade)
    target: f64,              // folga desejada, em amostras
    base: f64, base_at: Instant,
    volume: f32, now: f32,    // `now` corre atrás de `volume` para não estalar
    lost: u32, gaps: u32, packets: u32, peak: f32,
}

#[derive(Default)]
struct State { streams: HashMap<u32, Stream>, /** avisos tocando: qual, volume e em que amostra está */ beeps: Vec<(Sfx, f32, usize)>, device: Option<String>, change: bool, running: bool }

/// Tudo que toca passa por aqui. A thread do som só existe enquanto houver alguém para ouvir.
#[derive(Default)]
pub struct Mixer { s: Mutex<State>, next: AtomicU32 }

pub fn mixer() -> &'static Arc<Mixer> {
    static M: OnceLock<Arc<Mixer>> = OnceLock::new();
    M.get_or_init(Arc::default)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats { pub packets: u32, pub lost: u32, pub gaps: u32, pub buffer_ms: u32, pub target_ms: u32, pub peak: f32 }

const EPOCH: fn() -> Instant = || { static T: OnceLock<Instant> = OnceLock::new(); *T.get_or_init(Instant::now) };

impl Mixer {
    pub fn add(self: &Arc<Self>, volume: f32) -> Option<u32> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let st = Stream {
            dec: opus::Decoder::new()?, buf: VecDeque::new(), next: None, playing: false, pos: 0.0, target: 48.0 * 40.0, base: f64::MAX, base_at: Instant::now(),
            volume, now: 0.0, lost: 0, gaps: 0, packets: 0, peak: 0.0,
        };
        let mut s = self.s.lock().unwrap();
        s.streams.insert(id, st);
        self.wake(&mut s);
        Some(id)
    }
    fn wake(self: &Arc<Self>, s: &mut State) {
        if s.running { return; }
        let me = self.clone();
        s.running = std::thread::Builder::new().name("alto-falante".into()).stack_size(256 << 10).spawn(move || me.run()).is_ok();
    }
    /// Um aviso curto, por cima do que estiver tocando.
    pub fn beep(self: &Arc<Self>, s: Sfx, volume: f32) {
        let mut g = self.s.lock().unwrap();
        if g.beeps.len() < 6 { g.beeps.push((s, volume, 0)); self.wake(&mut g); }
    }
    /// A saída de som está aberta agora?
    pub fn open(&self) -> bool { self.s.lock().unwrap().running }
    pub fn remove(&self, id: u32) { self.s.lock().unwrap().streams.remove(&id); }
    pub fn volume(&self, id: u32, v: f32) { if let Some(s) = self.s.lock().unwrap().streams.get_mut(&id) { s.volume = v; } }
    /// Saída escolhida nas configurações (`None` = a padrão do Windows).
    pub fn device(&self, d: Option<String>) { let mut s = self.s.lock().unwrap(); if s.device != d { s.device = d; s.change = true; } }
    pub fn stats(&self, id: u32) -> Stats {
        let mut s = self.s.lock().unwrap();
        s.streams.get_mut(&id).map_or(Stats::default(), |s| Stats {
            packets: s.packets, lost: s.lost, gaps: s.gaps, buffer_ms: (s.buf.len() / 96) as u32, target_ms: (s.target / 48.0) as u32, peak: std::mem::take(&mut s.peak),
        })
    }

    pub fn push(&self, id: u32, ts48: u64, at: Instant, data: &[u8]) {
        let mut s = self.s.lock().unwrap();
        let Some(s) = s.streams.get_mut(&id) else { return };
        s.packets += 1;
        // Quanto a chegada oscila em relação ao relógio de quem mandou.
        let d = at.saturating_duration_since(EPOCH()).as_secs_f64() * 48000.0 - ts48 as f64;
        if d < s.base || s.base_at.elapsed() > Duration::from_secs(20) { s.base = d; s.base_at = Instant::now(); }
        let late = d - s.base;
        let want = (late + 48.0 * 30.0).clamp(48.0 * 40.0, 48.0 * 250.0);
        s.target = if want > s.target { want } else { s.target * 0.9985 + want * 0.0015 };

        let mut pcm = vec![];
        if let Some(n) = s.next {
            if ts48 < n { return; }                               // chegou tarde demais
            let missing = ts48 - n;
            if missing > 0 && missing <= 48 * 120 {
                s.lost += (missing / opus::FRAME as u64) as u32;
                let blind = (missing as usize).saturating_sub(opus::FRAME);
                for _ in 0..blind / opus::FRAME { s.dec.decode(None, false, opus::FRAME, &mut pcm); }
                s.dec.decode(Some(data), true, (missing as usize).min(opus::FRAME), &mut pcm);
            }
        }
        let got = s.dec.decode(Some(data), false, 5760, &mut pcm);
        s.next = Some(ts48 + got as u64);
        s.buf.extend(pcm);
        // Muito atrasado (voltou de uma pausa): pula para perto do agora.
        let max = (s.target as usize + 48 * 150) * 2;
        if s.buf.len() > max { let keep = s.target as usize * 2; let n = s.buf.len() - keep; s.buf.drain(..n & !1); }
    }

    fn run(self: Arc<Self>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut task = 0;
            let _ = AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut task);
            let Ok(event) = CreateEventW(None, false, false, None) else { return };
            let mut idle: Option<Instant> = None;
            let mut linger = Duration::from_millis(400);   // só avisos: fecha logo depois do último
            'device: loop {
                let dev = { let mut s = self.s.lock().unwrap(); s.change = false; s.device.clone() };
                let opened = audio::render(dev.as_deref(), event).or_else(|e| if dev.is_some() { audio::render(None, event) } else { Err(e) });
                let (client, out, size) = match opened {
                    Ok(x) => x,
                    Err(e) => {
                        crate::log(&format!("[alto-falante] {e}"));
                        std::thread::sleep(Duration::from_secs(1));
                        let mut s = self.s.lock().unwrap();
                        s.beeps.clear();   // aviso atrasado não serve
                        if s.streams.is_empty() { s.running = false; break; }
                        continue;
                    }
                };
                let _ = client.Start();
                loop {
                    let ok = WaitForSingleObject(event, 300) == WAIT_OBJECT_0;
                    {
                        let mut s = self.s.lock().unwrap();
                        if s.change { let _ = client.Stop(); continue 'device; }
                        if !s.streams.is_empty() { linger = Duration::from_secs(2); }
                        if s.streams.is_empty() && s.beeps.is_empty() {
                            if idle.get_or_insert(Instant::now()).elapsed() > linger { s.running = false; let _ = client.Stop(); break 'device; }
                        } else { idle = None; }
                    }
                    let Ok(used) = client.GetCurrentPadding() else { std::thread::sleep(Duration::from_millis(200)); continue 'device };
                    let n = size - used;
                    if !ok || n == 0 { continue; }
                    let Ok(p) = out.GetBuffer(n) else { continue 'device };
                    let pcm = std::slice::from_raw_parts_mut(p as *mut f32, n as usize * 2);
                    pcm.fill(0.0);
                    {
                        let mut s = self.s.lock().unwrap();
                        for s in s.streams.values_mut() { s.pull(pcm); }
                        s.beeps.retain_mut(|b| {
                            for (i, f) in pcm.chunks_exact_mut(2).enumerate() { let v = sfx::sample(b.0, b.1, b.2 + i); f[0] += v; f[1] += v; }
                            b.2 += n as usize;
                            b.2 < sfx::len(b.0)
                        });
                    }
                    for v in pcm.iter_mut() { *v = soft(*v); }
                    let _ = out.ReleaseBuffer(n, 0);
                }
            }
            let _ = CloseHandle(event);
        }
    }
}

/// Volume acima do máximo não vira chiado: dobra suave perto do limite.
fn soft(v: f32) -> f32 { let a = v.abs(); if a <= 0.9 { v } else { v.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh()) } }

impl Stream {
    fn pull(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let have = self.buf.len() / 2;
        if !self.playing {
            if (have as f64) < self.target { return; }
            self.playing = true;
            self.now = 0.0;
        }
        // Folga crescendo ou acabando: toca 0,5% mais rápido ou devagar (ninguém percebe) até acertar.
        let err = (have as f64 - self.target) / 48.0;
        let speed = 1.0 + (err / 4000.0).clamp(-0.005, 0.005);
        for i in 0..frames {
            let k = self.pos as usize * 2;
            if k + 3 >= self.buf.len() {
                // Faltou som: para e junta uma folga maior antes de voltar.
                self.playing = false;
                self.gaps += 1;
                self.target = (self.target + 48.0 * 15.0).min(48.0 * 250.0);
                self.buf.clear();
                self.pos = 0.0;
                return;
            }
            let f = self.pos.fract() as f32;
            self.now += (self.volume - self.now) * 0.004;
            for c in 0..2 {
                let v = (self.buf[k + c] * (1.0 - f) + self.buf[k + 2 + c] * f) * self.now;
                self.peak = self.peak.max(v.abs());
                out[i * 2 + c] += v;
            }
            self.pos += speed;
        }
        let used = self.pos as usize;
        self.buf.drain(..used * 2);
        self.pos -= used as f64;
    }
}
