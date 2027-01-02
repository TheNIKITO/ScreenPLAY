//! O som que vai junto com a transmissão: o PC inteiro menos o Discord e o próprio ScreenPLAY, só o programa da janela, ou o microfone (com a câmera).
use super::{audio, opus, program};
use crate::net::rtc::AudioFrame;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::CloseHandle,
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Diagnostics::ToolHelp::*,
            Threading::{AvSetMmThreadCharacteristicsW, GetCurrentProcessId},
        },
    },
    core::{Interface, Result, w},
};

const SKIP: [&str; 4] = ["discord.exe", "discordptb.exe", "discordcanary.exe", "screenplay.exe"];
const TICK: usize = 480;   // 10 ms

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound { Computer, Window(isize), /** pid */ Program(u32) }

pub type OnAudio = Arc<dyn Fn(Arc<AudioFrame>) + Send + Sync>;

struct Cap { pipe: Option<(IAudioClient, IAudioCaptureClient)>, /** microfone de mentira (testes): quantas amostras já deu */ tone: Option<u64>, ring: VecDeque<f32>, primed: bool }
unsafe impl Send for Cap {}
impl Drop for Cap { fn drop(&mut self) { if let Some(p) = &self.pipe { unsafe { let _ = p.0.Stop(); } } } }

impl Cap {
    fn new(pid: u32) -> Result<Cap> { Ok(Cap { pipe: Some(audio::capture_process(pid)?), tone: None, ring: VecDeque::new(), primed: false }) }
    /// Nos testes nunca abre o microfone de verdade: um apito de 440 Hz no lugar.
    fn mic(id: &str) -> Result<Cap> {
        #[cfg(feature = "teste")]
        if std::env::var("SP_CAMERA_REAL").as_deref() != Ok("sim") { return if id.contains("quebrado") { Err(windows::Win32::Foundation::E_FAIL.into()) } else { Ok(Cap { pipe: None, tone: Some(0), ring: VecDeque::new(), primed: false }) }; }
        Ok(Cap { pipe: Some(audio::microphone(id)?), tone: None, ring: VecDeque::new(), primed: false })
    }
    /// Puxa o que o Windows juntou desde a última vez.
    fn pump(&mut self) -> Result<()> {
        if let Some(n) = &mut self.tone {   // o que cabe em 10 ms
            for _ in 0..TICK { let s = (*n as f32 * 440.0 / 48000.0 * std::f32::consts::TAU).sin() * 0.25; self.ring.extend([s, s]); *n += 1; }
        }
        let Some((_, read)) = &self.pipe else { return Ok(()) };
        unsafe {
            while read.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                read.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let len = n as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { self.ring.extend(std::iter::repeat_n(0.0, len)); }
                else { self.ring.extend(std::slice::from_raw_parts(p as *const f32, len)); }
                read.ReleaseBuffer(n)?;
            }
        }
        // Ficou para trás (mais de 125 ms): joga fora o velho, para o som não atrasar em relação à imagem.
        if self.ring.len() > 48000 * 2 / 8 { let keep = 48000 * 2 / 25; let n = self.ring.len() - keep; self.ring.drain(..n & !1); }
        Ok(())
    }
    fn mix(&mut self, out: &mut [f32]) {
        if !self.primed { if self.ring.len() < TICK * 4 { return; } self.primed = true; }   // 20 ms de folga
        let n = out.len().min(self.ring.len());
        for (o, s) in out.iter_mut().zip(self.ring.drain(..n)) { *o += s; }
        if n < out.len() { self.primed = false; }
    }
}

pub struct AudioOut { stop: Arc<AtomicBool>, threads: Vec<std::thread::JoinHandle<()>> }

impl AudioOut {
    /// `false` em `works` quer dizer que este Windows não tem a captura por programa.
    pub fn works() -> bool {
        static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *OK.get_or_init(|| std::thread::spawn(|| unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); audio::capture_process(GetCurrentProcessId()).is_ok() }).join().unwrap_or(false))
    }

    /// Dá para pegar o som deste programa? (chamar de uma thread com COM)
    pub fn hears(pid: u32) -> bool { pid != 0 && audio::capture_process(pid).is_ok() }
    /// O microfone, junto com a câmera. `Err` = o Windows não abriu.
    pub fn mic(id: &str, out: OnAudio) -> Result<AudioOut> {
        let caps = Arc::new(Mutex::new(HashMap::from([(0, Cap::mic(id)?)])));
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        Ok(AudioOut { stop, threads: std::thread::Builder::new().name("microfone".into()).stack_size(512 << 10).spawn(move || run(&s, &caps, out)).into_iter().collect() })
    }
    pub fn start(sound: Sound, out: OnAudio) -> AudioOut {
        let stop = Arc::new(AtomicBool::new(false));
        let caps: Arc<Mutex<HashMap<u32, Cap>>> = Arc::default();
        let mut threads = vec![];
        let (s, c) = (stop.clone(), caps.clone());
        threads.extend(std::thread::Builder::new().name("som-apps".into()).stack_size(256 << 10).spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            let mut failed = HashSet::new();
            let mut again = Instant::now();
            while !s.load(Ordering::Relaxed) {
                if Instant::now() >= again { refresh(sound, &c, &mut failed); again = Instant::now() + Duration::from_secs(2); }
                std::thread::sleep(Duration::from_millis(100));
            }
        }).ok());
        let s = stop.clone();
        threads.extend(std::thread::Builder::new().name("som".into()).stack_size(512 << 10).spawn(move || run(&s, &caps, out)).ok());
        AudioOut { stop, threads }
    }
}
/// Os microfones para escolher.
pub fn mics() -> Vec<(String, String)> {
    #[cfg(feature = "teste")]
    if std::env::var("SP_CAMERA_REAL").as_deref() != Ok("sim") { return std::env::var("SP_MIC").unwrap_or_default().split(';').filter(|s| !s.is_empty()).map(|s| (format!("falso-{s}"), s.to_string())).collect(); }
    audio::microphones()
}
impl Drop for AudioOut {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) { let _ = t.join(); }
    }
}

fn run(stop: &AtomicBool, caps: &Mutex<HashMap<u32, Cap>>, out: OnAudio) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
    }
    let Some(mut enc) = opus::Encoder::new(160_000) else { return };
    let mut start = Instant::now();
    let mut tick = 0u64;
    let mut pcm = vec![0f32; opus::FRAME * 2];
    let mut half = 0usize;
    let mut ts48 = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let due = start + Duration::from_millis((tick + 1) * 10);
        let now = Instant::now();
        if due > now { std::thread::sleep(due - now); }
        else if now - due > Duration::from_millis(500) {          // o PC dormiu
            ts48 += (now - due).as_millis() as u64 / 20 * opus::FRAME as u64;
            start = now; tick = 0;
        }
        tick += 1;
        let part = &mut pcm[half * TICK * 2..(half + 1) * TICK * 2];
        part.fill(0.0);
        {
            let mut c = caps.lock().unwrap();
            c.retain(|_, c| c.pump().is_ok());
            for c in c.values_mut() { c.mix(part); }
        }
        half += 1;
        if half < 2 { continue; }
        half = 0;
        for s in &mut pcm { *s = s.clamp(-1.0, 1.0); }
        let data = enc.encode(&pcm);
        out(Arc::new(AudioFrame { at: Instant::now(), ts48, data: data.into() }));
        ts48 += opus::FRAME as u64;
    }
}

/// Abre a captura dos programas que começaram a fazer som e fecha a dos que pararam.
fn refresh(sound: Sound, caps: &Mutex<HashMap<u32, Cap>>, failed: &mut HashSet<u32>) {
    let wanted: HashSet<u32> = match sound {
        Sound::Window(h) => HashSet::from([program::of(h)]),
        Sound::Program(pid) => HashSet::from([pid]),
        Sound::Computer => {
            let (procs, with_sound) = (processes(), sessions().unwrap_or_default());
            let me = unsafe { GetCurrentProcessId() };
            let up = |pid: u32| std::iter::successors(Some(pid), |p| procs.get(p).map(|x| x.0)).take(32).skip(1).take_while(|p| *p > 0).collect::<Vec<_>>();
            let skip = |pid: u32| [pid].into_iter().chain(up(pid)).any(|p| p == me || procs.get(&p).is_some_and(|x| SKIP.contains(&x.1.as_str())));
            with_sound.iter().copied().filter(|p| procs.contains_key(p) && !skip(*p) && !up(*p).iter().any(|a| with_sound.contains(a) && !skip(*a))).collect()
        }
    };
    caps.lock().unwrap().retain(|p, _| wanted.contains(p));
    failed.retain(|p| wanted.contains(p));
    for p in wanted {
        if failed.contains(&p) || caps.lock().unwrap().contains_key(&p) { continue; }
        match Cap::new(p) {
            Ok(c) => { crate::log(&format!("[som] capturando o programa {p}")); caps.lock().unwrap().insert(p, c); }
            Err(e) => { crate::log(&format!("[som] programa {p}: {e}")); failed.insert(p); }
        }
    }
}

/// pid → (pai, nome em minúsculas)
fn processes() -> HashMap<u32, (u32, String)> {
    let mut m = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return m };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(260);
            m.insert(e.th32ProcessID, (e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    m
}

/// Programas com som aberto em qualquer saída.
fn sessions() -> Result<HashSet<u32>> {
    let mut out = HashSet::new();
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devs = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in 0..devs.GetCount()? {
            let Ok(list) = devs.Item(d).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for i in 0..list.GetCount()? {
                let Ok(c) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                if c.GetState().is_ok_and(|s| s == AudioSessionStateExpired) { continue; }
                if let Ok(p) = c.GetProcessId() { if p != 0 { out.insert(p); } }
            }
        }
    }
    Ok(out)
}
