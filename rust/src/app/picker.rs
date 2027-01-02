//! Escolher o que transmitir: um monitor, vários juntos, uma janela, a câmera ou só o áudio de um programa.
use super::*;
use crate::{media::{audio_out, program, camera::{self, Camera, Dev, State}, capture::Source, present::Slot, sources::{self, Item}, video_out::Quality}, picture::Picture};
use std::sync::atomic::{AtomicU64, Ordering};

/// A aba da câmera. A prévia já é a câmera de verdade, na qualidade escolhida nas configurações; ao transmitir ela segue aberta.
struct Eye { cam: Arc<Camera>, slot: Arc<Slot>, cams: Option<Vec<Dev>>, mics: Vec<(String, String)> }
#[derive(Default)]
pub struct Picker {
    pub open: bool, was: bool, focused: bool,
    windows: bool, /** dos programas, só o áudio (anda junto com `windows`) */ only: bool, eye: Option<Eye>, picked: Vec<Source>, items: Option<Vec<Item>>, pics: HashMap<Id, Picture>,
    /// Muda a cada vez que abre: resposta de uma lista antiga é jogada fora.
    turn: u64,
    /// Testes: abre mesmo fora de uma sala.
    #[cfg(feature = "teste")] pub demo: bool,
}
const TIP: Font = txt(12.5).lh(1.5);
const TIPS: [&str; 2] = ["A sua prévia aparece espelhada; quem assiste vê do jeito certo.", "Quer essa câmera no OBS também? Tire a webcam do OBS (ela não abre em dois programas) e, depois de transmitir, use o botão Link OBS da sua prévia como Fonte de navegador."];
static TURN: AtomicU64 = AtomicU64::new(0);
fn mini(s: Source) -> Id { match s { Source::Screen(h) => id(("miniatura da tela", h)), Source::Window(h) => id(("miniatura da janela", h)), Source::Camera(n) => id(("miniatura da câmera", n)), Source::Sound(n) => id(("miniatura do som", n)) } }
fn icon(s: Source) -> Id { id((mini(s), "ícone")) }

impl Picker {
    fn start(&mut self, c: &Core, ui: &Ui) {
        self.was = true;
        self.only = c.prefs.str("escolher.tipo") == "som";
        self.windows = self.only || c.prefs.str("escolher.tipo") == "janela";
        if c.prefs.str("escolher.tipo") == "camera" { self.look(c, true); }
        self.list(c, ui);
    }
    /// Abre a câmera escolhida (ou a primeira, se ela não está mais ligada). `all` = procura também o que tem neste PC.
    fn look(&mut self, c: &Core, all: bool) {
        let old = self.eye.take();   // solta a de antes primeiro: ela só abre em um lugar por vez
        let (cams, mics) = old.map(|e| (e.cams, e.mics)).unwrap_or_default();
        let (h, fps) = c.quality();
        let (a, b) = (c.bus.clone(), c.bus.clone());
        let slot = Slot::new(Arc::new(move || a.send(|_, _| {})));
        let cam = Camera::open(c.prefs.str("escolher.camera"), Quality { w: h * 16 / 9, h, fps }, Some(slot.clone()), Arc::new(move || b.send(|_, _| {})));
        self.eye = Some(Eye { cam, slot, cams, mics });
        if !all { return; }
        let bus = c.bus.clone();
        let _ = std::thread::Builder::new().name("câmeras".into()).spawn(move || {
            let (cams, mics) = (camera::list(), audio_out::mics());
            bus.send(move |sp, _| if let Some(e) = &mut sp.picker.eye { (e.cams, e.mics) = (Some(cams), mics); });
        });
    }
    /// Lista tudo numa thread à parte; as miniaturas vão chegando uma a uma.
    fn list(&mut self, c: &Core, ui: &Ui) {
        self.focused = ui.focused;
        self.turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        let (bus, n, first, all) = (c.bus.clone(), self.turn, self.windows, c.prefs.flag("escolher.todos", false));
        let k = ui.g.scale;
        let _ = std::thread::Builder::new().name("miniaturas".into()).spawn(move || {
            let mut l = sources::list();
            let list = l.clone();
            bus.send(move |sp, _| { let p = &mut sp.picker; if p.turn == n { p.picked.retain(|x| list.iter().any(|i| i.source == *x)); let fresh = p.items.replace(list).is_none(); if fresh && !p.windows { p.usual(all); } } });
            l.sort_by_key(|i| i.screen() == first);   // primeiro as da aba aberta
            for i in l {
                if TURN.load(Ordering::Relaxed) != n { return; }
                let s = i.source;
                let found = [match s { Source::Window(h) => sources::icon(h).map(|p| (icon(s), p)), _ => None }, sources::thumb(s, ((300.0 * k) as u32, (169.0 * k) as u32)).map(|p| (mini(s), p))];
                bus.send(move |sp, ui| if sp.picker.turn == n { for (key, p) in found.into_iter().flatten() { ui.g.load(key, &p); sp.picker.pics.insert(key, p); } });
            }
        });
    }
    /// Já deixa marcada a tela principal — ou todas, se da última vez foram todas.
    fn usual(&mut self, all: bool) {
        let s: Vec<&Item> = self.items.iter().flatten().filter(|i| i.screen()).collect();
        self.picked = if all { s.iter().map(|i| i.source).collect() } else { s.iter().find(|i| i.main).or(s.first()).map(|i| i.source).into_iter().collect() };
    }
    #[cfg(feature = "teste")]
    pub fn state(&self) -> serde_json::Value { serde_json::json!({ "camera": self.eye.as_ref().map(|e| format!("{:?}", e.cam.state())), "aberto": self.open, "escolhidos": self.items.iter().flatten().filter(|i| self.picked.contains(&i.source)).map(|i| i.label.clone()).collect::<Vec<_>>(), "fotos": self.pics.len() }) }
    fn close(&mut self) { TURN.fetch_add(1, Ordering::Relaxed); *self = Picker::default(); }
    fn go(&mut self, c: &mut Core) {
        if let Some(e) = &self.eye {
            if !e.cam.on() { return; }
            let mic = self.mic(c);
            e.cam.show(None);
            c.prefs.set("escolher.tipo", "camera");
            let (h, fps) = c.quality();
            c.share(Share { sources: vec![], quality: Quality { w: h * 16 / 9, h, fps }, audio: false, camera: Some((e.cam.clone(), mic)) });
            return self.close();
        }
        let list: Vec<(Source, String)> = self.items.iter().flatten().filter(|i| self.picked.contains(&i.source)).map(|i| (i.source, if i.short.is_empty() { i.label.clone() } else { i.short.clone() })).collect();
        if list.is_empty() { return; }
        if self.only {
            let pid = match list[0].0 { Source::Window(h) => program::of(h), _ => 0 };
            c.prefs.set("escolher.tipo", "som");
            // O cartão parado não precisa de mais que isto: quase toda a internet fica para o som.
            c.share(Share { sources: vec![(Source::Sound(pid), program::name(pid).unwrap_or_else(|| "O programa".into()))], quality: Quality { w: program::SIZE.0, h: program::SIZE.1, fps: 10 }, audio: true, camera: None });
            return self.close();
        }
        c.prefs.set("escolher.tipo", if self.windows { "janela" } else { "tela" });
        if !self.windows { c.prefs.set("escolher.todos", list.len() > 1); }
        let (h, fps) = c.quality();
        c.share(Share { sources: list, quality: Quality { w: h * 16 / 9, h, fps }, audio: c.prefs.flag("som.pc", true), camera: None });
        self.close();
    }

    /// O microfone guardado, se ainda está ligado.
    fn mic(&self, c: &Core) -> String {
        let was = c.prefs.str("escolher.microfone");
        let there = self.eye.as_ref().is_some_and(|e| !e.mics.is_empty() && (was == "default" || e.mics.iter().any(|m| m.0 == was)));
        if there { was.into() } else { String::new() }
    }
    /// Página da câmera: a prévia (espelhada) e as escolhas.
    fn camera(&mut self, c: &mut Core, ui: &mut Ui, view: Rect, mut o: Rect) {
        let t = ui.th;
        let Some(e) = &self.eye else { return };
        ui.g.fill(view, 12.0, BLACK);
        let state = e.cam.state();
        if matches!(state, State::On { .. }) { ui.g.video_as(&e.slot, view, 12.0, true); }
        let msg = match &state { State::On { .. } => "", State::Opening => "Abrindo a câmera…", State::Off(s) => s };
        if !msg.is_empty() {
            let (f, soft) = (txt(13.5).lh(1.45), hex(0xa0a7af));
            let w = view.w - 44.0;
            let h = ui.lines(msg, f, w).len() as f32 * 13.5 * 1.45;
            ui.para_mid(view.mid(w, h), msg, f, soft);
        }
        let (cams, mics) = (e.cams.clone().unwrap_or_default(), e.mics.clone());
        let f = txt(13.0).w(600);
        ui.label(o.top(17.0), "Câmera", f, t.muted);
        o.top(6.0);
        let (was, r, key) = (c.prefs.str("escolher.camera").to_string(), o.top(38.0), id("qual câmera"));
        let cur = cams.iter().find(|d| d.id == was).or(cams.first()).cloned();
        let name = cur.as_ref().map_or(if matches!(state, State::Off(_)) { "Nenhuma câmera" } else { "Câmera" }, |d| &d.name).to_string();
        let open = c.menu.as_ref().is_some_and(|m| m.from == key);
        if kit::select(ui, key, r, &name, open, "Câmera").click && !cams.is_empty() {
            let items = cams.into_iter().map(|d| { let on = cur.as_ref().is_some_and(|x| x.id == d.id); dialogs::Item { sel: on, ..dialogs::Item::new(if on { "check" } else { "" }, d.name, move |sp, _| { sp.c.prefs.set("escolher.camera", d.id); if sp.picker.eye.is_some() { sp.picker.look(&sp.c, false); } }) } }).collect();
            c.toggle_menu(dialogs::Menu { items, at: (r.x, r.b() + 4.0), up: false, from: key, w: r.w });
        }
        o.top(14.0);
        ui.label(o.top(17.0), "Microfone", f, t.muted);
        o.top(6.0);
        let (now, r, key) = (self.mic(c), o.top(38.0), id("qual microfone"));
        let mut list = vec![(String::new(), "Sem microfone (falo pelo Discord)".to_string())];
        if !mics.is_empty() { list.push(("default".into(), "Microfone padrão do Windows".into())); list.extend(mics); }
        let name = list.iter().find(|m| m.0 == now).map_or("", |m| &m.1).to_string();
        let open = c.menu.as_ref().is_some_and(|m| m.from == key);
        if kit::select(ui, key, r, &name, open, "Microfone").click {
            let items = list.into_iter().map(|(i, n)| { let on = i == now; dialogs::Item { sel: on, ..dialogs::Item::new(if on { "check" } else { "" }, n, move |sp, _| sp.c.prefs.set("escolher.microfone", i)) } }).collect();
            c.toggle_menu(dialogs::Menu { items, at: (r.x, r.b() + 4.0), up: false, from: key, w: r.w });
        }
        for s in TIPS { o.top(14.0); let h = ui.para(o, s, TIP, t.muted); o.top(h); }
    }
    pub fn draw(&mut self, c: &mut Core, ui: &mut Ui) {
        #[cfg(feature = "teste")] let demo = self.demo; #[cfg(not(feature = "teste"))] let demo = false;
        if self.open && !demo && (c.room.as_ref().is_none_or(|r| !r.snap.entered) || c.sharing()) { self.open = false; }   // saiu da sala com o seletor aberto
        if !self.open { if self.was { self.close(); } return; }
        if !self.was { self.start(c, ui); }
        // Voltou de outro programa: pode ter aberto o jogo agora.
        if ui.focused && !self.focused { self.list(c, ui); }
        self.focused = ui.focused;
        let t = ui.th;
        let eye = self.eye.is_some();
        let items: Vec<Item> = if eye { vec![] } else { self.items.iter().flatten().filter(|i| i.screen() != self.windows && (self.only || !i.min)).cloned().collect() };
        let many = !eye && !self.windows && items.len() > 1;

        // Tamanho da folha: o que a lista pede, até a altura da janela.
        let w = 900f32.min(ui.win.w - 48.0);
        let inner = w - 44.0;
        let cols = ((inner + 12.0) / 242.0).floor().max(1.0);
        let cw = (inner - 12.0 * (cols - 1.0)) / cols;
        let ch = 8.0 + (cw - 16.0) * 9.0 / 16.0 + 9.0 + 19.0 + 10.0;
        let small = if items.len() > 2 { 118.0 } else { 168.0 };
        let all_h = small * 9.0 / 16.0 + 24.0;
        let rows = (items.len() as f32 / cols).ceil();
        let tall = (32.0 + if many { all_h + 12.0 } else { 0.0 } + (rows * (ch + 12.0) - 12.0).max(0.0)).max(220.0);
        const OPTS: f32 = 270.0;
        let side = if eye { 2.0 * 61.0 + 14.0 + TIPS.iter().map(|s| 14.0 + ui.g.text(s, TIP, OPTS, Wrap::Many).h).sum::<f32>() } else { 0.0 };
        let view = (inner - 20.0 - OPTS) * 9.0 / 16.0;
        let tall = if eye { 32.0 + side.max(view) } else { tall };
        let (top, foot) = (18.0 + 36.0 + 9.0 + 38.0, 68.0);
        let (r, out) = kit::modal(ui, id("seletor"), w, top + tall + foot);
        let mut b = r;
        if out { self.open = false; }

        let mut head_r = b.top(54.0).pad(22.0, 18.0, 18.0, 0.0);
        if ui.icon_button(id("fechar seletor"), head_r.right(36.0), "close", 18.0, t.muted, t.text, t.panel3, 9.0, "Fechar (Esc)").click { self.open = false; }
        ui.label(head_r, "O que você quer transmitir?", head(21.0).w(600), t.text);

        // Abas
        b.top(9.0);
        let f = txt(15.0).w(600);
        let names = ["Tela inteira", "Uma janela", "Câmera", "Só o áudio"];
        let ws: Vec<f32> = names.iter().map(|n| ui.width(n, f) + 32.0).collect();
        let bar = b.top(38.0);
        let mut x = rect(bar.x + 22.0, bar.y, ws.iter().sum::<f32>() + 8.0, 38.0);
        ui.g.fill(x, 11.0, t.bg);
        x = x.inset(3.0);
        for (i, n) in names.iter().enumerate() {
            let q = x.left(ws[i]);
            x.left(2.0);
            let on = i == if eye { 2 } else if self.only { 3 } else { self.windows as usize };
            let p = ui.hit_as(id(("aba do seletor", i)), q, n);
            ui.hand(&p);
            if on { ui.g.fill(q, 8.0, t.panel3); }
            ui.label_mid(q, n, f, if on || p.hover { t.text } else { t.muted });
            if p.click && !on { if i == 2 { self.look(c, true); } else { self.eye = None; } (self.windows, self.only) = (i == 1 || i == 3, i == 3); self.picked.clear(); if i == 0 { let all = c.prefs.flag("escolher.todos", false); self.usual(all); } ui.scroll_to(id("lista do seletor"), 0.0, false); }
        }

        // Rodapé
        let mut foot = b.bottom(foot).pad(22.0, 14.0, 18.0, 16.0);
        let n = self.picked.len();
        let text = if n > 1 { format!("Transmitir {n} monitores") } else if self.only { "Transmitir áudio".into() } else { "Transmitir".into() };
        let bw = ui.button_w(&text, BtnOpt::default(), 15.0);
        let mut go = ui.button(id("começar"), foot.right(bw), &text, Btn::Primary, BtnOpt::default().off(if eye { !self.eye.as_ref().unwrap().cam.on() } else { n == 0 })).click;
        foot.right(8.0);
        let bw = ui.button_w("Cancelar", BtnOpt::default(), 15.0);
        if ui.button(id("cancelar seletor"), foot.right(bw), "Cancelar", Btn::Normal, BtnOpt::default()).click { self.open = false; }
        foot.right(12.0);
        let sound = c.prefs.flag("som.pc", true);
        let note = if let Some(e) = &self.eye { match e.cam.state() { State::On { size, fps } => format!("Câmera {}×{} · {fps} fps · {} microfone", size.0, size.1, if self.mic(c).is_empty() { "sem" } else { "com" }), _ => String::new() } }
            else if n > 1 { format!("Os {n} monitores vão juntos numa transmissão só{}.", if sound { ", com o som do PC (sem o Discord)" } else { ", sem som" }) }
            else if self.only { "Vai só o som deste programa (no navegador, o de todas as abas). Ninguém vê a janela.".into() }
            else if !sound { "Sem som.".into() } else if self.windows { "Com o som só deste app. O microfone não vai junto.".into() } else { "Com o som do PC, sem o Discord. O microfone não vai junto.".to_string() };
        ui.label(foot, &note, txt(13.0), t.muted);

        // Cartões
        let key = id("lista do seletor");
        let y = ui.scroll(key, b, tall);
        ui.g.clip(b);
        let mut top = b.y + 16.0 - y;
        if eye { let p = rect(b.x + 22.0, top, inner, tall - 32.0); self.camera(c, ui, rect(p.x, p.y, inner - 20.0 - OPTS, view), rect(p.r() - OPTS, p.y, OPTS, p.h)); }
        else if items.is_empty() { let text = if self.items.is_some() { "Nada para mostrar aqui." } else { "Carregando…" }; ui.label_mid(rect(b.x, b.y, b.w, 220f32.min(b.h)), text, txt(15.0), t.muted); }
        if many {
            let q = rect(b.x + 22.0, top, inner, all_h);
            top += all_h + 12.0;
            let on = items.iter().all(|i| self.picked.contains(&i.source));
            let title = if items.len() == 2 { "Os dois monitores juntos".to_string() } else { format!("Os {} monitores juntos", items.len()) };
            let p = card(ui, id("todos os monitores"), q, on, &title);
            let mut in_r = q.inset(12.0);
            for i in &items { let m = in_r.left(small); self.shot(ui, i.source, m); in_r.left(4.0); }
            in_r.left(14.0);
            let (more, f, tw) = ("Seus amigos veem todos na mesma transmissão e podem separar em janelas.", txt(13.0), in_r.w - 12.0);
            let th = ui.g.text(more, f, tw, Wrap::Many).h;
            let y0 = in_r.cy() - (25.0 + th) / 2.0;
            ui.label(rect(in_r.x, y0, tw, 22.0), &title, head(17.0).w(600), t.text);
            ui.para(rect(in_r.x, y0 + 25.0, tw, th), more, f, t.muted);
            if p.click || p.double { self.picked = items.iter().map(|i| i.source).collect(); go |= p.double; }
        }
        for (i, it) in items.iter().enumerate() {
            let q = rect(b.x + 22.0 + (i as f32 % cols) * (cw + 12.0), top + (i as f32 / cols).floor() * (ch + 12.0), cw, ch);
            if q.b() < b.y || q.y > b.b() { continue; }
            let on = self.picked.contains(&it.source);
            let p = card(ui, id(("fonte", mini(it.source))), q, on, &it.label);
            let mut in_r = q.pad(8.0, 8.0, 8.0, 10.0);
            let m = in_r.top((cw - 16.0) * 9.0 / 16.0);
            self.shot(ui, it.source, m);
            if it.min { if let Some(i) = self.pic(ui, icon(it.source)) { ui.g.image(&i, m.mid(44.0, 44.0), 0.0, Fit::Contain, 0); } }
            in_r.top(9.0);
            let mut name = in_r.pad(4.0, 0.0, 4.0, 0.0);
            if let Some(i) = self.pic(ui, icon(it.source)) { let s = name.left(16.0).mid(16.0, 16.0); ui.g.image(&i, s, 0.0, Fit::Contain, 0); name.left(7.0); }
            let f = txt(13.0).w(500);
            if ui.width(&it.label, f) > name.w { ui.tip(&p, &it.label, Side::Above); }
            ui.label(name, &it.label, f, t.text);
            let mut plus = false;
            if many {   // a caixinha soma ou tira só este
                let z = rect(q.r() - 36.0, q.y + 16.0, 20.0, 20.0);
                let k = ui.check(id(("somar", mini(it.source))), z, on, &format!("Somar {}", it.short));
                ui.tip(&k, "Somar este monitor à transmissão", Side::Below);
                if k.click { if on { self.picked.retain(|s| *s != it.source); } else { self.picked.push(it.source); } }
                plus = k.hover;
            }
            if (p.click || p.double) && !plus { self.picked = vec![it.source]; go |= p.double; }
        }
        ui.g.unclip();
        ui.scrolled(key, b);
        if ui.key(windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN) { go = true; }
        if go { self.go(c); }
    }
    /// Imagem guardada (a placa pode ter reiniciado desde que chegou).
    fn pic(&self, ui: &mut Ui, key: Id) -> Option<std::rc::Rc<Img>> { if ui.g.dry { return None; } ui.g.img(key).or_else(|| ui.g.load(key, self.pics.get(&key)?)) }
    fn shot(&self, ui: &mut Ui, s: Source, r: Rect) { ui.g.fill(r, 7.0, BLACK); if let Some(i) = self.pic(ui, mini(s)) { ui.g.image(&i, r, if (i.w / i.h - r.w / r.h).abs() < 0.02 { 7.0 } else { 0.0 }, Fit::Contain, 0); } }
}
/// Fundo de um cartão que dá para escolher.
fn card(ui: &mut Ui, key: Id, r: Rect, on: bool, label: &str) -> Resp {
    let t = ui.th;
    let p = ui.hit_as(key, r, label);
    ui.hand(&p);
    ui.g.fill(r, 12.0, if on || p.hover { t.panel3 } else { t.panel2 });
    if on { ui.g.halo(r, 12.0, 2.0, t.accent); }
    p
}
