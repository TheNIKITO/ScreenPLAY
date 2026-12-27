//! Banco Firestore por gRPC (HTTP/2 com o TLS do Windows): ler, gravar e ouvir ao vivo.
//! Uma ligação só com o Google serve para tudo. Os números dos campos vêm da definição oficial (google.firestore.v1).
use super::{Error, Res, auth::Auth, fail, fake, http, project, pb::{F, R, W, ints}, value::*};
use bytes::{Buf, Bytes, BytesMut};
use h2::{RecvStream, SendStream, client::{ResponseFuture, SendRequest}};
use std::{cmp::Ordering, collections::HashMap, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}}, time::Duration};
use tokio::{sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel}, time::{Instant, sleep, sleep_until, timeout}};

fn db() -> String { format!("projects/{}/databases/(default)", project()) }
fn full(path: &str) -> String { if path.is_empty() { format!("{}/documents", db()) } else { format!("{}/documents/{path}", db()) } }
/// Nome de documento sorteado, igual ao do Firebase (20 letras e números).
pub fn new_id() -> String {
    const A: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::with_capacity(20);
    while out.len() < 20 { let mut b = [0u8; 32]; crate::util::random(&mut b); out.extend(b.iter().filter(|x| **x < 248).map(|x| A[(*x % 62) as usize] as char).take(20 - out.len())); }
    out
}

// ---------------- o que pedir ----------------
#[derive(Clone, Debug, Default)]
pub struct Query { pub parent: String, pub coll: String, pub contains: Option<(String, V)>, pub order: Vec<(String, bool)>, pub limit: u32, pub after: Vec<V> }
impl Query {
    pub fn new(parent: &str, coll: &str) -> Query { Query { parent: parent.into(), coll: coll.into(), ..Default::default() } }
    pub fn contains(mut self, field: &str, v: V) -> Query { self.contains = Some((field.into(), v)); self }
    pub fn by(mut self, field: &str, desc: bool) -> Query { self.order = vec![(field.into(), desc)]; self }
    pub fn limit(mut self, n: u32) -> Query { self.limit = n; self }
    /// Continua depois deste documento (na ordem pedida).
    pub fn after(mut self, d: &Doc) -> Query { self.after = self.order.iter().map(|(f, _)| d.data.get(f).clone()).chain([V::Ref(full(&d.path))]).collect(); self }
    /// O Firestore desempata pelo nome do documento, no mesmo sentido da última ordem.
    fn orders(&self) -> Vec<(String, bool)> { let mut o = self.order.clone(); let desc = o.last().is_some_and(|x| x.1); o.push(("__name__".into(), desc)); o }
    fn write(&self, w: &mut W) {   // RunQueryRequest e QueryTarget têm os mesmos dois campos
        w.str(1, &full(&self.parent));
        w.msg(2, |q| {
            q.msg(2, |c| { c.str(2, &self.coll); });
            if let Some((f, v)) = &self.contains { q.msg(3, |x| { x.msg(2, |x| { x.msg(1, |r| { r.str(2, f); }); x.int(2, 7); x.msg(3, |x| v.write(x)); }); }); }
            for (f, desc) in self.orders() { q.msg(4, |o| { o.msg(1, |r| { r.str(2, &f); }); o.int(2, if desc { 2 } else { 1 }); }); }
            if self.limit > 0 { q.msg(5, |l| { l.int(1, self.limit as i64); }); }
            if !self.after.is_empty() { q.msg(7, |c| for v in &self.after { c.msg(1, |x| v.write(x)); }); }
        });
    }
    fn sort(&self, a: &Doc, b: &Doc) -> Ordering {
        for (f, desc) in &self.order { let o = a.data.get(f).order(b.data.get(f)); if o.is_ne() { return if *desc { o.reverse() } else { o }; } }
        let o = a.path.cmp(&b.path);
        if self.order.last().is_some_and(|x| x.1) { o.reverse() } else { o }
    }
}
#[derive(Clone, Debug)]
pub enum What { Doc(String), Query(Query) }

// ---------------- gravar ----------------
#[derive(Clone, Copy, PartialEq, Debug)]
enum How { Set, Merge, Update, Delete, /** só confere que ninguém mexeu */ Verify }
#[derive(Clone, Debug)]
enum Turn { Now, Union(Vec<V>), Minus(Vec<V>) }
#[derive(Clone, Debug)]
pub enum Pre { Exists(bool), Time(i64) }
#[derive(Clone, Debug)]
pub struct Write { how: How, path: String, data: Map, mask: Vec<String>, turns: Vec<(String, Turn)>, pre: Option<Pre> }
fn put(m: &mut Map, parts: &[&str], v: V) {
    if let [last] = parts { m.insert(last.to_string(), v); return; }
    let e = m.entry(parts[0].into()).or_insert_with(|| V::Map(Map::new()));
    if let V::Map(x) = e { put(x, &parts[1..], v); }
}
impl Write {
    fn new(how: How, path: &str, data: Map) -> Write { Write { how, path: path.into(), data, mask: vec![], turns: vec![], pre: None } }
    pub fn set(path: &str, data: Map) -> Write { Write::new(How::Set, path, data) }
    /// Só mexe nos campos dados (cria o documento se não existir).
    pub fn merge(path: &str, data: Map) -> Write { let mask = data.keys().map(|k| field_path(&[k])).collect(); Write { mask, ..Write::new(How::Merge, path, data) } }
    /// Só mexe nos campos pedidos com `field`, `gone`, `now`… (o documento precisa existir).
    pub fn update(path: &str) -> Write { Write { pre: Some(Pre::Exists(true)), ..Write::new(How::Update, path, Map::new()) } }
    pub fn delete(path: &str) -> Write { Write::new(How::Delete, path, Map::new()) }
    pub fn field(mut self, parts: &[&str], v: impl Into<V>) -> Write { put(&mut self.data, parts, v.into()); self.mask.push(field_path(parts)); self }
    pub fn gone(mut self, parts: &[&str]) -> Write { self.mask.push(field_path(parts)); self }
    /// Hora do servidor (serverTimestamp).
    pub fn now(mut self, parts: &[&str]) -> Write { self.turns.push((field_path(parts), Turn::Now)); self }
    pub fn union(mut self, parts: &[&str], v: Vec<V>) -> Write { self.turns.push((field_path(parts), Turn::Union(v))); self }
    pub fn minus(mut self, parts: &[&str], v: Vec<V>) -> Write { self.turns.push((field_path(parts), Turn::Minus(v))); self }
    pub fn when(mut self, p: Pre) -> Write { self.pre = Some(p); self }
    fn write(&self, w: &mut W) {
        let name = full(&self.path);
        if self.how == How::Delete { w.str(2, &name); } else if self.how == How::Verify { w.str(5, &name); } else {
            w.msg(1, |d| { d.str(1, &name); fields(d, 2, &self.data); });
            // Mesmo vazia, a máscara precisa ir: sem ela o Firestore troca o documento inteiro.
            if self.how != How::Set { w.msg(3, |m| for f in &self.mask { m.str(1, f); }); }
            for (f, t) in &self.turns {
                w.msg(7, |x| { x.str(1, f); match t { Turn::Now => { x.int(2, 1); } Turn::Union(l) => { x.msg(6, |a| for v in l { a.msg(1, |y| v.write(y)); }); } Turn::Minus(l) => { x.msg(7, |a| for v in l { a.msg(1, |y| v.write(y)); }); } } });
            }
        }
        match self.pre { Some(Pre::Exists(e)) => { w.msg(4, |p| { p.bool(1, e); }); } Some(Pre::Time(t)) => { w.msg(4, |p| { p.msg(2, |x| { x.int(1, t.div_euclid(1_000_000)); x.int(2, t.rem_euclid(1_000_000) * 1000); }); }); } None => {} }
    }
}

// ---------------- gRPC ----------------
const CODES: [&str; 17] = ["ok", "cancelled", "unknown", "invalid-argument", "deadline-exceeded", "not-found", "already-exists", "permission-denied", "resource-exhausted",
    "failed-precondition", "aborted", "out-of-range", "unimplemented", "internal", "unavailable", "data-loss", "unauthenticated"];
fn status(n: i64, msg: String) -> Error { Error { code: CODES.get(n as usize).unwrap_or(&"unknown").to_string(), msg } }
/// `true` = o pedido nem saiu daqui (pode repetir sem medo).
struct Broke(Error, bool);
fn unavailable(e: impl ToString) -> Error { Error::new("unavailable", e) }

/// Passou disso sem conseguir, para de repetir e avisa quem pediu.
const PATIENCE: Duration = Duration::from_secs(8);
struct Link { tx: SendRequest<Bytes>, dead: Arc<AtomicBool> }
#[derive(Default)]
struct Dial { link: Option<Link>, /** a última tentativa de ligar que não deu */ fail: Option<(Instant, Error)> }
pub struct Net { auth: Arc<Auth>, dial: tokio::sync::Mutex<Dial> }
impl Net {
    async fn link(&self) -> Res<(SendRequest<Bytes>, Arc<AtomicBool>)> {
        let asked = Instant::now();
        let mut g = self.dial.lock().await;
        if let Some(l) = &g.link { if !l.dead.load(Relaxed) { return Ok((l.tx.clone(), l.dead.clone())); } }
        // Enquanto eu esperava a vez, outro pedido tentou ligar e não conseguiu: não adianta tentar tudo de novo.
        if let Some((t, e)) = &g.fail { if *t >= asked { return Err(e.clone()); } }
        match self.dial().await { Ok(l) => { let r = (l.tx.clone(), l.dead.clone()); *g = Dial { link: Some(l), fail: None }; Ok(r) } Err(e) => { g.fail = Some((Instant::now(), e.clone())); Err(e) } }
    }
    async fn dial(&self) -> Res<Link> {
        let io = match fake() { Some((h, _, p)) => http::open(h, *p, false, &[]).await, None => http::open("firestore.googleapis.com", 443, true, &["h2"]).await }.map_err(unavailable)?;
        let (tx, mut conn) = timeout(Duration::from_secs(10), h2::client::Builder::new().initial_window_size(1 << 20).initial_connection_window_size(2 << 20).handshake::<_, Bytes>(io)).await.map_err(unavailable)?.map_err(unavailable)?;
        let dead = Arc::new(AtomicBool::new(false));
        let (d, ping) = (dead.clone(), conn.ping_pong());
        tokio::spawn(async move {
            // Descobre em menos de um minuto que a internet caiu (o Android do Firestore faz igual).
            let alive = async { if let Some(mut p) = ping { loop { sleep(Duration::from_secs(30)).await; if !matches!(timeout(Duration::from_secs(20), p.ping(h2::Ping::opaque())).await, Ok(Ok(_))) { return; } } } else { std::future::pending().await } };
            tokio::select! { _ = &mut conn => {} _ = alive => crate::log("[banco] a ligação parou de responder") }
            d.store(true, Relaxed);
        });
        Ok(Link { tx, dead })
    }
    async fn open(&self, method: &str) -> Result<(SendStream<Bytes>, Reader), Broke> {
        // Sem conta ainda dá para perguntar o que é público (se um nick está livre).
        let token = match self.auth.uid() { None => None, Some(_) => Some(self.auth.token().await.map_err(|e| Broke(if e.is("auth/network-request-failed") { unavailable(e.msg) } else { e }, true))?) };
        let (tx, dead) = self.link().await.map_err(|e| Broke(e, true))?;
        let kill = |e: h2::Error| { dead.store(true, Relaxed); Broke(unavailable(e), true) };
        let mut tx = tx.ready().await.map_err(kill)?;
        let base = match fake() { Some((h, _, p)) => format!("http://{h}:{p}"), None => "https://firestore.googleapis.com".into() };
        let mut req = ::http::Request::post(format!("{base}/google.firestore.v1.Firestore/{method}"))
            .header("content-type", "application/grpc").header("te", "trailers").header("user-agent", "grpc-rust-screenplay")
            .header("google-cloud-resource-prefix", db()).header("x-goog-request-params", db()).header("x-goog-api-client", "gl-rust/ fire/ grpc/");
        if let Some(t) = token { req = req.header("authorization", format!("Bearer {t}")); }
        let req = req.body(()).map_err(|e| Broke(unavailable(e), true))?;
        let (resp, send) = tx.send_request(req, false).map_err(kill)?;
        Ok((send, Reader { wait: Some(resp), body: None, buf: BytesMut::new(), dead }))
    }
    /// Um pedido, uma ou mais respostas.
    async fn call(&self, method: &str, msg: &[u8]) -> Result<Vec<Vec<u8>>, Broke> {
        let limit = Duration::from_secs(15 + msg.len() as u64 / 20_000);
        match timeout(limit, async {
            let (mut tx, mut rx) = self.open(method).await?;
            tx.send_data(frame(msg), true).map_err(|e| Broke(unavailable(e), true))?;
            let mut out = vec![];
            while let Some(m) = rx.next().await? { out.push(m); }
            Ok(out)
        }).await {
            Ok(r) => r,
            Err(_) => { if let Ok(g) = self.dial.try_lock() { if let Some(l) = &g.link { l.dead.store(true, Relaxed); } } Err(Broke(unavailable("tempo esgotado"), false)) }   // ocupado = alguém já está ligando de novo
        }
    }
    /// Leitura: pode repetir à vontade.
    async fn read(&self, method: &str, msg: &[u8]) -> Res<Vec<Vec<u8>>> {
        let (mut last, start) = (unavailable(""), Instant::now());
        for t in 0..3 {
            if t > 0 && start.elapsed() > PATIENCE { break; }
            if t > 0 { sleep(Duration::from_millis(300 * t * t)).await; }
            match self.call(method, msg).await {
                Ok(v) => return Ok(v),
                Err(Broke(e, _)) if e.is("unauthenticated") => { let _ = self.auth.refresh().await; last = e; }
                Err(Broke(e, _)) if ["unavailable", "internal", "aborted", "deadline-exceeded"].contains(&e.code.as_str()) => last = e,
                Err(Broke(e, _)) => return Err(e),
            }
        }
        Err(last)
    }
    /// Gravação: só repete o que com certeza não chegou lá.
    async fn commit(&self, msg: &[u8]) -> Res<()> {
        let start = Instant::now();
        for t in 0.. {
            match self.call("Commit", msg).await {
                Ok(_) => return Ok(()),
                Err(Broke(e, _)) if e.is("unauthenticated") && t == 0 => { let _ = self.auth.refresh().await; }
                Err(Broke(e, unsent)) if t < 2 && start.elapsed() < PATIENCE && (unsent && e.is("unavailable") || e.is("aborted")) => sleep(Duration::from_millis(400 * (t + 1))).await,
                Err(Broke(e, _)) => return Err(e),
            }
        }
        unreachable!()
    }
}
fn frame(msg: &[u8]) -> Bytes { let mut b = Vec::with_capacity(msg.len() + 5); b.push(0); b.extend((msg.len() as u32).to_be_bytes()); b.extend(msg); b.into() }

/// As respostas de uma chamada, uma mensagem por vez. Pode ser interrompido no meio (select!) sem perder nada.
struct Reader { wait: Option<ResponseFuture>, body: Option<RecvStream>, buf: BytesMut, dead: Arc<AtomicBool> }
impl Reader {
    fn broke(&self, e: h2::Error) -> Broke {
        let refused = e.reason() == Some(h2::Reason::REFUSED_STREAM) || e.is_go_away() && e.is_remote();
        if e.is_io() || e.is_go_away() { self.dead.store(true, Relaxed); }
        Broke(unavailable(e), refused)
    }
    async fn next(&mut self) -> Result<Option<Vec<u8>>, Broke> {
        if let Some(w) = &mut self.wait {
            let r = w.await;
            self.wait = None;
            let r = r.map_err(|e| self.broke(e))?;
            let (head, body) = r.into_parts();
            if let Some(e) = trailer(&head.headers) { return Err(Broke(e, false)); }
            if !head.status.is_success() {
                let c = match head.status.as_u16() { 400 => 13, 401 => 16, 403 => 7, 404 => 12, 429 => 8, 500..=599 => 14, _ => 2 };
                return Err(Broke(status(c, format!("HTTP {}", head.status)), false));
            }
            self.body = Some(body);
        }
        let Some(body) = &mut self.body else { return Ok(None) };
        loop {
            if self.buf.len() >= 5 {
                let n = u32::from_be_bytes(self.buf[1..5].try_into().unwrap()) as usize;
                if self.buf.len() >= 5 + n { self.buf.advance(5); return Ok(Some(self.buf.split_to(n).to_vec())); }
                self.buf.reserve(5 + n - self.buf.len());
            }
            match body.data().await {
                Some(Ok(d)) => { let _ = body.flow_control().release_capacity(d.len()); self.buf.extend_from_slice(&d); }
                Some(Err(e)) => return Err(self.broke(e)),
                None => return match body.trailers().await {
                    Ok(Some(t)) => trailer(&t).map_or(Ok(None), |e| Err(Broke(e, false))),
                    Ok(None) => Ok(None),
                    Err(e) => Err(self.broke(e)),
                },
            }
        }
    }
}
fn trailer(h: &::http::HeaderMap) -> Option<Error> {
    let n: i64 = h.get("grpc-status")?.to_str().ok()?.parse().ok()?;
    if n == 0 { return None; }
    Some(status(n, h.get("grpc-message").and_then(|m| m.to_str().ok()).map(crate::util::unescape).unwrap_or_default()))
}

// ---------------- ouvir ao vivo ----------------
pub type OnSnap = Arc<dyn Fn(Res<Vec<Arc<Doc>>>) + Send + Sync>;
enum Op { Add(u64, What, OnSnap), Remove(u64), Kick, Clear }
/// Enquanto existir, continua ouvindo. Soltar = parar.
pub struct Sub { id: u64, tx: UnboundedSender<Op> }
impl Drop for Sub { fn drop(&mut self) { let _ = self.tx.send(Op::Remove(self.id)); } }

/// `current`: o servidor já mandou tudo que esta escuta tem. `dirty`: mudou desde o último retrato entregue.
/// `loose`: mudou depois do último marcador (`resume`), então o servidor não sabe que isto chegou aqui.
struct Target { what: What, on: OnSnap, wire: i32, docs: HashMap<String, Arc<Doc>>, current: bool, dirty: bool, loose: bool, resume: Vec<u8> }
impl Target {
    fn request(&self) -> Bytes {
        let mut w = W::default();
        w.str(1, &db());
        w.msg(2, |t| {
            match &self.what { What::Query(q) => { t.msg(2, |x| q.write(x)); } What::Doc(p) => { t.msg(3, |x| { x.str(2, &full(p)); }); } }
            if !self.resume.is_empty() { t.bytes(4, &self.resume); }
            t.int(5, self.wire as i64);
        });
        frame(&w.0)
    }
    fn emit(&mut self) {
        self.dirty = false;
        let mut l: Vec<_> = self.docs.values().cloned().collect();
        if let What::Query(q) = &self.what { l.sort_by(|a, b| q.sort(a, b)); if q.limit > 0 { l.truncate(q.limit as usize); } }
        (self.on)(Ok(l));
    }
}

pub struct Store { net: Arc<Net>, tx: UnboundedSender<Op>, next: AtomicU64, online: Arc<AtomicBool> }
/// Avisa quando o banco fica sem responder (false) e quando volta (true).
pub type OnState = Arc<dyn Fn(bool) + Send + Sync>;
impl Store {
    pub fn new(auth: Arc<Auth>, on: OnState) -> Arc<Store> {
        let (tx, rx) = unbounded_channel();
        let net = Arc::new(Net { auth, dial: Default::default() });
        let online = Arc::new(AtomicBool::new(true));
        crate::rt().spawn(watch(net.clone(), rx, online.clone(), on));
        Arc::new(Store { net, tx, next: AtomicU64::new(1), online })
    }
    pub fn online(&self) -> bool { self.online.load(Relaxed) }
    pub fn listen(&self, what: What, on: OnSnap) -> Sub {
        let id = self.next.fetch_add(1, Relaxed);
        let _ = self.tx.send(Op::Add(id, what, on));
        Sub { id, tx: self.tx.clone() }
    }
    /// O PC acordou ou a rede voltou: tenta agora, sem esperar.
    pub fn kick(&self) { let _ = self.tx.send(Op::Kick); }
    /// Saiu da conta: para de ouvir tudo.
    pub fn clear(&self) { let _ = self.tx.send(Op::Clear); }

    async fn fetch(&self, path: &str) -> Res<Option<(Doc, i64)>> {
        let mut w = W::default();
        w.str(1, &db()).str(2, &full(path));
        for m in self.net.read("BatchGetDocuments", &w.0).await? {
            for (n, f) in R(&m) { if n == 1 { return Ok(Some((Doc::read(f.bytes()), R(f.bytes()).filter(|x| x.0 == 4).map(|x| read_time(x.1.bytes())).last().unwrap_or(0)))); } }
        }
        Ok(None)
    }
    pub async fn get(&self, path: &str) -> Res<Option<Doc>> { Ok(self.fetch(path).await?.map(|x| x.0)) }
    pub async fn list(&self, q: &Query) -> Res<Vec<Doc>> {
        let mut w = W::default();
        q.write(&mut w);
        Ok(self.net.read("RunQuery", &w.0).await?.iter().flat_map(|m| R(m).filter(|x| x.0 == 1).map(|x| Doc::read(x.1.bytes())).collect::<Vec<_>>()).collect())
    }
    pub async fn commit(&self, writes: &[Write]) -> Res<()> {
        let mut w = W::default();
        w.str(1, &db());
        for x in writes { w.msg(2, |m| x.write(m)); }
        self.net.commit(&w.0).await
    }
    /// Lê um documento e grava só se ninguém mexeu nele no meio do caminho (tenta de novo se mexeu).
    pub async fn change(&self, path: &str, make: impl Fn(Option<&Doc>) -> Res<Vec<Write>>) -> Res<()> {
        for _ in 0..5 {
            let now = self.fetch(path).await?;
            let pre = now.as_ref().map_or(Pre::Exists(false), |x| Pre::Time(x.1));
            let mut writes = make(now.as_ref().map(|x| &x.0))?;
            match writes.iter_mut().find(|w| w.path == path) { Some(w) => w.pre = Some(pre), None => writes.push(Write { pre: Some(pre), ..Write::new(How::Verify, path, Map::new()) }) }
            match self.commit(&writes).await { Err(e) if e.is("failed-precondition") || e.is("aborted") => sleep(Duration::from_millis(200)).await, r => return r }
        }
        fail("aborted")
    }
}

enum End { Gone, Again, Fail(Error) }
async fn watch(net: Arc<Net>, mut rx: UnboundedReceiver<Op>, online: Arc<AtomicBool>, state: OnState) {
    let mut ts: HashMap<u64, Target> = HashMap::new();
    let (mut wait, mut fails, mut wire) = (Duration::ZERO, 0, 0);
    let say = |v: bool| if online.swap(v, Relaxed) != v { state(v) };
    loop {
        while ts.is_empty() { match rx.recv().await { Some(op) => { apply(&mut ts, op); } None => return } }
        if !wait.is_zero() {
            let mut r = [0u8; 1];
            crate::util::random(&mut r);
            let until = Instant::now() + wait.mul_f32(0.5 + r[0] as f32 / 255.0);   // cada PC espera um tempo diferente
            loop { tokio::select! { op = rx.recv() => match op { None => return, Some(Op::Kick) => break, Some(op) => { apply(&mut ts, op); } }, _ = sleep_until(until) => break } }
            if ts.is_empty() { wait = Duration::ZERO; continue; }
        }
        let mut healthy = false;
        let end = session(&net, &mut ts, &mut rx, &mut wire, &mut || { if !healthy { healthy = true; say(true); } }).await;
        if healthy { wait = Duration::ZERO; fails = 0; }
        match end {
            End::Gone => return,
            End::Again => {}
            End::Fail(e) => {
                crate::log(&format!("[banco] {e}"));
                if e.is("unauthenticated") { let _ = net.auth.refresh().await; }
                fails += 1;
                wait = if e.is("resource-exhausted") { Duration::from_secs(60) } else { (wait * 3 / 2).clamp(Duration::from_millis(700), Duration::from_secs(60)) };
                if fails >= 2 { say(false); }
            }
        }
    }
}
fn apply(ts: &mut HashMap<u64, Target>, op: Op) {
    match op {
        Op::Add(id, what, on) => { ts.insert(id, Target { what, on, wire: 0, docs: HashMap::new(), current: false, dirty: true, loose: false, resume: vec![] }); }
        Op::Remove(id) => { ts.remove(&id); }
        Op::Clear => ts.clear(),
        Op::Kick => {}
    }
}

/// Uma ligação de escuta, do começo ao fim. Se cair, a próxima continua de onde parou (resume token).
async fn session(net: &Net, ts: &mut HashMap<u64, Target>, rx: &mut UnboundedReceiver<Op>, wire: &mut i32, healthy: &mut (dyn FnMut() + Send)) -> End {
    let (mut tx, mut reader) = match net.open("Listen").await { Ok(x) => x, Err(Broke(e, _)) => return End::Fail(e) };
    let mut start = |t: &mut Target, tx: &mut SendStream<Bytes>| {
        *wire += 2;
        t.wire = *wire;
        t.current = false;   // só entrega o próximo retrato depois que ela alcançar o presente
        // Caiu entre a novidade e o marcador dela: se ela sair de lá antes de eu voltar, ninguém me avisa. Pede a lista inteira.
        if std::mem::take(&mut t.loose) { t.resume.clear(); }
        if t.resume.is_empty() { t.docs.clear(); t.dirty = true; }
        tx.send_data(t.request(), false)
    };
    for t in ts.values_mut() { if let Err(e) = start(t, &mut tx) { return End::Fail(unavailable(e)); } }
    // A credencial vence em 1 hora: troca de ligação 4 minutos antes, sem perder nada.
    let renew = Instant::now() + net.auth.left().saturating_sub(Duration::from_secs(240)).max(Duration::from_secs(30));
    loop {
        tokio::select! {
            op = rx.recv() => match op {
                None => return End::Gone,
                Some(Op::Kick) => { reader.dead.store(true, Relaxed); return End::Again; }   // depois de dormir a ligação antiga pode estar morta sem saber
                Some(Op::Clear) => { ts.clear(); return End::Again; }
                Some(Op::Remove(id)) => if let Some(t) = ts.remove(&id) {
                    let mut w = W::default();
                    w.str(1, &db()).int(3, t.wire as i64);
                    if tx.send_data(frame(&w.0), false).is_err() { return End::Fail(unavailable("")); }
                },
                Some(op) => { let new = if let Op::Add(id, ..) = &op { *id } else { 0 }; apply(ts, op); if let Some(t) = ts.get_mut(&new) { if let Err(e) = start(t, &mut tx) { return End::Fail(unavailable(e)); } } }
            },
            _ = sleep_until(renew) => return End::Again,
            m = reader.next() => match m {
                Err(Broke(e, _)) => return End::Fail(e),
                Ok(None) => return End::Fail(unavailable("o servidor encerrou a escuta")),
                Ok(Some(m)) => {
                    healthy();
                    if let Some(id) = message(&m, ts) {   // a conta de documentos não bateu: pede a lista de novo
                        if let Some(t) = ts.get_mut(&id) {
                            let mut w = W::default();
                            w.str(1, &db()).int(3, t.wire as i64);
                            t.resume.clear();
                            if tx.send_data(frame(&w.0), false).is_err() || start(t, &mut tx).is_err() { return End::Fail(unavailable("")); }
                        }
                    }
                }
            },
        }
    }
}

/// Uma mensagem do servidor. Devolve o alvo que precisa ser pedido de novo, se houver.
fn message(m: &[u8], ts: &mut HashMap<u64, Target>) -> Option<u64> {
    for (n, f) in R(m) {
        let b = f.bytes();
        match n {
            2 => {   // TargetChange
                let (mut kind, mut ids, mut cause, mut token, mut read) = (0, vec![], None, vec![], 0);
                for (n, f) in R(b) { match n { 1 => kind = f.int(), 2 => ints(f, &mut ids), 3 => cause = Some(f.bytes()), 4 => token = f.bytes().to_vec(), 6 => read = read_time(f.bytes()), _ => {} } }
                let all = ids.is_empty();
                if kind == 2 {
                    let e = cause.map(|c| { let (mut code, mut msg) = (0, String::new()); for (n, f) in R(c) { match n { 1 => code = f.int(), 2 => msg = f.str(), _ => {} } } status(code, msg) });
                    let gone: Vec<u64> = ts.iter().filter(|(_, t)| ids.contains(&t.wire)).map(|(id, _)| *id).collect();
                    for id in gone { if let Some(t) = ts.remove(&id) { (t.on)(Err(e.clone().unwrap_or_else(|| unavailable("")))); } }
                    continue;
                }
                for t in ts.values_mut().filter(|t| t.wire != 0 && (all || ids.contains(&t.wire))) {
                    if !token.is_empty() && (!all || t.current) { t.resume = token.clone(); t.loose = false; }
                    if kind == 3 { t.current = true; }
                    if kind == 4 { t.docs.clear(); t.current = false; t.dirty = true; t.resume.clear(); }
                }
                if all && read > 0 { for t in ts.values_mut().filter(|t| t.current && t.dirty) { t.emit(); } }   // retrato completo e coerente
            }
            3 => {   // DocumentChange
                let (mut doc, mut add, mut del) = (None, vec![], vec![]);
                for (n, f) in R(b) { match n { 1 => doc = Some(Arc::new(Doc::read(f.bytes()))), 5 => ints(f, &mut add), 6 => ints(f, &mut del), _ => {} } }
                let Some(d) = doc else { continue };
                for t in ts.values_mut() {
                    if add.contains(&t.wire) { if t.docs.get(&d.path).is_none_or(|o| o.data != d.data) { t.docs.insert(d.path.clone(), d.clone()); (t.dirty, t.loose) = (true, true); } }
                    else if del.contains(&t.wire) && t.docs.remove(&d.path).is_some() { (t.dirty, t.loose) = (true, true); }
                }
            }
            4 | 6 => {   // DocumentDelete / DocumentRemove
                let (mut path, mut del) = (String::new(), vec![]);
                for (k, f) in R(b) { if k == 1 { path = short(&f.str()).into(); } else if k == if n == 4 { 6 } else { 2 } { ints(f, &mut del); } }
                for t in ts.values_mut().filter(|t| del.contains(&t.wire)) { if t.docs.remove(&path).is_some() { (t.dirty, t.loose) = (true, true); } }
            }
            5 => {   // ExistenceFilter: quantos documentos eu deveria ter
                let (mut id, mut count) = (0, 0);
                for (n, f) in R(b) { match (n, f) { (1, F::Int(v)) => id = v as i32, (2, F::Int(v)) => count = v as usize, _ => {} } }
                if let Some((k, _)) = ts.iter().find(|(_, t)| t.wire == id && t.docs.len() != count) { return Some(*k); }
            }
            _ => {}
        }
    }
    None
}
