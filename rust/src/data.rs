//! Contas, grupos, conversas, privadas, menções, perfis e status: as mesmas operações de src/auth-entry.js.
//! As regras do Firestore conferem cada campo, então o que é gravado precisa ser idêntico ao da versão em Electron.
use crate::{fb::{Error, Res, auth::Auth, fail, jwt, store::*, value::{Doc, Map, V}}, map, util};
use std::{collections::{BTreeMap, HashMap}, sync::{Arc, Mutex}};

pub const REACTS: [&str; 8] = ["👍", "❤️", "😂", "😮", "😢", "🔥", "🎉", "👀"];
pub const FX: [&str; 7] = ["", "fire", "bolt", "water", "ice", "neon", "rainbow"];
pub const PAGE: u32 = 50;   // mensagens por vez
const CHUNK: usize = 540_000;   // bytes por pedaço de anexo (múltiplo de 3: o base64 emenda certinho)
pub const FILE_MAX: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Me { pub uid: String, pub email: String, pub nick: String, pub key: String }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Group { pub id: String, pub name: String, pub photo: String, pub owner: String, pub invite: String, pub uids: Vec<String>, /** uid -> nome */ pub names: BTreeMap<String, String>, pub created: i64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Channel { pub id: String, pub name: String, pub text: bool, pub pos: f64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Person { pub uid: String, pub name: String, pub live: bool }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RoomInfo { pub people: Vec<Person>, pub at: i64 }
#[derive(Clone, Debug, PartialEq)]
pub enum AttKind { Image { w: u32, h: u32, thumb: String }, File, /** vai direto do PC de quem mandou */ Direct { peer: String, sha: String } }
#[derive(Clone, Debug, PartialEq)]
pub struct Att { pub kind: AttKind, pub name: String, pub size: u64, pub mime: String, pub fid: String, pub chunks: u32 }
#[derive(Clone, Debug, PartialEq)]
pub struct Msg { pub id: String, pub uid: String, pub name: String, pub text: String, pub at: i64, pub att: Option<Att>, /** emoji -> quem */ pub reacts: Vec<(String, Vec<String>)>, pub pending: bool, /** onde continuar, para buscar as mais velhas */ pub doc: Option<Arc<Doc>> }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dm { pub id: String, pub uids: Vec<String>, pub names: BTreeMap<String, String>, pub at: i64, pub read: BTreeMap<String, i64>, pub last: Option<Last> }
#[derive(Clone, Debug, PartialEq)]
pub struct Last { pub uid: String, pub text: String, pub at: i64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Ping { pub id: String, pub from: String, pub name: String, pub gid: String, pub cid: String, pub ch: String, pub text: String, pub at: i64 }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Profile { pub photo: String, pub fx: String }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Presence { pub on: bool, pub at: i64, pub st: String }

/// Onde uma conversa mora: canal de texto de um grupo ou mensagem privada.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Chat { Channel { gid: String, cid: String }, Dm(String) }
impl Chat {
    fn base(&self) -> String { match self { Chat::Channel { gid, cid } => format!("groups/{gid}/channels/{cid}"), Chat::Dm(d) => format!("dms/{d}") } }
    fn msg(&self, id: &str) -> String { format!("{}/messages/{id}", self.base()) }
    fn files(&self) -> String { match self { Chat::Channel { gid, .. } => format!("groups/{gid}/files"), Chat::Dm(d) => format!("dms/{d}/files") } }
}

/// Corta como o JavaScript (conta em UTF-16), sem partir uma letra no meio.
pub fn cut(s: &str, max: usize) -> String { let mut n = 0; s.chars().take_while(|c| { n += c.len_utf16(); n <= max }).collect() }
pub fn one_line(s: &str, max: usize) -> String { cut(s.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), max).trim_end().into() }
/// Nick: 3 a 20 letras (com acento), números, espaço, _ - . — devolve como aparece e como é reservado.
pub fn check_nick(raw: &str) -> Res<(String, String)> {
    let d = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let letter = |c: char| c.is_ascii_alphanumeric() || ('À'..='ÿ').contains(&c) && c != '×' && c != '÷';
    if !(3..=20).contains(&d.chars().count()) || !d.chars().all(|c| letter(c) || " _.-".contains(c)) || !d.chars().any(letter) { return fail("nick/invalid"); }
    let key = d.to_lowercase();
    Ok((d, key))
}
fn invite_code() -> String { util::code(8) }
fn photo_ok(p: &str, max: usize, gif: bool) -> bool {
    p.len() <= max && p.strip_prefix("data:image/").and_then(|r| r.split_once(";base64,")).is_some_and(|(k, d)| (["webp", "jpeg", "png"].contains(&k) || gif && k == "gif") && !d.is_empty() && d.bytes().all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c)))
}
fn clean_photo(v: &V) -> String { let p = v.str(); if photo_ok(p, 150_000, false) { p.into() } else { String::new() } }
fn names(v: &V, inner: Option<&str>) -> BTreeMap<String, String> { v.map().map(|m| m.iter().map(|(k, x)| (k.clone(), inner.map_or(x, |i| x.get(i)).str().to_string())).collect()).unwrap_or_default() }
fn strs(v: &V) -> Vec<String> { v.list().iter().map(|x| x.str().to_string()).collect() }

impl Group {
    fn read(d: &Doc) -> Group {
        let v = &d.data;
        Group { id: d.id().into(), name: v.get("name").str().into(), photo: clean_photo(v.get("photo")), owner: v.get("ownerUid").str().into(), invite: v.get("invite").str().into(), uids: strs(v.get("memberUids")), names: names(v.get("members"), Some("name")), created: v.get("createdAt").ms() }
    }
}
impl Channel { fn read(d: &Doc) -> Channel { Channel { id: d.id().into(), name: d.data.get("name").str().into(), text: d.data.get("type").str() == "text", pos: d.data.get("pos").num() } } }
impl Att {
    fn read(v: &V) -> Option<Att> {
        let (fid, chunks) = (v.get("fid").str(), v.get("chunks").int());
        if fid.is_empty() || !(1..=16).contains(&chunks) { return None; }
        let name = match v.get("name").str() { "" => "arquivo".into(), n => cut(n, 120) };
        let mut a = Att { kind: AttKind::File, name, size: v.get("size").int().max(0) as u64, mime: cut(v.get("mime").str(), 100), fid: fid.into(), chunks: chunks as u32 };
        match v.get("kind").str() {
            "image" if photo_ok(v.get("thumb").str(), 200_000, true) => a.kind = AttKind::Image { w: v.get("w").int().max(0) as u32, h: v.get("h").int().max(0) as u32, thumb: v.get("thumb").str().into() },
            "file" => if let Some((size, peer, sha)) = direct(&a.mime) { a.size = size; a.kind = AttKind::Direct { peer, sha }; a.mime = String::new(); a.chunks = 1; },
            _ => return None,
        }
        Some(a)
    }
    fn write(&self) -> Map {   // as regras recusam nome com mais de 120 letras, tipo com mais de 100 e tamanho acima de 8 MB
        let (size, mime) = match &self.kind { AttKind::Direct { peer, sha } => (FILE_MAX as u64, format!("sp-direto;{};{peer};{sha}", base36(self.size))), _ => (self.size, cut(&self.mime, 100)) };
        let mut m = map! { "kind" => "file", "name" => short_name(&self.name), "size" => size as i64, "mime" => mime, "fid" => self.fid.clone(), "chunks" => self.chunks as i64 };
        if let AttKind::Image { w, h, thumb } = &self.kind { m.extend(map! { "kind" => "image", "w" => *w as i64, "h" => *h as i64, "thumb" => thumb.clone() }); }
        m
    }
}
/// O nome cabe em 120 letras sem perder o final (.zip, .mp4…).
pub fn short_name(raw: &str) -> String {
    let (n, len) = (raw.trim(), |s: &str| s.encode_utf16().count());
    if n.is_empty() { return "arquivo".into(); }
    if len(n) <= 120 { return n.into(); }
    let ext = n.rfind('.').map(|i| &n[i..]).filter(|e| (2..=11).contains(&len(e)) && !e.contains(char::is_whitespace)).unwrap_or("");
    cut(n, 120 - len(ext)) + ext
}
fn base36(mut n: u64) -> String { let mut o = vec![]; loop { o.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]); n /= 36; if n == 0 { break; } } o.reverse(); String::from_utf8(o).unwrap() }
/// Etiqueta de arquivo grande: sp-direto;<tamanho em base 36>;<PC>;<sha256>
fn direct(mime: &str) -> Option<(u64, String, String)> {
    let p: Vec<&str> = mime.strip_prefix("sp-direto;")?.split(';').collect();
    let [size, peer, sha] = p[..] else { return None };
    let ok = peer.len() == 16 && sha.len() == 43 && peer.bytes().all(|c| c.is_ascii_alphanumeric()) && sha.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c)) && size.len() <= 8 && size.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase());
    let n = u64::from_str_radix(size, 36).ok()?;
    (ok && n > 0).then(|| (n, peer.into(), sha.into()))
}
const NOTE: [&str; 2] = ["📦 Arquivo de ", ": para baixar, feche e abra o ScreenPLAY (ele se atualiza sozinho)."];
/// Recado que só as versões antigas (sem arquivo grande) mostram junto do anexo.
fn add_note(text: &str, size: u64) -> String {
    let label = if size < 1 << 30 { format!("{} MB", (size + (1 << 19)) >> 20) } else { let t = (size * 10 + (1 << 29)) >> 30; format!("{},{} GB", t / 10, t % 10) };
    let (note, len) = (format!("{}{label}{}", NOTE[0], NOTE[1]), |s: &str| s.encode_utf16().count());
    if text.is_empty() { note } else if len(text) + len(&note) < 2000 { format!("{text}\n{note}") } else { text.into() }   // legenda enorme: não corta, fica sem o recado
}
fn drop_note(t: &str) -> String {
    let find = || {
        let r = t.strip_suffix(NOTE[1])?;
        let i = r.rfind(NOTE[0])?;
        let n = r[i + NOTE[0].len()..].strip_suffix(" MB").or(r.strip_suffix(" GB").map(|x| &x[i + NOTE[0].len()..]))?;
        let head = &t[..i];
        (!n.is_empty() && n.bytes().all(|c| c.is_ascii_digit() || c == b',') && (head.is_empty() || head.ends_with('\n'))).then(|| head.strip_suffix('\n').unwrap_or(head))
    };
    find().unwrap_or(t).into()
}
impl Msg {
    fn read(d: &Arc<Doc>) -> Msg {
        let v = &d.data;
        let att = Att::read(v.get("att"));
        let text = v.get("text").str();
        let mut reacts: Vec<(String, Vec<String>)> = REACTS.iter().map(|e| (e.to_string(), vec![])).collect();
        if let Some(m) = v.get("r").map() { for (uid, l) in m { for e in l.list() { if let Some(x) = reacts.iter_mut().find(|x| x.0 == e.str()) { x.1.push(uid.clone()); } } } }
        reacts.retain(|x| !x.1.is_empty());
        Msg {
            id: d.id().into(), uid: v.get("uid").str().into(), name: v.get("name").str().into(), at: match v.get("at").ms() { 0 => util::now_ms(), t => t },
            text: if att.as_ref().is_some_and(|a| matches!(a.kind, AttKind::Direct { .. })) { drop_note(text) } else { text.into() }, att, reacts, pending: false, doc: Some(d.clone()),
        }
    }
}
impl Dm {
    fn read(d: &Doc) -> Dm {
        let v = &d.data;
        let l = v.get("last");
        Dm {
            id: d.id().into(), uids: strs(v.get("uids")), names: names(v.get("names"), None), at: v.get("at").ms(),
            read: v.get("read").map().map(|m| m.iter().map(|(k, x)| (k.clone(), x.ms())).collect()).unwrap_or_default(),
            last: l.map().map(|_| Last { uid: l.get("uid").str().into(), text: l.get("text").str().into(), at: l.get("at").ms() }),
        }
    }
}
pub fn dm_id(a: &str, b: &str) -> String { if a < b { format!("{a}_{b}") } else { format!("{b}_{a}") } }

pub struct Db { pub auth: Arc<Auth>, pub store: Arc<Store>, me: Mutex<Option<Me>> }
type On<T> = Box<dyn Fn(Res<T>) + Send + Sync>;
impl Db {
    pub fn new(auth: Arc<Auth>, state: OnState) -> Arc<Db> { Arc::new(Db { store: Store::new(auth.clone(), state), auth, me: Mutex::new(None) }) }
    /// A conta deixou de valer (apagada, desativada ou senha trocada): já parou de ouvir tudo; `f` leva o app para a tela de entrar.
    pub fn on_lost(self: &Arc<Self>, f: Arc<dyn Fn() + Send + Sync>) {
        let db = Arc::downgrade(self);
        self.auth.on_lost(Arc::new(move || { if let Some(d) = db.upgrade() { d.store.clear(); *d.me.lock().unwrap() = None; } f(); }));
    }
    fn who(&self) -> Res<Me> { match &*self.me.lock().unwrap() { Some(m) if !m.nick.is_empty() => Ok(m.clone()), _ => fail("auth/no-user") } }
    pub fn me(&self) -> Option<Me> { self.me.lock().unwrap().clone() }

    // ---------------- conta ----------------
    /// Quem está logado (com o nick que está no banco). Sem internet, usa o nome guardado na conta.
    pub async fn load(&self) -> Option<Me> {
        let l = self.auth.who()?;
        let mut m = Me { uid: l.uid.clone(), email: l.email, ..Default::default() };
        let path = format!("users/{}", l.uid);
        let r = tokio::time::timeout(std::time::Duration::from_secs(8), self.store.get(&path)).await.unwrap_or(fail("unavailable"));   // sem internet não segura o app
        match r {
            Ok(Some(d)) => { m.nick = d.data.get("name").str().into(); m.key = d.data.get("nameLower").str().into(); }
            Ok(None) => {}
            Err(_) => { self.auth.uid()?; m.key = l.name.to_lowercase(); m.nick = l.name; }
        }
        *self.me.lock().unwrap() = Some(m.clone());
        Some(m)
    }
    pub async fn sign_in(&self, email: &str, pass: &str) -> Res<Me> { self.auth.sign_in(email, pass).await?; self.load().await.ok_or(Error::new("auth/no-user", "")) }
    async fn claim(&self, uid: &str, (nick, key): &(String, String), old: &str) -> Res<()> {
        self.store.change(&format!("usernames/{key}"), |d| {
            if d.is_some_and(|d| d.data.get("uid").str() != uid) { return fail("nick/taken"); }
            let mut w = vec![];
            if d.is_none() { w.push(Write::set(&format!("usernames/{key}"), map! { "uid" => uid, "name" => nick.clone() })); }
            w.push(Write::set(&format!("users/{uid}"), map! { "name" => nick.clone(), "nameLower" => key.clone() }));
            if !old.is_empty() && old != key { w.push(Write::delete(&format!("usernames/{old}"))); }
            Ok(w)
        }).await?;
        self.auth.rename(nick).await
    }
    /// O nick está livre (ou já é meu)? Funciona antes de entrar na conta.
    pub async fn nick_free(&self, nick: &str) -> Res<bool> {
        let (_, key) = check_nick(nick)?;
        let owner = self.store.get(&format!("usernames/{key}")).await?.map(|d| d.data.get("uid").str().to_string());
        Ok(owner.is_none() || owner == self.auth.uid())
    }
    pub async fn sign_up(&self, nick: &str, email: &str, pass: &str) -> Res<Me> {
        if !self.nick_free(nick).await? { return fail("nick/taken"); }
        let nick = check_nick(nick)?;
        self.auth.sign_up(email, pass).await?;
        let uid = self.auth.uid().unwrap_or_default();
        if let Err(e) = self.claim(&uid, &nick, "").await { let _ = self.auth.delete().await; self.auth.sign_out(); return Err(e); }   // não deixa conta sem nick para trás
        self.load().await.ok_or(Error::new("auth/no-user", ""))
    }
    pub async fn set_nick(&self, nick: &str) -> Res<Me> {
        let nick = check_nick(nick)?;
        let me = self.me().ok_or(Error::new("auth/no-user", ""))?;
        self.claim(&me.uid, &nick, &me.key).await?;
        self.load().await.ok_or(Error::new("auth/no-user", ""))
    }
    pub fn sign_out(&self) { self.store.clear(); self.auth.sign_out(); *self.me.lock().unwrap() = None; }

    // ---------------- ouvir ao vivo ----------------
    fn all<T: Send + 'static>(&self, q: Query, read: fn(&Arc<Doc>) -> T, on: On<Vec<T>>) -> Sub { self.store.listen(What::Query(q), Arc::new(move |r| on(r.map(|l| l.iter().map(read).collect())))) }
    fn one<T: 'static>(&self, path: String, read: fn(Option<&Doc>) -> T, on: On<T>) -> Sub { self.store.listen(What::Doc(path), Arc::new(move |r| on(r.map(|l| read(l.first().map(|d| &**d)))))) }
    pub fn watch_groups(&self, on: On<Vec<Group>>) -> Sub { let uid = self.auth.uid().unwrap_or_default(); self.all(Query::new("", "groups").contains("memberUids", uid.into()), |d| Group::read(d), on) }
    pub fn watch_channels(&self, gid: &str, on: On<Vec<Channel>>) -> Sub { self.all(Query::new(&format!("groups/{gid}"), "channels").by("pos", false), |d| Channel::read(d), on) }
    pub fn watch_rooms(&self, gid: &str, on: On<HashMap<String, RoomInfo>>) -> Sub {
        self.store.listen(What::Query(Query::new(&format!("groups/{gid}"), "rooms")), Arc::new(move |r| on(r.map(|l| l.iter().map(|d| {
            let people = d.data.get("people").list().iter().map(|p| Person { uid: p.get("uid").str().into(), name: p.get("name").str().into(), live: p.get("live").bool() }).filter(|p| !p.name.is_empty()).take(30).collect();
            (d.id().to_string(), RoomInfo { people, at: d.data.get("at").ms() })
        }).collect()))))
    }
    /// As 50 mais novas, da mais velha para a mais nova.
    pub fn watch_chat(&self, t: &Chat, on: On<Vec<Msg>>) -> Sub { self.store.listen(What::Query(Self::recent(t)), Arc::new(move |r| on(r.map(|l| l.iter().rev().map(Msg::read).collect())))) }
    fn recent(t: &Chat) -> Query { Query::new(&t.base(), "messages").by("at", true).limit(PAGE) }
    pub fn watch_dms(&self, on: On<Vec<Dm>>) -> Sub { let uid = self.auth.uid().unwrap_or_default(); self.all(Query::new("", "dms").contains("uids", uid.into()), |d| Dm::read(d), on) }
    pub fn watch_pings(&self, on: On<Vec<Ping>>) -> Sub {
        let uid = self.auth.uid().unwrap_or_default();
        self.all(Query::new(&format!("pings/{uid}"), "items").by("at", true).limit(30), |d| {
            let g = |k: &str| d.data.get(k).str().to_string();
            Ping { id: d.id().into(), from: g("from"), name: g("name"), gid: g("gid"), cid: g("cid"), ch: g("ch"), text: g("text"), at: d.data.get("at").ms() }
        }, on)
    }
    pub fn watch_profile(&self, uid: &str, on: On<Profile>) -> Sub {
        self.one(format!("profiles/{uid}"), |d| d.map(|d| { let fx = d.data.get("fx").str(); Profile { photo: clean_photo(d.data.get("photo")), fx: if FX.contains(&fx) { fx.into() } else { String::new() } } }).unwrap_or_default(), on)
    }
    pub fn watch_presence(&self, uid: &str, on: On<Presence>) -> Sub {
        self.one(format!("presence/{uid}"), |d| d.map(|d| { let st = d.data.get("st").str(); Presence { on: d.data.get("on").bool(), at: d.data.get("at").ms(), st: if ["idle", "dnd"].contains(&st) { st.into() } else { String::new() } } }).unwrap_or_default(), on)
    }

    // ---------------- grupos ----------------
    pub async fn create_group(&self, raw: &str) -> Res<String> {
        let me = self.who()?;
        let name = named(raw, 40, "group/name")?;
        for t in 0.. {
            let (gid, code) = (new_id(), invite_code());
            let ch = |n: &str, k: &str, pos: i64| Write::set(&format!("groups/{gid}/channels/{}", new_id()), map! { "name" => n, "type" => k, "pos" => pos });
            let r = self.store.commit(&[
                Write::set(&format!("invites/{code}"), map! { "gid" => gid.clone() }),
                Write::set(&format!("groups/{gid}"), map! { "name" => name.clone(), "ownerUid" => me.uid.clone(), "invite" => code, "memberUids" => vec![V::from(me.uid.clone())], "members" => map! { &me.uid => map! { "name" => me.nick.clone(), "via" => "" } } }).now(&["createdAt"]),
                ch("geral", "text", 1), ch("Transmissão", "stream", 2),
            ]).await;
            match r { Ok(()) => return Ok(gid), Err(e) if e.is("permission-denied") && t < 2 => {} Err(e) => return Err(e) }   // código de convite repetido (raríssimo)
        }
        unreachable!()
    }
    /// Entra pelo código. Devolve (grupo, nome, já era membro).
    pub async fn join_group(&self, raw: &str) -> Res<(String, String, bool)> {
        let me = self.who()?;
        let code: String = raw.to_uppercase().chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect();
        if code.len() != 8 { return fail("invite/invalid"); }
        let Some(inv) = self.store.get(&format!("invites/{code}")).await? else { return fail("invite/not-found") };
        let gid = inv.data.get("gid").str().to_string();
        let path = format!("groups/{gid}");
        let name = |d: Option<Doc>| d.map(|d| d.data.get("name").str().to_string()).unwrap_or_default();
        if let Ok(Some(g)) = self.store.get(&path).await { return Ok((gid, name(Some(g)), true)); }   // só quem já é membro consegue ler
        self.store.commit(&[Write::update(&path).field(&["members", &me.uid], map! { "name" => me.nick, "via" => code }).union(&["memberUids"], vec![me.uid.clone().into()])]).await?;
        let g = self.store.get(&path).await.ok().flatten();
        Ok((gid, name(g), false))
    }
    pub async fn leave_group(&self, gid: &str) -> Res<()> {
        let me = self.who()?;
        self.store.commit(&[Write::update(&format!("groups/{gid}")).gone(&["members", &me.uid]).minus(&["memberUids"], vec![me.uid.clone().into()])]).await
    }
    pub async fn update_group(&self, gid: &str, name: Option<&str>, photo: Option<&str>) -> Res<()> {
        let mut w = Write::update(&format!("groups/{gid}"));
        if let Some(n) = name { w = w.field(&["name"], named(n, 40, "group/name")?); }
        if let Some(p) = photo { w = w.field(&["photo"], check_photo(p)?); }
        self.store.commit(&[w]).await
    }
    pub async fn new_invite(&self, gid: &str) -> Res<String> {
        let path = format!("groups/{gid}");
        let old = self.store.get(&path).await?.map(|d| d.data.get("invite").str().to_string()).unwrap_or_default();
        for t in 0.. {
            let code = invite_code();
            let mut w = vec![];
            if !old.is_empty() { w.push(Write::delete(&format!("invites/{old}"))); }
            w.push(Write::set(&format!("invites/{code}"), map! { "gid" => gid }));
            w.push(Write::update(&path).field(&["invite"], code.clone()));
            match self.store.commit(&w).await { Ok(()) => return Ok(code), Err(e) if e.is("permission-denied") && t < 2 => {} Err(e) => return Err(e) }
        }
        unreachable!()
    }
    pub async fn delete_group(&self, gid: &str) -> Res<()> {
        let path = format!("groups/{gid}");
        let Some(g) = self.store.get(&path).await? else { return Ok(()) };
        let chans = self.store.list(&Query::new(&path, "channels")).await?;
        for c in chans.iter().filter(|c| c.data.get("type").str() == "text") { self.clear_chat(&Chat::Channel { gid: gid.into(), cid: c.id().into() }).await?; }
        self.clear_files(&path).await?;
        let mut w: Vec<Write> = chans.iter().chain(&self.store.list(&Query::new(&path, "rooms")).await?).map(|d| Write::delete(&d.path)).collect();
        if let i @ 1.. = g.data.get("invite").str().len() { w.push(Write::delete(&format!("invites/{}", &g.data.get("invite").str()[..i]))); }
        w.push(Write::delete(&path));
        self.store.commit(&w).await
    }
    pub async fn sync_member_name(&self, gid: &str) -> Res<()> { let me = self.who()?; self.store.commit(&[Write::update(&format!("groups/{gid}")).field(&["members", &me.uid, "name"], me.nick)]).await }
    pub async fn is_member(&self, gid: &str, uid: &str) -> bool { matches!(self.store.get(&format!("groups/{gid}")).await, Ok(Some(d)) if d.data.get("memberUids").list().iter().any(|u| u.str() == uid)) }
    pub async fn create_channel(&self, gid: &str, raw: &str, text: bool) -> Res<String> {
        let id = new_id();
        self.store.commit(&[Write::set(&format!("groups/{gid}/channels/{id}"), map! { "name" => named(raw, 30, "channel/name")?, "type" => if text { "text" } else { "stream" }, "pos" => util::now_ms() })]).await?;
        Ok(id)
    }
    pub async fn rename_channel(&self, gid: &str, cid: &str, raw: &str) -> Res<()> { self.store.commit(&[Write::update(&format!("groups/{gid}/channels/{cid}")).field(&["name"], named(raw, 30, "channel/name")?)]).await }
    pub async fn delete_channel(&self, gid: &str, cid: &str) -> Res<()> {
        self.clear_chat(&Chat::Channel { gid: gid.into(), cid: cid.into() }).await?;
        self.store.commit(&[Write::delete(&format!("groups/{gid}/channels/{cid}")), Write::delete(&format!("groups/{gid}/rooms/{cid}"))]).await
    }
    pub async fn set_room(&self, gid: &str, cid: &str, people: &[Person]) -> Res<()> {
        let me = self.who()?;
        let l: Vec<V> = people.iter().take(30).map(|p| map! { "uid" => p.uid.clone(), "name" => p.name.clone(), "live" => p.live }.into()).collect();
        self.store.commit(&[Write::set(&format!("groups/{gid}/rooms/{cid}"), map! { "people" => l, "by" => me.uid }).now(&["at"])]).await
    }

    // ---------------- conversas ----------------
    pub async fn older(&self, t: &Chat, oldest: &Doc) -> Res<Vec<Msg>> {
        let l = self.store.list(&Self::recent(t).after(oldest)).await?;
        Ok(l.into_iter().rev().map(|d| Msg::read(&Arc::new(d))).collect())
    }
    /// Texto como vai para o banco (vazio = não manda nada).
    pub fn clean_text(raw: &str) -> String { cut(raw.replace("\r\n", "\n").trim(), 2000) }
    /// `id` = nome do documento (o app já mostrou a mensagem na tela com ele).
    pub async fn send(&self, t: &Chat, id: &str, raw: &str, att: Option<&Att>) -> Res<()> {
        let me = self.who()?;
        let text = Self::clean_text(raw);
        if text.is_empty() && att.is_none() { return Ok(()); }
        let shown = match att { Some(a) if matches!(a.kind, AttKind::Direct { .. }) => add_note(&text, a.size), _ => text.clone() };
        let mut d = map! { "uid" => me.uid.clone(), "name" => me.nick.clone(), "text" => shown };
        if let Some(a) = att { d.insert("att".into(), a.write().into()); }
        let new = Write::set(&t.msg(id), d).now(&["at"]);
        let mut w = vec![if let Chat::Dm(_) = t { new } else { new.when(Pre::Exists(false)) }];   // como o addDoc oficial
        if let Chat::Dm(did) = t {   // a conversa guarda a última mensagem (para a lista e o aviso de não lida)
            let preview = match att { _ if !text.is_empty() => text, Some(Att { kind: AttKind::Image { .. }, .. }) => "🖼️ Imagem".into(), Some(a) => format!("📎 {}", a.name), None => String::new() };
            w.push(Write::update(&format!("dms/{did}")).field(&["last"], map! { "uid" => me.uid.clone(), "text" => cut(&preview, 120) }).field(&["names", &me.uid], me.nick).now(&["at"]).now(&["last", "at"]).now(&["read", &me.uid]));
        }
        // Sem internet, insiste por meio minuto (a mensagem fica como "enviando"). Se caiu bem na hora de mandar, ela pode
        // ter chegado: olha se está lá antes de repetir ou de dizer que falhou.
        let (start, mut wait) = (std::time::Instant::now(), 1);
        loop {
            let e = match self.store.commit(&w).await { Ok(()) => return Ok(()), Err(e) => e };
            let lost = e.is("unavailable");
            if !lost && !e.is("already-exists") && !e.is("permission-denied") { return Err(e); }
            match self.store.get(&t.msg(id)).await { Ok(Some(d)) if d.data.get("uid").str() == me.uid => return Ok(()), Ok(_) if !lost => return Err(e), Err(x) if !x.is("unavailable") => return Err(e), _ => {} }
            if start.elapsed().as_secs() >= 30 { return Err(e); }
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            wait = (wait * 2).min(8);
        }
    }
    pub async fn react(&self, t: &Chat, mid: &str, emoji: &str, on: bool) -> Res<()> {
        let me = self.who()?;
        let (w, l) = (Write::update(&t.msg(mid)), vec![V::from(emoji)]);
        self.store.commit(&[if on { w.union(&["r", &me.uid], l) } else { w.minus(&["r", &me.uid], l) }]).await
    }
    fn drop_file(w: &mut Vec<Write>, files: &str, fid: &str, chunks: u32) { for i in 0..chunks { w.push(Write::delete(&format!("{files}/{fid}/chunks/{i}"))); } w.push(Write::delete(&format!("{files}/{fid}"))); }
    pub async fn remove(&self, t: &Chat, m: &Msg) -> Res<()> {
        let mut w = vec![Write::delete(&t.msg(&m.id))];
        if let Some(a) = &m.att { Self::drop_file(&mut w, &t.files(), &a.fid, a.chunks); }
        self.store.commit(&w).await
    }
    async fn clear_chat(&self, t: &Chat) -> Res<()> {
        for _ in 0..200 {
            let l = self.store.list(&Query::new(&t.base(), "messages").limit(25)).await?;
            if l.is_empty() { break; }
            let mut w = vec![];
            for d in &l { w.push(Write::delete(&d.path)); if let Some(a) = Att::read(d.data.get("att")) { Self::drop_file(&mut w, &t.files(), &a.fid, a.chunks); } }
            self.store.commit(&w).await?;
            if l.len() < 25 { break; }
        }
        Ok(())
    }
    async fn clear_files(&self, group: &str) -> Res<()> {
        for _ in 0..200 {
            let l = self.store.list(&Query::new(group, "files").limit(25)).await?;
            if l.is_empty() { break; }
            let mut w = vec![];
            for d in &l { Self::drop_file(&mut w, &format!("{group}/files"), d.id(), d.data.get("chunks").int().clamp(0, 16) as u32); }
            self.store.commit(&w).await?;
            if l.len() < 25 { break; }
        }
        Ok(())
    }
    /// Guarda um anexo no banco, em pedaços. Devolve (id, pedaços).
    pub async fn upload(&self, t: &Chat, data: &[u8], progress: impl Fn(f32)) -> Res<(String, u32)> {
        let me = self.who()?;
        let n = data.len().div_ceil(CHUNK).max(1);
        if n > 16 { return fail("file/too-big"); }
        let (fid, files) = (new_id(), t.files());
        self.store.commit(&[Write::set(&format!("{files}/{fid}"), map! { "uid" => me.uid, "chunks" => n as i64 })]).await?;
        for (i, c) in data.chunks(CHUNK).enumerate() {
            self.store.commit(&[Write::set(&format!("{files}/{fid}/chunks/{i}"), map! { "d" => jwt::to_b64(c) })]).await?;
            progress((i + 1) as f32 / n as f32);
        }
        if data.is_empty() { self.store.commit(&[Write::set(&format!("{files}/{fid}/chunks/0"), map! { "d" => "" })]).await?; }
        Ok((fid, n as u32))
    }
    /// Arquivo grande, que vai direto deste PC: guarda só a ficha (assim qualquer versão consegue apagar a mensagem depois).
    /// Devolve o `fid`; a mensagem sai com `Att { kind: AttKind::Direct { peer, sha }, size: <tamanho real>, mime: "", chunks: 1, .. }`.
    pub async fn announce(&self, t: &Chat) -> Res<String> {
        let (me, fid) = (self.who()?, new_id());
        self.store.commit(&[Write::set(&format!("{}/{fid}", t.files()), map! { "uid" => me.uid, "chunks" => 1i64 })]).await?;
        Ok(fid)
    }
    pub async fn download(&self, t: &Chat, a: &Att, progress: impl Fn(f32)) -> Res<Vec<u8>> {
        let mut out = vec![];
        for i in 0..a.chunks {
            let Some(d) = self.store.get(&format!("{}/{}/chunks/{i}", t.files(), a.fid)).await? else { return fail("file/missing") };
            out.extend(jwt::b64(d.data.get("d").str()).ok_or(Error::new("file/missing", ""))?);
            progress((i + 1) as f32 / a.chunks as f32);
        }
        Ok(out)
    }

    // ---------------- privadas ----------------
    pub async fn open_dm(&self, other: &str, via: &str) -> Res<String> {
        let me = self.who()?;
        if other.is_empty() || other == me.uid { return fail("dm/self"); }
        let did = dm_id(&me.uid, other);
        let path = format!("dms/{did}");
        let exists = async || matches!(self.store.get(&path).await, Ok(Some(_)));   // sem permissão = ainda não existe
        if exists().await { return Ok(did); }
        let Some(o) = self.store.get(&format!("users/{other}")).await? else { return fail("dm/no-user") };
        let mut uids = [me.uid.clone(), other.to_string()];
        uids.sort();
        let w = Write::set(&path, map! { "uids" => uids.map(V::from).to_vec(), "names" => map! { &me.uid => me.nick, other => o.data.get("name").str() }, "via" => via, "read" => Map::new() }).now(&["at"]);
        match self.store.commit(&[w]).await { Err(e) => if exists().await { Ok(did) } else { Err(e) }, Ok(()) => Ok(did) }   // a outra pessoa pode ter aberto no mesmo instante
    }
    pub async fn mark_read(&self, did: &str) -> Res<()> { let me = self.who()?; self.store.commit(&[Write::update(&format!("dms/{did}")).field(&["names", &me.uid], me.nick).now(&["read", &me.uid])]).await }

    // ---------------- menções ----------------
    pub async fn ping(&self, gid: &str, cid: &str, ch: &str, text: &str, uids: &[String]) -> Res<()> {
        let me = self.who()?;
        let mut to: Vec<&String> = vec![];
        for u in uids { if !u.is_empty() && *u != me.uid && !to.contains(&u) && to.len() < 10 { to.push(u); } }
        if to.is_empty() { return Ok(()); }
        let ch = match one_line(ch, 30) { s if s.is_empty() => "canal".into(), s => s };
        let w: Vec<Write> = to.iter().map(|u| Write::set(&format!("pings/{u}/items/{}", new_id()), map! { "from" => me.uid.clone(), "name" => me.nick.clone(), "gid" => gid, "cid" => cid, "ch" => ch.clone(), "text" => one_line(text, 200) }).now(&["at"])).collect();
        self.store.commit(&w).await
    }
    pub async fn clear_pings(&self, ids: &[String]) -> Res<()> { let me = self.who()?; if ids.is_empty() { return Ok(()); } self.store.commit(&ids.iter().take(400).map(|i| Write::delete(&format!("pings/{}/items/{i}", me.uid))).collect::<Vec<_>>()).await }

    // ---------------- perfil e status ----------------
    pub async fn save_profile(&self, photo: Option<&str>, fx: Option<&str>) -> Res<()> {
        let me = self.who()?;
        let mut m = Map::new();
        if let Some(p) = photo { m.insert("photo".into(), check_photo(p)?.into()); }
        if let Some(f) = fx { if !FX.contains(&f) { return fail("fx/invalid"); } m.insert("fx".into(), f.into()); }
        self.store.commit(&[Write::merge(&format!("profiles/{}", me.uid), m)]).await
    }
    pub async fn set_presence(&self, on: bool, st: &str) -> Res<()> {
        let me = self.who()?;
        let mut m = map! { "on" => on };
        if ["idle", "dnd"].contains(&st) { m.insert("st".into(), st.into()); }
        self.store.commit(&[Write::set(&format!("presence/{}", me.uid), m).now(&["at"])]).await
    }
}
fn named(raw: &str, max: usize, err: &str) -> Res<String> { match one_line(raw, max) { n if n.is_empty() => fail(err), n => Ok(n) } }
fn check_photo(p: &str) -> Res<String> { if p.is_empty() || photo_ok(p, 150_000, false) { Ok(p.into()) } else { fail("photo/invalid") } }
