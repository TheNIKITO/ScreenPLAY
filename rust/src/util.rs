//! Miudezas usadas em todo lugar.
use std::{io::Write, path::Path, sync::{Mutex, OnceLock}, time::Instant};

pub fn random(buf: &mut [u8]) {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let _ = unsafe { BCryptGenRandom(None, buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
}

/// `n` letras sorteadas, no mesmo alfabeto da versão em Electron (sem 0/O, 1/I).
pub fn code(n: usize) -> String {
    const A: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut b = vec![0u8; n];
    random(&mut b);
    b.iter().map(|x| A[(*x % 32) as usize] as char).collect()
}

/// Milissegundos desde 1970 (relógio do PC).
pub fn now_ms() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }
/// Desfaz o %XX dos endereços.
pub fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) { (b'%', Some(v)) => { out.push(v); i += 3; } (c, _) => { out.push(c); i += 1; } }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Anotações para achar defeito (nunca mensagens nem senhas): na tela com SP_LOG=1, e no arquivo de `log_to`.
pub fn log(text: &str) {
    static OUT: OnceLock<Option<Mutex<Box<dyn Write + Send>>>> = OnceLock::new();
    static T0: OnceLock<Instant> = OnceLock::new();
    let out = OUT.get_or_init(|| match std::env::var("SP_LOG").ok()?.as_str() {
        "" => None,
        "1" => Some(Mutex::new(Box::new(std::io::stderr()))),
        file => std::fs::File::create(file).ok().map(|f| Mutex::new(Box::new(f) as Box<dyn Write + Send>)),
    });
    if let Some((f, left)) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let line = format!("{:02}/{:02} {:02}:{:02}:{:02}.{:03} {text}\r\n", t.wDay, t.wMonth, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
        // Um defeito que se repete não pode encher o disco.
        if *left >= line.len() { *left -= line.len(); let _ = f.write_all(line.as_bytes()); }
    }
    if let Some(o) = out {
        let t = T0.get_or_init(Instant::now).elapsed().as_secs_f64();
        let mut o = o.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(o, "{t:8.3} {text}");
        let _ = o.flush();
    }
}
static FILE: Mutex<Option<(std::fs::File, usize)>> = Mutex::new(None);
/// Passa a guardar as anotações num arquivo pequeno (o anterior fica como "-antigo") e anota se uma parte do app quebrar.
pub fn log_to(file: &Path) {
    if std::fs::metadata(file).is_ok_and(|m| m.len() > 300_000) { let old = format!("{}-antigo.txt", file.file_stem().unwrap_or_default().to_string_lossy()); let _ = std::fs::rename(file, file.with_file_name(old)); }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(file).ok();
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = f.map(|f| (f, 1_000_000));
    std::panic::set_hook(Box::new(|p| {
        let what = p.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        log(&format!("[QUEBROU] {what} — {} (parte: {})", p.location().map(|l| l.to_string()).unwrap_or_default(), std::thread::current().name().unwrap_or("?")));
    }));
}
