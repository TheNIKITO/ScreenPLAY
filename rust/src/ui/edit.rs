//! Campo de escrever: uma ou várias linhas, com seleção, copiar e colar, desfazer e senha.
use super::*;
use crate::os::{self, Paste};

pub struct EditOpt<'a> {
    pub font: Font, pub hint: &'a str, /** limite em letras (como o maxlength da página) */ pub max: usize, pub secret: bool,
    /** Enter avisa; Shift+Enter pula linha */ pub multi: bool, pub upper: bool, pub mid: bool, pub off: bool, pub label: &'a str,
}
impl Default for EditOpt<'_> { fn default() -> Self { EditOpt { font: txt(14.5), hint: "", max: 200, secret: false, multi: false, upper: false, mid: false, off: false, label: "" } } }
#[derive(Default)]
pub struct EditResp { pub changed: bool, pub enter: bool, pub focus: bool, /** colaram arquivos ou uma imagem */ pub paste: Option<Paste> }

#[derive(Default, Clone)]
struct Step { s: String, caret: usize, anchor: usize }
#[derive(Default)]
struct EditSt { caret: usize, anchor: usize, x: f32, y: f32, undo: Vec<Step>, redo: Vec<Step>, goal: Option<f32>, typing: bool, since: Option<Instant>, had: bool, words: bool }

fn kind(c: char) -> u8 { if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' { 1 } else { 2 } }
fn back(s: &str, i: usize) -> usize { s[..i].char_indices().next_back().map_or(0, |c| c.0) }
fn next(s: &str, i: usize) -> usize { s[i..].chars().next().map_or(i, |c| i + c.len_utf8()) }
fn word_back(s: &str, mut i: usize) -> usize {
    while i > 0 && kind(s[back(s, i)..].chars().next().unwrap()) == 0 { i = back(s, i); }
    let Some(k) = s[..i].chars().next_back().map(kind) else { return 0 };
    while i > 0 && kind(s[back(s, i)..].chars().next().unwrap()) == k { i = back(s, i); }
    i
}
fn word_next(s: &str, mut i: usize) -> usize {
    let Some(k) = s[i..].chars().next().map(kind) else { return i };
    while let Some(c) = s[i..].chars().next() { if kind(c) != k { break; } i += c.len_utf8(); }
    while let Some(c) = s[i..].chars().next() { if kind(c) != 0 || c == '\n' { break; } i += c.len_utf8(); }
    i
}
/// A palavra em volta de `i`.
pub fn word_at(s: &str, i: usize) -> (usize, usize) {
    let Some(k) = s[i..].chars().next().or(s[..i].chars().next_back()).map(kind) else { return (i, i) };
    let (mut a, mut b) = (i, i);
    while let Some(c) = s[..a].chars().next_back() { if kind(c) != k { break; } a -= c.len_utf8(); }
    while let Some(c) = s[b..].chars().next() { if kind(c) != k { break; } b += c.len_utf8(); }
    (a, b)
}
fn units(s: &str) -> usize { s.chars().map(char::len_utf16).sum() }

impl EditSt {
    fn range(&self) -> (usize, usize) { (self.caret.min(self.anchor), self.caret.max(self.anchor)) }
    fn save(&mut self, s: &str, typing: bool) {
        if !(typing && self.typing) { self.undo.push(Step { s: s.into(), caret: self.caret, anchor: self.anchor }); if self.undo.len() > 100 { self.undo.remove(0); } }
        self.typing = typing;
        self.redo.clear();
    }
    /// Troca a seleção por `new`, respeitando o limite.
    fn insert(&mut self, s: &mut String, new: &str, o: &EditOpt, typing: bool) -> bool {
        let (a, b) = self.range();
        let mut new: String = new.chars().filter(|c| !c.is_control() || *c == '\n' && o.multi || *c == '\t').map(|c| if c == '\t' { ' ' } else { c }).collect();
        if o.upper { new = new.to_uppercase(); }
        let room = o.max.saturating_sub(units(s) - units(&s[a..b]));
        if units(&new) > room { new = crate::data::cut(&new, room); }
        if new.is_empty() && a == b { return false; }
        self.save(s, typing);
        s.replace_range(a..b, &new);
        self.caret = a + new.len();
        self.anchor = self.caret;
        true
    }
    fn go(&mut self, i: usize, keep: bool) { self.caret = i; if !keep { self.anchor = i; } self.typing = false; }
}

impl Ui {
    /// Põe o cursor no campo (com tudo selecionado, se `all`).
    pub fn focus_on(&mut self, id: Id, s: &str, all: bool) {
        self.focus = id;
        self.focus_ring = false;
        let st = self.mem::<EditSt>(id);
        (st.caret, st.anchor, st.had, st.since) = (s.len(), if all { 0 } else { s.len() }, true, None);
    }
    /// Onde está o cursor de escrever (em bytes), para as menções.
    pub fn caret_of(&mut self, id: Id) -> usize { self.mem::<EditSt>(id).caret }
    pub fn set_caret(&mut self, id: Id, i: usize) { let st = self.mem::<EditSt>(id); (st.caret, st.anchor) = (i, i); }
    /// Campo com fundo e contorno.
    pub fn field(&mut self, id: Id, r: Rect, s: &mut String, o: &EditOpt) -> EditResp {
        let t = self.th;
        let a = if o.off { 0.55 } else { 1.0 };
        self.g.fill(r, 9.0, t.bg.a(a));
        self.g.ring(r, 9.0, 1.0, if self.focus == id { t.text } else { t.line2.a(a) });
        let h = o.font.size * o.font.line;
        self.edit(id, r, rect(r.x + 12.0, r.cy() - h / 2.0, r.w - 24.0, h), s, o)
    }
    pub fn edit_height(&mut self, s: &str, f: Font, w: f32) -> f32 { self.g.text(s, f, w, Wrap::Many).h }
    /// `zone` = onde o clique vale; `r` = onde o texto aparece.
    pub fn edit(&mut self, id: Id, zone: Rect, r: Rect, s: &mut String, o: &EditOpt) -> EditResp {
        let p = self.hit_as(id, zone, if o.label.is_empty() { o.hint } else { o.label });
        let mut out = EditResp::default();
        if o.off { if self.focus == id { self.focus = 0; } } else { self.tabs.push(id); if p.hover || p.down { self.cursor = Cursor::Text; } }
        let mut st = std::mem::take(self.mem::<EditSt>(id));
        let fix = |s: &str, mut i: usize| { i = i.min(s.len()); while !s.is_char_boundary(i) { i -= 1; } i };
        (st.caret, st.anchor) = (fix(s, st.caret), fix(s, st.anchor));
        if p.press && !o.off { self.focus = id; }
        let focus = self.focus == id && !o.off;
        if focus && !st.had && !p.press { st.go(s.len(), false); if self.focus_ring { st.anchor = 0; } }
        if focus != st.had { st.typing = false; st.since = None; }
        st.had = focus;

        let wrap = if o.multi { Wrap::Many } else { Wrap::One };
        let width = if o.multi { r.w } else { f32::INFINITY };
        let view = |s: &str| if o.secret { "•".repeat(s.chars().count()) } else { s.to_string() };
        let (to_view, from_view) = (|s: &str, i: usize| if o.secret { s[..i].chars().count() as u32 } else { to16(s, i) }, |s: &str, i: u32| if o.secret { s.char_indices().nth(i as usize).map_or(s.len(), |c| c.0) } else { from16(s, i) });
        let mut t = self.g.text(&view(s), o.font, width, wrap);
        let left = |t: &Text, st: &EditSt| if o.mid && t.w < r.w { r.x + (r.w - t.w) / 2.0 } else { r.x - st.x };
        let m = self.mouse();

        if focus && (p.press || p.down) {
            let i = from_view(s, t.at(m.0 - left(&t, &st), m.1 - r.y + st.y).0);
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            if p.press {
                st.words = false;
                match self.inp.clicks { 2 => { let (a, b) = word_at(s, i); st.anchor = a; st.caret = b; st.words = true; } 3 => { st.anchor = 0; st.caret = s.len(); st.words = true; } _ => st.go(i, shift) }
                st.goal = None;
                st.since = None;
            } else if !st.words && i != st.caret { st.go(i, true); st.since = None; }
        }
        if focus {
            if let Some(k) = self.inp.key {
                let sel = st.caret != st.anchor;
                let mut used = true;
                let mut goal = None;
                match (VIRTUAL_KEY(k.vk), k.ctrl && !k.alt) {
                    (VK_LEFT, c) => { let i = if sel && !k.shift { st.range().0 } else if c { word_back(s, st.caret) } else { back(s, st.caret) }; st.go(i, k.shift); }
                    (VK_RIGHT, c) => { let i = if sel && !k.shift { st.range().1 } else if c { word_next(s, st.caret) } else { next(s, st.caret) }; st.go(i, k.shift); }
                    (VK_UP | VK_DOWN, _) if o.multi => {
                        let (x, y) = t.caret(to_view(s, st.caret));
                        let x = st.goal.unwrap_or(x);
                        let y = y + if k.vk == VK_UP.0 { -t.line_h * 0.5 } else { t.line_h * 1.5 };
                        let i = if y < 0.0 { 0 } else if y > t.h { s.len() } else { from_view(s, t.at(x, y).0) };
                        st.go(i, k.shift);
                        goal = Some(x);
                    }
                    (VK_HOME, c) => { let i = if c || !o.multi { 0 } else { let (_, y) = t.caret(to_view(s, st.caret)); from_view(s, t.at(-1.0, y + 2.0).0) }; st.go(i, k.shift); }
                    (VK_END, c) => { let i = if c || !o.multi { s.len() } else { let (_, y) = t.caret(to_view(s, st.caret)); from_view(s, t.at(1e6, y + 2.0).0) }; st.go(i, k.shift); }
                    (VK_BACK, c) => { if !sel { st.anchor = if c { word_back(s, st.caret) } else { back(s, st.caret) }; } out.changed |= st.insert(s, "", o, true); }
                    (VK_DELETE, c) => { if k.shift && sel { os::copy_text(self.hwnd.0 as isize, &s[st.range().0..st.range().1]); } if !sel { st.anchor = if c { word_next(s, st.caret) } else { next(s, st.caret) }; } out.changed |= st.insert(s, "", o, true); }
                    (VK_RETURN, _) => { if o.multi && k.shift { out.changed |= st.insert(s, "\n", o, false); } else { out.enter = true; } }
                    (VK_A, true) => { st.anchor = 0; st.caret = s.len(); }
                    (VK_C, true) | (VK_INSERT, true) => { if sel && !o.secret { os::copy_text(self.hwnd.0 as isize, &s[st.range().0..st.range().1]); } }
                    (VK_X, true) => { if sel && !o.secret { os::copy_text(self.hwnd.0 as isize, &s[st.range().0..st.range().1]); out.changed |= st.insert(s, "", o, false); } }
                    (VK_V, true) => self.paste(&mut st, s, o, &mut out),
                    (VK_INSERT, false) if k.shift => self.paste(&mut st, s, o, &mut out),
                    (VK_Z, true) if !k.shift => { if let Some(u) = st.undo.pop() { st.redo.push(Step { s: s.clone(), caret: st.caret, anchor: st.anchor }); (*s, st.caret, st.anchor, st.typing) = (u.s, u.caret, u.anchor, false); out.changed = true; } }
                    (VK_Y, true) | (VK_Z, true) => { if let Some(u) = st.redo.pop() { st.undo.push(Step { s: s.clone(), caret: st.caret, anchor: st.anchor }); (*s, st.caret, st.anchor, st.typing) = (u.s, u.caret, u.anchor, false); out.changed = true; } }
                    _ => used = false,
                }
                if used { self.inp.key = None; st.goal = goal; st.since = None; }
            }
            if !self.inp.text.is_empty() { let new = std::mem::take(&mut self.inp.text); out.changed |= st.insert(s, &new, o, !new.ends_with(' ')); st.since = None; }
        }
        if out.changed { t = self.g.text(&view(s), o.font, width, wrap); }

        // Mantém o cursor à vista.
        let (cx, cy) = t.caret(to_view(s, st.caret));
        if o.multi { st.x = 0.0; if focus && !p.down || out.changed { st.y = st.y.min(cy).max(cy + t.line_h - r.h); } if self.inp.wheel != 0.0 && p.hover && t.h > r.h { st.y -= self.inp.wheel * 60.0; self.inp.wheel = 0.0; } st.y = st.y.clamp(0.0, (t.h - r.h).max(0.0)); }
        else { st.y = 0.0; st.x = st.x.min(cx).max(cx + 2.0 - r.w).clamp(0.0, (t.w + 2.0 - r.w).max(0.0)); if !focus { st.x = 0.0; } }
        let (x, y) = (left(&t, &st), r.y - st.y);
        let c = self.th.text.a(if o.off { 0.55 } else { 1.0 });
        self.g.clip(rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0));
        if s.is_empty() && !o.hint.is_empty() {
            let f = if o.upper { Font { gap: 0.0, weight: 500, ..o.font } } else { o.font };
            let h = self.g.text(o.hint, f, r.w, Wrap::One);
            let hx = if o.mid { r.cx() - h.w / 2.0 } else { r.x };
            self.g.put(&h, hx, r.y, self.th.faint);
        }
        if focus && st.caret != st.anchor {
            let (a, b) = st.range();
            let sel = self.th.text.a(if self.focused { 0.24 } else { 0.14 });
            for q in t.boxes(to_view(s, a), to_view(s, b)) { self.g.fill(rect(x + q.x, y + q.y, q.w.max(4.0), q.h), 2.0, sel); }
        }
        self.g.put(&t, x, y, c);
        if focus && self.focused && !self.g.dry {
            let now = self.now;
            let t0 = *st.since.get_or_insert(now);
            let ms = now.duration_since(t0).as_millis() as u64 % 1060;
            let (px, py) = (self.g.snap(x + cx), y + cy);
            if ms < 530 { let k = (1.0 / self.g.scale).max(1.2); self.g.fill(rect(px, py + t.line_h * 0.1, k, t.line_h * 0.8), 0.0, c); }
            self.after(Duration::from_millis(530 - ms % 530));
            self.place_caret(px, py, t.line_h);
        }
        self.g.unclip();
        out.focus = focus;
        *self.mem::<EditSt>(id) = st;
        out
    }
    fn paste(&mut self, st: &mut EditSt, s: &mut String, o: &EditOpt, out: &mut EditResp) {
        match os::paste(self.hwnd.0 as isize) {
            Paste::Text(t) => { let t = t.replace("\r\n", "\n").replace('\r', "\n"); out.changed |= st.insert(s, &if o.multi { t } else { t.trim().replace('\n', " ") }, o, false); }
            Paste::Nothing => {}
            other => out.paste = Some(other),
        }
    }
    /// Conta ao Windows onde se escreve: o painel de emojis (Win + ponto) abre ali do lado.
    fn place_caret(&mut self, x: f32, y: f32, h: f32) {
        let at = ((x * self.g.scale) as i32, (y * self.g.scale) as i32);
        let last = self.mem::<Option<(i32, i32)>>(1);
        if *last == Some(at) { return; }
        *last = Some(at);
        unsafe { let _ = CreateCaret(self.hwnd, None, 1, (h * self.g.scale) as i32); let _ = SetCaretPos(at.0, at.1); }
    }
}
