//! Transmissão de um monitor ou janela: captura → converte na placa → codifica → entrega.
//! Cada "camada" é um codificador: normalmente uma só serve para todos que assistem. Só abre outra
//! se alguém tem internet bem mais lenta ou não consegue abrir HEVC.
use super::{camera, capture::{Capture, Source}, encode::Encoder, gpu::{self, Gpu, Scaler}, present::{Presenter, Slot}, program::Poster};
use crate::net::rtc::{Codec, VideoFrame};
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, RECT},
        Graphics::{Direct3D11::*, Dxgi::Common::{DXGI_COLOR_SPACE_TYPE, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_NV12}},
        System::{Com::{COINIT_MULTITHREADED, CoInitializeEx}, Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW}},
    },
    core::{Result, w},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LayerId { pub codec: Codec, /** internet lenta: metade dos quadros */ pub low: bool, /** para o OBS deste PC: qualidade cheia, sem depender da internet de ninguém */ pub local: bool }

#[derive(Clone, Copy, Debug)]
pub struct Quality { pub w: u32, pub h: u32, pub fps: u32 }

#[derive(Default)]
struct Control { layers: HashMap<LayerId, u32>, keys: Vec<LayerId>, fresh: bool, stop: bool, gone: bool, size: (u32, u32), frames: u64, error: Option<String>, hardware: Option<bool>, load: f32 }

struct Shared { c: Mutex<Control>, wake: Condvar }

pub type OnFrame = Arc<dyn Fn(LayerId, Arc<VideoFrame>) + Send + Sync>;
/// Avisa (de outra thread) que chegou a primeira imagem, que a captura acabou ou que o codificador mudou.
pub type OnNote = Arc<dyn Fn() + Send + Sync>;
/// O quadrinho com a minha própria tela: pequeno e a 5 imagens por segundo.
const PREVIEW: (u32, u32) = (480, 300);
const PREVIEW_EVERY: Duration = Duration::from_millis(200);
/// A câmera é a minha cara mexendo: 5 por segundo ficaria estranho, e ela pequena custa quase nada.
const CAMERA_EVERY: Duration = Duration::from_millis(33);
/// Todos os vídeos contam o tempo do mesmo ponto: recomeçar uma captura não faz o relógio da transmissão voltar.
fn epoch() -> Instant { static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); *T.get_or_init(Instant::now) }

pub struct VideoOut { sh: Arc<Shared>, thread: Option<std::thread::JoinHandle<()>> }

impl VideoOut {
    pub fn start(track: usize, source: Source, q: Quality, out: OnFrame, preview: Option<Arc<Slot>>) -> VideoOut { Self::open(track, source, q, out, preview, Arc::new(|| {})) }
    pub fn open(track: usize, source: Source, q: Quality, out: OnFrame, preview: Option<Arc<Slot>>, note: OnNote) -> VideoOut {
        epoch();
        let sh = Arc::new(Shared { c: Mutex::default(), wake: Condvar::new() });
        let s = sh.clone();
        let thread = std::thread::Builder::new().name(format!("tela{track}")).stack_size(512 << 10).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                // O Windows dá preferência a esta thread, para o jogo aberto não travar a transmissão.
                let mut task = 0;
                let mm = AvSetMmThreadCharacteristicsW(w!("Capture"), &mut task);
                if let Err(e) = run(&s, track, source, q, out, preview, &note) {
                    crate::log(&format!("[tela{track}] {e}"));
                    s.c.lock().unwrap().error = Some(e.message());
                }
                if let Ok(h) = mm { let _ = AvRevertMmThreadCharacteristics(h); }
            }
            s.c.lock().unwrap().gone = true;
            note();
        }).ok();
        if thread.is_none() { sh.c.lock().unwrap().gone = true; }
        VideoOut { sh, thread }
    }
    /// Quais camadas são necessárias agora e com quantos bits por segundo.
    pub fn set_layers(&self, l: HashMap<LayerId, u32>) { self.sh.c.lock().unwrap().layers = l; self.sh.wake.notify_all(); }
    pub fn key(&self, l: LayerId) {
        let mut c = self.sh.c.lock().unwrap();
        if !c.keys.contains(&l) { c.keys.push(l); }
        self.sh.wake.notify_all();
    }
    /// A janela fechou, o monitor sumiu ou a placa deu erro.
    pub fn gone(&self) -> bool { self.sh.c.lock().unwrap().gone }
    pub fn size(&self) -> (u32, u32) { self.sh.c.lock().unwrap().size }
    pub fn frames(&self) -> u64 { self.sh.c.lock().unwrap().frames }
    /// Por que acabou. `None` = a janela fechou ou o monitor saiu (não foi defeito).
    pub fn error(&self) -> Option<String> { self.sh.c.lock().unwrap().error.clone() }
    /// Codificando na placa (`true`) ou no processador. `None` = ninguém assistiu ainda.
    pub fn hardware(&self) -> Option<bool> { self.sh.c.lock().unwrap().hardware }
    /// No processador: quanto do tempo de cada quadro a codificação toma (perto de 1 = não está dando conta).
    pub fn load(&self) -> f32 { self.sh.c.lock().unwrap().load }
}
impl Drop for VideoOut {
    fn drop(&mut self) {
        self.sh.c.lock().unwrap().stop = true;
        self.sh.wake.notify_all();
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

struct Layer { enc: Encoder, at: Instant }

/// De onde vêm as imagens: da tela, da câmera, ou o cartão de quem manda só o áudio.
enum Eye { Screen(Capture), Cam(camera::Tap), Card(Poster) }
struct Look { tex: ID3D11Texture2D, size: (u32, u32), at: Instant, space: DXGI_COLOR_SPACE_TYPE, /** segura a imagem até acabar de usar */ _hold: Hold }
#[allow(dead_code)]
enum Hold { Screen(super::capture::Grab), Cam(Arc<camera::Shot>), Nothing }
impl Eye {
    fn open(gpu: &Gpu, source: Source, fps: u32, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Eye> {
        Ok(match source { Source::Camera(n) => Eye::Cam(camera::Tap::new(camera::find(n).ok_or(windows::core::Error::from(E_FAIL))?, wake)), Source::Sound(pid) => { let p = Poster::new(gpu, pid)?; wake(); Eye::Card(p) } s => Eye::Screen(Capture::start(gpu, s, fps, wake)?) })
    }
    fn take(&mut self) -> Option<Look> {
        match self {
            Eye::Screen(c) => c.take().map(|g| Look { tex: g.tex.clone(), size: g.size, at: g.at, space: DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, _hold: Hold::Screen(g) }),
            Eye::Cam(c) => c.take().map(|s| Look { tex: s.tex.clone(), size: s.size, at: s.at, space: s.space, _hold: Hold::Cam(s) }),
            Eye::Card(c) => c.take().map(|tex| Look { tex, size: super::program::SIZE, at: Instant::now(), space: DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, _hold: Hold::Nothing }),
        }
    }
    fn gone(&self) -> bool { match self { Eye::Screen(c) => c.gone(), Eye::Cam(c) => c.gone(), Eye::Card(c) => c.gone() } }
}

/// Tamanho do vídeo: cabe na qualidade escolhida, sem aumentar, com lados pares.
fn output_size(src: (u32, u32), q: Quality) -> (u32, u32) {
    let k = (q.w as f64 / src.0 as f64).min(q.h as f64 / src.1 as f64).min(1.0);
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(64);
    (even(src.0 as f64 * k), even(src.1 as f64 * k))
}

fn run(sh: &Arc<Shared>, track: usize, source: Source, q: Quality, out: OnFrame, preview: Option<Arc<Slot>>, note: &OnNote) -> Result<()> {
    let gpu = Gpu::get()?;
    let s = sh.clone();
    let mut cap = Eye::open(&gpu, source, q.fps, Arc::new(move || { s.c.lock().unwrap().fresh = true; s.wake.notify_all(); }))?;
    let every = if matches!(source, Source::Camera(_)) { CAMERA_EVERY } else { PREVIEW_EVERY };
    let period = Duration::from_secs_f64(1.0 / q.fps as f64);
    let t0 = Instant::now();
    let mut due = t0;                         // hora ideal do próximo quadro
    let mut pool: Vec<ID3D11Texture2D> = vec![];
    let mut next = 0usize;
    let mut size = (0u32, 0u32);
    let mut scaler: Option<(Scaler, DXGI_COLOR_SPACE_TYPE)> = None;
    let mut layers: HashMap<LayerId, Layer> = HashMap::new();
    let mut opening: HashMap<LayerId, mpsc::Receiver<Result<Encoder>>> = HashMap::new();
    let mut last: Option<(ID3D11Texture2D, Instant)> = None;
    let mut sent = t0;                        // quando mandei o último quadro
    let mut still = 0u32;                     // quantas vezes repeti a imagem parada
    let mut resize_since: Option<Instant> = None;
    let mut fails = 0;
    let mut broke = 0;                        // quantas vezes o codificador da placa caiu no meio
    let mut show = preview.map(|s| Presenter::new(&gpu, &s, PREVIEW));
    let mut card = if matches!(source, Source::Sound(_)) { 2 } else { 0 };   // o cartão é uma imagem só: mostra mais duas vezes, para os dois lados da superfície ficarem prontos
    let (mut shown, mut stale) = (t0, false); // prévia: quando mostrei e se já tem imagem mais nova
    let mut calm = t0;                        // sem ninguém assistindo, só olha a tela de novo nesta hora
    let mut odd = false;                      // a camada lenta leva um quadro sim, um não

    loop {
        // Espera: imagem nova, pedido de quadro completo, ou a hora de repetir a imagem parada.
        let (want, keys, fresh) = {
            // Tela parada: repete alguns quadros seguidos (a imagem vai ficando perfeita) e depois só um por segundo.
            // A primeira repetição espera um pouco mais que um quadro: numa tela em movimento, a imagem nova já está chegando.
            let wait = match still { _ if last.is_none() => period * 30, 0 => period * 5 / 2, 1..12 => period, _ => Duration::from_secs(1) };
            let until = sent + wait;
            let mut c = sh.c.lock().unwrap();
            loop {
                if c.stop { return Ok(()); }
                let now = Instant::now();
                // Ninguém assistindo: só a prévia, 5 imagens por segundo, para não gastar à toa.
                let nobody = c.layers.is_empty();
                if c.fresh && (!nobody || now >= calm) || !c.keys.is_empty() { break; }
                let until = if !nobody { until } else if c.fresh || stale { calm } else { now + Duration::from_secs(1) };
                if now >= until { break; }
                c = sh.wake.wait_timeout(c, until - now).unwrap().0;
            }
            c.frames += 1;
            (c.layers.clone(), std::mem::take(&mut c.keys), std::mem::take(&mut c.fresh))
        };
        if cap.gone() { return Ok(()); }
        calm = Instant::now() + every;

        // Ritmo certo: monitor rápido entrega imagem cedo demais; espera a hora e pega a mais nova.
        let now = Instant::now();
        if fresh {
            if now + period / 2 < due { std::thread::sleep(due - period / 2 - now); sh.c.lock().unwrap().fresh = false; }
            if now > due + period { due = now; }
            due += period;
        }

        let grab = if fresh { cap.take() } else { None };
        if let Some(g) = grab {
            // A janela mudou de tamanho: espera ela sossegar antes de refazer os codificadores.
            let wanted = output_size(g.size, q);
            let settled = match resize_since { _ if size == (0, 0) => true, Some(t) => t.elapsed() > Duration::from_millis(350), None => false };
            if wanted != size { resize_since.get_or_insert(Instant::now()); } else { resize_since = None; }
            if wanted != size && settled {
                size = wanted;
                resize_since = None;
                layers.clear();
                opening.clear();
                pool = (0..5).map(|_| gpu.texture(size.0, size.1, DXGI_FORMAT_NV12, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0), Default::default())).collect::<Result<_>>()?;
                scaler = None;
                sh.c.lock().unwrap().size = size;
                if last.is_none() { note(); }
            }
            let tex_size = { let mut d = Default::default(); unsafe { g.tex.GetDesc(&mut d) }; (d.Width, d.Height) };
            if scaler.as_ref().is_none_or(|(s, c)| s.input != tex_size || s.output != size || *c != g.space) { scaler = Some((Scaler::between(&gpu, tex_size, size, g.space, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709)?, g.space)); }
            next = (next + 1) % pool.len();
            let src = RECT { left: 0, top: 0, right: g.size.0.min(tex_size.0) as i32, bottom: g.size.1.min(tex_size.1) as i32 };
            scaler.as_mut().unwrap().0.run(&g.tex, 0, src, &pool[next], gpu::fit((src.right as u32, src.bottom as u32), size))?;
            stale = true;
            last = Some((pool[next].clone(), g.at.max(last.as_ref().map_or(t0, |l| l.1 + Duration::from_millis(1)))));
            still = 0;
        } else if let Some(l) = &mut last {
            if keys.is_empty() && sent.elapsed() < period.mul_f32(0.8) { continue; }
            l.1 = Instant::now();
            still += 1;
        } else {   // nenhuma imagem ainda: guarda os pedidos para a primeira
            if !keys.is_empty() { sh.c.lock().unwrap().keys.extend(keys); std::thread::sleep(period); }
            continue;
        }

        let (tex, at) = last.as_ref().unwrap();
        if let Some(p) = show.as_mut().filter(|_| stale && shown.elapsed() >= every.mul_f32(0.9)) {
            (shown, stale) = (Instant::now(), card > 0);
            card = card.max(1) - 1;
            if let Err(e) = p.show(tex, 0, size) { crate::log(&format!("[tela{track}] prévia: {e}")); show = None; }
        }
        sent = Instant::now();
        odd = !odd;
        layers.retain(|id, _| want.contains_key(id));
        opening.retain(|id, _| want.contains_key(id));
        for (id, bitrate) in &want {
            let mut key = keys.contains(id);
            if !layers.contains_key(id) {
                // Abrir um codificador leva uns 100 ms: em outra thread, para não engasgar quem já está assistindo.
                let ready = opening.entry(*id).or_insert_with(|| {
                    let soft = broke >= 3 && id.codec == Codec::H264;
                    let ((tx, rx), id, bitrate, gpu, s, o) = (mpsc::channel(), *id, *bitrate, gpu.clone(), sh.clone(), out.clone());
                    let on = Arc::new(move |p: super::encode::Packet| {
                        let ts90 = (p.at.saturating_duration_since(epoch()).as_micros() as u64) * 9 / 100;
                        o(id, Arc::new(VideoFrame { track, codec: id.codec, key: p.key, at: p.at, ts90, data: p.data }));
                    });
                    let fps = if id.low { q.fps.min(30) } else { q.fps };
                    let _ = std::thread::Builder::new().name("abrindo".into()).stack_size(512 << 10).spawn(move || {
                        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                        let e = Encoder::with(&gpu, id.codec, size, fps, bitrate, on, soft);
                        if e.is_err() { std::thread::sleep(Duration::from_millis(400)); }   // a placa pode estar cheia por um instante: tenta de novo com calma
                        let _ = tx.send(e);
                        s.c.lock().unwrap().keys.push(id);
                        s.wake.notify_all();
                    });
                    rx
                }).try_recv();
                let e = match ready { Err(mpsc::TryRecvError::Empty) => continue, Err(_) => Err(E_FAIL.into()), Ok(e) => e };
                opening.remove(id);
                match e {
                    Ok(enc) => {
                        let new = { let mut c = sh.c.lock().unwrap(); let old = c.hardware.replace(enc.hardware); old != c.hardware };
                        if new { note(); }
                        crate::log(&format!("[tela{track}] {id:?} {}x{} {} kbps, placa={}", size.0, size.1, bitrate / 1000, enc.hardware));
                        layers.insert(*id, Layer { enc, at: Instant::now() });
                    }
                    Err(e) => { fails += 1; if fails > 5 && layers.is_empty() { return Err(e); } sh.c.lock().unwrap().keys.push(*id); continue; }
                }
                key = true;
            }
            let l = layers.get_mut(id).unwrap();
            if id.low && q.fps > 30 && odd && !key && still == 0 { continue; }   // internet lenta: metade dos quadros, cada um mais nítido
            l.enc.set_bitrate(*bitrate);
            if l.enc.busy() >= 3 && l.at.elapsed() > Duration::from_secs(2) && l.enc.hardware {   // placa atrasada: pula este quadro
                if key { sh.c.lock().unwrap().keys.push(*id); }
                continue;
            }
            let began = Instant::now();
            match l.enc.encode(tex, *at, key) {
                Ok(true) => {
                    fails = 0;
                    if !l.enc.hardware && still == 0 { let k = began.elapsed().as_secs_f32() / period.as_secs_f32(); let mut c = sh.c.lock().unwrap(); c.load += (k - c.load) * 0.05; }
                }
                Ok(false) => if key { sh.c.lock().unwrap().keys.push(*id); },
                Err(e) => { crate::log(&format!("[tela{track}] codificador caiu: {e}")); broke += l.enc.hardware as u32; layers.remove(id); fails += 1; if fails > 5 { return Err(e); } break; }
            }
        }
    }
}
