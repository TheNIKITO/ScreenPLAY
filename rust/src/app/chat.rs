//! A conversa: canal de texto ou mensagem privada. Aqui fica a lista de mensagens; `send` cuida do campo de escrever e
//! do que vai, `files` dos anexos que chegaram e `text` das contas com o texto.
mod files;
mod link;
mod send;
mod text;
pub use files::reveal;
pub use text::size as size_label;
use super::*;
use crate::{
    data::{Chat as Target, Db, Msg, PAGE, REACTS},
    fb::store::new_id,
};
use std::{collections::BTreeMap, rc::Rc, sync::atomic::{AtomicU64, Ordering::Relaxed}};
use text::{Day, Nick, Parts, What};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const GAP: i64 = 7 * 60_000;   // passou disso, a mesma pessoa ganha foto e nome de novo
const BODY: Font = txt(14.5);
const KEEP: usize = 4;         // conversas fechadas há pouco que reabrem na hora
const HEAD: f32 = 52.0;
fn list_id() -> Id { id("mensagens") }
fn serial() -> u64 { static N: AtomicU64 = AtomicU64::new(1); N.fetch_add(1, Relaxed) }

struct Row { m: Rc<Msg>, date: Day, time: String, /** começa um dia */ day: bool, /** com foto e nome */ first: bool, parts: Option<Rc<Parts>>, h: f32, /** altura de verdade (senão é um palpite) */ ok: bool }
/// Uma conversa aberta (ou fechada há pouco).
struct Talk {
    t: Target, /** muda a cada vez que abre: resposta antiga é jogada fora */ key: u64, sub: Option<Sub>,
    live: Vec<Rc<Msg>>, older: Vec<Rc<Msg>>, /** mandadas agora, que ainda não voltaram do banco */ sent: Vec<Rc<Msg>>, /** apagadas por mim */ gone: HashSet<String>, /** reações que eu mexi e o banco ainda não confirmou: como quero que fique */ toggles: HashMap<(String, String), bool>,
    /** já veio a lista ao vivo desta vez */ fresh: bool, loaded: bool, more: bool, loading: bool, retry: Option<Instant>, error: String,
    rows: Vec<Row>, dirty: bool, /** o que está na tela e a que distância do topo */ seen: Vec<(String, f32)>, /** grudada no fim */ end: bool, y: f32, w: f32, scale: f32, top_h: f32, tall: f32, view_h: f32,
    text: String, tray: Vec<send::Item>, sending: bool,
}
struct Sel { mid: String, a: usize, b: usize, words: bool }
struct Pick { mid: String, at: Rect }
#[derive(Default)]
pub struct Chat {
    now: Option<Box<Talk>>, kept: Vec<Box<Talk>>,
    names: BTreeMap<String, String>, nicks: Rc<Vec<Nick>>,
    /// Pedaços clicáveis de cada mensagem na última passada, para saber em qual o mouse está.
    ids: Vec<(Id, String)>, hot: String,
    sel: Option<Sel>, pick: Option<Pick>, pop: send::Pop, view: Option<files::Viewer>, files: files::Files, zone: send::Zone, line: send::Line, links: link::Links,
    shown: bool,
}
/// As medidas de uma mensagem, a partir do canto de cima do texto dela.
struct Lay { top: f32, text: Option<(Rc<Text>, f32)>, att: Option<Rect>, link: Option<link::Lay>, reacts: Vec<(Rect, f32, &'static str, Vec<String>)>, add: Option<Rect>, h: f32 }

impl Talk {
    fn new(t: Target) -> Talk {
        Talk {
            t, key: 0, sub: None, live: vec![], older: vec![], sent: vec![], gone: HashSet::new(), toggles: HashMap::new(), fresh: false, loaded: false, more: false, loading: false, retry: None, error: String::new(),
            rows: vec![], dirty: true, seen: vec![], end: true, y: 0.0, w: 0.0, scale: 0.0, top_h: 0.0, tall: 0.0, view_h: 0.0, text: String::new(), tray: vec![], sending: false,
        }
    }
    /// Saiu da tela: guarda só o que faz ela reabrir na hora.
    fn rest(&mut self) {
        (self.sub, self.fresh, self.loading, self.retry, self.end, self.tall, self.y, self.dirty) = (None, false, false, None, true, 0.0, 0.0, true);
        self.older.clear();
        self.rows.clear();
        self.seen.clear();
        self.error.clear();
        (self.loaded, self.more) = (!self.live.is_empty(), self.live.len() >= PAGE as usize);
    }
    fn busy(&self) -> bool { self.sending || !self.text.trim().is_empty() || !self.tray.is_empty() || !self.sent.is_empty() }
    fn on_live(&mut self, r: Res<Vec<Msg>>) {
        self.dirty = true;
        self.loaded = true;
        let list = match r { Ok(l) => l, Err(e) => { self.error = group_err(&e, "Não consegui carregar as mensagens"); return; } };
        self.error.clear();
        let full = list.len() >= PAGE as usize;
        let old: HashMap<String, Rc<Msg>> = std::mem::take(&mut self.live).into_iter().map(|m| (m.id.clone(), m)).collect();
        self.live = list.into_iter().map(|m| match old.get(&m.id) { Some(o) if **o == m => o.clone(), _ => Rc::new(m) }).collect();
        // Quem saiu da janela ao vivo só por ser antigo continua na tela; quem sumiu do meio foi apagado.
        let (ids, oldest): (HashSet<&str>, i64) = (self.live.iter().map(|m| &*m.id).collect(), self.live.first().map_or(i64::MAX, |m| m.at));
        if full && (self.fresh || old.keys().any(|k| ids.contains(&**k))) {
            let mut slid: Vec<Rc<Msg>> = old.into_values().filter(|m| !ids.contains(&*m.id) && m.at < oldest).collect();
            slid.sort_by_key(|m| m.at);
            self.older.append(&mut slid);
        }
        if !std::mem::replace(&mut self.fresh, true) { self.more = full; }
    }
    /// Arruma a fila de mensagens, reaproveitando o que já foi medido.
    fn build(&mut self) {
        self.dirty = false;
        let ids: HashSet<&str> = self.live.iter().map(|m| &*m.id).collect();
        self.sent.retain(|m| !ids.contains(&*m.id));
        let mut all: Vec<Rc<Msg>> = self.older.iter().filter(|m| !ids.contains(&*m.id)).chain(&self.live).cloned().collect();
        all.sort_by_key(|m| m.at);
        all.extend(self.sent.iter().cloned());
        all.retain(|m| !self.gone.contains(&m.id));
        let mut old: HashMap<String, Row> = std::mem::take(&mut self.rows).into_iter().map(|r| (r.m.id.clone(), r)).collect();
        let mut prev: Option<(String, i64, Day)> = None;
        for m in all {
            let was = old.remove(&m.id);
            let (date, time) = match &was { Some(r) if r.m.at == m.at => (r.date, r.time.clone()), _ => text::clock(m.at) };
            let day = prev.as_ref().is_none_or(|p| p.2 != date);
            let first = day || prev.as_ref().is_none_or(|p| p.0 != m.uid || m.at - p.1 > GAP);
            prev = Some((m.uid.clone(), m.at, date));
            let (h, ok, parts) = match was {
                Some(r) => (r.h, r.ok && r.first == first && r.day == day && (Rc::ptr_eq(&r.m, &m) || r.m.text == m.text && r.m.att == m.att && r.m.reacts == m.reacts), r.parts.filter(|_| r.m.text == m.text)),
                None => (guess(&m, first, day, self.w), false, None),
            };
            self.rows.push(Row { m, date, time, day, first, parts, h, ok });
        }
    }
    fn msg(&self, mid: &str) -> Option<Rc<Msg>> { self.live.iter().chain(&self.older).chain(&self.sent).find(|m| m.id == mid).cloned() }
    fn stale(&mut self, mid: &str) { if let Some(r) = self.rows.iter_mut().find(|r| r.m.id == mid) { r.ok = false; } }
    /// Quem reagiu com o quê, já com o que acabei de clicar.
    fn reacts(&self, m: &Msg, me: &str) -> Vec<(&'static str, Vec<String>)> {
        if m.reacts.is_empty() && !self.toggles.keys().any(|k| k.0 == m.id) { return vec![]; }
        REACTS.iter().filter_map(|e| {
            let mut l = m.reacts.iter().find(|x| x.0 == *e).map(|x| x.1.clone()).unwrap_or_default();
            if let Some(&want) = self.toggles.get(&(m.id.clone(), e.to_string())) { if want != l.iter().any(|u| u == me) { if want { l.push(me.into()); } else { l.retain(|u| u != me); } } }
            (!l.is_empty()).then_some((*e, l))
        }).collect()
    }
    /// O banco confirmou a reação: já fica na mensagem (as antigas não chegam de novo sozinhas).
    fn settle(&mut self, mid: &str, emoji: &str, on: bool, me: &str) {
        for m in self.live.iter_mut().chain(&mut self.older).filter(|m| m.id == mid) {
            let l = m.reacts.iter().find(|x| x.0 == emoji);
            if l.is_some_and(|l| l.1.iter().any(|u| u == me)) == on { continue; }
            let m = Rc::make_mut(m);
            match m.reacts.iter_mut().find(|x| x.0 == emoji) { Some(l) if on => l.1.push(me.into()), Some(l) => l.1.retain(|u| u != me), None => m.reacts.push((emoji.into(), vec![me.into()])) }
            m.reacts.retain(|x| !x.1.is_empty());
        }
        self.dirty = true;
    }
}
/// Altura mais ou menos certa de quem ainda não foi medido (fica fora da tela até medir de verdade).
fn guess(m: &Msg, first: bool, day: bool, w: f32) -> f32 {
    let room = (w - 124.0).max(60.0);
    let lines: f32 = if m.text.is_empty() { 0.0 } else { m.text.split('\n').map(|l| (l.chars().count() as f32 * 7.2 / room).ceil().max(1.0)).sum() };
    let h = 2.0 + lines * 21.0 + m.att.as_ref().map_or(0.0, |a| 4.0 + files::size_of(a, room).1) + if m.reacts.is_empty() { 0.0 } else { 30.0 };
    let h = if first { 12.0 + (26.0 + h).max(46.0) } else { (2.0 + h).max(22.0) };
    if day { 38.0 + h } else { h }
}
/// Copia sem avisar (nos testes não encosta na área de transferência de quem está usando o PC).
fn copy(c: &Core, s: &str) { if c.quiet { crate::log(&format!("[copiar] {s}")); } else { os::copy_text(c.hwnd, s); } }
fn go_url(c: &Core, url: &str) { if c.quiet { crate::log(&format!("[abrir] {url}")); } else { os::open_url(url); } }
fn shift() -> bool { unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 } }

impl Chat {
    /// Desenha a conversa aberta (`c.target()`) dentro de `r`, com o cabeçalho.
    pub fn draw(&mut self, c: &mut Core, ui: &mut Ui, mut r: Rect) {
        self.shown = true;
        self.sync(c, ui);
        let Some(mut k) = self.now.take() else { return };
        let all = r;
        self.hot = self.ids.iter().find(|x| x.0 == ui.hot).map(|x| x.1.clone()).unwrap_or_default();
        self.ids.clear();
        if ui.inp.press && self.sel.as_ref().is_some_and(|s| ui.hot != id((&s.mid, "texto"))) { self.sel = None; }
        if let Some(s) = self.selected(&k).filter(|_| !ui.blocked()) { if ui.ctrl('C') { copy(c, &s); } }
        self.head(c, ui, &k, r.top(HEAD));
        let foot = r.bottom(self.foot(ui, &k, r.w));
        self.list(c, ui, &mut k, r);
        self.compose(c, ui, &mut k, foot);
        self.drop_hint(c, ui, all);
        self.now = Some(k);
    }
    /// O que fica por cima de tudo: imagem grande e a lista de emojis.
    pub fn overlay(&mut self, c: &mut Core, ui: &mut Ui) {
        if !self.shown { self.pick = None; }
        self.pick_list(c, ui);
        self.viewer(c, ui);
        self.zone.ok.set(std::mem::take(&mut self.shown) && !ui.blocked() && self.view.is_none());
    }
    /// Esc: fechou alguma coisa minha?
    pub fn escape(&mut self) -> bool {
        if self.view.is_some() { self.view = None; } else if self.pick.is_some() { self.pick = None; } else { return self.pop.close(); }
        true
    }
    /// O pedaço de mensagem que está selecionado.
    fn selected(&self, k: &Talk) -> Option<String> { let s = self.sel.as_ref().filter(|s| s.a != s.b)?; k.msg(&s.mid)?.text.get(s.a.min(s.b)..s.a.max(s.b)).map(str::to_string) }
    fn find(&mut self, t: &Target) -> Option<&mut Talk> { self.now.iter_mut().chain(&mut self.kept).find(|k| k.t == *t).map(|k| &mut **k) }

    /// Trocou de conversa: guarda a que estava aberta e começa a ouvir a outra.
    fn sync(&mut self, c: &mut Core, ui: &mut Ui) {
        let t = c.target();
        if self.now.as_ref().map(|k| &k.t) != t.as_ref() {
            if let Some(mut k) = self.now.take() { k.rest(); self.kept.insert(0, k); }
            let mut k = t.map(|t| match self.kept.iter().position(|k| k.t == t) { Some(i) => self.kept.remove(i), None => Box::new(Talk::new(t)) });
            let mut n = 0;
            self.kept.retain(|k| { n += 1; n <= KEEP || k.busy() });
            if let Some(k) = &mut k {
                k.key = serial();
                let (bus, key) = (c.bus.clone(), k.key);
                k.sub = Some(c.db.watch_chat(&k.t, Box::new(move |r| bus.send(move |sp, _| if let Some(k) = sp.chat.now.as_mut().filter(|k| k.key == key) { k.on_live(r); }))));
            }
            self.now = k;
            ui.forget(list_id());
            (self.sel, self.pick) = (None, None);
            self.pop.close();
        }
        let none = BTreeMap::new();
        let names = match self.now.as_ref().map(|k| &k.t) { Some(Target::Channel { gid, .. }) => c.group(gid).map_or(&none, |g| &g.names), _ => &none };
        if *names != self.names {   // entrou gente, trocaram de nick ou mudou o grupo
            self.names = names.clone();
            self.nicks = Rc::new(text::nicks(&self.names));
            if let Some(k) = &mut self.now { for r in &mut k.rows { (r.parts, r.ok) = (None, false); } }
        }
    }

    // ---------------- cabeçalho ----------------
    fn other(&self, c: &Core, did: &str) -> (String, String) { c.dms.iter().find(|d| d.id == did).map_or_else(|| (String::new(), "Alguém".into()), |d| c.dm_other(d)) }
    fn head(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, r: Rect) {
        let t = ui.th;
        let mut r = r.pad(16.0, 0.0, 10.0, 0.0);
        if let Target::Channel { .. } = k.t {
            let on = c.prefs.flag("membros", true);
            let b = r.right(36.0).mid(36.0, 36.0);
            if on { ui.g.fill(b, 9.0, t.panel3); }
            if ui.icon_button(id("mostrar membros"), b, "members", 20.0, if on { t.text } else { t.muted }, t.text, t.panel3, 9.0, if on { "Esconder os membros do grupo" } else { "Mostrar os membros do grupo" }).click { c.prefs.set("membros", !on); }
            r.right(10.0);
        }
        let f = head(18.0);
        match &k.t {
            Target::Channel { cid, .. } => {
                ui.g.icon("hash", rect(r.x, r.cy() - 10.0, 20.0, 20.0), t.faint);
                r.left(30.0);
                let name = c.channel(cid).map_or(String::new(), |c| c.name.clone());
                ui.label(r, &name, f, t.text);
            }
            Target::Dm(did) => {
                let (uid, name) = self.other(c, did);
                let at = c.place(&uid);
                let st = c.shown_status(&uid, at.as_ref());
                let known = !c.no_presence;
                kit::avatar_dot(c, ui, &uid, &name, rect(r.x, r.cy() - 14.0, 28.0, 28.0), known.then_some(st), t.panel);
                r.left(38.0);
                kit::name(c, ui, &uid, &name, f, r.x, r.cy(), r.w, t.text);
            }
        }
    }

    // ---------------- lista ----------------
    /// O que vem antes da primeira mensagem: o aviso de que tem mais, ou a abertura da conversa. Devolve a altura.
    fn top(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, r: Rect, draw: bool) -> f32 {
        let t = ui.th;
        if k.more {
            let s = if k.loading { "Carregando mensagens antigas…" } else if k.retry.is_some() { "Não consegui buscar as mensagens antigas. Já tento de novo." } else { "Role para cima para ver mensagens antigas" };
            if draw { ui.label_mid(rect(r.x + 16.0, r.y + 18.0, r.w - 32.0, 19.0), s, txt(13.0), t.faint); }
            return 55.0;
        }
        let mut b = r.pad(20.0, 28.0, 20.0, 0.0);
        let f = head(28.0);
        let (uid, title, text, pic) = match &k.t {
            Target::Dm(d) => { let (uid, n) = self.other(c, d); let s = format!("Este é o começo da sua conversa privada com @{n}. Só vocês dois veem estas mensagens."); (uid, n, s, 68.0) }
            Target::Channel { cid, .. } => { let n = c.channel(cid).map_or("", |c| &c.name); (String::new(), format!("Bem-vindo a #{n}!"), format!("Este é o começo do canal #{n}."), 56.0) }
        };
        let th = if uid.is_empty() { ui.edit_height(&title, f, b.w) } else { 34.0 };
        let ph = ui.edit_height(&text, BODY, b.w);
        if draw {
            let p = rect(b.x, b.y, pic, pic);
            b.y += pic + 14.0;
            if uid.is_empty() { ui.g.fill(p, 16.0, t.panel3); ui.g.icon("hash", p.mid(34.0, 34.0), t.text); ui.para(b, &title, f, t.text); }
            else { kit::avatar(c, ui, &uid, &title, p); kit::name(c, ui, &uid, &title, f, b.x, b.y + th / 2.0, b.w, t.text); }
            b.y += th + 4.0;
            ui.para(b, &text, BODY, t.muted);
        }
        28.0 + pic + 14.0 + th + 4.0 + ph + 6.0
    }
    fn list(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk, view: Rect) {
        let (t, lid) = (ui.th, list_id());
        let v = rect(view.x, view.y, view.w - 10.0, view.h);   // a barra de rolagem fica ao lado das mensagens
        if !k.loaded || !k.error.is_empty() {
            let s = if k.error.is_empty() { "Carregando mensagens…" } else { &k.error };
            ui.para_mid(rect(v.x + 16.0, v.y + 18.0, v.w - 32.0, 60.0), s, txt(13.0), t.faint);
            return;
        }
        if k.w != v.w || k.scale != ui.g.scale { (k.w, k.scale) = (v.w, ui.g.scale); for r in &mut k.rows { r.ok = false; } }
        // Mudou alguma coisa em cima do que estou lendo: a tela anda junto, para nada pular.
        let top = self.top(c, ui, k, rect(v.x, 0.0, v.w, 0.0), false);
        if k.dirty || top != k.top_h {
            if k.dirty { k.build(); }
            k.top_h = top;
            let mut p = top;
            let was: HashMap<&str, f32> = k.seen.iter().map(|x| (&*x.0, x.1)).collect();
            let mut d = 0.0;
            for r in &k.rows { if let Some(o) = was.get(&*r.m.id) { d = p - o - k.y; break; } p += r.h; }
            if !k.end && d != 0.0 { let tall = top + k.rows.iter().map(|r| r.h).sum::<f32>() + 16.0; ui.scroll_fix(lid, d, tall, v.h); }
        }
        let mut tall = top + k.rows.iter().map(|r| r.h).sum::<f32>() + 16.0;
        if k.end && (tall != k.tall || v.h != k.view_h) { ui.scroll_to(lid, tall - v.h, false); }
        for (key, d) in [(VK_PRIOR, -0.9), (VK_NEXT, 0.9)] { if !ui.blocked() && ui.key(key) { let y = ui.scroll_pos(lid).0; ui.scroll_to(lid, y + v.h * d, true); } }
        let (at, wheel) = (ui.scroll_pos(lid).0, ui.inp.wheel);
        let mut y = ui.scroll(lid, view, tall);
        let (to, max) = ui.scroll_pos(lid);
        if wheel != 0.0 && to != at { self.pick = None; }
        k.end = max - to < 80.0;
        // Mede de verdade só o que aparece (e um pouco em volta).
        let (y0, before, pinned) = (y, tall, y >= max - 1.0);
        for _ in 0..8 {
            let (mut p, mut again) = (top, false);
            for i in 0..k.rows.len() {
                let h = k.rows[i].h;
                if !k.rows[i].ok && p + h > y - 400.0 && p < y + v.h + 400.0 {
                    let n = self.lay(c, ui, k, i, v.w, None).h;
                    (k.rows[i].h, k.rows[i].ok) = (n, true);
                    if n != h { again = true; if p < y { y += n - h; } }
                }
                p += k.rows[i].h;
            }
            tall = p + 16.0;
            if pinned { y = (tall - v.h).max(0.0); }
            if !again { break; }
        }
        if tall != before && to >= max - 0.5 { ui.scroll_to(lid, tall - v.h, !pinned); }
        y = ui.scroll_fix(lid, if pinned { 0.0 } else { y - y0 }, tall, v.h);
        (k.y, k.tall, k.view_h) = (y, tall, v.h);
        if y < 120.0 && k.more && k.fresh && !k.loading && k.retry.is_none_or(|t| t <= ui.now) { self.load_older(c, k); }
        if let Some(t) = k.retry { ui.after(t.saturating_duration_since(ui.now)); }

        let mut p = v.y - y;
        if p + top > v.y { self.top(c, ui, k, rect(v.x, p, v.w, top), true); }
        p += top;
        k.seen.clear();
        for i in 0..k.rows.len() {
            if p >= v.b() { break; }
            let h = k.rows[i].h;
            if p + h > v.y { self.row(c, ui, k, i, p, v); k.seen.push((k.rows[i].m.id.clone(), p - v.y)); }
            p += h;
        }
        ui.scrolled(lid, view);
    }
    fn load_older(&mut self, c: &Core, k: &mut Talk) {
        let Some(doc) = k.older.first().or(k.live.first()).and_then(|m| m.doc.clone()) else { return };
        (k.loading, k.retry) = (true, None);
        let (db, t, key) = (c.db.clone(), k.t.clone(), k.key);
        c.go(async move { db.older(&t, &doc).await }, move |sp, ui, r| {
            let Some(k) = sp.chat.now.as_mut().filter(|k| k.key == key) else { return };
            (k.loading, k.dirty) = (false, true);
            match r {
                Ok(l) => { k.more = l.len() >= PAGE as usize; k.older.splice(0..0, l.into_iter().map(Rc::new)); }
                Err(e) => { crate::log(&format!("[mensagens antigas] {} {}", e.code, e.msg)); k.retry = Some(ui.now + Duration::from_secs(5)); }
            }
        });
    }

    // ---------------- uma mensagem ----------------
    /// Nome atual de quem mandou (o do grupo ou o da conversa privada; senão, o que veio na mensagem).
    fn author(&self, c: &Core, k: &Talk, uid: &str, or: &str) -> String {
        let n = match &k.t { Target::Dm(d) => c.dms.iter().find(|x| x.id == *d).and_then(|d| d.names.get(uid)), Target::Channel { .. } => self.names.get(uid) };
        kit::clean(n.filter(|n| !n.is_empty()).map_or(or, |n| n))
    }
    fn lay(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk, i: usize, w: f32, hot: Option<usize>) -> Lay {
        let t = ui.th;
        let r = &mut k.rows[i];
        let parts = r.parts.get_or_insert_with(|| Rc::new(text::parse(&r.m.text, &self.nicks, c.uid()))).clone();
        let (m, first) = (r.m.clone(), r.first);
        let room = (w - 124.0).max(60.0);   // 8 + 60 de um lado, 48 + 8 do outro
        let top = if r.day { 38.0 } else { 0.0 } + if first { 12.0 } else { 0.0 };
        let mut y = top + if first { 26.0 } else { 2.0 };
        let mut o = Lay { top, text: None, att: None, link: None, reacts: vec![], add: None, h: 0.0 };
        if !m.text.is_empty() {
            let blue = t.text.mix(hex(0x4ea8ff), 0.55);
            let spans: Vec<Span> = parts.list.iter().enumerate().map(|(j, p)| match p.what { What::Link(_) => Span { from: p.from, to: p.to, color: blue, weight: 400, under: hot == Some(j), pad: 0.0 }, What::At { .. } => Span { from: p.from, to: p.to, color: t.text, weight: 600, under: false, pad: 2.0 } }).collect();
            let x = ui.g.rich(&m.text, BODY, room, Wrap::Many, &spans);
            let h = x.h;
            o.text = Some((x, y));
            y += h;
        }
        if let Some(a) = &m.att { y += 4.0; let (w, h) = files::size_of(a, room); let h = self.direct_h(c, ui, k, &m, w).unwrap_or(h); o.att = Some(rect(0.0, y, w, h)); y += h; }
        else if let Some(u) = parts.list.iter().find_map(|p| match &p.what { What::Link(u) => Some(u), _ => None }) { if let Some(l) = self.links.lay(c, ui, u, y + 6.0, room) { y = l.r.b(); o.link = Some(l); } }
        let l = k.reacts(&m, c.uid());
        if !l.is_empty() {
            y += 4.0;
            let mut x = 0.0;
            let mut put = |w: f32| { if x > 0.0 && x + w > room { x = 0.0; y += 30.0; } let r = rect(x, y, w, 26.0); x += w + 4.0; r };
            for (e, who) in l { let ew = ui.width(e, txt(15.0)); let w = 21.0 + ew + ui.width(&who.len().to_string(), txt(13.0).w(600)); o.reacts.push((put(w), ew, e, who)); }
            o.add = Some(put(27.0));
            y += 26.0;
        }
        o.h = ui.g.snap((y + 2.0).max(top + if first { 46.0 } else { 22.0 }));
        o
    }
    fn hit(&mut self, ui: &mut Ui, key: Id, r: Rect, label: &str, mid: &str) -> Resp { self.ids.push((key, mid.into())); ui.hit_as(key, r, label) }
    fn row(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk, i: usize, y: f32, v: Rect) {
        let t = ui.th;
        let m = k.rows[i].m.clone();
        let mid = &*m.id;
        let me = c.uid().to_string();
        let open = self.pick.as_ref().is_some_and(|p| p.mid == mid);
        let on = self.hot == mid || open;
        let part = |j: usize| id((mid, "parte", j));
        let n = k.rows[i].parts.as_ref().map_or(0, |p| p.list.len());
        let l = self.lay(c, ui, k, i, v.w, (0..n).find(|j| ui.hot == part(*j)));
        if l.h != k.rows[i].h { k.rows[i].ok = false; ui.after(Duration::ZERO); }   // um cartão mudou de tamanho
        let r = &k.rows[i];
        let (parts, first, day, date, time) = (r.parts.clone().unwrap_or_default(), r.first, r.day, r.date, r.time.clone());
        if day {
            let s = text::day_label(date, now_ms());
            let q = rect(v.x + 20.0, y + 20.0, v.w - 40.0, 18.0);
            let w = ui.label_mid(q, &s, txt(12.5).w(600), t.faint);
            let (cy, side) = (ui.g.snap(q.cy()), (q.w - w) / 2.0 - 12.0);
            for x in [q.x, q.r() - side] { ui.g.fill(rect(x, cy, side, 1.0), 0.0, t.line); }
        }
        let b = rect(v.x + 8.0, y + l.top, v.w - 16.0, l.h - l.top);
        self.hit(ui, id((mid, "linha")), b, "", mid);
        if parts.me && m.uid != me { ui.g.fill(b, 8.0, t.warn.a(0.11)); } else if on { ui.g.fill(b, 8.0, t.text.a(0.035)); }
        let x = b.x + 60.0;
        if first {
            let name = self.author(c, k, &m.uid, &m.name);
            let a = rect(b.x + 12.0, b.y + 7.0, 36.0, 36.0);
            let p = self.hit(ui, id((mid, "foto")), a, "", mid);
            kit::avatar(c, ui, &m.uid, &name, a);
            let w = kit::name(c, ui, &m.uid, &name, BODY.w(600), x, b.y + 15.5, (v.w - 184.0).max(60.0), t.text);
            let nr = rect(x, b.y + 5.0, w, 21.0);
            let q = self.hit(ui, id((mid, "nome")), nr, &name, mid);
            for (p, r) in [(p, a), (q, nr)] { ui.hand(&p); if p.click { c.open_card(&m.uid, &name, r, false); } }
            if q.hover { let y = ui.g.snap(nr.y + 18.0); ui.g.fill(rect(nr.x, y, w, 1.0), 0.0, t.text); }
            let tr = rect(x + w + 8.0, b.y + 6.0, 40.0, 21.0);
            let w = ui.label(tr, &time, txt(12.0), t.faint);
            let p = self.hit(ui, id((mid, "hora")), rect(tr.x, tr.y, w, tr.h), "", mid);
            if p.hover { ui.tip(&p, &text::full_date(m.at), Side::Above); }
        } else if on {
            let q = rect(b.x, b.y + 4.0, 60.0, 17.0);
            ui.label_mid(q, &time, txt(11.0), t.faint);
            let p = self.hit(ui, id((mid, "hora")), q.mid(34.0, 17.0), "", mid);
            if p.hover { ui.tip(&p, &text::full_date(m.at), Side::Above); }
        }
        if let Some((tx, ty)) = &l.text { self.words(c, ui, &m, &parts, tx, (x, y + ty)); }
        if let Some(a) = l.att { self.attachment(c, ui, k, &m, a.shift(x, y)); }
        if let Some(a) = &l.link { self.link_card(c, ui, &m, a, x, y); }
        for (q, ew, e, who) in &l.reacts {
            let q = q.shift(x, y);
            let p = self.hit(ui, id((mid, "reação", *e)), q, e, mid);
            let mine = who.contains(&me);
            ui.hand(&p);
            ui.g.fill(q, 8.0, t.panel3);
            if mine { ui.g.ring(q, 8.0, 1.5, t.accent); }
            ui.label(rect(q.x + 8.0, q.y, ew + 2.0, q.h), e, txt(15.0), t.text);
            ui.label(rect(q.x + 13.0 + ew, q.y, 60.0, q.h), &who.len().to_string(), txt(13.0).w(600), if mine || p.hover { t.text } else { t.muted });
            if p.hover {
                let names: Vec<String> = who.iter().map(|u| if *u == me { "Você".into() } else { self.author(c, k, u, "Alguém") }).collect();
                ui.tip(&p, &wrap_tip(&format!("{} {} com {e}", names.join(", "), if who.len() == 1 && !mine { "reagiu" } else { "reagiram" })), Side::Above);
            }
            if p.click { self.react(c, k, mid, e); }
        }
        if let Some(q) = l.add.filter(|_| on && !m.pending) {
            let (q, key) = (q.shift(x, y), id((mid, "mais reação")));
            self.ids.push((key, mid.into()));
            ui.g.fill(q, 8.0, t.panel3);
            if ui.icon_button(key, q, "smile", 15.0, t.muted, t.text, t.panel3, 8.0, "Reagir").click { self.pick = Some(Pick { mid: mid.into(), at: q }); }
        }
        // Botões que aparecem ao passar o mouse
        let mine = m.uid == me || matches!(&k.t, Target::Channel { gid, .. } if c.owner(gid));
        if on && !m.pending {
            let w = if mine { 60.0 } else { 32.0 };
            let b = rect(b.r() - 10.0 - w, b.y - 12.0, w, 30.0);
            self.hit(ui, id((mid, "barra")), b, "", mid);
            ui.g.fill(b, 9.0, t.panel3);
            ui.g.halo(b, 9.0, 1.0, t.line2);
            let mut q = b.inset(2.0);
            let (r, key) = (q.left(28.0), id((mid, "reagir")));
            self.ids.push((key, mid.into()));
            if ui.icon_button(key, r, "smile", 16.0, t.muted, t.text, t.hover(), 7.0, "Reagir").click { self.pick = Some(Pick { mid: mid.into(), at: r }); }
            if mine {
                let key = id((mid, "apagar"));
                self.ids.push((key, mid.into()));
                if ui.icon_button(key, q, "trash", 15.0, t.muted, t.text, t.hover(), 7.0, "Apagar mensagem (Shift + clique apaga sem perguntar)").click { self.remove(c, k.t.clone(), &m, shift()); }
            }
        }
        if ui.inp.right && self.hot == mid && !ui.blocked() {
            let over = (0..n).find(|j| ui.hot == part(*j)).and_then(|j| match &parts.list[j].what { What::Link(u) => Some(u.clone()), _ => None });
            self.menu(c, ui, k, &m, over, mine);
        }
    }
    /// O texto: links, menções e seleção com o mouse.
    fn words(&mut self, c: &mut Core, ui: &mut Ui, m: &Msg, parts: &Parts, tx: &Text, (x, y): (f32, f32)) {
        let t = ui.th;
        let p = self.hit(ui, id((&m.id, "texto")), rect(x, y, tx.w + 6.0, tx.h), &m.text, &m.id);
        if p.hover || p.down { ui.cursor = Cursor::Text; }
        if p.press || p.down {
            let (mx, my) = ui.mouse();
            let i = from16(&m.text, tx.at(mx - x, my - y).0);
            if p.press {
                let (a, b) = match ui.inp.clicks { 2 => word_at(&m.text, i), 3 => (0, m.text.len()), _ => (i, i) };
                self.sel = Some(Sel { mid: m.id.clone(), a, b, words: ui.inp.clicks > 1 });
            } else if let Some(s) = self.sel.as_mut().filter(|s| s.mid == m.id && !s.words) { s.b = i; }
        }
        for (j, q) in parts.list.iter().enumerate() {
            let (key, mut got) = (id((&*m.id, "parte", j)), Resp::default());
            let boxes: Vec<Rect> = tx.boxes(to16(&m.text, q.from), to16(&m.text, q.to)).into_iter().map(|b| b.shift(x, y)).collect();
            for b in &boxes { let p = self.hit(ui, key, *b, &m.text[q.from..q.to], &m.id); if got.id == 0 || b.has(ui.mouse()) { got = p; } }
            ui.hand(&got);
            match &q.what {
                What::Link(u) => { if got.hover && c.menu.is_none() { ui.tip(&got, &wrap_tip(u), Side::Below); } if got.click || got.middle { go_url(c, u); } }
                What::At { uid, name, me } => {
                    let back = if *me { t.warn.a(0.32) } else { t.accent.a(if got.hover { 0.34 } else { 0.18 }) };
                    for b in &boxes { ui.g.fill(rect(b.x, b.y + 1.0, b.w, b.h - 2.0), 4.0, back); }
                    if got.click { c.open_card(uid, name, got.r, false); }
                }
            }
        }
        if let Some(s) = self.sel.as_ref().filter(|s| s.mid == m.id && s.a != s.b && s.a.max(s.b) <= m.text.len()) {
            let (a, b) = (s.a.min(s.b), s.a.max(s.b));
            if m.text.get(a..b).is_some() { for q in tx.boxes(to16(&m.text, a), to16(&m.text, b)) { ui.g.fill(q.shift(x, y), 2.0, t.text.a(0.24)); } }
        }
        ui.g.put(tx, x, y, if m.pending { t.muted } else { t.text });
    }
    fn menu(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, m: &Rc<Msg>, link: Option<String>, mine: bool) {
        let mut l = vec![];
        if let Some(s) = self.selected(k).filter(|_| self.sel.as_ref().is_some_and(|s| s.mid == m.id)) { l.push(dialogs::Item::new("file", "Copiar seleção", move |sp, _| copy(&sp.c, &s))); }
        if !m.text.is_empty() { let s = m.text.clone(); l.push(dialogs::Item::new("file", "Copiar texto", move |sp, _| copy(&sp.c, &s))); }
        if let Some(u) = link { let v = u.clone(); l.push(dialogs::Item::new("popout", "Abrir link", move |sp, _| go_url(&sp.c, &v))); l.push(dialogs::Item::new("link", "Copiar link", move |sp, _| copy(&sp.c, &u))); }
        self.att_menu(k, m, &mut l);
        if !m.pending {
            let (mid, at) = (m.id.clone(), ui.mouse());
            l.push(dialogs::Item::new("smile", "Reagir", move |sp, _| sp.chat.pick = Some(Pick { mid, at: rect(at.0, at.1, 1.0, 1.0) })));
            if mine { let (t, m) = (k.t.clone(), m.clone()); l.push(dialogs::Item::line()); l.push(dialogs::Item::new("trash", "Apagar mensagem", move |sp, _| sp.chat.remove(&mut sp.c, t, &m, shift())).danger()); }
        }
        if !l.is_empty() { c.menu = None; c.toggle_menu(dialogs::Menu { items: l, at: ui.mouse(), up: false, from: 0, w: 0.0 }); }
    }

    // ---------------- apagar ----------------
    fn remove(&self, c: &mut Core, t: Target, m: &Rc<Msg>, now: bool) {
        let m = m.clone();
        if now { return c.then(move |sp, _| sp.chat.erase(&mut sp.c, t, &m)); }
        let mut a = dialogs::Ask::default();
        (a.title, a.text, a.ok, a.danger) = ("Apagar mensagem?".into(), if let Target::Dm(_) = t { "Ela some para vocês dois." } else { "Ela some para todo mundo do grupo." }.into(), "Apagar", true);
        a.run = Some(Rc::new(move |c, _| { c.ask = None; let (t, m) = (t.clone(), m.clone()); c.then(move |sp, _| sp.chat.erase(&mut sp.c, t, &m)); }));
        c.ask(a);
    }
    /// Some na hora; volta se o banco recusar.
    fn erase(&mut self, c: &mut Core, t: Target, m: &Rc<Msg>) {
        let Some(k) = self.find(&t) else { return };
        k.gone.insert(m.id.clone());
        k.dirty = true;
        let (db, t2, m) = (c.db.clone(), t.clone(), (**m).clone());
        c.go(async move { (db.remove(&t2, &m).await, m.id, m.att) }, move |sp, _, (r, mid, att)| {
            if let (Ok(()), Some(a)) = (&r, att) { sp.c.big.unshare(&a.fid); }
            if let Some(k) = sp.chat.find(&t) { if r.is_ok() { k.older.retain(|x| x.id != mid); k.sent.retain(|x| x.id != mid); } else { k.gone.remove(&mid); } k.dirty = true; }
            if let Err(e) = r { sp.c.toast(group_err(&e, "Não consegui apagar a mensagem"), Tone::Err); }
        });
    }

    // ---------------- reações ----------------
    fn react(&mut self, c: &Core, k: &mut Talk, mid: &str, emoji: &str) {
        let Some(m) = k.msg(mid) else { return };
        let on = !k.reacts(&m, c.uid()).iter().any(|x| x.0 == emoji && x.1.iter().any(|u| u == c.uid()));
        k.stale(mid);
        // Clicou de novo antes da resposta: só anota; quando ela chegar, manda o que faltar.
        if let Some(t) = k.toggles.get_mut(&(mid.into(), emoji.into())) { *t = on; return; }
        k.toggles.insert((mid.into(), emoji.into()), on);
        Self::ask_react(c, k.t.clone(), mid.into(), emoji.into(), on);
    }
    fn ask_react(c: &Core, t: Target, mid: String, emoji: String, on: bool) {
        let (db, a) = (c.db.clone(), (t.clone(), mid.clone(), emoji.clone()));
        c.go(async move { db.react(&a.0, &a.1, &a.2, on).await }, move |sp, _, r| {
            let me = sp.c.uid().to_string();
            let Some(k) = sp.chat.find(&t) else { return };
            k.stale(&mid);
            let key = (mid.clone(), emoji.clone());
            let want = k.toggles.get(&key).copied().unwrap_or(on);
            match r {
                Err(e) => { k.toggles.remove(&key); sp.c.toast(group_err(&e, "Não consegui reagir"), Tone::Err); }
                Ok(()) if want != on => Self::ask_react(&sp.c, t, mid, emoji, want),
                Ok(()) => { k.toggles.remove(&key); k.settle(&mid, &emoji, on, &me); }
            }
        });
    }
    /// Os oito emojis, em cima do botão que abriu.
    fn pick_list(&mut self, c: &mut Core, ui: &mut Ui) {
        let Some(p) = &self.pick else { return };
        let (w, h) = (REACTS.len() as f32 * 40.0 + 8.0, 48.0);
        let y = if p.at.y - h - 6.0 >= 8.0 { p.at.y - h - 6.0 } else { p.at.b() + 6.0 };
        let r = rect((p.at.r() - w).min(ui.win.w - w - 8.0).max(8.0), y.min(ui.win.h - h - 8.0), w, h);
        let r = rect(ui.g.snap(r.x), ui.g.snap(r.y), w, h);
        if ui.inp.press && !r.has(ui.mouse()) { self.pick = None; return; }
        let mid = p.mid.clone();
        let Some(m) = self.now.as_ref().and_then(|k| k.msg(&mid)) else { self.pick = None; return };
        let (t, me) = (ui.th, c.uid().to_string());
        let mine: Vec<&str> = self.now.as_ref().map(|k| k.reacts(&m, &me)).unwrap_or_default().into_iter().filter(|x| x.1.contains(&me)).map(|x| x.0).collect();
        still(ui, id("emojis"), r);
        kit::float(ui, r, 12.0, t.line2);
        for (i, e) in REACTS.iter().enumerate() {
            let q = rect(r.x + 5.0 + i as f32 * 40.0, r.y + 5.0, 38.0, 38.0);
            let p = ui.hit_as(id(("emoji", i)), q, &format!("reagir {e}"));
            ui.hand(&p);
            if mine.contains(e) { ui.g.fill(q, 8.0, t.accent.a(0.22)); } else if p.hover { ui.g.fill(q, 8.0, t.panel2); }
            ui.label_mid(q, e, txt(21.0), t.text);
            if p.click { self.pick = None; if let Some(mut k) = self.now.take() { self.react(c, &mut k, &mid, e); self.now = Some(k); } }
        }
    }
}
/// Lista flutuante: a roda do mouse em cima dela não mexe no que está embaixo.
fn still(ui: &mut Ui, key: Id, r: Rect) { ui.hit(key, r); ui.scroll(key, r, 0.0); ui.scrolled(key, r); }
/// Dica comprida quebrada em linhas de umas 60 letras.
fn wrap_tip(s: &str) -> String {
    let (mut o, mut n) = (String::new(), 0);
    for c in s.chars().take(300) { if n >= 60 && (c == ' ' || n >= 80) { o.push('\n'); n = 0; if c == ' ' { continue; } } o.push(c); n += 1; }
    if s.chars().count() > 300 { o.push('…'); }
    o
}
