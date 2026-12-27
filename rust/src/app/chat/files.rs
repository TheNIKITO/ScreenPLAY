//! Anexos que chegaram: miniaturas, arquivos para baixar e a imagem aberta grande.
use super::*;
use crate::{data::{Att, AttKind}, picture::{self, Picture}};
use crate::big::{Act, View};
use dialogs::Item;

const BIG_BTN: BtnOpt = BtnOpt { icon_size: 15.0, ..SM };

const FULL: usize = 12;   // imagens inteiras que ficam guardadas para reabrir na hora
struct Down { p: f32, /** pergunta onde salvar quando terminar */ save: bool }
#[derive(Default)]
pub struct Files { busy: HashSet<Id>, bad: HashSet<Id>, down: HashMap<String, Down>, saved: HashMap<String, PathBuf>, full: VecDeque<(String, Arc<Vec<u8>>)>, /** a imagem grande que está na placa */ big: Id }
pub struct Viewer { t: Target, a: Att, bad: bool }

impl Files {
    /// Falta abrir esta imagem? (na pintura; nem as que já estão abrindo, nem as que não abrem)
    pub fn wants(&mut self, ui: &Ui, key: Id) -> bool { !ui.g.dry && !self.bad.contains(&key) && self.busy.insert(key) }
    /// Abre em outra thread, duas por vez, e põe na placa quando ficar pronta.
    pub fn open(&self, c: &Core, key: Id, make: impl FnOnce() -> Option<Picture> + Send + 'static) {
        static TWO: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        let bus = c.bus.clone();
        crate::rt().spawn(async move {
            let _turn = TWO.acquire().await;
            let p = tokio::task::spawn_blocking(make).await.ok().flatten();
            bus.send(move |sp, ui| { sp.chat.files.busy.remove(&key); if p.and_then(|p| ui.g.load(key, &p)).is_none() { sp.chat.files.bad.insert(key); } });
        });
    }
    fn whole(&self, fid: &str) -> Option<Arc<Vec<u8>>> { self.full.iter().find(|x| x.0 == fid).map(|x| x.1.clone()) }
}
/// Tamanho do anexo na conversa.
pub fn size_of(a: &Att, room: f32) -> (f32, f32) {
    match &a.kind {
        AttKind::Image { w, h, .. } => {
            let (w, h) = (if *w > 0 { *w as f32 } else { 380.0 }, if *h > 0 { *h as f32 } else { 300.0 });
            let k = (380.0 / w).min(300.0 / h).min(1.0);
            let (w, h) = ((w * k).round().max(40.0), (h * k).round().max(40.0));
            let k = (room / w).min(1.0);
            ((w * k).round(), (h * k).round().max(20.0))
        }
        AttKind::File => (420.0f32.min(room), 62.0),
        AttKind::Direct { .. } => (480.0f32.min(room), 62.0),
    }
}
/// Imagem parada ou animada (só anda com a janela em uso).
fn paint(ui: &mut Ui, i: &Img, r: Rect, k: f32, fit: Fit) {
    let ms = if i.moves() && ui.focused { let ms = (ui.secs() * 1000.0) as u64; ui.after(Duration::from_millis(i.left(ms).max(10))); ms } else { 0 };
    ui.g.image(i, r, k, fit, ms);
}
pub fn reveal(c: &Core, p: &std::path::Path) { if c.quiet { crate::log(&format!("[pasta] {}", p.display())); } else { os::show_in_folder(p); } }
/// Pergunta onde salvar (em outra thread, para o app não congelar) e grava. Nos testes vai direto para a pasta dos ajustes.
fn store(c: &Core, a: &Att, b: Arc<Vec<u8>>) {
    let (bus, name, fid, owner, dir) = (c.bus.clone(), a.name.clone(), a.fid.clone(), c.hwnd, c.quiet.then(|| c.dir.clone()));
    std::thread::spawn(move || {
        let Some(p) = (match dir { Some(d) => Some(os::unique_path(&d, &name)), None => os::save_as(owner, &name) }) else { return };
        let r = std::fs::write(&p, &**b);
        bus.send(move |sp, _| match r {
            Ok(()) => {
                sp.chat.files.saved.insert(fid, p.clone());
                sp.c.push_toast(format!("Salvo em {} — clique para mostrar na pasta.", p.display()), Tone::Info, 6000, false, Some(Box::new(move |sp, _| reveal(&sp.c, &p))));
            }
            Err(e) => sp.c.toast_for(format!("Não consegui salvar em {} ({e}).", p.display()), Tone::Err, 6000),
        });
    });
}

impl Chat {
    pub(super) fn attachment(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, m: &Msg, r: Rect) {
        let Some(a) = &m.att else { return };
        let t = ui.th;
        let p = self.hit(ui, id((&m.id, "anexo")), r, &a.name, &m.id);
        ui.g.fill(r, 11.0, t.panel2);
        if let AttKind::Image { thumb, .. } = &a.kind {
            ui.hand(&p);
            let key = id(("mini", &a.fid));
            match ui.g.img(key) {
                Some(i) => paint(ui, &i, r, 11.0, Fit::Cover),
                None if self.files.bad.contains(&key) => ui.g.icon("file", r.mid(24.0, 24.0), t.faint),   // miniatura estragada: ainda dá para abrir a inteira
                None => if self.files.wants(ui, key) { let u = thumb.clone(); self.files.open(c, key, move || picture::from_url(&u, 480)); }
            }
            if p.hover { ui.tip(&p, &format!("{}\nClique para abrir", wrap_tip(&a.name)), Side::Above); }
            if p.click { self.show(c, k.t.clone(), a.clone()); }
            return;
        }
        if let AttKind::Direct { .. } = a.kind { return self.direct(c, ui, k, m, a, r, p); }
        ui.g.icon("file", rect(r.x + 14.0, r.y + 17.0, 28.0, 28.0), t.muted);
        let mut end = r.r() - 14.0;
        if a.kind == AttKind::File {
            let down = self.files.down.get(&a.fid).map(|d| d.p);
            let done = down.is_none() && self.files.saved.contains_key(&a.fid);
            let label = match down { Some(p) => format!("{:.0}%", p * 100.0), None => if done { "Abrir pasta" } else { "Baixar" }.into() };
            let o = BtnOpt { icon: if down.is_some() { "" } else if done { "folder" } else { "download" }, icon_size: 15.0, ..SM }.off(down.is_some());
            let w = ui.button_w(&label, o, 11.0).max(52.0);
            let key = id((&m.id, "baixar"));
            self.ids.push((key, m.id.clone()));
            if ui.button(key, rect(end - w, r.cy() - 16.0, w, 32.0), &label, Btn::Normal, o).click {
                match self.files.saved.get(&a.fid).filter(|p| p.exists()).cloned() { Some(p) => reveal(c, &p), None => { self.files.saved.remove(&a.fid); self.fetch(c, k.t.clone(), a.clone(), true); } }
            }
            end -= w + 12.0;
        }
        let q = rect(r.x + 54.0, r.y + 12.0, end - r.x - 54.0, 21.0);
        ui.label(q, &a.name, BODY.w(600), t.text);
        if p.hover && ui.over(q) && ui.width(&a.name, BODY.w(600)) > q.w { ui.tip(&Resp { r: q, ..p }, &wrap_tip(&a.name), Side::Above); }
        ui.label(rect(q.x, q.b(), q.w, 17.0), &text::size(a.size), txt(12.0), t.muted);
    }
    // ---------------- arquivo grande: vai direto de um PC para o outro ----------------
    fn big_view(&self, c: &mut Core, k: &Talk, m: &Msg, a: &Att) -> (View, String) {
        let name = self.author(c, k, &m.uid, &m.name);
        let away = c.away(&m.uid);
        (c.big.view(&a.fid, a.size, &name, away), name)
    }
    /// Largura do botão e altura do texto de baixo (pode ter mais de uma linha).
    fn big_size(ui: &mut Ui, v: &View, w: f32) -> (f32, f32) {
        let bw = v.btn.as_ref().map_or(0.0, |b| ui.button_w(b.0, BIG_BTN.ico(b.1), 11.0));
        let max = w - 68.0 - if bw > 0.0 { bw + 12.0 } else { 0.0 };
        (bw, ui.edit_height(&v.text, txt(12.0), max.max(60.0)))
    }
    pub(super) fn direct_h(&self, c: &mut Core, ui: &mut Ui, k: &Talk, m: &Msg, w: f32) -> Option<f32> {
        let a = m.att.as_ref().filter(|a| matches!(a.kind, AttKind::Direct { .. }))?;
        let v = self.big_view(c, k, m, a).0;
        Some((45.0 + Self::big_size(ui, &v, w).1 + if v.p.is_some() { 11.0 } else { 0.0 }).max(62.0).ceil())
    }
    #[allow(clippy::too_many_arguments)]
    fn direct(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, m: &Msg, a: &Att, r: Rect, p: Resp) {
        let t = ui.th;
        let (v, name) = self.big_view(c, k, m, a);
        let (bw, h) = Self::big_size(ui, &v, r.w);
        ui.g.icon("file", rect(r.x + 14.0, r.cy() - 14.0, 28.0, 28.0), t.muted);
        let mut end = r.r() - 14.0;
        if let Some((label, icon, tip, act)) = v.btn {
            let key = id((&m.id, "arquivo grande"));
            self.ids.push((key, m.id.clone()));
            let q = ui.button(key, rect(end - bw, r.cy() - 16.0, bw, 32.0), label, Btn::Normal, BIG_BTN.ico(icon));
            if !tip.is_empty() { ui.tip(&q, &wrap_tip(&tip), Side::Above); }
            if q.click {
                match act {
                    Act::Show(p) => reveal(c, &p),
                    Act::Cancel => c.big.cancel(&a.fid),
                    Act::Get => c.big.get(a, &m.uid, &name, c.hwnd, c.quiet.then(|| c.dir.clone())),
                }
            }
            end -= bw + 12.0;
        }
        let mut b = rect(r.x + 54.0, r.y + 12.0, end - r.x - 54.0, r.h - 24.0);
        let q = b.top(21.0);
        ui.label(q, &a.name, BODY.w(600), t.text);
        if p.hover && ui.over(q) && ui.width(&a.name, BODY.w(600)) > q.w { ui.tip(&Resp { r: q, ..p }, &wrap_tip(&a.name), Side::Above); }
        let q = b.top(h);
        self.hit(ui, id((&m.id, "estado do arquivo")), q, &v.text, &m.id);
        ui.para(q, &v.text, txt(12.0), t.muted);
        if let Some(p) = v.p {
            let q = rect(b.x, b.y + 7.0, b.w, 4.0);
            let w = ui.ease(id((&a.fid, "barra")), q.w * p.clamp(0.0, 1.0), 0.25);
            ui.g.fill(q, 2.0, t.line2);
            if w > 0.5 { ui.g.fill(rect(q.x, q.y, w, q.h), 2.0, t.text); }
        }
    }
    pub(super) fn att_menu(&self, k: &Talk, m: &Msg, l: &mut Vec<Item>) {
        let Some(a) = m.att.clone().filter(|a| !matches!(a.kind, AttKind::Direct { .. })) else { return };
        let (t, b, t2) = (k.t.clone(), a.clone(), k.t.clone());
        let image = a.kind != AttKind::File;
        if image { l.push(Item::new("popout", "Abrir imagem", move |sp, _| sp.chat.show(&mut sp.c, t, a))); }
        l.push(Item::new("download", if image { "Salvar imagem" } else { "Baixar arquivo" }, move |sp, _| sp.chat.fetch(&mut sp.c, t2, b, true)));
    }
    /// Baixa o anexo; `save` = depois pergunta onde salvar.
    fn fetch(&mut self, c: &mut Core, t: Target, a: Att, save: bool) {
        if let Some(b) = self.files.whole(&a.fid) { if save { store(c, &a, b); } return; }
        if let Some(d) = self.files.down.get_mut(&a.fid) { d.save |= save; return; }
        self.files.down.insert(a.fid.clone(), Down { p: 0.0, save });
        let (db, bus, fid) = (c.db.clone(), c.bus.clone(), a.fid.clone());
        let on = move |p: f32| { let f = fid.clone(); bus.send(move |sp, _| if let Some(d) = sp.chat.files.down.get_mut(&f) { d.p = p; }) };
        c.go(async move { (db.download(&t, &a, on).await, a) }, move |sp, _, (r, a)| {
            let save = sp.chat.files.down.remove(&a.fid).is_some_and(|d| d.save);
            match r {
                Ok(b) => {
                    let b = Arc::new(b);
                    if a.kind != AttKind::File { sp.chat.files.full.push_back((a.fid.clone(), b.clone())); if sp.chat.files.full.len() > FULL { sp.chat.files.full.pop_front(); } }
                    if save { store(&sp.c, &a, b); }
                }
                Err(e) => {
                    if let Some(v) = sp.chat.view.as_mut().filter(|v| v.a.fid == a.fid) { v.bad = true; }
                    if save { sp.c.toast(group_err(&e, "Não consegui baixar o arquivo"), Tone::Err); }
                }
            }
        });
    }

    // ---------------- imagem grande ----------------
    fn show(&mut self, c: &mut Core, t: Target, a: Att) {
        self.pick = None;
        self.view = Some(Viewer { t: t.clone(), a: a.clone(), bad: false });
        self.fetch(c, t, a, false);
    }
    /// A miniatura aparece na hora; a imagem inteira entra no lugar quando chega.
    pub(super) fn viewer(&mut self, c: &mut Core, ui: &mut Ui) {
        let big = self.view.as_ref().map_or(0, |v| id(("inteira", &v.a.fid)));
        if self.files.big != 0 && self.files.big != big { ui.g.unload(self.files.big); self.files.big = 0; }   // 16 MB que não precisam ficar na placa
        let Some(v) = &self.view else { return };
        let AttKind::Image { w, h, .. } = v.a.kind else { return };
        let (t, a, win) = (v.t.clone(), v.a.clone(), ui.win);
        let mut close = ui.block(id("visor"), win).press;
        ui.g.fill(win, 0.0, BLACK.a(0.88));
        let (w0, h0) = (w.max(1) as f32, h.max(1) as f32);
        let k = (2048.0 / w0.max(h0)).min(1.0);
        let k = k * ((win.w * 0.92).min(1600.0) / (w0 * k)).min((win.h - 160.0).max(80.0) / (h0 * k)).min(1.0);
        let (iw, ih) = ((w0 * k).round().max(1.0), (h0 * k).round().max(1.0));
        let r = rect(ui.g.snap(win.cx() - iw / 2.0), ui.g.snap((win.h - ih - 44.0) / 2.0), iw, ih);
        ui.hit_as(id("imagem aberta"), r, "imagem aberta");
        ui.g.fill(r, 10.0, hex(0x111111));
        let img = ui.g.img(big);
        if img.is_some() { self.files.big = big; }
        else if let Some(b) = self.files.whole(&a.fid) { if self.files.wants(ui, big) { self.files.open(c, big, move || picture::decode(&b, 2048)); } }
        if let Some(i) = img.or_else(|| ui.g.img(id(("mini", &a.fid)))) { paint(ui, &i, r, 10.0, Fit::Contain); }
        // Nome, tamanho, salvar e fechar
        let f = txt(13.5);
        let note = match self.files.down.get(&a.fid) { _ if v.bad => "Não consegui carregar a imagem inteira.".into(), Some(d) => format!("Carregando {:.0}%…", d.p * 100.0), None => format!("{w}×{h} · {}", text::size(a.size)) };
        let (nw, tw, bw) = (ui.width(&a.name, f.w(600)).min(win.w * 0.5), ui.width(&note, f), ui.button_w("Salvar imagem", SM, 11.0));
        let mut b = rect(win.cx() - (nw + tw + bw + 70.0) / 2.0, r.b() + 10.0, nw + tw + bw + 70.0, 34.0);
        ui.hit(id("barra do visor"), b);
        ui.label(b.left(nw + 1.0), &a.name, f.w(600), hex(0xdddddd));
        b.left(11.0);
        ui.label(b.left(tw + 1.0), &note, f, hex(0xa0a7af));
        b.left(11.0);
        let q = b.left(bw).mid(bw, 32.0);
        let p = ui.hit_as(id("salvar imagem"), q, "Salvar imagem");
        ui.hand(&p);
        ui.g.fill(q, 9.0, if p.hover { hex(0x3a3f46) } else { hex(0x2a2e33) });
        ui.label_mid(q, "Salvar imagem", txt(13.0).w(600), WHITE);
        b.left(12.0);
        close |= ui.icon_button(id("fechar imagem"), b, "close", 18.0, hex(0xdddddd), WHITE, WHITE.a(0.16), 8.0, "Fechar (Esc)").click;
        if p.click { self.fetch(c, t, a, true); }
        if close { self.view = None; }
    }
}
