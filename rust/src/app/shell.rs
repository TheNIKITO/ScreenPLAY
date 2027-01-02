//! A moldura do app: topo com os grupos em abas, coluna dos canais, membros à direita e a área do meio.
use super::*;
use crate::data::{Channel, Dm};
const TOP: f32 = 46.0;

pub fn draw(sp: &mut Sp, ui: &mut Ui) {
    if sp.c.view == View::Room && sp.stage.full() { return sp.stage.draw_full(&mut sp.c, ui); }
    let c = &mut sp.c;
    let t = ui.th;
    top(c, ui);
    let mut r = ui.win.pad(8.0, TOP, 8.0, 8.0);
    let side = r.left(268.0);
    left(c, ui, side);
    r.left(8.0);
    if !c.gid.is_empty() && c.view != View::Welcome && c.prefs.flag("membros", true) { let m = r.right(226.0); r.right(8.0); members(c, ui, m); }
    ui.g.fill(r, 14.0, t.panel);
    match c.view {
        View::Welcome => welcome(c, ui, r),
        View::NoChan => no_chan(c, ui, r),
        View::Chat => sp.chat.draw(&mut sp.c, ui, r),
        View::Room => sp.stage.draw(&mut sp.c, ui, r),
    }
    if sp.c.me.is_some() { ui.after(Duration::from_secs(60)); }   // tira das salas quem sumiu e apaga quem parou de avisar
}

// ---------------- topo ----------------
fn top(c: &mut Core, ui: &mut Ui) {
    let t = ui.th;
    let bar = rect(0.0, 0.0, ui.win.w, TOP);
    ui.caption(bar);
    let mut r = bar.pad(8.0, 6.0, 148.0, 6.0);
    let on = c.gid.is_empty();
    // Início
    let f = 17.0;
    let bw = ui.width("Screen", head(f).w(400)) + ui.width("PLAY", head(f).w(700));
    let h = r.left(6.0 + 24.0 + 9.0 + bw + 12.0);
    let p = ui.hit_as(id("inicio"), h, "Início e mensagens privadas");
    ui.hand(&p);
    if on || p.hover { ui.g.fill(h, 9.0, if on { t.panel3 } else { t.panel }); }
    kit::logo(ui, rect(h.x + 6.0, h.cy() - 12.0, 24.0, 24.0));
    kit::brand(ui, h.x + 39.0, h.cy(), f, if on || p.hover { t.text } else { t.muted }, t.text);
    let n = c.unread();
    if n > 0 { kit::badge(ui, h.r() + 2.0, h.y - 2.0, n); }
    ui.tip(&p, "Início e mensagens privadas", Side::Below);
    if p.click { c.open_home(); }
    r.left(10.0);
    ui.g.fill(rect(r.x, r.cy() - 10.0, 1.0, 20.0), 0.0, t.line2);
    r.left(11.0);
    // Grupos (a rodinha do mouse anda pelas abas quando não cabem)
    let name = txt(14.5).w(600);
    let tabs: Vec<(String, String, f32, bool)> = c.groups.iter().map(|g| (g.id.clone(), g.name.clone(), c.room.as_ref().is_some_and(|x| x.gid == g.id))).collect::<Vec<_>>().into_iter().map(|(i, n, here)| { let w = (50.0 + ui.width(&n, name).ceil() + if here { 23.0 } else { 0.0 }).min(200.0); (i, n, w, here) }).collect();
    let total: f32 = tabs.iter().map(|x| x.2 + 4.0).sum();
    let view = r.left(total.min(r.w - 76.0).max(0.0));
    let area = view.pad(0.0, -4.0, 0.0, 0.0);
    let max = (total - view.w).max(0.0);
    let key = id("abas");
    let mut x = *ui.mem::<f32>(key);
    if ui.over(area) && ui.inp.wheel != 0.0 { x -= ui.inp.wheel * 100.0; ui.inp.wheel = 0.0; }
    x = x.clamp(0.0, max);
    *ui.mem::<f32>(key) = x;
    ui.g.clip(rect(area.x, 0.0, area.w, TOP));
    let mut at = view.x - ui.g.snap(x);
    for (gid, gname, w, here) in tabs {
        let b = rect(at, r.y, w, r.h);
        at += w + 4.0;
        let on = c.gid == gid;
        let k = id(("grupo", &gid));
        let p = ui.hit_as(k, b, &gname);
        ui.hand(&p);
        if on || p.hover { ui.g.fill(b, 9.0, if on { t.panel3 } else { t.panel }); }
        let pic = rect(b.x + 6.0, b.cy() - 12.0, 24.0, 24.0);
        let ph = c.group_pic(&gid);
        if !kit::photo(ui, &ph, pic, 7.0) { ui.g.fill(pic, 7.0, t.line2); ui.label_mid(pic, &kit::initials(&gname), txt(11.0).w(700), t.text); }
        let end = if here { 35.0 } else { 12.0 };
        ui.label(b.pad(38.0, 0.0, end, 0.0), &gname, name, if on || p.hover { t.text } else { t.muted });
        if here { ui.g.icon("screen", rect(b.r() - 27.0, b.cy() - 7.5, 15.0, 15.0), if c.sharing() { t.live } else { t.good }); }
        let n = c.ping_count(&gid, "");
        if n > 0 { kit::badge(ui, b.r() + 2.0, b.y - 2.0, n); }
        ui.tip(&p, &gname, Side::Below);
        if p.click { c.open_group(&gid); }
        if p.right { let m = ui.mouse(); c.group_menu(&gid, m, 0); }
    }
    ui.g.unclip();
    for (icon, size, tip, join) in [("plus", 19.0, "Criar um grupo", false), ("enter", 18.0, "Entrar com convite", true)] {
        let b = r.left(34.0);
        r.left(4.0);
        if ui.icon_button(id(("topo", icon)), b, icon, size, t.muted, t.text, t.panel, 9.0, tip).click { if join { c.ask_join_group(); } else { c.ask_create_group(); } }
    }
}

// ---------------- coluna da esquerda ----------------
fn left(c: &mut Core, ui: &mut Ui, mut r: Rect) {
    let t = ui.th;
    me(c, ui, r.bottom(60.0));
    r.bottom(8.0);
    voice(c, ui, &mut r);
    ui.g.fill(r, 14.0, t.panel);
    // Nome do grupo
    let h = r.top(52.0);
    let group = c.group(&c.gid.clone()).map(|g| g.name.clone());
    let key = id("nome do grupo");
    let open = c.menu.as_ref().is_some_and(|m| m.from == key);
    if group.is_some() {
        let p = ui.hit_as(key, h, "nome do grupo");
        ui.hand(&p);
        if p.hover || open { ui.g.clip(h); ui.g.fill(rect(h.x, h.y, h.w, h.h + 20.0), 14.0, t.hover()); ui.g.unclip(); }
        kit::chevron(ui, h.r() - 21.0, h.cy(), open, t.muted);
        if p.click { let g = c.gid.clone(); c.group_menu(&g, (h.x + 8.0, h.b() + 6.0), key); }
    }
    ui.label(h.pad(16.0, 0.0, 38.0, 0.0), group.as_deref().unwrap_or("Início"), head(18.0), t.text);
    let view = r.pad(0.0, 0.0, 0.0, 4.0);
    if c.gid.is_empty() { dms(c, ui, view); } else { channels(c, ui, view); }
}
/// Título de uma parte da lista (com o + do dono).
fn section(ui: &mut Ui, r: Rect, title: &str, add: &str) -> bool {
    let t = ui.th;
    let line = r.pad(8.0, 8.0, 4.0, 0.0);
    ui.label(line, title, txt(13.0).w(600), t.faint);
    !add.is_empty() && kit::mini(ui, id(("mais", title)), rect(line.r() - 24.0, line.cy() - 12.0, 24.0, 24.0), "plus", 16.0, add).click
}
fn note(ui: &mut Ui, b: &mut Rect, text: &str) { let h = ui.edit_height(text, txt(13.0), b.w - 20.0); let r = b.top(h + 8.0).pad(10.0, 4.0, 10.0, 4.0); ui.para(r, text, txt(13.0), ui.th.faint); }

fn channels(c: &mut Core, ui: &mut Ui, view: Rect) {
    if !c.ch_error.is_empty() || c.channels.is_none() { let s = if c.ch_error.is_empty() { "Carregando canais…".to_string() } else { c.ch_error.clone() }; note(ui, &mut view.pad(8.0, 0.0, 8.0, 0.0), &s); return; }
    let (gid, owner) = (c.gid.clone(), c.owner(&c.gid));
    let list = c.channels.clone().unwrap_or_default();
    let rooms: Vec<(&Channel, Vec<Person>)> = list.iter().filter(|x| !x.text).map(|x| (x, c.room_people(&x.id))).collect();
    let texts: Vec<&Channel> = list.iter().filter(|x| x.text).collect();
    let tall = 36.0 * 2.0 + rooms.iter().map(|(_, p)| if p.is_empty() { 38.0 } else { 36.0 + 8.0 + p.len() as f32 * 32.0 } + 6.0).sum::<f32>() + texts.len() as f32 * 38.0 + if rooms.is_empty() { 27.0 } else { 0.0 } + if texts.is_empty() { 27.0 } else { 0.0 } + 14.0;
    let y = ui.scroll(id(("canais", &gid)), view, tall);
    let mut b = rect(view.x + 8.0, view.y - y, view.w - 16.0, tall);
    if section(ui, b.top(36.0), "Salas de transmissão", if owner { "Criar sala de transmissão" } else { "" }) { c.ask_new_channel(&gid, false); }
    if rooms.is_empty() { note(ui, &mut b, "Nenhuma sala ainda."); }
    for (ch, people) in rooms {
        let live = people.iter().any(|p| p.live);
        let h = if people.is_empty() { 38.0 } else { 44.0 + people.len() as f32 * 32.0 };
        let mut box_ = b.top(h);
        b.top(6.0);
        if !people.is_empty() {
            ui.g.fill(box_, 11.0, t_panel2(ui));
            if live { ui.g.clip(rect(box_.x, box_.y, 3.0, box_.h)); let c = ui.th.live; ui.g.fill(rect(box_.x, box_.y, 30.0, box_.h), 11.0, c); ui.g.unclip(); }
        }
        channel(c, ui, box_.top(36.0), ch, owner, live, !people.is_empty());
        for p in &people { person(c, ui, box_.top(32.0).pad(10.0, 0.0, 6.0, 0.0), &ch.id, p); }
    }
    if section(ui, b.top(36.0), "Conversas", if owner { "Criar canal de texto" } else { "" }) { c.ask_new_channel(&gid, true); }
    if texts.is_empty() { note(ui, &mut b, "Nenhum canal ainda."); }
    for ch in texts { channel(c, ui, b.top(38.0).pad(0.0, 0.0, 0.0, 2.0), ch, owner, false, false); }
    ui.scrolled(id(("canais", &gid)), view);
}
fn t_panel2(ui: &Ui) -> Rgb { ui.th.panel2 }
fn channel(c: &mut Core, ui: &mut Ui, r: Rect, ch: &Channel, owner: bool, live: bool, boxed: bool) {
    let t = ui.th;
    let here = !ch.text && c.room.as_ref().is_some_and(|x| x.cid == ch.id);
    let on = if ch.text { c.view == View::Chat && c.cid == ch.id } else { c.view == View::Room && here };
    let key = id(("canal", &ch.id));
    let p = ui.hit_as(key, r, &ch.name);
    ui.hand(&p);
    let over = ui.over(r) && ui.active == 0;
    if on && !boxed { ui.g.fill(r, 9.0, t.panel3); } else if p.hover || over && !on { ui.g.fill(r, if boxed { 11.0 } else { 9.0 }, t.hover()); }
    let n = if ch.text { let g = c.gid.clone(); c.ping_count(&g, &ch.id) } else { 0 };
    let strong = on || here || n > 0 || p.hover;
    ui.g.icon(if ch.text { "hash" } else { "screen" }, rect(r.x + 10.0, r.cy() - 9.0, 18.0, 18.0), if live { t.live } else if on || here { t.text } else { t.faint });
    let mut end = 6.0;
    if owner && (over || on || c.menu.as_ref().is_some_and(|m| m.from == id(("opções", &ch.id)))) {
        let k = id(("opções", &ch.id));
        let b = rect(r.r() - 30.0, r.cy() - 12.0, 24.0, 24.0);
        if kit::mini(ui, k, b, "more", 16.0, "Opções").click { c.channel_menu(ch, (b.x, b.b() + 4.0), k); }
        end = 34.0;
    }
    if n > 0 {
        let s = if n > 9 { "@9+".to_string() } else { format!("@{n}") };
        let f = txt(11.0).w(700);
        let w = ui.width(&s, f) + 12.0;
        let b = rect(r.r() - end - w, r.cy() - 9.0, w, 18.0);
        ui.g.fill(b, 9.0, t.bad);
        ui.label_mid(b, &s, f, WHITE);
        end += w + 6.0;
    }
    ui.label(r.pad(37.0, 0.0, end, 0.0), &ch.name, txt(14.5).w(if on || n > 0 { 600 } else { 500 }), if strong { t.text } else { t.muted });
    if !ch.text && !here { ui.tip(&p, &format!("{} — clique para entrar", ch.name), Side::Below); }
    if p.click { if ch.text { c.open_chat(&ch.id, true); } else { let g = c.gid.clone(); c.join(&g, ch); } }
    if p.right && owner { let m = ui.mouse(); c.channel_menu(ch, m, 0); }
}
fn person(c: &mut Core, ui: &mut Ui, r: Rect, cid: &str, p: &Person) {
    let t = ui.th;
    let h = ui.hit_as(id(("na sala", cid, &p.uid, &p.name)), r, &p.name);
    ui.hand(&h);
    if h.hover { ui.g.fill(r, 8.0, t.hover()); }
    let av = rect(r.x + 6.0, r.cy() - 12.0, 24.0, 24.0);
    let name = kit::clean(&p.name);
    kit::avatar(c, ui, &p.uid, &name, av);
    let mut end = 6.0;
    if p.live { ui.g.halo(av.inset(-1.0), 13.0, 2.0, t.live); end += kit::live(ui, r.r() - 6.0, r.cy()) + 8.0; }
    kit::name(c, ui, &p.uid, &name, txt(13.5), r.x + 39.0, r.cy(), r.w - 39.0 - end, if p.live || h.hover { t.text } else { t.muted });
    if h.click { c.open_card(&p.uid, &name, r, false); }
}
fn dms(c: &mut Core, ui: &mut Ui, view: Rect) {
    let t = ui.th;
    let list: Vec<Dm> = c.dms.iter().filter(|d| d.last.is_some() || d.id == c.dm).cloned().collect();
    let tall = 36.0 + if list.is_empty() { 60.0 } else { list.len() as f32 * 50.0 } + 14.0;
    let y = ui.scroll(id("privadas"), view, tall);
    let mut b = rect(view.x + 8.0, view.y - y, view.w - 16.0, tall);
    section(ui, b.top(36.0), "Mensagens privadas", "");
    if list.is_empty() { note(ui, &mut b, "Para mandar uma mensagem privada, clique em alguém na lista de membros de um grupo."); }
    for d in list {
        let r = b.top(50.0).pad(0.0, 0.0, 0.0, 2.0);
        if r.b() < view.y || r.y > view.b() { continue; }
        let (uid, name) = c.dm_other(&d);
        let (on, new) = (c.view == View::Chat && c.dm == d.id, c.dm_unread(&d));
        let p = ui.hit_as(id(("privada", &d.id)), r, &name);
        ui.hand(&p);
        let back = if on { t.panel3 } else if p.hover { t.panel.mix(t.text, 0.06) } else { t.panel };
        if on || p.hover { ui.g.fill(r, 9.0, back); }
        let s = c.status_of(&uid);
        let s = (!c.no_presence).then_some(s);
        kit::avatar_dot(c, ui, &uid, &name, rect(r.x + 8.0, r.cy() - 17.0, 34.0, 34.0), s, back);
        let text = r.pad(53.0, 0.0, if new { 25.0 } else { 8.0 }, 0.0);
        kit::name(c, ui, &uid, &name, txt(14.5).w(if new { 700 } else if on { 600 } else { 500 }), text.x, r.cy() - 9.0, text.w, if on || new || p.hover { t.text } else { t.muted });
        if let Some(l) = &d.last { let s = if l.uid == c.uid() { format!("Você: {}", l.text) } else { l.text.clone() }; ui.label(rect(text.x, r.cy(), text.w, 18.0), &s.replace('\n', " "), txt(12.5).lh(1.3), if new { t.muted } else { t.faint }); }
        if new { ui.g.circle(r.r() - 12.5, r.cy(), 4.5, t.bad); }
        if p.click { c.open_dm(&d.id, true); }
    }
    ui.scrolled(id("privadas"), view);
}

/// Painel da sala em que estou, com a prévia do que transmito. Ocupa o pé de `r`.
fn voice(c: &mut Core, ui: &mut Ui, r: &mut Rect) {
    let Some(room) = c.room.as_ref() else { return };
    let t = ui.th;
    let (snap, cid, gid, inside) = (room.snap.clone(), room.cid.clone(), room.gid.clone(), c.view == View::Room);
    let place = match c.group(&gid) { Some(g) => format!("{} · {}", room.name, g.name), None => room.name.clone() };
    let mine = snap.mine.as_ref();
    let n = mine.map_or(0, |m| m.screens.len().max(1));
    let pv = if mine.is_some() { (248.0 / (16.0 / 9.0 * n as f32)).max(60.0) + 10.0 } else { 0.0 };
    let h = 20.0 + pv + 38.0 + if mine.is_some() { 19.0 } else { 0.0 } + if inside { 0.0 } else { 42.0 };
    let box_ = r.bottom(h);
    r.bottom(8.0);
    ui.g.fill(box_, 14.0, t.panel);
    let mut b = box_.inset(10.0);
    if let Some(m) = mine {
        let p = b.top(pv - 10.0);
        ui.g.fill(p, 9.0, BLACK);
        let w = (p.w - 2.0 * (n - 1) as f32) / n as f32;
        for (i, s) in m.screens.iter().enumerate() { ui.g.video_as(&s.slot, rect(p.x + i as f32 * (w + 2.0), p.y, w, p.h), if n == 1 { 9.0 } else { 0.0 }, m.cam); }
        ui.g.halo(p, 9.0, 2.0, t.live);
        let f = txt(11.5).w(600);
        let w = ui.width("Sua prévia", f) + 14.0;
        let l = rect(p.x + 6.0, p.y + 6.0, w, 19.0);
        ui.g.fill(l, 5.0, BLACK.a(0.72));
        ui.label_mid(l, "Sua prévia", f, WHITE);
        if m.cam {
            let w = ui.width("Link OBS", f) + 16.0;
            let l = rect(p.r() - 6.0 - w, p.y + 6.0, w, 19.0);
            let h = ui.hit_as(id("link da minha câmera"), l, "Link OBS");
            ui.hand(&h);
            ui.g.fill(l, 5.0, if h.hover { BLACK } else { BLACK.a(0.72) });
            ui.label_mid(l, "Link OBS", f, WHITE);
            ui.tip(&h, "Copiar o link da sua câmera para o OBS (Fonte de navegador)", Side::Above);
            if h.click { c.copy_link("eu", "sua"); }
        }
        b.top(10.0);
    }
    let mut info = b.top(38.0 + if mine.is_some() { 19.0 } else { 0.0 });
    if !inside && kit::mini(ui, id("sair da sala"), rect(info.r() - 36.0, info.cy() - 18.0, 36.0, 36.0), "door", 18.0, "Sair da sala").click { c.leave(None, false); }
    if !inside { info.right(44.0); }
    let l = info.top(19.0).pad(4.0, 0.0, 0.0, 0.0);
    ui.g.circle(l.x + 4.0, l.cy(), 4.0, if snap.net_ok { t.good } else { t.warn });
    ui.label(l.pad(16.0, 0.0, 0.0, 0.0), &snap.net, txt(13.0).w(600), t.text);
    ui.label(info.top(19.0).pad(20.0, 0.0, 0.0, 0.0), &place, txt(12.5), t.muted);
    if let Some(m) = mine {
        let v = m.viewers.len();
        let only = m.audio == "only";
        let what = if m.cam { "Câmera ao vivo".into() } else if only { "Só o áudio".into() } else { format!("{}p{}{}", m.quality.h, m.quality.fps, if n > 1 { format!(" · {n} telas") } else { String::new() }) };
        let line = info.top(19.0).pad(20.0, 0.0, 0.0, 0.0);
        ui.label(line, &format!("● {what} · {v} {}", if only { "ouvindo" } else { "assistindo" }), txt(12.5), t.live);
        let p = ui.hit(id("minha transmissão"), line);
        let sound = match m.audio { "system" => "com o som do PC (sem o Discord)", "app" => "com o som da janela", "mic" => "com microfone", "only" => "sem a imagem da janela", _ => "sem som" };
        let codec = if m.codec.is_empty() { String::new() } else { format!(" · {} na {}", m.codec, if m.hardware { "placa de vídeo" } else { "processador" }) };
        ui.tip(&p, &format!("{what} · {v} {} · {sound}{codec}", match (v, only) { (1, true) => "pessoa ouvindo", (_, true) => "pessoas ouvindo", (1, _) => "pessoa assistindo", _ => "pessoas assistindo" }), Side::Above);
    }
    if !inside {
        b.top(10.0);
        let w = (b.w - 6.0) / 2.0;
        let open = ui.button(id("ver sala"), rect(b.x, b.y, w, 32.0), "Ver sala", Btn::Normal, SM.off(!snap.entered)).click;
        let share = ui.button(id("transmitir da coluna"), rect(b.x + w + 6.0, b.y, w, 32.0), if mine.is_some() { "Parar" } else { "Transmitir" }, if mine.is_some() { Btn::Live } else { Btn::Normal }, SM.off(!snap.entered)).click;
        if open { if c.gid != gid { c.open_group(&gid); } c.view = View::Room; }
        if share { c.toggle_share(); }
    }
    let _ = cid;
}
impl Core {
    /// Botão Transmitir/Parar, de onde ele estiver.
    pub fn toggle_share(&mut self) { if self.sharing() { if let Some(r) = &self.room { r.room.stop(); } } else { self.then(|sp, _| sp.picker.open = true); } }
}

/// Eu, no pé da coluna: status e engrenagem.
fn me(c: &mut Core, ui: &mut Ui, r: Rect) {
    let t = ui.th;
    ui.g.fill(r, 14.0, t.panel);
    let mut b = r.inset(8.0);
    let gear = b.right(36.0).mid(36.0, 36.0);
    b.right(6.0);
    let key = id("eu");
    let open = c.menu.as_ref().is_some_and(|m| m.from == key);
    let p = ui.hit_as(key, b, "Mudar status");
    ui.hand(&p);
    let on = p.hover || open;
    if on { ui.g.fill(b, 9.0, t.panel2); }
    let (uid, nick, s) = (c.uid().to_string(), c.nick().to_string(), c.status());
    kit::avatar_dot(c, ui, &uid, &nick, rect(b.x + 6.0, b.cy() - 18.0, 36.0, 36.0), Some(s), if on { t.panel2 } else { t.panel });
    let w = b.w - 53.0 - 6.0;
    kit::name(c, ui, &uid, &nick, txt(14.5).w(600), b.x + 53.0, b.cy() - 8.5, w, t.text);
    ui.label(rect(b.x + 53.0, b.cy() + 1.0, w, 17.0), s.short(), txt(12.5).lh(1.3), t.muted);
    if !open { ui.tip(&p, "Mudar status", Side::Above); }
    if p.click { status_menu(c, (r.x, r.y), key); }
    if ui.icon_button(id("engrenagem"), gear, "gear", 19.0, t.muted, t.text, t.panel2, 9.0, "Configurações").click { c.then(|sp, _| sp.settings.show(settings::Tab::Profile)); }
}
fn status_menu(c: &mut Core, at: (f32, f32), from: Id) {
    let cur = c.choice;
    let idle = c.idle && cur == St::Online;
    let mut items: Vec<dialogs::Item> = [St::Online, St::Idle, St::Dnd, St::Invisible].into_iter().map(|s| dialogs::Item {
        dot: Some(s), sel: s == cur, sub: match s { St::Idle if idle => "Automático: o PC está parado", St::Dnd => "Você não vai receber avisos nem sons de mensagens", St::Invisible => "Você vai aparecer offline", _ => "" }, ..dialogs::Item::new("", s.label(), move |sp, _| sp.c.choose(s))
    }).collect();
    items.push(dialogs::Item::line());
    items.push(dialogs::Item::new("pencil", "Editar perfil", |sp, _| sp.settings.show(settings::Tab::Profile)));
    c.toggle_menu(dialogs::Menu { items, at: (at.0 + 8.0, at.1), up: true, from, w: 280.0 });
}

// ---------------- membros ----------------
fn members(c: &mut Core, ui: &mut Ui, mut r: Rect) {
    let t = ui.th;
    ui.g.fill(r, 14.0, t.panel);
    ui.label(r.top(52.0).pad(16.0, 0.0, 16.0, 0.0), "Membros", head(18.0), t.text);
    let Some(g) = c.group(&c.gid).cloned() else { return };
    struct M { uid: String, name: String, st: St, at: Option<Where>, low: String }
    let me = c.uid().to_string();
    let mut all: Vec<M> = g.uids.iter().map(|u| {
        let at = c.place(u);
        let st = c.shown_status(u, at.as_ref());
        let name = kit::clean(g.names.get(u).map_or("Alguém", |n| n));
        M { at: at.filter(|_| st.seen() || *u == me), low: name.to_lowercase(), uid: u.clone(), name, st }
    }).collect();
    let known = !c.no_presence;   // sem as regras novas no Firebase não dá para saber quem está online
    all.sort_by_cached_key(|m| (known && !m.st.seen(), if known && !m.st.seen() { 2 } else { match &m.at { Some(w) if w.live => 0, Some(_) => 1, None => 2 } }, m.low.clone()));
    let on = if known { all.iter().filter(|m| m.st.seen()).count() } else { all.len() };
    let heads = (on > 0) as usize + (on < all.len()) as usize;
    let tall = all.len() as f32 * 45.0 + heads as f32 * 35.0 + 14.0;
    let view = r.pad(0.0, 0.0, 0.0, 4.0);
    let y = ui.scroll(id(("membros", &g.id)), view, tall);
    let mut b = rect(view.x + 8.0, view.y - y - 6.0, view.w - 16.0, tall);
    for (i, m) in all.iter().enumerate() {
        if i == 0 && on > 0 || i == on { let (title, n) = if i < on { (if known { "Online" } else { "Membros" }, on) } else { ("Offline", all.len() - on) }; ui.label(b.top(35.0).pad(8.0, 10.0, 8.0, 0.0), &format!("{title} — {n}"), txt(13.0).w(600), t.faint); }
        let row = b.top(45.0).pad(0.0, 0.0, 0.0, 1.0);
        if row.b() < view.y || row.y > view.b() { continue; }
        let p = ui.hit_as(id(("membro", &m.uid)), row, &m.name);
        ui.hand(&p);
        let off = known && !m.st.seen();
        let back = if p.hover { t.panel2 } else { t.panel };
        if p.hover { ui.g.fill(row, 9.0, back); }
        let was = ui.g.fade;
        if off { ui.g.fade = if p.hover { 0.85 } else { 0.5 }; }
        kit::avatar_dot(c, ui, &m.uid, &m.name, rect(row.x + 8.0, row.cy() - 16.0, 32.0, 32.0), known.then_some(m.st), back);
        let x = row.x + 51.0;
        let w = row.r() - 8.0 - x;
        let crown = m.uid == g.owner;
        let cy = if m.at.is_some() { row.cy() - 8.5 } else { row.cy() };
        let f = txt(14.5).w(600).lh(1.3);
        let nw = if off { ui.label(rect(x, cy - 10.0, w - if crown { 19.0 } else { 0.0 }, 20.0), &m.name, f, t.text) } else { kit::name(c, ui, &m.uid, &m.name, f, x, cy, w - if crown { 19.0 } else { 0.0 }, t.text) };
        if crown { let q = rect(x + nw + 5.0, cy - 7.0, 14.0, 14.0); ui.g.icon("crown", q, t.warn); if p.hover && ui.over(q) { ui.tip(&p, "Dono do grupo", Side::Below); } }
        if let Some(a) = &m.at {
            let color = if a.live { t.live } else { t.muted };
            ui.g.icon("screen", rect(x, row.cy() + 4.0, 12.0, 12.0), color);
            ui.label(rect(x + 17.0, row.cy() + 1.0, w - 17.0, 18.0), &if a.live { format!("Transmitindo em {}", a.room) } else { format!("Em {}", a.room) }, txt(12.5).lh(1.3), color);
        }
        ui.g.fade = was;
        if p.click { c.open_card(&m.uid, &m.name, row, true); }
    }
    ui.scrolled(id(("membros", &g.id)), view);
}

// ---------------- meio ----------------
fn welcome(c: &mut Core, ui: &mut Ui, r: Rect) {
    let t = ui.th;
    let (title, text) = if !c.ready { ("Carregando seus grupos…".to_string(), String::new()) } else if !c.error.is_empty() { ("Não consegui carregar seus grupos".into(), c.error.clone()) }
        else if c.groups.is_empty() { ("Crie seu primeiro grupo".into(), "Um grupo é o cantinho seu e dos seus amigos: canais de texto pra conversar e salas pra transmitir a tela.".into()) }
        else { (format!("Olá, {}!", c.nick()), "Escolha um grupo lá em cima, crie outro ou entre num com convite.".into()) };
    let w = 430.0f32.min(r.w - 32.0);
    let th = ui.edit_height(&title, head(30.0).lh(1.15), w);
    let ph = if text.is_empty() { 0.0 } else { ui.edit_height(&text, txt(14.5), w) };
    let ok = c.ready && c.error.is_empty();
    let foot = "A transmissão vai direto de um PC pro outro. Nada da sua tela passa por servidor.";
    let fh = ui.edit_height(foot, txt(13.0), w - 26.0);
    let h = 34.0 + 24.0 + th + 10.0 + ph + 20.0 + if ok { 100.0 + 18.0 } else { 0.0 } + fh + 36.0;
    let mut b = r.mid(w, h);
    (b.x, b.y) = (ui.g.snap(b.x), ui.g.snap(b.y.max(r.y + 16.0)));
    let brand = b.top(34.0);
    kit::logo(ui, rect(brand.x, brand.y, 34.0, 34.0));
    kit::brand(ui, brand.x + 44.0, brand.cy(), 23.0, t.muted, t.text);
    b.top(24.0);
    ui.para(b.top(th), &title, head(30.0).lh(1.15), t.text);
    b.top(10.0);
    ui.para(b.top(ph), &text, txt(14.5), t.muted);
    b.top(20.0);
    if ok {
        if ui.button(id("criar um grupo"), b.top(46.0), "Criar um grupo", Btn::Primary, BIG).click { c.ask_create_group(); }
        b.top(8.0);
        if ui.button(id("entrar com convite"), b.top(46.0), "Entrar com convite", Btn::Normal, BIG).click { c.ask_join_group(); }
        b.top(18.0);
    }
    let f = b.top(fh);
    ui.g.icon("shield", rect(f.x, f.y + 1.0, 16.0, 16.0), t.muted);
    ui.para(f.pad(26.0, 0.0, 0.0, 0.0), foot, txt(13.0), t.muted);
    b.top(18.0);
    ui.label(b.top(18.0), &format!("ScreenPLAY v{}", crate::setup::version()), txt(12.0), t.faint);
}
fn no_chan(c: &mut Core, ui: &mut Ui, r: Rect) {
    let t = ui.th;
    let (title, text) = if !c.ch_error.is_empty() { ("Não consegui abrir o grupo", c.ch_error.clone()) } else if c.channels.is_none() { ("Carregando…", String::new()) }
        else { ("Nenhum canal de texto", if c.owner(&c.gid) { "Crie um no + ao lado de “Conversas”.".into() } else { "O dono do grupo ainda não criou canais de texto.".into() }) };
    let b = r.mid(r.w - 48.0, 126.0);
    ui.g.icon("hash_big", rect(b.cx() - 28.0, b.y, 56.0, 56.0), t.line2);
    ui.label_mid(rect(b.x, b.y + 70.0, b.w, 27.0), title, head(21.0).lh(1.3), t.text);
    ui.para_mid(rect(b.x, b.y + 101.0, b.w, 40.0), &text, txt(14.5), t.muted);
}
