//! Links para a "Fonte de navegador" do OBS: o OBS abre uma página deste PC (127.0.0.1) e ela recebe daqui, por WebRTC
//! local, só uma imagem: a minha câmera (/eu) ou a transmissão de um amigo (/u/<conta>; /u/<conta>/2 = só o segundo monitor).
//! Mesmos endereços, mesma página e mesma chave da versão em Electron: os links já colados no OBS continuam valendo.
//!
//! O vídeo passa sem ser codificado de novo: do amigo vai o mesmo quadro que chegou pela internet, e a minha câmera tem um
//! codificador só para todas as fontes. O OBS só abre H.264; quando o amigo manda HEVC, a sala pede para ele trocar.
//! Só o próprio PC alcança o servidor, e ele confere o endereço pedido (`Host`), a página de origem (`Origin`) e a chave.
use crate::net::rtc::{self, AudioFrame, Cmd, Codec, Ev, Handle, Kind, VideoFrame};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed}},
    time::Duration,
};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}, sync::mpsc, time::timeout};

const PAGE: &str = include_str!("obs-page.html");
const PORTS: std::ops::Range<u16> = 47830..47835;
const HEAD_MAX: usize = 16 << 10;
const BODY_MAX: usize = 200_000;
/// Uma fonte de navegador mostra no máximo 8 monitores; e o PC não fica preso se algo abrir conexões sem parar.
const MAX_SESSIONS: usize = 32;

// ---------------- de onde vem a imagem ----------------
/// O que a página precisa de quem tem a imagem.
pub enum Ask { /** quadro completo do vídeo `n` */ Key(usize), /** começou ou parou de ter alguém olhando */ Count(usize), /** está chegando HEVC, que o OBS não abre */ Plain }
struct Seat { sid: String, n: u64, conn: Handle, /** vídeo daqui → vídeo da conexão */ map: Vec<Option<usize>> }
/// Uma imagem que pode ir para o OBS: a minha câmera, ou a transmissão que estou recebendo de alguém.
pub struct Feed { name: String, videos: usize, audio: bool, seats: Mutex<Vec<Seat>>, lost: Mutex<Vec<bool>>, some: AtomicBool, plain: AtomicBool, sent: AtomicU64, ask: Box<dyn Fn(Ask) + Send + Sync> }
impl Feed {
    /// Quadro codificado. `intact` = nada se perdeu antes dele. De graça quando ninguém está olhando.
    pub fn video(&self, f: &Arc<VideoFrame>, intact: bool) {
        if !self.some.load(Relaxed) { return; }
        if f.codec != Codec::H264 { if !self.plain.swap(true, Relaxed) { (self.ask)(Ask::Plain); } return; }
        // Perdeu um pedaço: só volta num quadro completo (quem assiste no app já pede um).
        { let mut l = self.lost.lock().unwrap(); let Some(x) = l.get_mut(f.track) else { return }; *x = !f.key && (*x || !intact); if *x { return; } }
        for s in self.seats.lock().unwrap().iter() {
            let Some(&Some(to)) = s.map.get(f.track) else { continue };
            let g = if to == f.track { f.clone() } else { Arc::new(VideoFrame { track: to, codec: f.codec, key: f.key, at: f.at, ts90: f.ts90, data: f.data.clone() }) };
            s.conn.send(Cmd::Video(g));
        }
        self.sent.fetch_add(1, Relaxed);
    }
    pub fn audio(&self, f: impl FnOnce() -> AudioFrame) {
        if !self.audio || !self.some.load(Relaxed) { return; }
        let f = Arc::new(f());
        for s in self.seats.lock().unwrap().iter() { s.conn.send(Cmd::Audio(f.clone())); }
    }
    pub fn count(&self) -> usize { self.seats.lock().unwrap().len() }
    /// Tem alguém olhando (de graça: dá para perguntar a cada quadro).
    pub fn wanted(&self) -> bool { self.some.load(Relaxed) }
    pub fn sent(&self) -> u64 { self.sent.load(Relaxed) }
    fn change(&self, f: impl FnOnce(&mut Vec<Seat>)) -> Option<usize> { let mut l = self.seats.lock().unwrap(); let was = l.len(); f(&mut l); self.some.store(!l.is_empty(), Relaxed); (l.len() != was).then_some(l.len()) }
    fn join(&self, s: Seat) {
        if !self.wanted() { self.lost.lock().unwrap().fill(true); }   // ninguém olhava: começa num quadro completo
        let keys: Vec<usize> = s.map.iter().enumerate().filter(|m| m.1.is_some()).map(|m| m.0).collect(); if let Some(n) = self.change(|l| l.push(s)) { (self.ask)(Ask::Count(n)); } for k in keys { (self.ask)(Ask::Key(k)); }
    }
    fn part(&self, sid: &str, n: u64) { if let Some(n) = self.change(|l| l.retain(|s| s.sid != sid || s.n != n)) { (self.ask)(Ask::Count(n)); } }
}
/// Enquanto existir, a imagem está disponível para os links.
pub struct Live(pub Arc<Feed>);
impl Drop for Live { fn drop(&mut self) { let f = self.0.clone(); act(move |h| { if h.feeds.get(&f.name).is_some_and(|x| Arc::ptr_eq(x, &f)) { h.feeds.remove(&f.name); } h.sync(); }); } }
/// "eu" ou "u/<conta>". `ask` é chamado de qualquer thread.
pub fn publish(name: String, videos: usize, audio: bool, ask: impl Fn(Ask) + Send + Sync + 'static) -> Live {
    let f = Arc::new(Feed { name: name.clone(), videos, audio, seats: Mutex::default(), lost: Mutex::new(vec![false; videos]), some: AtomicBool::new(false), plain: AtomicBool::new(false), sent: AtomicU64::new(0), ask: Box::new(ask) });
    let g = f.clone();
    act(move |h| { h.feeds.insert(name, g); h.sync(); });
    Live(f)
}

// ---------------- quem está olhando ----------------
struct Session { slot: String, /** qual das ligações da página (ela pode reconectar com o mesmo nome) */ turn: u64, out: mpsc::UnboundedSender<String>, n: u64, now: Option<(Arc<Feed>, Handle)>, idle: bool, /** esta página não abre H.264 */ no: bool }
#[derive(Default)]
struct Hub { feeds: HashMap<String, Arc<Feed>>, sessions: HashMap<String, Session>, turns: u64 }
static HUB: Mutex<Option<Hub>> = Mutex::new(None);
static KEY: Mutex<String> = Mutex::new(String::new());
static PORT: AtomicUsize = AtomicUsize::new(0);
static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Tudo que mexe nas ligações passa por aqui, um de cada vez, longe de quem pediu (que pode estar no meio de um quadro).
fn act(f: impl FnOnce(&mut Hub) + Send + 'static) { crate::rt().spawn(async move { let mut h = HUB.lock().unwrap(); f(h.get_or_insert_default()); }); }

fn part_of(slot: &str) -> (&str, Option<usize>) {
    match slot.rsplit_once('/') { Some((a, b)) if a.contains('/') => (a, b.parse::<usize>().ok().map(|n| n.saturating_sub(1))), _ => (slot, None) }
}
impl Hub {
    /// Acerta cada fonte do OBS com a imagem que existe agora: trocou (religou a câmera, voltou à sala), refaz a conexão.
    fn sync(&mut self) {
        for (sid, s) in &mut self.sessions {
            let (name, part) = part_of(&s.slot);
            let feed = self.feeds.get(name).filter(|f| part.is_none_or(|p| p < f.videos)).cloned();
            match (&s.now, &feed) { (Some((a, _)), Some(b)) if Arc::ptr_eq(a, b) => continue, (None, None) if s.idle => continue, (None, Some(_)) if s.no => continue, _ => {} }
            if let Some((f, c)) = s.now.take() { f.part(sid, s.n); c.send(Cmd::Close); }
            s.n += 1;
            let Some(f) = feed else { s.idle = true; let _ = s.out.send(json!({ "t": "idle" }).to_string()); continue };
            s.idle = false;
            let map: Vec<Option<usize>> = match part { Some(p) => (0..f.videos).map(|i| (i == p).then_some(0)).collect(), None => (0..f.videos).map(Some).collect() };
            let (id, n, m, g) = (sid.clone(), s.n, map.clone(), f.clone());
            let conn = rtc::spawn(Kind::Local { videos: map.iter().flatten().count(), audio: f.audio }, Arc::new(move |e| match e {
                Ev::Sdp { sdp, .. } => { let id = id.clone(); act(move |h| h.with(&id, n, |s| { let _ = s.out.send(json!({ "t": "offer", "n": n, "sdp": sdp }).to_string()); })); }
                Ev::Connected { codec } => { let (id, map) = (id.clone(), map.clone()); act(move |h| h.with(&id.clone(), n, |s| {
                    let Some((f, c)) = &s.now else { return };
                    if codec.is_none() { crate::log("[obs] este navegador não abre H.264"); s.no = true; c.send(Cmd::Close); return; }
                    f.join(Seat { sid: id, n, conn: c.clone(), map });
                })); }
                Ev::KeyWanted(i) => if let Some(k) = m.iter().position(|x| *x == Some(i)) { (g.ask)(Ask::Key(k)); },
                Ev::Closed(why) => { let id = id.clone(); act(move |h| h.with(&id.clone(), n, |s| {
                    crate::log(&format!("[obs] a ligação com a fonte fechou: {why}"));
                    if let Some((f, _)) = s.now.take() { f.part(&id, n); }
                    // A página continua aberta: tenta de novo daqui a pouco.
                    if !s.no { crate::rt().spawn(async { tokio::time::sleep(Duration::from_millis(1500)).await; act(|h| h.sync()); }); }
                })); }
                _ => {}
            }));
            s.now = Some((f, conn));
        }
    }
    /// A ligação `n` da página `sid`, se ainda for a de agora.
    fn with(&mut self, sid: &str, n: u64, f: impl FnOnce(&mut Session)) { if let Some(s) = self.sessions.get_mut(sid).filter(|s| s.n == n) { f(s); } }
    fn close(&mut self, sid: &str, turn: u64) {
        if self.sessions.get(sid).is_none_or(|s| s.turn != turn) { return; }
        let s = self.sessions.remove(sid).unwrap();
        if let Some((f, c)) = s.now { f.part(sid, s.n); c.send(Cmd::Close); }
        tell();
    }
    fn answer(&mut self, sid: &str, m: &Value) {
        let (Some(n), Some(sdp)) = (m["n"].as_u64(), m["sdp"].as_str()) else { return };
        self.with(sid, n, |s| if let Some((_, c)) = &s.now {
            // Os endereços vão à parte: o navegador esconde o dele atrás de um nome ".local", que precisa ser perguntado à rede.
            let (at, rest): (Vec<&str>, Vec<&str>) = sdp.split("\r\n").partition(|l| l.starts_with("a=candidate:"));
            c.send(Cmd::Answer(rest.join("\r\n")));
            for a in at { c.send(Cmd::Candidate(a.into())); }
        });
    }
}
fn tell() { if let Some(f) = CHANGED.get() { f(); } }

/// Contas com algum link aberto no OBS agora: o app assiste sozinho quando elas transmitem.
pub fn watched() -> HashSet<String> { HUB.lock().unwrap().iter().flat_map(|h| h.sessions.values()).filter_map(|s| s.slot.split('/').nth(1).map(str::to_string)).collect() }
/// Números para os testes.
pub fn numbers() -> Value {
    let h = HUB.lock().unwrap();
    json!({ "porta": PORT.load(Relaxed), "fontes": h.iter().flat_map(|h| h.sessions.values()).map(|s| json!({ "qual": s.slot, "ligada": s.now.as_ref().is_some_and(|x| x.0.wanted()), "n": s.n })).collect::<Vec<_>>(),
        "imagens": h.iter().flat_map(|h| h.feeds.values()).map(|f| json!({ "nome": f.name, "olhando": f.count(), "quadros": f.sent() })).collect::<Vec<_>>() })
}

// ---------------- a chave e o endereço ----------------
pub fn good(k: &str) -> bool { k.len() == 32 && k.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }
/// Troca a chave dos links (32 letras hexadecimais minúsculas, como a `obsKey` do settings.json da versão em Electron).
/// Vale na hora, mesmo com o servidor já aberto. `false` = não é uma chave.
pub fn set_key(k: &str) -> bool { let ok = good(k); if ok { *KEY.lock().unwrap() = k.into(); } ok }
pub fn new_key() -> String { let mut b = [0u8; 16]; crate::util::random(&mut b); b.iter().map(|b| format!("{b:02x}")).collect() }
/// O endereço para colar no OBS. `slot`: "eu", "u/<conta>" ou "u/<conta>/2". `None` = o servidor não abriu.
pub fn link(slot: &str) -> Option<String> {
    let p = PORT.load(Relaxed);
    (p != 0 && valid(slot)).then(|| format!("http://127.0.0.1:{p}/{slot}?k={}", KEY.lock().unwrap()))
}
fn valid(slot: &str) -> bool {
    let mut p = slot.split('/');
    match (p.next(), p.next(), p.next(), p.next()) {
        (Some("eu"), None, ..) => true,
        (Some("u"), Some(id), part, None) => (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') && part.is_none_or(|p| p.len() == 1 && matches!(p.as_bytes()[0], b'1'..=b'8')),
        _ => false,
    }
}
/// Abre o servidor (uma vez por app) com esta chave. `changed`: abriram ou fecharam uma fonte no OBS.
pub fn start(key: &str, changed: impl Fn() + Send + Sync + 'static) {
    if !set_key(key) || CHANGED.set(Box::new(changed)).is_err() { return; }
    let ports = ports();
    crate::rt().spawn(async move {
        for p in ports {
            let Ok(l) = TcpListener::bind(("127.0.0.1", p)).await else { continue };
            PORT.store(p as usize, Relaxed);
            crate::log(&format!("[obs] links em 127.0.0.1:{p}"));
            loop {
                match l.accept().await { Ok((s, _)) => { tokio::spawn(serve(s, p)); } Err(_) => tokio::time::sleep(Duration::from_millis(200)).await }
            }
        }
        crate::log("[obs] nenhuma porta livre: sem links para o OBS");
    });
}
/// Nos testes, só com SP_OBS=<porta>: as de verdade podem ser do app instalado (e o OBS de verdade se ligaria aqui).
fn ports() -> std::ops::Range<u16> {
    #[cfg(feature = "teste")]
    { let p = std::env::var("SP_OBS").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(0); return if p == 0 { 0..0 } else { p..p + PORTS.len() as u16 }; }
    #[cfg(not(feature = "teste"))]
    PORTS
}

// ---------------- o servidor ----------------
/// Compara sem contar, pelo tempo, em que letra parou.
fn same(a: &str, b: &str) -> bool { a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0 }
fn key_ok(k: &str) -> bool { let mine = KEY.lock().unwrap(); !mine.is_empty() && same(k, &mine) }
fn sid_ok(s: &str) -> bool { (8..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()) }
fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        match b[i] { b'%' if i + 2 < b.len() && hex(b[i + 1]).is_some() && hex(b[i + 2]).is_some() => { out.push(hex(b[i + 1]).unwrap() << 4 | hex(b[i + 2]).unwrap()); i += 3; } b'+' => { out.push(b' '); i += 1; } c => { out.push(c); i += 1; } }
    }
    String::from_utf8_lossy(&out).into_owned()
}
struct Req { method: String, path: String, query: HashMap<String, String>, host: String, origin: Option<String>, len: usize, rest: Vec<u8> }
async fn head(s: &mut TcpStream) -> Option<Req> {
    let mut b = Vec::with_capacity(1024);
    let end = loop {
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") { break i; }
        if b.len() > HEAD_MAX || s.read_buf(&mut b).await.ok()? == 0 { return None; }
    };
    let text = String::from_utf8_lossy(&b[..end]).into_owned();
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_string(), first.next()?);
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let query = q.split('&').filter_map(|p| p.split_once('=')).map(|(a, b)| (decode(a), decode(b))).collect();
    let mut r = Req { method, path: path.into(), query, host: String::new(), origin: None, len: 0, rest: b[end + 4..].to_vec() };
    for l in lines {
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() { "host" => r.host = v.to_ascii_lowercase(), "origin" => r.origin = Some(v.to_ascii_lowercase()), "content-length" => r.len = v.parse().ok()?, _ => {} }
    }
    Some(r)
}
async fn reply(s: &mut TcpStream, code: &str, kind: &str, body: &str) {
    let h = format!("HTTP/1.1 {code}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = s.write_all(h.as_bytes()).await;
    let _ = s.shutdown().await;
}
async fn serve(mut s: TcpStream, port: u16) {
    let _ = s.set_nodelay(true);
    let Ok(Some(mut r)) = timeout(Duration::from_secs(10), head(&mut s)).await else { return };
    // Um site qualquer aberto no navegador não pode se passar por esta página.
    if r.host != format!("127.0.0.1:{port}") && r.host != format!("localhost:{port}") { return reply(&mut s, "403 Forbidden", "text/plain", "Endereço inválido.").await; }
    if r.origin.as_ref().is_some_and(|o| *o != format!("http://{}", r.host)) { return reply(&mut s, "403 Forbidden", "text/plain", "Origem inválida.").await; }
    let bad = "Link inválido. Copie o link de novo no ScreenPLAY.";
    let q = |k: &str| r.query.get(k).cloned().unwrap_or_default();
    let slot = r.path.trim_start_matches('/').to_string();
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/s") => {
            let (slot, sid) = (q("slot"), q("sid"));
            if !key_ok(&q("k")) || !valid(&slot) || !sid_ok(&sid) { return reply(&mut s, "403 Forbidden", "text/plain", bad).await; }
            events(s, slot, sid).await;
        }
        ("POST", "/s") => {
            if r.len > BODY_MAX { return reply(&mut s, "413 Payload Too Large", "text/plain", "Grande demais.").await; }
            let more = async { while r.rest.len() < r.len { if s.read_buf(&mut r.rest).await.ok()? == 0 { return None; } } Some(()) };
            if !matches!(timeout(Duration::from_secs(10), more).await, Ok(Some(()))) { return; }
            let v: Value = serde_json::from_slice(&r.rest[..r.len]).unwrap_or_default();
            let sid = v["sid"].as_str().unwrap_or("").to_string();
            if !key_ok(v["k"].as_str().unwrap_or("")) || !sid_ok(&sid) { return reply(&mut s, "403 Forbidden", "text/plain", bad).await; }
            if v["msg"]["t"] == "answer" { act(move |h| h.answer(&sid, &v["msg"])); }
            let _ = s.write_all(b"HTTP/1.1 204 No Content\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").await;
            let _ = s.shutdown().await;
        }
        ("GET", _) if valid(&slot) => {
            if !key_ok(&q("k")) { return reply(&mut s, "403 Forbidden", "text/plain", bad).await; }
            reply(&mut s, "200 OK", "text/html", PAGE).await;
        }
        _ => reply(&mut s, "404 Not Found", "text/plain", "Não encontrado.").await,
    }
}
/// A página fica pendurada aqui recebendo os recados (text/event-stream) até a fonte sair do OBS.
async fn events(mut s: TcpStream, slot: String, sid: String) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let turn = {
        let mut g = HUB.lock().unwrap();
        let h = g.get_or_insert_default();
        if h.sessions.len() >= MAX_SESSIONS && !h.sessions.contains_key(&sid) { return; }
        h.turns += 1;
        let turn = h.turns;
        if let Some(old) = h.sessions.insert(sid.clone(), Session { slot, turn, out: tx, n: turn << 20, now: None, idle: false, no: false }) { if let Some((f, c)) = old.now { f.part(&sid, old.n); c.send(Cmd::Close); } }
        turn
    };
    let hello = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\nretry: 3000\n\n";
    if s.write_all(hello.as_bytes()).await.is_ok() {
        tell();   // link de um amigo que está transmitindo: começa a assistir sozinho
        act(|h| h.sync());
        let mut junk = [0u8; 64];
        loop {
            let m = tokio::select! {
                m = rx.recv() => match m { Some(m) => format!("data: {m}\n\n"), None => break },   // a mesma página abriu outra ligação
                n = s.read(&mut junk) => if n.unwrap_or(0) == 0 { break } else { continue },
                _ = tokio::time::sleep(Duration::from_secs(20)) => ": ok\n\n".into(),
            };
            if s.write_all(m.as_bytes()).await.is_err() { break; }
        }
    }
    act(move |h| h.close(&sid, turn));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enderecos_aceitos() {
        for s in ["eu", "u/abc", "u/aB_9-z", "u/abc/1", "u/abc/8"] { assert!(valid(s), "{s}"); }
        for s in ["", "eu/1", "u", "u/", "u/a b", "u/abc/0", "u/abc/9", "u/abc/12", "u/abc/1/2", "x", "s", "u/é"] { assert!(!valid(s), "{s}"); }
        assert!(!valid(&format!("u/{}", "a".repeat(129))));
        assert_eq!(part_of("eu"), ("eu", None));
        assert_eq!(part_of("u/abc"), ("u/abc", None));
        assert_eq!(part_of("u/abc/2"), ("u/abc", Some(1)));
    }
    #[test]
    fn chaves() {
        assert!(good(&new_key()) && new_key() != new_key());
        assert!(!good("0") && !good(&"G".repeat(32)) && !good(&"A".repeat(32)) && !good(&"a".repeat(33)));
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        assert!(sid_ok("k3j2h1g0") && !sid_ok("k3") && !sid_ok("K3J2H1G0"));
        assert_eq!(decode("u%2Fabc%2F2"), "u/abc/2");
        assert_eq!(decode("a%"), "a%");
    }
}
