//! Captura de um monitor ou de uma janela (Windows Graphics Capture). Só gasta quando a imagem muda.
use super::gpu::Gpu;
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Instant};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}, SizeInt32},
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::IDXGIDevice, Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW}},
        System::{Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::{Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess}, Graphics::Capture::IGraphicsCaptureItemInterop}},
    },
    core::{BOOL, Interface, Result, factory},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source { Screen(isize), Window(isize), /** uma `camera::Camera` já aberta (o número dela) */ Camera(u32), /** só o som deste programa (pid), com um cartão parado no lugar da imagem */ Sound(u32) }

#[derive(Clone, Debug)]
pub struct Screen { pub handle: isize, pub rect: RECT, pub primary: bool, pub device: String }

/// Os monitores, da esquerda para a direita (a mesma ordem da versão em Electron).
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(m, &mut i as *mut _ as *mut _).as_bool() {
                let end = i.szDevice.iter().position(|c| *c == 0).unwrap_or(i.szDevice.len());
                (*(out.0 as *mut Vec<Screen>)).push(Screen {
                    handle: m.0 as isize, rect: i.monitorInfo.rcMonitor, primary: i.monitorInfo.dwFlags & 1 != 0,
                    device: String::from_utf16_lossy(&i.szDevice[..end]),
                });
            }
        }
        true.into()
    }
    let mut v: Vec<Screen> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v.sort_by_key(|s| (s.rect.left, s.rect.top));
    v
}

#[derive(Default)]
struct Shared { latest: Mutex<Option<Direct3D11CaptureFrame>>, closed: AtomicBool }

pub struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    device: IDirect3DDevice,
    shared: Arc<Shared>,
    size: SizeInt32,
    _item: GraphicsCaptureItem,
    #[cfg(feature = "teste")]
    moves: Option<moves::Moves>,
}
unsafe impl Send for Capture {}

pub struct Grab { pub tex: ID3D11Texture2D, pub size: (u32, u32), pub at: Instant, frame: Option<Direct3D11CaptureFrame> }
impl Drop for Grab {
    fn drop(&mut self) { if let Some(f) = &self.frame { let _ = f.Close(); } }
}

impl Capture {
    /// `wake` é chamado (de outra thread) quando chega imagem nova ou quando a janela fecha.
    pub fn start(gpu: &Gpu, source: Source, fps: u32, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Capture> {
        unsafe {
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match source {
                Source::Screen(m) => interop.CreateForMonitor(HMONITOR(m as _))?,
                Source::Window(w) => interop.CreateForWindow(HWND(w as _))?,
                Source::Camera(_) | Source::Sound(_) => return Err(windows::Win32::Foundation::E_INVALIDARG.into()),   // essas são com a `camera::Tap` e o `program::Poster`
            };
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&gpu.dev.cast::<IDXGIDevice>()?)?.cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(true);
            let _ = session.SetIsBorderRequired(false);          // sem a borda amarela (Windows 11)
            // Monitor de 260 Hz não precisa entregar 260 imagens por segundo (Windows 11 24H2).
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000_000 / (fps as i64 * 2) });
            let shared = Arc::new(Shared::default());
            #[cfg(feature = "teste")]
            let moves = moves::Moves::new(gpu, fps, wake.clone());
            let (s, w) = (shared.clone(), wake.clone());
            pool.FrameArrived(&TypedEventHandler::new(move |p: windows::core::Ref<'_, Direct3D11CaptureFramePool>, _| {
                if let Some(p) = p.as_ref() {
                    // Fica só a mais nova: a anterior volta para a fila do Windows.
                    if let Ok(f) = p.TryGetNextFrame() {
                        if let Some(old) = s.latest.lock().unwrap().replace(f) { let _ = old.Close(); }
                        w();
                    }
                }
                Ok(())
            }))?;
            let s = shared.clone();
            item.Closed(&TypedEventHandler::new(move |_, _| { s.closed.store(true, Ordering::Relaxed); wake(); Ok(()) }))?;
            session.StartCapture()?;
            Ok(Capture { pool, session, device, shared, size, _item: item, #[cfg(feature = "teste")] moves })
        }
    }

    /// A imagem mais nova desde a última vez (nada = a tela não mudou).
    pub fn take(&mut self) -> Option<Grab> {
        #[cfg(feature = "teste")]
        if let Some(m) = &mut self.moves { return Some(m.grab()); }
        let frame = self.shared.latest.lock().unwrap().take()?;
        let go = || -> Result<(ID3D11Texture2D, (u32, u32), Instant)> {
            let size = frame.ContentSize()?;
            let tex: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
            Ok((tex, (size.Width.max(2) as u32, size.Height.max(2) as u32), instant_of(frame.SystemRelativeTime()?.Duration)))
        };
        let (tex, size, at) = match go() { Ok(x) => x, Err(_) => { let _ = frame.Close(); return None } };
        if (size.0 as i32, size.1 as i32) != (self.size.Width, self.size.Height) {
            // A janela mudou de tamanho: as próximas imagens já vêm no tamanho novo.
            self.size = SizeInt32 { Width: size.0 as i32, Height: size.1 as i32 };
            let _ = self.pool.Recreate(&self.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, self.size);
        }
        Some(Grab { tex, size, at, frame: Some(frame) })
    }
    /// A janela foi fechada ou o monitor foi desligado.
    pub fn gone(&self) -> bool { self.shared.closed.load(Ordering::Relaxed) }
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        if let Some(f) = self.shared.latest.lock().unwrap().take() { let _ = f.Close(); }
    }
}

/// Hora do Windows (100 ns do relógio de desempenho) → `Instant`.
fn instant_of(t: i64) -> Instant {
    let (mut c, mut f) = (0i64, 0i64);
    unsafe { let _ = QueryPerformanceCounter(&mut c); let _ = QueryPerformanceFrequency(&mut f); }
    let now = (c as i128 * 10_000_000 / f.max(1) as i128) as i64;
    let i = Instant::now();
    let ago = (now - t).clamp(0, 5_000_000) as u64;
    i.checked_sub(std::time::Duration::from_nanos(ago * 100)).unwrap_or(i)
}

/// Imagem de mentira que se mexe o tempo todo (SP_MEXE=1): testes de velocidade sem depender do que está na tela do PC.
#[cfg(feature = "teste")]
mod moves {
    use super::*;
    use windows::Win32::Graphics::{Direct3D11::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM};
    pub struct Moves { ctx: ID3D11DeviceContext, tex: ID3D11Texture2D, n: u32, noise: Vec<u32>, here: Arc<()> }
    impl Moves {
        pub fn new(gpu: &Gpu, fps: u32, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Moves> {
            std::env::var_os("SP_MEXE")?;
            let tex = gpu.texture(1920, 1080, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0), Default::default()).ok()?;
            let here = Arc::new(());
            let w = Arc::downgrade(&here);
            std::thread::spawn(move || {
                let _t = crate::os::tick();
                let mut at = Instant::now();
                while w.strong_count() > 0 { at += std::time::Duration::from_secs_f64(1.0 / fps as f64); std::thread::sleep(at.saturating_duration_since(Instant::now())); wake(); }
            });
            let mut x = 1u32;
            let noise = (0..2048 * 1200).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; let v = 90 + x % 60; v | v << 8 | (v + 20) << 16 | 0xff << 24 }).collect();
            Some(Moves { ctx: gpu.ctx.clone(), tex, n: 0, noise, here })
        }
        pub fn grab(&mut self) -> Grab {
            let _ = &self.here;
            self.n += 1;
            let from = (self.n * 7 % 128 + 2048 * (self.n * 3 % 120)) as usize;
            unsafe { self.ctx.UpdateSubresource(&self.tex, 0, None, self.noise[from..].as_ptr() as _, 2048 * 4, 0); }
            Grab { tex: self.tex.clone(), size: (1920, 1080), at: Instant::now(), frame: None }
        }
    }
}
