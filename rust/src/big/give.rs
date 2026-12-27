//! Quem manda: confere quem ligou, lê o arquivo do disco e dá a vez para a transmissão.
use super::*;
use crate::{fb::jwt, net::rtc::{Cmd, Ev, Handle, Kind}};
use serde_json::json;
use std::{collections::VecDeque, fs::File, os::windows::fs::FileExt, sync::OnceLock};
use tokio::sync::mpsc;

pub enum In { Ctl(Ev), Line(usize, u64, Ev), End }

// ---------------- dar a vez para a imagem ----------------
// Transmitindo, a imagem vem primeiro. O arquivo começa com pouco, sobe devagar e recua no primeiro sinal de que encheu a
// internet (a fila que quem baixa sente no eco, ou a imagem caindo). Devagar porque, se encher de repente, a transmissão se
// assusta e fica um tempão com menos qualidade. E lembra até onde a internet foi, para ficar abaixo disso, com espaço para
// tudo o que a imagem vinha usando.
struct Give { pace: f64, cap: f64, need: f64, video: f64, file: f64, sent: u64, at: Option<Instant>, hit: Option<Instant>, gate: Gate, on: bool }   // tudo em bytes por segundo
static GIVE: Mutex<Give> = Mutex::new(Give { pace: 0.0, cap: f64::INFINITY, need: 0.0, video: 0.0, file: 0.0, sent: 0, at: None, hit: None, gate: Gate { until: None }, on: false });
fn give() -> MutexGuard<'static, Give> { GIVE.lock().unwrap_or_else(|e| e.into_inner()) }
#[cfg(feature = "teste")]
pub fn pace() -> Value { let g = give(); json!({ "passo": g.pace, "imagem": g.video, "arquivo": g.file, "precisa": g.need, "teto": if g.cap.is_finite() { g.cap } else { 0.0 } }) }
impl Give {
    /// Nunca para de vez: fica com 15% do que a imagem usa (entre 0,5 e 2 Mbps).
    fn fit(&self, pace: f64) -> f64 { SLOW.min(self.cap * 0.9 - self.need).min(pace).max((self.need * 0.15).clamp(60e3, 250e3)) }
    /// Encheu (`crowd`: quem baixa sentiu a fila; aí o total de agora é o limite da internet).
    fn full(&mut self, crowd: bool) {
        if self.pace == 0.0 || self.hit.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { return; }
        self.hit = Some(Instant::now());
        if crowd { self.cap = self.video + self.file; }
        self.pace = self.fit(self.pace * 0.5);
    }
    /// Quanto o próximo bloco espera.
    fn delay(&mut self, bytes: u64) -> Duration { let max = if streaming() { if self.pace > 0.0 { self.pace } else { 60e3 } } else { 0.0 }; self.gate.delay(max, bytes) }
}
/// Uma vez por segundo, enquanto alguém baixa de mim.
fn watch_flows(b: Arc<Big>) {
    if std::mem::replace(&mut give().on, true) { return; }
    struct Seen { sent: u64, at: Instant, give: f64, had: f64, jams: u32 }
    crate::rt().spawn(async move {
        let mut was: HashMap<usize, Seen> = HashMap::new();
        loop {
            let flows = rtc::flows();
            let (now, mut hurt, mut need, mut video) = (Instant::now(), false, 0.0, 0.0);
            let mut seen = HashMap::new();
            for f in &flows {
                let (max, can, sent, jams) = (f.max as f64 / 8.0, f.give.load(Relaxed) as f64 / 8.0, f.sent.load(Relaxed), f.jams.load(Relaxed));
                let (key, can) = (Arc::as_ptr(f) as usize, can.min(max));
                let old = was.get(&key);
                let rate = old.map_or(0.0, |o| (sent - o.sent.min(sent)) as f64 / (now - o.at).as_secs_f64().max(0.001));
                let full = can < max * 0.9 && rate > can * 0.7;   // usa tudo que a internet deixa e queria mais
                // Quem assiste com internet lenta tem a imagem apertada sempre, sem culpa do arquivo. Por isso só conta como estrago
                // uma queda de repente, e a reserva dela é o que ela vinha recebendo (esquecendo bem aos poucos).
                hurt |= old.is_some_and(|o| full && can < o.give * 0.88 || jams > o.jams);
                let had = can.max(old.map_or(0.0, |o| o.had) * 0.997);
                need += had;
                video += rate;
                seen.insert(key, Seen { sent, at: now, give: can, had, jams });
            }
            was = seen;
            {
                let ups = !b.st().ups.is_empty();
                let mut g = give();
                if !ups { g.on = false; (g.pace, g.cap) = (0.0, f64::INFINITY); return; }
                if flows.is_empty() { (g.pace, g.cap) = (0.0, f64::INFINITY); } else {
                    g.file = match g.at { Some(t) if g.pace > 0.0 => g.sent as f64 / (now - t).as_secs_f64().max(0.001), _ => 0.0 };
                    (g.need, g.video, g.sent, g.at) = (need, video, 0, Some(now));
                    g.cap *= 1.002;   // de vez em quando confere, bem de leve, se a internet melhorou
                    if hurt { g.full(false); } else { let p = g.fit(g.pace + (video + g.file) * 0.02); g.pace = p; }   // 2% do total por segundo
                }
            }
            drop(flows);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
}

// ---------------- uma ligação ----------------
/// Lê o meu arquivo de 1 em 1 MB (e percebe se ele mudou).
struct Reader { file: Arc<File>, size: u64, mtime: f64, cache: VecDeque<(u64, Arc<Vec<u8>>)> }
impl Reader {
    async fn open(p: PathBuf, size: u64, mtime: f64) -> Result<Reader, &'static str> {
        block(move || {
            let f = File::open(&p).map_err(|_| "gone")?;
            if f.metadata().is_ok_and(|m| disk::same_meta(&m, size, mtime)) { Ok(Reader { file: Arc::new(f), size, mtime, cache: VecDeque::new() }) } else { Err("changed") }
        }).await.unwrap_or(Err("gone"))
    }
    async fn seg(&mut self, n: u64) -> Result<Arc<Vec<u8>>, &'static str> {
        if let Some(x) = self.cache.iter().find(|x| x.0 == n) { return Ok(x.1.clone()); }
        let (f, size, mtime) = (self.file.clone(), self.size, self.mtime);
        let b = block(move || {
            let mut b = vec![0u8; seg_size(size, n) as usize];
            let mut at = 0;
            while at < b.len() { match f.seek_read(&mut b[at..], n * SEG + at as u64) { Ok(0) => return Err("changed"), Ok(k) => at += k, Err(_) => return Err("gone") } }
            if f.metadata().is_ok_and(|m| disk::same_meta(&m, size, mtime)) { Ok(Arc::new(b)) } else { Err("changed") }
        }).await.unwrap_or(Err("gone"))?;
        self.cache.push_back((n, b.clone()));
        if self.cache.len() > 12 { self.cache.pop_front(); }
        Ok(b)
    }
}
struct Line { handle: Handle, key: u64, waiting: usize }

/// Alguém ligou para baixar um arquivo meu.
pub async fn serve(b: Arc<Big>, peer: Peer, conn: String, g: u64) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let back: Arc<OnceLock<crate::net::peer::Conn>> = Arc::default();
    let echoes = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let sink = {
        let (tx, back, echoes) = (tx.clone(), back.clone(), echoes.clone());
        Arc::new(move |e: Ev| match e {
            // Vem número + "encheu a fila?"; volta número + "estou transmitindo?". Aqui mesmo, para não esperar o disco.
            Ev::Echo(mut d) => if let (5, Some(c)) = (d.len(), back.get()) { echoes.fetch_add(1, Relaxed); if d[4] != 0 { give().full(true); } d[4] = streaming() as u8; c.cmd(Cmd::EchoSend(d)); },
            e => { let _ = tx.send(In::Ctl(e)); }
        })
    };
    let Some(Some(c)) = block(move || peer.accept(&conn, false, sink)).await else { return };
    let _ = back.set(c.clone());
    let sid = serial();
    { let mut st = b.st(); if st.r#gen != g { c.close(); return; } st.sessions.insert(sid, (String::new(), tx.clone())); }
    let mut s = Serve { b: b.clone(), c, sid, tx, fid: String::new(), key: String::new(), reader: None, lines: HashMap::new(), queue: VecDeque::new() };
    let r = s.run(&mut rx).await;
    util::log(&format!("[arquivo grande] mandei para {}: {} ecos{}", if s.key.is_empty() { "alguém que não passou" } else { "um amigo" }, echoes.load(Relaxed), if let Err(Some(w)) = r { format!(", {w}") } else { String::new() }));
    if let Err(Some(why)) = r {
        s.c.json(&json!({ "t": "no", "why": why }));
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    for l in s.lines.values() { l.handle.send(Cmd::Close); }
    s.c.close();
    let mut st = b.st();
    st.sessions.remove(&sid);
    if st.ups.get(&s.key).is_some_and(|u| u.sid == sid) { st.ups.remove(&s.key); }
    b.moving(&mut st);
    drop(st);
    if !s.key.is_empty() { b.paint(); }
}
struct Serve { b: Arc<Big>, c: crate::net::peer::Conn, sid: u64, tx: UnboundedSender<In>, fid: String, key: String, reader: Option<Reader>, lines: HashMap<usize, Line>, queue: VecDeque<(Instant, usize, u64, u64)> }
type Stop = Option<&'static str>;   // `Some` = diz o motivo antes de desligar
impl Serve {
    async fn run(&mut self, rx: &mut mpsc::UnboundedReceiver<In>) -> Result<(), Stop> {
        let mut seen = Instant::now();
        loop {
            let next = self.queue.front().map(|q| q.0);
            let idle = seen + STALL * 2;
            let ready = next.is_some_and(|t| t <= Instant::now() + Duration::from_millis(2));
            tokio::select! {
                biased;
                m = rx.recv() => match m {
                    None | Some(In::End) | Some(In::Ctl(Ev::Closed(_))) => return Err(None),
                    Some(In::Ctl(Ev::Data(d))) => { seen = Instant::now(); if let Ok(v) = serde_json::from_slice::<Value>(&d) { self.said(v).await?; } }
                    Some(In::Ctl(_)) => {}
                    Some(In::Line(k, key, e)) => self.line(k, key, e)?,
                },
                _ = std::future::ready(()), if ready => self.feed().await?,
                _ = tokio::time::sleep_until(next.map_or(idle, |t| t.min(idle)).into()), if !ready => if seen.elapsed() > STALL * 2 { return Err(None); },
            }
        }
    }
    async fn said(&mut self, m: Value) -> Result<(), Stop> {
        match m["t"].as_str().unwrap_or("") {
            "oi" if self.fid.is_empty() => {
                let fid = m["fid"].as_str().unwrap_or("").to_string();
                let found = { let st = self.b.st(); st.shares.get(&fid).filter(|s| s.uid == st.uid).map(|s| (s.t.clone(), s.path.clone(), s.size, s.mtime)) };
                let Some((t, path, size, mtime)) = found else { return Err(Some("gone")) };
                // A credencial é assinada pelo Google; e só quem é da conversa baixa.
                let who = jwt::verify(m["token"].as_str().unwrap_or("")).await.filter(|w| !w.name.is_empty());
                let Some(who) = who else { return Err(Some("denied")) };
                if !may_get(&self.b.db, &t, &who.uid).await { return Err(Some("denied")); }
                let r = Reader::open(path, size, mtime).await;   // o arquivo continua no lugar e igual?
                {
                    let mut st = self.b.st();
                    let Some(s) = st.shares.get_mut(&fid) else { return Err(Some("gone")) };
                    s.ok = r.is_ok();
                    if r.is_ok() {
                        self.key = format!("{fid}|{}", who.uid);
                        st.ups.insert(self.key.clone(), Up { sid: self.sid, fid: fid.clone(), uid: who.uid, name: crate::app::kit::clean(&who.name), done: m["done"].as_u64().unwrap_or(0).min(size), speed: 0.0 });
                        if let Some(x) = st.sessions.get_mut(&self.sid) { x.0 = fid.clone(); }
                        self.b.moving(&mut st);
                    }
                }
                self.b.paint();
                self.reader = Some(r.map_err(Some)?);
                self.fid = fid;
                watch_flows(self.b.clone());
                self.c.cmd(Cmd::Echo);
                self.c.json(&json!({ "t": "ok", "size": size }));
            }
            _ if self.reader.is_none() => {}   // o resto, só de quem já foi conferido
            "sdp" => {
                let (Some(k), Some(sdp)) = (m["k"].as_u64().map(|k| k as usize).filter(|k| *k < LINES), m["sdp"].as_str()) else { return Ok(()) };
                let (key, tx, c) = (serial(), self.tx.clone(), self.c.clone());
                let handle = rtc::spawn(Kind::DataIn { offer: sdp.into() }, Arc::new(move |e| match e {
                    Ev::Sdp { sdp, .. } => { c.json(&json!({ "t": "sdp", "k": k, "sdp": sdp })); }
                    Ev::Candidate(x) => { c.json(&json!({ "t": "ice", "k": k, "c": ice(&x) })); }
                    e => { let _ = tx.send(In::Line(k, key, e)); }
                }));
                if let Some(old) = self.lines.insert(k, Line { handle, key, waiting: 0 }) { old.handle.send(Cmd::Close); }
            }
            "ice" => if let (Some(l), Some(x)) = (m["k"].as_u64().and_then(|k| self.lines.get(&(k as usize))), m["c"]["candidate"].as_str()) { l.handle.send(Cmd::Candidate(x.into())); },
            "p" => {
                let mut st = self.b.st();
                if let Some(u) = st.ups.get_mut(&self.key) { u.done = m["done"].as_u64().unwrap_or(0); u.speed = m["speed"].as_f64().unwrap_or(0.0).max(0.0); }
                drop(st);
                self.b.paint();
            }
            "fim" => {
                let mut st = self.b.st();
                let Some(who) = st.ups.get(&self.key).map(|u| (u.uid.clone(), u.name.clone())) else { return Err(None) };
                let file = st.shares.get_mut(&self.fid).map(|s| { s.got.insert(who.0, who.1.clone()); s.name.clone() }).unwrap_or_default();
                self.b.save(&mut st);
                drop(st);
                self.b.toast(format!("{} baixou “{file}”.", who.1), false, 4000, None);
                return Err(None);
            }
            _ => {}
        }
        Ok(())
    }
    /// Cada pedido (o número do bloco) recebe de volta o número + os 16 KB dele.
    fn line(&mut self, k: usize, key: u64, e: Ev) -> Result<(), Stop> {
        let (Some(l), Some(r)) = (self.lines.get_mut(&k).filter(|l| l.key == key), &self.reader) else { return Ok(()) };
        match e {
            Ev::Data(d) => {
                let Ok(n) = <[u8; 4]>::try_from(&d[..]) else { return Ok(()) };
                let i = u32::from_be_bytes(n) as u64;
                if i * BLOCK >= r.size { return Ok(()); }
                if l.waiting >= AIR { return Err(None); }   // pedindo sem parar: não é o ScreenPLAY
                l.waiting += 1;
                let wait = give().delay(BLOCK);
                self.queue.push_back((Instant::now() + wait, k, key, i));
            }
            Ev::Closed(_) => { self.lines.remove(&k); }
            _ => {}
        }
        Ok(())
    }
    async fn feed(&mut self) -> Result<(), Stop> {
        let Some((_, k, key, i)) = self.queue.pop_front() else { return Ok(()) };
        if self.lines.get(&k).is_none_or(|l| l.key != key) { return Ok(()); }
        let Some(r) = &mut self.reader else { return Ok(()) };
        let seg = match r.seg(i / PER).await { Ok(s) => s, Err(why) => { if let Some(s) = self.b.st().shares.get_mut(&self.fid) { s.ok = false; } self.b.paint(); return Err(Some(why)); } };
        let from = ((i % PER) * BLOCK) as usize;
        let part = &seg[from.min(seg.len())..(from + BLOCK as usize).min(seg.len())];
        let mut out = Vec::with_capacity(4 + part.len());
        out.extend((i as u32).to_be_bytes());
        out.extend(part);
        give().sent += part.len() as u64;
        if let Some(l) = self.lines.get_mut(&k) { l.waiting -= 1; l.handle.send(Cmd::Send(out)); }
        Ok(())
    }
}
/// Um caminho, do jeito que o navegador entende.
pub fn ice(c: &str) -> Value { json!({ "candidate": c, "sdpMid": null, "sdpMLineIndex": 0 }) }
