//! A placa de vídeo usada pelas transmissões. Só existe enquanto alguém transmite ou assiste,
//! para o app parado continuar levinho (a interface tem a dela, separada).
use std::sync::{Arc, Mutex, Weak};
use windows::{
    Win32::{
        Foundation::{HMODULE, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        Media::MediaFoundation::*,
    },
    core::{Interface, Result},
};

pub struct Gpu {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub vdev: ID3D11VideoDevice,
    pub vctx: ID3D11VideoContext1,
    pub manager: IMFDXGIDeviceManager,
}
// D3D11 com proteção de threads ligada; o gerenciador do Media Foundation também é livre de thread.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

/// Testes: 1 = placa que não codifica vídeo; 2 = PC sem placa nenhuma.
pub fn none() -> u32 { if cfg!(feature = "teste") { std::env::var("SP_SEM_PLACA").ok().and_then(|v| v.parse().ok()).unwrap_or(0) } else { 0 } }
pub fn create_device(video: bool) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    if video { flags |= D3D11_CREATE_DEVICE_VIDEO_SUPPORT; }
    let mut last = None;
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        if none() >= 2 && kind == D3D_DRIVER_TYPE_HARDWARE { continue; }
        let (mut dev, mut ctx) = (None, None);
        match unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)) } {
            Ok(()) => return Ok((dev.unwrap(), ctx.unwrap())),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap())
}

impl Gpu {
    pub fn get() -> Result<Arc<Gpu>> {
        static SHARED: Mutex<Weak<Gpu>> = Mutex::new(Weak::new());
        let mut s = SHARED.lock().unwrap();
        if let Some(g) = s.upgrade() {
            if unsafe { g.dev.GetDeviceRemovedReason() }.is_ok() { return Ok(g); }
        }
        let g = Arc::new(Gpu::new()?);
        *s = Arc::downgrade(&g);
        Ok(g)
    }

    fn new() -> Result<Gpu> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let (dev, ctx) = create_device(true)?;
            let _ = ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            // Com um jogo pesado aberto, a captura não pode ficar no fim da fila da placa.
            let _ = dev.cast::<IDXGIDevice>()?.SetGPUThreadPriority(7);
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.unwrap();
            manager.ResetDevice(&dev, token)?;
            Ok(Gpu { vdev: dev.cast()?, vctx: ctx.cast()?, dev, ctx, manager })
        }
    }

    pub fn texture(&self, w: u32, h: u32, format: DXGI_FORMAT, bind: D3D11_BIND_FLAG, misc: D3D11_RESOURCE_MISC_FLAG) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32, CPUAccessFlags: 0, MiscFlags: misc.0 as u32,
        };
        let mut t = None;
        unsafe { self.dev.CreateTexture2D(&desc, None, Some(&mut t))? };
        Ok(t.unwrap())
    }
}

/// Converte e redimensiona na placa: tela (BGRA) → vídeo (NV12) e de volta.
pub struct Scaler {
    gpu: Arc<Gpu>,
    en: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    outs: Vec<(usize, ID3D11VideoProcessorOutputView)>,
    pub input: (u32, u32),
    pub output: (u32, u32),
}
unsafe impl Send for Scaler {}

impl Scaler {
    /// `to_video`: a saída é NV12 para codificar (senão é BGRA para mostrar).
    pub fn new(gpu: &Arc<Gpu>, input: (u32, u32), output: (u32, u32), to_video: bool) -> Result<Scaler> {
        let (rgb, yuv) = (DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
        if to_video { Self::between(gpu, input, output, rgb, yuv) } else { Self::between(gpu, input, output, yuv, rgb) }
    }
    /// De umas cores para outras (a câmera já chega em vídeo, nas cores dela).
    pub fn between(gpu: &Arc<Gpu>, input: (u32, u32), output: (u32, u32), i: DXGI_COLOR_SPACE_TYPE, o: DXGI_COLOR_SPACE_TYPE) -> Result<Scaler> {
        unsafe {
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 }, InputWidth: input.0, InputHeight: input.1,
                OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 }, OutputWidth: output.0, OutputHeight: output.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let en = gpu.vdev.CreateVideoProcessorEnumerator(&desc)?;
            let vp = gpu.vdev.CreateVideoProcessor(&en, 0)?;
            gpu.vctx.VideoProcessorSetStreamColorSpace1(&vp, 0, i);
            gpu.vctx.VideoProcessorSetOutputColorSpace1(&vp, o);
            gpu.vctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            Ok(Scaler { gpu: gpu.clone(), en, vp, outs: vec![], input, output })
        }
    }

    /// `src` = parte da imagem de entrada que vale; `dst` = onde ela cai na saída (o resto fica preto).
    pub fn run(&mut self, from: &ID3D11Texture2D, index: u32, src: RECT, to: &ID3D11Texture2D, dst: RECT) -> Result<()> {
        unsafe {
            let key = to.as_raw() as usize;
            if !self.outs.iter().any(|(k, _)| *k == key) {
                let d = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
                let mut v = None;
                self.gpu.vdev.CreateVideoProcessorOutputView(to, &self.en, &d, Some(&mut v))?;
                if self.outs.len() >= 8 { self.outs.remove(0); }
                self.outs.push((key, v.unwrap()));
            }
            let out = &self.outs.iter().find(|(k, _)| *k == key).unwrap().1;
            let mut d = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            d.Anonymous.Texture2D = D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: index };
            let mut iv = None;
            self.gpu.vdev.CreateVideoProcessorInputView(from, &self.en, &d, Some(&mut iv))?;
            let c = &self.gpu.vctx;
            // As configurações e a conversão têm de sair juntas (outras threads usam a mesma placa).
            let lock: ID3D11Multithread = self.gpu.ctx.cast()?;
            lock.Enter();
            c.VideoProcessorSetStreamSourceRect(&self.vp, 0, true, Some(&src));
            c.VideoProcessorSetStreamDestRect(&self.vp, 0, true, Some(&dst));
            let mut s = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(iv), ..Default::default() };
            let r = c.VideoProcessorBlt(&self.vp, out, 0, std::slice::from_ref(&s));
            lock.Leave();
            std::mem::ManuallyDrop::drop(&mut s.pInputSurface);
            r
        }
    }
    pub fn forget_outputs(&mut self) { self.outs.clear(); }
}

/// Encaixa `inner` em `outer` sem deformar, centralizado, em números pares.
pub fn fit(inner: (u32, u32), outer: (u32, u32)) -> RECT {
    let k = (outer.0 as f64 / inner.0.max(1) as f64).min(outer.1 as f64 / inner.1.max(1) as f64);
    let w = ((inner.0 as f64 * k).round() as i32).clamp(2, outer.0 as i32);
    let h = ((inner.1 as f64 * k).round() as i32).clamp(2, outer.1 as i32);
    let (x, y) = ((outer.0 as i32 - w) / 2 & !1, (outer.1 as i32 - h) / 2 & !1);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}
