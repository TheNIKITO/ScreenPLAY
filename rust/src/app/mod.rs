//! O app: os dados que chegam, o que está aberto e quem desenha cada parte.
pub mod card;
pub mod chat;
#[cfg(feature = "teste")]
pub mod demo;
pub mod dialogs;
pub mod kit;
pub mod login;
pub mod picker;
pub mod pops;
pub mod prefs;
pub mod settings;
pub mod shell;
pub mod stage;
use crate::{
    big::{Big, Note},
    data::{Channel, Db, Dm, Group, Me, Person, Ping, Presence, Profile, RoomInfo},
    discord::{Discord, Doing},
    fb::{Error, Res, store::Sub},
    os,
    room::{Ev, Room, Share, Snap, Tone},
    sfx::{self, Sfx},
    ui::*,
    util::now_ms,
};
use std::{collections::{HashMap, HashSet, VecDeque}, future::Future, path::PathBuf, sync::{Arc, Mutex, atomic::Ordering::Relaxed}, time::{Duration, Instant}};

/// Serviço para a thread da janela, com o app inteiro na mão.
pub type Job = Box<dyn FnOnce(&mut Sp, &mut Ui) + Send>;
/// Caminho de qualquer thread até a janela.
#[derive(Clone)]
pub struct Bus { q: Arc<Mutex<VecDeque<Job>>>, waker: Waker }
impl Bus { pub fn send(&self, f: impl FnOnce(&mut Sp, &mut Ui) + Send + 'static) { self.q.lock().unwrap().push_back(Box::new(f)); self.waker.wake(); } }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View { #[default] Welcome, /** grupo sem canal de texto (ou carregando) */ NoChan, Chat, Room }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gate { Loading, Login, Signup, Nick, In }
/// Status de uma pessoa, como no Discord.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum St { Online, Idle, Dnd, Invisible, #[default] Offline }
impl St {
    pub fn key(self) -> &'static str { match self { St::Online => "online", St::Idle => "idle", St::Dnd => "dnd", St::Invisible => "invisible", St::Offline => "offline" } }
    pub fn label(self) -> &'static str { match self { St::Online => "Disponível", St::Idle => "Ausente", St::Dnd => "Não perturbar", St::Invisible => "Invisível", St::Offline => "Offline" } }
    pub fn short(self) -> &'static str { if self == St::Online { "Online" } else { self.label() } }
    pub fn seen(self) -> bool { !matches!(self, St::Offline | St::Invisible) }
}
const ROOM_FRESH: i64 = 5 * 60_000;      // aviso mais velho que isso = sala vazia
const PRESENCE_BEAT: i64 = 4 * 60_000;
const PRESENCE_FRESH: i64 = 9 * 60_000;
const IDLE_SECS: u32 = 10 * 60;

pub struct InRoom { pub room: Room, pub snap: Arc<Snap>, pub gid: String, pub cid: String, pub name: String, serial: u64 }
/// Foto pronta para desenhar: a chave evita somar o texto inteiro a cada quadro.
#[derive(Clone, Default)]
pub struct Pic { pub key: u64, pub url: Arc<str> }
impl Pic { pub fn new(url: &str) -> Pic { Pic { key: if url.is_empty() { 0 } else { id(url) }, url: url.into() } } }
#[derive(Clone, Default)]
pub struct Who { pub photo: Pic, pub fx: String }
/// Onde a pessoa está agora.
#[derive(Clone, PartialEq, Debug)]
pub struct Where { pub room: String, pub live: bool }
pub struct Card { pub uid: String, pub name: String, pub at: Rect, pub left: bool, pub text: String, pub busy: bool, pub fresh: bool }
pub type Later = Box<dyn FnOnce(&mut Sp, &mut Ui)>;
pub struct Toast { pub text: String, pub tone: Tone, pub until: Instant, pub born: Instant, pub click: Option<Later>, /** mensagem de alguém: no máximo 3 linhas */ pub msg: bool, pub id: Id }

/// Tudo que as telas dividem.
pub struct Core {
    pub db: Arc<Db>, pub big: Arc<Big>, discord: Discord, pub bus: Bus, pub prefs: prefs::Prefs, pub hwnd: isize, /** pasta dos ajustes */ pub dir: PathBuf,
    /// Teste invisível: nada de som nem de roubar o foco.
    pub quiet: bool,
    pub gate: Gate, pub me: Option<Me>,
    pub groups: Vec<Group>, pub ready: bool, pub error: String, pics: HashMap<String, Pic>,
    pub gid: String, pub cid: String, pub dm: String, pub view: View,
    pub channels: Option<Vec<Channel>>, pub ch_error: String, pub rooms: HashMap<String, RoomInfo>,
    pub dms: Vec<Dm>, dms_ready: bool, marking: HashSet<String>,
    pub pings: Vec<Ping>, pings_ready: bool, clearing: HashSet<String>,
    people: HashMap<String, (Sub, Who)>, presence: HashMap<String, (Sub, Option<Presence>)>, pub no_presence: bool, no_st: bool, sent: String, beat: i64,
    pub choice: St, pub idle: bool,
    pub room: Option<InRoom>, serial: u64, /** janelas separadas */ pub pops: pops::Pops,
    pub ask: Option<dialogs::Ask>, pub menu: Option<dialogs::Menu>, pub card: Option<Card>, pub toasts: Vec<Toast>, /** versão cujo aviso a pessoa fechou ("depois") */ pub later_update: String,
    want_gid: String, want_cid: String, want_dm: String, gone_ok: HashSet<String>, synced: HashSet<String>,
    subs: Vec<Sub>, group_subs: Vec<Sub>,
    /// Conta que sai e entra: o que chegar da conta antiga é jogado fora.
    epoch: u64,
    pub focused: bool,
    /// Coisas para fazer depois do quadro, com o app inteiro na mão.
    pub later: Vec<Later>,
    /// Pôr o cursor no campo da conversa assim que ela aparecer.
    pub focus_chat: bool,
}

pub fn group_err(e: &Error, what: &str) -> String {
    match e.code.as_str() {
        "group/name" => "Dê um nome para o grupo.".into(),
        "channel/name" => "Dê um nome para o canal.".into(),
        "invite/invalid" => "O convite tem 8 letras e números. Confira e tente de novo.".into(),
        "invite/not-found" => "Não achei nenhum grupo com esse convite. Confira o código (o dono pode ter trocado).".into(),
        "permission-denied" => "O Firebase não deixou. Confira se as regras novas do Firestore foram publicadas.".into(),
        "unavailable" => "Sem conexão com o banco de dados. Confira sua internet.".into(),
        "auth/no-user" => "Entre na sua conta de novo.".into(),
        "texto" => e.msg.clone(),   // já veio explicado
        code => { let what = if what.is_empty() { "Não deu certo" } else { what }; if code.is_empty() { format!("{what}.") } else { format!("{what} ({code}).") } }
    }
}

impl Core {
    pub fn go<T: Send + 'static>(&self, f: impl Future<Output = T> + Send + 'static, done: impl FnOnce(&mut Sp, &mut Ui, T) + Send + 'static) {
        let (bus, epoch) = (self.bus.clone(), self.epoch);
        crate::rt().spawn(async move { let r = f.await; bus.send(move |sp, ui| if sp.c.epoch == epoch { done(sp, ui, r) }); });
    }
    /// Igual, sem nada para fazer depois (erro só vai para as anotações).
    pub fn fire(&self, what: &'static str, f: impl Future<Output = Res<()>> + Send + 'static) { crate::rt().spawn(async move { if let Err(e) = f.await { crate::log(&format!("[{what}] {} {}", e.code, e.msg)); } }); }
    pub fn then(&mut self, f: impl FnOnce(&mut Sp, &mut Ui) + 'static) { self.later.push(Box::new(f)); }
    pub fn uid(&self) -> &str { self.me.as_ref().map_or("", |m| &m.uid) }
    pub fn nick(&self) -> &str { self.me.as_ref().map_or("", |m| &m.nick) }

    // ---------------- avisos ----------------
    pub fn toast(&mut self, text: impl Into<String>, tone: Tone) { self.toast_for(text, tone, 4000); }
    pub fn toast_for(&mut self, text: impl Into<String>, tone: Tone, ms: u64) { self.push_toast(text.into(), tone, ms, false, None); }
    fn push_toast(&mut self, text: String, tone: Tone, ms: u64, msg: bool, click: Option<Later>) {
        self.serial += 1;
        let now = Instant::now();
        self.toasts.push(Toast { text, tone, until: now + Duration::from_millis(ms), born: now, click, msg, id: id(("aviso", self.serial)) });
    }
    /// Mensagem de alguém: som, aviso e o app piscando na barra de tarefas.
    fn notify(&mut self, text: String, ms: u64, click: impl FnOnce(&mut Sp, &mut Ui) + 'static) {
        self.sfx(Sfx::Message);
        if !self.focused && !self.quiet { os::flash(self.hwnd); }
        self.push_toast(text, Tone::Info, ms, true, Some(Box::new(click)));
    }
    pub fn sfx(&self, s: Sfx) { let v = self.prefs.num("som.avisos", 1.0) as f32; if !self.quiet && v > 0.0 { sfx::play(s, v); } }
    pub fn copy(&mut self, text: &str, ok: &str) { if os::copy_text(self.hwnd, text) { self.toast(ok, Tone::Info); } else { self.toast("Não consegui copiar.", Tone::Err); } }

    // ---------------- grupos ----------------
    pub fn group(&self, gid: &str) -> Option<&Group> { self.groups.iter().find(|g| g.id == gid) }
    pub fn owner(&self, gid: &str) -> bool { self.group(gid).is_some_and(|g| g.owner == self.uid()) }
    pub fn group_pic(&self, gid: &str) -> Pic { self.pics.get(gid).cloned().unwrap_or_default() }
    pub fn channel(&self, cid: &str) -> Option<&Channel> { self.channels.as_ref()?.iter().find(|c| c.id == cid) }
    fn start(&mut self) {
        let Some(me) = self.me.clone() else { return };
        if !self.subs.is_empty() { return; }
        let (bus, epoch) = (self.bus.clone(), self.epoch);
        macro_rules! feed { ($f:ident) => {{ let bus = bus.clone(); Box::new(move |r| bus.send(move |sp, _| if sp.c.epoch == epoch { sp.c.$f(r) })) }}; }
        self.subs = vec![self.db.watch_groups(feed!(on_groups)), self.db.watch_dms(feed!(on_dms)), self.db.watch_pings(feed!(on_pings))];
        let nav = self.prefs.get("nav").get(&me.uid).cloned().unwrap_or_default();
        self.dm = nav["dm"].as_str().unwrap_or("").into();
        self.send_presence(true);
        self.big.start(&me.uid);
    }
    /// Saiu da conta: esquece tudo que era dela.
    pub fn stop(&mut self) {
        self.epoch += 1;
        self.big.stop();
        self.leave(None, true);
        self.close_group();
        self.subs.clear();
        self.people.clear();
        self.presence.clear();
        (self.groups, self.dms, self.pings) = (vec![], vec![], vec![]);
        (self.ready, self.dms_ready, self.pings_ready, self.no_presence, self.no_st, self.idle) = (false, false, false, false, false, false);
        for s in [&mut self.error, &mut self.dm, &mut self.want_gid, &mut self.want_cid, &mut self.want_dm, &mut self.sent] { s.clear(); }
        for s in [&mut self.gone_ok, &mut self.synced, &mut self.marking, &mut self.clearing] { s.clear(); }
        (self.me, self.ask, self.menu, self.card, self.view) = (None, None, None, None, View::Welcome);
    }
    fn close_group(&mut self) {
        self.group_subs.clear();
        for s in [&mut self.gid, &mut self.cid, &mut self.want_cid, &mut self.ch_error] { s.clear(); }
        self.channels = None;
        self.rooms.clear();
    }
    fn on_groups(&mut self, r: Res<Vec<Group>>) {
        let mut list = match r { Ok(l) => l, Err(e) => { self.ready = true; self.error = group_err(&e, "Não consegui carregar seus grupos"); return; } };
        list.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.name.cmp(&b.name)));
        self.error.clear();
        self.pics = list.iter().map(|g| (g.id.clone(), match self.pics.get(&g.id) { Some(p) if *p.url == *g.photo => p.clone(), _ => Pic::new(&g.photo) })).collect();
        let old = std::mem::replace(&mut self.groups, list);
        for g in old {
            if self.group(&g.id).is_some() { continue; }
            if !self.gone_ok.remove(&g.id) { self.toast_for(format!("Você não está mais no grupo “{}”.", g.name), Tone::Warn, 6000); }
            if self.room.as_ref().is_some_and(|r| r.gid == g.id) { self.leave(None, false); }
            if self.gid == g.id { self.close_group(); }
        }
        self.sync_names();
        self.tell_members();
        let first = !std::mem::replace(&mut self.ready, true);
        if !self.want_gid.is_empty() && self.group(&self.want_gid).is_some() { let g = std::mem::take(&mut self.want_gid); self.open_group(&g); }
        else if first {   // abre onde parou; quem estava no Início continua lá
            let last = self.prefs.get("nav").get(self.uid()).and_then(|n| n["gid"].as_str()).map(str::to_string);
            let pick = match last { Some(g) if g.is_empty() => String::new(), Some(g) if self.group(&g).is_some() => g, _ => self.groups.first().map(|g| g.id.clone()).unwrap_or_default() };
            if !pick.is_empty() { self.open_group(&pick); } else { self.refresh(); }
        } else { self.refresh(); }
    }
    /// Meu nome dentro de cada grupo acompanha o da conta.
    pub fn sync_names(&mut self) {
        let Some(me) = self.me.clone().filter(|m| !m.nick.is_empty()) else { return };
        let todo: Vec<String> = self.groups.iter().filter(|g| g.names.get(&me.uid).is_some_and(|n| *n != me.nick)).map(|g| g.id.clone()).collect();
        for gid in todo { if self.synced.insert(format!("{gid}:{}", me.nick)) { let db = self.db.clone(); self.fire("nome no grupo", async move { db.sync_member_name(&gid).await }); } }
    }
    fn save_nav(&mut self) {
        let uid = self.uid().to_string();
        if uid.is_empty() { return; }
        let mut all = self.prefs.get("nav").as_object().cloned().unwrap_or_default();
        let nav = all.entry(uid).or_insert_with(|| serde_json::json!({}));
        nav["gid"] = self.gid.clone().into();
        nav["dm"] = self.dm.clone().into();
        if !self.gid.is_empty() && !self.cid.is_empty() { if !nav["last"].is_object() { nav["last"] = serde_json::json!({}); } nav["last"][&self.gid] = self.cid.clone().into(); }
        self.prefs.set("nav", all);
    }

    // ---------------- navegação ----------------
    pub fn open_home(&mut self) { self.close_group(); self.dm.clear(); self.save_nav(); self.view = View::Welcome; }
    pub fn want_group(&mut self, gid: &str) { if self.group(gid).is_some() { self.open_group(gid); } else { self.want_gid = gid.into(); } }
    pub fn open_group(&mut self, gid: &str) {
        if self.group(gid).is_none() { return self.open_home(); }
        if self.gid != gid {
            self.close_group();
            self.gid = gid.into();
            let (bus, g) = (self.bus.clone(), gid.to_string());
            let a = self.db.watch_channels(gid, Box::new(move |r| { let g = g.clone(); bus.send(move |sp, _| if sp.c.gid == g { sp.c.on_channels(r) }) }));
            let (bus, g) = (self.bus.clone(), gid.to_string());
            let b = self.db.watch_rooms(gid, Box::new(move |r| { let g = g.clone(); bus.send(move |sp, _| if sp.c.gid == g { if let Ok(r) = r { sp.c.rooms = r; } }) }));
            self.group_subs = vec![a, b];
        }
        self.save_nav();
        // Já estou vendo a sala deste grupo: continuo nela.
        if !(self.view == View::Room && self.room.as_ref().is_some_and(|r| r.gid == gid)) { self.default_view(); }
    }
    fn on_channels(&mut self, r: Res<Vec<Channel>>) {
        let list = match r { Ok(l) => l, Err(e) => { self.ch_error = group_err(&e, "Não consegui carregar os canais"); return self.refresh(); } };
        self.ch_error.clear();
        if let Some(r) = self.room.as_mut().filter(|r| r.gid == self.gid) {
            match list.iter().find(|c| c.id == r.cid) { Some(c) => r.name = c.name.clone(), None => self.leave(Some("A sala foi apagada pelo dono do grupo.".into()), false) }
        }
        if !list.iter().any(|c| c.id == self.cid && c.text) { self.cid.clear(); }
        self.channels = Some(list);
        if self.channel(&self.want_cid).is_some() { let c = std::mem::take(&mut self.want_cid); self.open_chat(&c, true); } else { self.refresh(); }
    }
    /// Mostra o que faz sentido, sem tirar a pessoa de onde ela está.
    fn refresh(&mut self) {
        if self.view == View::Room && self.room.is_some() { return; }
        if self.view == View::Chat && if self.gid.is_empty() { self.dms.iter().any(|d| d.id == self.dm) } else { self.channel(&self.cid).is_some_and(|c| c.text) } { return; }
        self.default_view();
    }
    pub fn default_view(&mut self) {
        if self.gid.is_empty() { let d = self.dm.clone(); if d.is_empty() || !self.open_dm(&d, false) { self.view = View::Welcome; } return; }
        let last = self.prefs.get("nav").get(self.uid()).and_then(|n| n["last"][&self.gid].as_str()).unwrap_or("");
        let want = if self.cid.is_empty() { last } else { &self.cid };
        let texts: Vec<&Channel> = self.channels.iter().flatten().filter(|c| c.text).collect();
        match texts.iter().find(|c| c.id == want).or(texts.first()).map(|c| c.id.clone()) { Some(c) => { self.open_chat(&c, false); } None => self.view = View::NoChan }
    }
    /// Abre um canal de texto do grupo aberto. `false` = ainda não chegou na lista.
    pub fn open_chat(&mut self, cid: &str, focus: bool) -> bool {
        if !self.channel(cid).is_some_and(|c| c.text) { return false; }
        self.cid = cid.into();
        self.view = View::Chat;
        self.focus_chat |= focus;
        self.save_nav();
        self.clear_viewed();
        true
    }
    pub fn want_chat(&mut self, cid: &str) { if !self.open_chat(cid, true) { self.want_cid = cid.into(); } }
    /// A conversa que está na tela.
    pub fn target(&self) -> Option<crate::data::Chat> {
        use crate::data::Chat;
        if self.view != View::Chat { return None; }
        if self.gid.is_empty() { (!self.dm.is_empty()).then(|| Chat::Dm(self.dm.clone())) } else { (!self.cid.is_empty()).then(|| Chat::Channel { gid: self.gid.clone(), cid: self.cid.clone() }) }
    }

    // ---------------- mensagens privadas ----------------
    pub fn dm_other(&self, d: &Dm) -> (String, String) { let u = d.uids.iter().find(|u| *u != self.uid()).cloned().unwrap_or_default(); let n = kit::clean(d.names.get(&u).map_or("Alguém", |n| n)); (u, n) }
    pub fn dm_unread(&self, d: &Dm) -> bool { d.last.as_ref().is_some_and(|l| l.uid != self.uid() && l.at > d.read.get(self.uid()).copied().unwrap_or(0)) }
    pub fn unread(&self) -> usize { self.dms.iter().filter(|d| self.dm_unread(d)).count() }
    fn on_dms(&mut self, r: Res<Vec<Dm>>) {
        let Ok(mut list) = r else { return };
        list.sort_by(|a, b| b.at.cmp(&a.at));
        let first = !std::mem::replace(&mut self.dms_ready, true);
        let old = std::mem::replace(&mut self.dms, list);
        for d in self.dms.clone() {
            if first || !self.dm_unread(&d) { continue; }
            let Some(last) = d.last.clone() else { continue };
            if old.iter().find(|o| o.id == d.id).and_then(|o| o.last.as_ref()).is_some_and(|l| l.at >= last.at) || self.seeing_dm(&d.id) && self.focused || self.status() == St::Dnd { continue; }
            let did = d.id.clone();
            self.notify(format!("💬 {}: {}", self.dm_other(&d).1, last.text), 6000, move |sp, _| { sp.c.open_dm(&did, true); });
        }
        if self.dms.iter().any(|d| d.id == self.want_dm) { let d = std::mem::take(&mut self.want_dm); self.open_dm(&d, true); }
        else if self.gid.is_empty() && self.ready { self.refresh(); }
        self.mark_read();
    }
    fn seeing_dm(&self, did: &str) -> bool { self.view == View::Chat && self.gid.is_empty() && self.dm == did }
    /// A conversa aberta foi vista (se a janela está em uso).
    pub fn mark_read(&mut self) {
        if !self.focused || self.view != View::Chat || !self.gid.is_empty() { return; }
        let Some(did) = self.dms.iter().find(|d| d.id == self.dm && self.dm_unread(d)).map(|d| d.id.clone()) else { return };
        if !self.marking.insert(did.clone()) { return; }
        let db = self.db.clone();
        self.go(async move { let _ = db.mark_read(&did).await; did }, |sp, _, did| { sp.c.marking.remove(&did); });
    }
    pub fn open_dm(&mut self, did: &str, focus: bool) -> bool {
        if !self.dms.iter().any(|d| d.id == did) { return false; }
        if !self.gid.is_empty() { self.close_group(); }
        self.dm = did.into();
        self.view = View::Chat;
        self.focus_chat |= focus;
        self.save_nav();
        self.mark_read();
        true
    }
    pub fn want_dm(&mut self, did: &str) { if !self.open_dm(did, true) { self.want_dm = did.into(); } }

    // ---------------- marcações (@) ----------------
    pub fn ping_count(&self, gid: &str, cid: &str) -> usize { self.pings.iter().filter(|p| p.gid == gid && (cid.is_empty() || p.cid == cid) && !self.clearing.contains(&p.id)).count() }
    fn on_pings(&mut self, r: Res<Vec<Ping>>) {
        let Ok(list) = r else { return };
        let first = !std::mem::replace(&mut self.pings_ready, true);
        let old = std::mem::replace(&mut self.pings, list);
        if self.ready { let gone = self.pings.iter().filter(|p| self.group(&p.gid).is_none()).map(|p| p.id.clone()).collect(); self.clear_pings(gone); }
        for p in self.pings.clone() {
            if first || old.iter().any(|o| o.id == p.id) || self.group(&p.gid).is_none() || self.focused && self.seeing(&p.gid, &p.cid) || self.status() == St::Dnd { continue; }
            let text = format!("@ {} marcou você em #{}: {}", kit::clean(&p.name), p.ch, p.text);
            self.notify(text, 7000, move |sp, _| { if sp.c.group(&p.gid).is_some() { sp.c.open_group(&p.gid); sp.c.want_chat(&p.cid); } });
        }
        self.clear_viewed();
    }
    fn seeing(&self, gid: &str, cid: &str) -> bool { self.view == View::Chat && self.gid == gid && self.cid == cid }
    fn clear_pings(&mut self, ids: Vec<String>) {
        let ids: Vec<String> = ids.into_iter().filter(|i| self.clearing.insert(i.clone())).collect();
        if ids.is_empty() { return; }
        let db = self.db.clone();
        self.go(async move { (db.clear_pings(&ids).await.is_err(), ids) }, |sp, _, (bad, ids)| if bad { for i in ids { sp.c.clearing.remove(&i); } });
    }
    /// O canal está aberto na minha frente: as marcações dele já foram vistas.
    fn clear_viewed(&mut self) { if self.focused && self.view == View::Chat && !self.gid.is_empty() { let ids = self.pings.iter().filter(|p| p.gid == self.gid && p.cid == self.cid).map(|p| p.id.clone()).collect(); self.clear_pings(ids); } }

    // ---------------- perfis e status ----------------
    /// Foto e efeito de alguém (começa a acompanhar na primeira vez que aparece).
    pub fn who(&mut self, uid: &str) -> Who {
        if uid.is_empty() || self.me.is_none() { return Who::default(); }
        if let Some(w) = self.people.get(uid) { return w.1.clone(); }
        let (bus, u, epoch) = (self.bus.clone(), uid.to_string(), self.epoch);
        let sub = self.db.watch_profile(uid, Box::new(move |r: Res<Profile>| { let u = u.clone(); if let Ok(p) = r { bus.send(move |sp, _| if sp.c.epoch == epoch { if let Some(w) = sp.c.people.get_mut(&u) { w.1 = Who { photo: if *w.1.photo.url == *p.photo { w.1.photo.clone() } else { Pic::new(&p.photo) }, fx: p.fx }; } }) } }));
        self.people.insert(uid.into(), (sub, Who::default()));
        Who::default()
    }
    /// Salva foto ou efeito e já mostra (volta atrás se o banco recusar).
    pub fn save_me(&mut self, photo: Option<String>, fx: Option<String>, ok: &str) {
        let uid = self.uid().to_string();
        let old = self.who(&uid);
        if let Some(w) = self.people.get_mut(&uid) { if let Some(p) = &photo { w.1.photo = Pic::new(p); } if let Some(f) = &fx { w.1.fx = f.clone(); } }
        let (db, ok) = (self.db.clone(), ok.to_string());
        self.go(async move { db.save_profile(photo.as_deref(), fx.as_deref()).await }, move |sp, _, r| match r {
            Ok(()) => sp.c.toast(ok, Tone::Info),
            Err(e) => { if let Some(w) = sp.c.people.get_mut(&uid) { w.1 = old; } sp.c.toast(group_err(&e, "Não consegui salvar seu perfil"), Tone::Err); }
        });
    }
    /// O meu: invisível > não perturbar > ausente (escolhido ou automático) > disponível.
    pub fn status(&self) -> St { if self.choice == St::Online && self.idle { St::Idle } else { self.choice } }
    pub fn choose(&mut self, s: St) { self.choice = s; self.prefs.set("status", s.key()); self.send_presence(false); }
    fn presence(&mut self, uid: &str) -> Option<Presence> {
        if uid.is_empty() || self.me.is_none() { return None; }
        if let Some(p) = self.presence.get(uid) { return p.1.clone(); }
        let (bus, u, epoch) = (self.bus.clone(), uid.to_string(), self.epoch);
        let sub = self.db.watch_presence(uid, Box::new(move |r: Res<Presence>| { let u = u.clone(); bus.send(move |sp, _| if sp.c.epoch == epoch { match r { Ok(p) => { if let Some(x) = sp.c.presence.get_mut(&u) { x.1 = Some(p); } sp.c.seen(&u); } Err(e) if e.is("permission-denied") => sp.c.no_presence = true, _ => {} } }) }));
        self.presence.insert(uid.into(), (sub, None));
        None
    }
    pub fn status_of(&mut self, uid: &str) -> St {
        if uid == self.uid() { return self.status(); }
        match self.presence(uid) { Some(p) if p.on && now_ms() - p.at < PRESENCE_FRESH => match p.st.as_str() { "idle" => St::Idle, "dnd" => St::Dnd, _ => St::Online }, _ => St::Offline }
    }
    /// Quem está numa sala aparece online (mesmo sem avisar), menos quem escolheu Invisível.
    pub fn shown_status(&mut self, uid: &str, place: Option<&Where>) -> St {
        let s = self.status_of(uid);
        if place.is_none() || s != St::Offline { return s; }
        if self.presence.get(uid).and_then(|p| p.1.as_ref()).is_some_and(|p| !p.on && now_ms() - p.at < PRESENCE_FRESH) { St::Offline } else { St::Online }
    }
    /// Quem está na sala: a lista ao vivo (se estou nela) ou o último aviso de quem cuida dela.
    pub fn room_people(&self, cid: &str) -> Vec<Person> {
        if let Some(r) = self.room.as_ref().filter(|r| r.cid == cid && r.snap.entered) { return r.snap.people.iter().map(|p| Person { uid: p.uid.clone(), name: p.name.clone(), live: p.sharing }).collect(); }
        self.rooms.get(cid).filter(|r| now_ms() - r.at <= ROOM_FRESH).map(|r| r.people.iter().take(30).cloned().collect()).unwrap_or_default()
    }
    pub fn place(&self, uid: &str) -> Option<Where> {
        let mine = self.room.as_ref().filter(|r| r.snap.entered && r.gid == self.gid);
        if let Some((r, p)) = mine.and_then(|r| Some((r, r.snap.people.iter().find(|p| p.uid == uid)?))) { return Some(Where { room: r.name.clone(), live: p.sharing }); }
        self.channels.iter().flatten().filter(|c| !c.text && mine.is_none_or(|r| r.cid != c.id)).find_map(|c| self.room_people(&c.id).iter().find(|p| p.uid == uid).map(|p| Where { room: c.name.clone(), live: p.live }))
    }
    fn send_presence(&mut self, force: bool) {
        if self.me.is_none() { return; }
        let s = self.status();
        let on = s != St::Invisible;
        let st = if self.no_st || !on || s == St::Online { "" } else { s.key() };
        let key = format!("{on}|{st}");
        if !force && key == self.sent { return; }
        (self.sent, self.beat) = (key, now_ms());
        let db = self.db.clone();
        self.go(async move { db.set_presence(on, st).await }, move |sp, _, r| if r.is_err_and(|e| e.is("permission-denied")) { if !st.is_empty() && !sp.c.no_st { sp.c.no_st = true; sp.c.send_presence(true); } else { sp.c.no_presence = true; } });
    }
    /// De 20 em 20 segundos: PC parado, "estou aqui" e quem sumiu.
    fn tick(&mut self) {
        if self.me.is_none() { return; }
        let idle = os::idle_secs() >= IDLE_SECS;
        if idle != self.idle { self.idle = idle; if self.choice == St::Online { self.send_presence(false); } }
        if now_ms() - self.beat >= PRESENCE_BEAT { self.send_presence(true); }
        for u in self.big.waiting() { self.seen(&u); }
    }
    /// Quem mandou um arquivo grande entrou ou saiu: acorda o download que esperava.
    fn seen(&mut self, uid: &str) { let on = self.status_of(uid).seen(); self.big.seen(uid, on); }
    /// Sei que a pessoa está offline? (`false` também enquanto não sei)
    pub fn away(&mut self, uid: &str) -> bool { !self.no_presence && self.presence(uid).is_some() && !self.status_of(uid).seen() }
    /// O que estou fazendo na sala: conta para o Discord e segura os arquivos grandes enquanto a imagem está passando.
    pub fn doing(&self) {
        let s = self.room.as_ref().map(|r| &r.snap).filter(|s| s.entered);
        self.big.busy(s.is_some_and(|s| s.mine.is_some() || !s.watching.is_empty()));
        let show = s.filter(|_| self.prefs.flag("discord", true)).map(|s| {
            let name = |pid: &str| s.people.iter().find(|p| p.pid == pid).map_or("alguém".into(), |p| p.name.clone());
            let (doing, since) = match &s.mine {
                Some(m) => (Doing::Share { viewers: m.viewers.len(), only: m.audio == "only" }, m.since),
                None if !s.watching.is_empty() => (Doing::Watch(s.watching.iter().map(|w| name(&w.pid)).collect()), s.watching.iter().map(|w| w.since).min().unwrap_or(0)),
                None => (Doing::Room, s.since),
            };
            crate::discord::State { doing, people: s.people.len(), since }
        });
        self.discord.set(show);
    }

    // ---------------- sala ----------------
    pub fn join(&mut self, gid: &str, ch: &Channel) {
        if self.room.as_ref().is_some_and(|r| r.cid == ch.id) { if self.room.as_ref().unwrap().snap.entered { self.view = View::Room; } return; }
        self.leave(None, false);
        self.serial += 1;
        let (serial, bus) = (self.serial, self.bus.clone());
        let on = Arc::new(move |e: Ev| bus.send(move |sp, ui| if sp.c.room.as_ref().is_some_and(|r| r.serial == serial) { sp.on_room(ui, e) }));
        let snap = Arc::new(Snap { gid: gid.into(), cid: ch.id.clone(), net: "Conectando…".into(), ..Default::default() });
        #[cfg(feature = "teste")]
        let fake = demo::room(gid, &ch.id, &(on.clone() as crate::room::OnEv));
        #[cfg(not(feature = "teste"))]
        let fake = None;
        self.room = Some(InRoom { room: fake.unwrap_or_else(|| Room::join(self.db.clone(), gid, &ch.id, on)), snap, gid: gid.into(), cid: ch.id.clone(), name: ch.name.clone(), serial });
        crate::rt().spawn(crate::fb::jwt::warm());   // as chaves que conferem quem entra, para quando eu cuidar da sala
        self.tell_members();
    }
    /// Conta para a sala quem está no grupo.
    fn tell_members(&self) { if let Some(r) = &self.room { if let Some(g) = self.group(&r.gid) { r.room.members(&g.uids); } } }
    /// Sai da sala. `quiet` = sem o som de saída.
    pub fn leave(&mut self, why: Option<String>, quiet: bool) {
        let Some(r) = self.room.take() else { return };
        if !quiet && r.snap.entered { self.sfx(Sfx::Leave); }
        drop(r);
        self.doing();
        if self.view == View::Room { self.view = View::Welcome; self.default_view(); }
        if let Some(w) = why { self.toast_for(w, Tone::Err, 6000); }
    }
    pub fn sharing(&self) -> bool { self.room.as_ref().is_some_and(|r| r.snap.mine.is_some()) }
    pub fn share(&self, s: Share) { if let Some(r) = &self.room { r.room.share(s); } }
    /// Começa a ver a transmissão de alguém (muda, se for a preferência — e sempre muda nos testes).
    /// Só o áudio nunca entra mudo: não haveria nada para ver.
    pub fn watch(&self, pid: &str) { if let Some(r) = &self.room { let only = r.snap.people.iter().any(|p| p.pid == pid && p.only); r.room.watch(pid, self.quiet || !only && self.prefs.flag("assistir.mudo", false)); } }
}

/// O que os arquivos grandes contam para a janela. No máximo um pedido de pintar na fila.
fn big_notes(bus: &Bus) -> crate::big::Hook {
    let (bus, wait) = (bus.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    Arc::new(move |n| match n {
        Note::Paint => if !wait.swap(true, Relaxed) { let w = wait.clone(); bus.send(move |_, _| w.store(false, Relaxed)); },
        Note::Toast { text, err, ms, show } => bus.send(move |sp, _| {
            let click = show.map(|p| -> Later { Box::new(move |sp, _| chat::reveal(&sp.c, &p)) });
            sp.c.push_toast(text, if err { Tone::Err } else { Tone::Info }, ms, false, click);
        }),
    })
}

/// O app inteiro.
pub struct Sp { pub c: Core, pub login: login::Login, pub chat: chat::Chat, pub stage: stage::Stage, pub picker: picker::Picker, pub settings: settings::Settings, closing: bool }
impl Sp {
    pub fn new(db: Arc<Db>, dir: PathBuf, ui: &mut Ui, waker: Waker, quiet: bool) -> Sp {
        let mut prefs = prefs::Prefs::open(&dir);
        let choice = [St::Idle, St::Dnd, St::Invisible].into_iter().find(|s| s.key() == prefs.str("status")).unwrap_or(St::Online);
        let bus = Bus { q: Arc::default(), waker };
        let key = match prefs.str("obs.chave") { k if crate::obs::good(k) => k.to_string(), _ => crate::obs::new_key() };
        prefs.set("obs.chave", key.clone());
        let c = Core {
            big: Big::new(db.clone(), &dir, big_notes(&bus)), discord: Discord::new(quiet), db, bus: bus.clone(), prefs, hwnd: ui.hwnd.0 as isize, dir, quiet, gate: Gate::Loading, me: None, groups: vec![], ready: false, error: String::new(), pics: HashMap::new(),
            gid: String::new(), cid: String::new(), dm: String::new(), view: View::Welcome, channels: None, ch_error: String::new(), rooms: HashMap::new(), dms: vec![], dms_ready: false, marking: HashSet::new(),
            pings: vec![], pings_ready: false, clearing: HashSet::new(), people: HashMap::new(), presence: HashMap::new(), no_presence: false, no_st: false, sent: String::new(), beat: 0, choice, idle: false,
            room: None, serial: 0, pops: Default::default(), ask: None, menu: None, card: None, toasts: vec![], later_update: String::new(), want_gid: String::new(), want_cid: String::new(), want_dm: String::new(), gone_ok: HashSet::new(), synced: HashSet::new(),
            subs: vec![], group_subs: vec![], epoch: 0, focused: false, later: vec![], focus_chat: false,
        };
        // Links do OBS: a chave é a mesma para sempre, senão os links já colados lá param. (A da versão em Electron, `obsKey` do
        // settings.json, entra neste ajuste ou por `obs::set_key`.)
        let b = bus.clone();
        crate::obs::start(&key, move || {   // abriram ou fecharam uma fonte no OBS: o amigo pode já estar transmitindo
            b.send(|sp, _| sp.c.follow());
            let b = b.clone();
            crate::rt().spawn(async move { tokio::time::sleep(Duration::from_millis(2500)).await; b.send(|sp, _| sp.c.follow()); });
        });
        let b = bus.clone();
        crate::rt().spawn(async move { loop { tokio::time::sleep(Duration::from_secs(20)).await; b.send(|sp, _| sp.c.tick()); } });
        let sp = Sp { c, login: Default::default(), chat: Default::default(), stage: Default::default(), picker: Default::default(), settings: Default::default(), closing: false };
        let db = sp.c.db.clone();
        let b = bus.clone();
        crate::update::on_change(move || b.send(|_, _| ()));   // redesenha
        crate::update::start();
        let b = bus.clone();
        db.on_lost(Arc::new(move || b.send(|sp, _| sp.lost())));
        #[cfg(feature = "teste")]
        if let Some((mail, pass)) = std::env::var("SP_ENTRA").ok().filter(|_| crate::fb::fake().is_some()).and_then(|v| v.split_once('|').map(|(a, b)| (a.to_string(), b.to_string()))) {   // testes: entra sozinho no servidor de mentira (cria a conta se faltar)
            sp.c.go(async move { match db.sign_in(&mail, &pass).await { Ok(m) => Some(m), Err(_) => db.sign_up(mail.split('@').next().unwrap_or("teste"), &mail, &pass).await.ok() } }, |sp, _, me| sp.signed(me));
            return sp;
        }
        sp.c.go(async move { db.load().await }, |sp, _, me| sp.signed(me));   // já entrou antes: vai direto
        sp
    }
    /// Entrou na conta (ou abriu o app já dentro dela). Sem nick ainda = escolher um.
    pub fn signed(&mut self, me: Option<Me>) {
        self.c.gate = match &me { None => Gate::Login, Some(m) if m.nick.is_empty() => Gate::Nick, Some(_) => Gate::In };
        self.c.me = me;
        self.login.show(self.c.gate);
        if self.c.gate == Gate::In { self.c.start(); }
    }
    pub fn sign_out(&mut self) {
        self.settings.open = None;
        let db = self.c.db.clone();
        self.c.leave(None, false);
        self.c.go(async move { let _ = tokio::time::timeout(Duration::from_millis(1200), db.set_presence(false, "")).await; db.sign_out(); }, |sp, _, ()| { sp.c.stop(); sp.chat = Default::default(); sp.signed(None); });
    }
    /// A conta foi apagada, desativada ou trocou de senha em outro lugar.
    fn lost(&mut self) {
        self.settings.open = None;
        self.picker.open = false;
        self.c.stop();
        self.chat = Default::default();
        self.signed(None);
        self.c.toast_for("Sua conta saiu deste PC. Entre de novo.", Tone::Warn, 8000);
    }
    fn on_room(&mut self, ui: &mut Ui, e: Ev) {
        match e {
            Ev::Snap(s) => {
                let Some(r) = self.c.room.as_mut() else { return };
                let entered = !r.snap.entered && s.entered;
                r.snap = s;
                self.c.doing();
                self.c.feed_pops(ui);
                self.c.follow();
                if entered { self.c.view = View::Room; if self.c.gid != self.c.room.as_ref().unwrap().gid { let g = self.c.room.as_ref().unwrap().gid.clone(); self.c.open_group(&g); } }
                self.stage.changed(&mut self.c);
            }
            Ev::Toast(t, tone) => self.c.toast(t, tone),
            Ev::Sfx(s) => self.c.sfx(s),
            Ev::React { target, emoji, who } => self.stage.react(ui, target, emoji, who),
            Ev::Over(why) => { let quiet = self.c.room.as_ref().is_none_or(|r| !r.snap.entered); self.c.leave(why, quiet); self.c.feed_pops(ui); self.stage.changed(&mut self.c); }
        }
    }
    /// Esc fecha o que está mais por cima.
    fn escape(&mut self, ui: &mut Ui) {
        if ui.inp.key.is_none_or(|k| k.vk != 0x1B) { return; }
        let c = &mut self.c;
        let used = if self.chat.escape() { true } else if c.card.is_some() { c.card = None; true } else if c.menu.is_some() { c.menu = None; true }
            else if c.ask.is_some() { if !c.ask.as_ref().unwrap().busy { c.ask = None; } true } else if self.picker.open { self.picker.open = false; true } else if self.settings.open.is_some() { self.settings.open = None; true }
            else { self.stage.escape(ui) };
        if used { ui.inp.key = None; }
    }
    /// Se tem arquivo indo ou vindo, pergunta antes de parar; senão, já faz. (Serve para fechar e para reiniciar numa atualização.)
    pub fn unless_moving(&mut self, ui: &mut Ui, title: &str, ok: &'static str, then: impl Fn(&mut Sp, &mut Ui) + 'static) {
        let Some(text) = self.c.big.ask_stop() else { return then(self, ui) };
        let then = std::rc::Rc::new(then);
        let run = move |c: &mut Core, _: &str| { c.ask = None; let f = then.clone(); c.then(move |sp, ui| f(sp, ui)); };
        let mut a = dialogs::Ask::default();
        (a.title, a.text, a.ok, a.danger) = (title.into(), text, ok, true);
        a.run = Some(std::rc::Rc::new(run));
        self.c.ask(a);
    }
    fn close(&mut self, ui: &mut Ui) {
        if self.closing { return self.quit(ui); }
        self.unless_moving(ui, "Fechar o ScreenPLAY?", "Fechar mesmo assim", |sp, ui| sp.quit(ui));
    }
    pub fn quit(&mut self, ui: &mut Ui) {
        if std::mem::replace(&mut self.closing, true) { return ui.cmds.push(Cmd::Quit); }
        self.c.pops.close(None);
        self.c.prefs.flush(Duration::ZERO);
        self.c.big.close();
        self.c.discord.set(None);
        let room = self.c.room.take();
        let (db, on) = (self.c.db.clone(), self.c.me.is_some());
        // O "saí" da sala e o "offline" precisam de um instante.
        self.c.go(async move { let bye = async { if on { let _ = tokio::time::timeout(Duration::from_millis(1200), db.set_presence(false, "")).await; } }; tokio::join!(bye, async { if let Some(r) = room { let _ = tokio::task::spawn_blocking(move || r.room.finish(Duration::from_millis(1000))).await; } }); }, |_, ui, ()| ui.cmds.push(Cmd::Quit));
    }
}
impl App for Sp {
    /// Perguntas dos testes: o que está escolhido, os números da sala…
    #[cfg(feature = "teste")]
    fn probe(&mut self, v: &serde_json::Value) -> serde_json::Value {
        match v["cmd"].as_str().unwrap_or("") {
            "seletor" => { self.picker.open = true; self.picker.demo = true; serde_json::json!({}) }
            "escolhido" => self.picker.state(),
            "sala" => self.c.room.as_ref().map_or(serde_json::json!({}), |r| r.room.numbers()),
            "rede" => { let (s, n) = (&crate::net::rtc::SLOW, |k: &str| v[k].as_u64().unwrap_or(0)); s.1.store(n("fila").max(50), Relaxed); s.0.store(n("kbps") * 1000, Relaxed); serde_json::json!({}) }
            "arquivos" => self.c.big.numbers(),
            // minimiza (ou traz de volta) a janela principal, sempre fora da tela
            "minimiza" => { let (h, on) = (self.c.hwnd, v["on"] != false); std::thread::spawn(move || unsafe {   // de outra thread, como o Windows faz
                use windows::Win32::{Foundation::{HWND, POINT}, UI::WindowsAndMessaging::*};
                let h = HWND(h as _);
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(h, &mut p);
                (p.flags, p.ptMinPosition, p.showCmd) = (WPF_SETMINPOSITION, POINT { x: -31000, y: -31000 }, if on { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE }.0 as u32);
                let _ = SetWindowPlacement(h, &p);
            }); serde_json::json!({}) }
            "minimizada" => serde_json::json!(unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(windows::Win32::Foundation::HWND(self.c.hwnd as _)) }.as_bool()),
            "janelas" => self.c.pops.state(),
            "obs" => serde_json::json!({ "link": *pops::LINK.lock().unwrap(), "meu": crate::obs::link("eu"), "numeros": crate::obs::numbers() }),
            "avisos" => serde_json::json!(self.c.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()),
            "campo" => serde_json::json!({ "texto": self.c.ask.as_ref().map(|a| a.value.clone()) }),
            _ => serde_json::Value::Null,
        }
    }
    fn on(&mut self, ui: &mut Ui, e: WinEv) {
        match e {
            WinEv::Wake => loop { let j = self.c.bus.q.lock().unwrap().pop_front(); match j { Some(j) => j(self, ui), None => { if self.c.feed_pops(ui) { self.stage.changed(&mut self.c); } break } } },
            WinEv::Focus(f) => { self.c.focused = f; if f { self.c.mark_read(); self.c.clear_viewed(); } else { self.c.menu = None; } }
            WinEv::Close => self.close(ui),
            WinEv::Resume => self.c.db.store.kick(),
            WinEv::Again => ui.cmds.push(Cmd::Front),
            WinEv::Shown(_) => self.stage.changed(&mut self.c),
            WinEv::Screens => {}
        }
    }
    fn frame(&mut self, ui: &mut Ui) {
        ui.th = self.c.prefs.theme();
        self.escape(ui);
        if self.c.gate == Gate::In { shell::draw(self, ui); } else { self.login.draw(&mut self.c, ui); }
        self.picker.draw(&mut self.c, ui);
        self.settings.draw(&mut self.c, ui);
        dialogs::draw(&mut self.c, ui);
        card::draw(&mut self.c, ui);
        self.chat.overlay(&mut self.c, ui);
        dialogs::update_bar(&mut self.c, ui);
        dialogs::toasts(&mut self.c, ui);
        if !ui.full { kit::win_buttons(ui, 46.0); }
        for f in std::mem::take(&mut self.c.later) { f(self, ui); ui.moving = true; }
        self.c.feed_pops(ui);
        self.stage.after(&mut self.c, ui);
        if self.c.prefs.flush(Duration::from_millis(400)) { ui.after(Duration::from_millis(410)); }
        let n = self.c.unread();
        if *ui.mem::<usize>(id("título")) != n { *ui.mem::<usize>(id("título")) = n; ui.cmds.push(Cmd::Title(if n > 0 { format!("({n}) ScreenPLAY") } else { "ScreenPLAY".into() })); }
    }
}
