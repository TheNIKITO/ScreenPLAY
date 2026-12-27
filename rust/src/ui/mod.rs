//! Interface própria, no estilo "desenha tudo de novo quando algo muda": sem página da web por baixo.
//! Cada evento (clique, tecla) roda uma passada que só trata a entrada e outra que pinta.
pub mod edit;
pub mod gfx;
pub mod win;
pub use edit::*;
pub use gfx::*;
pub use win::*;
use std::{any::Any, collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, time::{Duration, Instant}};
use windows::Win32::{Foundation::HWND, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

pub type Id = u64;
/// Nome de um pedaço da tela: qualquer coisa que se repita igual a cada quadro.
pub fn id(k: impl Hash) -> Id { let mut h = DefaultHasher::new(); k.hash(&mut h); h.finish() | 1 }

/// As cores (as 15 que a pessoa pode mudar e as que saem delas).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub bg: Rgb, pub panel: Rgb, pub panel2: Rgb, pub panel3: Rgb, pub line: Rgb, pub line2: Rgb, pub text: Rgb, pub muted: Rgb, pub faint: Rgb,
    pub accent: Rgb, pub on_accent: Rgb, pub live: Rgb, pub good: Rgb, pub warn: Rgb, pub bad: Rgb,
}
impl Default for Theme {
    fn default() -> Theme {
        Theme {
            bg: hex(0x0b0c0e), panel: hex(0x15171a), panel2: hex(0x1d2024), panel3: hex(0x282c31), line: hex(0x24282d), line2: hex(0x3a4047), text: hex(0xf3f4f5), muted: hex(0xa0a7af), faint: hex(0x6b737c),
            accent: hex(0xf3f4f5), on_accent: hex(0x0b0c0e), live: hex(0xff3b47), good: hex(0x3ba55d), warn: hex(0xf0b232), bad: hex(0xed4245),
        }
    }
}
impl Theme {
    pub fn well(&self) -> Rgb { self.bg.mix(BLACK, 0.28) }
    pub fn hover(&self) -> Rgb { self.text.a(0.06) }
    /// Fundo com um toque da cor do texto (o "passei o mouse" dos botões).
    pub fn lift(&self, c: Rgb) -> Rgb { c.mix(self.text, 0.14) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key { pub vk: u16, pub ctrl: bool, pub shift: bool, pub alt: bool }
/// O que aconteceu nesta passada.
#[derive(Default)]
pub struct Input {
    pub mouse: Option<(f32, f32)>, pub down: bool, pub press: bool, pub release: bool, pub right: bool, pub middle: bool, /** 1 = clique, 2 = duplo, 3 = triplo */ pub clicks: u8,
    pub wheel: f32, pub key: Option<Key>, pub text: String, pub moved: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cursor { #[default] Arrow, Hand, Text, Grab, Grabbing, NS, EW, NWSE, NESW, No, Hidden }

#[cfg_attr(not(feature = "teste"), allow(dead_code))]   // os testes clicam pelo nome
struct Hit { id: Id, r: Rect, label: String }
/// O que aconteceu com um pedaço da tela.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resp { pub id: Id, pub r: Rect, pub hover: bool, /** apertado agora */ pub down: bool, /** acabou de apertar */ pub press: bool, pub click: bool, pub double: bool, pub right: bool, pub middle: bool }
struct Anim { from: f32, to: f32, start: Instant, secs: f32 }
#[derive(Default, Clone, Copy)]
struct ScrollSt { y: f32, to: f32, max: f32, grab: Option<f32> }
struct Tip { id: Id, text: String, at: Rect, side: Side }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Below, Above }

pub struct Ui {
    pub g: Gfx, pub th: Theme, pub inp: Input, pub hwnd: HWND,
    /// A janela inteira, em pontos do desenho.
    pub win: Rect,
    /// Janela em uso (não está atrás de outra) e aparecendo (não está minimizada).
    pub focused: bool, pub shown: bool, pub maximized: bool, pub full: bool,
    pub now: Instant, pub dt: f32,
    hits: Vec<Hit>, old: Vec<Hit>, zones: Vec<(Id, Rect)>, old_zones: Vec<(Id, Rect)>, tabs: Vec<Id>,
    pub hot: Id, pub active: Id, pub focus: Id, focus_ring: bool, pub press_at: (f32, f32),
    mem: HashMap<Id, Box<dyn Any>>, anims: HashMap<Id, Anim>, scrolls: HashMap<Id, ScrollSt>,
    pub cursor: Cursor, pub caps: Vec<Rect>, pub old_caps: Vec<Rect>, pub max_btn: Rect,
    tip: Option<Tip>, tip_since: Option<(Id, Instant)>,
    /// Próximo quadro sozinho (animação = já; relógio = na hora marcada).
    pub moving: bool, pub wake: Option<Instant>,
    /// Áreas onde qualquer movimento do mouse interessa (botões que somem com o mouse parado).
    pub follow: Vec<Rect>,
    pub cmds: Vec<Cmd>,
}

impl Ui {
    pub fn new(g: Gfx, hwnd: HWND) -> Ui {
        let (w, h) = g.size();
        Ui {
            g, th: Theme::default(), inp: Input::default(), hwnd, win: rect(0.0, 0.0, w, h), focused: false, shown: true, maximized: false, full: false, now: Instant::now(), dt: 0.0,
            hits: vec![], old: vec![], zones: vec![], old_zones: vec![], tabs: vec![], hot: 0, active: 0, focus: 0, focus_ring: false, press_at: (0.0, 0.0),
            mem: HashMap::new(), anims: HashMap::new(), scrolls: HashMap::new(), cursor: Cursor::Arrow, caps: vec![], old_caps: vec![], max_btn: Rect::default(),
            tip: None, tip_since: None, moving: false, wake: None, follow: vec![], cmds: vec![],
        }
    }
    /// Começa uma passada: descobre o que está embaixo do mouse pela última arrumação da tela.
    pub fn begin(&mut self, dry: bool) {
        let t = Instant::now();
        if !dry { self.dt = t.duration_since(self.now).as_secs_f32().min(0.1); self.now = t; self.moving = false; self.wake = None; self.tip = None; self.caps.clear(); self.follow.clear(); self.max_btn = Rect::default(); }
        self.old = std::mem::take(&mut self.hits);
        self.old_zones = std::mem::take(&mut self.zones);
        self.tabs.clear();
        self.hot = self.inp.mouse.and_then(|p| self.old.iter().rev().find(|h| h.r.has(p))).map_or(0, |h| h.id);
        self.cursor = Cursor::Arrow;
        if self.inp.press { self.active = self.hot; self.press_at = self.inp.mouse.unwrap_or_default(); self.focus_ring = false; }
        if dry && self.inp.press && self.focus != 0 && self.hot != self.focus { self.focus = 0; }
        let back = self.th.bg;
        self.g.begin(dry, back);
    }
    pub fn end(&mut self) -> windows::core::Result<()> {
        if let Some(k) = self.inp.key.filter(|k| k.vk == VK_TAB.0 && !k.ctrl && !k.alt) {   // Tab anda pelos campos e botões
            if !self.tabs.is_empty() {
                let (n, i) = (self.tabs.len(), self.tabs.iter().position(|t| *t == self.focus));
                self.focus = self.tabs[match (i, k.shift) { (None, false) => 0, (None, true) => n - 1, (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n }];
                self.focus_ring = true;
            }
        }
        if !self.g.dry { self.old_caps.clone_from(&self.caps); self.draw_tip(); }
        if self.inp.release { self.active = 0; }
        self.g.end()
    }
    /// A tecla é minha: ninguém mais trata nesta passada.
    pub fn key(&mut self, vk: VIRTUAL_KEY) -> bool { let hit = self.inp.key.is_some_and(|k| k.vk == vk.0 && !k.ctrl && !k.alt); if hit { self.inp.key = None; } hit }
    pub fn ctrl(&mut self, letter: char) -> bool { let hit = self.inp.key.is_some_and(|k| k.vk == letter as u16 && k.ctrl && !k.alt); if hit { self.inp.key = None; } hit }

    // ---------------- lembranças ----------------
    pub fn mem<T: Default + 'static>(&mut self, id: Id) -> &mut T { self.mem.entry(id).or_insert_with(|| Box::new(T::default())).downcast_mut().expect("dois tipos com o mesmo nome") }
    pub fn forget(&mut self, id: Id) { self.mem.remove(&id); self.scrolls.remove(&id); self.anims.remove(&id); }
    /// Pinta de novo daqui a tanto tempo.
    pub fn after(&mut self, d: Duration) { let t = self.now + d; if self.wake.is_none_or(|w| t < w) { self.wake = Some(t); } }
    /// Vai de onde está até `to` em `secs`, freando no fim.
    pub fn ease(&mut self, id: Id, to: f32, secs: f32) -> f32 {
        let now = self.now;
        let a = self.anims.entry(id).or_insert(Anim { from: to, to, start: now, secs });
        let at = |a: &Anim| { let t = if a.secs <= 0.0 { 1.0 } else { (now.duration_since(a.start).as_secs_f32() / a.secs).min(1.0) }; (a.from + (a.to - a.from) * (1.0 - (1.0 - t) * (1.0 - t)), t >= 1.0) };
        if a.to != to { let v = at(a).0; *a = Anim { from: v, to, start: now, secs }; }
        let (v, done) = at(a);
        if !done { self.moving = true; }
        v
    }
    /// Animação que nasce em `from` na primeira vez que aparece.
    pub fn enter(&mut self, id: Id, from: f32, to: f32, secs: f32) -> f32 { let now = self.now; self.anims.entry(id).or_insert(Anim { from, to, start: now, secs }); self.ease(id, to, secs) }

    // ---------------- mouse ----------------
    /// Registra um pedaço clicável. Quem vem depois fica por cima.
    pub fn hit(&mut self, id: Id, r: Rect) -> Resp { self.hit_as(id, r, "") }
    /// `label` = nome para os testes acharem.
    pub fn hit_as(&mut self, id: Id, r: Rect, label: &str) -> Resp {
        let seen = self.g.clip_now().map_or(r, |c| c.and(r));
        if !seen.empty() { self.hits.push(Hit { id, r: seen, label: if cfg!(feature = "teste") { label.into() } else { String::new() } }); }
        let hover = self.hot == id && (self.active == 0 || self.active == id);
        let on = self.active == id;
        let i = &self.inp;
        let click = i.release && on && self.hot == id;
        Resp { id, r, hover, down: on && i.down, press: i.press && on, click, double: click && i.clicks == 2, right: i.right && self.hot == id, middle: i.middle && self.hot == id }
    }
    pub fn hand(&mut self, r: &Resp) { if r.hover || r.down { self.cursor = Cursor::Hand; } }
    /// Mouse dentro da área (mesmo com botões por cima), se nada de fora estiver tapando.
    pub fn over(&self, r: Rect) -> bool { self.inp.mouse.is_some_and(|p| r.has(p) && self.g.clip_now().is_none_or(|c| c.has(p))) }
    pub fn mouse(&self) -> (f32, f32) { self.inp.mouse.unwrap_or((-1e4, -1e4)) }
    /// Tapa tudo que já foi desenhado (janela por cima). Devolve se clicaram fora.
    pub fn block(&mut self, id: Id, r: Rect) -> Resp { self.zones.push((0, r)); self.tabs.clear(); self.hit_as(id, r, "") }
    /// Tem uma janela por cima de tudo (`block`)? Vale o que a última passada desenhou.
    pub fn blocked(&self) -> bool { self.old_zones.iter().any(|z| z.0 == 0) }
    /// Área por onde dá para arrastar a janela do app.
    pub fn caption(&mut self, r: Rect) { self.caps.push(r); }
    /// Entra na ordem do Tab. Devolve se está com o foco.
    pub fn tab(&mut self, id: Id) -> bool { self.tabs.push(id); self.focus == id }
    pub fn hits_at(&self, p: (f32, f32)) -> bool { self.hits.iter().chain(&self.old).any(|h| h.r.has(p)) }

    // ---------------- rolagem ----------------
    /// Área que rola: devolve quanto o conteúdo já subiu. Depois de desenhar o conteúdo, chame `scrolled`.
    pub fn scroll(&mut self, id: Id, view: Rect, content: f32) -> f32 {
        self.zones.push((id, view));
        let mut s = self.scrolls.get(&id).copied().unwrap_or_default();
        s.max = (content - view.h).max(0.0);
        if self.inp.wheel != 0.0 {
            let target = self.inp.mouse.and_then(|p| self.old_zones.iter().rev().find(|z| z.1.has(p))).map_or(0, |z| z.0);
            if target == id { s.to = (s.to - self.inp.wheel * 100.0).clamp(0.0, s.max); self.inp.wheel = 0.0; }
        }
        s.to = s.to.clamp(0.0, s.max);
        if !self.g.dry {
            let d = s.to - s.y;
            if d.abs() < 0.5 || s.grab.is_some() { s.y = s.to; } else { s.y += d * (1.0 - (-self.dt.max(0.008) * 22.0).exp()); self.moving = true; }
        }
        s.y = s.y.clamp(0.0, s.max);
        self.scrolls.insert(id, s);
        self.g.clip(view);
        self.g.snap(s.y)
    }
    pub fn scrolled(&mut self, id: Id, view: Rect) {
        self.g.unclip();
        let mut s = self.scrolls.get(&id).copied().unwrap_or_default();
        if s.max <= 0.5 { return; }
        let track = rect(view.r() - 10.0, view.y, 10.0, view.h);
        let h = (view.h * view.h / (view.h + s.max)).max(28.0).min(view.h);
        let room = view.h - h;
        let y = view.y + room * s.y / s.max;
        let r = self.hit(self::id((id, "barra")), track);
        let m = self.mouse().1;
        if r.press { let in_thumb = m >= y && m < y + h; s.grab = Some(if in_thumb { m - y } else { h / 2.0 }); }
        if r.down { if let Some(g) = s.grab { s.to = ((m - g - view.y) / room.max(1.0) * s.max).clamp(0.0, s.max); } } else { s.grab = None; }
        self.scrolls.insert(id, s);
        let c = if r.hover || r.down { self.th.line2.mix(self.th.text, 0.25) } else { self.th.line2 };
        self.g.fill(rect(track.x + 3.0, y + 3.0, 4.0, h - 6.0), 2.0, c);
    }
    pub fn scroll_pos(&self, id: Id) -> (f32, f32) { self.scrolls.get(&id).map_or((0.0, 0.0), |s| (s.to, s.max)) }
    /// O conteúdo mudou de tamanho no meio do quadro: anda `d` junto, para a tela não pular. Devolve onde ficou.
    pub fn scroll_fix(&mut self, id: Id, d: f32, content: f32, view_h: f32) -> f32 {
        let s = self.scrolls.entry(id).or_default();
        s.max = (content - view_h).max(0.0);
        (s.y, s.to) = ((s.y + d).clamp(0.0, s.max), (s.to + d).clamp(0.0, s.max));
        self.g.snap(s.y)
    }
    /// Pula para `y` (`soft` = deslizando).
    pub fn scroll_to(&mut self, id: Id, y: f32, soft: bool) { let s = self.scrolls.entry(id).or_default(); s.to = y.max(0.0); if !soft { s.y = s.to; } }

    // ---------------- textos ----------------
    /// Uma linha, centralizada na altura de `r`; devolve a largura usada.
    pub fn label(&mut self, r: Rect, s: &str, f: Font, c: Rgb) -> f32 { let t = self.g.text(s, f, r.w, Wrap::One); self.g.put(&t, r.x, r.cy() - t.h / 2.0, c); t.w }
    pub fn label_mid(&mut self, r: Rect, s: &str, f: Font, c: Rgb) -> f32 { let t = self.g.text(s, f, r.w, Wrap::One); self.g.put(&t, r.cx() - t.w / 2.0, r.cy() - t.h / 2.0, c); t.w }
    pub fn label_end(&mut self, r: Rect, s: &str, f: Font, c: Rgb) -> f32 { let t = self.g.text(s, f, r.w, Wrap::One); self.g.put(&t, r.r() - t.w, r.cy() - t.h / 2.0, c); t.w }
    /// Parágrafo a partir do topo de `r`; devolve a altura.
    pub fn para(&mut self, r: Rect, s: &str, f: Font, c: Rgb) -> f32 { let t = self.g.text(s, f, r.w, Wrap::Many); self.g.put(&t, r.x, r.y, c); t.h }
    pub fn para_mid(&mut self, r: Rect, s: &str, f: Font, c: Rgb) -> f32 {   // cada linha centralizada
        let mut y = r.y;
        for line in self.lines(s, f, r.w) { let t = self.g.text(&line, f, r.w, Wrap::One); self.g.put(&t, r.cx() - t.w / 2.0, y, c); y += t.h; }
        y - r.y
    }
    pub fn lines(&mut self, s: &str, f: Font, max: f32) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for p in s.split('\n') {
            let mut line = String::new();
            for word in p.split(' ') {
                let try_it = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && self.width(&try_it, f) > max { out.push(std::mem::replace(&mut line, word.into())); } else { line = try_it; }
            }
            out.push(line);
        }
        out
    }
    pub fn width(&mut self, s: &str, f: Font) -> f32 { self.g.text(s, f, f32::INFINITY, Wrap::One).w }

    // ---------------- botões ----------------
    fn enter_key(&mut self, id: Id) -> bool { self.focus == id && self.focus_ring && (self.key(VK_RETURN) || self.key(VK_SPACE)) }
    fn ring_of(&mut self, id: Id, r: Rect, k: f32) { if self.focus == id && self.focus_ring { let c = self.th.text; self.g.halo(r.inset(-2.0), k + 2.0, 2.0, c); } }
    /// Botão com texto (e ícone, se quiser).
    pub fn button(&mut self, id: Id, r: Rect, text: &str, kind: Btn, o: BtnOpt) -> Resp {
        let mut p = self.hit_as(id, r, text);
        if o.off { p = Resp { hover: false, click: false, down: false, press: false, double: false, right: false, middle: false, ..p }; if self.over(r) && self.hot == id { self.cursor = Cursor::No; } }
        else { self.tabs.push(id); self.hand(&p); if self.enter_key(id) { p.click = true; } }
        let t = self.th;
        let h = p.hover;
        let (back, front, ring) = match kind {
            Btn::Normal => (if h { t.lift(t.panel3) } else { t.panel3 }, t.text, None),
            Btn::Primary => (if h { t.accent.mix(t.bg, 0.14) } else { t.accent }, t.on_accent, None),
            Btn::Live => (if h { t.live.mix(BLACK, 0.14) } else { t.live }, WHITE, None),
            Btn::LiveOn => (if h { t.live.a(0.18) } else { t.live.a(0.0) }, t.text, Some((2.0, t.live))),
            Btn::Quiet => (if h { t.hover() } else { t.text.a(0.0) }, if h { t.text } else { t.muted }, Some((1.0, t.line2))),
            Btn::Ghost => (if h { t.panel3 } else { t.text.a(0.0) }, if h { t.text } else { t.muted }, None),
            Btn::GhostOn => (t.panel3, t.text, None),
        };
        let k = if o.off { 0.45 } else { 1.0 };
        self.g.fill(r, 9.0, back.a(k));
        if let Some((w, c)) = ring { self.g.ring(r, 9.0, w, c.a(k)); }
        let f = txt(o.size).w(600).lh(1.4);
        let ic = if o.icon.is_empty() { 0.0 } else { o.icon_size };
        let gap = if ic > 0.0 && !text.is_empty() { 8.0 } else { 0.0 };
        let tw = if text.is_empty() { 0.0 } else { self.width(text, f).min(r.w - ic - gap - 12.0) };
        let mut x = r.cx() - (ic + gap + tw) / 2.0;
        if ic > 0.0 { self.g.icon(o.icon, rect(x, r.cy() - ic / 2.0, ic, ic), front.a(k)); x += ic + gap; }
        if tw > 0.0 { self.label(rect(x, r.y, tw + 1.0, r.h), text, f, front.a(k)); }
        self.ring_of(id, r, 9.0);
        p
    }
    /// Largura que o botão pede (texto + ícone + folga dos lados).
    pub fn button_w(&mut self, text: &str, o: BtnOpt, pad: f32) -> f32 { let ic = if o.icon.is_empty() { 0.0 } else { o.icon_size + if text.is_empty() { 0.0 } else { 8.0 } }; self.width(text, txt(o.size).w(600).lh(1.4)).ceil() + ic + pad * 2.0 }
    /// Botão só com ícone. `hover` = fundo quando o mouse passa.
    pub fn icon_button(&mut self, id: Id, r: Rect, icon: &str, size: f32, color: Rgb, over: Rgb, hover: Rgb, radius: f32, tip: &str) -> Resp {
        let mut p = self.hit_as(id, r, tip);
        self.tabs.push(id);
        if self.enter_key(id) { p.click = true; }
        self.hand(&p);
        if p.hover { self.g.fill(r, radius, hover); }
        self.g.icon(icon, r.mid(size, size), if p.hover { over } else { color });
        self.ring_of(id, r, radius);
        if !tip.is_empty() { self.tip(&p, tip, Side::Below); }
        p
    }
    /// Link sublinhado.
    pub fn link(&mut self, id: Id, x: f32, cy: f32, text: &str, f: Font) -> Resp {
        let t = self.g.text(text, f, f32::INFINITY, Wrap::One);
        let r = rect(x, cy - t.h / 2.0, t.w, t.h);
        let mut p = self.hit_as(id, r, text);
        self.tabs.push(id);
        if self.enter_key(id) { p.click = true; }
        self.hand(&p);
        let c = if p.hover { self.th.text } else { self.th.muted };
        self.g.put(&t, r.x, r.y, c);
        let y = self.g.snap(r.cy() + f.size * 0.52);
        self.g.fill(rect(r.x, y, r.w, 1.0), 0.0, c);
        self.ring_of(id, r, 4.0);
        p
    }
    pub fn switch(&mut self, id: Id, x: f32, cy: f32, on: bool, off: bool, label: &str) -> bool {
        let r = rect(x, cy - 13.0, 44.0, 26.0);
        let mut p = self.hit_as(id, r, label);
        if off { p.click = false; p.hover = false; } else { self.tabs.push(id); if self.enter_key(id) { p.click = true; } self.hand(&p); }
        let k = self.ease(id, if on { 1.0 } else { 0.0 }, 0.15);
        let a = if off { 0.45 } else { 1.0 };
        let c = self.th.line2.mix(self.th.good, k).a(a);
        self.g.fill(r, 13.0, c);
        self.g.circle(r.x + 13.0 + 18.0 * k, r.cy(), 9.0, WHITE.a(a));
        self.ring_of(id, r, 13.0);
        p.click
    }
    pub fn check(&mut self, id: Id, r: Rect, on: bool, label: &str) -> Resp {
        let mut p = self.hit_as(id, r.inset(-2.0), label);
        self.tabs.push(id);
        if self.enter_key(id) { p.click = true; }
        self.hand(&p);
        self.tick(r, on);
        self.ring_of(id, r, 4.0);
        p
    }
    pub fn tick(&mut self, r: Rect, on: bool) {
        let t = self.th;
        if on { self.g.fill(r, 3.5, t.accent); let (x, y, k) = (r.x, r.y, r.w / 16.0); self.g.line(x + 3.8 * k, y + 8.2 * k, x + 6.8 * k, y + 11.2 * k, 2.0 * k, t.on_accent); self.g.line(x + 6.8 * k, y + 11.2 * k, x + 12.2 * k, y + 5.0 * k, 2.0 * k, t.on_accent); }
        else { self.g.fill(r, 3.5, t.bg); self.g.ring(r, 3.5, 1.0, t.faint); }
    }
    /// Régua de 0 a 1. Devolve o valor novo enquanto arrasta.
    pub fn slider(&mut self, id: Id, r: Rect, v: f32, c: Rgb, label: &str) -> Option<f32> {
        let p = self.hit_as(id, r, label);
        self.tabs.push(id);
        self.hand(&p);
        let k = 8.0;
        let mut v = v.clamp(0.0, 1.0);
        let mut out = None;
        if p.down || p.press || p.click { let n = ((self.mouse().0 - r.x - k) / (r.w - k * 2.0)).clamp(0.0, 1.0); if n != v || p.click { v = n; out = Some(n); } }
        if self.focus == id { for (key, d) in [(VK_LEFT, -0.05), (VK_DOWN, -0.05), (VK_RIGHT, 0.05), (VK_UP, 0.05)] { if self.key(key) { v = (v + d).clamp(0.0, 1.0); out = Some(v); } } }
        let (y, x) = (r.cy(), r.x + k + (r.w - k * 2.0) * v);
        self.g.fill(rect(r.x, y - 3.0, r.w, 6.0), 3.0, c.a(0.22));
        self.g.fill(rect(r.x, y - 3.0, x - r.x, 6.0), 3.0, c);
        self.g.circle(x, y, if p.hover || p.down { 8.5 } else { 8.0 }, c);
        self.ring_of(id, r, 6.0);
        out
    }
    /// Rodinha de "carregando".
    pub fn spin(&mut self, x: f32, y: f32, k: f32) {
        let (a, b, t) = (self.th.line2, self.th.text, self.secs() % 0.9 / 0.9);
        self.g.ring(rect(x - k, y - k, k * 2.0, k * 2.0), k, 3.0, a);
        self.g.arc(x, y, k - 1.5, t, 0.25, 3.0, b);
        self.moving = true;
    }
    /// Segundos que só andam para a frente (fase das animações).
    pub fn secs(&self) -> f32 { static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); self.now.duration_since(*T0.get_or_init(Instant::now)).as_secs_f32() }

    // ---------------- dica ao parar o mouse ----------------
    pub fn tip(&mut self, p: &Resp, text: &str, side: Side) {
        if p.hover && !p.down && self.active == 0 && !text.is_empty() { self.tip = Some(Tip { id: p.id, text: text.into(), at: p.r, side }); }
    }
    fn draw_tip(&mut self) {
        let Some(t) = self.tip.take() else { self.tip_since = None; return };
        let since = match self.tip_since { Some((i, s)) if i == t.id => s, _ => { self.tip_since = Some((t.id, self.now)); self.now } };
        let wait = Duration::from_millis(420);
        let gone = self.now.duration_since(since);
        if gone < wait { self.after(wait - gone); return; }
        let f = txt(13.0).w(600);
        let lines: Vec<&str> = t.text.split('\n').collect();
        let w = lines.iter().map(|l| self.width(l, f)).fold(0.0, f32::max) + 20.0;
        let h = lines.len() as f32 * f.size * f.line + 12.0;
        let x = (t.at.cx() - w / 2.0).clamp(6.0, (self.win.w - w - 6.0).max(6.0));
        let mut y = if t.side == Side::Below { t.at.b() + 8.0 } else { t.at.y - h - 8.0 };
        if y + h > self.win.h - 4.0 { y = t.at.y - h - 8.0; }
        let r = rect(x, y.max(4.0), w, h);
        self.g.shadow(r, 8.0, 18.0, 6.0, 0.4);
        self.g.fill(r, 8.0, self.th.panel3);
        self.g.ring(r, 8.0, 1.0, self.th.line2);
        for (i, l) in lines.iter().enumerate() { self.label(rect(r.x + 10.0, r.y + 6.0 + i as f32 * f.size * f.line, w, f.size * f.line), l, f, self.th.text); }
    }
    /// Lista do que dá para clicar agora (só para os testes).
    #[cfg(feature = "teste")]
    pub fn dump(&self) -> Vec<(String, Rect)> { self.hits.iter().filter(|h| !h.label.is_empty()).map(|h| (h.label.clone(), h.r)).collect() }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn { Normal, Primary, Live, /** transmitindo: só o contorno vermelho */ LiveOn, /** contorno fino (sair, remover) */ Quiet, Ghost, GhostOn }
#[derive(Clone, Copy)]
pub struct BtnOpt { pub icon: &'static str, pub icon_size: f32, pub size: f32, pub off: bool }
impl Default for BtnOpt { fn default() -> Self { BtnOpt { icon: "", icon_size: 17.0, size: 14.5, off: false } } }
pub const SM: BtnOpt = BtnOpt { icon: "", icon_size: 16.0, size: 13.0, off: false };
pub const BIG: BtnOpt = BtnOpt { icon: "", icon_size: 18.0, size: 15.5, off: false };
impl BtnOpt { pub const fn ico(mut self, i: &'static str) -> Self { self.icon = i; self } pub const fn off(mut self, off: bool) -> Self { self.off = off; self } pub const fn px(mut self, s: f32) -> Self { self.size = s; self } }
/// Cursores do Windows para cada caso.
pub(crate) fn cursor_of(c: Cursor) -> windows::core::PCWSTR {
    match c { Cursor::Arrow | Cursor::Hidden => IDC_ARROW, Cursor::Hand => IDC_HAND, Cursor::Text => IDC_IBEAM, Cursor::Grab | Cursor::Grabbing => IDC_SIZEALL, Cursor::NS => IDC_SIZENS, Cursor::EW => IDC_SIZEWE, Cursor::NWSE => IDC_SIZENWSE, Cursor::NESW => IDC_SIZENESW, Cursor::No => IDC_NO }
}
