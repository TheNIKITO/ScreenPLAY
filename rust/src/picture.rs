//! Imagens: abrir, reduzir, cortar e salvar, só com o que o Windows já tem (WIC).
//! Quase tudo que passa por aqui veio de fora (fotos dos amigos, conversas): nada de travar nem encher a memória com arquivo estranho.
use crate::{data::{FILE_MAX, cut}, fb::jwt::{b64, to_b64}};
use std::{marker::PhantomData, mem::ManuallyDrop, sync::{Arc, OnceLock}};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::Imaging::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage, STATFLAG_NONAME, STREAM_SEEK_SET, StructuredStorage::{PROPBAG2, PROPVARIANT, PropVariantClear}},
            Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_R4, VT_UI1, VT_UI2},
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{GUID, Interface, PCWSTR, PWSTR, Result, w},
};

/// BGRA com a transparência já multiplicada, linhas coladas (w*4 bytes). `ms` = tempo na tela (gif); 0 = imagem parada.
#[derive(Clone)]
pub struct Frame { pub px: Arc<[u8]>, pub ms: u32 }
#[derive(Clone)]
pub struct Picture { pub w: u32, pub h: u32, pub frames: Vec<Frame> }

const OPEN_MAX: usize = 64 << 20;        // arquivo maior nem tenta abrir
const PIXELS_IN: u64 = 120_000_000;      // foto de 108 megapixels de celular ainda abre
const PIXELS_OUT: f64 = 40e6;            // o que fica na memória depois de aberta (160 MB)
const GIF_MEM: u64 = 64 << 20;
const GIF_WORK: u64 = 1_500_000_000;     // pontos somados de todos os quadros: passou disso, só o primeiro

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Png, Jpeg, Webp, Gif, Bmp }
/// Pelo começo do arquivo (o nome pode mentir).
pub fn kind(b: &[u8]) -> Option<Kind> {
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => Kind::Png,
        [0xff, 0xd8, 0xff, ..] => Kind::Jpeg,
        [b'G', b'I', b'F', b'8', ..] => Kind::Gif,
        [b'B', b'M', ..] => Kind::Bmp,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Kind::Webp,
        _ => return None,
    })
}
impl Kind {
    pub fn mime(self) -> &'static str { match self { Kind::Png => "image/png", Kind::Jpeg => "image/jpeg", Kind::Webp => "image/webp", Kind::Gif => "image/gif", Kind::Bmp => "image/bmp" } }
    fn format(self) -> GUID { match self { Kind::Png => GUID_ContainerFormatPng, Kind::Jpeg => GUID_ContainerFormatJpeg, Kind::Webp => GUID_ContainerFormatWebp, Kind::Gif => GUID_ContainerFormatGif, Kind::Bmp => GUID_ContainerFormatBmp } }
}

/// Cabe em `max` de lado sem deformar nem aumentar.
fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    let k = (max.max(1) as f64 / w.max(h).max(1) as f64).min((PIXELS_OUT / (w as f64 * h as f64).max(1.0)).sqrt()).min(1.0);
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

// ---------------- abrir ----------------
struct Open<'a> { f: IWICImagingFactory, dec: IWICBitmapDecoder, kind: Kind, _bytes: PhantomData<&'a [u8]> }
fn factory() -> Result<IWICImagingFactory> {
    // Deixa as threads comuns usarem as peças do Windows sem mexer na da janela (que precisa do outro modo por causa do arrastar e soltar).
    static ON: OnceLock<bool> = OnceLock::new();
    ON.get_or_init(|| unsafe { CoIncrementMTAUsage() }.is_ok());
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER) }
}
fn open(bytes: &[u8]) -> Option<Open<'_>> {
    let kind = kind(bytes)?;
    if bytes.len() > OPEN_MAX { return None; }
    unsafe {
        let f = factory().ok()?;
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(bytes).ok()?;
        let dec = f.CreateDecoder(&kind.format(), &GUID_VendorMicrosoft).ok()?;
        dec.Initialize(&s, WICDecodeMetadataCacheOnDemand).ok()?;
        Some(Open { f, dec, kind, _bytes: PhantomData })
    }
}
/// Este Windows abre webp? (É uma extensão da loja, que já vem no Windows 10 e 11 comuns.)
pub fn webp_ok() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| b64("UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA").and_then(|b| decode(&b, 8)).is_some())
}

fn number(q: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u32> {
    unsafe {
        let mut v = PROPVARIANT::default();
        q.GetMetadataByName(name, &mut v).ok()?;
        let a = &v.Anonymous.Anonymous;
        let n = match a.vt { VT_UI1 => Some(a.Anonymous.bVal as u32), VT_UI2 => Some(a.Anonymous.uiVal as u32), _ => None };
        let _ = PropVariantClear(&mut v);
        n
    }
}
/// Rotação que o celular guardou na foto (1 = nenhuma, até 8).
fn turn(o: &Open, fr: &IWICBitmapFrameDecode) -> u32 {
    if matches!(o.kind, Kind::Gif | Kind::Bmp) { return 1; }
    unsafe { fr.GetMetadataQueryReader() }.ok().and_then(|q| number(&q, w!("System.Photo.Orientation"))).filter(|t| (1..=8).contains(t)).unwrap_or(1)
}
fn dims(s: &IWICBitmapSource) -> Option<(u32, u32)> { let (mut w, mut h) = (0, 0); unsafe { s.GetSize(&mut w, &mut h) }.ok()?; (w > 0 && h > 0 && w as u64 * h as u64 <= PIXELS_IN).then_some((w, h)) }

/// Cores guardadas em outro padrão (foto de iPhone, impressão em CMYK…) → as da tela.
unsafe fn screen_colors(f: &IWICImagingFactory, fr: &IWICBitmapFrameDecode) -> Option<IWICBitmapSource> {
    unsafe {
        let mut n = 0;
        fr.GetColorContexts(&mut [], &mut n).ok()?;
        if n == 0 || n > 8 { return None; }
        let mut all: Vec<Option<IWICColorContext>> = (0..n).map(|_| f.CreateColorContext().ok()).collect();
        fr.GetColorContexts(&mut all, &mut n).ok()?;
        let from = all.into_iter().flatten().find(|c| c.GetType().is_ok_and(|t| t == WICColorContextProfile))?;
        let mut len = 0;
        let _ = from.GetProfileBytes(&mut [], &mut len);   // só pergunta o tamanho (o Windows reclama da falta de espaço, mas responde)
        if len == 0 || len > 4 << 20 { return None; }
        let mut p = vec![0u8; len as usize];
        from.GetProfileBytes(&mut p, &mut len).ok()?;
        if p.windows(4).any(|x| x == b"sRGB") || p.windows(8).any(|x| x == b"s\0R\0G\0B\0") { return None; }   // já é o da tela
        let to = f.CreateColorContext().ok()?;
        to.InitializeFromExifColorSpace(1).ok()?;
        let t = f.CreateColorTransformer().ok()?;
        t.Initialize(fr, &from, &to, &GUID_WICPixelFormat32bppBGRA).ok()?;
        t.cast().ok()
    }
}
/// Qualquer formato → BGRA com a transparência multiplicada.
unsafe fn bgra(f: &IWICImagingFactory, s: &IWICBitmapSource) -> Option<IWICBitmapSource> {
    unsafe {
        let c = f.CreateFormatConverter().ok()?;
        c.Initialize(s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        c.cast().ok()
    }
}
unsafe fn scaled(f: &IWICImagingFactory, s: IWICBitmapSource, w: u32, h: u32) -> Option<IWICBitmapSource> {
    unsafe {
        if dims(&s)? == (w, h) { return Some(s); }
        let c = f.CreateBitmapScaler().ok()?;
        c.Initialize(&s, w, h, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        c.cast().ok()
    }
}
unsafe fn pixels(s: &IWICBitmapSource) -> Option<Vec<u8>> {
    let (w, h) = dims(s)?;
    let mut px = vec![0u8; w as usize * h as usize * 4];
    unsafe { s.CopyPixels(std::ptr::null(), w * 4, &mut px) }.ok()?;
    Some(px)
}
/// Pontos daqui → fonte para o Windows (a memória é copiada).
unsafe fn from_px(f: &IWICImagingFactory, w: u32, h: u32, px: &[u8]) -> Option<IWICBitmapSource> { unsafe { f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, px) }.ok()?.cast().ok() }

/// Aplica a rotação guardada na foto.
fn spin(px: Vec<u8>, w: u32, h: u32, t: u32) -> (Vec<u8>, u32, u32) {
    if t <= 1 || t > 8 { return (px, w, h); }
    let (w, h) = (w as usize, h as usize);
    let (nw, nh) = if t >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; px.len()];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match t { 2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y), 5 => (y, x), 6 => (y, h - 1 - x), 7 => (w - 1 - y, h - 1 - x), _ => (w - 1 - y, x) };
            let (a, b) = ((y * nw + x) * 4, (sy * w + sx) * 4);
            out[a..a + 4].copy_from_slice(&px[b..b + 4]);
        }
    }
    (out, nw as u32, nh as u32)
}

/// Abre png, jpeg, webp, gif ou bmp. `max` = maior lado: se passar, reduz com boa qualidade.
/// Gif animado traz todos os quadros já montados (se passar de 64 MB, só o primeiro).
pub fn decode(bytes: &[u8], max: u32) -> Option<Picture> {
    let o = open(bytes)?;
    if o.kind == Kind::Gif { return gif(&o, max, false); }
    let (px, w, h) = still(&o, max)?;
    Some(Picture { w, h, frames: vec![Frame { px: px.into(), ms: 0 }] })
}
/// Só a primeira imagem.
fn first(bytes: &[u8], max: u32) -> Option<(Vec<u8>, u32, u32)> {
    let o = open(bytes)?;
    if o.kind != Kind::Gif { return still(&o, max); }
    let p = gif(&o, max, true)?;
    Some((p.frames.first()?.px.to_vec(), p.w, p.h))
}
/// Parada e pequena, mesmo que o arquivo seja animado.
pub fn thumb(bytes: &[u8], max: u32) -> Option<Picture> { let (px, w, h) = first(bytes, max)?; Some(Picture { w, h, frames: vec![Frame { px: px.into(), ms: 0 }] }) }
fn still(o: &Open, max: u32) -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        let fr = o.dec.GetFrame(0).ok()?;
        let (w0, h0) = dims(&fr.cast().ok()?)?;
        let (w, h) = fit(w0, h0, max);
        // Se a conversão de cores não servir para este arquivo, abre do jeito comum.
        let try_with = |s: IWICBitmapSource| pixels(&scaled(&o.f, bgra(&o.f, &s)?, w, h)?);
        let px = screen_colors(&o.f, &fr).and_then(try_with).or_else(|| try_with(fr.cast().ok()?))?;
        Some(spin(px, w, h, turn(o, &fr)))
    }
}
/// O mesmo, de um endereço "data:image/…;base64,…".
pub fn from_url(url: &str, max: u32) -> Option<Picture> { decode(&b64(url.strip_prefix("data:image/")?.split_once(";base64,")?.1)?, max) }

/// Tamanho original (já com a rotação da foto do celular aplicada), sem abrir a imagem inteira.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let o = open(bytes)?;
    if o.kind == Kind::Gif { return Some(gif_size(&o)?); }
    let fr = unsafe { o.dec.GetFrame(0) }.ok()?;
    let (w, h) = dims(&fr.cast().ok()?)?;
    Some(if turn(&o, &fr) >= 5 { (h, w) } else { (w, h) })
}

// ---------------- gif ----------------
fn gif_size(o: &Open) -> Option<(u32, u32)> {
    let q = unsafe { o.dec.GetMetadataQueryReader() }.ok();
    let n = |k| q.as_ref().and_then(|q| number(q, k)).unwrap_or(0);
    let (mut w, mut h) = (n(w!("/logscrdesc/Width")), n(w!("/logscrdesc/Height")));
    if w == 0 || h == 0 { (w, h) = dims(&unsafe { o.dec.GetFrame(0) }.ok()?.cast().ok()?)?; }
    (w as u64 * h as u64 <= PIXELS_OUT as u64).then_some((w, h))
}
/// Cada quadro do gif é um remendo por cima do anterior: aqui saem inteiros, prontos para mostrar.
fn gif(o: &Open, max: u32, one: bool) -> Option<Picture> {
    unsafe {
        let (sw, sh) = gif_size(o)?;
        let (w, h) = fit(sw, sh, max);
        let mut n = o.dec.GetFrameCount().ok()?.max(1);
        if one || n > 4000 || (w as u64 * h as u64 * 4 * n as u64) > GIF_MEM || sw as u64 * sh as u64 * n as u64 > GIF_WORK { n = 1; }
        let row = sw as usize * 4;
        let mut canvas = vec![0u8; row * sh as usize];
        let mut frames: Vec<Frame> = vec![];
        for i in 0..n {
            // Arquivo cortado no meio: fica com os quadros que vieram.
            let Ok(fr) = o.dec.GetFrame(i) else { break };
            let q = fr.GetMetadataQueryReader().ok();
            let num = |k| q.as_ref().and_then(|q| number(q, k)).unwrap_or(0);
            let (left, top, delay, after) = (num(w!("/imgdesc/Left")).min(sw), num(w!("/imgdesc/Top")).min(sh), num(w!("/grctlext/Delay")), num(w!("/grctlext/Disposal")));
            // Só o pedaço que cabe na figura (arquivo estragado pode dizer que o remendo é gigante ou fica fora dela).
            let read = || { let s: IWICBitmapSource = fr.cast().ok()?; let d = dims(&s)?; let (c, r) = (d.0.min(sw - left), d.1.min(sh - top)); let mut v = vec![0u8; (c * r * 4) as usize]; if !v.is_empty() { bgra(&o.f, &s)?.CopyPixels(&WICRect { X: 0, Y: 0, Width: c as i32, Height: r as i32 }, c * 4, &mut v).ok()?; } Some((v, c as usize, r as usize)) };
            let Some((px, cols, rows)) = read() else { if frames.is_empty() { return None; } break };
            let old = (after == 3).then(|| canvas.clone());
            for y in 0..rows {
                let (a, b) = ((top as usize + y) * row + left as usize * 4, y * cols * 4);
                for (to, from) in canvas[a..a + cols * 4].chunks_exact_mut(4).zip(px[b..b + cols * 4].chunks_exact(4)) { if from[3] != 0 { to.copy_from_slice(from); } }
            }
            let shown = if (w, h) == (sw, sh) { canvas.clone() } else { pixels(&scaled(&o.f, from_px(&o.f, sw, sh, &canvas)?, w, h)?)? };
            // Sem tempo marcado (ou quase nada), os navegadores usam 100 ms.
            frames.push(Frame { px: shown.into(), ms: if n == 1 { 0 } else if delay <= 1 { 100 } else { delay * 10 } });
            match after {
                2 => for y in 0..rows { let a = (top as usize + y) * row + left as usize * 4; canvas[a..a + cols * 4].fill(0); },
                3 => if let Some(c) = old { canvas = c; },
                _ => {}
            }
        }
        if let [only] = &mut frames[..] { only.ms = 0; }
        (!frames.is_empty()).then_some(Picture { w, h, frames })
    }
}

// ---------------- salvar ----------------
fn option(vt: windows::Win32::System::Variant::VARENUM, v: VARIANT_0_0_0) -> VARIANT { VARIANT { Anonymous: VARIANT_0 { Anonymous: ManuallyDrop::new(VARIANT_0_0 { vt, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: v }) } } }
unsafe fn save(container: GUID, mut format: GUID, w: u32, h: u32, px: &[u8], opts: &[(PCWSTR, VARIANT)]) -> Result<Vec<u8>> {
    unsafe {
        let f = factory()?;
        let out = SHCreateMemStream(None).ok_or(E_FAIL)?;
        let enc = f.CreateEncoder(&container, &GUID_VendorMicrosoft)?;
        enc.Initialize(&out, WICBitmapEncoderNoCache)?;
        let (mut fr, mut bag) = (None, None);
        enc.CreateNewFrame(&mut fr, &mut bag)?;
        let fr: IWICBitmapFrameEncode = fr.ok_or(E_FAIL)?;
        if let Some(b) = &bag { for (k, v) in opts { b.Write(1, &PROPBAG2 { pstrName: PWSTR(k.0 as *mut u16), ..Default::default() }, v)?; } }
        fr.Initialize(bag.as_ref())?;
        fr.SetSize(w, h)?;
        let want = format;
        fr.SetPixelFormat(&mut format)?;
        if format != want { return Err(E_FAIL.into()); }
        fr.WritePixels(h, (px.len() / h.max(1) as usize) as u32, px)?;
        fr.Commit()?;
        enc.Commit()?;
        let mut st = Default::default();
        out.Stat(&mut st, STATFLAG_NONAME)?;
        let (mut v, mut n) = (vec![0u8; st.cbSize as usize], 0);
        out.Seek(0, STREAM_SEEK_SET, None)?;
        out.Read(v.as_mut_ptr() as *mut _, v.len() as u32, Some(&mut n)).ok()?;
        v.truncate(n as usize);
        Ok(v)
    }
}
/// Tem alguma parte transparente? (254 é arredondamento de editor de imagem, não transparência.)
fn clear(px: &[u8]) -> bool { px.chunks_exact(4).any(|p| p[3] < 250) }
fn bgr(px: &[u8]) -> Vec<u8> { px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect() }
/// `full` = sem economizar nas cores (texto colorido fica nítido).
fn jpeg(w: u32, h: u32, px: &[u8], quality: f32, full: bool) -> Option<Vec<u8>> {
    let sub = if full { WICJpegYCrCbSubsampling444 } else { WICJpegYCrCbSubsampling420 };
    let opts = [(w!("ImageQuality"), option(VT_R4, VARIANT_0_0_0 { fltVal: quality })), (w!("JpegYCrCbSubsampling"), option(VT_UI1, VARIANT_0_0_0 { bVal: sub.0 as u8 }))];
    unsafe { save(GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, w, h, &bgr(px), &opts) }.ok()
}
/// Pixels BGRA (transparência normal, sem multiplicar) → arquivo PNG.
pub fn png(w: u32, h: u32, px: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w as u64 * h as u64 > PIXELS_IN || px.len() != w as usize * h as usize * 4 { return None; }
    let opts = [(w!("FilterOption"), option(VT_UI1, VARIANT_0_0_0 { bVal: WICPngFilterAdaptive.0 as u8 }))];
    let solid = px.chunks_exact(4).all(|p| p[3] == 255);
    unsafe { if solid { save(GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, w, h, &bgr(px), &opts) } else { save(GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, w, h, px, &opts) } }.ok()
}
/// Desfaz a multiplicação da transparência (para salvar ou copiar).
pub fn straight(px: &[u8]) -> Vec<u8> {
    px.chunks_exact(4).flat_map(|p| { let a = p[3] as u32; let f = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 }; [f(p[0]), f(p[1]), f(p[2]), p[3]] }).collect()
}
fn png_of(w: u32, h: u32, px: &[u8]) -> Option<Vec<u8>> { if clear(px) { png(w, h, &straight(px)) } else { png(w, h, &px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect::<Vec<u8>>()) } }
fn url(mime: &str, b: &[u8]) -> String { format!("data:{mime};base64,{}", to_b64(b)) }
fn small(px: &[u8], w: u32, h: u32, max: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = fit(w, h, max);
    let f = factory().ok()?;
    unsafe { Some((pixels(&scaled(&f, from_px(&f, w, h, px)?, nw, nh)?)?, nw, nh)) }
}

/// Foto de perfil ou de grupo: corta o quadrado (em pixels do original) e reduz para 160×160.
/// Devolve um "data:image/…" que as regras do banco aceitam (até 150.000 letras).
pub fn avatar(bytes: &[u8], x: f32, y: f32, side: f32) -> Option<String> {
    const N: u32 = 160;
    let (w, h) = size(bytes)?;
    let ok = |v: f32, max: f32| if v.is_finite() { v.clamp(0.0, max.max(0.0)) } else { 0.0 };
    let side = ok(side, w.min(h) as f32).max(1.0);
    let (x, y) = (ok(x, w as f32 - side), ok(y, h as f32 - side));
    // Abre já reduzida: o quadrado fica com até 640 pontos, que sobra para 160.
    let k = (N as f32 * 4.0 / side).min(1.0);
    let (px, pw, ph) = first(bytes, (w.max(h) as f32 * k).ceil() as u32)?;
    let k = pw as f32 / w as f32;
    let s = ((side * k).round() as u32).clamp(1, pw.min(ph));
    let (left, top) = (((x * k).round() as u32).min(pw - s) as usize, ((y * k).round() as u32).min(ph - s) as usize);
    let crop: Vec<u8> = (top..top + s as usize).flat_map(|r| { let a = (r * pw as usize + left) * 4; px[a..a + s as usize * 4].iter().copied() }).collect();
    let f = factory().ok()?;
    let px = unsafe { pixels(&scaled(&f, from_px(&f, s, s, &crop)?, N, N)?)? };
    let u = if clear(&px) { url("image/png", &png_of(N, N, &px)?) } else { url("image/jpeg", &jpeg(N, N, &px, 0.9, false)?) };
    (u.len() <= 150_000).then_some(u)
}

/// Imagem para mandar na conversa, com as mesmas contas da versão em Electron.
pub struct Ready { pub bytes: Vec<u8>, pub name: String, pub mime: String, pub w: u32, pub h: u32, pub thumb: String }
const CHAT_MAX: usize = 40 << 20;      // acima disso vai como arquivo, do jeito que está
const SIDE: u32 = 2048;
const THUMB: usize = 78_000;           // as regras do banco recusam miniatura com mais de 80.000 letras
const PIECE: usize = 540_000;          // um pedaço de anexo no banco
/// `None` = não é imagem que dê para mostrar (vai como arquivo comum).
/// Reduz para 2048 e refaz o arquivo: assim o lugar onde a foto foi tirada não vai junto. Gif de até 4 MB vai como está, para animar.
pub fn ready(bytes: Vec<u8>, name: &str) -> Option<Ready> {
    let k = kind(&bytes)?;
    if bytes.len() > CHAT_MAX { return None; }
    let (w, h) = size(&bytes)?;
    let (px, pw, ph) = first(&bytes, SIDE)?;
    let (holes, drawn) = (clear(&px), matches!(k, Kind::Png | Kind::Bmp | Kind::Gif));   // `drawn`: print ou desenho, não foto
    let mut thumb = if k == Kind::Gif && bytes.len() <= 56_000 { url("image/gif", &bytes) } else { String::new() };
    if thumb.is_empty() && (holes || drawn) {
        for max in if holes { &[480, 400, 320][..] } else { &[480] } {
            let (s, sw, sh) = small(&px, pw, ph, *max)?;
            let u = url("image/png", &png_of(sw, sh, &s)?);
            if u.len() <= THUMB { thumb = u; break; }
        }
    }
    // Foto: jpeg. Desenho: fica o menor dos dois. Transparente que não coube: perde a transparência (fundo do chat).
    if thumb.is_empty() || drawn && !holes && !thumb.starts_with("data:image/gif") {
        for (max, q) in [(480, 0.75), (400, 0.6), (320, 0.5), (320, 0.3)] {
            let (mut s, sw, sh) = small(&px, pw, ph, max)?;
            if holes { for p in s.chunks_exact_mut(4) { let a = 255 - p[3] as u32; for (c, b) in p.iter_mut().zip([0x1a, 0x17, 0x15, 0xff]) { *c = (*c as u32 + a * b / 255).min(255) as u8; } } }
            let u = url("image/jpeg", &jpeg(sw, sh, &s, q, false)?);
            if u.len() <= THUMB { if thumb.is_empty() || u.len() < thumb.len() { thumb = u; } break; }
        }
    }
    if thumb.is_empty() { return None; }
    let (bytes, mime, ext) = if k == Kind::Gif && bytes.len() <= 4 << 20 { (bytes, "image/gif", "gif") } else {
        let mut out = None;
        for max in [SIDE, 1600, 1280, 1024, 800] {
            let (s, sw, sh) = if max == SIDE { (px.clone(), pw, ph) } else { small(&px, pw, ph, max)? };
            if holes || drawn { let p = png_of(sw, sh, &s)?; if p.len() <= if holes { FILE_MAX } else { PIECE } { out = Some((p, "image/png", "png")); break; } }
            if !holes { let j = jpeg(sw, sh, &s, 0.9, drawn)?; if j.len() <= FILE_MAX { out = Some((j, "image/jpeg", "jpg")); break; } }
        }
        out?
    };
    let base = match name.rfind('.') { Some(i) if i + 1 < name.len() => &name[..i], _ => name };
    let base = cut(if base.trim().is_empty() { "imagem" } else { base }, 119 - ext.len());
    Some(Ready { bytes, name: format!("{base}.{ext}"), mime: mime.into(), w, h, thumb })
}
/// Qualquer imagem → PNG do tamanho original.
pub fn to_png(bytes: &[u8]) -> Option<Vec<u8>> { let (px, w, h) = first(bytes, u32::MAX)?; png_of(w, h, &px) }
