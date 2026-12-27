//! O cartão de um link: site, título, descrição e imagem.
use super::*;
use crate::links::{self, Preview};

const MOST: usize = 60;   // cartões guardados (os de fora da tela são buscados de novo se precisar)
#[derive(Clone)]
enum Slot { Busy, None, Some(Rc<Preview>) }
#[derive(Default)]
pub struct Links { all: HashMap<String, Slot>, order: VecDeque<String> }
/// As medidas, a partir do canto da mensagem.
pub struct Lay { pub r: Rect, card: Rc<Preview>, site: Option<Rect>, title: Option<(Rc<Text>, f32)>, desc: Option<(Rc<Text>, f32)>, img: Option<Rect> }

impl Links {
    fn ask(&mut self, c: &Core, url: &str) -> Slot {
        if let Some(s) = self.all.get(url) { return s.clone(); }
        self.all.insert(url.into(), Slot::Busy);
        self.order.push_back(url.into());
        if self.order.len() > MOST { if let Some(u) = self.order.pop_front() { self.all.remove(&u); } }
        let u = url.to_string();
        c.go(async move {
            static FEW: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            let _turn = FEW.acquire().await;
            let p = links::preview(&u).await;
            (u, p)
        }, |sp, _, (u, p)| {
            if let Some(s) = sp.chat.links.all.get_mut(&u) { *s = p.map_or(Slot::None, |p| Slot::Some(Rc::new(p))); }
            if let Some(k) = &mut sp.chat.now { for r in &mut k.rows { if r.m.text.contains(&u) || r.parts.as_ref().is_some_and(|p| p.list.iter().any(|p| matches!(&p.what, What::Link(x) if *x == u))) { r.ok = false; } } }
        });
        Slot::Busy
    }
    pub fn lay(&mut self, c: &Core, ui: &mut Ui, url: &str, y: f32, room: f32) -> Option<Lay> {
        if ui.g.dry && !self.all.contains_key(url) || !c.prefs.flag("previa", true) || links::off(c.quiet) { return None; }
        let Slot::Some(p) = self.ask(c, url) else { return None };
        let t = ui.th;
        let big = p.big && p.image.is_some();
        let most = 460.0f32.min(room);
        let size = p.image.as_ref().map(|i| { let (w, h) = (i.w as f32, i.h as f32); if big { let k = (400.0 / w).min(300.0 / h).min((most - 24.0) / w).min(1.0); ((w * k).round().max(1.0), (h * k).round().max(1.0)) } else { (80.0, 80.0) } });
        let tw = most - 24.0 - if big { 0.0 } else { size.map_or(0.0, |s| s.0 + 14.0) };
        let (mut at, mut wide) = (12.0, 0.0f32);
        let mut o = Lay { r: Rect::default(), card: p.clone(), site: None, title: None, desc: None, img: None };
        if !p.site.is_empty() { wide = wide.max(ui.width(&p.site, txt(12.0)).min(tw)); o.site = Some(rect(12.0, at, tw, 17.0)); at += 20.0; }
        if !p.title.is_empty() { let x = ui.g.text(&p.title, BODY.w(600), tw, Wrap::Many); wide = wide.max(x.w); let h = x.h; o.title = Some((x, at)); at += h + 3.0; }
        if !p.desc.is_empty() { let x = ui.g.rich(&p.desc, txt(13.5), tw, Wrap::Lines(3), &[Span { from: 0, to: p.desc.len(), color: t.muted, weight: 400, under: false, pad: 0.0 }]); wide = wide.max(x.w); let h = x.h; o.desc = Some((x, at)); at += h + 3.0; }
        if at > 12.0 { at -= 3.0; }
        let mut w = wide.ceil() + 24.0;
        if let Some((iw, ih)) = size {
            if big { if at > 12.0 { at += 10.0; } o.img = Some(rect(12.0, at, iw, ih)); at += ih; w = w.max(iw + 24.0); } else { w = w + 14.0 + iw; o.img = Some(rect(w - 12.0 - iw, 12.0, iw, ih)); at = at.max(12.0 + ih); }
        }
        o.r = rect(0.0, y, w.min(most), at + 12.0);
        Some(o)
    }
}
impl Chat {
    pub(super) fn link_card(&mut self, c: &mut Core, ui: &mut Ui, m: &Msg, l: &Lay, x: f32, y: f32) {
        let (t, r, p) = (ui.th, l.r.shift(x, y), &l.card);
        self.hit(ui, id((&m.id, "cartão")), r, &format!("cartão {}", p.title), &m.id);
        ui.g.fill(r, 11.0, t.panel2);
        if let Some(q) = l.site { ui.label(q.shift(r.x, r.y), &p.site, txt(12.0), t.faint); }
        let mut go = false;
        if let Some((tx, ty)) = &l.title {
            let q = rect(r.x + 12.0, r.y + ty, tx.w, tx.h);
            let a = self.hit(ui, id((&m.id, "título do link")), q, &p.title, &m.id);
            ui.hand(&a);
            if a.hover { ui.tip(&a, &wrap_tip(&p.url), Side::Below); let x = ui.g.rich(&p.title, BODY.w(600), tx.w + 1.0, Wrap::Many, &[Span { from: 0, to: p.title.len(), color: t.text, weight: 600, under: true, pad: 0.0 }]); ui.g.put(&x, q.x, q.y, t.text); } else { ui.g.put(tx, q.x, q.y, t.text); }
            go |= a.click || a.middle;
        }
        if let Some((tx, ty)) = &l.desc { ui.g.put(tx, r.x + 12.0, r.y + ty, t.muted); }
        if let (Some(q), Some(i)) = (l.img, &p.image) {
            let q = q.shift(r.x, r.y);
            let a = self.hit(ui, id((&m.id, "imagem do link")), q, "imagem do link", &m.id);
            ui.hand(&a);
            let key = id(("cartão", &p.url));
            match ui.g.img(key).or_else(|| if ui.g.dry { None } else { ui.g.load(key, i) }) { Some(g) => ui.g.image(&g, q, 8.0, Fit::Cover, 0), None => ui.g.fill(q, 8.0, t.panel3) }
            go |= a.click || a.middle;
        }
        if go { go_url(c, &p.url); }
    }
}
