//! A webcam (Media Foundation): a lista, a prévia do seletor e as imagens que vão para a transmissão.
//! A câmera só abre em um programa por vez. Por isso é uma só para tudo: a mesma que o seletor abriu para a prévia segue
//! aberta para a transmissão, e os links do OBS bebem dela (não abrem outra).
use super::{gpu::Gpu, present::{Presenter, Slot}, video_out::Quality};
use std::{
    sync::{Arc, Mutex, Weak, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL, HANDLE},
        Graphics::{Direct3D11::*, Dxgi::Common::*},
        Media::MediaFoundation::*,
        System::{Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED}, Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW}},
    },
    core::{Error, GUID, Interface, PWSTR, Result, w},
};

/// Uma câmera ou um microfone deste PC.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Dev { pub id: String, pub name: String }

#[derive(Clone, PartialEq, Debug)]
pub enum State { Opening, On { size: (u32, u32), fps: u32 }, /** o que dizer para a pessoa */ Off(String) }

pub const NONE: &str = "Nenhuma câmera encontrada. Confira se ela está ligada no PC.";
const BUSY: &str = "A câmera está sendo usada por outro programa (o OBS, por exemplo). Tire a webcam do OBS (ou feche o programa que está com ela) e tente de novo. Depois, leve a câmera pro OBS pelo botão “Link OBS” da sua prévia.";
const DENIED: &str = "O Windows não deixou usar a câmera. Em Configurações do Windows → Privacidade e segurança → Câmera, ligue “Permitir que aplicativos da área de trabalho acessem a câmera”.";
pub const GONE: &str = "A câmera foi desligada.";
fn why(e: &Error) -> String {
    match e.code() { E_ACCESSDENIED => DENIED.into(), MF_E_NOT_FOUND | MF_E_NO_CAPTURE_DEVICES_AVAILABLE | MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => NONE.into(), _ => BUSY.into() }
}

/// Uma imagem já na placa (NV12) com as cores em que a câmera entrega.
pub struct Shot { pub tex: ID3D11Texture2D, pub size: (u32, u32), pub at: Instant, pub space: DXGI_COLOR_SPACE_TYPE }
unsafe impl Send for Shot {}
unsafe impl Sync for Shot {}

type Wake = Arc<dyn Fn() + Send + Sync>;
struct Shared { state: Mutex<State>, latest: Mutex<Option<Arc<Shot>>>, wakes: Mutex<Vec<(u64, Wake)>>, note: Wake, stop: AtomicBool, shots: AtomicU64, show: Mutex<(u32, Option<Arc<Slot>>)>, source: Mutex<Option<Source>> }
struct Source(IMFMediaSource);
unsafe impl Send for Source {}

/// Soltar = desligar a câmera.
pub struct Camera { pub serial: u32, sh: Arc<Shared> }
static ALL: Mutex<Vec<(u32, Weak<Camera>)>> = Mutex::new(vec![]);
static LAST: AtomicU32 = AtomicU32::new(0);
pub fn find(serial: u32) -> Option<Arc<Camera>> { ALL.lock().unwrap().iter().find(|c| c.0 == serial).and_then(|c| c.1.upgrade()) }

impl Camera {
    /// Volta na hora; `note` avisa (de outra thread) quando abriu, não deu ou foi desligada. `id` vazio = a primeira.
    pub fn open(id: &str, q: Quality, preview: Option<Arc<Slot>>, note: Wake) -> Arc<Camera> {
        let serial = LAST.fetch_add(1, Relaxed) + 1;
        let sh = Arc::new(Shared { state: Mutex::new(State::Opening), latest: Mutex::default(), wakes: Mutex::default(), note, stop: AtomicBool::new(false), shots: AtomicU64::new(0), show: Mutex::new((1, preview)), source: Mutex::new(None) });
        let (s, id) = (sh.clone(), id.to_string());
        let t = std::thread::Builder::new().name("câmera".into()).stack_size(512 << 10).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let mut task = 0;
                let mm = AvSetMmThreadCharacteristicsW(w!("Capture"), &mut task);
                let mf = Mf::new();   // até depois de a câmera desligar
                let r = run(&s, &id, q);
                if let Some(x) = s.source.lock().unwrap().take() { let _ = x.0.Shutdown(); }
                drop(mf);
                if let Ok(h) = mm { let _ = AvRevertMmThreadCharacteristics(h as HANDLE); }
                if s.stop.load(Relaxed) { return; }
                let was = matches!(*s.state.lock().unwrap(), State::On { .. });
                let text = match r { _ if was => GONE.into(), Ok(()) => GONE.into(), Err(e) => { crate::log(&format!("[câmera] {e}")); why(&e) } };
                *s.state.lock().unwrap() = State::Off(text);
            }
            s.wake();
        });
        if t.is_err() { *sh.state.lock().unwrap() = State::Off("Não consegui abrir a câmera.".into()); }
        let c = Arc::new(Camera { serial, sh });
        let mut all = ALL.lock().unwrap();
        all.retain(|c| c.1.strong_count() > 0);
        all.push((serial, Arc::downgrade(&c)));
        c
    }
    pub fn state(&self) -> State { self.sh.state.lock().unwrap().clone() }
    pub fn on(&self) -> bool { matches!(*self.sh.state.lock().unwrap(), State::On { .. }) }
    pub fn shots(&self) -> u64 { self.sh.shots.load(Relaxed) }
    /// Onde aparece a prévia grande do seletor (`None` = em lugar nenhum: a transmissão tem a dela).
    pub fn show(&self, s: Option<Arc<Slot>>) { let mut x = self.sh.show.lock().unwrap(); x.0 += 1; x.1 = s; }
}
impl Drop for Camera {
    fn drop(&mut self) {
        self.sh.stop.store(true, Relaxed);
        // Ela pode estar parada esperando a próxima imagem: desligar por fora acorda a thread, que termina sozinha.
        if let Some(s) = self.sh.source.lock().unwrap().take() { let _ = unsafe { s.0.Shutdown() }; }
    }
}
impl Shared {
    fn wake(&self) { (self.note)(); for w in self.wakes.lock().unwrap().iter() { (w.1)(); } }
    fn give(&self, s: Shot) { *self.latest.lock().unwrap() = Some(Arc::new(s)); self.shots.fetch_add(1, Relaxed); for w in self.wakes.lock().unwrap().iter() { (w.1)(); } }
}

/// As imagens da câmera para quem transmite (o par da `Capture` das telas).
pub struct Tap { cam: Arc<Camera>, id: u64, seen: u64 }
impl Tap {
    pub fn new(cam: Arc<Camera>, wake: Wake) -> Tap {
        static N: AtomicU64 = AtomicU64::new(0);
        let id = N.fetch_add(1, Relaxed);
        cam.sh.wakes.lock().unwrap().push((id, wake.clone()));
        wake();   // já pode ter uma imagem pronta
        Tap { cam, id, seen: 0 }
    }
    pub fn take(&mut self) -> Option<Arc<Shot>> {
        let n = self.cam.shots();
        if n == self.seen { return None; }
        self.seen = n;
        self.cam.sh.latest.lock().unwrap().clone()
    }
    pub fn gone(&self) -> bool { matches!(*self.cam.sh.state.lock().unwrap(), State::Off(_)) }
}
impl Drop for Tap { fn drop(&mut self) { self.cam.sh.wakes.lock().unwrap().retain(|w| w.0 != self.id); } }

// ---------------- a lista ----------------
/// O Media Foundation ligado só enquanto é usado: parado, o app não carrega nada dele.
struct Mf;
impl Mf { fn new() -> Result<Mf> { unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE)?; } Ok(Mf) } }
impl Drop for Mf { fn drop(&mut self) { unsafe { let _ = MFShutdown(); } } }

fn devices() -> Result<Vec<(Dev, IMFActivate)>> {
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 1)?;
        let a = a.unwrap();
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&a, &mut p, &mut n)?;
        let mut out = vec![];
        for i in 0..n as usize {
            let Some(x) = (*p.add(i)).take() else { continue };
            let text = |k: &GUID| { let (mut s, mut n) = (PWSTR::null(), 0); if x.GetAllocatedString(k, &mut s, &mut n).is_err() { return String::new(); } let t = s.to_string().unwrap_or_default(); CoTaskMemFree(Some(s.0 as _)); t };
            let d = Dev { id: text(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK), name: text(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).trim().to_string() };
            out.push((d, x));
        }
        CoTaskMemFree(Some(p as _));
        Ok(out)
    }
}
/// As câmeras ligadas. Chamar fora da thread da janela (o Windows pode demorar).
pub fn list() -> Vec<Dev> {
    #[cfg(feature = "teste")]
    if !fake::real() { return fake::list(); }
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(_mf) = Mf::new() else { return vec![] };
    let mut l: Vec<Dev> = devices().unwrap_or_default().into_iter().map(|d| d.0).collect();
    for (i, d) in l.iter_mut().enumerate() { if d.name.is_empty() { d.name = format!("Câmera {}", i + 1); } }
    l
}

// ---------------- a captura ----------------
/// Um jeito que a câmera sabe entregar: tamanho, quadros por segundo e formato.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mode { i: u32, w: u32, h: u32, fps: f64, cost: u32 }
/// O modo mais perto da qualidade pedida — a mesma conta do Chromium: a soma das diferenças de largura, altura e quadros.
/// Empatou: o que dá menos trabalho (sem JPEG para abrir).
fn choose(l: &[Mode], q: Quality) -> Option<Mode> {
    let off = |a: f64, b: f64| (a - b).abs() / a.max(b).max(1.0);
    let far = |m: &Mode| off(m.w as f64, q.w as f64) + off(m.h as f64, q.h as f64) + off(m.fps, q.fps as f64);
    l.iter().copied().min_by(|a, b| (far(a) * 1000.0).round().total_cmp(&(far(b) * 1000.0).round()).then(a.cost.cmp(&b.cost)))
}
fn pair(t: &IMFMediaType, k: &GUID) -> (u32, u32) { let v = unsafe { t.GetUINT64(k) }.unwrap_or(0); ((v >> 32) as u32, v as u32) }
#[allow(non_upper_case_globals)]   // nomes do Windows
fn modes(r: &IMFSourceReader) -> Vec<Mode> {
    let mut out = vec![];
    for i in 0..1000 {
        let Ok(t) = (unsafe { r.GetNativeMediaType(VIDEO, i) }) else { break };
        let ((w, h), (n, d)) = (pair(&t, &MF_MT_FRAME_SIZE), pair(&t, &MF_MT_FRAME_RATE));
        let sub = unsafe { t.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or_default();
        let cost = match sub { MFVideoFormat_NV12 => 0, MFVideoFormat_YUY2 | MFVideoFormat_UYVY | MFVideoFormat_I420 => 1, MFVideoFormat_MJPG => 2, MFVideoFormat_H264 => 4, _ => 3 };
        if w >= 2 && h >= 2 { out.push(Mode { i, w, h, fps: n as f64 / d.max(1) as f64, cost }); }
    }
    out
}
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Depois desse tempo sem a primeira imagem, a câmera travou (ou outro programa está com ela).
const FIRST: Duration = Duration::from_secs(8);

fn run(sh: &Arc<Shared>, id: &str, q: Quality) -> Result<()> {
    let gpu = Gpu::get()?;
    let mut up = Upload { gpu: gpu.clone(), ring: vec![], next: 0, size: (0, 0), show: None, turn: 0 };
    #[cfg(feature = "teste")]
    if !fake::real() { return fake::run(sh, id, q, &mut up); }
    // A câmera de antes pode estar terminando de desligar (parei de transmitir e já abri de novo): insiste um pouco.
    let mut tries = 0;
    loop {
        let r = devices().and_then(|l| {
            let i = l.iter().position(|d| !id.is_empty() && d.0.id == id).unwrap_or(0);
            let d = l.get(i).ok_or(Error::from(MF_E_NOT_FOUND))?;
            read(sh, unsafe { d.1.ActivateObject()? }, q, &mut up, false)
        });
        tries += 1;
        if r.is_err() { if let Some(x) = sh.source.lock().unwrap().take() { let _ = unsafe { x.0.Shutdown() }; } }   // não segura a que não deu certo
        match r {
            Err(e) if tries < 6 && !sh.stop.load(Relaxed) && matches!(*sh.state.lock().unwrap(), State::Opening) && why(&e) == BUSY => { crate::log(&format!("[câmera] {e} (tentativa {tries})")); std::thread::sleep(Duration::from_millis(400)); }
            r => return r,
        }
    }
}
/// `pace`: a fonte é um arquivo (testes), que entrega tudo de uma vez.
fn read(sh: &Arc<Shared>, source: IMFMediaSource, q: Quality, up: &mut Upload, pace: bool) -> Result<()> {
    unsafe {
        *sh.source.lock().unwrap() = Some(Source(source.clone()));
        let mut a = None;
        MFCreateAttributes(&mut a, 2)?;
        let a = a.unwrap();
        a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;   // abre JPEG e troca YUY2 por NV12
        // Sem `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS`: o abridor de JPEG da placa (NVIDIA) falha no primeiro quadro.
        let r = MFCreateSourceReaderFromMediaSource(&source, &a)?;
        let _ = r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        r.SetStreamSelection(VIDEO, true)?;
        let m = choose(&modes(&r), q).ok_or(Error::from(MF_E_NOT_FOUND))?;
        let native = r.GetNativeMediaType(VIDEO, m.i)?;
        if let Ok(x) = r.cast::<IMFSourceReaderEx>() { x.SetNativeMediaType(VIDEO, &native)?; }
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        r.SetCurrentMediaType(VIDEO, None, &t)?;
        let (mut size, mut stride, mut space) = layout(&r)?;
        crate::log(&format!("[câmera] {}x{} a {:.0} (modo {} de {}), {space:?}", size.0, size.1, m.fps, m.i, modes(&r).len()));
        let (born, mut first) = (Instant::now(), None);
        while !sh.stop.load(Relaxed) {
            let (mut flags, mut ts, mut s) = (0, 0, None);
            r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut s))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 { return Ok(()); }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 { (size, stride, space) = layout(&r)?; }
            let Some(s) = s else { if first.is_none() && born.elapsed() > FIRST { return Err(E_FAIL.into()); } continue };
            if pace { let t0 = *first.get_or_insert_with(|| Instant::now() - Duration::from_nanos(ts.max(0) as u64 * 100)); std::thread::sleep((t0 + Duration::from_nanos(ts.max(0) as u64 * 100)).saturating_duration_since(Instant::now())); }
            else { first.get_or_insert_with(Instant::now); }
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n))?;
            let done = if n as usize >= stride as usize * size.1 as usize * 3 / 2 { up.push(sh, std::slice::from_raw_parts(p, n as usize), size, stride, space, m.fps.round() as u32) } else { Ok(()) };
            let _ = b.Unlock();
            done?;
        }
        Ok(())
    }
}
/// Tamanho, largura de cada linha na memória e as cores (as câmeras usam o padrão antigo, BT.601; algumas usam o claro-escuro inteiro).
fn layout(r: &IMFSourceReader) -> Result<((u32, u32), u32, DXGI_COLOR_SPACE_TYPE)> {
    unsafe {
        let t = r.GetCurrentMediaType(VIDEO)?;
        let (w, h) = pair(&t, &MF_MT_FRAME_SIZE);
        let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|s| s as i32).filter(|s| *s >= w as i32).unwrap_or(w as i32) as u32;
        let full = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|v| v as i32 == MFNominalRange_0_255.0);
        let hd = match t.GetUINT32(&MF_MT_YUV_MATRIX).map(|v| v as i32) { Ok(v) if v == MFVideoTransferMatrix_BT709.0 => true, Ok(v) if v == MFVideoTransferMatrix_BT601.0 => false, _ => h >= 720 };
        Ok(((w, h), stride, match (hd, full) {
            (true, false) => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, (true, true) => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709,
            (false, false) => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601, (false, true) => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601,
        }))
    }
}

/// Leva cada imagem para a placa e mostra a prévia do seletor.
struct Upload { gpu: Arc<Gpu>, ring: Vec<ID3D11Texture2D>, next: usize, size: (u32, u32), show: Option<Presenter>, turn: u32 }
impl Upload {
    fn push(&mut self, sh: &Shared, px: &[u8], size: (u32, u32), stride: u32, space: DXGI_COLOR_SPACE_TYPE, fps: u32) -> Result<()> {
        let even = (size.0 & !1, size.1 & !1);
        if self.size != even {
            self.ring = (0..4).map(|_| self.gpu.texture(even.0, even.1, DXGI_FORMAT_NV12, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0), Default::default())).collect::<Result<_>>()?;
            self.size = even;
        }
        self.next = (self.next + 1) % self.ring.len();
        let tex = self.ring[self.next].clone();
        unsafe { self.gpu.ctx.UpdateSubresource(&tex, 0, None, px.as_ptr().cast(), stride, 0); }
        let on = State::On { size: even, fps };
        let new = { let mut s = sh.state.lock().unwrap(); let new = *s != on; *s = on; new };
        let (turn, slot) = sh.show.lock().unwrap().clone();
        if turn != self.turn { self.turn = turn; self.show = slot.map(|s| { let mut p = Presenter::new(&self.gpu, &s, (960, 540)); p.space = space; p }); }
        if let Some(p) = &mut self.show { if let Err(e) = p.show(&tex, 0, even) { crate::log(&format!("[câmera] prévia: {e}")); self.show = None; } }
        sh.give(Shot { tex, size: even, at: Instant::now(), space });
        if new { (sh.note)(); }
        Ok(())
    }
}
/// Câmera de mentira: a de verdade nunca abre num teste.
/// SP_CAMERA="Nome:1280x720@30;Outra:640x480@30;Presa:!uso;Fechada:!negada;Filme:=C:/x.avi" (`=`: um arquivo, pelo mesmo caminho de uma câmera).
/// SP_CAMERA_SOME=<arquivo>: quando ele existir, a câmera "sai da USB".
#[cfg(feature = "teste")]
mod fake {
    use super::*;
    use windows::core::HRESULT;
    pub fn real() -> bool { std::env::var("SP_CAMERA_REAL").is_ok_and(|v| v == "sim") }
    fn all() -> Vec<(String, String)> { std::env::var("SP_CAMERA").unwrap_or_default().split(';').filter_map(|x| x.split_once(':').map(|(a, b)| (a.to_string(), b.to_string()))).collect() }
    pub fn list() -> Vec<Dev> { std::thread::sleep(Duration::from_millis(60)); all().into_iter().map(|(n, _)| Dev { id: format!("falsa-{n}"), name: n }).collect() }
    /// Seis cores (as dos testes da sala) com uma barra branca passando: dá para conferir cor, movimento e espelho.
    pub const COLORS: [(u8, u8, u8); 6] = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255), (128, 128, 128), (200, 60, 20)];
    fn yuv((r, g, b): (u8, u8, u8)) -> [u8; 3] {
        let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [(16.0 + 219.0 * y).round() as u8, (128.0 + 224.0 * (b - y) / 1.8556).round() as u8, (128.0 + 224.0 * (r - y) / 1.5748).round() as u8]
    }
    pub fn run(sh: &Arc<Shared>, id: &str, q: Quality, up: &mut Upload) -> Result<()> {
        std::thread::sleep(Duration::from_millis(200));
        let l = all();
        let (name, what) = l.iter().find(|x| format!("falsa-{}", x.0) == id).or(l.first()).cloned().ok_or(Error::from(MF_E_NOT_FOUND))?;
        crate::log(&format!("[câmera] de mentira: {name} {what}"));
        match what.as_str() { "!uso" => return Err(HRESULT(0x8007_0020u32 as i32).into()), "!negada" => return Err(E_ACCESSDENIED.into()), _ => {} }
        if let Some(f) = what.strip_prefix('=') {
            unsafe {
                let (mut kind, mut obj) = (MF_OBJECT_TYPE::default(), None);
                MFCreateSourceResolver()?.CreateObjectFromURL(&windows::core::HSTRING::from(f), MF_RESOLUTION_MEDIASOURCE.0 as u32, None, &mut kind, &mut obj)?;
                return read(sh, obj.ok_or(Error::from(E_FAIL))?.cast()?, q, up, true);
            }
        }
        let n: Vec<u32> = what.split(['x', '@']).filter_map(|v| v.parse().ok()).collect();
        let (w, h, fps) = (n[0] as usize, n[1] as usize, n[2]);
        let base: Vec<u8> = {
            let c = COLORS.map(yuv);
            let at = |x: usize, y: usize| c[y * 2 / h * 3 + x * 3 / w];
            let mut v: Vec<u8> = (0..w * h).map(|i| at(i % w, i / w)[0]).collect();
            for y in 0..h / 2 { for x in 0..w / 2 { let p = at(x * 2, y * 2); v.extend([p[1], p[2]]); } }
            v
        };
        let (mut px, t0, mut n) = (base.clone(), Instant::now(), 0u32);
        let out = std::env::var("SP_CAMERA_SOME").ok();
        while !sh.stop.load(Relaxed) {
            n += 1;
            std::thread::sleep((t0 + Duration::from_secs_f64(n as f64 / fps as f64)).saturating_duration_since(Instant::now()));
            if n % 10 == 0 && out.as_ref().is_some_and(|f| std::path::Path::new(f).exists()) { return Ok(()); }
            // A barra passa numa faixa estreita no meio da altura, longe do centro de cada cor.
            let (top, tall, wide, x) = (h * 48 / 100, h * 4 / 100, w / 12, (n as usize * w / 90) % (w - w / 12));
            px[top * w..(top + tall) * w].copy_from_slice(&base[top * w..(top + tall) * w]);
            for y in top..top + tall { px[y * w + x..y * w + x + wide].fill(235); }
            up.push(sh, &px, (w as u32, h as u32), w as u32, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, fps)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn m(i: u32, w: u32, h: u32, fps: f64, cost: u32) -> Mode { Mode { i, w, h, fps, cost } }
    #[test]
    fn escolhe_o_modo_mais_perto_do_pedido() {
        // Uma webcam comum: YUY2 só rápido no pequeno, JPEG no grande.
        let c = [m(0, 640, 480, 30.0, 1), m(1, 1280, 720, 10.0, 1), m(2, 1280, 720, 30.0, 2), m(3, 1920, 1080, 5.0, 1), m(4, 1920, 1080, 30.0, 2), m(5, 1280, 720, 60.0, 2), m(6, 2560, 1440, 30.0, 2)];
        let q = |w, h, fps| choose(&c, Quality { w, h, fps }).unwrap().i;
        assert_eq!(q(1280, 720, 30), 2);
        assert_eq!(q(1920, 1080, 30), 4);
        assert_eq!(q(1920, 1080, 60), 4);
        assert_eq!(choose(&[m(0, 1280, 720, 30.0, 2), m(1, 1280, 720, 30.0, 0)], Quality { w: 1280, h: 720, fps: 30 }).unwrap().i, 1);
        assert!(choose(&[], Quality { w: 1280, h: 720, fps: 30 }).is_none());
    }
}
