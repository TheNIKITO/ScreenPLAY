//! Só o áudio de um programa: qual programa é dono da janela, o nome dele e o cartão parado que vai no lugar da imagem.
//! O cartão é um vídeo comum de uma imagem só: quem assiste numa versão antiga, numa janela separada ou no OBS também vê.
//! Nada da janela entra nele, nem o título (pode ter coisa particular): só o nome e o ícone do programa.
use super::{gpu::Gpu, sources::Sheet};
use windows::{
    Win32::{
        Foundation::{CloseHandle, COLORREF, E_FAIL, HANDLE, HWND, LPARAM, RECT},
        Graphics::{Direct3D11::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::*},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, Result, w},
};

pub const SIZE: (u32, u32) = (1280, 720);
const ICON: i32 = 128;
const STILL_ACTIVE: u32 = 259;

/// O programa dono da janela (0 = a janela não existe mais). Apps da loja moram dentro de uma moldura do Windows, que não toca nada.
pub fn of(h: isize) -> u32 {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe {
            let o = &mut *(out.0 as *mut (u32, u32));
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != 0 && pid != o.0 { o.1 = pid; return false.into(); }
        }
        true.into()
    }
    let h = HWND(h as _);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut b = [0u16; 64];
        let n = GetClassNameW(h, &mut b) as usize;
        if String::from_utf16_lossy(&b[..n]) != "ApplicationFrameWindow" { return pid; }
        let mut o = (pid, 0u32);
        let _ = EnumChildWindows(Some(h), Some(each), LPARAM(&raw mut o as isize));
        if o.1 != 0 { o.1 } else { pid }
    }
}

struct Proc(HANDLE);
unsafe impl Send for Proc {}
impl Drop for Proc { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
impl Proc {
    fn open(pid: u32) -> Option<Proc> { if pid == 0 { return None; } unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().map(Proc) } }
    fn over(&self) -> bool { let mut c = 0; unsafe { GetExitCodeProcess(self.0, &mut c).is_ok() && c != STILL_ACTIVE } }
    fn path(&self) -> Option<HSTRING> {
        let (mut b, mut n) = ([0u16; 1024], 1023u32);
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()?; }
        Some(HSTRING::from_wide(&b[..n as usize]))
    }
}

/// "Spotify", "Google Chrome"… Sem isso escrito no programa, o nome do arquivo.
pub fn name(pid: u32) -> Option<String> {
    let path = Proc::open(pid)?.path()?;
    let file = path.to_string();
    describe(&path).or_else(|| Some(file.rsplit('\\').next()?.trim_end_matches(".exe").to_string())).filter(|s| !s.is_empty())
}
fn describe(path: &HSTRING) -> Option<String> {
    unsafe {
        let n = GetFileVersionInfoSizeW(path, None);
        if n == 0 { return None; }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(path, None, n, b.as_mut_ptr().cast()).ok()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool() || len < 4 { return None; }
        let (lang, page) = (*(p as *const u16), *(p as *const u16).add(1));
        let key = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{page:04x}\\FileDescription"));
        if !VerQueryValueW(b.as_ptr().cast(), &key, &mut p, &mut len).as_bool() || len == 0 { return None; }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len as usize));
        let s = crate::data::one_line(s.trim_end_matches('\0'), 40);
        (!s.is_empty()).then_some(s)
    }
}

/// O cartão. Dá a imagem uma vez; acaba quando o programa fecha (fechar só a janela não para o som).
pub struct Poster { tex: Option<ID3D11Texture2D>, proc: Option<Proc> }
impl Poster {
    pub fn new(gpu: &Gpu, pid: u32) -> Result<Poster> {
        let proc = Proc::open(pid);
        if pid == 0 || proc.as_ref().is_some_and(|p| p.over()) { return Err(E_FAIL.into()); }
        let sheet = paint(&name(pid).unwrap_or_else(|| "Som de um programa".into()), proc.as_ref().and_then(|p| p.path())).ok_or(E_FAIL)?;
        // O desenho do Windows deixa a transparência zerada.
        let px: Vec<u8> = sheet.px().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let tex = gpu.texture(SIZE.0, SIZE.1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0), Default::default())?;
        unsafe { gpu.ctx.UpdateSubresource(&tex, 0, None, px.as_ptr().cast(), SIZE.0 * 4, 0); }
        Ok(Poster { tex: Some(tex), proc })
    }
    pub fn take(&mut self) -> Option<ID3D11Texture2D> { self.tex.take() }
    pub fn gone(&self) -> bool { self.proc.as_ref().is_some_and(|p| p.over()) }
}

fn paint(name: &str, path: Option<HSTRING>) -> Option<Sheet> {
    let (w, h) = (SIZE.0 as i32, SIZE.1 as i32);
    let s = Sheet::new(w, h)?;
    let bgr = |c: u32| COLORREF((c & 0xff) << 16 | c & 0xff00 | c >> 16);
    unsafe {
        let b = CreateSolidBrush(bgr(0x15171a));
        FillRect(s.dc, &RECT { left: 0, top: 0, right: w, bottom: h }, b);
        let _ = DeleteObject(b.into());
        SetBkMode(s.dc, TRANSPARENT);
        let text = |t: &str, face: PCWSTR, size: i32, weight: i32, color: u32, y: i32| {
            let f = CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, face);
            let old = SelectObject(s.dc, f.into());
            SetTextColor(s.dc, bgr(color));
            let mut t: Vec<u16> = t.encode_utf16().collect();
            let mut r = RECT { left: 80, top: y, right: w - 80, bottom: y + size * 3 / 2 };
            DrawTextW(s.dc, &mut t, &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(s.dc, old);
            let _ = DeleteObject(f.into());
        };
        let mut icon = [HICON::default()];
        if let Some(p) = path {
            let mut full = [0u16; 260];
            if p.len() < 260 { full[..p.len()].copy_from_slice(&p); PrivateExtractIconsW(&full, 0, ICON, ICON, Some(&mut icon), None, 0); }
        }
        if !icon[0].is_invalid() {
            let _ = DrawIconEx(s.dc, (w - ICON) / 2, 200, icon[0], ICON, ICON, 0, None, DI_NORMAL);
            let _ = DestroyIcon(icon[0]);
        } else { text("\u{E767}", w!("Segoe MDL2 Assets"), 110, 400, 0xa0a7af, 182); }
        text(name, w!("Segoe UI"), 60, 700, 0xf2f3f5, 362);
        text("Só o áudio", w!("Segoe UI"), 34, 400, 0xa0a7af, 462);
    }
    Some(s)
}
