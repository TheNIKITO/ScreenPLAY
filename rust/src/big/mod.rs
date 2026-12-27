//! Arquivos grandes do chat (mais de 8 MB, até 1 GB): vão direto do PC de quem mandou para o de quem baixa, do mesmo jeito
//! da versão em Electron (big-transfer.js e big-files.js), então uma fala com a outra.
//!  - Quem mandou fica atendendo num endereço próprio deste PC; ele vai na mensagem.
//!  - Quem baixa liga para lá, mostra a credencial da conta e pede blocos de 16 KB por até 8 conexões (`get`).
//!  - Quem manda confere quem é, lê do disco e dá a vez para a transmissão (`give`).
//!  - De 1 em 1 MB vai para o disco, e o que já chegou fica anotado: se cair, continua de onde parou (`disk`).
mod disk;
mod get;
mod give;
mod view;
use crate::{
    data::{Att, AttKind, Chat, Db, short_name},
    net::{peer::{Fail, Peer, PeerEv}, rtc},
    os, util::{self, now_ms},
};
use disk::{Down, Share, hash_file, new_part, part_ok, same};
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, Mutex, MutexGuard, Weak, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use tokio::sync::{Notify, mpsc::UnboundedSender};
pub use view::{Act, View};

pub const MAX: u64 = 1 << 30;
const PREFIX: &str = "screenplay-f1-";
const BLOCK: u64 = 16 * 1024;     // cada pedido
const SEG: u64 = 1024 * 1024;     // cada gravação
const PER: u64 = SEG / BLOCK;
const LINES: usize = 8;           // conexões de dados ao mesmo tempo
const AIR: usize = 512;           // máximo de pedidos no ar (8 MB)
const STALL: Duration = Duration::from_secs(15);   // nada chegando nesse tempo = caiu
const SLOW: f64 = 6e6;            // transmitindo ou assistindo: no máximo 48 Mbps para o arquivo

/// O que sai daqui para a janela.
pub enum Note { Paint, Toast { text: String, err: bool, ms: u64, show: Option<PathBuf> } }
pub type Hook = Arc<dyn Fn(Note) + Send + Sync>;

/// Alguém baixando um arquivo meu.
struct Up { sid: u64, fid: String, uid: String, name: String, done: u64, speed: f64 }
#[derive(Clone, Copy, PartialEq)]
enum Link { No, Opening, Open, /** ligado, mas sem falar com o servidor de encontro */ Cut }
struct Keep { _pc: os::Awake, _tick: os::Tick }
struct St {
    me: (String, String), shares: HashMap<String, Share>, downs: HashMap<String, Down>, saving: HashSet<String>,
    uid: String, ready: bool, r#gen: u64,
    peer: Option<Peer>, link: Link, fails: u32, retry: u64,
    ups: HashMap<String, Up>, /** ligações abertas com quem baixa de mim: (arquivo, para encerrar) */ sessions: HashMap<u64, (String, UnboundedSender<give::In>)>,
    keep: Option<Keep>, dirty: bool, online: HashSet<String>,
}
pub struct Big { db: Arc<Db>, file: PathBuf, hook: Hook, st: Mutex<St>, link: Notify, busy: AtomicBool, me: Weak<Big> }

fn serial() -> u64 { static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1); N.fetch_add(1, Relaxed) }
fn rand(n: usize) -> String {
    const A: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut o = String::with_capacity(n);
    while o.len() < n { let mut b = [0u8; 32]; util::random(&mut b); for x in b { if x < 248 && o.len() < n { o.push(A[(x % 62) as usize] as char); } } }
    o
}
async fn block<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> { tokio::task::spawn_blocking(f).await.ok() }
fn segs(size: u64) -> u64 { size.div_ceil(SEG) }
fn seg_size(size: u64, n: u64) -> u64 { SEG.min(size - n * SEG) }

impl Big {
    /// `dir` = pasta dos ajustes. O arquivo tem o mesmo nome e formato do da versão em Electron.
    pub fn new(db: Arc<Db>, dir: &Path, hook: Hook) -> Arc<Big> {
        let file = dir.join("big-files.json");
        let (mut me, shares, downs) = disk::load(&file);
        let fresh = me.0.len() != 16 || !me.0.bytes().all(|b| b.is_ascii_alphanumeric()) || me.1.is_empty();
        if fresh { me = (rand(16), rand(16)); }   // o "endereço" deste PC para quem vai baixar
        let st = St {
            me, shares, downs, saving: HashSet::new(), uid: String::new(), ready: false, r#gen: 0, peer: None, link: Link::No, fails: 0, retry: 0,
            ups: HashMap::new(), sessions: HashMap::new(), keep: None, dirty: false, online: HashSet::new(),
        };
        Arc::new_cyclic(|w| Big { db, file, hook, st: Mutex::new(st), link: Notify::new(), busy: AtomicBool::new(false), me: w.clone() })
    }
    fn st(&self) -> MutexGuard<'_, St> { self.st.lock().unwrap_or_else(|e| e.into_inner()) }
    fn arc(&self) -> Arc<Big> { self.me.upgrade().expect("app aberto") }
    fn paint(&self) { (self.hook)(Note::Paint); }
    fn toast(&self, text: String, err: bool, ms: u64, show: Option<PathBuf>) { (self.hook)(Note::Toast { text, err, ms, show }); }
    fn save(&self, st: &mut St) { st.dirty = false; disk::save(&self.file, &st.me, &st.shares, &st.downs); }
    /// Grava daqui a pouco (baixando, muda várias vezes por segundo).
    fn save_soon(&self, st: &mut St) {
        if std::mem::replace(&mut st.dirty, true) { return; }
        let me = self.arc();
        crate::rt().spawn(async move { tokio::time::sleep(Duration::from_secs(2)).await; let mut st = me.st(); if st.dirty { me.save(&mut st); } });
    }
    /// Quantas transferências estão acontecendo: o PC não dorme no meio.
    fn moving(&self, st: &mut St) {
        let on = !st.ups.is_empty() || st.downs.values().any(|d| d.uid == st.uid && d.state.moving());
        if on == st.keep.is_some() { return; }
        st.keep = on.then(|| Keep { _pc: os::awake_pc(), _tick: os::tick() });
    }

    // ---------------- entrar e sair da conta ----------------
    pub fn start(&self, uid: &str) {
        self.stop();
        let me = self.arc();
        let g = { let mut st = self.st(); st.uid = uid.into(); st.r#gen };
        crate::rt().spawn(async move {
            let (m, uid) = (me.clone(), me.st().uid.clone());
            block(move || m.check_files(&uid)).await;
            let todo: Vec<(String, u64)> = {
                let mut st = me.st();
                if st.r#gen != g { return; }
                st.ready = true;
                let uid = st.uid.clone();
                st.downs.iter().filter(|(_, d)| d.uid == uid && !d.done).map(|(f, d)| (f.clone(), d.serial)).collect()
            };
            me.paint();
            me.listen();
            for (fid, s) in todo { me.clone().spawn_run(fid, s); }   // continua o que ficou pela metade
        });
    }
    /// Os arquivos que ofereço continuam lá? O que eu baixei ou estava baixando também?
    fn check_files(&self, uid: &str) {
        let (shares, downs): (Vec<_>, Vec<_>) = { let st = self.st(); (st.shares.iter().filter(|x| x.1.uid == uid).map(|(f, s)| (f.clone(), s.path.clone(), s.size, s.mtime)).collect(), st.downs.iter().filter(|x| x.1.uid == uid).map(|(f, d)| (f.clone(), d.done, d.path.clone(), d.part.clone(), d.at)).collect()) };
        for (f, p, size, mtime) in shares { let ok = same(&p, size, mtime); if let Some(s) = self.st().shares.get_mut(&f) { s.ok = ok; } }
        for (f, done, path, part, at) in downs {
            let gone = |p: &Path| matches!(std::fs::metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
            if done { if gone(&path) { self.drop_down(&f); } continue; }   // apagou ou moveu: dá para baixar de novo
            if now_ms() - at > 30 * 24 * 3_600_000 { self.drop_down(&f); continue; }   // parado há mais de 30 dias
            if gone(&part) {   // sumiu o pedaço: recomeça do zero
                match new_part(&path) { Ok(p) => if let Some(d) = self.st().downs.get_mut(&f) { d.part = p; d.reset(); }, Err(_) => self.drop_down(&f) }
            }
        }
    }
    pub fn stop(&self) {
        let mut st = self.st();
        st.r#gen += 1;
        st.ready = false;
        st.uid.clear();
        for d in st.downs.values_mut() { d.serial = serial(); d.rest(); }   // quem estava trabalhando nele percebe e para
        for (_, tx) in st.sessions.values() { let _ = tx.send(give::In::End); }
        st.sessions.clear();
        st.ups.clear();
        if let Some(p) = st.peer.take() { p.destroy(); }
        st.link = Link::No;
        self.moving(&mut st);
        if st.dirty { self.save(&mut st); }
        drop(st);
        self.link.notify_waiters();
    }

    // ---------------- meu endereço ----------------
    /// Pronto para ligar e ser achado (espera abrir, se precisar).
    async fn peer(&self) -> Option<Peer> {
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        self.open();
        loop {
            let wait = self.link.notified();
            tokio::pin!(wait);
            wait.as_mut().enable();
            { let st = self.st(); match st.link { Link::Open => return st.peer.clone(), Link::Cut | Link::No => return None, Link::Opening => {} } }
            tokio::time::timeout_at(end, wait).await.ok()?;
        }
    }
    fn open(&self) {
        let mut st = self.st();
        if st.uid.is_empty() || st.link != Link::No { return; }
        st.link = Link::Opening;
        let (w, g) = (self.me.clone(), st.r#gen);
        let _rt = crate::rt().enter();
        st.peer = Some(Peer::open_as(format!("{PREFIX}{}", st.me.0), st.me.1.clone(), Arc::new(move |e| if let Some(b) = w.upgrade() { b.on_peer(g, e); })));
    }
    fn on_peer(&self, g: u64, e: PeerEv) {
        let mut st = self.st();
        if st.r#gen != g { return; }
        match e {
            PeerEv::Open => { st.link = Link::Open; st.fails = 0; }
            PeerEv::Disconnected => st.link = Link::Cut,
            PeerEv::Failed(f) => {
                if f == Fail::Taken { util::log("[arquivo grande] o endereço deste PC está em uso"); }
                (st.peer, st.link) = (None, Link::No);
                self.again(&mut st);
            }
            PeerEv::Missing(id) => { for d in st.downs.values() { if let Some(tx) = d.ctl.as_ref().filter(|_| id.strip_prefix(PREFIX) == Some(&*d.peer)) { let _ = tx.send(get::In::End("offline")); } } }
            PeerEv::Incoming(i) => if let Some(p) = st.peer.clone() { if i.media { p.refuse(&i.conn); } else { crate::rt().spawn(give::serve(self.arc(), p, i.conn, g)); } },
        }
        drop(st);
        self.link.notify_waiters();
    }
    /// Tem arquivo meu para alguém baixar: fica atendendo (sem internet, tenta de novo daqui a pouco).
    fn listen(&self) { let any = { let st = self.st(); st.shares.values().any(|s| s.uid == st.uid) }; if any { self.open(); } }
    fn again(&self, st: &mut St) {
        st.retry += 1;
        let (n, wait, me) = (st.retry, Duration::from_millis((2000u64 << st.fails.min(4)).min(30_000)), self.arc());
        st.fails += 1;
        crate::rt().spawn(async move { tokio::time::sleep(wait).await; let go = { let st = me.st(); st.retry == n && st.link == Link::No }; if go { me.listen(); } });
    }

    // ---------------- mandar ----------------
    /// Confere o arquivo, guarda onde ele está neste PC e devolve o anexo que vai na mensagem.
    pub async fn prepare(&self, t: &Chat, path: PathBuf, name: &str, on: impl Fn(f32) + Send + 'static) -> Result<Att, String> {
        let (uid, me) = { let st = self.st(); if !st.ready { return Err("Ainda estou ligando. Tente de novo em alguns segundos.".into()); } (st.uid.clone(), st.me.0.clone()) };
        let p = path.clone();
        let look = move || -> Result<(u64, f64, String), &'static str> {
            let m = std::fs::metadata(&p).map_err(|_| "gone")?;
            if !m.is_file() { return Err("folder"); }
            let (size, mtime) = (m.len(), disk::mtime(&m));
            if size > MAX { return Err("size"); }
            let sha = hash_file(&p, &mut |at| on(at as f32 / size.max(1) as f32)).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "gone" } else { "read" })?;
            if !same(&p, size, mtime) { return Err("changed"); }
            Ok((size, mtime, sha))
        };
        let (size, mtime, sha) = block(look).await.unwrap_or(Err("read")).map_err(|e| format!("“{name}”: {}", match e {
            "gone" => "não achei o arquivo no PC. Ele foi movido ou apagado?",
            "folder" => "pasta não dá para mandar. Compacte em .zip e mande o .zip.",
            "size" => "o máximo é 1 GB.",
            "changed" => "ele mudou enquanto eu lia. Espere terminar de salvar e mande de novo.",
            _ => "o Windows não deixou ler.",
        }))?;
        let fid = self.db.announce(t).await.map_err(|e| crate::app::group_err(&e, &format!("Não consegui mandar “{name}”")))?;
        let short = short_name(name);
        {
            let mut st = self.st();
            if st.uid != uid { return Err("Você saiu da conta.".into()); }
            st.shares.insert(fid.clone(), Share { uid, t: chat_json(t), name: short.clone(), path, size, mtime, sha: sha.clone(), at: now_ms(), got: Default::default(), ok: true });
            self.save(&mut st);
        }
        self.listen();
        // A mensagem só sai com este PC já atendendo (ou depois de 8 s): quem clicar na hora não dá de cara com a porta.
        let _ = tokio::time::timeout(Duration::from_secs(8), self.peer()).await;
        Ok(Att { kind: AttKind::Direct { peer: me, sha }, name: short, size, mime: String::new(), fid, chunks: 1 })
    }
    /// Apagou a mensagem (ou ela não saiu): para de oferecer o arquivo. O arquivo em si não é tocado.
    pub fn unshare(&self, fid: &str) {
        let mut st = self.st();
        if st.shares.remove(fid).is_none() { return; }
        for (f, tx) in st.sessions.values() { if f == fid { let _ = tx.send(give::In::End); } }
        self.save(&mut st);
    }

    // ---------------- baixar ----------------
    /// Clicou em "Baixar" ou "Tentar de novo". `quiet` = pasta dos testes, sem a janela de salvar.
    pub fn get(&self, a: &Att, from: &str, author: &str, owner: isize, quiet: Option<PathBuf>) {
        let AttKind::Direct { peer, sha } = &a.kind else { return };
        let mut st = self.st();
        if !st.ready { return; }
        match st.downs.get(&a.fid).filter(|d| d.uid == st.uid) {
            Some(d) if d.state == State::Error && !FINAL.contains(&d.why) => { let s = d.serial; drop(st); return self.arc().spawn_run(a.fid.clone(), s); }   // continua de onde parou
            Some(d) if d.state != State::Error => return,
            _ => {}
        }
        if !st.saving.insert(a.fid.clone()) { return; }   // a janela "Salvar como" deste arquivo já está aberta
        let (me, uid, g) = (self.arc(), st.uid.clone(), st.r#gen);
        let (a, from, author, peer, sha) = (a.clone(), from.to_string(), author.to_string(), peer.clone(), sha.clone());
        std::thread::spawn(move || {
            let to = match quiet { Some(d) => Some(os::unique_path(&d, &a.name)), None => os::save_as(owner, &a.name) };
            let made = to.map(|path| {
                if let Some(free) = path.parent().and_then(os::free_space).filter(|f| *f < a.size + 64 * SEG) { return Err(format!("Não cabe nesse disco: o arquivo tem {} e só há {} livres.", size_label(a.size), size_label(free))); }
                me.drop_down(&a.fid);   // sobra de uma tentativa anterior do mesmo arquivo
                let part = new_part(&path).map_err(|e| format!("Não consegui salvar nessa pasta ({e}). Escolha outra."))?;
                Ok(Down::new(uid, a.name.clone(), a.size, sha, peer, from, author, path, part))
            });
            let mut st = me.st();
            st.saving.remove(&a.fid);
            match made {
                None => {}
                Some(Err(e)) => { drop(st); me.toast(e, true, 7000, None); }
                Some(Ok(d)) => {
                    if st.r#gen != g { let _ = std::fs::remove_file(&d.part); return; }
                    let s = d.serial;
                    st.downs.insert(a.fid.clone(), d);
                    me.save(&mut st);
                    drop(st);
                    me.spawn_run(a.fid, s);
                }
            }
        });
    }
    pub fn cancel(&self, fid: &str) { let (me, f) = (self.arc(), fid.to_string()); std::thread::spawn(move || { me.drop_down(&f); me.paint(); }); }
    /// Desiste (ou esquece) um download: apaga só o pedaço incompleto, nunca um arquivo pronto.
    fn drop_down(&self, fid: &str) {
        let mut st = self.st();
        let Some(d) = st.downs.remove(fid) else { return };
        if let Some(tx) = &d.ctl { let _ = tx.send(get::In::End("stop")); }
        d.wake.notify_one();
        self.save(&mut st);
        self.moving(&mut st);
        drop(st);
        if d.done || !part_ok(&d.part) { return; }
        for _ in 0..20 { match std::fs::remove_file(&d.part) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(100)), _ => break } }   // uma gravação pode estar terminando
    }
    fn spawn_run(self: Arc<Self>, fid: String, s: u64) {
        {
            let mut st = self.st();
            let Some(d) = st.downs.get_mut(&fid).filter(|d| d.serial == s) else { return };
            if std::mem::replace(&mut d.running, true) { d.wake.notify_one(); return; }
        }
        crate::rt().spawn(get::run(self, fid, s));
    }

    // ---------------- para as telas ----------------
    /// Estou transmitindo ou assistindo: o que eu baixo fica bem mais tímido.
    pub fn busy(&self, on: bool) { self.busy.store(on, Relaxed); }
    fn limit_down(&self) -> bool { self.busy.load(Relaxed) }
    /// De quem espero, para acordar o download quando a pessoa abrir o app.
    pub fn waiting(&self) -> Vec<String> { let st = self.st(); let mut l: Vec<String> = st.downs.values().filter(|d| d.uid == st.uid && d.state == State::Waiting && d.why == "offline").map(|d| d.from.clone()).collect(); l.sort(); l.dedup(); l }
    pub fn seen(&self, uid: &str, on: bool) {
        let mut st = self.st();
        if !on { st.online.remove(uid); return; }
        if !st.online.insert(uid.into()) { return; }
        for d in st.downs.values() { if d.from == uid && d.why == "offline" { d.wake.notify_one(); } }
    }
    /// Texto da pergunta antes de fechar no meio de uma transferência (`None` = pode fechar).
    pub fn ask_stop(&self) -> Option<String> {
        let st = self.st();
        const REST: &str = "Se parar agora, continua de onde parou";
        if let Some(u) = st.ups.values().next() {
            let mut l: Vec<String> = st.ups.values().map(|u| u.name.clone()).collect();
            l.sort(); l.dedup();
            let file = st.shares.get(&u.fid).map_or("", |s| &s.name);
            return Some(format!("{} {} baixando “{file}” do seu PC. {REST} quando você abrir o ScreenPLAY de novo.", names(&l), if l.len() > 1 { "estão" } else { "está" }));
        }
        let d = st.downs.values().find(|d| d.uid == st.uid && d.state.moving())?;
        Some(format!("“{}” ainda está baixando. {REST} na próxima vez.", d.name))
    }
    /// O app vai fechar.
    pub fn close(&self) { self.stop(); }
    #[cfg(feature = "teste")]
    pub fn numbers(&self) -> Value {
        let st = self.st();
        serde_json::json!({
            "eu": st.me.0, "ligado": st.link == Link::Open, "ofereco": st.shares.iter().map(|(f, s)| serde_json::json!({ "fid": f, "nome": s.name, "ok": s.ok, "baixaram": s.got.len() })).collect::<Vec<_>>(),
            "mandando": st.ups.values().map(|u| serde_json::json!({ "nome": u.name, "feito": u.done, "vel": u.speed })).collect::<Vec<_>>(), "ligacoes": st.sessions.len(),
            "baixando": st.downs.iter().map(|(f, d)| serde_json::json!({ "fid": f, "nome": d.name, "estado": format!("{:?}", d.state), "porque": d.why, "tem": d.got, "chegou": d.live, "de": d.size, "vel": d.speed, "caminho": d.path.to_string_lossy() })).collect::<Vec<_>>(),
            "ceder": give::pace(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State { Waiting, Connecting, Running, Checking, Done, Error }
impl State { fn moving(self) -> bool { matches!(self, State::Running | State::Checking) } }
const FINAL: [&str; 3] = ["gone", "changed", "denied"];   // tentar de novo sozinho não adianta

fn chat_json(t: &Chat) -> Value { match t { Chat::Channel { gid, cid } => serde_json::json!({ "gid": gid, "cid": cid }), Chat::Dm(d) => serde_json::json!({ "did": d }) } }
/// Só quem é da conversa baixa.
async fn may_get(db: &Db, t: &Value, uid: &str) -> bool {
    match (t["did"].as_str(), t["gid"].as_str()) { (Some(d), _) => d.split('_').any(|u| u == uid), (_, Some(g)) => db.is_member(g, uid).await, _ => false }
}
use crate::app::chat::size_label;
fn names(l: &[String]) -> String { match l { [] => String::new(), [a] => a.clone(), [h @ .., z] => format!("{} e {z}", h.join(", ")) } }

/// A internet dividida entre várias ligações: quanto esperar antes de mais `bytes`.
#[derive(Default)]
struct Gate { until: Option<Instant> }
impl Gate {
    fn delay(&mut self, max: f64, bytes: u64) -> Duration {
        let now = Instant::now();
        if max <= 0.0 { self.until = None; return Duration::ZERO; }
        let t = self.until.map_or(now, |u| u.max(now)) + Duration::from_secs_f64(bytes as f64 / max);
        self.until = Some(t);
        t - now
    }
}
static DOWN: Mutex<Gate> = Mutex::new(Gate { until: None });
/// Estou mandando imagem para alguém agora?
fn streaming() -> bool { !rtc::flows().is_empty() }
