//! Mostra imagens da placa na tela. Cada vídeo tem a sua superfície própria, embaixo da interface:
//! um quadro novo não obriga a redesenhar o app.
use super::gpu::{Gpu, Scaler};
use std::sync::{Arc, Mutex};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::{Common::*, *}},
    },
    core::{Interface, Result},
};

#[derive(Clone)]
pub struct Surface { pub swap: IDXGISwapChain1, pub size: (u32, u32) }
unsafe impl Send for Surface {}

/// Onde a interface pega a superfície pronta. `wake` avisa quando ela nasce ou muda de tamanho.
pub struct Slot { surface: Mutex<Option<Surface>>, wake: Arc<dyn Fn() + Send + Sync> }
impl Slot {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Arc<Slot> { Arc::new(Slot { surface: Mutex::new(None), wake }) }
    pub fn get(&self) -> Option<Surface> { self.surface.lock().unwrap().clone() }
}

pub struct Presenter { gpu: Arc<Gpu>, slot: Arc<Slot>, swap: Option<IDXGISwapChain1>, scaler: Option<Scaler>, size: (u32, u32), max: (u32, u32), /** cores do vídeo que chega */ pub space: DXGI_COLOR_SPACE_TYPE }
unsafe impl Send for Presenter {}

impl Presenter {
    /// `max`: não mostra maior que isso (a prévia da minha própria tela pode ser menor e gastar menos).
    pub fn new(gpu: &Arc<Gpu>, slot: &Arc<Slot>, max: (u32, u32)) -> Presenter {
        Presenter { gpu: gpu.clone(), slot: slot.clone(), swap: None, scaler: None, size: (0, 0), max, space: DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 }
    }

    pub fn show(&mut self, tex: &ID3D11Texture2D, index: u32, size: (u32, u32)) -> Result<()> {
        unsafe {
            let k = (self.max.0 as f64 / size.0 as f64).min(self.max.1 as f64 / size.1 as f64).min(1.0);
            let out = (((size.0 as f64 * k) as u32).max(2), ((size.1 as f64 * k) as u32).max(2));
            if self.swap.is_none() || self.size != out {
                self.scaler = None;
                if let Some(s) = &self.swap { s.ResizeBuffers(2, out.0, out.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?; }
                else {
                    let f: IDXGIFactory2 = self.gpu.dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
                    self.swap = Some(f.CreateSwapChainForComposition(&self.gpu.dev, &DXGI_SWAP_CHAIN_DESC1 {
                        Width: out.0, Height: out.1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: DXGI_ALPHA_MODE_IGNORE, ..Default::default()
                    }, None)?);
                }
                self.size = out;
                *self.slot.surface.lock().unwrap() = Some(Surface { swap: self.swap.clone().unwrap(), size: out });
                (self.slot.wake)();
            }
            let mut d = Default::default();
            tex.GetDesc(&mut d);
            if self.scaler.as_ref().is_none_or(|s| s.input != (d.Width, d.Height)) { self.scaler = Some(Scaler::between(&self.gpu, (d.Width, d.Height), out, self.space, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?); }
            let s = self.scaler.as_mut().unwrap();
            let swap = self.swap.as_ref().unwrap();
            let back: ID3D11Texture2D = swap.GetBuffer(0)?;
            let whole = |s: (u32, u32)| RECT { left: 0, top: 0, right: s.0 as i32, bottom: s.1 as i32 };
            s.run(tex, index, whole(size), &back, whole(out))?;
            swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}
