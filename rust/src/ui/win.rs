//! A janela do app: barra de título própria, eventos do Windows e a hora certa de pintar.
//! Parado, não pinta nada e não gasta processador.
use super::*;
use std::{cell::{Cell, RefCell}, collections::VecDeque, sync::atomic::{AtomicBool, Ordering}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE}, LibraryLoader::GetModuleHandleW, Ole::OleInitialize},
        UI::{Controls::WM_MOUSELEAVE, HiDpi::*},
    },
    core::{HSTRING, Result, w},
};

pub enum WinEv { /** tem novidade na fila do app */ Wake, Focus(bool), Close, /** o PC acordou do sono */ Resume, /** monitor ligado, desligado ou mudado */ Screens, /** abriram o app de novo */ Again, Shown(bool) }
pub trait App {
    fn frame(&mut self, ui: &mut Ui);
    fn on(&mut self, ui: &mut Ui, e: WinEv);
    /// Pergunta de um teste que a janela não conhece (ex.: os números da sala).
    #[cfg(feature = "teste")]
    fn probe(&mut self, _what: &serde_json::Value) -> serde_json::Value { serde_json::Value::Null }
}
pub enum Cmd { Quit, /** como clicar no X: o app ainda se despede */ Close, Minimize, Maximize, Full(bool), Title(String), Front }
/// Acorda a janela de qualquer thread.
#[derive(Clone, Copy)]
pub struct Waker(isize);
static WOKEN: AtomicBool = AtomicBool::new(false);
impl Waker { pub fn wake(&self) { if !WOKEN.swap(true, Ordering::AcqRel) && unsafe { PostMessageW(Some(HWND(self.0 as _)), WM_APP, WPARAM(0), LPARAM(0)) }.is_err() { WOKEN.store(false, Ordering::Release); } } }
pub struct WinCfg { pub title: &'static str, pub class: &'static str, pub size: (f32, f32), pub min: (f32, f32), /** testes: fora da tela, sem barra de tarefas e sem roubar o foco */ pub hidden: bool, pub minimized: bool, pub maximized: bool, /** número do ícone dentro do .exe (0 = nenhum) */ pub icon: u16, /** mensagem que a segunda cópia do app manda para esta aparecer (0 = nenhuma) */ pub again: u32 }

enum Raw { Move(f32, f32), Leave, Press(f32, f32), Release(f32, f32), Right(f32, f32), Middle(f32, f32), Wheel(f32), Key(Key), Text(String), App(WinEv), #[cfg(feature = "teste")] Test(serde_json::Value, std::sync::mpsc::Sender<serde_json::Value>) }
struct State { ui: Ui, app: Box<dyn App>, dirty: bool, painted: Instant, last: (Instant, (f32, f32), u8), bad: u32 }
struct Shell { hwnd: Cell<HWND>, q: RefCell<VecDeque<Raw>>, st: RefCell<Option<State>>, high: Cell<u16>, /** o tamanho mudou e ainda não foi visto */ late: Cell<bool>, inside: Cell<bool>, cursor: Cell<Cursor>, min: (f32, f32), hidden: bool, again: u32, back: RefCell<Option<(WINDOWPLACEMENT, i32)>> }
thread_local! { static SH: Cell<*const Shell> = const { Cell::new(std::ptr::null()) }; }

impl State {
    fn pass(&mut self) { self.ui.begin(true); self.app.frame(&mut self.ui); let _ = self.ui.end(); self.dirty = true; }
    fn input(&mut self, raw: Raw) {
        let ui = &mut self.ui;
        match raw {
            Raw::Move(x, y) => {
                let was = ui.inp.mouse.replace((x, y));
                let hot = |ui: &Ui, p| ui.hits.iter().rev().find(|h| h.r.has(p)).map_or(0, |h| h.id);
                if ui.active != 0 || was.is_none_or(|p| hot(ui, p) != hot(ui, (x, y))) || ui.follow.iter().any(|r| r.has((x, y)) || was.is_some_and(|p| r.has(p))) { self.dirty = true; }
            }
            Raw::Leave => { ui.inp.mouse = None; self.dirty = true; }
            Raw::Press(x, y) => {
                let near = (self.last.1.0 - x).abs() < 5.0 && (self.last.1.1 - y).abs() < 5.0 && self.last.0.elapsed().as_millis() < 450;
                let n = if near { self.last.2 % 3 + 1 } else { 1 };
                self.last = (Instant::now(), (x, y), n);
                (ui.inp.mouse, ui.inp.down, ui.inp.press, ui.inp.clicks) = (Some((x, y)), true, true, n);
                self.pass();
                self.ui.inp.press = false;
            }
            Raw::Release(x, y) => { (ui.inp.mouse, ui.inp.down, ui.inp.release) = (Some((x, y)), false, true); self.pass(); self.ui.inp.release = false; }
            Raw::Right(x, y) => { (ui.inp.mouse, ui.inp.right) = (Some((x, y)), true); self.pass(); self.ui.inp.right = false; }
            Raw::Middle(x, y) => { (ui.inp.mouse, ui.inp.middle) = (Some((x, y)), true); self.pass(); self.ui.inp.middle = false; }
            Raw::Wheel(d) => { ui.inp.wheel = d; self.pass(); self.ui.inp.wheel = 0.0; }
            Raw::Key(k) => { ui.inp.key = Some(k); self.pass(); self.ui.inp.key = None; }
            Raw::Text(t) => { ui.inp.text = t; self.pass(); self.ui.inp.text.clear(); }
            Raw::App(e) => {
                match &e { WinEv::Focus(f) => { ui.focused = *f; if !*f { ui.active = 0; ui.inp.down = false; } } WinEv::Shown(s) => { ui.shown = *s; if !*s { ui.g.trim(); } } _ => {} }
                self.app.on(&mut self.ui, e);
                self.dirty = true;
            }
            #[cfg(feature = "teste")]
            Raw::Test(v, tx) => { let r = self.test(v); let _ = tx.send(r); }
        }
    }
    fn paint(&mut self) {
        self.dirty = false;
        #[cfg(feature = "teste")]
        PAINTS.fetch_add(1, Ordering::Relaxed);
        self.ui.begin(false);
        self.app.frame(&mut self.ui);
        self.painted = Instant::now();
        match self.ui.end() {
            Ok(()) => self.bad = 0,
            Err(e) => {   // a placa de vídeo reiniciou: cria tudo de novo
                crate::log(&format!("[tela] {e}"));
                self.bad += 1;
                if self.bad > 5 { std::thread::sleep(Duration::from_millis(500)); }
                let (px, k) = (self.ui.px(), self.ui.g.scale);
                if let Ok(g) = Gfx::new(self.ui.hwnd, px, k) { self.ui.g = g; }
                self.dirty = true;
            }
        }
    }
    /// Quando pintar de novo sozinho (nada = só se algo acontecer).
    fn due(&self) -> Option<Instant> {
        if !self.ui.shown { return None; }
        if self.dirty { return Some(self.painted); }
        let anim = self.ui.moving.then(|| self.painted + Duration::from_micros(16_000));
        match (anim, self.ui.wake) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }
    }
    #[cfg(feature = "teste")]
    fn test(&mut self, v: serde_json::Value) -> serde_json::Value {
        use serde_json::json;
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        // Acha pelo nome (o último desenhado é o que está por cima); `n` escolhe entre iguais.
        let mut at = (n("x"), n("y"));
        if let Some(label) = v["label"].as_str() {
            self.paint();
            let all: Vec<_> = self.ui.dump().into_iter().filter(|h| if v["part"].as_bool() == Some(true) { h.0.contains(label) } else { h.0 == label }).collect();
            let Some(h) = (if v["n"].is_u64() { all.get(n("n") as usize) } else { all.last() }) else { return json!({ "erro": format!("não achei \"{label}\"") }) };
            at = (h.1.cx() + n("dx"), h.1.cy() + n("dy"));
        }
        match s("cmd").as_str() {
            "click" => { self.input(Raw::Move(at.0, at.1)); self.paint(); self.input(Raw::Press(at.0, at.1)); self.input(Raw::Release(at.0, at.1)); if v["double"].as_bool() == Some(true) { self.input(Raw::Press(at.0, at.1)); self.input(Raw::Release(at.0, at.1)); } self.paint(); json!({ "x": at.0, "y": at.1 }) }
            "right" => { self.input(Raw::Move(at.0, at.1)); self.paint(); self.input(Raw::Right(at.0, at.1)); self.paint(); json!({ "x": at.0, "y": at.1 }) }
            "move" => { self.input(Raw::Move(at.0, at.1)); self.paint(); json!({ "x": at.0, "y": at.1 }) }
            "drag" => { let to = (at.0 + n("tx"), at.1 + n("ty")); self.input(Raw::Move(at.0, at.1)); self.paint(); self.input(Raw::Press(at.0, at.1)); for i in 1..=6 { let k = i as f32 / 6.0; self.input(Raw::Move(at.0 + (to.0 - at.0) * k, at.1 + (to.1 - at.1) * k)); self.paint(); } self.input(Raw::Release(to.0, to.1)); self.paint(); json!({}) }
            "leave" => { self.input(Raw::Leave); self.paint(); json!({}) }
            "wheel" => { self.input(Raw::Move(at.0, at.1)); self.input(Raw::Wheel(n("d"))); self.paint(); json!({}) }
            "text" => { for c in s("text").chars() { self.input(Raw::Text(c.into())); } self.paint(); json!({}) }
            "key" => { self.input(Raw::Key(Key { vk: n("vk") as u16, ctrl: v["ctrl"].as_bool() == Some(true), shift: v["shift"].as_bool() == Some(true), alt: false })); self.paint(); json!({}) }
            "focus" => { self.input(Raw::App(WinEv::Focus(v["on"].as_bool() != Some(false)))); self.paint(); json!({}) }
            "dump" => { self.paint(); json!(self.ui.dump().iter().map(|(l, r)| json!([l, r.x.round(), r.y.round(), r.w.round(), r.h.round()])).collect::<Vec<_>>()) }
            "shot" => {
                self.paint();
                let t = Instant::now();
                self.paint();
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                let Some((w, h, px)) = self.ui.g.photo() else { return json!({ "erro": "sem foto" }) };
                let Some(png) = crate::picture::png(w, h, &px) else { return json!({ "erro": "sem png" }) };
                match std::fs::write(s("path"), png) { Ok(()) => json!({ "w": w, "h": h, "pintar_ms": ms }), Err(e) => json!({ "erro": e.to_string() }) }
            }
            "size" => { let _ = unsafe { SetWindowPos(self.ui.hwnd, None, 0, 0, n("w") as i32, n("h") as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) }; self.paint(); json!({ "w": self.ui.win.w, "h": self.ui.win.h }) }
            "paint" => { let (t, n) = (Instant::now(), n("n").max(1.0) as u32); for _ in 0..n { self.paint(); } json!({ "ms": t.elapsed().as_secs_f32() * 1000.0 / n as f32 }) }
            "state" => json!({ "pinturas": PAINTS.load(Ordering::Relaxed), "pintou_ha_ms": self.painted.elapsed().as_millis() as u64, "moving": self.ui.moving, "wake_ms": self.ui.wake.map(|w| w.saturating_duration_since(Instant::now()).as_millis() as u64), "focus": self.ui.focus != 0 }),
            other => match self.app.probe(&v) { serde_json::Value::Null => json!({ "erro": format!("não conheço {other}") }), x => x },
        }
    }
}
impl Ui { pub(crate) fn px(&self) -> (u32, u32) { ((self.win.w * self.g.scale).round() as u32, (self.win.h * self.g.scale).round() as u32) } }

impl Shell {
    fn push(&self, r: Raw) { self.q.borrow_mut().push_back(r); self.pump(); }
    fn pump(&self) {
        loop {
            if self.late.take() { self.resized(); }
            let cmds = {
                let Ok(mut g) = self.st.try_borrow_mut() else { return };   // já estou no meio de uma passada
                let Some(st) = g.as_mut() else { return };
                loop { let Some(r) = self.q.borrow_mut().pop_front() else { break }; st.input(r); }
                let cmds = std::mem::take(&mut st.ui.cmds);
                if cmds.is_empty() {
                    if st.due().is_some_and(|t| t <= Instant::now()) { st.paint(); }
                    if self.inside.get() && st.ui.cursor != self.cursor.get() { self.cursor.set(st.ui.cursor); set_cursor(st.ui.cursor); }
                    if self.q.borrow().is_empty() && st.ui.cmds.is_empty() && !self.late.get() { return; }
                }
                cmds
            };
            for c in cmds { self.exec(c); }
        }
    }
    fn exec(&self, c: Cmd) {
        let h = self.hwnd.get();
        unsafe {
            match c {
                Cmd::Quit => { let _ = DestroyWindow(h); }
                Cmd::Close => { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                Cmd::Minimize => { let _ = ShowWindow(h, SW_MINIMIZE); }
                Cmd::Maximize => { let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                Cmd::Title(t) => { let _ = SetWindowTextW(h, &HSTRING::from(t)); }
                Cmd::Front => { if self.hidden { return; } if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetForegroundWindow(h); }
                Cmd::Full(on) => {
                    if self.hidden { if let Some(s) = self.st.borrow_mut().as_mut() { s.ui.full = on; s.dirty = true; } return; }
                    let was = self.back.borrow().is_some();
                    if on && !was {
                        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                        let _ = GetWindowPlacement(h, &mut p);
                        let style = GetWindowLongW(h, GWL_STYLE);
                        *self.back.borrow_mut() = Some((p, style));
                        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
                        SetWindowLongW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as i32);
                        let r = m.rcMonitor;
                        if let Some(s) = self.st.borrow_mut().as_mut() { s.ui.full = true; }
                        let _ = SetWindowPos(h, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
                    } else if !on && was {
                        let (p, style) = self.back.borrow_mut().take().unwrap();
                        if let Some(s) = self.st.borrow_mut().as_mut() { s.ui.full = false; }
                        SetWindowLongW(h, GWL_STYLE, style);
                        let _ = SetWindowPlacement(h, &p);
                        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
                    }
                }
            }
        }
    }
    fn dip(&self, l: LPARAM, screen: bool) -> (f32, f32) {
        let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        let h = self.hwnd.get();
        unsafe { if screen { let _ = ScreenToClient(h, &mut p); } let k = dpi(h) as f32 / 96.0; (p.x as f32 / k, p.y as f32 / k) }
    }
    fn resized(&self) {
        let h = self.hwnd.get();
        let mut r = RECT::default();
        let (k, zoom) = unsafe { let _ = GetClientRect(h, &mut r); (dpi(h) as f32 / 96.0, IsZoomed(h).as_bool()) };
        if r.right <= 0 || r.bottom <= 0 { return; }
        let Ok(mut g) = self.st.try_borrow_mut() else { return self.late.set(true) };   // mudou de tamanho no meio de uma passada: depois dela
        if let Some(s) = g.as_mut() {
            if s.ui.g.resize((r.right as u32, r.bottom as u32), k).is_err() { s.bad += 1; if let Ok(n) = Gfx::new(h, (r.right as u32, r.bottom as u32), k) { s.ui.g = n; } }
            (s.ui.win, s.ui.maximized, s.dirty) = (rect(0.0, 0.0, r.right as f32 / k, r.bottom as f32 / k), zoom, true);
        }
    }
}
/// Zoom do Windows (96 = 100%). Nos testes dá para fingir outro com SP_DPI.
fn dpi(h: HWND) -> u32 { zoom_test().unwrap_or_else(|| unsafe { GetDpiForWindow(h) }.max(96)) }
fn zoom_test() -> Option<u32> { if cfg!(feature = "teste") { std::env::var("SP_DPI").ok()?.parse().ok() } else { None } }
fn set_cursor(c: Cursor) { unsafe { SetCursor(if c == Cursor::Hidden { None } else { LoadCursorW(None, cursor_of(c)).ok() }); } }
fn mods() -> (bool, bool, bool) { let d = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0; (d(VK_CONTROL), d(VK_SHIFT), d(VK_MENU)) }

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let sh = SH.get();
    if sh.is_null() { return unsafe { DefWindowProcW(h, m, wp, lp) }; }
    unsafe {
        let sh = &*sh;
        let ok = LRESULT(0);
        match m {
            WM_NCCALCSIZE if wp.0 != 0 => {   // o app ocupa também a barra de título; as bordas de puxar continuam do Windows
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                let r = DefWindowProcW(h, m, wp, lp);
                if r.0 != 0 { return r; }
                p.rgrc[0].top = top;
                if IsZoomed(h).as_bool() { let d = dpi(h); p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d); }
                return ok;
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, m, wp, lp);
                if r.0 as u32 != HTCLIENT && r.0 as u32 != HTCAPTION { return r; }
                let p = sh.dip(lp, true);
                let Ok(g) = sh.st.try_borrow() else { return LRESULT(HTCLIENT as isize) };
                let Some(s) = g.as_ref() else { return LRESULT(HTCLIENT as isize) };
                let ui = &s.ui;
                let ht = if ui.full { HTCLIENT } else if !ui.maximized && p.1 < 5.0 { if p.0 < 12.0 { HTTOPLEFT } else if p.0 > ui.win.w - 12.0 { HTTOPRIGHT } else { HTTOP } }
                    else if ui.max_btn.has(p) { HTMAXBUTTON } else if ui.old_caps.iter().any(|c| c.has(p)) && !ui.hits_at(p) { HTCAPTION } else { HTCLIENT };
                return LRESULT(ht as isize);
            }
            // O botão de maximizar é "do Windows" (para o menu de encaixe do Windows 11), mas quem desenha sou eu.
            WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
                let p = sh.dip(lp, true);
                if m == WM_NCMOUSEMOVE { track(h, true); }
                sh.push(match m { WM_NCMOUSEMOVE => Raw::Move(p.0, p.1), WM_NCLBUTTONDOWN => Raw::Press(p.0, p.1), _ => Raw::Release(p.0, p.1) });
                return ok;
            }
            WM_NCMOUSEMOVE => { if sh.inside.replace(false) { sh.push(Raw::Leave); } }
            WM_NCMOUSELEAVE => sh.push(Raw::Leave),
            WM_MOUSEMOVE => {
                if !sh.inside.replace(true) { track(h, false); sh.cursor.set(Cursor::Arrow); }
                let p = sh.dip(lp, false);
                sh.push(Raw::Move(p.0, p.1));
                return ok;
            }
            WM_MOUSELEAVE => { sh.inside.set(false); sh.push(Raw::Leave); return ok; }
            WM_LBUTTONDOWN => { SetCapture(h); let p = sh.dip(lp, false); sh.push(Raw::Press(p.0, p.1)); return ok; }
            WM_LBUTTONUP => { let _ = ReleaseCapture(); let p = sh.dip(lp, false); sh.push(Raw::Release(p.0, p.1)); return ok; }
            WM_RBUTTONUP => { let p = sh.dip(lp, false); sh.push(Raw::Right(p.0, p.1)); return ok; }
            WM_MBUTTONUP => { let p = sh.dip(lp, false); sh.push(Raw::Middle(p.0, p.1)); return ok; }
            WM_MOUSEWHEEL => { sh.push(Raw::Wheel((wp.0 >> 16) as i16 as f32 / 120.0)); return ok; }
            WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT => { set_cursor(sh.cursor.get()); return LRESULT(1); }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (ctrl, shift, alt) = mods();
                sh.push(Raw::Key(Key { vk: wp.0 as u16, ctrl, shift, alt }));
                if m == WM_KEYDOWN || wp.0 as u16 == VK_F10.0 { return ok; }
            }
            WM_CHAR => {
                let c = wp.0 as u16;
                if (0xD800..0xDC00).contains(&c) { sh.high.set(c); return ok; }
                let pair = [sh.high.replace(0), c];
                let s = String::from_utf16_lossy(if (0xDC00..0xE000).contains(&c) { &pair } else { &pair[1..] });
                if !s.chars().all(char::is_control) { sh.push(Raw::Text(s)); }
                return ok;
            }
            WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_KEYMENU => return ok,
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => { let _ = ValidateRect(Some(h), None); if let Ok(mut g) = sh.st.try_borrow_mut() { if let Some(s) = g.as_mut() { s.dirty = true; } } sh.pump(); return ok; }
            WM_SIZE => {
                let small = wp.0 as u32 == SIZE_MINIMIZED;
                let was = sh.st.try_borrow().ok().and_then(|g| g.as_ref().map(|s| s.ui.shown));
                if was == Some(small) { sh.push(Raw::App(WinEv::Shown(!small))); }
                if !small { sh.resized(); sh.pump(); }
                return ok;
            }
            WM_DPICHANGED => { let r = &*(lp.0 as *const RECT); let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); sh.resized(); return ok; }
            WM_GETMINMAXINFO => {
                let i = &mut *(lp.0 as *mut MINMAXINFO);
                let d = dpi(h);
                let k = d as f32 / 96.0;
                let edge = 2 * (GetSystemMetricsForDpi(SM_CXSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d));
                i.ptMinTrackSize = POINT { x: (sh.min.0 * k) as i32 + edge, y: (sh.min.1 * k) as i32 + edge / 2 };
                return ok;
            }
            WM_ACTIVATE => { sh.push(Raw::App(WinEv::Focus(wp.0 as u16 as u32 != WA_INACTIVE))); }
            WM_MOUSEACTIVATE if sh.hidden => return LRESULT(MA_NOACTIVATE as isize),
            WM_DISPLAYCHANGE => sh.push(Raw::App(WinEv::Screens)),
            WM_POWERBROADCAST if wp.0 as u32 == PBT_APMRESUMEAUTOMATIC => sh.push(Raw::App(WinEv::Resume)),
            // Pela mesma fila de tudo: chegando no meio de um desenho, espera a vez.
            #[cfg(feature = "teste")]
            WM_NULL => { let l = std::mem::take(&mut *TESTS.lock().unwrap()); for (v, tx) in l { sh.push(Raw::Test(v, tx)); } return ok; }
            WM_APP => { WOKEN.store(false, Ordering::Release); sh.push(Raw::App(WinEv::Wake)); return ok; }
            _ if m == sh.again && m != 0 => { sh.push(Raw::App(WinEv::Again)); return ok; }
            WM_CLOSE => { sh.push(Raw::App(WinEv::Close)); return ok; }
            WM_ENDSESSION if wp.0 != 0 => { sh.push(Raw::App(WinEv::Close)); return ok; }
            WM_DESTROY => { PostQuitMessage(0); return ok; }
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    }
}
fn track(h: HWND, nc: bool) { let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: if nc { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE }, hwndTrack: h, dwHoverTime: 0 }; let _ = unsafe { TrackMouseEvent(&mut t) }; }

/// Abre a janela e fica nela até fechar.
pub fn run(cfg: WinCfg, make: impl FnOnce(&mut Ui, Waker) -> Box<dyn App>) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        let _ = (COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE);
        let inst = GetModuleHandleW(None)?;
        let icon = |size: i32| if cfg.icon == 0 { HICON::default() } else { LoadImageW(Some(inst.into()), windows::core::PCWSTR(cfg.icon as usize as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR).map_or(HICON::default(), |h| HICON(h.0)) };
        let class = HSTRING::from(cfg.class);
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: inst.into(), hIcon: icon(64), hIconSm: icon(32), lpszClassName: windows::core::PCWSTR(class.as_ptr()), ..Default::default() });
        // Tamanho pedido em pontos do desenho; no meio da tela principal, sem passar dela.
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(mon, &mut m);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let (k, a) = (zoom_test().unwrap_or(dx) as f32 / 96.0, m.rcWork);
        let (w, h) = (((cfg.size.0 * k) as i32).min(a.right - a.left), ((cfg.size.1 * k) as i32).min(a.bottom - a.top));
        let (x, y) = if cfg.hidden { (-30000, -30000) } else { (a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2) };
        let ex = WS_EX_NOREDIRECTIONBITMAP | if cfg.hidden { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WS_EX_APPWINDOW };
        let sh: &'static Shell = Box::leak(Box::new(Shell { hwnd: Cell::default(), q: RefCell::default(), st: RefCell::new(None), high: Cell::new(0), late: Cell::new(false), inside: Cell::new(false), cursor: Cell::new(Cursor::Arrow), min: cfg.min, hidden: cfg.hidden, again: cfg.again, back: RefCell::new(None) }));
        let hwnd = CreateWindowExW(ex, &class, &HSTRING::from(cfg.title), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(inst.into()), None)?;
        sh.hwnd.set(hwnd);
        let dark = BOOL::from(true);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        SH.set(sh);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
        let k = dpi(hwnd) as f32 / 96.0;
        let mut ui = Ui::new(Gfx::new(hwnd, (r.right as u32, r.bottom as u32), k)?, hwnd);
        let app = make(&mut ui, Waker(hwnd.0 as isize));
        *sh.st.borrow_mut() = Some(State { ui, app, dirty: true, painted: Instant::now(), last: (Instant::now(), (-99.0, -99.0), 0), bad: 0 });
        sh.pump();   // a janela já aparece desenhada
        let _ = ShowWindow(hwnd, if cfg.hidden { SW_SHOWNOACTIVATE } else if cfg.minimized { SW_SHOWMINNOACTIVE } else if cfg.maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        #[cfg(feature = "teste")]
        remote(hwnd.0 as isize);
        let mut msg = MSG::default();
        loop {
            let wait = sh.st.borrow().as_ref().and_then(|s| s.due()).map_or(u32::MAX, |t| t.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as u32);
            if wait > 0 { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE); }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { SH.set(std::ptr::null()); *sh.st.borrow_mut() = None; return Ok(()); }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            sh.pump();
        }
    }
}

/// Controle por fora, só nos testes: uma linha de JSON por pedido em 127.0.0.1:SP_CTRL.
#[cfg(feature = "teste")]
type Asked = Vec<(serde_json::Value, std::sync::mpsc::Sender<serde_json::Value>)>;
#[cfg(feature = "teste")]
static PAINTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "teste")]
static TESTS: std::sync::Mutex<Asked> = std::sync::Mutex::new(vec![]);
#[cfg(feature = "teste")]
fn remote(hwnd: isize) {
    use std::io::{BufRead, BufReader, Write};
    let Some(port) = std::env::var("SP_CTRL").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
    let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", port)) else { return };
    std::thread::spawn(move || for s in l.incoming().flatten() {
        std::thread::spawn(move || {
            let mut out = s.try_clone().unwrap();
            for line in BufReader::new(s).lines().map_while(std::result::Result::ok) {
                let (tx, rx) = std::sync::mpsc::channel();
                let Ok(v) = serde_json::from_str(&line) else { continue };
                TESTS.lock().unwrap().push((v, tx));
                let _ = unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_NULL, WPARAM(0), LPARAM(0)) };
                let r = rx.recv_timeout(Duration::from_secs(20)).unwrap_or(serde_json::json!({ "erro": "sem resposta" }));
                if writeln!(out, "{r}").is_err() { return; }
            }
        });
    });
}
use windows::core::BOOL;
#[allow(unused_imports)]
use w as _w;
