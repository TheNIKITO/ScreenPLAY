//! O programa é o próprio instalador: aberto como "ScreenPLAY-Setup-x.exe" (ou com `/S`, como a versão em Electron chama
//! as atualizações dela), ele se copia para a pasta do app, tira a versão antiga e abre o novo.
//! Também cuida de "iniciar com o Windows" e de desinstalar.
use std::{ffi::OsString, io::{Error, Result as Io}, os::windows::{ffi::OsStringExt, process::CommandExt}, path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, PROPERTYKEY, WIN32_ERROR},
        Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
        System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, StructuredStorage::PROPVARIANT}, Diagnostics::ToolHelp::*, Registry::*, Threading::*},
        UI::{Shell::{*, PropertiesSystem::IPropertyStore}, WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MESSAGEBOX_STYLE, IDYES, MessageBoxW}},
    },
    core::{GUID, HSTRING, Interface, PWSTR, w},
};

#[cfg(not(feature = "teste"))]
pub fn version() -> &'static str { env!("CARGO_PKG_VERSION") }
/// Testes: o número fica numa marca que o teste troca dentro do arquivo, para fingir uma versão mais nova.
#[cfg(feature = "teste")]
pub fn version() -> &'static str { #[used] static MARK: [u8; 14] = *concat!("SPVERSAO=", env!("CARGO_PKG_VERSION")).as_bytes().first_chunk().unwrap(); static V: std::sync::OnceLock<String> = std::sync::OnceLock::new(); V.get_or_init(|| String::from_utf8_lossy(&unsafe { std::ptr::read_volatile(&MARK) }[9..]).into_owned()) }
/// O mesmo nome que a versão em Electron usa: atalhos fixados na barra e "iniciar com o Windows" continuam valendo.
pub const APP_ID: &str = "com.screenplay.app";
const EXE: &str = "ScreenPLAY.exe";
const ABOUT: &str = "Transmita a tela do PC para seus amigos, com ou sem som (sem microfone).";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\c4e9fe9e-d20b-5853-b961-07028c367102";
const OLD_KEY: &str = "Software\\c4e9fe9e-d20b-5853-b961-07028c367102";

/// Onde cada coisa fica. Nos testes tudo vai para uma pasta à parte, e o registro para uma chave à parte.
pub struct Places { pub dir: PathBuf, pub desktop: PathBuf, pub menu: PathBuf, reg: String, fake: bool }
impl Places {
    pub fn new() -> Places {
        #[cfg(feature = "teste")]
        if let Some(r) = std::env::var_os("SP_RAIZ").map(PathBuf::from) {
            return Places { dir: r.join("Programs").join("screenplay"), desktop: r.join("Desktop"), menu: r.join("Menu"), reg: format!("Software\\ScreenPLAY-teste\\{}\\", r.file_name().unwrap_or_default().to_string_lossy()), fake: true };
        }
        let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
        Places {
            dir: known(&FOLDERID_LocalAppData).unwrap_or_else(|| env("LOCALAPPDATA")).join("Programs").join("screenplay"),
            desktop: known(&FOLDERID_Desktop).unwrap_or_else(|| env("USERPROFILE").join("Desktop")),
            menu: known(&FOLDERID_Programs).unwrap_or_else(|| env("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs")),
            reg: String::new(), fake: false,
        }
    }
    pub fn exe(&self) -> PathBuf { self.dir.join(EXE) }
    fn key(&self, k: &str) -> String { format!("{}{k}", self.reg) }
}
impl Default for Places { fn default() -> Self { Places::new() } }
fn known(id: &GUID) -> Option<PathBuf> { unsafe { let p: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?; let s = PathBuf::from(OsString::from_wide(p.as_wide())); CoTaskMemFree(Some(p.0 as *const _)); Some(s) } }

/// Este processo é o app instalado? (só ele se atualiza e pode iniciar com o Windows)
pub fn installed() -> bool { std::env::current_exe().is_ok_and(|e| same(&e, &Places::new().exe())) }
fn same(a: &Path, b: &Path) -> bool { a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy()) }

// ---------------- registro ----------------
fn check(e: WIN32_ERROR) -> Io<()> { if e.0 == 0 { Ok(()) } else { Err(Error::from_raw_os_error(e.0 as i32)) } }
fn put(key: &str, name: &str, data: &[u8], kind: REG_VALUE_TYPE) -> Io<()> { check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), kind.0, Some(data.as_ptr() as *const _), data.len() as u32) }) }
fn put_str(key: &str, name: &str, v: &str) -> Io<()> { put(key, name, &v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>(), REG_SZ) }
fn read(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (k, n, mut len) = (HSTRING::from(key), HSTRING::from(name), 0u32);
    unsafe {
        check(RegGetValueW(HKEY_CURRENT_USER, &k, &n, kind, None, None, Some(&mut len))).ok()?;
        let mut b = vec![0u8; len as usize];
        check(RegGetValueW(HKEY_CURRENT_USER, &k, &n, kind, None, Some(b.as_mut_ptr() as *mut _), Some(&mut len))).ok()?;
        b.truncate(len as usize);
        Some(b)
    }
}
fn read_str(key: &str, name: &str) -> Option<String> { let b = read(key, name, RRF_RT_REG_SZ)?; let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect(); Some(String::from_utf16_lossy(&u)) }
fn unset(key: &str, name: &str) { let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) }; }
fn drop_key(key: &str) { let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) }; }

// ---------------- iniciar com o Windows ----------------
/// (inicia com o Windows?, minimizado?)
pub fn auto_start() -> (bool, bool) {
    let p = Places::new();
    let Some(v) = read_str(&p.key(RUN), APP_ID) else { return (false, false) };
    // O Gerenciador de Tarefas do Windows guarda à parte quem foi desativado por lá (primeiro byte ímpar).
    let off = read(&p.key(&RUN.replace("\\Run", "\\Explorer\\StartupApproved\\Run")), APP_ID, RRF_RT_REG_BINARY).is_some_and(|b| b.first().is_some_and(|x| x & 1 == 1));
    (!off && v.to_lowercase().contains(&p.exe().to_string_lossy().to_lowercase()), v.contains("--minimiz"))
}
pub fn set_auto_start(on: bool, minimized: bool) -> bool {
    let p = Places::new();
    unset(&p.key(&RUN.replace("\\Run", "\\Explorer\\StartupApproved\\Run")), APP_ID);
    if !on { unset(&p.key(RUN), APP_ID); return true; }
    put_str(&p.key(RUN), APP_ID, &format!("\"{}\"{}", p.exe().display(), if minimized { " --minimized" } else { "" })).is_ok()
}

// ---------------- instalar ----------------
/// Ao abrir: tira o que a troca não conseguiu apagar e os instaladores guardados pela versão em Electron (uns 200 MB).
pub fn tidy(updated: bool) {
    if !installed() { return; }
    std::thread::spawn(move || {
        let (old, cache) = (Places::new().dir.join("ScreenPLAY.antigo"), PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("screenplay-updater"));
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            let _ = std::fs::remove_file(&old);
            if updated && cache.join("pending").exists() { for f in ["installer.exe", "current.blockmap"] { let _ = std::fs::remove_file(cache.join(f)); } let _ = std::fs::remove_dir_all(cache.join("pending")); let _ = std::fs::remove_dir(&cache); }
            if !old.exists() && !(updated && cache.join("pending").exists()) { return; }
        }
    });
}
/// Um instalador da versão em Electron, por cima desta (se um dia for preciso voltar), chama o "desinstalador" assim: é só dar o lugar.
pub fn gives_way(args: &[String]) -> bool { args.iter().any(|a| a.starts_with("_?=")) }
pub fn give_way() -> i32 { let p = Places::new(); close_running(&p.dir); let exe = p.exe(); match retry(|| match std::fs::remove_file(&exe) { Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()), r => r }) { Ok(()) => 0, Err(_) => 2 } }

/// Aberto para instalar? Pelo nome do arquivo (quem baixou do site) ou pelos avisos que a atualização manda.
pub fn wants(args: &[String]) -> bool {
    args.iter().any(|a| a == "/S" || a == "--updated")
        || std::env::current_exe().ok().and_then(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase())).is_some_and(|n| n.starts_with("screenplay-setup"))
}
/// Faz a instalação inteira e devolve o código de saída.
pub fn main(args: &[String]) -> i32 {
    let has = |k: &str| args.iter().any(|a| a == k);
    let (quiet, update) = (has("/S"), has("--updated"));
    let p = Places::new();
    if !quiet && !update && p.exe().exists() && newer(&p) {
        say("Você já tem uma versão mais nova do ScreenPLAY instalada.", MB_ICONINFORMATION);
        open(&p, &[]);
        return 0;
    }
    let fresh = !p.exe().exists();
    let r = install(&p, fresh);
    match &r { Ok(()) => crate::log(&format!("[instalar] versão {} instalada", version())), Err(e) => crate::log(&format!("[instalar] FALHOU: {e}")) }
    // Deu errado no meio? O que estava instalado continua lá e abre do mesmo jeito.
    if !quiet || has("--force-run") { if p.exe().exists() { open(&p, if update { &["--atualizado"] } else { &[] }); } }
    if let Err(e) = r { if !quiet { say(&format!("Não consegui instalar o ScreenPLAY.\n\n{e}\n\nFeche o ScreenPLAY, se estiver aberto, e tente de novo."), MB_ICONERROR); } return 2; }
    0
}
fn say(text: &str, icon: MESSAGEBOX_STYLE) -> bool { if std::env::var_os("TAV_HIDDEN").is_some() { return true; } unsafe { MessageBoxW(None, &HSTRING::from(text), w!("ScreenPLAY"), icon | if icon == MB_ICONQUESTION { MB_YESNO } else { MB_OK }) == IDYES } }
fn newer(p: &Places) -> bool { read_str(&p.key(UNINSTALL), "DisplayVersion").is_some_and(|v| crate::update::parse(&v) > crate::update::parse(version())) }
fn open(p: &Places, args: &[&str]) { if let Err(e) = Command::new(p.exe()).args(args).current_dir(&p.dir).spawn() { crate::log(&format!("[instalar] não consegui abrir: {e}")); } }

fn install(p: &Places, fresh: bool) -> Io<()> {
    std::fs::create_dir_all(&p.dir)?;
    let me = std::env::current_exe()?;
    let (exe, new, old) = (p.exe(), p.dir.join("ScreenPLAY.novo"), p.dir.join("ScreenPLAY.antigo"));
    // Primeiro a cópia inteira ao lado (é o passo que pode faltar espaço), depois a troca, que é instantânea.
    std::fs::copy(&me, &new).inspect_err(|_| { let _ = std::fs::remove_file(&new); })?;
    let size = std::fs::metadata(&me)?.len();
    if std::fs::metadata(&new)?.len() != size { let _ = std::fs::remove_file(&new); return Err(Error::other("a cópia ficou incompleta")); }
    let _ = std::fs::OpenOptions::new().write(true).open(&new).and_then(|f| f.sync_all());
    let _ = std::fs::remove_file(me_mark(&new));   // sem a marca de "baixado da internet": o Windows não pergunta de novo a cada abertura
    close_running(&p.dir);
    if !fresh {
        let _ = std::fs::remove_file(&old);
        if let Err(e) = retry(|| std::fs::rename(&exe, &old)) { let _ = std::fs::remove_file(&new); return Err(e); }
    }
    if let Err(e) = retry(|| replace(&new, &exe)) {
        if !fresh { let _ = std::fs::rename(&old, &exe); }   // volta a antiga
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    // Daqui para baixo o app novo já está no lugar: nada disso pode impedir de abrir.
    clean(&p.dir);
    for _ in 0..10 { if std::fs::remove_file(&old).is_ok() || !old.exists() { break; } std::thread::sleep(Duration::from_millis(150)); }   // o antivírus pode segurar: o app tira ao abrir (`tidy`)
    let menu = p.menu.join("ScreenPLAY.lnk");
    if fresh || !menu.exists() { warn("atalho do menu", shortcut(&menu, &exe)); }
    if fresh { warn("atalho da área de trabalho", shortcut(&p.desktop.join("ScreenPLAY.lnk"), &exe)); }
    register(p, size);
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };   // ícones novos na hora
    Ok(())
}
fn warn<E: std::fmt::Display>(what: &str, r: Result<(), E>) { if let Err(e) = r { crate::log(&format!("[instalar] {what}: {e}")); } }
fn me_mark(f: &Path) -> OsString { let mut s = f.as_os_str().to_owned(); s.push(":Zone.Identifier"); s }
fn replace(from: &Path, to: &Path) -> Io<()> { unsafe { MoveFileExW(&HSTRING::from(from.as_os_str()), &HSTRING::from(to.as_os_str()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }.map_err(|e| Error::other(e.message())) }
/// O antivírus ou o próprio app fechando pode segurar o arquivo por uns segundos.
fn retry(mut f: impl FnMut() -> Io<()>) -> Io<()> {
    let end = Instant::now() + Duration::from_secs(12);
    loop { match f() { Ok(()) => return Ok(()), Err(e) if Instant::now() > end => return Err(e), Err(_) => std::thread::sleep(Duration::from_millis(150)) } }
}
/// Espera o app instalado (e só ele: pela pasta do programa) se fechar; depois de um tempo, encerra.
fn close_running(dir: &Path) {
    let start = Instant::now();
    loop {
        let left = running(dir);
        if left.is_empty() || start.elapsed() > Duration::from_secs(15) { return; }
        if start.elapsed() > Duration::from_secs(5) { for pid in left { unsafe { if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) { let _ = TerminateProcess(h, 0); let _ = CloseHandle(h); } } } }
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn running(dir: &Path) -> Vec<u32> {
    let base = format!("{}\\", dir.to_string_lossy().to_lowercase());
    let mut out = vec![];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if e.th32ProcessID != std::process::id() && let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let (mut b, mut n) = ([0u16; 1024], 1024u32);
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() && String::from_utf16_lossy(&b[..n as usize]).to_lowercase().starts_with(&base) { out.push(e.th32ProcessID); }
                let _ = CloseHandle(h);
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}
/// Tira o que a versão em Electron deixou. Só os nomes que ela instala: se alguém guardou outra coisa na pasta, fica.
fn clean(dir: &Path) {
    const FILES: [&str; 18] = ["LICENSE.electron.txt", "LICENSES.chromium.html", "Uninstall ScreenPLAY.exe", "chrome_100_percent.pak", "chrome_200_percent.pak", "d3dcompiler_47.dll", "dxcompiler.dll", "dxil.dll", "ffmpeg.dll", "icudtl.dat", "libEGL.dll", "libGLESv2.dll", "resources.pak", "snapshot_blob.bin", "v8_context_snapshot.bin", "vk_swiftshader.dll", "vk_swiftshader_icd.json", "vulkan-1.dll"];
    for f in FILES { let _ = std::fs::remove_file(dir.join(f)); }
    if dir.join("resources").join("app.asar").exists() { let _ = std::fs::remove_dir_all(dir.join("resources")); }
    if dir.join("locales").join("en-US.pak").exists() { let _ = std::fs::remove_dir_all(dir.join("locales")); }
}
fn shortcut(at: &Path, exe: &Path) -> windows::core::Result<()> {
    if let Some(d) = at.parent() { let _ = std::fs::create_dir_all(d); }
    let (at, exe) = (at.to_path_buf(), exe.to_path_buf());
    crate::os::sta(move || unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe.as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(Path::new("")).as_os_str()))?;
        l.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
        l.SetDescription(&HSTRING::from(ABOUT))?;
        let s: IPropertyStore = l.cast()?;   // para o botão da barra de tarefas e o atalho fixado serem um só
        s.SetValue(&PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 }, &PROPVARIANT::from(APP_ID))?;
        s.Commit()?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    })
}
fn register(p: &Places, size: u64) {
    let k = p.key(UNINSTALL);
    let exe = p.exe().display().to_string();
    for (n, v) in [("DisplayName", "ScreenPLAY".to_string()), ("DisplayVersion", version().into()), ("Publisher", "TheNIKITO".into()), ("DisplayIcon", format!("{exe},0")), ("InstallLocation", p.dir.display().to_string()), ("UninstallString", format!("\"{exe}\" --desinstalar")), ("QuietUninstallString", format!("\"{exe}\" --desinstalar /S"))] { warn(n, put_str(&k, n, &v)); }
    for (n, v) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", (size / 1024) as u32)] { warn(n, put(&k, n, &v.to_le_bytes(), REG_DWORD)); }
    drop_key(&p.key(OLD_KEY));
}

// ---------------- desinstalar ----------------
/// Tira o app e os atalhos. A conta e os ajustes ficam (instalar de novo volta como estava).
pub fn uninstall(args: &[String]) -> i32 {
    let p = Places::new();
    if let Some(i) = args.iter().position(|a| a == "--limpar") { return sweep(&p, args.get(i + 1).and_then(|s| s.parse().ok())); }
    if !args.iter().any(|a| a == "/S") && !say("Desinstalar o ScreenPLAY deste PC?\n\nSua conta, seus grupos e suas conversas continuam guardados.", MB_ICONQUESTION) { return 1; }
    // Um programa não apaga a si mesmo: uma cópia na pasta temporária termina o serviço.
    let tmp = std::env::temp_dir().join(format!("screenplay-tirar-{}.exe", std::process::id()));
    let ok = std::env::current_exe().and_then(|e| std::fs::copy(e, &tmp)).and_then(|_| Command::new(&tmp).args(["--desinstalar", "--limpar", &std::process::id().to_string()]).current_dir(std::env::temp_dir()).spawn());
    match ok { Ok(_) => 0, Err(e) => { say(&format!("Não consegui desinstalar: {e}"), MB_ICONERROR); 2 } }
}
fn sweep(p: &Places, wait: Option<u32>) -> i32 {
    if let Some(pid) = wait { unsafe { if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(h, 10_000); let _ = CloseHandle(h); } } }
    close_running(&p.dir);
    let exe = p.exe();
    let _ = retry(|| match std::fs::remove_file(&exe) { Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()), r => r });
    for f in ["ScreenPLAY.antigo", "ScreenPLAY.novo"] { let _ = std::fs::remove_file(p.dir.join(f)); }
    clean(&p.dir);
    let _ = std::fs::remove_dir(&p.dir);   // só sai se ficou vazia
    for l in [p.menu.join("ScreenPLAY.lnk"), p.desktop.join("ScreenPLAY.lnk")] { let _ = std::fs::remove_file(l); }
    for k in [UNINSTALL, OLD_KEY] { drop_key(&p.key(k)); }
    unset(&p.key(RUN), APP_ID);
    crate::update::forget();
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    // Esta cópia temporária se apaga quando terminar.
    if let Ok(me) = std::env::current_exe() { let _ = Command::new("cmd").raw_arg(format!("/d /c ping -n 3 127.0.0.1 >nul & del /q \"{}\"", me.display())).creation_flags(CREATE_NO_WINDOW.0).spawn(); }
    0
}
impl Places { pub fn is_fake(&self) -> bool { self.fake } }
