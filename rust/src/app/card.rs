//! Cartão de perfil: clicar em alguém (na conversa, numa sala ou na lista de membros).
use super::*;
use crate::{data::Chat as Target, fb::store::new_id};

const W: f32 = 292.0;
fn field() -> Id { id("campo do cartão") }

impl Core {
    /// Abre o cartão ao lado de `at` (`left` = à esquerda dele).
    pub fn open_card(&mut self, uid: &str, name: &str, at: Rect, left: bool) { if !uid.is_empty() { self.card = Some(Card { uid: uid.into(), name: name.into(), at, left, text: String::new(), busy: false, fresh: true }); } }
    /// Manda a mensagem do cartão: abre (ou cria) a conversa privada e vai para ela.
    fn send_card(&mut self, k: &mut Card) {
        let text = k.text.trim().to_string();
        if k.busy || text.is_empty() { return; }
        k.busy = true;
        // Grupo em comum: o aberto agora, ou qualquer um que tenha nós dois.
        let via = if self.group(&self.gid).is_some() { self.gid.clone() } else { self.groups.iter().find(|g| g.uids.contains(&k.uid)).map(|g| g.id.clone()).unwrap_or_default() };
        let (db, uid) = (self.db.clone(), k.uid.clone());
        self.go(async move { let r = async { let did = db.open_dm(&uid, &via).await?; db.send(&Target::Dm(did.clone()), &new_id(), &text, None).await?; Res::Ok(did) }.await; (uid, r) }, |sp, _, (uid, r)| {
            let k = sp.c.card.as_mut().filter(|k| k.uid == uid);
            match r {
                Ok(did) => { if k.is_some() { sp.c.card = None; } sp.c.want_dm(&did); }
                Err(e) => { if let Some(k) = k { (k.busy, k.fresh) = (false, true); } sp.c.toast(group_err(&e, "Não consegui mandar a mensagem"), Tone::Err); }
            }
        });
    }
}
pub fn draw(c: &mut Core, ui: &mut Ui) {
    let Some(mut k) = c.card.take() else { if ui.focus == field() { ui.focus = 0; } return };
    let (t, win, at) = (ui.th, ui.win, k.at);
    let me = k.uid == c.uid();
    let h = if me { 207.0 } else { 222.0 };
    let mut x = if k.left { at.x - W - 12.0 } else { at.r() + 12.0 };
    if x + W > win.w - 8.0 { x = at.x - W - 12.0; }
    if x < 8.0 { x = (win.w - W - 8.0).min(at.r() + 12.0); }
    let r = rect(ui.g.snap(x.max(8.0)), ui.g.snap((at.y - 20.0).min(win.h - h - 8.0).max(8.0)), W, h);
    if (ui.inp.press || ui.inp.right) && !r.has(ui.mouse()) { return; }   // clicou fora: fecha
    ui.block(id("cartão"), r);
    kit::float(ui, r, 16.0, t.line2);
    let mut b = r.inset(18.0);

    let a = b.top(72.0).left(72.0);
    kit::avatar(c, ui, &k.uid, &k.name, a);
    let place = c.place(&k.uid);
    let st = c.shown_status(&k.uid, place.as_ref());
    kit::dot(ui, st, a.r() - 10.0, a.b() - 10.0, 12.0, 4.0, t.panel3);
    let p = ui.hit(id("bolinha do cartão"), rect(a.r() - 20.0, a.b() - 20.0, 20.0, 20.0));
    ui.tip(&p, st.label(), Side::Below);
    b.top(10.0);

    let q = b.top(26.0);
    let crown = c.owner_of(&k.uid);
    let w = kit::name(c, ui, &k.uid, &k.name, head(20.0).lh(1.3), q.x, q.cy(), q.w - if crown { 22.0 } else { 0.0 }, t.text);
    if crown {
        let q = rect(q.x + w + 6.0, q.cy() - 8.0, 16.0, 16.0);
        ui.g.icon("crown", q, t.warn);
        let p = ui.hit(id("coroa do cartão"), q);
        ui.tip(&p, "Dono do grupo", Side::Below);
    }
    b.top(6.0);
    let s = match &place { Some(w) if st != St::Offline => if w.live { format!("Transmitindo em {}", w.room) } else { format!("Em {}", w.room) }, _ if st == St::Online => "Online".into(), _ => st.label().into() };
    ui.label(b.top(19.0), &s, txt(13.0), t.muted);
    b.top(6.0);

    if me {
        if ui.button(id("editar meu perfil"), b.top(32.0), "Editar meu perfil", Btn::Normal, SM).click { c.then(|sp, _| sp.settings.show(settings::Tab::Profile)); return; }
    } else {
        b.top(8.0);
        let f = b.top(39.0);
        ui.g.fill(f, 9.0, t.bg);
        if std::mem::take(&mut k.fresh) { ui.focus_on(field(), &k.text, false); }
        let hint = format!("Mensagem para @{}", k.name);
        let q = f.pad(12.0, 0.0, 43.0, 0.0);
        let e = ui.edit(field(), f.pad(0.0, 0.0, 41.0, 0.0), rect(q.x, q.cy() - 10.5, q.w, 21.0), &mut k.text, &EditOpt { hint: &hint, max: 2000, off: k.busy, ..Default::default() });
        let q = rect(f.r() - 39.0, f.cy() - 18.0, 36.0, 36.0);
        if k.busy { ui.spin(q.cx(), q.cy(), 8.0); }
        else if ui.icon_button(id("mandar do cartão"), q, "send", 18.0, t.muted, t.text, t.panel3, 9.0, "Enviar mensagem privada").click || e.enter { c.send_card(&mut k); }
    }
    c.card = Some(k);
}
impl Core { /** É o dono do grupo aberto? */ fn owner_of(&self, uid: &str) -> bool { self.group(&self.gid).is_some_and(|g| g.owner == uid) } }
