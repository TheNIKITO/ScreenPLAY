//! Janelinhas de pergunta (criar grupo, convite, apagar…), menus e avisos.
use super::*;
use crate::{data::Channel, picture};
use std::rc::Rc;

pub struct Input { pub label: &'static str, pub hint: &'static str, pub max: usize, /** código de convite: maiúsculas, no meio */ pub code: bool }
pub enum Body { None, /** mostra o código para copiar */ Invite(String), /** foto do grupo */ Photo { gid: String, photo: Pic } }
pub type Run = Rc<dyn Fn(&mut Core, &str)>;
pub struct Ask {
    pub title: String, pub text: String, pub input: Option<Input>, pub value: String, pub body: Body, pub ok: &'static str, pub danger: bool, pub cancel: bool, pub busy_text: &'static str,
    /// O que fazer no OK (recebe o que foi escrito); normalmente termina em `ask_go`. `None` = só fecha.
    pub run: Option<Run>,
    pub busy: bool, pub msg: String, pub err: bool, fresh: bool, serial: u64,
}
impl Default for Ask { fn default() -> Ask { Ask { title: String::new(), text: String::new(), input: None, value: String::new(), body: Body::None, ok: "OK", danger: false, cancel: true, busy_text: "", run: None, busy: false, msg: String::new(), err: false, fresh: true, serial: 0 } } }

#[derive(Default)]
pub struct Item { pub icon: &'static str, pub dot: Option<St>, pub label: String, pub sub: &'static str, pub danger: bool, pub sel: bool, /** `None` = risquinho separando */ pub run: Option<Later> }
impl Item {
    pub fn new(icon: &'static str, label: impl Into<String>, run: impl FnOnce(&mut Sp, &mut Ui) + 'static) -> Item { Item { icon, label: label.into(), run: Some(Box::new(run)), ..Default::default() } }
    pub fn danger(mut self) -> Item { self.danger = true; self }
    pub fn line() -> Item { Item::default() }
}
pub struct Menu { pub items: Vec<Item>, /** canto de cima (ou de baixo, se `up`) */ pub at: (f32, f32), pub up: bool, /** quem abriu: clicar nele de novo fecha */ pub from: Id, pub w: f32 }

impl Core {
    pub fn ask(&mut self, mut a: Ask) { self.menu = None; self.serial += 1; a.serial = self.serial; self.ask = Some(a); }
    /// Enquanto `f` roda a janelinha fica ocupada; deu certo, ela fecha e `done` continua. Deu errado, mostra o motivo.
    pub fn ask_go<T: Send + 'static>(&mut self, f: impl Future<Output = Res<T>> + Send + 'static, done: impl FnOnce(&mut Sp, &mut Ui, T) + Send + 'static) {
        let Some(a) = self.ask.as_mut() else { return };
        (a.busy, a.msg, a.err) = (true, a.busy_text.into(), false);
        let serial = a.serial;
        self.go(f, move |sp, ui, r| {
            let mine = sp.c.ask.as_mut().filter(|a| a.serial == serial);
            match (r, mine) {
                (Ok(v), m) => { if m.is_some() { sp.c.ask = None; } done(sp, ui, v); }
                (Err(e), Some(a)) => (a.busy, a.msg, a.err, a.fresh) = (false, group_err(&e, ""), true, true),   // `fresh`: o cursor volta para o campo
                (Err(e), None) => sp.c.toast(group_err(&e, ""), Tone::Err),
            }
        });
    }
    pub fn toggle_menu(&mut self, m: Menu) { if m.from != 0 && self.menu.as_ref().is_some_and(|o| o.from == m.from) { self.menu = None; } else { self.menu = Some(m); } }
    /// Janela de escolher arquivos (em outra thread, para o app não congelar).
    pub fn pick(&self, title: &'static str, kinds: &'static [(&'static str, &'static str)], many: bool, done: impl FnOnce(&mut Sp, &mut Ui, Vec<PathBuf>) + Send + 'static) {
        let (bus, owner) = (self.bus.clone(), self.hwnd);
        std::thread::spawn(move || { let f = os::pick(owner, title, kinds, many); if !f.is_empty() { bus.send(move |sp, ui| done(sp, ui, f)); } });
    }
    /// Escolhe uma foto e devolve o quadrado pronto para guardar.
    pub fn pick_photo(&self, done: impl FnOnce(&mut Sp, &mut Ui, String) + Send + 'static) {
        self.pick("Escolher foto", &[("Imagens", "*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp")], false, move |sp, _, files| {
            let bus = sp.c.bus.clone();
            std::thread::spawn(move || {
                let ok = std::fs::metadata(&files[0]).is_ok_and(|m| m.len() <= 25 << 20);
                let url = ok.then(|| std::fs::read(&files[0]).ok()).flatten().and_then(|b| { let (w, h) = picture::size(&b)?; let s = w.min(h) as f32; picture::avatar(&b, (w as f32 - s) / 2.0, (h as f32 - s) / 2.0, s) });
                bus.send(move |sp, ui| match url { Some(u) => done(sp, ui, u), None => sp.c.toast("Não consegui abrir essa imagem. Tente outra (PNG, JPG, WEBP ou GIF).", Tone::Err) });
            });
        });
    }

    // ---------------- grupos ----------------
    pub fn ask_create_group(&mut self) {
        let value = if self.nick().is_empty() { String::new() } else { format!("Grupo de {}", self.nick()) };
        self.ask(Ask {
            title: "Criar um grupo".into(), text: "É o cantinho seu e dos seus amigos. Já vem com um canal de texto e uma sala de transmissão — depois é só mandar o convite.".into(),
            input: Some(Input { label: "Nome do grupo", hint: "", max: 40, code: false }), value, ok: "Criar grupo", busy_text: "Criando…",
            run: Some(Rc::new(|c, v| { let (db, v) = (c.db.clone(), v.to_string()); c.ask_go(async move { db.create_group(&v).await }, |sp, _, gid| { sp.c.want_group(&gid); sp.c.toast_for("Grupo criado! Pra chamar os amigos, clique no nome do grupo → “Convidar pessoas”.", Tone::Info, 6000); }); })), ..Default::default()
        });
    }
    pub fn ask_join_group(&mut self) {
        self.ask(Ask {
            title: "Entrar num grupo".into(), text: "Cole o código de convite que seu amigo mandou.".into(), input: Some(Input { label: "Código de convite", hint: "Ex.: K7P2QX9M", max: 8, code: true }), ok: "Entrar", busy_text: "Entrando…",
            run: Some(Rc::new(|c, v| {
                let (db, v) = (c.db.clone(), v.to_string());
                c.ask_go(async move { db.join_group(&v).await.map_err(|e| if e.is("permission-denied") { Error::new("texto", "Esse convite não vale mais. Peça um novo para quem te convidou.") } else { e }) }, |sp, _, (gid, name, already)| {
                    sp.c.want_group(&gid);
                    sp.c.toast(if already { format!("Você já está no grupo “{name}”.") } else { format!("Você entrou no grupo “{name}”!") }, Tone::Info);
                    if !already { sp.c.sfx(Sfx::Join); }
                });
            })), ..Default::default()
        });
    }
    pub fn show_invite(&mut self, gid: &str, code: Option<String>) {
        let Some(g) = self.group(gid) else { return };
        let (title, code) = (format!("Convidar amigos para {}", g.name), code.unwrap_or_else(|| g.invite.clone()));
        self.ask(Ask { title, text: "Mande este código. No ScreenPLAY, a pessoa clica em “Entrar com convite” (no topo, ao lado dos grupos) e cola o código.".into(), body: Body::Invite(code), ok: "Pronto", cancel: false, ..Default::default() });
    }
    pub fn ask_group_settings(&mut self, gid: &str) {
        if !self.owner(gid) { return; }
        let Some(g) = self.group(gid).cloned() else { return };
        self.ask(Ask {
            title: "Configurações do grupo".into(), body: Body::Photo { gid: g.id.clone(), photo: self.group_pic(gid) }, input: Some(Input { label: "Nome do grupo", hint: "", max: 40, code: false }), value: g.name.clone(), ok: "Salvar", busy_text: "Salvando…",
            run: Some(Rc::new(move |c, v| {
                let photo = match c.ask.as_ref().map(|a| &a.body) { Some(Body::Photo { photo, .. }) if *photo.url != *g.photo => Some(photo.url.to_string()), _ => None };
                let name = (v.trim() != g.name).then(|| v.to_string());
                if photo.is_none() && name.is_none() { c.ask = None; return; }
                let (db, gid) = (c.db.clone(), g.id.clone());
                c.ask_go(async move { db.update_group(&gid, name.as_deref(), photo.as_deref()).await }, |sp, _, ()| sp.c.toast("Grupo atualizado!", Tone::Info));
            })), ..Default::default()
        });
    }
    pub fn ask_new_invite(&mut self, gid: &str) {
        let gid = gid.to_string();
        self.ask(Ask {
            title: "Trocar o código de convite?".into(), text: "O código atual para de funcionar. Quem já está no grupo continua nele.".into(), ok: "Trocar código",
            run: Some(Rc::new(move |c, _| { let (db, gid) = (c.db.clone(), gid.clone()); c.ask_go(async move { let code = db.new_invite(&gid).await?; Ok((gid, code)) }, |sp, _, (gid, code)| sp.c.show_invite(&gid, Some(code))); })), ..Default::default()
        });
    }
    /// Apagar (dono) ou sair do grupo.
    pub fn ask_end_group(&mut self, gid: &str, delete: bool) {
        let Some(g) = self.group(gid).cloned() else { return };
        self.ask(Ask {
            title: if delete { format!("Apagar “{}”?", g.name) } else { format!("Sair de “{}”?", g.name) },
            text: if delete { "O grupo, todos os canais e todas as mensagens somem para todo mundo. Não dá para desfazer." } else { "Você pode voltar depois com um convite." }.into(),
            ok: if delete { "Apagar grupo" } else { "Sair do grupo" }, danger: true, busy_text: if delete { "Apagando tudo…" } else { "" },
            run: Some(Rc::new(move |c, _| {
                if c.room.as_ref().is_some_and(|r| r.gid == g.id) { c.leave(None, false); }
                c.gone_ok.insert(g.id.clone());
                if c.gid == g.id { c.open_home(); }
                let (db, gid, name, bus) = (c.db.clone(), g.id.clone(), g.name.clone(), c.bus.clone());
                c.ask_go(async move {
                    let r = if delete { db.delete_group(&gid).await } else { db.leave_group(&gid).await };
                    if r.is_err() { bus.send(move |sp, _| { sp.c.gone_ok.remove(&gid); }); }
                    r
                }, move |sp, _, ()| sp.c.toast(if delete { format!("O grupo “{name}” foi apagado.") } else { format!("Você saiu do grupo “{name}”.") }, Tone::Info));
            })), ..Default::default()
        });
    }
    pub fn group_menu(&mut self, gid: &str, at: (f32, f32), from: Id) {
        let g = gid.to_string();
        let make = |icon, label: &str, f: fn(&mut Core, &str)| { let g = g.clone(); Item::new(icon, label, move |sp, _| f(&mut sp.c, &g)) };
        let mut items = vec![make("invite", "Convidar pessoas", |c, g| c.show_invite(g, None)), Item::line()];
        if self.owner(gid) {
            items.extend([
                make("hash", "Criar canal de texto", |c, g| c.ask_new_channel(g, true)), make("screen", "Criar sala de transmissão", |c, g| c.ask_new_channel(g, false)), Item::line(),
                make("cog", "Configurações do grupo", |c, g| c.ask_group_settings(g)), make("reload", "Trocar código de convite", |c, g| c.ask_new_invite(g)), Item::line(),
                make("trash", "Apagar grupo", |c, g| c.ask_end_group(g, true)).danger(),
            ]);
        } else { items.push(make("door", "Sair do grupo", |c, g| c.ask_end_group(g, false)).danger()); }
        self.toggle_menu(Menu { items, at, up: false, from, w: 0.0 });
    }

    // ---------------- canais (só o dono) ----------------
    pub fn ask_new_channel(&mut self, gid: &str, text: bool) {
        let gid = gid.to_string();
        self.ask(Ask {
            title: if text { "Criar canal de texto" } else { "Criar sala de transmissão" }.into(), text: if text { "Um canal para conversar por mensagens." } else { "Uma sala fixa do grupo: quem quiser entra, e cada um transmite a tela quando quiser." }.into(),
            input: Some(Input { label: if text { "Nome do canal" } else { "Nome da sala" }, hint: if text { "Ex.: jogos, memes, avisos" } else { "Ex.: Sala 2, Jogatina" }, max: 30, code: false }), ok: "Criar",
            run: Some(Rc::new(move |c, v| { let (db, v, g, g2) = (c.db.clone(), v.to_string(), gid.clone(), gid.clone()); c.ask_go(async move { db.create_channel(&g, &v, text).await }, move |sp, _, cid| if text && sp.c.gid == g2 { sp.c.want_chat(&cid); }); })), ..Default::default()
        });
    }
    pub fn channel_menu(&mut self, ch: &Channel, at: (f32, f32), from: Id) {
        let (a, b, gid, gid2, t) = (ch.clone(), ch.clone(), self.gid.clone(), self.gid.clone(), ch.text);
        let items = vec![
            Item::new("pencil", if t { "Renomear canal" } else { "Renomear sala" }, move |sp, _| sp.c.ask(Ask {
                title: if t { "Renomear canal" } else { "Renomear sala" }.into(), input: Some(Input { label: "Nome", hint: "", max: 30, code: false }), value: a.name.clone(), ok: "Salvar",
                run: Some(Rc::new(move |c, v| { let (db, v, g, cid) = (c.db.clone(), v.to_string(), gid.clone(), a.id.clone()); c.ask_go(async move { db.rename_channel(&g, &cid, &v).await }, |_, _, ()| {}); })), ..Default::default()
            })),
            Item::new("trash", if t { "Apagar canal" } else { "Apagar sala" }, move |sp, _| sp.c.ask(Ask {
                title: if t { format!("Apagar #{}?", b.name) } else { format!("Apagar a sala “{}”?", b.name) }, text: if t { "O canal e todas as mensagens dele somem para todo mundo. Não dá para desfazer." } else { "A sala some para todo mundo do grupo." }.into(), ok: "Apagar", danger: true, busy_text: "Apagando…",
                run: Some(Rc::new(move |c, _| { if c.room.as_ref().is_some_and(|r| r.cid == b.id) { c.leave(None, false); } let (db, g, cid) = (c.db.clone(), gid2.clone(), b.id.clone()); c.ask_go(async move { db.delete_channel(&g, &cid).await }, |_, _, ()| {}); })), ..Default::default()
            })).danger(),
        ];
        self.toggle_menu(Menu { items, at, up: false, from, w: 0.0 });
    }
}

pub fn draw(c: &mut Core, ui: &mut Ui) { draw_ask(c, ui); draw_menu(c, ui); }

fn draw_ask(c: &mut Core, ui: &mut Ui) {
    let Some(mut a) = c.ask.take() else { return };
    let t = ui.th;
    let w = 450.0f32.min(ui.win.w - 24.0);
    let inner = w - 48.0;
    let th = ui.edit_height(&a.title, head(21.0), inner);
    let bh = if a.text.is_empty() { 0.0 } else { ui.edit_height(&a.text, txt(13.5), inner) + 16.0 };
    let photo = matches!(a.body, Body::Photo { .. });
    let extra = match a.body { Body::None => 0.0, Body::Invite(_) => 48.0, Body::Photo { .. } => 92.0 };
    let mh = if a.msg.is_empty() { 0.0 } else { ui.edit_height(&a.msg, txt(14.0), inner) + 8.0 };
    let (r, out) = kit::modal(ui, id("pergunta"), w, 24.0 + th + 6.0 + bh + extra + if a.input.is_some() { 68.0 } else { 0.0 } + mh + 20.0 + 38.0 + 24.0);
    let mut b = r.inset(24.0);
    ui.para(b.top(th), &a.title, head(21.0), t.text);
    b.top(6.0);
    if bh > 0.0 { ui.para(b.top(bh), &a.text, txt(13.5), t.muted); }
    let mut close = false;
    match &a.body {
        Body::None => {}
        Body::Invite(code) => {
            let mut row = b.top(48.0);
            let btn = row.right(82.0);
            row.right(8.0);
            ui.g.fill(row, 9.0, t.bg);
            ui.label_mid(row, code, head(23.0).w(700).sp(0.16), t.text);
            if ui.button(id("copiar convite"), btn, "Copiar", Btn::Normal, BtnOpt::default()).click { let code = code.clone(); c.copy(&code, "Convite copiado! Mande pros seus amigos."); }
        }
        Body::Photo { photo, .. } => {
            let mut row = b.top(92.0).pad(0.0, 0.0, 0.0, 16.0);
            let pic = row.left(76.0);
            let p = ui.hit_as(id("foto do grupo"), pic, "Trocar foto do grupo");
            ui.hand(&p);
            ui.g.fill(pic, 20.0, t.panel3);
            if !kit::photo(ui, photo, pic, 20.0) { ui.label_mid(pic, &kit::initials(&a.value), txt(26.0).w(700), t.text); }
            if p.hover { ui.g.fill(pic, 20.0, BLACK.a(0.25)); }
            row.left(16.0);
            let mut acts = row.top(32.0);
            let change = ui.button(id("trocar foto"), acts.left(96.0), "Trocar foto", Btn::Normal, SM).click || p.click;
            acts.left(8.0);
            let remove = ui.button(id("tirar foto"), acts.left(80.0), "Remover", Btn::Quiet, SM.off(photo.key == 0)).click;
            row.top(8.0);
            ui.para(row, "A foto aparece no topo para todo mundo do grupo.", txt(12.5), t.muted);
            if change { let s = a.serial; c.pick_photo(move |sp, _, url| if let Some(Ask { body: Body::Photo { photo, .. }, serial, .. }) = &mut sp.c.ask { if *serial == s { *photo = Pic::new(&url); } }); }
            if remove { if let Body::Photo { photo, .. } = &mut a.body { *photo = Pic::default(); } }
        }
    }
    let mut go = false;
    if let Some(i) = &a.input {
        let key = id(("resposta", a.serial));
        if a.fresh { ui.focus_on(key, &a.value, true); }
        let o = EditOpt { hint: i.hint, max: i.max, upper: i.code, mid: i.code, label: i.label, font: if i.code { txt(14.5).w(700).sp(0.2) } else { txt(14.5) }, off: a.busy, ..Default::default() };
        let mut f = b.top(64.0);
        let e = kit::field(ui, key, &mut f, i.label, "", &mut a.value, &o);
        if e.changed && i.code { a.value.retain(|c| c.is_ascii_alphanumeric()); }
        go = e.enter;
        b.top(4.0);
    } else if a.fresh { ui.focus = 0; }
    if !photo && a.input.is_none() && !a.busy && ui.key(windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN) { go = true; }
    a.fresh = false;
    if mh > 0.0 { b.top(8.0); let m = b.top(mh - 8.0); ui.para(m, &a.msg, txt(14.0), if a.err { t.bad } else { t.muted }); }
    b.top(20.0);
    let mut foot = b.top(38.0);
    let bw = ui.button_w(a.ok, BtnOpt::default(), 15.0);
    go |= ui.button(id("ok"), foot.right(bw), a.ok, if a.danger { Btn::Live } else { Btn::Primary }, BtnOpt::default().off(a.busy)).click;
    foot.right(8.0);
    if a.cancel { let bw = ui.button_w("Cancelar", BtnOpt::default(), 15.0); close |= ui.button(id("cancelar"), foot.right(bw), "Cancelar", Btn::Normal, BtnOpt::default()).click; }
    if (close || out) && !a.busy { return; }
    let (run, value, busy) = (a.run.clone(), a.value.clone(), a.busy);
    c.ask = Some(a);
    if go && !busy { match run { Some(f) => f(c, &value), None => c.ask = None } }
}

fn draw_menu(c: &mut Core, ui: &mut Ui) {
    let Some(mut m) = c.menu.take() else { return };
    let t = ui.th;
    let (fl, fs) = (txt(14.0), txt(12.5).lh(1.4));
    let w = if m.w > 0.0 { m.w } else { let mut w = 214.0f32; for i in &m.items { let x = ui.width(&i.label, fl) + 59.0; w = w.max(x); } w.min(340.0) };
    let tw = w - 10.0 - 22.0 - if m.w > 0.0 { 23.0 } else { 27.0 };
    let hs: Vec<f32> = m.items.iter().map(|i| if i.run.is_none() { 11.0 } else if i.sub.is_empty() { 36.0 } else { 14.0 + 21.0 + ui.edit_height(i.sub, fs, tw) }).collect();
    let h = hs.iter().sum::<f32>() + 10.0;
    let x = m.at.0.min(ui.win.w - w - 8.0).max(8.0);
    let y = if m.up { m.at.1 - h } else { m.at.1 }.min(ui.win.h - h - 8.0).max(8.0);
    let r = rect(ui.g.snap(x), ui.g.snap(y), w, h);
    // Clicar fora fecha, mas o clique ainda vale para o que está embaixo (menos no botão que abriu).
    if ui.inp.press && !r.has(ui.mouse()) && ui.hot != m.from { return; }
    ui.hit(id("menu"), r);
    kit::float(ui, r, 12.0, t.line2);
    let mut b = r.inset(5.0);
    let mut chosen = None;
    for (i, (it, h)) in m.items.iter().zip(hs).enumerate() {
        let row = b.top(h);
        if it.run.is_none() { ui.g.fill(rect(row.x + 8.0, ui.g.snap(row.cy()), row.w - 16.0, 1.0), 0.0, t.line2); continue; }
        let p = ui.hit_as(id(("item", i)), row, &it.label);
        ui.hand(&p);
        if p.hover { ui.g.fill(row, 8.0, if it.danger { t.bad } else { t.text.a(0.10) }); } else if it.sel { ui.g.fill(row, 8.0, t.text.a(0.08)); }
        let color = if it.danger { if p.hover { WHITE } else { t.bad.mix(t.text, 0.3) } } else { t.text };
        let mut q = row.pad(11.0, 0.0, 11.0, 0.0);
        let first = if it.sub.is_empty() { q } else { rect(q.x, q.y + 7.0, q.w, 21.0) };
        if let Some(s) = it.dot { kit::dot(ui, s, q.x + 6.0, first.cy(), 12.0, 0.0, t.panel3); q.left(23.0); } else { ui.g.icon(it.icon, rect(q.x, first.cy() - 8.0, 16.0, 16.0), if it.danger { color } else { t.muted }); q.left(27.0); }
        ui.label(rect(q.x, first.y, q.w, first.h), &it.label, if it.sub.is_empty() { fl } else { fl.w(600) }, color);
        if !it.sub.is_empty() { ui.para(rect(q.x, first.b(), tw, 60.0), it.sub, fs, t.muted); }
        if p.click { chosen = Some(i); }
    }
    match chosen { Some(i) => c.later.push(m.items.swap_remove(i).run.unwrap()), None => c.menu = Some(m) }
}

/// "Versão X pronta!": aparece quando a atualização terminou de baixar.
pub fn update_bar(c: &mut Core, ui: &mut Ui) {
    let crate::update::State::Ready(v) = crate::update::state() else { return };
    if c.later_update == v { return; }
    let t = ui.th;
    let (text, f, o) = (format!("Versão {v} pronta!"), txt(14.0).w(600), BtnOpt::default().px(13.0));
    let (tw, bw) = (ui.width(&text, f).ceil(), ui.button_w("Reiniciar agora", o, 13.0));
    let w = 16.0 + 18.0 + 10.0 + tw + 14.0 + bw + 6.0 + 30.0 + 8.0;
    let r = rect(ui.g.snap((ui.win.w - w) / 2.0), 56.0, w, 46.0);
    ui.hit_as(id("versão pronta"), r, &text);
    kit::float(ui, r, 13.0, t.line2);
    ui.g.icon("download", rect(r.x + 16.0, r.cy() - 9.0, 18.0, 18.0), t.good);
    ui.label(rect(r.x + 44.0, r.y, tw + 2.0, r.h), &text, f, t.text);
    if ui.button(id("reiniciar para atualizar"), rect(r.x + 44.0 + tw + 14.0, r.cy() - 16.0, bw, 32.0), "Reiniciar agora", Btn::Primary, o).click { restart(c); }
    if kit::mini(ui, id("atualizar depois"), rect(r.r() - 38.0, r.cy() - 15.0, 30.0, 30.0), "close", 16.0, "Depois (instala quando fechar o app)").click {
        c.later_update = v;
        c.toast("Tudo bem — a atualização instala sozinha quando você fechar o ScreenPLAY.", Tone::Info);
    }
}
pub fn restart(c: &mut Core) {
    c.then(|sp, ui| sp.unless_moving(ui, "Reiniciar para atualizar?", "Reiniciar mesmo assim", |sp, ui| { crate::update::REOPEN.store(true, std::sync::atomic::Ordering::Relaxed); sp.quit(ui); }));
}

/// Avisos no canto de baixo.
pub fn toasts(c: &mut Core, ui: &mut Ui) {
    let now = Instant::now();
    c.toasts.retain(|x| x.until > now);
    let t = ui.th;
    let mut y = ui.win.h - 16.0;
    let mut clicked = None;
    for (i, a) in c.toasts.iter().enumerate().rev() {
        let f = txt(14.0);
        let l = ui.g.text(&a.text, f, 348.0f32.min(ui.win.w - 64.0), if a.msg { Wrap::Lines(3) } else { Wrap::Many });
        let (w, h) = (l.w + 32.0, l.h + 22.0);
        y -= h;
        let k = ui.enter(id((a.id, "sobe")), 8.0, 0.0, 0.16);
        let r = rect(ui.g.snap(ui.win.w - 16.0 - w), ui.g.snap(y + k), w, h);
        let p = ui.hit_as(a.id, r, &a.text);
        if a.click.is_some() { ui.hand(&p); if p.click { clicked = Some(i); } }
        kit::float(ui, r, 12.0, match a.tone { Tone::Info => t.line2, Tone::Warn => t.warn, Tone::Err => t.bad });
        if a.click.is_some() && p.hover { ui.g.fill(r, 12.0, t.hover()); }
        ui.g.put(&l, r.x + 16.0, r.y + 11.0, t.text);
        y -= 8.0;
        ui.after(a.until.saturating_duration_since(now) + Duration::from_millis(5));
    }
    if let Some(i) = clicked { let a = c.toasts.remove(i); if let Some(f) = a.click { c.later.push(f); } }
}
