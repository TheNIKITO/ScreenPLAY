//! Janela separada para uma transmissão (ou para um dos monitores dela): só a imagem, em qualquer lugar da tela.
//! Serve para pôr em outro monitor e para a "Captura de janela" do OBS. Ela continua desenhando coberta por outras ou com a
//! principal minimizada, e volta a mostrar sozinha quando a pessoa volta a transmitir. O som continua na janela principal.
use super::*;
use crate::media::present::Slot;
use std::{cell::{Cell, RefCell}, rc::Rc, sync::Once};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{DirectComposition::*, Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, Result, w},
};
use windows_numerics::Matrix3x2;

/// O mesmo nome de classe das janelas da versão em Electron: a "Captura de janela" já feita no OBS continua achando esta, e o
/// modo automático dele escolhe a captura certa para janelas desenhadas pela placa.
const CLASS: PCWSTR = w!("Chrome_WidgetWin_1");
const SIZE: (f32, f32) = (960.0, 540.0);
const LEAST: (f32, f32) = (320.0, 180.0);
/// Mouse parado em cima da imagem: some.
const REST: u32 = 1500;
const TIMER: usize = 1;

struct Tile { slot: Arc<Slot>, visual: IDCompositionVisual, swap: usize, place: [f32; 4] }
struct Scene { comp: IDCompositionDevice, _hold: IDCompositionTarget, root: IDCompositionVisual, tiles: Vec<Tile> }
/// Uma janela. Vive até ser fechada (por ela mesma ou pelo app).
struct Win { hwnd: Cell<HWND>, scene: RefCell<Option<Scene>>, closed: Cell<bool>, asleep: Cell<bool>, at: Cell<(i32, i32)>, back: Cell<Option<WINDOWPLACEMENT>>, wake: Waker, quiet: bool }
struct Pop { /** de quem: "u:<conta>" */ base: String, /** só este monitor */ part: Option<usize>, title: String, win: Rc<Win> }
#[derive(Default)]
pub struct Pops { list: Vec<Pop>, /** pessoa → transmissão que eu fechei: essa não volta sozinha */ no_auto: HashMap<String, u64> }

impl Win {
    fn open(title: &str, wake: Waker, quiet: bool) -> Result<Rc<Win>> {
        static ONCE: Once = Once::new();
        unsafe {
            let inst = GetModuleHandleW(None)?;
            ONCE.call_once(|| {
                let icon = |s: i32| LoadImageW(Some(inst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, s, s, LR_DEFAULTCOLOR).map_or(HICON::default(), |h| HICON(h.0));
                RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst.into(), hIcon: icon(64), hIconSm: icon(32), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), lpszClassName: CLASS, ..Default::default() });
            });
            let me = Rc::new(Win { hwnd: Cell::default(), scene: RefCell::default(), closed: Cell::new(false), asleep: Cell::new(false), at: Cell::new((-1, -1)), back: Cell::new(None), wake, quiet });
            // Nos testes: fora da tela, sem barra de tarefas e sem tomar o foco de ninguém.
            let ex = if quiet { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WS_EX_APPWINDOW };
            let pos = if quiet { -30000 } else { CW_USEDEFAULT };
            let h = CreateWindowExW(ex, CLASS, &HSTRING::from(title), WS_OVERLAPPEDWINDOW, pos, pos, 960, 540, None, None, Some(inst.into()), None)?;
            me.hwnd.set(h);
            SetWindowLongPtrW(h, GWLP_USERDATA, Rc::into_raw(me.clone()) as isize);   // devolvido em WM_NCDESTROY
            let dark = BOOL::from(true);
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
            let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let mut r = RECT { left: 0, top: 0, right: (SIZE.0 * k) as i32, bottom: (SIZE.1 * k) as i32 };
            let _ = AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, false, ex);
            let _ = SetWindowPos(h, None, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = ShowWindow(h, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOW });
            Ok(me)
        }
    }
    /// As imagens de agora, sem abrir de novo o que já está lá.
    fn feed(&self, comp: &IDCompositionDevice, slots: &[Arc<Slot>]) -> Result<()> {
        unsafe {
            let mut s = self.scene.borrow_mut();
            if s.as_ref().is_some_and(|s| s.comp.as_raw() != comp.as_raw()) { *s = None; }   // a placa reiniciou
            if s.is_none() {
                let hold = comp.CreateTargetForHwnd(self.hwnd.get(), true)?;
                let root = comp.CreateVisual()?;
                hold.SetRoot(&root)?;
                *s = Some(Scene { comp: comp.clone(), _hold: hold, root, tiles: vec![] });
            }
            let x = s.as_mut().unwrap();
            if x.tiles.len() != slots.len() || !x.tiles.iter().zip(slots).all(|(a, b)| Arc::ptr_eq(&a.slot, b)) {
                x.root.RemoveAllVisuals()?;
                x.tiles.clear();
                for slot in slots {
                    let visual = comp.CreateVisual()?;
                    visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                    x.root.AddVisual(&visual, false, None)?;
                    x.tiles.push(Tile { slot: slot.clone(), visual, swap: 0, place: [0.0; 4] });
                }
                comp.Commit()?;
            }
        }
        self.fit()
    }
    /// Põe cada imagem no lugar: inteira, do maior tamanho que couber.
    fn fit(&self) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd.get(), &mut r)?; }
        let Ok(mut s) = self.scene.try_borrow_mut() else { return Ok(()) };
        let Some(s) = s.as_mut() else { return Ok(()) };
        let shapes: Vec<f32> = s.tiles.iter().map(|t| stage::shape(&t.slot)).collect();
        let mut new = false;
        for (t, q) in s.tiles.iter_mut().zip(stage::cells(rect(0.0, 0.0, r.right as f32, r.bottom as f32), &shapes)) {
            let Some(f) = t.slot.get() else { continue };
            let raw = f.swap.as_raw() as usize;
            let k = (q.w / f.size.0 as f32).min(q.h / f.size.1 as f32);
            let v = q.mid(f.size.0 as f32 * k, f.size.1 as f32 * k);
            let p = [v.w / f.size.0 as f32, v.h / f.size.1 as f32, v.x, v.y];
            if t.swap == raw && t.place == p { continue; }
            unsafe {
                if t.swap != raw { t.visual.SetContent(&f.swap)?; }
                t.visual.SetTransform2(&Matrix3x2 { M11: p[0], M12: 0.0, M21: 0.0, M22: p[1], M31: p[2], M32: p[3] })?;
            }
            (t.swap, t.place, new) = (raw, p, true);
        }
        if new { unsafe { s.comp.Commit()?; } }
        Ok(())
    }
    /// Clique duplo: tela cheia, e de novo volta.
    fn full(&self) {
        let h = self.hwnd.get();
        unsafe {
            if let Some(p) = self.back.take() {
                SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
                let _ = SetWindowPlacement(h, &p);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
            } else if !self.quiet {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetWindowPlacement(h, &mut p).is_err() || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() { return; }
                self.back.set(Some(p));
                SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                let r = m.rcMonitor;
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_FRAMECHANGED);
            }
        }
    }
    fn close(&self) { if !self.closed.replace(true) { unsafe { let _ = DestroyWindow(self.hwnd.get()); } } }
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let raw = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Win;
        if raw.is_null() { return DefWindowProcW(h, m, wp, lp); }
        if m == WM_NCDESTROY { SetWindowLongPtrW(h, GWLP_USERDATA, 0); let me = Rc::from_raw(raw); me.closed.set(true); *me.scene.borrow_mut() = None; me.wake.wake(); return DefWindowProcW(h, m, wp, lp); }
        Rc::increment_strong_count(raw);   // fechar a janela aqui dentro não pode apagar o que estou usando
        let me = Rc::from_raw(raw);
        match m {
            WM_SIZE => { let _ = me.fit(); }
            WM_CLOSE => { me.close(); return LRESULT(0); }
            WM_LBUTTONDBLCLK => me.full(),
            WM_KEYDOWN if wp.0 == VK_F11.0 as usize || wp.0 == VK_ESCAPE.0 as usize && me.back.get().is_some() => me.full(),
            WM_MOUSEACTIVATE if me.quiet => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                let at = ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
                if me.at.replace(at) != at { if me.asleep.replace(false) { SetCursor(LoadCursorW(None, IDC_ARROW).ok()); } SetTimer(Some(h), TIMER, REST, None); }
            }
            WM_TIMER if wp.0 == TIMER => {
                let _ = KillTimer(Some(h), TIMER);
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == h { let mut r = RECT::default(); let _ = ScreenToClient(h, &mut p); let _ = GetClientRect(h, &mut r); if PtInRect(&r, p).as_bool() { me.asleep.set(true); SetCursor(None); } }
            }
            WM_SETCURSOR if me.asleep.get() && lp.0 as u32 & 0xffff == HTCLIENT => { SetCursor(None); return LRESULT(1); }
            WM_GETMINMAXINFO => { let k = GetDpiForWindow(h).max(96) as f32 / 96.0; (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (LEAST.0 * k) as i32, y: (LEAST.1 * k) as i32 }; return LRESULT(0); }
            WM_DPICHANGED => { let r = &*(lp.0 as *const RECT); let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); return LRESULT(0); }
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

impl Pops {
    /// Essa imagem está em alguma janela separada (que mostra mesmo com a principal minimizada)?
    pub fn shows(&self, slot: &Arc<Slot>) -> bool { self.list.iter().any(|p| p.win.scene.borrow().as_ref().is_some_and(|s| s.tiles.iter().any(|t| Arc::ptr_eq(&t.slot, slot)))) }
    /// Fecha as janelas de uma pessoa (ou todas).
    pub fn close(&mut self, base: Option<&str>) { self.list.retain(|p| { let hit = base.is_none_or(|b| p.base == b); if hit { p.win.close(); } !hit }); }
    #[cfg(feature = "teste")]
    pub fn state(&self) -> serde_json::Value {
        serde_json::json!(self.list.iter().map(|p| {
            let mut r = RECT::default();
            let _ = unsafe { GetClientRect(p.win.hwnd.get(), &mut r) };
            serde_json::json!({ "de": p.base, "parte": p.part, "titulo": p.title, "hwnd": p.win.hwnd.get().0 as isize, "tamanho": [r.right, r.bottom],
                "imagens": p.win.scene.borrow().iter().flat_map(|s| &s.tiles).map(|t| serde_json::json!({ "ligada": t.swap != 0, "x": t.place[2].round(), "y": t.place[3].round(), "w": t.slot.get().map(|s| (s.size.0 as f32 * t.place[0]).round()), "h": t.slot.get().map(|s| (s.size.1 as f32 * t.place[1]).round()) })).collect::<Vec<_>>() })
        }).collect::<Vec<_>>())
    }
}
/// `label`: o monitor, quando a janela é de um só.
fn title(name: &str, label: Option<String>) -> String { format!("ScreenPLAY - {}{}", kit::clean(name), label.map(|l| format!(" ({l})")).unwrap_or_default()) }

impl Core {
    /// Abre numa janela do Windows; se já estiver aberta, traz para a frente.
    pub fn pop(&mut self, ui: &Ui, pid: &str, part: Option<usize>) {
        let Some(snap) = self.room.as_ref().map(|r| r.snap.clone()) else { return };
        let (base, Some(w)) = (stage::person_key(&snap, pid), snap.watching.iter().find(|w| w.pid == pid)) else { return };
        let part = part.filter(|_| w.tiles.len() > 1);
        if let Some(p) = self.pops.list.iter().find(|p| p.base == base && p.part == part && !p.win.closed.get()) {
            if !self.quiet { unsafe { let h = p.win.hwnd.get(); if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetForegroundWindow(h); } }
            return;
        }
        let name = snap.people.iter().find(|p| p.pid == pid).map_or("Alguém", |p| &p.name);
        let title = title(name, part.map(|i| stage::label(w, i)));
        match Win::open(&title, self.bus.waker.clone(), self.quiet) {
            Ok(win) => self.pops.list.push(Pop { base, part, title, win }),
            Err(e) => { crate::log(&format!("[janela separada] {e}")); return self.toast("Não consegui abrir a janela separada.", Tone::Err); }
        }
        self.feed_pops(ui);
        if !self.prefs.flag("dica.janela", false) {
            self.prefs.set("dica.janela", true);
            self.toast_for("No OBS: Fonte → “Captura de janela” → escolha esta janela. Ela pode ficar atrás das outras, só não minimize.", Tone::Info, 12_000);
        }
    }
    /// Acerta as janelas com o retrato da sala. Quem parou de transmitir fica com a janela preta, esperando voltar.
    /// `true` = alguma foi fechada desde a última vez.
    pub fn feed_pops(&mut self, ui: &Ui) -> bool {
        let n = self.pops.list.len();
        self.pops.list.retain(|p| !p.win.closed.get());
        let less = self.pops.list.len() != n;
        if self.pops.list.is_empty() { return less; }
        let Some(snap) = self.room.as_ref().map(|r| r.snap.clone()) else { self.pops.close(None); return true };
        for p in &mut self.pops.list {
            let Some(who) = snap.people.iter().find(|x| x.pid != snap.me && stage::person_key(&snap, &x.pid) == p.base) else { let _ = p.win.feed(ui.g.comp(), &[]); continue };
            let w = snap.watching.iter().find(|w| w.pid == who.pid);
            let slots: Vec<Arc<Slot>> = w.map(|w| w.tiles.iter().enumerate().filter(|(i, _)| p.part.is_none_or(|k| k == *i)).map(|(_, t)| t.slot.clone()).collect()).unwrap_or_default();
            if let Err(e) = p.win.feed(ui.g.comp(), &slots) { crate::log(&format!("[janela separada] {e}")); }
            let Some(w) = w.filter(|w| !w.tiles.is_empty()) else { continue };
            let t = title(&who.name, p.part.map(|i| stage::label(w, i)));
            if t != p.title { let _ = unsafe { SetWindowTextW(p.win.hwnd.get(), &HSTRING::from(&t)) }; p.title = t; }
        }
        less
    }
    /// Quem tem janela separada (ou link aberto no OBS) e está transmitindo: começa a assistir sozinho. Menos a transmissão que eu mesmo fechei.
    pub fn follow(&mut self) {
        let Some(snap) = self.room.as_ref().map(|r| r.snap.clone()).filter(|s| s.entered) else { return };
        let mut want: HashSet<String> = crate::obs::watched().into_iter().map(|u| format!("u:{u}")).collect();
        want.extend(self.pops.list.iter().filter(|p| !p.win.closed.get()).map(|p| p.base.clone()));
        if want.is_empty() { return; }
        for p in &snap.people {
            let key = stage::person_key(&snap, &p.pid);
            if p.pid != snap.me && p.sharing && want.contains(&key) && !snap.watching.iter().any(|w| w.pid == p.pid) && self.pops.no_auto.get(&key) != Some(&p.seq) { self.watch(&p.pid); }
        }
    }
    /// Pedi para assistir: se eu tinha fechado, volta a abrir sozinha.
    pub fn wanted(&mut self, pid: &str) { if let Some(r) = &self.room { let k = stage::person_key(&r.snap, pid); self.pops.no_auto.remove(&k); } }
    /// Parei de assistir: fecham também as janelas dessa pessoa.
    pub fn unwatch(&mut self, pid: &str) {
        let Some(r) = &self.room else { return };
        r.room.unwatch(pid);
        let (k, seq) = (stage::person_key(&r.snap, pid), r.snap.people.iter().find(|p| p.pid == pid).map(|p| p.seq));
        if let Some(s) = seq { self.pops.no_auto.insert(k.clone(), s); }
        self.pops.close(Some(&k));
    }

    // ---------------- links para o OBS ----------------
    /// `slot`: "eu", "u/<conta>" ou "u/<conta>/2" (um dos monitores).
    pub fn copy_link(&mut self, slot: &str, who: &str) {
        let Some(url) = crate::obs::link(slot) else { return self.toast_for("O link do OBS não está disponível (outro programa ocupando a porta?). Feche e abra o ScreenPLAY.", Tone::Err, 8000) };
        #[cfg(feature = "teste")]
        if self.quiet { *LINK.lock().unwrap() = url; return self.link_ok(who); }   // nos testes não mexe na área de transferência
        if os::copy_text(self.hwnd, &url) { self.link_ok(who); } else { self.toast("Não consegui copiar.", Tone::Err); }
    }
    fn link_ok(&mut self, who: &str) { self.toast_for(format!("Link da câmera {who} copiado! No OBS: Fontes → + → “Navegador” → cole o link em URL e use largura 1920 e altura 1080. Pode deixar o ScreenPLAY minimizado."), Tone::Info, 12_000); }
    pub fn link_of(&mut self, pid: &str, part: Option<usize>) {
        let Some(p) = self.room.as_ref().and_then(|r| r.snap.people.iter().find(|p| p.pid == pid)).filter(|p| !p.uid.is_empty()).cloned() else { return self.toast("Não deu pra gerar o link dessa pessoa.", Tone::Err) };
        self.copy_link(&format!("u/{}{}", p.uid, part.map(|i| format!("/{}", i + 1)).unwrap_or_default()), &format!("de {}", kit::clean(&p.name)));
    }
}
#[cfg(feature = "teste")]
pub static LINK: Mutex<String> = Mutex::new(String::new());
