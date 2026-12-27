//! O desenho da interface: Direct2D e DirectWrite numa superfície com transparência. Os vídeos ficam embaixo,
//! cada um na sua (DirectComposition): um quadro novo de vídeo não obriga a redesenhar o app.
use crate::{media::{gpu::create_device, present::Slot}, picture::Picture};
use std::{cell::RefCell, collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, rc::Rc, sync::Arc};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{Direct2D::{Common::*, *}, Direct3D11::*, DirectComposition::*, DirectWrite::*, Dxgi::{Common::*, *}},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

// ---------------- medidas e cores ----------------
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
impl Rect {
    pub fn r(&self) -> f32 { self.x + self.w }
    pub fn b(&self) -> f32 { self.y + self.h }
    pub fn cx(&self) -> f32 { self.x + self.w / 2.0 }
    pub fn cy(&self) -> f32 { self.y + self.h / 2.0 }
    pub fn has(&self, p: (f32, f32)) -> bool { p.0 >= self.x && p.0 < self.r() && p.1 >= self.y && p.1 < self.b() }
    pub fn empty(&self) -> bool { self.w <= 0.0 || self.h <= 0.0 }
    /// Diminui dos quatro lados (negativo aumenta).
    pub fn inset(self, d: f32) -> Rect { self.pad(d, d, d, d) }
    pub fn pad(self, l: f32, t: f32, r: f32, b: f32) -> Rect { rect(self.x + l, self.y + t, (self.w - l - r).max(0.0), (self.h - t - b).max(0.0)) }
    pub fn shift(self, dx: f32, dy: f32) -> Rect { rect(self.x + dx, self.y + dy, self.w, self.h) }
    /// Cortam um pedaço daquele lado e devolvem o pedaço.
    pub fn left(&mut self, w: f32) -> Rect { let w = w.min(self.w); let o = rect(self.x, self.y, w, self.h); self.x += w; self.w -= w; o }
    pub fn right(&mut self, w: f32) -> Rect { let w = w.min(self.w); self.w -= w; rect(self.x + self.w, self.y, w, self.h) }
    pub fn top(&mut self, h: f32) -> Rect { let h = h.min(self.h); let o = rect(self.x, self.y, self.w, h); self.y += h; self.h -= h; o }
    pub fn bottom(&mut self, h: f32) -> Rect { let h = h.min(self.h); self.h -= h; rect(self.x, self.y + self.h, self.w, h) }
    /// Um retângulo deste tamanho bem no meio.
    pub fn mid(&self, w: f32, h: f32) -> Rect { rect(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h) }
    pub fn and(&self, o: Rect) -> Rect { let (x, y) = (self.x.max(o.x), self.y.max(o.y)); rect(x, y, (self.r().min(o.r()) - x).max(0.0), (self.b().min(o.b()) - y).max(0.0)) }
}
/// Vermelho, verde, azul e opacidade, de 0 a 1.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rgb(pub f32, pub f32, pub f32, pub f32);
pub const fn hex(v: u32) -> Rgb { Rgb((v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0) }
pub const WHITE: Rgb = hex(0xffffff);
pub const BLACK: Rgb = hex(0);
impl Rgb {
    pub const fn a(self, a: f32) -> Rgb { Rgb(self.0, self.1, self.2, self.3 * a) }
    /// Mistura: `t` = quanto da outra cor entra.
    pub const fn mix(self, o: Rgb, t: f32) -> Rgb { let k = 1.0 - t; Rgb(self.0 * k + o.0 * t, self.1 * k + o.1 * t, self.2 * k + o.2 * t, self.3 * k + o.3 * t) }
}

// ---------------- letras ----------------
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face { Text, Head, Mono }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Font { pub face: Face, pub size: f32, pub weight: u16, /** altura da linha, em vezes o tamanho */ pub line: f32, /** espaço a mais entre as letras, em vezes o tamanho */ pub gap: f32 }
pub const fn txt(size: f32) -> Font { Font { face: Face::Text, size, weight: 400, line: 1.45, gap: 0.0 } }
pub const fn head(size: f32) -> Font { Font { face: Face::Head, size, weight: 600, line: 1.2, gap: 0.0 } }
impl Font {
    pub const fn w(mut self, w: u16) -> Font { self.weight = w; self }
    pub const fn lh(mut self, l: f32) -> Font { self.line = l; self }
    pub const fn sp(mut self, g: f32) -> Font { self.gap = g; self }
    fn key(&self, h: &mut impl Hasher) { (self.face, self.size.to_bits(), self.weight, self.line.to_bits(), self.gap.to_bits()).hash(h); }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wrap { /** uma linha; termina em … se não couber */ One, Many, /** no máximo tantas linhas; termina em … */ Lines(u32) }
/// Pedaço de um texto com outra cara (posições em bytes).
#[derive(Clone, Copy, PartialEq)]
pub struct Span { pub from: usize, pub to: usize, pub color: Rgb, pub weight: u16, pub under: bool, /** folga dos dois lados, como o padding da página */ pub pad: f32 }
pub struct Text { layout: IDWriteTextLayout, pub w: f32, pub h: f32, pub lines: u32, pub line_h: f32, key: u64, emoji: bool, /** com emoji: já pintado nesta cor */ ready: RefCell<Option<(Rgb, ID2D1Bitmap)>> }
/// Bytes ↔ posição que o Windows usa (UTF-16).
pub fn to16(s: &str, i: usize) -> u32 { s[..i].encode_utf16().count() as u32 }
pub fn from16(s: &str, i: u32) -> usize { let mut n = 0; for (b, c) in s.char_indices() { if n >= i { return b; } n += c.len_utf16() as u32; } s.len() }
impl Text {
    /// Onde fica o cursor antes da letra `i` (x e topo da linha).
    pub fn caret(&self, i: u32) -> (f32, f32) {
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { self.layout.HitTestTextPosition(i, false, &mut x, &mut y, &mut m) };
        (x, y)
    }
    /// Posição mais perto do ponto. O segundo valor diz se o ponto está mesmo em cima de uma letra.
    pub fn at(&self, x: f32, y: f32) -> (u32, bool) {
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { self.layout.HitTestPoint(x, y, &mut after, &mut inside, &mut m) };
        (m.textPosition + if after.as_bool() { m.length } else { 0 }, inside.as_bool())
    }
    /// Letra embaixo do ponto (para links e menções).
    pub fn letter(&self, x: f32, y: f32) -> Option<u32> {
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe { self.layout.HitTestPoint(x, y, &mut after, &mut inside, &mut m) }.ok()?;
        inside.as_bool().then_some(m.textPosition)
    }
    /// Os retângulos que cobrem as letras de `a` até `b`.
    pub fn boxes(&self, a: u32, b: u32) -> Vec<Rect> {
        if b <= a { return vec![]; }
        let mut n = 0;
        let mut v = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
        for _ in 0..2 {
            if unsafe { self.layout.HitTestTextRange(a, b - a, 0.0, 0.0, Some(&mut v), &mut n) }.is_ok() { break; }
            v.resize(n as usize, Default::default());
        }
        v.truncate(n as usize);
        v.iter().map(|m| rect(m.left, m.top, m.width, m.height)).collect()
    }
}

/// Imagem já na placa.
pub struct Img { pub w: f32, pub h: f32, frames: Vec<(ID2D1Bitmap1, u32)>, total: u32 }
impl Img {
    pub fn moves(&self) -> bool { self.total > 0 }
    /// Quantos milésimos faltam para o próximo quadro de uma imagem animada.
    pub fn left(&self, ms: u64) -> u64 { let mut t = (ms % self.total.max(1) as u64) as u32; for f in &self.frames { if t < f.1 { return (f.1 - t) as u64; } t -= f.1; } 100 }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Fit { Cover, Contain }

struct Video { slot: Arc<Slot>, visual: IDCompositionVisual, swap: usize, place: [f32; 4] }
struct Shape { geo: ID2D1PathGeometry, fill: bool, width: f32 }

pub struct Gfx {
    /// Pontos da tela por ponto do desenho (1.25 = Windows em 125%).
    pub scale: f32,
    px: (u32, u32),
    fac: ID2D1Factory1, dc: ID2D1DeviceContext, dw: IDWriteFactory, d3d: ID3D11Device,
    swap: IDXGISwapChain1, target: Option<ID2D1Bitmap1>,
    comp: IDCompositionDevice, _hold: IDCompositionTarget, root: IDCompositionVisual, front: IDCompositionVisual,
    brush: ID2D1SolidColorBrush, round: ID2D1StrokeStyle, dashed: ID2D1StrokeStyle,
    /// Contexto à parte, só para preparar borrões, e os borrões prontos.
    side: Option<(ID2D1DeviceContext, ID2D1Effect)>, glows: HashMap<(u64, u32), (ID2D1Bitmap1, u32)>,
    names: [HSTRING; 3], rise: HashMap<(Face, u16), (f32, f32)>,
    texts: HashMap<u64, (Rc<Text>, u32)>, icons: HashMap<String, Rc<Vec<Shape>>>, imgs: HashMap<u64, (Rc<Img>, u32)>,
    videos: Vec<Video>, places: Vec<(Arc<Slot>, [f32; 4])>, clips: Vec<Rect>, layers: Vec<(f32, bool)>,
    /// Só mede, não pinta (passada que trata mouse e teclado).
    pub dry: bool,
    /// Opacidade de tudo que for pintado agora (aparecer/sumir devagar).
    pub fade: f32,
    frame: u32,
}
fn rf(r: Rect) -> D2D_RECT_F { D2D_RECT_F { left: r.x, top: r.y, right: r.r(), bottom: r.b() } }
fn rr(r: Rect, k: f32) -> D2D1_ROUNDED_RECT { let k = k.min(r.w / 2.0).min(r.h / 2.0).max(0.0); D2D1_ROUNDED_RECT { rect: rf(r), radiusX: k, radiusY: k } }
fn cf(c: Rgb) -> D2D1_COLOR_F { D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 } }

impl Gfx {
    pub fn new(hwnd: HWND, px: (u32, u32), scale: f32) -> Result<Gfx> {
        unsafe {
            let px = (px.0.max(8), px.1.max(8));
            let (d3d, _) = create_device(false)?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let _ = dxgi.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1);
            let fac: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dev = fac.CreateDevice(&dxgi)?;
            dev.SetMaximumTextureMemory(48 << 20);
            let dc = dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let f: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap = f.CreateSwapChainForComposition(&d3d, &DXGI_SWAP_CHAIN_DESC1 {
                Width: px.0, Height: px.1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default()
            }, None)?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let hold = comp.CreateTargetForHwnd(hwnd, true)?;
            let (root, front) = (comp.CreateVisual()?, comp.CreateVisual()?);
            front.SetContent(&swap)?;
            root.AddVisual(&front, true, None)?;
            hold.SetRoot(&root)?;
            comp.Commit()?;
            let brush = dc.CreateSolidColorBrush(&cf(BLACK), None)?;
            let stroke = |dash| D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_FLAT, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: dash, dashOffset: 0.0 };
            let base: ID2D1Factory = fac.cast()?;
            let (round, dashed) = (base.CreateStrokeStyle(&stroke(D2D1_DASH_STYLE_SOLID), None)?, base.CreateStrokeStyle(&stroke(D2D1_DASH_STYLE_CUSTOM), Some(&[4.0, 3.0]))?);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.unwrap();
            let pick = |list: &[&str]| -> HSTRING {
                for n in list { let (mut i, mut ok) = (0, BOOL(0)); let n = HSTRING::from(*n); if fonts.FindFamilyName(&n, &mut i, &mut ok).is_ok() && ok.as_bool() { return n; } }
                HSTRING::from("Segoe UI")
            };
            let names = [pick(&["Segoe UI Variable Text", "Segoe UI"]), pick(&["Bahnschrift", "Segoe UI Variable Display", "Segoe UI"]), pick(&["Consolas", "Courier New"])];
            let mut g = Gfx {
                scale, px, fac, dc, dw, d3d, swap, target: None, comp, _hold: hold, root, front, brush, round, dashed, side: None, glows: HashMap::new(), names, rise: HashMap::new(),
                texts: HashMap::new(), icons: HashMap::new(), imgs: HashMap::new(), videos: vec![], places: vec![], clips: vec![], layers: vec![], dry: false, fade: 1.0, frame: 0,
            };
            g.retarget()?;
            Ok(g)
        }
    }
    fn retarget(&mut self) -> Result<()> {
        unsafe {
            let s: IDXGISurface = self.swap.GetBuffer(0)?;
            let dpi = 96.0 * self.scale;
            let b = self.dc.CreateBitmapFromDxgiSurface(&s, Some(&D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: dpi, dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, colorContext: Default::default(),
            }))?;
            self.dc.SetTarget(&b);
            self.dc.SetDpi(dpi, dpi);
            self.target = Some(b);
            Ok(())
        }
    }
    pub fn resize(&mut self, px: (u32, u32), scale: f32) -> Result<()> {
        let px = (px.0.max(8), px.1.max(8));
        if px == self.px && scale == self.scale { return Ok(()); }
        if scale != self.scale { self.texts.clear(); self.imgs.clear(); self.glows.clear(); }
        (self.px, self.scale) = (px, scale);
        unsafe { self.dc.SetTarget(None); self.target = None; self.swap.ResizeBuffers(2, px.0, px.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?; }
        self.retarget()
    }
    pub fn size(&self) -> (f32, f32) { (self.px.0 as f32 / self.scale, self.px.1 as f32 / self.scale) }
    /// App minimizado: devolve a memória da placa.
    pub fn trim(&self) { if let Ok(d) = self.d3d.cast::<IDXGIDevice3>() { unsafe { d.Trim() } } }

    pub fn begin(&mut self, dry: bool, back: Rgb) {
        self.dry = dry;
        self.fade = 1.0;
        self.places.clear();
        self.clips.clear();
        self.layers.clear();
        if dry { return; }
        self.frame += 1;
        unsafe { self.dc.BeginDraw(); self.dc.SetTransform(&Matrix3x2::identity()); self.dc.Clear(Some(&cf(back))); }
    }
    /// `Err` = a placa sumiu (driver atualizado, PC voltou do sono): quem chama cria tudo de novo.
    pub fn end(&mut self) -> Result<()> {
        if self.dry { return Ok(()); }
        unsafe {
            while self.clips.pop().is_some() { self.dc.PopAxisAlignedClip(); }
            self.dc.EndDraw(None, None)?;
            self.swap.Present(0, DXGI_PRESENT(0)).ok()?;
            self.place_videos()?;
            self.comp.Commit()?;
        }
        if self.frame % 256 == 0 || self.texts.len() > 4000 { let f = self.frame; self.texts.retain(|_, v| f - v.1 < 200); self.imgs.retain(|_, v| f - v.1 < 2000); self.glows.retain(|_, v| f - v.1 < 200); }
        Ok(())
    }
    unsafe fn place_videos(&mut self) -> Result<()> {
        unsafe {
            let want = std::mem::take(&mut self.places);
            let same = |v: &Video, w: &(Arc<Slot>, [f32; 4])| Arc::ptr_eq(&v.slot, &w.0);
            // Mudou quem aparece ou a ordem: refaz a pilha (os vídeos embaixo, a interface por cima de tudo).
            if self.videos.len() != want.len() || !self.videos.iter().zip(&want).all(|(v, w)| same(v, w)) {
                let mut old = std::mem::take(&mut self.videos);
                for w in &want {
                    self.videos.push(match old.iter().position(|v| same(v, w)) { Some(i) => old.swap_remove(i), None => Video { slot: w.0.clone(), visual: self.comp.CreateVisual()?, swap: 0, place: [0.0; 4] } });
                }
                self.root.RemoveAllVisuals()?;
                let mut last: Option<&IDCompositionVisual> = None;
                for v in self.videos.iter().map(|v| &v.visual).chain([&self.front]) {
                    v.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                    match last { Some(l) => self.root.AddVisual(v, true, l)?, None => self.root.AddVisual(v, false, None)? }
                    last = Some(v);
                }
            }
            for (v, w) in self.videos.iter_mut().zip(&want) {
                let Some(s) = v.slot.get() else { continue };
                let raw = s.swap.as_raw() as usize;
                if v.swap != raw { v.visual.SetContent(&s.swap)?; v.swap = raw; v.place = [0.0; 4]; }
                let p = [w.1[2] / s.size.0 as f32, w.1[3] / s.size.1 as f32, w.1[0], w.1[1]];
                if v.place != p { v.visual.SetTransform2(&Matrix3x2 { M11: p[0], M12: 0.0, M21: 0.0, M22: p[1], M31: p[2], M32: p[3] })?; v.place = p; }
            }
            Ok(())
        }
    }

    // ---------------- formas ----------------
    fn ink(&self, c: Rgb) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&cf(c.a(self.fade))); } &self.brush }
    fn skip(&self, r: Rect) -> bool { self.dry || self.fade <= 0.0 || self.clips.last().is_some_and(|c| c.and(r).empty()) }
    /// Encaixa num ponto inteiro da tela (linhas e letras nítidas).
    pub fn snap(&self, v: f32) -> f32 { (v * self.scale).round() / self.scale }
    pub fn fill(&self, r: Rect, radius: f32, c: Rgb) {
        if self.skip(r) || r.empty() || c.3 <= 0.0 { return; }
        unsafe { if radius > 0.0 { self.dc.FillRoundedRectangle(&rr(r, radius), self.ink(c)); } else { self.dc.FillRectangle(&rf(r), self.ink(c)); } }
    }
    /// Contorno por dentro do retângulo.
    pub fn ring(&self, r: Rect, radius: f32, width: f32, c: Rgb) {
        if self.skip(r) { return; }
        unsafe { self.dc.DrawRoundedRectangle(&rr(r.inset(width / 2.0), radius - width / 2.0), self.ink(c), width, None); }
    }
    /// Contorno por fora (como o `box-shadow: 0 0 0 2px`).
    pub fn halo(&self, r: Rect, radius: f32, width: f32, c: Rgb) { self.ring(r.inset(-width), radius + width, width, c); }
    pub fn dash(&self, r: Rect, radius: f32, width: f32, c: Rgb) { if !self.skip(r) { unsafe { self.dc.DrawRoundedRectangle(&rr(r.inset(width / 2.0), radius), self.ink(c), width, &self.dashed); } } }
    pub fn circle(&self, x: f32, y: f32, k: f32, c: Rgb) { self.fill(rect(x - k, y - k, k * 2.0, k * 2.0), k, c); }
    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: Rgb) {
        if self.skip(rect(x1.min(x2) - width, y1.min(y2) - width, (x1 - x2).abs() + width * 2.0, (y1 - y2).abs() + width * 2.0)) { return; }
        unsafe { self.dc.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 }, self.ink(c), width, &self.round); }
    }
    /// Pedaço de círculo (a rodinha de "carregando"), em voltas: 0 = em cima.
    pub fn arc(&self, x: f32, y: f32, k: f32, from: f32, len: f32, width: f32, c: Rgb) {
        if self.dry { return; }
        let p = |t: f32| { let a = (t - 0.25) * std::f32::consts::TAU; (x + k * a.cos(), y + k * a.sin()) };
        let n = (len * 40.0).ceil().max(2.0) as i32;
        for i in 0..n { let (a, b) = (p(from + len * i as f32 / n as f32), p(from + len * (i + 1) as f32 / n as f32)); self.line(a.0, a.1, b.0, b.1, width, c); }
    }
    /// Sombra macia de janela por cima.
    pub fn shadow(&self, r: Rect, radius: f32, blur: f32, dy: f32, alpha: f32) {
        if self.dry { return; }
        const N: i32 = 14;
        let a = 1.0 - (1.0 - alpha).powf(1.0 / N as f32);
        for i in 0..N { let d = blur * (0.5 - (i as f32 + 0.5) / N as f32); self.fill(r.shift(0.0, dy).inset(-d), radius + d, BLACK.a(a)); }
    }
    pub fn clip(&mut self, r: Rect) {
        let r = self.clips.last().map_or(r, |c| c.and(r));
        self.clips.push(r);
        if !self.dry { unsafe { self.dc.PushAxisAlignedClip(&rf(r), D2D1_ANTIALIAS_MODE_ALIASED); } }
    }
    pub fn unclip(&mut self) { if self.clips.pop().is_some() && !self.dry { unsafe { self.dc.PopAxisAlignedClip(); } } }
    /// Tudo até o `unlayer` aparece junto com esta opacidade (o `fade` pinta cada coisa por si: brilhos se somam). 0 = nem desenha.
    pub fn layer(&mut self, r: Rect, alpha: f32) {
        let on = alpha > 0.0 && alpha < 1.0 && !self.skip(r);
        self.layers.push((self.fade, on));
        if on { unsafe { self.dc.PushLayer(&D2D1_LAYER_PARAMETERS1 { contentBounds: rf(r), maskTransform: Matrix3x2::identity(), opacity: alpha, ..Default::default() }, None); } } else if alpha <= 0.0 { self.fade = 0.0; }
    }
    pub fn unlayer(&mut self) { if let Some((fade, on)) = self.layers.pop() { self.fade = fade; if on { unsafe { self.dc.PopLayer(); } } } }
    pub fn clip_now(&self) -> Option<Rect> { self.clips.last().copied() }

    // ---------------- texto ----------------
    fn rise(&mut self, face: Face, weight: u16) -> (f32, f32) {
        if let Some(v) = self.rise.get(&(face, weight)) { return *v; }
        let v = (|| unsafe {
            let mut fonts = None;
            self.dw.GetSystemFontCollection(&mut fonts, false).ok()?;
            let fonts = fonts?;
            let (mut i, mut ok) = (0, BOOL(0));
            fonts.FindFamilyName(&self.names[face as usize], &mut i, &mut ok).ok()?;
            let f = fonts.GetFontFamily(i).ok()?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok()?;
            let mut m = Default::default();
            f.GetMetrics(&mut m);
            let u = m.designUnitsPerEm as f32;
            Some((m.ascent as f32 / u, m.descent as f32 / u))
        })().unwrap_or((1.08, 0.25));
        self.rise.insert((face, weight), v);
        v
    }
    pub fn text(&mut self, s: &str, f: Font, max: f32, wrap: Wrap) -> Rc<Text> { self.rich(s, f, max, wrap, &[]) }
    pub fn rich(&mut self, s: &str, f: Font, max: f32, wrap: Wrap, spans: &[Span]) -> Rc<Text> {
        let mut h = DefaultHasher::new();
        s.hash(&mut h);
        f.key(&mut h);
        (max.to_bits(), wrap).hash(&mut h);
        for x in spans { (x.from, x.to, x.weight, x.under, x.pad.to_bits(), x.color.0.to_bits(), x.color.1.to_bits(), x.color.2.to_bits(), x.color.3.to_bits()).hash(&mut h); }
        let key = h.finish();
        let now = self.frame;
        if let Some((t, used)) = self.texts.get_mut(&key) { *used = now; return t.clone(); }
        let mut t = self.layout(s, f, max, wrap, spans);
        if let Wrap::Lines(n) = wrap {
            if t.lines > n {   // corta no fim da última linha que cabe e põe …
                let mut ls = vec![DWRITE_LINE_METRICS::default(); t.lines as usize];
                let mut got = 0;
                let _ = unsafe { t.layout.GetLineMetrics(Some(&mut ls), &mut got) };
                let mut cut = from16(s, ls.iter().take(n as usize).map(|l| l.length).sum());
                loop {
                    let short = format!("{}…", s[..cut].trim_end());
                    t = self.layout(&short, f, max, wrap, &[]);
                    if t.lines <= n || cut == 0 { break; }
                    cut = s[..cut].char_indices().next_back().map_or(0, |c| c.0);
                }
            }
        }
        t.key = key;
        let t = Rc::new(t);
        self.texts.insert(key, (t.clone(), now));
        t
    }
    fn layout(&mut self, s: &str, f: Font, max: f32, wrap: Wrap, spans: &[Span]) -> Text {
        let (up, down) = self.rise(f.face, f.weight);
        let u: Vec<u16> = s.encode_utf16().collect();
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u.len() as u32 };
        unsafe {
            let make = |name: PCWSTR| self.dw.CreateTextFormat(name, None, DWRITE_FONT_WEIGHT(f.weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size, w!("pt-BR"));
            let format = make(PCWSTR(self.names[f.face as usize].as_ptr())).or_else(|_| make(w!("Segoe UI"))).expect("sem letras no Windows");
            let lh = f.size * f.line;
            let _ = format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lh, (lh - f.size * (up + down)) / 2.0 + f.size * up);
            let _ = format.SetWordWrapping(if wrap == Wrap::One { DWRITE_WORD_WRAPPING_NO_WRAP } else { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK });
            if wrap == Wrap::One && max.is_finite() { if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&format) { let _ = format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign); } }
            let l = self.dw.CreateTextLayout(&u, &format, if max.is_finite() { max.max(0.0) } else { 1e6 }, 1e6).expect("texto");
            if f.gap != 0.0 { if let Ok(l1) = l.cast::<IDWriteTextLayout1>() { let _ = l1.SetCharacterSpacing(0.0, f.gap * f.size, 0.0, all); } }
            for x in spans {
                let a = to16(s, x.from);
                let range = DWRITE_TEXT_RANGE { startPosition: a, length: to16(s, x.to) - a };
                if let Ok(b) = self.dc.CreateSolidColorBrush(&cf(x.color), None) { let _ = l.SetDrawingEffect(&b, range); }
                if x.weight != f.weight && x.weight > 0 { let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT(x.weight as i32), range); }
                if x.under { let _ = l.SetUnderline(true, range); }
                if x.pad > 0.0 { if let (Ok(l1), Some(z)) = (l.cast::<IDWriteTextLayout1>(), s[x.from..x.to].chars().next_back()) {
                    let end = DWRITE_TEXT_RANGE { startPosition: a + range.length - z.len_utf16() as u32, length: z.len_utf16() as u32 };
                    let _ = l1.SetCharacterSpacing(x.pad, 0.0, 0.0, DWRITE_TEXT_RANGE { startPosition: a, length: 1 });
                    let _ = l1.SetCharacterSpacing(if end.startPosition == a { x.pad } else { 0.0 }, x.pad, 0.0, end);
                } }
            }
            let mut m = Default::default();
            let _ = l.GetMetrics(&mut m);
            Text { layout: l, w: m.widthIncludingTrailingWhitespace.min(if max.is_finite() { max.max(0.0) } else { f32::MAX }), h: lh * m.lineCount.max(1) as f32, lines: m.lineCount.max(1), line_h: lh, key: 0, emoji: s.chars().any(|c| matches!(c as u32, 0x1F000..=0x1FAFF | 0x2300..=0x23FF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F)), ready: RefCell::default() }
        }
    }
    pub fn put(&self, t: &Text, x: f32, y: f32, c: Rgb) {
        if self.skip(rect(x - 8.0, y - 8.0, t.w + 16.0, t.h + 16.0)) || t.emoji && self.stamp(t, x, y, c).is_ok() { return; }
        unsafe { self.dc.DrawTextLayout(Vector2 { X: self.snap(x), Y: self.snap(y) }, &t.layout, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT); }
    }
    /// Emoji colorido custa caro (mais de 1 ms cada um, a cada pintura) e ignora a opacidade da tinta: pinto uma vez numa imagem e depois só carimbo.
    fn stamp(&self, t: &Text, x: f32, y: f32, c: Rgb) -> Result<()> {
        let (m, k, ink) = (self.snap(8.0), self.scale, Rgb(c.0, c.1, c.2, 1.0));
        let (w, h) = (((t.w + m * 2.0) * k).ceil(), ((t.h + m * 2.0) * k).ceil());
        if w * h > 2e6 { return Err(windows::core::Error::empty()); }
        let mut ready = t.ready.borrow_mut();
        if ready.as_ref().is_none_or(|r| r.0 != ink) {
            unsafe {
                let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
                let rt = self.dc.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w / k, height: h / k }), Some(&D2D_SIZE_U { width: w as u32, height: h as u32 }), Some(&format), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                rt.BeginDraw();
                rt.Clear(None);
                self.brush.SetColor(&cf(ink));
                rt.DrawTextLayout(Vector2 { X: m, Y: m }, &t.layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                rt.EndDraw(None, None)?;
                *ready = Some((ink, rt.GetBitmap()?));
            }
        }
        let r = rect(self.snap(x) - m, self.snap(y) - m, w / k, h / k);
        if let Some((_, b)) = &*ready { unsafe { self.dc.DrawBitmap(b, Some(&rf(r)), c.3 * self.fade, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None); } }
        Ok(())
    }
    /// Letras pintadas com uma faixa de cores que anda (`phase` de 0 a 1).
    pub fn put_flow(&self, t: &Text, x: f32, y: f32, stops: &[(f32, Rgb)], span: f32, phase: f32) {
        if self.skip(rect(x, y, t.w, t.h)) { return; }
        unsafe {
            let st: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: cf(s.1.a(self.fade)) }).collect();
            let rt: &ID2D1RenderTarget = &self.dc;
            let Ok(col) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_WRAP) else { return };
            let a = x - phase * span;
            let Ok(b) = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a, Y: y }, endPoint: Vector2 { X: a + span, Y: y } }, None, &col) else { return };
            self.dc.DrawTextLayout(Vector2 { X: self.snap(x), Y: self.snap(y) }, &t.layout, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }
    /// Brilho em volta das letras: elas borradas (`blur` como no text-shadow) e pintadas de `c`. O borrão fica guardado.
    pub fn glow(&mut self, t: &Text, x: f32, y: f32, blur: f32, c: Rgb) {
        let pad = (blur * 1.6).ceil() + 2.0;
        if t.w <= 0.0 || self.skip(rect(x - pad, y - pad, t.w + pad * 2.0, t.h + pad * 2.0)) { return; }
        let (key, now) = ((t.key, blur.to_bits()), self.frame);
        if !self.glows.contains_key(&key) { let Ok(b) = (unsafe { self.blurred(t, blur, pad) }) else { return }; self.glows.insert(key, (b, now)); }
        let g = self.glows.get_mut(&key).unwrap();
        g.1 = now;
        let b = g.0.clone();
        unsafe {
            let s = b.GetSize();
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);   // exigido para pintar com máscara
            self.dc.FillOpacityMask(&b, self.ink(c), Some(&rf(rect(x - pad, y - pad, s.width, s.height))), None);
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }
    unsafe fn blurred(&mut self, t: &Text, blur: f32, pad: f32) -> Result<ID2D1Bitmap1> {
        unsafe {
            if self.side.is_none() {
                let dc = self.dc.GetDevice()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let fx = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                self.side = Some((dc, fx));
            }
            let (dc, fx) = self.side.as_ref().unwrap();
            let dpi = 96.0 * self.scale;
            dc.SetDpi(dpi, dpi);
            let size = D2D_SIZE_U { width: ((t.w + pad * 2.0) * self.scale).ceil() as u32, height: ((t.h + pad * 2.0) * self.scale).ceil() as u32 };
            let make = || dc.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: dpi, dpiY: dpi, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, colorContext: Default::default() });
            let (sharp, soft) = (make()?, make()?);
            let white = dc.CreateSolidColorBrush(&cf(WHITE), None)?;
            dc.SetTarget(&sharp);
            dc.BeginDraw();
            dc.Clear(None);
            dc.DrawTextLayout(Vector2 { X: pad, Y: pad }, &t.layout, &white, D2D1_DRAW_TEXT_OPTIONS_NONE);
            dc.EndDraw(None, None)?;
            fx.SetInput(0, &sharp, true);
            fx.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(blur / 2.0).to_le_bytes())?;
            dc.SetTarget(&soft);
            dc.BeginDraw();
            dc.Clear(None);
            dc.DrawImage(&fx.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            dc.EndDraw(None, None)?;
            dc.SetTarget(None);
            fx.SetInput(0, None, true);
            Ok(soft)
        }
    }
    /// Faixa de cores (`stops` de 0 a 1), deitada ou em pé.
    pub fn grad(&self, r: Rect, radius: f32, stops: &[(f32, Rgb)], down: bool) {
        if self.skip(r) || r.empty() { return; }
        unsafe {
            let st: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: cf(s.1.a(self.fade)) }).collect();
            let rt: &ID2D1RenderTarget = &self.dc;
            let Ok(col) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let end = if down { Vector2 { X: r.x, Y: r.b() } } else { Vector2 { X: r.r(), Y: r.y } };
            let Ok(b) = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.x, Y: r.y }, endPoint: end }, None, &col) else { return };
            self.dc.FillRoundedRectangle(&rr(r, radius), &b);
        }
    }

    // ---------------- ícones, imagens e vídeos ----------------
    /// Desenho 24×24 do app dentro do quadrado `r`.
    pub fn icon(&mut self, name: &str, r: Rect, c: Rgb) { self.icon_w(name, r, c, 0.0) }
    /// `width` = grossura do traço (0 = a do desenho).
    pub fn icon_w(&mut self, name: &str, r: Rect, c: Rgb, width: f32) {
        if self.skip(r) { return; }
        let shapes = match self.icons.get(name) { Some(s) => s.clone(), None => { let s = Rc::new(self.shapes(name)); self.icons.insert(name.into(), s.clone()); s } };
        let k = r.w / 24.0;
        unsafe {
            self.dc.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: r.x, M32: r.y });
            for s in shapes.iter() { if s.fill { self.dc.FillGeometry(&s.geo, self.ink(c), None); } else { self.dc.DrawGeometry(&s.geo, self.ink(c), if width > 0.0 { width } else { s.width }, &self.round); } }
            self.dc.SetTransform(&Matrix3x2::identity());
        }
    }
    fn shapes(&self, name: &str) -> Vec<Shape> {
        use crate::icons::Seg;
        let Some(icon) = crate::icons::get(name) else { crate::log(&format!("[tela] ícone que não existe: {name}")); return vec![] };
        icon.shapes.iter().filter_map(|s| unsafe {
            let geo = self.fac.cast::<ID2D1Factory>().ok()?.CreatePathGeometry().ok()?;
            let k = geo.Open().ok()?;
            let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
            let mut open = false;
            for g in &s.segs {
                match *g {
                    Seg::Move(x, y) => { if open { k.EndFigure(D2D1_FIGURE_END_OPEN); } k.BeginFigure(v(x, y), if s.fill { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW }); open = true; }
                    Seg::Line(x, y) if open => k.AddLine(v(x, y)),
                    Seg::Curve(c) if open => k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(c[0], c[1]), point2: v(c[2], c[3]), point3: v(c[4], c[5]) }),
                    Seg::Close if open => { k.EndFigure(D2D1_FIGURE_END_CLOSED); open = false; }
                    _ => {}
                }
            }
            if open { k.EndFigure(D2D1_FIGURE_END_OPEN); }
            k.Close().ok()?;
            Some(Shape { geo, fill: s.fill, width: s.width })
        }).collect()
    }
    pub fn img(&mut self, key: u64) -> Option<Rc<Img>> { let f = self.frame; self.imgs.get_mut(&key).map(|x| { x.1 = f; x.0.clone() }) }
    pub fn load(&mut self, key: u64, p: &Picture) -> Option<Rc<Img>> {
        let mut frames = vec![];
        for f in &p.frames {
            let b = unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(f.px.as_ptr().cast()), p.w * 4, &D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_NONE, colorContext: Default::default(),
            }) }.ok()?;
            frames.push((b, f.ms));
        }
        let i = Rc::new(Img { w: p.w as f32, h: p.h as f32, total: if frames.len() > 1 { frames.iter().map(|f| f.1).sum() } else { 0 }, frames });
        self.imgs.insert(key, (i.clone(), self.frame));
        Some(i)
    }
    /// Não vou mais usar tão cedo: devolve a memória já.
    pub fn unload(&mut self, key: u64) { self.imgs.remove(&key); }
    /// `ms` escolhe o quadro das imagens animadas.
    pub fn image(&self, i: &Img, r: Rect, radius: f32, fit: Fit, ms: u64) {
        if self.skip(r) || r.empty() || i.frames.is_empty() { return; }
        let mut n = 0;
        if i.total > 0 { let mut t = (ms % i.total as u64) as u32; while n + 1 < i.frames.len() && t >= i.frames[n].1 { t -= i.frames[n].1; n += 1; } }
        let (kx, ky) = (r.w / i.w, r.h / i.h);
        let k = if fit == Fit::Cover { kx.max(ky) } else { kx.min(ky) };
        let (w, h) = (i.w * k, i.h * k);
        let (x, y) = (r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0);
        let area = if fit == Fit::Cover { r } else { rect(x, y, w, h) };
        unsafe {
            let Ok(b) = self.dc.CreateBitmapBrush(&i.frames[n].0, Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: if k < 0.6 { D2D1_INTERPOLATION_MODE_ANISOTROPIC } else { D2D1_INTERPOLATION_MODE_LINEAR } }), Some(&D2D1_BRUSH_PROPERTIES { opacity: self.fade, transform: Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y } })) else { return };
            self.dc.FillRoundedRectangle(&rr(area, radius), &b);
        }
    }
    /// Abre um buraco na interface: aparece o que está embaixo (o vídeo).
    fn hole(&self, r: Rect, radius: f32) {
        unsafe {
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            self.brush.SetColor(&cf(Rgb(0.0, 0.0, 0.0, 0.0)));
            self.dc.FillRoundedRectangle(&rr(r, radius), &self.brush);
            self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }
    /// Quem põe os vídeos na tela: as janelas separadas usam o mesmo, porque a imagem aparece nos dois lugares.
    pub fn comp(&self) -> &IDCompositionDevice { &self.comp }
    /// Vídeo inteiro dentro de `r` (sobra vira faixa preta). `false` = ainda não chegou imagem.
    pub fn video(&mut self, slot: &Arc<Slot>, r: Rect, radius: f32) -> bool { self.video_as(slot, r, radius, false) }
    /// `mirror`: como num espelho (a minha própria câmera).
    pub fn video_as(&mut self, slot: &Arc<Slot>, r: Rect, radius: f32, mirror: bool) -> bool {
        let Some(s) = slot.get() else { return false };
        if self.dry || r.empty() { return true; }
        let (w, h) = (s.size.0 as f32, s.size.1 as f32);
        let k = (r.w / w).min(r.h / h);
        let (mut vw, mut vh) = (w * k, h * k);
        if r.w - vw < 1.5 { vw = r.w; }
        if r.h - vh < 1.5 { vh = r.h; }
        let v = r.mid(vw, vh);
        let bar = (r.w - vw).max(r.h - vh) / 2.0;
        self.hole(v, (radius - bar).max(0.0));
        let q = self.scale;
        self.places.push((slot.clone(), if mirror { [v.r() * q, v.y * q, -v.w * q, v.h * q] } else { [v.x * q, v.y * q, v.w * q, v.h * q] }));
        true
    }

    /// Foto do que está na tela, com os vídeos (só para os testes).
    #[cfg(feature = "teste")]
    pub fn photo(&self) -> Option<(u32, u32, Vec<u8>)> {
        unsafe {
            let ctx = self.d3d.GetImmediateContext().ok()?;
            let mut out = read(&self.d3d, &ctx, &self.swap.GetBuffer(1).ok()?)?;
            let (w, h) = self.px;
            for v in self.videos.iter().rev() {
                let Some(s) = v.slot.get() else { continue };
                let t: ID3D11Texture2D = s.swap.GetBuffer(0).ok()?;
                let dev = t.GetDevice().ok()?;
                let pic = read(&dev, &dev.GetImmediateContext().ok()?, &t)?;
                let (sw, sh) = s.size;
                let p = v.place;
                for y in (p[3].max(0.0) as u32)..((p[3] + p[1] * sh as f32).min(h as f32) as u32) {
                    let (a, b) = (p[2], p[2] + p[0] * sw as f32);   // ao contrário = espelhado
                    for x in (a.min(b).max(0.0) as u32)..(a.max(b).min(w as f32) as u32) {
                        let o = (y * w + x) as usize * 4;
                        let a = out[o + 3] as u32;
                        if a == 255 { continue; }
                        let (sx, sy) = ((((x as f32 - p[2]) / p[0]) as u32).min(sw - 1), (((y as f32 - p[3]) / p[1]) as u32).min(sh - 1));
                        let i = (sy * sw + sx) as usize * 4;
                        for c in 0..3 { out[o + c] = (out[o + c] as u32 + pic[i + c] as u32 * (255 - a) / 255).min(255) as u8; }
                        out[o + 3] = 255;
                    }
                }
            }
            Some((w, h, out))
        }
    }
}
#[cfg(feature = "teste")]
unsafe fn read(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, t: &ID3D11Texture2D) -> Option<Vec<u8>> {
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        t.GetDesc(&mut d);
        (d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0);
        let mut s = None;
        dev.CreateTexture2D(&d, None, Some(&mut s)).ok()?;
        let s = s?;
        ctx.CopyResource(&s, t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
        let row = d.Width as usize * 4;
        let mut out = Vec::with_capacity(row * d.Height as usize);
        for y in 0..d.Height as usize { out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), row)); }
        ctx.Unmap(&s, 0);
        Some(out)
    }
}
