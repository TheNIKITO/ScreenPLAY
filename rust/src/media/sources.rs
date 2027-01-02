//! O que dá para transmitir: os monitores e as janelas abertas, com miniatura e ícone.
//! As miniaturas saem do desenho comum do Windows (GDI): funciona em todo PC e não acende borda nem pisca nada.
use super::capture::{self, Source};
use crate::picture::{Frame, Picture};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM},
        Graphics::{Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute}, Gdi::*},
        System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    },
    core::{BOOL, PCWSTR, PWSTR},
};
windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, to: HDC, flags: u32) -> BOOL);

/// `label` = como aparece no cartão; `short` = "Tela 1" (só com mais de um monitor); `main` = monitor principal; `min` = janela minimizada (só serve para o áudio).
#[derive(Clone, PartialEq, Debug)]
pub struct Item { pub source: Source, pub label: String, pub short: String, pub main: bool, pub min: bool }
impl Item { pub fn screen(&self) -> bool { matches!(self.source, Source::Screen(_)) } }

/// Os monitores (na ordem da mesa) e depois as janelas (a da frente primeiro).
pub fn list() -> Vec<Item> {
    #[cfg(feature = "teste")]
    if let Some(l) = fake::list() { return l; }
    let all = capture::screens();
    let many = all.len() > 1;
    let mut out: Vec<Item> = all.iter().enumerate().map(|(i, m)| {
        let name = if many { format!("Tela {}", i + 1) } else { "Tela inteira".into() };
        let size = format!("{}×{}", m.rect.right - m.rect.left, m.rect.bottom - m.rect.top);
        Item { source: Source::Screen(m.handle), label: format!("{name} · {size}{}", if many && m.primary { " (principal)" } else { "" }), short: if many { name } else { String::new() }, main: m.primary, min: false }
    }).collect();
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL { unsafe { (*(out.0 as *mut Vec<HWND>)).push(h); } true.into() }
    let mut wins: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&raw mut wins as isize)); }
    out.extend(wins.into_iter().filter_map(|h| Some(Item { source: Source::Window(h.0 as isize), label: title(h)?, short: String::new(), main: false, min: unsafe { IsIconic(h).as_bool() } })));
    out
}
/// O nome da janela, se é de um programa aberto de verdade: aparece na barra de tarefas.
fn title(h: HWND) -> Option<String> {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return None; }
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if owned && style & WS_EX_APPWINDOW.0 == 0 || style & WS_EX_TOOLWINDOW.0 != 0 { return None; }
        let (mut pid, mut hidden) = (0u32, 0u32);
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4);   // outra área de trabalho, app suspenso
        if pid == GetCurrentProcessId() || hidden != 0 { return None; }
        let mut b = [0u16; 512];
        let n = GetClassNameW(h, &mut b) as usize;
        if ["Progman", "Button", "Windows.UI.Core.CoreWindow"].contains(&String::from_utf16_lossy(&b[..n]).as_str()) { return None; }
        let n = GetWindowTextW(h, &mut b) as usize;
        let s = String::from_utf16_lossy(&b[..n]).trim().to_string();
        (!s.is_empty() && answers(h)).then_some(s)
    }
}
/// Janela travada prenderia quem pergunta: melhor nem tentar.
fn answers(h: HWND) -> bool { unsafe { !IsHungAppWindow(h).as_bool() && SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 80, None).0 != 0 } }

/// Papel de desenho do Windows: BGRA, de cima para baixo.
pub(super) struct Sheet { pub dc: HDC, bmp: HBITMAP, old: HGDIOBJ, px: *mut u8, w: i32, h: i32 }
impl Sheet {
    pub fn new(w: i32, h: i32) -> Option<Sheet> {
        if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) { return None; }
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut px = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut px, None, 0) else { let _ = DeleteDC(dc); return None };
            Some(Sheet { dc, bmp, old: SelectObject(dc, bmp.into()), px: px.cast(), w, h })
        }
    }
    fn len(&self) -> usize { self.w as usize * self.h as usize * 4 }
    pub fn px(&self) -> &[u8] { unsafe { let _ = GdiFlush(); std::slice::from_raw_parts(self.px, self.len()) } }
}
impl Drop for Sheet { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteObject(self.bmp.into()); let _ = DeleteDC(self.dc); } } }

/// Foto de agora, cabendo em `max` pontos.
pub fn thumb(s: Source, max: (u32, u32)) -> Option<Picture> {
    #[cfg(feature = "teste")]
    if fake::on() { return fake::thumb(s, max); }
    let (sheet, part) = match s { Source::Screen(m) => screen(m)?, Source::Window(h) if unsafe { IsIconic(HWND(h as _)).as_bool() } => return None, Source::Window(h) => window(HWND(h as _))?, Source::Camera(_) | Source::Sound(_) => return None };
    shrink(sheet.px(), sheet.w as usize, part, max)
}
fn screen(m: isize) -> Option<(Sheet, RECT)> {
    let r = capture::screens().into_iter().find(|s| s.handle == m)?.rect;
    let s = Sheet::new(r.right - r.left, r.bottom - r.top)?;
    unsafe { let d = GetDC(None); let ok = BitBlt(s.dc, 0, 0, s.w, s.h, Some(d), r.left, r.top, SRCCOPY); ReleaseDC(None, d); ok.ok()?; }
    let all = RECT { left: 0, top: 0, right: s.w, bottom: s.h };
    Some((s, all))
}
fn window(h: HWND) -> Option<(Sheet, RECT)> {
    unsafe {
        let (mut all, mut seen) = (RECT::default(), RECT::default());
        GetWindowRect(h, &mut all).ok()?;
        // O Windows conta uma beirada invisível em volta: fica só o que aparece.
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32).is_err() { seen = all; }
        let s = Sheet::new(all.right - all.left, all.bottom - all.top)?;
        const FULL_CONTENT: u32 = 2;
        if !answers(h) || !PrintWindow(h, s.dc, FULL_CONTENT).as_bool() { return None; }
        let part = RECT { left: (seen.left - all.left).clamp(0, s.w), top: (seen.top - all.top).clamp(0, s.h), right: (seen.right - all.left).clamp(0, s.w), bottom: (seen.bottom - all.top).clamp(0, s.h) };
        Some((s, part))
    }
}
/// Diminui tirando a média de cada quadradinho: fica nítido, sem serrilhado.
fn shrink(px: &[u8], line: usize, part: RECT, max: (u32, u32)) -> Option<Picture> {
    let (w, h) = ((part.right - part.left).max(0) as u32, (part.bottom - part.top).max(0) as u32);
    if w == 0 || h == 0 { return None; }
    let k = (max.0 as f32 / w as f32).min(max.1 as f32 / h as f32).min(1.0);
    let (tw, th) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    let cut = |i: u32, n: u32, all: u32| { let a = (i as u64 * all as u64 / n as u64) as usize; (a, ((i as u64 + 1) * all as u64 / n as u64).max(a as u64 + 1) as usize) };
    let cols: Vec<(usize, usize)> = (0..tw).map(|x| cut(x, tw, w)).collect();
    let mut out = vec![255u8; tw as usize * th as usize * 4];
    for (y, row) in out.chunks_exact_mut(tw as usize * 4).enumerate() {
        let (a, b) = cut(y as u32, th, h);
        for (o, &(c, d)) in row.chunks_exact_mut(4).zip(&cols) {
            let mut sum = [0u32; 3];
            for yy in a..b {
                let at = ((part.top as usize + yy) * line + part.left as usize + c) * 4;
                for p in px[at..at + (d - c) * 4].chunks_exact(4) { sum[0] += p[0] as u32; sum[1] += p[1] as u32; sum[2] += p[2] as u32; }
            }
            let n = ((b - a) * (d - c)) as u32;
            for i in 0..3 { o[i] = (sum[i] / n) as u8; }
        }
    }
    Some(Picture { w: tw, h: th, frames: vec![Frame { px: out.into(), ms: 0 }] })
}

/// O ícone do programa dono da janela.
pub fn icon(h: isize) -> Option<Picture> {
    #[cfg(feature = "teste")]
    if fake::on() { return (h != 4).then(|| fake::dots(32, 32, |x, y| if (x - 16).pow(2) + (y - 16).pow(2) < 210 { (90, (60 * h % 250) as u8, 240) } else { (0, 0, 0) })); }
    let h = HWND(h as _);
    unsafe {
        let ask = |k: u32| { let mut r = 0usize; SendMessageTimeoutW(h, WM_GETICON, WPARAM(k as usize), LPARAM(0), SMTO_ABORTIFHUNG, 80, Some(&mut r)); HICON(r as _) };
        let own = [ICON_BIG, ICON_SMALL2, ICON_SMALL].into_iter().map(ask).find(|i| !i.is_invalid())
            .or_else(|| [GCLP_HICON, GCLP_HICONSM].into_iter().map(|k| HICON(GetClassLongPtrW(h, k) as _)).find(|i| !i.is_invalid()));
        if let Some(i) = own { return draw(i); }
        // A janela não disse: usa o do arquivo do programa.
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1023u32);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let mut i = HICON::default();
        if !ok || ExtractIconExW(PCWSTR(b.as_ptr()), 0, Some(&mut i), None, 1) == 0 || i.is_invalid() { return None; }
        let out = draw(i);
        let _ = DestroyIcon(i);
        out
    }
}
/// Desenha o ícone no preto e no branco: a diferença diz o quanto cada ponto é transparente (serve para todo tipo de ícone).
fn draw(i: HICON) -> Option<Picture> {
    const N: i32 = 32;
    let (a, b) = (Sheet::new(N, N)?, Sheet::new(N, N)?);
    unsafe {
        std::ptr::write_bytes(b.px, 255, b.len());
        for s in [&a, &b] { DrawIconEx(s.dc, 0, 0, i, N, N, 0, None, DI_NORMAL).ok()?; }
    }
    let mut out = vec![0u8; a.len()];
    for ((o, p), q) in out.chunks_exact_mut(4).zip(a.px().chunks_exact(4)).zip(b.px().chunks_exact(4)) {
        o[3] = 255 - q[1].saturating_sub(p[1]);
        for k in 0..3 { o[k] = p[k].min(o[3]); }
    }
    Some(Picture { w: N as u32, h: N as u32, frames: vec![Frame { px: out.into(), ms: 0 }] })
}

/// Telas e janelas de mentira (SP_FONTES=<quantos monitores>): fotos e testes sem mostrar nada do PC.
#[cfg(feature = "teste")]
mod fake {
    use super::*;
    fn many() -> Option<isize> { std::env::var("SP_FONTES").ok()?.parse().ok() }
    pub fn on() -> bool { many().is_some() }
    pub fn list() -> Option<Vec<Item>> {
        let n = many()?;
        let mut l: Vec<Item> = (1..=n).map(|i| Item { source: Source::Screen(i), label: if n > 1 { format!("Tela {i} · 1920×1080{}", if i == 1 { " (principal)" } else { "" }) } else { "Tela inteira · 1920×1080".into() }, short: if n > 1 { format!("Tela {i}") } else { String::new() }, main: i == 1, min: false }).collect();
        l.extend(["Corrida Noturna", "Bloco de Notas", "Música para jogar - Navegador", "Fotos da viagem de fim de ano com um nome bem comprido.pdf - Leitor", "Calculadora"].iter().enumerate().map(|(i, s)| Item { source: Source::Window(i as isize + 1), label: s.to_string(), short: String::new(), main: false, min: i == 2 }));
        // uma janela de verdade (a do tocador de teste)
        if let Some(h) = std::env::var("SP_TOCA").ok().and_then(|h| h.parse().ok()) { l.push(Item { source: Source::Window(h), label: "Tocador de teste".into(), short: String::new(), main: false, min: true }); }
        Some(l)
    }
    pub fn dots(w: i32, h: i32, f: impl Fn(i32, i32) -> (u8, u8, u8)) -> Picture {
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let (r, g, b) = f(i % w, i / w); [b, g, r, if (r, g, b) == (0, 0, 0) { 0 } else { 255 }] }).collect();
        Picture { w: w as u32, h: h as u32, frames: vec![Frame { px: px.into(), ms: 0 }] }
    }
    pub fn thumb(s: Source, max: (u32, u32)) -> Option<Picture> {
        let (k, wide) = match s { Source::Screen(i) => (i as i32 * 3, true), Source::Window(i) => (i as i32, i % 3 != 2), Source::Camera(_) | Source::Sound(_) => return None };
        if s == Source::Window(3) { return None; }   // a minimizada
        let (w, h) = if wide { (max.0 as i32, max.1 as i32) } else { (max.1 as i32 * 4 / 5, max.1 as i32) };
        Some(dots(w, h, move |x, y| {
            let (u, v) = (x * 255 / w, y * 255 / h);
            let hill = 150 + ((u * k) as f32 / 40.0).sin() as i32 * 8 + ((u as f32 / (14.0 + k as f32)).sin() * 26.0) as i32;
            if v > hill { ((20 + k * 9) as u8, (40 + (255 - v) / 3) as u8, (70 + u / 8) as u8) } else { ((60 + k * 17 % 160 + v / 4).min(255) as u8, (40 + v / 2) as u8, (150 - v / 3 + k * 7 % 60) as u8) }
        }))
    }
}
