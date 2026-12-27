//! O disco dos arquivos grandes: o que este PC oferece, o que falta baixar, a impressão digital e os pedaços.
use super::*;
use crate::fb::jwt::{b64, to_b64};
use serde_json::{Map, json};
use std::{collections::BTreeMap, fs::File, io::{Error, ErrorKind, Read}};
use windows::Win32::Security::Cryptography::*;

pub struct Share { pub uid: String, pub t: Value, pub name: String, pub path: PathBuf, pub size: u64, pub mtime: f64, pub sha: String, pub at: i64, /** uid -> nome de quem já baixou */ pub got: BTreeMap<String, String>, /** continua no lugar e igual */ pub ok: bool }
pub struct Down {
    pub uid: String, pub name: String, pub size: u64, pub sha: String, pub peer: String, pub from: String, pub author: String, pub path: PathBuf, pub part: PathBuf, pub at: i64, pub done: bool,
    /** cada MB que já está no disco */ pub have: Vec<bool>, pub got: u64,
    // daqui para baixo, só com o app aberto
    /** muda quando alguém desiste dele: quem estava trabalhando percebe */ pub serial: u64,
    pub state: State, pub why: &'static str, pub running: bool, pub live: u64, pub speed: f64, pub check: f32, /** quem manda está transmitindo */ pub slow: bool, pub redo: bool, pub wake: Arc<Notify>, pub ctl: Option<UnboundedSender<get::In>>,
}
impl Down {
    #[allow(clippy::too_many_arguments)]
    pub fn new(uid: String, name: String, size: u64, sha: String, peer: String, from: String, author: String, path: PathBuf, part: PathBuf) -> Down {
        Down { uid, name, size, sha, peer, from, author, path, part, at: now_ms(), done: false, have: vec![false; segs(size) as usize], got: 0, serial: serial(), state: State::Waiting, why: "", running: false, live: 0, speed: 0.0, check: 0.0, slow: false, redo: false, wake: Default::default(), ctl: None }
    }
    pub fn count(&mut self) { self.got = self.have.iter().enumerate().filter(|x| *x.1).map(|x| seg_size(self.size, x.0 as u64)).sum(); self.live = self.got; }
    /// Recomeça do zero.
    pub fn reset(&mut self) { self.have.fill(false); self.count(); }
    /// Parado, como quando o app abre.
    pub fn rest(&mut self) {
        if let Some(tx) = self.ctl.take() { let _ = tx.send(get::In::End("stop")); }
        self.wake.notify_one();
        (self.wake, self.running, self.live, self.speed, self.why, self.slow) = (Default::default(), false, self.got, 0.0, "", false);
        self.state = if self.done { State::Done } else { State::Waiting };
    }
}

pub fn mtime(m: &std::fs::Metadata) -> f64 { m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0) }
pub fn same_meta(m: &std::fs::Metadata, size: u64, at: f64) -> bool { m.is_file() && m.len() == size && (mtime(m) - at).abs() < 2.0 }
pub fn same(p: &Path, size: u64, at: f64) -> bool { std::fs::metadata(p).is_ok_and(|m| same_meta(&m, size, at)) }

type Loaded = ((String, String), HashMap<String, Share>, HashMap<String, Down>);
pub fn load(file: &Path) -> Loaded {
    let v: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let shares = v["shares"].as_object().into_iter().flatten().map(|(f, x)| {
        let got = x["got"].as_object().into_iter().flatten().map(|(u, n)| (u.clone(), n.as_str().unwrap_or("").into())).collect();
        (f.clone(), Share { uid: s(x, "uid"), t: x["t"].clone(), name: s(x, "name"), path: s(x, "path").into(), size: x["size"].as_u64().unwrap_or(0), mtime: x["mtime"].as_f64().unwrap_or(0.0), sha: s(x, "sha"), at: x["at"].as_i64().unwrap_or(0), got, ok: true })
    }).collect();
    let downs = v["downs"].as_object().into_iter().flatten().filter_map(|(f, x)| {
        let size = x["size"].as_u64().filter(|n| (1..=MAX).contains(n))?;
        let (path, part, done) = (PathBuf::from(s(x, "path")), PathBuf::from(s(x, "part")), x["done"].as_bool().unwrap_or(false));
        if path.as_os_str().is_empty() || !done && !part_ok(&part) { return None; }
        let mut d = Down::new(s(x, "uid"), s(x, "name"), size, s(x, "sha"), s(x, "peer"), s(x, "from"), s(x, "author"), path, part);
        (d.at, d.done) = (x["at"].as_i64().unwrap_or(0), done);
        let bits = b64(x["have"].as_str().unwrap_or("")).unwrap_or_default();
        for (i, h) in d.have.iter_mut().enumerate() { *h = done || bits.get(i >> 3).is_some_and(|b| b >> (i & 7) & 1 == 1); }
        d.count();
        d.rest();
        Some((f.clone(), d))
    }).collect();
    ((s(&v["peer"], "id"), s(&v["peer"], "token")), shares, downs)
}
pub fn save(file: &Path, me: &(String, String), shares: &HashMap<String, Share>, downs: &HashMap<String, Down>) {
    let p = |p: &Path| p.to_string_lossy().into_owned();
    let s: Map<String, Value> = shares.iter().map(|(f, s)| (f.clone(), json!({ "path": p(&s.path), "size": s.size, "mtime": s.mtime, "sha": s.sha, "uid": s.uid, "t": s.t, "name": s.name, "at": s.at, "got": s.got }))).collect();
    let d: Map<String, Value> = downs.iter().map(|(f, d)| {
        let mut v = json!({ "uid": d.uid, "name": d.name, "size": d.size, "sha": d.sha, "peer": d.peer, "from": d.from, "author": d.author, "path": p(&d.path), "at": d.at });
        if d.done { v["done"] = true.into(); } else {
            let mut bits = vec![0u8; d.have.len().div_ceil(8)];
            for (i, h) in d.have.iter().enumerate() { bits[i >> 3] |= (*h as u8) << (i & 7); }
            v["part"] = p(&d.part).into();
            v["have"] = to_b64(&bits).into();
        }
        (f.clone(), v)
    }).collect();
    // Grava ao lado e troca: se o PC desligar no meio, o arquivo antigo continua inteiro.
    let new = file.with_extension("json.novo");
    let r = std::fs::write(&new, json!({ "peer": { "id": me.0, "token": me.1 }, "shares": s, "downs": d }).to_string()).and_then(|_| std::fs::rename(&new, file));
    if let Err(e) = r { util::log(&format!("[arquivo grande] não anotei: {e}")); }
}

/// sha256 do arquivo (base64 de endereço, sem "="), de 1 em 1 MB. `on` recebe quantos bytes já leu, no máximo 10 vezes por segundo.
pub fn hash_file(p: &Path, on: &mut dyn FnMut(u64)) -> std::io::Result<String> {
    struct Hash(BCRYPT_HASH_HANDLE);
    impl Drop for Hash { fn drop(&mut self) { let _ = unsafe { BCryptDestroyHash(self.0) }; } }
    let bad = |_| Error::from(ErrorKind::Other);
    let mut f = File::open(p)?;
    let mut h = Hash(BCRYPT_HASH_HANDLE::default());
    unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h.0, None, None, 0) }.ok().map_err(bad)?;
    let (mut buf, mut at, mut told) = (vec![0u8; SEG as usize], 0u64, Instant::now());
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 { break; }
        unsafe { BCryptHashData(h.0, &buf[..n], 0) }.ok().map_err(bad)?;
        at += n as u64;
        if told.elapsed() >= Duration::from_millis(100) { told = Instant::now(); on(at); }
    }
    on(at);
    let mut out = [0u8; 32];
    unsafe { BCryptFinishHash(h.0, &mut out, 0) }.ok().map_err(bad)?;
    Ok(to_b64(&out).trim_end_matches('=').replace('+', "-").replace('/', "_"))
}

const PART: &str = ".baixando";
/// Só apago (ou gravo em) arquivo com o nome que eu mesmo dou aos pedaços.
pub fn part_ok(p: &Path) -> bool { p.to_string_lossy().ends_with(PART) }
/// O pedaço fica ao lado do arquivo final, com um nome que ainda não existe (nunca mexe em arquivo dos outros).
pub fn new_part(target: &Path) -> std::io::Result<PathBuf> {
    for i in 1..50 {
        let mut p = target.as_os_str().to_os_string();
        if i > 1 { p.push(format!(".{i}")); }
        p.push(PART);
        match File::options().write(true).create_new(true).open(&p) { Ok(_) => return Ok(p.into()), Err(e) if e.kind() == ErrorKind::AlreadyExists => {} Err(e) => return Err(e) }
    }
    Err(ErrorKind::AlreadyExists.into())
}
