//! Atualização automática pelas versões do GitHub: procura ao abrir e de meia em meia hora, baixa em segundo plano, confere
//! e instala ao reiniciar, ao fechar ou na próxima abertura. Não depende da janela: se o app novo tiver um defeito e nem
//! abrir direito, ele ainda consegue buscar o conserto (ver `rescue`).
use crate::fb::http;
use std::{io::{Read, Write}, path::PathBuf, process::Command, sync::{Mutex, OnceLock}, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const FEED: &str = "https://github.com/TheNIKITO/ScreenPLAY/releases/latest/download/latest.yml";
const FILE: &str = "https://github.com/TheNIKITO/ScreenPLAY/releases/download/v";
const EVERY: Duration = Duration::from_secs(30 * 60);
const MAX: u64 = 400 << 20;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State { #[default] Off, Checking, Latest, /** versão, quanto já veio (0 a 1) */ Loading(String, f32), Ready(String), Failed }
static STATE: Mutex<State> = Mutex::new(State::Off);
static TELL: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// "Reiniciar agora": depois de fechar e instalar, abre de novo.
pub static REOPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub fn state() -> State { STATE.lock().unwrap().clone() }
fn set(s: State) { let mut g = STATE.lock().unwrap(); if *g != s { *g = s; drop(g); if let Some(t) = TELL.get() { t(); } } }
/// Chamado quando muda (de qualquer thread).
pub fn on_change(f: impl Fn() + Send + Sync + 'static) { let _ = TELL.set(Box::new(f)); }

pub fn enabled() -> bool { #[cfg(feature = "teste")] if std::env::var_os("SP_ATUALIZA").is_some() { return true; } crate::setup::installed() }
/// "3.0.12" → números, para comparar. Letras (versões de teste) não contam.
pub fn parse(v: &str) -> Option<[u64; 3]> { let mut n = v.trim().trim_start_matches('v').split('.'); let mut g = || n.next()?.parse().ok(); Some([g()?, g()?, g()?]).filter(|_| n.next().is_none()) }

#[derive(Debug, PartialEq, Clone)]
pub struct Info { pub version: String, pub file: String, pub sha512: String, pub size: u64 }
/// O latest.yml que o electron-builder escreve (a versão antiga lê o mesmo arquivo).
pub fn read_feed(t: &str) -> Option<Info> {
    let get = |k: &str| t.lines().map(|l| l.trim().trim_start_matches("- ")).find_map(|l| l.strip_prefix(k)?.strip_prefix(':')).map(|v| v.trim().trim_matches(['\'', '"']).to_string());
    let i = Info { version: get("version")?, file: get("path")?, sha512: get("sha512")?, size: get("size")?.parse().ok()? };
    let ok = parse(&i.version).is_some() && i.file.to_lowercase().ends_with(".exe") && i.file.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && (1..MAX).contains(&i.size);
    ok.then_some(i)
}

fn feed() -> String { #[cfg(feature = "teste")] if let Ok(u) = std::env::var("SP_ATUALIZA") { return format!("{u}/latest.yml"); } FEED.into() }
fn link(i: &Info) -> String { #[cfg(feature = "teste")] if let Ok(u) = std::env::var("SP_ATUALIZA") { return format!("{u}/{}", i.file); } format!("{FILE}{}/{}", i.version, i.file) }
fn dir() -> PathBuf {
    #[cfg(feature = "teste")] if let Some(r) = std::env::var_os("SP_RAIZ") { return PathBuf::from(r).join("atualizacao"); }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ScreenPLAY").join("atualizacao")
}
fn ready_file() -> PathBuf { dir().join("pronta.yml") }
pub fn forget() { let _ = std::fs::remove_dir_all(dir()); if let Some(d) = dir().parent() { let _ = std::fs::remove_dir(d); } }

/// Segue os redirecionamentos do GitHub, só para https (e nos testes, para o servidor local).
async fn get(u: &str, max: usize, limit: Duration) -> Option<http::Reply> {
    let mut u = u.to_string();
    for _ in 0..6 {
        let r = http::request("GET", &u, &[("User-Agent", "ScreenPLAY"), ("Cache-Control", "no-cache")], &[], max, limit).await.ok()?;
        if !(300..400).contains(&r.status) { return Some(r); }
        u = follow(&u, r.header("location")?)?;
    }
    None
}
fn follow(from: &str, to: &str) -> Option<String> {
    let next = if to.starts_with('/') { let b = http::url(from)?; format!("{}://{}:{}{to}", if b.tls { "https" } else { "http" }, b.host, b.port) } else { to.to_string() };
    (http::url(&next)?.tls || !http::url(from)?.tls).then_some(next)
}
/// Baixa para `to`, avisando o progresso. Para se ficar 30 s sem chegar nada.
async fn download(i: &Info, to: &std::path::Path) -> Result<(), String> {
    let mut u = link(i);
    for _ in 0..6 {
        let a = http::url(&u).ok_or("endereço estranho")?;
        let mut io = http::open(&a.host, a.port, a.tls, &[]).await.map_err(|e| e.msg)?;
        io.write_all(format!("GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ScreenPLAY\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n", a.path, a.host).as_bytes()).await.map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(64 << 10);
        let wait = |r: Result<std::io::Result<usize>, tokio::time::error::Elapsed>| r.map_err(|_| "a internet parou".to_string())?.map_err(|e| e.to_string());
        let head = loop {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break p; }
            if buf.len() > 64 << 10 || wait(tokio::time::timeout(Duration::from_secs(30), io.read_buf(&mut buf)).await)? == 0 { return Err("resposta estranha".into()); }
        };
        let text = String::from_utf8_lossy(&buf[..head]).into_owned();
        let status: u16 = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        if (300..400).contains(&status) {
            let to = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim())).ok_or("sem endereço")?;
            u = follow(&u, to).ok_or("endereço estranho")?;
            continue;
        }
        if status != 200 { return Err(format!("o servidor respondeu {status}")); }
        buf.drain(..head + 4);
        let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
        let (mut got, mut shown) = (0u64, -1i32);
        loop {
            got += buf.len() as u64;
            if got > i.size { return Err("veio maior do que devia".into()); }
            f.write_all(&buf).map_err(|e| e.to_string())?;
            buf.clear();
            let pc = (got * 100 / i.size) as i32;
            if pc != shown { shown = pc; set(State::Loading(i.version.clone(), pc as f32 / 100.0)); }
            if got == i.size { break; }
            match wait(tokio::time::timeout(Duration::from_secs(30), io.read_buf(&mut buf)).await) { Ok(0) => break, Ok(_) => {} Err(e) => return Err(e) }
        }
        return f.sync_all().map_err(|e| e.to_string());
    }
    Err("muitos desvios".into())
}
/// Tamanho e sha512 batem com o latest.yml?
fn good(i: &Info, f: &std::path::Path) -> bool {
    use windows::Win32::Security::Cryptography::*;
    let Ok(mut f) = std::fs::File::open(f) else { return false };
    if f.metadata().map_or(0, |m| m.len()) != i.size { return false; }
    unsafe {
        let mut h = BCRYPT_HASH_HANDLE::default();
        if BCryptCreateHash(BCRYPT_SHA512_ALG_HANDLE, &mut h, None, None, 0).is_err() { return false; }
        let mut b = vec![0u8; 1 << 20];
        loop { match f.read(&mut b) { Ok(0) => break, Ok(n) => { let _ = BCryptHashData(h, &b[..n], 0); } Err(_) => { let _ = BCryptDestroyHash(h); return false; } } }
        let mut out = [0u8; 64];
        let ok = BCryptFinishHash(h, &mut out, 0).is_ok();
        let _ = BCryptDestroyHash(h);
        ok && crate::fb::jwt::b64(&i.sha512).as_deref() == Some(&out[..])
    }
}
/// Uma versão já baixada e conferida, mais nova que esta.
fn waiting() -> Option<(Info, PathBuf)> {
    let i = read_feed(&std::fs::read_to_string(ready_file()).ok()?)?;
    let f = dir().join(&i.file);
    (parse(&i.version) > parse(crate::setup::version()) && good(&i, &f)).then_some((i, f))
}

/// Procura agora; se tiver, baixa. Quem chama junto espera a mesma resposta.
pub async fn check() -> State {
    if !enabled() { return State::Off; }
    let _one = ONE.lock().await;
    let before = state();
    if !matches!(before, State::Ready(_)) { set(State::Checking); }
    let Some(i) = get(&feed(), 64 << 10, Duration::from_secs(15)).await.filter(|r| r.status == 200).and_then(|r| read_feed(&String::from_utf8_lossy(&r.body))) else {
        crate::log("[atualizar] não consegui procurar agora");
        set(if matches!(before, State::Ready(_)) { before } else { State::Failed });
        return state();
    };
    if parse(&i.version) <= parse(crate::setup::version()) { set(State::Latest); return State::Latest; }
    if waiting().is_some_and(|(w, _)| w == i) { set(State::Ready(i.version)); return state(); }
    crate::log(&format!("[atualizar] baixando a versão {}", i.version));
    set(State::Loading(i.version.clone(), 0.0));
    let _ = std::fs::remove_dir_all(dir());
    let _ = std::fs::create_dir_all(dir());
    let f = dir().join(&i.file);
    let r = match download(&i, &f).await { Ok(()) if !good(&i, &f) => Err("o arquivo veio diferente do publicado".to_string()), r => r };
    match r {
        Ok(()) => {
            let _ = std::fs::write(ready_file(), format!("version: {}\npath: {}\nsha512: {}\nsize: {}\n", i.version, i.file, i.sha512, i.size));
            crate::log(&format!("[atualizar] versão {} pronta", i.version));
            set(State::Ready(i.version));
        }
        Err(e) => { crate::log(&format!("[atualizar] não baixou: {e}")); let _ = std::fs::remove_file(&f); set(State::Failed); }
    }
    state()
}
pub fn start() {
    if !enabled() { return; }
    crate::rt().spawn(async { loop { check().await; tokio::time::sleep(EVERY).await; } });
}
/// Abre o instalador da versão baixada (ele espera este app fechar). `reopen` = abre o app novo depois.
pub fn apply(reopen: bool) -> bool {
    let Some((i, f)) = waiting() else { return false };
    let mut c = Command::new(f);
    c.args(["--updated", "/S"]).current_dir(std::env::temp_dir());
    if reopen { c.arg("--force-run"); }
    match c.spawn() { Ok(_) => { crate::log(&format!("[atualizar] instalando a versão {}", i.version)); true } Err(e) => { crate::log(&format!("[atualizar] não consegui instalar: {e}")); false } }
}

/// Ao abrir, antes da janela. Verdadeiro = está instalando a versão nova: é só sair.
/// Uma versão baixada na última vez entra agora (uma tentativa só: se falhar, o app abre como está). Se da última vez o app
/// quebrou, procura o conserto antes de tentar abrir de novo.
pub fn rescue(data: &std::path::Path, updated: bool) -> bool {
    if !enabled() { return false; }
    let (mark, tried) = (data.join("aberto"), data.join("tentou"));
    let crashed = mark.exists();
    let _ = std::fs::write(&mark, "");
    if updated { let _ = std::fs::remove_file(&tried); forget(); }
    if crashed { crate::log("[atualizar] da última vez não fechou direito: procurando conserto"); let _ = crate::rt().block_on(async { tokio::time::timeout(Duration::from_secs(8), check()).await }); }
    let Some((i, _)) = waiting() else { return false };
    if std::fs::read_to_string(&tried).is_ok_and(|v| v == i.version) { crate::log("[atualizar] esta versão já falhou ao instalar: baixo de novo depois"); let _ = std::fs::remove_file(&tried); forget(); return false; }
    let _ = std::fs::write(&tried, &i.version);
    let ok = apply(true);
    if ok { closed(data); }
    ok
}
pub fn closed(data: &std::path::Path) { let _ = std::fs::remove_file(data.join("aberto")); }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn versions() { assert!(parse("3.0.10") > parse("3.0.9")); assert!(parse("v3.0.0") > parse("2.99.99")); assert_eq!(parse("3.0"), None); assert_eq!(parse("3.0.0-beta"), None); }
    #[test] fn feed_ok() {
        let t = "version: 2.1.0\nfiles:\n  - url: ScreenPLAY-Setup-2.1.0.exe\n    sha512: abc==\n    size: 112460928\npath: ScreenPLAY-Setup-2.1.0.exe\nsha512: abc==\nreleaseDate: '2026-12-25T19:00:00.000Z'\n";
        assert_eq!(read_feed(t), Some(Info { version: "2.1.0".into(), file: "ScreenPLAY-Setup-2.1.0.exe".into(), sha512: "abc==".into(), size: 112460928 }));
        for bad in ["..\\x.exe", "a/b.exe", "x.bat", "a b.exe"] { assert_eq!(read_feed(&t.replace("path: ScreenPLAY-Setup-2.1.0.exe", &format!("path: {bad}"))), None); }
        assert_eq!(read_feed("<html>"), None);
    }
    #[test] fn only_https() { assert_eq!(follow("https://a.com/x", "http://b.com/y"), None); assert!(follow("https://a.com/x", "https://b.com/y").is_some()); assert_eq!(follow("https://a.com/x", "/y").as_deref(), Some("https://a.com:443/y")); }
}
