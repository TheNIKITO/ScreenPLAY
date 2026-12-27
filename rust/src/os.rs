//! O que o app pede ao Windows: copiar e colar, abrir e salvar arquivo, arrastar para dentro, avisos e energia.
use crate::picture;
use std::{cell::Cell, ffi::{OsStr, OsString}, os::windows::ffi::{OsStrExt, OsStringExt}, path::{Path, PathBuf}, time::Duration};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, POINTL, WPARAM},
        Graphics::Gdi::{BI_BITFIELDS, BITMAPV5HEADER, ScreenToClient},
        Media::{timeBeginPeriod, timeEndPeriod},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            DataExchange::*,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop},
            Power::{PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest},
            SystemInformation::GetTickCount,
            SystemServices::{MODIFIERKEYS_FLAGS, POWER_REQUEST_CONTEXT_VERSION},
            Threading::{ABOVE_NORMAL_PRIORITY_CLASS, CreateMutexW, GetCurrentProcess, NORMAL_PRIORITY_CLASS, POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0, SetPriorityClass},
        },
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{Common::{COMDLG_FILTERSPEC, ITEMIDLIST}, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, Ref, Result, implement, w},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }
fn win(h: isize) -> HWND { HWND(h as *mut _) }
/// Texto que o Windows devolveu (e que precisa ser devolvido a ele).
unsafe fn taken(p: PWSTR) -> PathBuf { unsafe { let s = PathBuf::from(OsString::from_wide(p.as_wide())); CoTaskMemFree(Some(p.0 as *const _)); s } }

// ---------------- copiar e colar ----------------
pub enum Paste { Nothing, Text(String), Files(Vec<PathBuf>), /** print ou imagem copiada, já em PNG */ Image(Vec<u8>) }
struct Clip;
impl Clip {
    /// Outro programa pode estar mexendo nela agora: insiste um pouquinho.
    fn open(hwnd: isize) -> Option<Clip> { (0..15).find_map(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(8)); } unsafe { OpenClipboard(Some(win(hwnd))) }.is_ok().then_some(Clip) }) }
    fn read(&self, format: u32) -> Option<Vec<u8>> {
        unsafe {
            let g = HGLOBAL(GetClipboardData(format).ok()?.0);
            let (n, p) = (GlobalSize(g), GlobalLock(g));
            if p.is_null() { return None; }
            let v = (n > 0 && n <= 700 << 20).then(|| std::slice::from_raw_parts(p as *const u8, n).to_vec());
            let _ = GlobalUnlock(g);
            v
        }
    }
    fn write(&self, format: u32, parts: &[&[u8]]) -> bool {
        unsafe {
            let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, parts.iter().map(|p| p.len()).sum()) else { return false };
            let mut p = GlobalLock(g) as *mut u8;
            if p.is_null() { let _ = GlobalFree(Some(g)); return false; }
            for b in parts { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()); p = p.add(b.len()); }
            let _ = GlobalUnlock(g);
            let ok = SetClipboardData(format, Some(HANDLE(g.0))).is_ok();   // deu certo = agora é do Windows
            if !ok { let _ = GlobalFree(Some(g)); }
            ok
        }
    }
}
impl Drop for Clip { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }

unsafe fn files(h: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, None).min(1000)).filter_map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
            let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
            (n > 0).then(|| PathBuf::from(OsString::from_wide(&b[..n])))
        }).collect()
    }
}
fn png_format() -> u32 { unsafe { RegisterClipboardFormatW(w!("PNG")) } }

/// O que está copiado agora. Prefere arquivos, depois imagem, depois texto.
pub fn paste(hwnd: isize) -> Paste {
    let (mut image, mut text) = (None, None);
    {
        let Some(c) = Clip::open(hwnd) else { return Paste::Nothing };
        unsafe {
            if let Ok(h) = GetClipboardData(CF_HDROP.0 as u32) { let l = files(HDROP(h.0)); if !l.is_empty() { return Paste::Files(l); } }
            if let Some(b) = c.read(png_format()).filter(|b| picture::kind(b) == Some(picture::Kind::Png)) { return Paste::Image(b); }
            // Na ordem em que o programa ofereceu: o primeiro é o original; os outros o Windows converte e podem perder a transparência.
            let mut f = EnumClipboardFormats(0);
            while f != 0 && image.is_none() { if f == CF_DIB.0 as u32 || f == CF_DIBV5.0 as u32 { image = c.read(f); } f = EnumClipboardFormats(f); }
        }
        if image.is_none() { text = c.read(CF_UNICODETEXT.0 as u32); }
    }
    if let Some(b) = image.and_then(from_dib) { return Paste::Image(b); }
    let Some(b) = text else { return Paste::Nothing };
    let s: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    if s.is_empty() { Paste::Nothing } else { Paste::Text(String::from_utf16_lossy(&s).replace("\r\n", "\n")) }
}
/// Imagem crua do Windows (BMP sem o cabeçalho do arquivo) → PNG.
fn from_dib(mut d: Vec<u8>) -> Option<Vec<u8>> {
    let at = |d: &[u8], i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (head, bits, packed, used) = (at(&d, 0)? as usize, at(&d, 12)? >> 16, at(&d, 16)?, at(&d, 32)? as usize);
    if !(40..=1024).contains(&head) || d.len() < head { return None; }
    let masks = if head == 40 { match packed { 3 => 12, 6 => 16, _ => 0 } } else { 0 };
    let colors = if bits <= 8 && used == 0 { 1usize << bits } else { used.min(256) };
    let start = head + masks + colors * 4;
    // Muito programa deixa a transparência zerada sem querer: aí não é transparente, é só lixo.
    if bits == 32 && head >= 56 && at(&d, 52)? != 0 && d.get(start..)?.chunks_exact(4).all(|p| p[3] == 0) { d[52..56].fill(0); }
    let mut file = Vec::with_capacity(d.len() + 14);
    file.extend(b"BM");
    file.extend((d.len() as u32 + 14).to_le_bytes());
    file.extend([0; 4]);
    file.extend((start as u32 + 14).to_le_bytes());
    file.append(&mut d);
    picture::to_png(&file)
}
pub fn copy_text(hwnd: isize, text: &str) -> bool {
    let Some(c) = Clip::open(hwnd) else { return false };
    let t: Vec<u8> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    unsafe { EmptyClipboard() }.is_ok() && c.write(CF_UNICODETEXT.0 as u32, &[&t])
}
/// Copia uma imagem (BGRA com a transparência multiplicada, como em `Picture`) para colar em qualquer programa.
pub fn copy_image(hwnd: isize, w: u32, h: u32, bgra: &[u8]) -> bool {
    let row = w as usize * 4;
    if w == 0 || h == 0 || bgra.len() != row * h as usize { return false; }
    let px = picture::straight(bgra);
    let png = picture::png(w, h, &px);
    let head = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32, bV5Width: w as i32, bV5Height: h as i32, bV5Planes: 1, bV5BitCount: 32, bV5Compression: BI_BITFIELDS, bV5SizeImage: px.len() as u32,
        bV5RedMask: 0xff_0000, bV5GreenMask: 0xff00, bV5BlueMask: 0xff, bV5AlphaMask: 0xff00_0000, bV5CSType: 0x7352_4742 /* sRGB */, bV5Intent: 4, ..Default::default()
    };
    let head = unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<BITMAPV5HEADER>()) };
    let rows: Vec<u8> = px.chunks_exact(row).rev().flatten().copied().collect();   // de baixo para cima, como os programas antigos esperam
    let Some(c) = Clip::open(hwnd) else { return false };
    if unsafe { EmptyClipboard() }.is_err() { return false; }
    let a = png.is_some_and(|p| c.write(png_format(), &[&p]));
    let b = c.write(CF_DIBV5.0 as u32, &[head, &rows]);
    a || b
}

// ---------------- arquivos ----------------
/// As janelas de arquivo do Windows só funcionam no modo "apartamento": usa o da thread ou abre outra só para isso.
pub fn sta<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    let init = || unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    if init() { let v = f(); unsafe { CoUninitialize() }; return v; }
    std::thread::scope(|s| s.spawn(move || { init(); let v = f(); unsafe { CoUninitialize() }; v }).join().unwrap())
}
/// Janela de escolher arquivos. `kinds`: ("Imagens", "*.png;*.jpg"); vazio = qualquer um. Trava a thread até fechar.
/// Melhor chamar de uma thread à parte: na da janela, o app continua recebendo cliques no meio da chamada.
pub fn pick(owner: isize, title: &str, kinds: &[(&str, &str)], many: bool) -> Vec<PathBuf> {
    sta(|| unsafe {
        let run = || -> Result<Vec<PathBuf>> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR | if many { FOS_ALLOWMULTISELECT } else { FILEOPENDIALOGOPTIONS(0) })?;
            if !title.is_empty() { d.SetTitle(&HSTRING::from(title))?; }
            let text: Vec<(HSTRING, HSTRING)> = kinds.iter().map(|k| (k.0.into(), k.1.into())).collect();
            let spec: Vec<COMDLG_FILTERSPEC> = text.iter().map(|t| COMDLG_FILTERSPEC { pszName: PCWSTR(t.0.as_ptr()), pszSpec: PCWSTR(t.1.as_ptr()) }).collect();
            if !spec.is_empty() { d.SetFileTypes(&spec)?; }
            d.Show((owner != 0).then_some(win(owner)))?;   // desistiu = erro
            let r = d.GetResults()?;
            (0..r.GetCount()?).map(|i| Ok(taken(r.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?))).collect()
        };
        run().unwrap_or_default()
    })
}
/// Janela de salvar: começa em Downloads, já com o nome. O Windows pergunta antes de trocar um arquivo que existe.
pub fn save_as(owner: isize, name: &str) -> Option<PathBuf> {
    let name = safe_name(name);
    sta(|| unsafe {
        let run = || -> Result<PathBuf> {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_NOREADONLYRETURN)?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Todos os arquivos"), pszSpec: w!("*.*") }])?;
            d.SetFileName(&HSTRING::from(&*name))?;
            if let Some(e) = Path::new(&*name).extension().and_then(OsStr::to_str) { d.SetDefaultExtension(&HSTRING::from(e))?; }
            if let Ok(f) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(downloads()).as_ptr()), None) { let _ = d.SetFolder(&f); }
            d.Show((owner != 0).then_some(win(owner)))?;
            Ok(taken(d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?))
        };
        run().ok()
    })
}
/// Pasta Downloads do Windows (a pessoa pode ter mudado de lugar).
pub fn downloads() -> PathBuf {
    unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).map(|p| taken(p)) }.unwrap_or_else(|_| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Downloads"))
}
/// Nome que o Windows aceita e que não sai da pasta escolhida.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut s: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let short = |s: &str| s.trim().trim_end_matches(['.', ' ']).to_string();
    s = short(&s);
    // Comprido demais: corta no meio, sem perder o final (.zip, .mp4…).
    if s.chars().count() > 150 { let ext = s.rfind('.').map(|i| s[i..].to_string()).filter(|e| e.len() <= 12).unwrap_or_default(); s = short(&s.chars().take(150 - ext.chars().count()).collect::<String>()) + &ext; }
    let base = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&&*base) || base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.ends_with(|c: char| ('1'..='9').contains(&c));   // nomes reservados do Windows
    if s.is_empty() { "arquivo".into() } else if device { format!("_{s}") } else { s }
}
/// Lugar livre na pasta: se já existe "foto.png", vira "foto (1).png".
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let name = safe_name(name);
    let (base, ext) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (&*name, "") };
    (0..10_000).map(|n| dir.join(if n == 0 { name.clone() } else { format!("{base} ({n}){ext}") })).find(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or_else(|| dir.join(format!("{base} {}{ext}", crate::util::now_ms())))
}
/// Tipo do arquivo pelo nome ("application/pdf"); vazio = o Windows não conhece.
pub fn mime(name: &str) -> String {
    let Some(ext) = Path::new(name).extension().and_then(OsStr::to_str).filter(|e| e.len() <= 12 && e.chars().all(char::is_alphanumeric)) else { return String::new() };
    let (mut b, mut n) = ([0u16; 101], 101);
    let r = unsafe { AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_CONTENTTYPE, &HSTRING::from(format!(".{ext}")), None, Some(PWSTR(b.as_mut_ptr())), &mut n) };
    if r.is_ok() && n > 1 { String::from_utf16_lossy(&b[..(n as usize - 1).min(100)]).to_lowercase() } else { String::new() }
}
/// Confere e arruma um endereço: só http/https, sem espaço, aspas ou qualquer coisa que o Windows pudesse ler como comando.
pub fn clean_url(url: &str) -> Option<String> {
    let url = url.trim();
    let (kind, rest) = url.split_once("://")?;
    let kind = kind.to_ascii_lowercase();
    if !["http", "https"].contains(&&*kind) || url.len() > 4000 || rest.chars().any(|c| c.is_control() || c.is_whitespace()) { return None; }
    if !rest.split(['/', '?', '#']).next().is_some_and(|host| host.chars().any(char::is_alphanumeric)) { return None; }
    let mut out = format!("{kind}://");
    for b in rest.bytes() { if b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") } }
    Some(out)
}
/// Abre no navegador. Só endereços http e https (`false` = não é um).
pub fn open_url(url: &str) -> bool {
    let Some(u) = clean_url(url) else { return false };
    std::thread::spawn(move || sta(|| unsafe {
        let u = HSTRING::from(u);
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, lpVerb: w!("open"), lpFile: PCWSTR(u.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let _ = ShellExecuteExW(&mut i);
    }));
    true
}
/// Abre a pasta com o arquivo marcado.
pub fn show_in_folder(file: &Path) {
    let p = wide(file);
    std::thread::spawn(move || sta(|| unsafe {
        let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(p.as_ptr()), None, &mut id, 0, None).is_ok() { let _ = SHOpenFolderAndSelectItems(id, None, 0); CoTaskMemFree(Some(id as *const _)); }
    }));
}

// ---------------- avisos e energia ----------------
/// Pisca o app na barra de tarefas (até a pessoa voltar).
pub fn flash(hwnd: isize) { let _ = unsafe { FlashWindowEx(&FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: win(hwnd), dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 }) }; }
/// Segundos sem mexer no mouse nem no teclado.
pub fn idle_secs() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut i).as_bool() { GetTickCount().wrapping_sub(i.dwTime) / 1000 } else { 0 } }
}
/// Enquanto existir, a tela não apaga nem o PC dorme (vale criar numa thread e soltar em outra).
pub struct Awake(HANDLE);
unsafe impl Send for Awake {}
unsafe impl Sync for Awake {}
pub fn awake() -> Awake { keep("ScreenPLAY: transmissão na tela", true) }
/// O PC não dorme no meio de um arquivo (a tela pode apagar).
pub fn awake_pc() -> Awake { keep("ScreenPLAY: arquivo indo de um PC para o outro", false) }
fn keep(why: &str, screen: bool) -> Awake {
    unsafe {
        let mut why = wide(why);
        let c = REASON_CONTEXT { Version: POWER_REQUEST_CONTEXT_VERSION, Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING, Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_mut_ptr()) } };
        let h = PowerCreateRequest(&c).unwrap_or_default();
        if screen { let _ = PowerSetRequest(h, PowerRequestDisplayRequired); }
        let _ = PowerSetRequest(h, PowerRequestSystemRequired);
        Awake(h)
    }
}
impl Drop for Awake { fn drop(&mut self) { unsafe { for k in [PowerRequestDisplayRequired, PowerRequestSystemRequired] { let _ = PowerClearRequest(self.0, k); } let _ = CloseHandle(self.0); } } }
/// Enquanto existir, o relógio do Windows fica preciso (1 ms em vez de 16).
pub struct Tick(());
pub fn tick() -> Tick { unsafe { timeBeginPeriod(1); } Tick(()) }
impl Drop for Tick { fn drop(&mut self) { unsafe { timeEndPeriod(1); } } }
/// Bytes livres para mim no disco desta pasta.
pub fn free_space(dir: &Path) -> Option<u64> {
    let (p, mut n) = (wide(dir), 0u64);
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(PCWSTR(p.as_ptr()), Some(&mut n), None, None) }.ok().map(|_| n)
}
/// Enquanto existir, o app passa na frente dos programas comuns na fila do processador e o relógio fica preciso.
/// É para quando estou transmitindo com um jogo pesado aberto.
pub struct Boost(());
pub fn boost() -> Boost { unsafe { let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS); timeBeginPeriod(1); } Boost(()) }
impl Drop for Boost { fn drop(&mut self) { unsafe { let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS); timeEndPeriod(1); } } }

/// Como o Windows reconhece o app na barra de tarefas (o mesmo nome dos atalhos).
pub fn app_id(id: &str) { let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) }; }

/// Uma cópia só do app. `None` = já tem uma aberta: ela recebe a mensagem `show_msg(name)` e deve chamar `front`.
pub struct Single(HANDLE);
unsafe impl Send for Single {}
unsafe impl Sync for Single {}
pub fn single(name: &str) -> Option<Single> {
    unsafe {
        match CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}"))) {
            Ok(m) if GetLastError() != ERROR_ALREADY_EXISTS => return Some(Single(m)),
            Ok(m) => { let _ = CloseHandle(m); }
            Err(e) if e.code() != ERROR_ACCESS_DENIED.to_hresult() => return Some(Single(HANDLE::default())),   // sem trava é melhor que não abrir
            Err(_) => {}
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = PostMessageW(Some(HWND_BROADCAST), show_msg(name), WPARAM(0), LPARAM(0));
        None
    }
}
impl Drop for Single { fn drop(&mut self) { if !self.0.is_invalid() { let _ = unsafe { CloseHandle(self.0) }; } } }
/// Número da mensagem "apareça" que a segunda cópia manda.
pub fn show_msg(name: &str) -> u32 { unsafe { RegisterWindowMessageW(&HSTRING::from(format!("{name}: aparecer"))) } }
/// Traz a janela para a frente, mesmo minimizada.
pub fn front(hwnd: isize) { unsafe { let h = win(hwnd); let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW }); let _ = SetForegroundWindow(h); } }

// ---------------- arrastar para dentro ----------------
/// Arrastar arquivos para a janela.
pub enum Drag { /** passou por cima (x, y da janela, tem arquivo?) */ Over(i32, i32, bool), Leave, Drop(i32, i32, Vec<PathBuf>) }
/// Soltar = para de aceitar. Precisa ser na mesma thread, antes de a janela fechar.
pub struct DropZone { hwnd: HWND, _t: IDropTarget }
impl Drop for DropZone { fn drop(&mut self) { let _ = unsafe { RevokeDragDrop(self.hwnd) }; } }
/// Precisa ser chamado na thread da janela. `on` devolve se aceita ali.
pub fn drop_zone(hwnd: isize, on: Box<dyn Fn(Drag) -> bool>) -> Option<DropZone> {
    unsafe {
        OleInitialize(None).ok()?;
        let ghost = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { hwnd: win(hwnd), on, has: Cell::new(false), ghost }.into();
        RegisterDragDrop(win(hwnd), &t).ok()?;
        Some(DropZone { hwnd: win(hwnd), _t: t })
    }
}
#[implement(IDropTarget)]
struct Target { hwnd: HWND, on: Box<dyn Fn(Drag) -> bool>, /** está trazendo arquivo? */ has: Cell<bool>, /** a figurinha que acompanha o mouse */ ghost: Option<IDropTargetHelper> }
const FILES: FORMATETC = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
impl Target {
    fn at(&self, p: &POINTL) -> (i32, i32) { let mut q = POINT { x: p.x, y: p.y }; let _ = unsafe { ScreenToClient(self.hwnd, &mut q) }; (q.x, q.y) }
    fn over(&self, p: &POINTL, effect: *mut DROPEFFECT) -> DROPEFFECT {
        let (x, y) = self.at(p);
        let yes = (self.on)(Drag::Over(x, y, self.has.get())) && self.has.get();
        unsafe { *effect = if yes { *effect & DROPEFFECT_COPY } else { DROPEFFECT_NONE }; *effect }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.has.set(data.as_ref().is_some_and(|d| unsafe { d.QueryGetData(&FILES) }.is_ok()));
        let e = self.over(p, effect);
        if let Some(g) = &self.ghost { let _ = unsafe { g.DragEnter(self.hwnd, data.as_ref(), &POINT { x: p.x, y: p.y }, e) }; }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let e = self.over(p, effect);
        if let Some(g) = &self.ghost { let _ = unsafe { g.DragOver(&POINT { x: p.x, y: p.y }, e) }; }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        (self.on)(Drag::Leave);
        if let Some(g) = &self.ghost { let _ = unsafe { g.DragLeave() }; }
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let mut l = vec![];
        if let Some(d) = data.as_ref() { unsafe { if let Ok(mut m) = d.GetData(&FILES) { l = files(HDROP(m.u.hGlobal.0)); ReleaseStgMedium(&mut m); } } }
        let e = self.over(p, effect);
        if let Some(g) = &self.ghost { let _ = unsafe { g.Drop(data.as_ref(), &POINT { x: p.x, y: p.y }, e) }; }
        let (x, y) = self.at(p);
        if e == DROPEFFECT_NONE || l.is_empty() { (self.on)(Drag::Leave); unsafe { *effect = DROPEFFECT_NONE; } } else { (self.on)(Drag::Drop(x, y, l)); }
        Ok(())
    }
}
