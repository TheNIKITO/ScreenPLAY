//! A sala por dentro: quem transmite, o que estou vendo e como arrumo isso na tela.
//! Cada transmissão que assisto vira um "quadro" (todos os monitores juntos) ou um quadro por monitor, se eu separar.
//! Dois jeitos de arrumar: automático (a escolhida grande, as outras pequenas embaixo) e livre (cada quadro onde e do tamanho que eu quiser).
use super::*;
use crate::{media::present::Slot, room::Person};
use dialogs::{Item, Menu};
use serde_json::json;
use windows::Win32::{Foundation::HWND, UI::{Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT}, WindowsAndMessaging::IsIconic}};

const GAP: f32 = 10.0;
const MINI: f32 = 116.0;                   // altura das miniaturas
const CARD: f32 = 206.0 / MINI;            // formato do cartão pequeno
const WIDE: f32 = 16.0 / 9.0;
const LEAST: (f32, f32) = (200.0, 112.0);  // menor quadro no tamanho livre
const EMOJIS: [&str; 5] = ["😂", "🔥", "👍", "😮", "❤️"];
const REST: Duration = Duration::from_millis(2500);   // mouse parado: os botões somem
const FLY: f32 = 2.8;                      // segundos que uma reação fica subindo
const DARK: Rgb = hex(0x0e0f12);           // barra por cima do vídeo: escura em qualquer tema
const SOFT: Rgb = hex(0xa0a7af);
const N: u8 = 1; const S: u8 = 2; const E: u8 = 4; const W: u8 = 8;   // lados de um quadro
const EDGES: [u8; 8] = [N, S, E, W, N | E, N | W, S | E, S | W];

/// O que escolhi para uma transmissão que estou vendo.
struct Look { seq: u64, split: bool, /** monitores separados que fechei */ gone: Vec<usize>, vol: f32, muted: bool, /** entrou sem som e ainda não liguei */ hush: bool, since: Instant }
/// Um quadro na tela.
struct Pane { key: String, pid: String, uid: String, name: String, /** " · Tela 2", " · 2 monitores" */ tail: String, idx: Vec<usize>, tiles: Vec<Arc<Slot>>, many: bool, split: bool, audio: bool, /** o primeiro desta pessoa: reações e aviso de som */ first: bool, /** nome do lugar guardado */ spot: String }
#[derive(Clone, Copy, PartialEq)]
enum Kind { Big, Mini, Free, Full }
struct Drag { key: String, spot: String, id: Id, dir: u8, from: Rect, at: (f32, f32), shapes: Vec<f32>, moved: bool }
struct Awake { until: Instant, over: bool, at: Option<(f32, f32)> }
struct Fly { target: String, emoji: String, who: String, x: f32, born: Instant }
/// O que os botões e o menu do botão direito fazem.
#[derive(Clone)]
pub enum Act { Watch(String, /** começar muda */ bool), Focus(String), Full(String), Sound(String, f32, bool), Mute(String), React(String, &'static str), Moods(String), Split(String), Join(String), /** separar aqui ou em janelas? */ Apart(String), /** numa janela do Windows (`None` = todos os monitores juntos) */ Pop(String, Option<usize>), /** uma janela para cada monitor */ Pops(String), /** link para o OBS */ Link(String, Option<usize>), Free, Close(String), Menu(String) }

#[derive(Default)]
pub struct Stage {
    /// De que sala é o resto.
    cid: String,
    looks: HashMap<String, Look>, focus: String, full: String,
    free: bool, spots: Vec<(String, [f32; 4])>, loaded: bool,
    /// Quadros de baixo para cima (no tamanho livre um pode cobrir o outro).
    pile: Vec<String>,
    drag: Option<Drag>, area: Rect, /** onde cada quadro ficou, dentro da área */ placed: Vec<(String, Rect)>,
    awake: HashMap<String, Awake>,
    asked: Option<(String, Instant)>, /** miniatura que acabou de virar a grande */ grown: Option<(String, Instant)>, moods: Option<(String, (f32, f32))>,
    fly: Vec<Fly>, flown: f32,
    /// Monitores que apareceram neste quadro da tela e o que a sala já sabe deles.
    seen: HashSet<usize>, told: HashMap<usize, bool>, drawn: bool,
}

// ---------------- contas ----------------
pub(super) fn shape(s: &Slot) -> f32 { s.get().map_or(WIDE, |s| s.size.0 as f32 / s.size.1.max(1) as f32) }
fn crisp(ui: &Ui, r: Rect) -> Rect { let (x, y) = (ui.g.snap(r.x), ui.g.snap(r.y)); rect(x, y, ui.g.snap(r.r()) - x, ui.g.snap(r.b()) - y) }
/// Como `clamp`, mas o limite de baixo vence quando não cabe.
fn keep(v: f32, lo: f32, hi: f32) -> f32 { v.max(lo).min(hi.max(lo)) }
/// Vários monitores no mesmo quadro: as colunas que deixam a imagem maior (quadro largo = lado a lado; alto = empilhado).
pub(super) fn cells(r: Rect, shapes: &[f32]) -> Vec<Rect> {
    let n = shapes.len();
    if n < 2 { return vec![r; n]; }
    let ar = shapes.iter().sum::<f32>() / n as f32;
    let (mut cols, mut w) = (n, 0.0);
    for k in (1..=n).rev() { let x = (r.w / k as f32).min(r.h / n.div_ceil(k) as f32 * ar); if x > w * 1.01 { (cols, w) = (k, x); } }
    let h = w / ar;
    let o = r.mid(w * cols as f32, h * n.div_ceil(cols) as f32);
    (0..n).map(|i| rect(o.x + (i % cols) as f32 * w, o.y + (i / cols) as f32 * h, w, h)).collect()
}
/// Formatos sem faixa preta: monitores lado a lado ou empilhados.
fn shapes(tiles: &[Arc<Slot>]) -> Vec<f32> {
    let (n, row) = (tiles.len() as f32, tiles.iter().map(|s| shape(s)).sum::<f32>());
    match tiles.len() { 0 => vec![WIDE], 1 => vec![row], _ => vec![row, row / n / n] }
}
/// Automático: os grandes em cima, lado a lado, e as miniaturas embaixo; tudo no meio. As miniaturas encolhem (e quebram em linhas) se não couberem.
fn spotlight(a: Rect, big: &[f32], small: &[f32]) -> (Vec<Rect>, Vec<Rect>) {
    let (mut h, mut rows): (f32, Vec<Vec<usize>>) = (MINI, vec![]);
    while !small.is_empty() {
        rows = vec![vec![]];
        let mut x = 0.0;
        for (i, s) in small.iter().enumerate() {
            let w = s * h;
            if x > 0.0 && x + w > a.w + 0.5 { rows.push(vec![]); x = 0.0; }
            rows.last_mut().unwrap().push(i);
            x += w + GAP;
        }
        if rows.len() == 1 || h <= 40.0 || rows.len() == 2 && h <= 76.0 { break; }
        h -= 4.0;
    }
    let strip = if small.is_empty() { 0.0 } else { rows.len() as f32 * (h + GAP) - GAP };
    let n = big.len().max(1) as f32;
    let room = (a.h - if strip > 0.0 { strip + GAP + 2.0 } else { 0.0 }).max(40.0);
    let ws: Vec<f32> = big.iter().map(|s| ((a.w - GAP * (n - 1.0)) / n).min(room * s).max(1.0)).collect();
    let tall = ws.iter().zip(big).map(|(w, s)| w / s).fold(0.0, f32::max);
    let mut y = a.y + (a.h - tall - if strip > 0.0 { strip + GAP + 2.0 } else { 0.0 }).max(0.0) / 2.0;
    let mut x = a.x + (a.w - ws.iter().sum::<f32>() - GAP * (n - 1.0)) / 2.0;
    let bigs = ws.iter().zip(big).map(|(w, s)| { let r = rect(x, y + (tall - w / s) / 2.0, *w, w / s); x += w + GAP; r }).collect();
    y += tall + GAP + 2.0;
    let mut minis = vec![Rect::default(); small.len()];
    for row in rows {
        let mut x = a.x + (a.w - row.iter().map(|i| small[*i] * h + GAP).sum::<f32>() + GAP) / 2.0;
        for i in row { minis[i] = rect(x, y, small[i] * h, h); x += small[i] * h + GAP; }
        y += h + GAP;
    }
    (bigs, minis)
}
/// Só cartões: colunas de pelo menos 340, no meio. Sem altura para isso, o que deixar o cartão maior.
fn deck(a: Rect, n: usize) -> Vec<Rect> {
    if n == 0 { return vec![]; }
    let width = |cols: usize| { let (c, r) = (cols as f32, n.div_ceil(cols) as f32); ((a.w - GAP * (c - 1.0)) / c, (a.h - GAP * (r - 1.0)) / r * WIDE) };
    let mut cols = (((a.w + GAP) / (340.0 + GAP)) as usize).clamp(1, n);
    let (by_w, by_h) = width(cols);
    if by_w > by_h { cols = (1..=n).rev().fold((cols, 0.0), |best, k| { let (x, y) = width(k); let w = x.min(y); if w > best.1 * 1.05 { (k, w) } else { best } }).0; }
    let (by_w, by_h) = width(cols);
    let w = by_w.min(by_h).min(if n == 1 { 720.0 } else { f32::MAX }).max(1.0);
    let (h, rows) = (w / WIDE, n.div_ceil(cols));
    let top = a.y + (a.h - h * rows as f32 - GAP * (rows - 1) as f32) / 2.0;
    (0..n).map(|i| {
        let row = i / cols;
        let in_row = if row + 1 == rows { n - row * cols } else { cols } as f32;
        rect(a.x + (a.w - in_row * w - GAP * (in_row - 1.0)) / 2.0 + (i % cols) as f32 * (w + GAP), top + row as f32 * (h + GAP), w, h)
    }).collect()
}
/// Puxar uma borda ou um canto. Perto do formato certo encosta nele (sem faixa preta); com Shift, fica sempre nele.
fn stretch(from: Rect, dir: u8, d: (f32, f32), area: (f32, f32), shapes: &[f32], lock: bool) -> Rect {
    let (mut l, mut t, mut r, mut b) = (from.x, from.y, from.r(), from.b());
    if dir & W != 0 { l = keep(l + d.0, 0.0, r - LEAST.0); }
    if dir & E != 0 { r = keep(r + d.0, l + LEAST.0, area.0); }
    if dir & N != 0 { t = keep(t + d.1, 0.0, b - LEAST.1); }
    if dir & S != 0 { b = keep(b + d.1, t + LEAST.1, area.1); }
    let (w, h) = (r - l, b - t);
    let near = shapes.iter().map(|a| (*a, (w / h / a - 1.0).abs())).min_by(|x, y| x.1.total_cmp(&y.1));
    if let Some((a, off)) = near && (lock || off < 0.035) {
        if dir & (E | W) == 0 { r = area.0.min(l + h * a); } else if dir & N != 0 { t = (b - w / a).max(0.0); } else { b = area.1.min(t + w / a); }
    }
    rect(l, t, r - l, b - t)
}
/// Quadro que ainda não tem lugar: no meio, um pouco deslocado a cada novo.
fn middle(area: (f32, f32), ar: f32, n: usize) -> Rect {
    let w = (area.0 * 0.66).min(area.1 * 0.8 * ar);
    let (h, off) = (w / ar, (n % 6) as f32 * 28.0);
    rect(keep((area.0 - w) / 2.0 + off, 0.0, area.0 - w), keep((area.1 - h) / 2.0 + off, 0.0, area.1 - h), w, h)
}
/// Acabou de separar: partes iguais, em volta de onde o quadro estava.
fn halves(area: (f32, f32), old: Rect, shapes: &[f32]) -> Vec<Rect> {
    const G: f32 = 12.0;
    let n = shapes.len();
    let cols = (n as f32).sqrt().ceil().max(1.0);
    let rows = (n as f32 / cols).ceil();
    let size: Vec<(f32, f32)> = shapes.iter().map(|a| { let w = ((area.0 - G * (cols - 1.0)) / cols).min((area.1 - G * (rows - 1.0)) / rows * a); (w, w / a) }).collect();
    let (w, h) = size.iter().fold((0.0f32, 0.0f32), |m, s| (m.0.max(s.0), m.1.max(s.1)));
    let (x0, all) = ((area.0 - w * cols - G * (cols - 1.0)).max(0.0) / 2.0, h * rows + G * (rows - 1.0));
    let top = keep(old.cy() - all / 2.0, 0.0, area.1 - all);
    size.iter().enumerate().map(|(i, s)| rect(x0 + (i as f32 % cols) * (w + G) + (w - s.0) / 2.0, top + (i as f32 / cols).floor() * (h + G) + (h - s.1) / 2.0, s.0, s.1)).collect()
}
/// Barras do sinal, dica e nível (0 = sem medida, 1 = ruim, 3 = regular, 4 = bom).
fn ping(snap: &Snap) -> (usize, String) {
    let others: Vec<&Person> = snap.people.iter().filter(|p| p.pid != snap.me).collect();
    let list: Vec<(&str, u32)> = others.iter().filter_map(|p| Some((p.name.as_str(), p.ping?))).collect();
    let Some(worst) = list.iter().map(|x| x.1).max() else { return (0, if others.is_empty() { "Sozinho na sala — sem ping para medir" } else { "Medindo ping…" }.into()) };
    let tip = if let [(_, ms)] = list[..] { format!("Ping: {ms} ms") } else { format!("Ping\n{}", list.iter().map(|(n, ms)| format!("{}: {ms} ms", kit::clean(n))).collect::<Vec<_>>().join("\n")) };
    (if worst <= 80 { 4 } else if worst <= 150 { 3 } else { 1 }, tip)
}
/// A mesma pessoa em outro dia: pela conta; sem conta, só enquanto está na sala.
pub(super) fn person_key(snap: &Snap, pid: &str) -> String { match snap.people.iter().find(|p| p.pid == pid) { Some(p) if !p.uid.is_empty() => format!("u:{}", p.uid), _ => format!("p:{pid}") } }
/// O nome de um monitor da transmissão.
pub(super) fn label(w: &crate::room::Watch, i: usize) -> String { match w.tiles.get(i) { Some(t) if !t.label.is_empty() => t.label.clone(), _ => format!("Tela {}", i + 1) } }
/// Som que deixei para essa pessoa da última vez.
fn saved_sound(c: &Core, key: &str) -> (f32, bool) { c.prefs.get("som.pessoas").as_array().into_iter().flatten().find(|x| x[0] == key).map_or((1.0, false), |x| (x[1].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32, x[2] == true)) }
fn save_sound(c: &mut Core, key: &str, vol: f32, muted: bool) {
    let mut l = c.prefs.get("som.pessoas").as_array().cloned().unwrap_or_default();
    l.retain(|x| x[0] != key);
    if vol < 0.995 || muted { l.push(json!([key, (vol * 100.0).round() as f64 / 100.0, muted])); }
    l.drain(..l.len().saturating_sub(100));
    c.prefs.set("som.pessoas", l);
}

impl Stage {
    /// A sala inteira (cabeçalho e palco) dentro de `r`.
    pub fn draw(&mut self, c: &mut Core, ui: &mut Ui, mut r: Rect) {
        self.sync(c);
        let Some(snap) = c.room.as_ref().map(|r| r.snap.clone()) else { return };
        let panes = self.panes(&snap);
        let cards: Vec<&Person> = snap.people.iter().filter(|p| p.sharing && p.pid != snap.me && !snap.watching.iter().any(|w| w.pid == p.pid)).collect();
        let sound = cards.iter().any(|p| p.audio);
        let mut acts = vec![];
        // Clique duplo numa miniatura: no primeiro ela cresceu e o mouse ficou em cima de outra coisa. O segundo ainda é dela.
        if ui.inp.press && let Some((k, at)) = self.grown.take() && ui.inp.clicks == 2 && at.elapsed() < Duration::from_millis(500) { ui.active = 0; acts.push(Act::Full(k)); }
        self.header(c, ui, r.top(52.0), &snap, !panes.is_empty(), &mut acts);
        let st = crisp(ui, r.pad(8.0, 0.0, 8.0, 8.0));
        ui.g.fill(st, 10.0, ui.th.well());
        let a = st.inset(GAP);
        self.area = a;
        self.fly.retain(|f| f.born.elapsed().as_secs_f32() < FLY);
        self.dragging(c, ui);
        self.placed.clear();
        ui.g.clip(st);
        if panes.is_empty() && cards.is_empty() { self.empty(c, ui, st, &snap); }
        else if panes.is_empty() { for (p, q) in cards.iter().zip(deck(a, cards.len())) { self.card(c, ui, q, p, Some(sound), &mut acts); } }
        else if self.free {
            for p in &panes { if !self.pile.contains(&p.key) { self.pile.push(p.key.clone()); } }
            self.pile.retain(|k| panes.iter().any(|p| p.key == *k));
            let order: Vec<&Pane> = self.pile.iter().filter_map(|k| panes.iter().find(|p| p.key == *k)).collect();
            for p in order {
                let f = self.place(p, &panes);
                self.pane(c, ui, rect(a.x + f[0] * a.w, a.y + f[1] * a.h, f[2] * a.w, f[3] * a.h), p, Kind::Free, &mut acts);
            }
            let small = 206.0f32.min((a.w - GAP * (cards.len().max(1) - 1) as f32) / cards.len().max(1) as f32);
            for (i, p) in cards.iter().enumerate() { let q = rect(a.r() - small - i as f32 * (small + GAP), a.b() - MINI, small, MINI); self.card(c, ui, q, p, None, &mut acts); }
        } else {
            // Monitores separados da mesma pessoa ficam grandes juntos, lado a lado.
            let main = panes.iter().find(|p| p.key == self.focus).unwrap_or(&panes[0]).pid.clone();
            let (big, small): (Vec<&Pane>, Vec<&Pane>) = panes.iter().partition(|p| p.pid == main);
            let forms = |l: &[&Pane]| l.iter().map(|p| shapes(&p.tiles)[0]).collect::<Vec<_>>();
            let minis: Vec<f32> = forms(&small).into_iter().chain(cards.iter().map(|_| CARD)).collect();
            let (bs, ms) = spotlight(a, &forms(&big), &minis);
            for (p, q) in big.iter().zip(bs) { self.pane(c, ui, q, p, Kind::Big, &mut acts); }
            for (p, q) in small.iter().zip(&ms) { self.pane(c, ui, *q, p, Kind::Mini, &mut acts); }
            for (p, q) in cards.iter().zip(&ms[small.len()..]) { self.card(c, ui, *q, p, None, &mut acts); }
        }
        self.flying(ui, st, &snap.me, true);
        ui.g.unclip();
        self.mood_bar(ui, &mut acts);
        for x in acts { self.run(c, ui, x); }
    }
    /// Um quadro ocupa a tela inteira? Então só ele é desenhado, com `draw_full`.
    pub fn full(&self) -> bool { !self.full.is_empty() }
    pub fn draw_full(&mut self, c: &mut Core, ui: &mut Ui) {
        self.sync(c);
        let panes = c.room.as_ref().map(|r| self.panes(&r.snap)).unwrap_or_default();
        let Some(p) = panes.iter().find(|p| p.key == self.full) else { return self.leave_full(ui) };
        self.drawn = !ui.g.dry;
        self.fly.retain(|f| f.born.elapsed().as_secs_f32() < FLY);
        let mut acts = vec![];
        self.pane(c, ui, ui.win, p, Kind::Full, &mut acts);
        self.mood_bar(ui, &mut acts);
        for x in acts { self.run(c, ui, x); }
    }
    fn leave_full(&mut self, ui: &mut Ui) { self.full.clear(); ui.cmds.push(Cmd::Full(false)); }
    /// Chegou retrato novo da sala, saí dela, ou a janela sumiu/voltou.
    pub fn changed(&mut self, c: &mut Core) {
        self.sync(c);
        if unsafe { IsIconic(HWND(c.hwnd as _)) }.as_bool() { self.seen.clear(); self.tell(c); }   // minimizado: ninguém está vendo
    }
    /// Fim de cada volta do app: conta à sala que monitores não estão aparecendo e sai da tela cheia que ficou sem dono.
    pub fn after(&mut self, c: &mut Core, ui: &mut Ui) {
        if ui.g.dry { return; }
        self.sync(c);
        if !std::mem::take(&mut self.drawn) { self.full.clear(); }   // fui para outra parte do app
        if self.full.is_empty() && ui.full { ui.cmds.push(Cmd::Full(false)); }
        self.tell(c);
        self.seen.clear();
    }
    fn tell(&mut self, c: &Core) {
        let Some(r) = &c.room else { return self.told.clear() };
        let mut now = HashMap::new();
        for w in &r.snap.watching { for (i, t) in w.tiles.iter().enumerate() {
            let k = Arc::as_ptr(&t.slot) as usize;   // ligação nova = superfície nova, que começa aparecendo
            let on = self.seen.contains(&k) || c.pops.shows(&t.slot);
            if self.told.get(&k).copied().unwrap_or(true) != on { r.room.visible(&w.pid, i, on); }
            now.insert(k, on);
        } }
        self.told = now;
    }
    /// Reação chegando (as minhas também voltam por aqui).
    pub fn react(&mut self, _ui: &mut Ui, target: String, emoji: String, who: String) {
        self.flown = (self.flown + 0.618_034) % 1.0;   // uma longe da outra
        if self.fly.len() >= 30 { self.fly.remove(0); }
        self.fly.push(Fly { target, emoji, who: kit::clean(&who), x: self.flown, born: Instant::now() });
    }
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if self.moods.take().is_some() { return true; }
        if self.full.is_empty() { return false; }
        self.leave_full(ui);
        true
    }

    // ---------------- dados ----------------
    /// Acerta o que é meu com o retrato da sala.
    fn sync(&mut self, c: &mut Core) {
        if !std::mem::replace(&mut self.loaded, true) {
            self.free = c.prefs.flag("palco.livre", false);
            let n = |v: &serde_json::Value| v.as_f64().unwrap_or(-1.0) as f32;
            self.spots = c.prefs.get("palco.lugares").as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_str()?.to_string(), [n(&x[1]), n(&x[2]), n(&x[3]), n(&x[4])]))).filter(|(_, f)| f[0] >= 0.0 && f[1] >= 0.0 && f[2] > 0.02 && f[3] > 0.02 && f.iter().all(|v| *v <= 1.0)).collect();
        }
        let Some((cid, snap)) = c.room.as_ref().map(|r| (r.cid.clone(), r.snap.clone())) else { if !self.cid.is_empty() { self.forget(); } return };
        if cid != self.cid { self.forget(); self.cid = cid; }
        for w in &snap.watching {
            if self.looks.get(&w.pid).is_some_and(|l| l.seq == w.seq) { continue; }
            // Começou agora: em destaque e com o som do jeito que deixei essa pessoa da última vez.
            let (vol, was) = saved_sound(c, &person_key(&snap, &w.pid));
            let muted = w.muted || was;
            self.looks.insert(w.pid.clone(), Look { seq: w.seq, split: false, gone: vec![], vol, muted, hush: muted, since: Instant::now() });
            self.focus = w.pid.clone();
            if (vol, muted) != (w.volume, w.muted) { self.sound_to(c, &w.pid); }
        }
        let here = |pid: &str| snap.watching.iter().any(|w| w.pid == pid);
        self.looks.retain(|p, _| here(p));
        if self.asked.as_ref().is_some_and(|(p, at)| here(p) || at.elapsed() > Duration::from_secs(3)) { self.asked = None; }
    }
    /// Saí da sala: o que era dela não vale para a próxima (o jeito de arrumar e os lugares, sim).
    fn forget(&mut self) {
        let (free, spots) = (self.free, std::mem::take(&mut self.spots));
        *self = Stage { free, spots, loaded: true, ..Default::default() };
    }
    fn sound_to(&self, c: &Core, pid: &str) { if let (Some(r), Some(l)) = (&c.room, self.looks.get(pid)) { r.room.sound(pid, l.vol, l.muted || c.quiet); } }   // nos testes, sempre mudo de verdade
    fn panes(&self, snap: &Snap) -> Vec<Pane> {
        let mut out = vec![];
        for w in &snap.watching {
            let Some(l) = self.looks.get(&w.pid) else { continue };
            let (uid, name) = snap.people.iter().find(|p| p.pid == w.pid).map_or((String::new(), "Alguém".to_string()), |p| (p.uid.clone(), kit::clean(&p.name)));
            let (n, spot) = (w.tiles.len(), person_key(snap, &w.pid));
            let mut parts: Vec<usize> = if l.split && n > 1 { (0..n).filter(|i| !l.gone.contains(i)).collect() } else { vec![] };
            let split = !parts.is_empty();
            if !split { parts.push(0); }
            for (j, i) in parts.into_iter().enumerate() {
                let idx: Vec<usize> = if split { vec![i] } else { (0..n).collect() };
                out.push(Pane {
                    key: if split && i > 0 { format!("{}#{i}", w.pid) } else { w.pid.clone() }, spot: if split { format!("{spot}#{i}") } else { spot.clone() },
                    tail: if split { format!(" · {}", label(w, i)) } else if n > 1 { format!(" · {n} monitores") } else { String::new() },
                    pid: w.pid.clone(), uid: uid.clone(), name: name.clone(), tiles: idx.iter().map(|i| w.tiles[*i].slot.clone()).collect(), idx, many: n > 1, split, audio: w.audio, first: j == 0,
                });
            }
        }
        out
    }
    fn find(&self, c: &Core, key: &str) -> Option<Pane> { self.panes(&c.room.as_ref()?.snap).into_iter().find(|p| p.key == key) }

    // ---------------- o que os botões fazem ----------------
    pub fn run(&mut self, c: &mut Core, ui: &mut Ui, a: Act) {
        match a {
            Act::Watch(pid, hush) => {
                c.wanted(&pid);
                if hush { if let Some(r) = &c.room { r.room.watch(&pid, true); } } else { c.watch(&pid); }
                self.asked = Some((pid, Instant::now()));
                ui.after(Duration::from_millis(3050));
            }
            Act::Focus(k) => { self.grown = Some((k.clone(), Instant::now())); self.focus = k; }
            Act::Full(k) => if self.full.is_empty() { self.full = k; ui.cmds.push(Cmd::Full(true)); } else { self.leave_full(ui); },
            Act::Sound(pid, vol, muted) => {
                let Some(l) = self.looks.get_mut(&pid) else { return };
                if (l.vol, l.muted) == (vol, muted) { return; }
                (l.vol, l.muted) = (vol, muted);
                if !muted { l.hush = false; }
                self.sound_to(c, &pid);
                if let Some(k) = c.room.as_ref().map(|r| person_key(&r.snap, &pid)) { save_sound(c, &k, vol, muted); }
            }
            Act::Mute(pid) => if let Some(l) = self.looks.get(&pid) { let m = !l.muted && l.vol > 0.0; let v = if !m && l.vol == 0.0 { 0.8 } else { l.vol }; self.run(c, ui, Act::Sound(pid, v, m)); },
            Act::React(pid, e) => if let Some(r) = &c.room { r.room.react(&pid, e); },
            Act::Moods(pid) => self.moods = Some((pid, ui.mouse())),
            Act::Split(pid) => self.split(c, ui, &pid),
            Act::Join(pid) => if let Some(l) = self.looks.get_mut(&pid) { l.split = false; l.gone.clear(); if !self.full.is_empty() { self.full = pid.clone(); } self.focus = pid; },
            Act::Apart(pid) => {
                let act = |icon, text: &str, sub, a: Act| Item { sub, ..Item::new(icon, text, move |sp: &mut Sp, ui: &mut Ui| sp.stage.run(&mut sp.c, ui, a)) };
                c.toggle_menu(Menu { items: vec![
                    act("split", "Separar aqui no app", "Cada monitor vira um quadro que você move e redimensiona", Act::Split(pid.clone())),
                    act("popout", "Abrir em janelas do Windows", "Uma janela para cada monitor, em qualquer lugar da sua tela", Act::Pops(pid)),
                ], at: ui.mouse(), up: true, from: 0, w: 0.0 });
            }
            Act::Pop(pid, part) => c.pop(ui, &pid, part),
            Act::Pops(pid) => { let n = c.room.as_ref().and_then(|r| r.snap.watching.iter().find(|w| w.pid == pid)).map_or(0, |w| w.tiles.len()); for i in 0..n { c.pop(ui, &pid, Some(i)); } }
            Act::Link(pid, part) => c.link_of(&pid, part),
            Act::Free => self.set_free(c, !self.free),
            Act::Close(key) => self.close(c, &key),
            Act::Menu(key) => self.menu(c, ui, &key),
        }
    }
    /// Fechar um dos monitores separados: some só ele (o som continua). O último fecha a transmissão.
    fn close(&mut self, c: &mut Core, key: &str) {
        let Some(p) = self.find(c, key) else { return };
        let left = c.room.as_ref().map_or(0, |r| self.panes(&r.snap).iter().filter(|o| o.pid == p.pid).count());
        if p.split && left > 1 {
            if let Some(l) = self.looks.get_mut(&p.pid) { l.gone.push(p.idx[0]); }
            c.toast_for("Monitor fechado. Para trazer de volta, use “Juntar monitores” no outro.", Tone::Info, 5000);
        } else { c.unwatch(&p.pid); }
    }
    fn split(&mut self, c: &mut Core, ui: &mut Ui, pid: &str) {
        let Some(old) = self.find(c, pid).filter(|p| p.many && !p.split) else { return };
        if !self.full.is_empty() { self.leave_full(ui); }
        let at = self.placed.iter().find(|x| x.0 == pid).map(|x| x.1).unwrap_or(rect(0.0, 0.0, self.area.w, self.area.h));
        self.set_spot(&old.spot, at);   // quando juntar, volta para cá
        self.set_free(c, true);         // separados: cada um no seu lugar
        if let Some(l) = self.looks.get_mut(pid) { l.split = true; l.gone.clear(); }
        // Primeira vez: partes iguais. Depois, cada um volta para onde foi deixado.
        let forms: Vec<f32> = old.tiles.iter().map(|s| shape(s)).collect();
        for (i, r) in halves((self.area.w, self.area.h), at, &forms).into_iter().enumerate() { let k = format!("{}#{i}", old.spot); if !self.spots.iter().any(|s| s.0 == k) { self.set_spot(&k, r); } }
        self.pile.retain(|k| k != pid);   // os dois por cima dos outros
        self.save(c);
    }

    // ---------------- tamanho livre ----------------
    // Os lugares ficam em frações da área (acompanham a janela) e guardados por pessoa.
    fn set_spot(&mut self, key: &str, r: Rect) {
        let a = self.area;
        if a.empty() { return; }
        self.spots.retain(|s| s.0 != key);
        self.spots.push((key.into(), [r.x / a.w, r.y / a.h, r.w / a.w, r.h / a.h]));   // os mais antigos saem primeiro
    }
    fn place(&mut self, p: &Pane, all: &[Pane]) -> [f32; 4] {
        if let Some(s) = self.spots.iter().find(|s| s.0 == p.spot) { return s.1; }
        let n = all.iter().filter(|o| o.key != p.key && self.spots.iter().any(|s| s.0 == o.spot)).count();
        self.set_spot(&p.spot, middle((self.area.w, self.area.h), shapes(&p.tiles)[0], n));
        self.spots.last().map_or([0.1, 0.1, 0.8, 0.8], |s| s.1)
    }
    fn save(&mut self, c: &mut Core) {
        self.spots.drain(..self.spots.len().saturating_sub(60));
        let n = |v: f32| (v as f64 * 1e5).round() / 1e5;
        c.prefs.set("palco.lugares", self.spots.iter().map(|(k, f)| json!([k, n(f[0]), n(f[1]), n(f[2]), n(f[3])])).collect::<Vec<_>>());
    }
    /// Ligando, tudo continua exatamente onde está; daí em diante é só arrastar.
    fn set_free(&mut self, c: &mut Core, on: bool) {
        if on && !self.free { let panes = c.room.as_ref().map(|r| self.panes(&r.snap)).unwrap_or_default(); for (k, r) in self.placed.clone() { if let Some(p) = panes.iter().find(|p| p.key == k) { self.set_spot(&p.spot, r); } } }
        self.free = on;
        c.prefs.set("palco.livre", on);
        if on { self.save(c); }
    }
    /// Pegou o quadro: `dir` = que borda (0 = a imagem, para mudar de lugar).
    fn grab(&mut self, ui: &Ui, p: &Pane, dir: u8, id: Id, r: Rect) {
        self.pile.retain(|k| *k != p.key);
        self.pile.push(p.key.clone());
        self.drag = Some(Drag { key: p.key.clone(), spot: p.spot.clone(), id, dir, from: r.shift(-self.area.x, -self.area.y), at: ui.press_at, shapes: shapes(&p.tiles), moved: false });
    }
    fn dragging(&mut self, c: &mut Core, ui: &mut Ui) {
        let Some(mut d) = self.drag.take() else { return };
        if ui.active != d.id || !ui.inp.down && !ui.inp.release { if d.moved { self.save(c); } return; }   // a janela perdeu o foco no meio
        let (m, a) = (ui.mouse(), (self.area.w, self.area.h));
        let go = (m.0 - d.at.0, m.1 - d.at.1);
        if !d.moved && go.0.abs() + go.1.abs() >= if d.dir != 0 { 2.0 } else { 6.0 } { d.moved = true; if !self.free { self.set_free(c, true); } }
        if d.moved {
            let f = d.from;
            let r = if d.dir == 0 { rect(keep(f.x + go.0, 0.0, a.0 - f.w), keep(f.y + go.1, 0.0, a.1 - f.h), f.w, f.h) } else { stretch(f, d.dir, go, a, &d.shapes, !c.quiet && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0) };
            self.set_spot(&d.spot, r);
        }
        if ui.inp.release { if d.moved { self.save(c); } } else { self.drag = Some(d); }
    }

    // ---------------- cabeçalho ----------------
    fn header(&mut self, c: &mut Core, ui: &mut Ui, r: Rect, snap: &Snap, any: bool, acts: &mut Vec<Act>) {
        let t = ui.th;
        let (wide, room) = (r.w > 640.0, r.w > 460.0);
        let mut h = r.pad(16.0, 0.0, 10.0, 0.0);
        let mut slot = |w: f32, tall: f32| { let b = h.right(w); h.right(10.0); b.mid(w, tall) };
        // Da direita para a esquerda
        let (b, on) = (slot(36.0, 36.0), c.prefs.flag("membros", true));
        if on { ui.g.fill(b, 9.0, t.panel3); }
        if ui.icon_button(id("membros da sala"), b, "members", 20.0, if on { t.text } else { t.muted }, t.text, t.panel3, 9.0, "Membros do grupo").click { c.prefs.set("membros", !on); }
        if kit::mini(ui, id("sair da sala"), slot(36.0, 36.0), "door", 19.0, "Sair da sala").click { c.then(|sp, _| { sp.c.leave(None, false); sp.stage.changed(&mut sp.c); }); }
        let (text, o) = (if snap.mine.is_some() { "Parar transmissão" } else { "Transmitir" }, BtnOpt::default().px(13.5).ico("screen").off(!snap.entered));
        let w = ui.button_w(text, o, 12.0);
        if ui.button(id("transmitir na sala"), slot(w, 34.0), text, if snap.mine.is_some() { Btn::LiveOn } else { Btn::Live }, o).click { c.toggle_share(); }
        if any {
            let (text, tip) = if self.free { ("Arrumar sozinho", "Volta para o tamanho automático") } else { ("Tamanho livre", "Arraste as bordas para mudar o tamanho\ne arraste a imagem para mudar de lugar") };
            let o = BtnOpt::default().px(13.5).ico("layout");
            let b = slot(if wide { ui.button_w(text, o, 12.0) } else { 36.0 }, 34.0);
            let p = if wide { ui.button(id("arrumar"), b, text, if self.free { Btn::GhostOn } else { Btn::Ghost }, o) } else { if self.free { ui.g.fill(b, 9.0, t.panel3); } ui.icon_button(id("arrumar"), b, "layout", 17.0, if self.free { t.text } else { t.muted }, t.text, t.panel3, 9.0, text) };
            ui.tip(&p, &if wide { tip.to_string() } else { format!("{text}\n{tip}") }, Side::Below);
            if p.click { acts.push(Act::Free); }
        }
        if wide {
            let f = txt(13.0);
            let b = slot(ui.width(&snap.net, f).min(220.0) + 17.0, 20.0);
            ui.g.circle(b.x + 4.0, b.cy(), 4.0, if snap.net_ok { t.good } else { t.warn });
            ui.label(b.pad(16.0, 0.0, 0.0, 0.0), &snap.net, f, t.muted);
        }
        if room {
            let ((bars, tip), b) = (ping(snap), slot(26.0, 22.0));
            let color = match bars { 0 => t.faint, 1 => t.bad, 3 => t.warn, _ => t.good };
            let (k, o) = (0.875, b.mid(17.5, 14.0));
            for (i, tall) in [4.0, 7.0, 10.0, 13.0].into_iter().enumerate() { ui.g.fill(rect(o.x + (1.0 + 5.0 * i as f32) * k, o.y + (15.0 - tall) * k, 3.0 * k, tall * k), k, color.a(if i < bars { 1.0 } else { 0.28 })); }
            let p = ui.hit_as(id("ping"), b, "ping");
            ui.tip(&p, &tip, Side::Below);
        }
        // Nome da sala e do grupo
        ui.g.icon("screen", h.left(20.0).mid(20.0, 20.0), t.faint);
        h.left(10.0);
        let (name, group) = c.room.as_ref().map_or(Default::default(), |r| (r.name.clone(), c.group(&r.gid).map(|g| g.name.clone()).unwrap_or_default()));
        let w = ui.label(h, &name, head(18.0), t.text);
        h.left(w + 10.0);
        if wide && h.w > 60.0 { ui.label(h.shift(0.0, 1.0), &group, txt(13.0), t.muted); }
    }

    // ---------------- palco ----------------
    fn empty(&mut self, c: &mut Core, ui: &mut Ui, r: Rect, snap: &Snap) {
        let (t, mine) = (ui.th, snap.mine.is_some());
        let (title, text) = if mine { ("Você está transmitindo", "As reações de quem assiste aparecem aqui. Quando outra pessoa transmitir, ela aparece aqui também.") } else { ("Ninguém está transmitindo agora", "Comece você: escolha um monitor, os dois juntos, uma janela, a câmera ou só o áudio de um programa.") };
        let w = r.w - 48.0;
        let tall = ui.lines(text, txt(14.5), w).len() as f32 * 14.5 * 1.45;
        let mut b = r.mid(w, 56.0 + 14.0 + 27.0 + 4.0 + tall + if mine { 0.0 } else { 18.0 + 38.0 });
        ui.g.icon("screen_big", b.top(56.0).mid(56.0, 56.0), t.line2);
        b.top(14.0);
        ui.label_mid(b.top(27.0), title, head(21.0).lh(1.3), t.text);
        b.top(4.0);
        ui.para_mid(b.top(tall), text, txt(14.5), t.muted);
        b.top(18.0);
        if !mine { let bw = ui.button_w("Transmitir", BtnOpt::default(), 15.0); if ui.button(id("transmitir no palco"), b.top(38.0).mid(bw, 38.0), "Transmitir", Btn::Primary, BtnOpt::default().off(!snap.entered)).click { c.toggle_share(); } }
    }
    /// Quem está transmitindo e eu não estou vendo: escolho quando assistir. `big` = cartão grande (e se guarda lugar para "Entrar sem som": todos alinhados).
    fn card(&mut self, c: &mut Core, ui: &mut Ui, r: Rect, p: &Person, big: Option<bool>, acts: &mut Vec<Act>) {
        let r = crisp(ui, r);
        let t = ui.th;
        let mini = big.is_none() || r.w < 260.0 || r.h < 130.0;
        let name = kit::clean(&p.name);
        let body = ui.hit_as(id(("cartão", &p.pid)), r, &format!("cartão {name}"));
        let back = if mini { t.panel3 } else { t.panel2 };
        ui.g.fill(r, 10.0, back);
        ui.g.clip(rect(r.x, r.y, r.w, 13.0));   // risco vermelho acompanhando a curva de cima
        ui.g.fill(r, 10.0, t.live);
        ui.g.fill(r.pad(0.0, 3.0, 0.0, 0.0), 10.0, back);
        ui.g.unclip();
        let busy = self.asked.as_ref().is_some_and(|a| a.0 == p.pid);
        let what = if p.only { "só o áudio".to_string() } else { format!("{}{}", if p.cam { "câmera · ".into() } else if p.screens > 1 { format!("{} monitores · ", p.screens) } else { String::new() }, if p.audio { "com som" } else { "sem som" }) };
        let label = if busy { "Conectando…" } else if p.only { "Ouvir" } else { "Assistir" };
        let go;
        if mini {
            let meta = r.h >= 100.0;
            let mut b = r.mid(r.w - 16.0, 18.0 + if meta { 21.0 } else { 0.0 } + 34.0);
            let l = b.top(18.0);
            let w = ui.width(&name, head(15.0)).min(l.w);
            kit::name(c, ui, &p.uid, &name, head(15.0), l.cx() - w / 2.0, l.cy(), l.w, t.text);
            if meta { b.top(4.0); ui.label_mid(b.top(17.0), &what, txt(12.0), t.muted); }
            b.top(6.0);
            let w = ui.button_w(label, SM, 14.0).min(b.w);
            go = ui.button(id(("assistir", &p.pid)), b.top(28.0).mid(w, 28.0), label, Btn::Primary, SM.off(busy)).click;
        } else {
            let check = big == Some(true) && r.h >= 175.0;
            let art = r.h >= if check { 225.0 } else { 198.0 };
            let mut b = r.mid(r.w - 36.0, if art { 48.0 } else { 0.0 } + 26.0 + 8.0 + 20.0 + 16.0 + 38.0 + if check { 27.0 } else { 0.0 });
            if art {
                let (row, n) = (b.top(48.0), if p.cam || p.only { 1 } else { p.screens.clamp(1, 3) } as f32);
                for i in 0..n as usize { ui.g.icon(if p.cam { "cam" } else if p.only { "vol" } else { "screen" }, rect(row.cx() - (n * 44.0 - 4.0) / 2.0 + i as f32 * 44.0, row.y, 40.0, 40.0), t.faint); }
            }
            let l = b.top(26.0);
            let w = ui.width(&name, head(22.0)).min(l.w);
            kit::name(c, ui, &p.uid, &name, head(22.0), l.cx() - w / 2.0, l.cy(), l.w, t.text);
            b.top(8.0);
            let l = b.top(20.0);
            let pill = ui.width("AO VIVO", head(11.0).w(700).sp(0.03)) + 14.0;
            let x = l.cx() - (pill + 8.0 + ui.width(&what, txt(13.0))) / 2.0;
            kit::live(ui, x + pill, l.cy());
            ui.label(l.pad(x + pill + 8.0 - l.x, 0.0, 0.0, 0.0), &what, txt(13.0), t.muted);
            b.top(16.0);
            go = ui.button(id(("assistir", &p.pid)), b.top(38.0).mid(170.0, 38.0), label, Btn::Primary, BtnOpt::default().off(busy)).click;
            if check && p.audio && !p.only {
                b.top(8.0);
                let (l, on) = (b.top(19.0), c.prefs.flag("assistir.mudo", false));
                let w = 23.0 + ui.width("Entrar sem som", txt(13.0));
                let l = l.mid(w, 19.0);
                let q = ui.hit_as(id(("entrar sem som", &p.pid)), l, "Entrar sem som");
                ui.hand(&q);
                ui.tick(rect(l.x, l.cy() - 8.0, 16.0, 16.0), on);
                ui.label(l.pad(23.0, 0.0, 0.0, 0.0), "Entrar sem som", txt(13.0), if q.hover { t.text } else { t.muted });
                if q.click { c.prefs.set("assistir.mudo", !on); }
            }
        }
        if (go || body.double) && !busy { acts.push(Act::Watch(p.pid.clone(), false)); }
        if body.right && !busy {
            let act = |icon, text: &str, a: Act| Item::new(icon, text, move |sp: &mut Sp, ui: &mut Ui| sp.stage.run(&mut sp.c, ui, a));
            let mut items = vec![act(if p.only { "vol" } else { "screen" }, if p.only { "Ouvir" } else { "Assistir" }, Act::Watch(p.pid.clone(), false))];
            if p.audio && !p.only { items.push(act("mute", "Assistir sem som", Act::Watch(p.pid.clone(), true))); }
            c.toggle_menu(Menu { items, at: ui.mouse(), up: false, from: 0, w: 0.0 });
        }
    }

    // ---------------- um quadro ----------------
    fn pane(&mut self, c: &mut Core, ui: &mut Ui, r: Rect, p: &Pane, kind: Kind, acts: &mut Vec<Act>) {
        let r = crisp(ui, r);
        self.placed.push((p.key.clone(), r.shift(-self.area.x, -self.area.y)));
        let (mini, full) = (kind == Kind::Mini, kind == Kind::Full);
        let (t, k) = (ui.th, if full { 0.0 } else { 10.0 });
        let key = |s: &str| id(("quadro", p.key.as_str(), s));
        let held = self.drag.as_ref().is_some_and(|d| d.moved && d.key == p.key);
        if held { ui.g.shadow(r, k, 32.0, 12.0, 0.5); ui.g.halo(r, k, 2.0, t.text); }
        if !full { ui.g.fill(r, 0.0, t.well()); }   // por cima de outro vídeo, o canto redondo não mostra o de baixo
        ui.g.fill(r, k, BLACK);
        let body = ui.hit_as(key("imagem"), r, &format!("quadro {}{}", p.name, p.tail));
        if body.double { acts.push(Act::Full(p.key.clone())); }
        else if mini { ui.hand(&body); if body.click { acts.push(Act::Focus(p.key.clone())); } }
        else if kind == Kind::Free { if body.hover || body.down { ui.cursor = if held { Cursor::Grabbing } else { Cursor::Grab }; } if body.press { self.grab(ui, p, 0, body.id, r); } }
        let mut menu = body.right;
        // Imagem: um ou mais monitores
        let cs = cells(r, &p.tiles.iter().map(|s| shape(s)).collect::<Vec<_>>());
        let mut live = false;
        for (s, q) in p.tiles.iter().zip(&cs) {
            let q = crisp(ui, *q);
            live |= ui.g.video(s, q, if cs.len() > 1 { 0.0 } else { k });
            if !ui.g.dry { self.seen.insert(Arc::as_ptr(s) as usize); }
            if q.x > cs[0].x + 1.0 { ui.g.fill(rect(q.x - 1.0, q.y, 1.0, q.h), 0.0, WHITE.a(0.14)); }
            if q.y > cs[0].y + 1.0 { ui.g.fill(rect(q.x, q.y - 1.0, q.w, 1.0), 0.0, WHITE.a(0.14)); }
        }
        if cs.len() > 1 && !full { ui.g.clip(r); ui.g.halo(r, k, 5.0, t.well()); ui.g.unclip(); }   // cantos redondos por fora dos monitores
        let (vol, muted, hush, since) = self.looks.get(&p.pid).map_or((1.0, false, false, Instant::now()), |l| (l.vol, l.muted, l.hush, l.since));
        if !live { waiting(ui, r, mini, since); }
        if p.first || full { self.flying(ui, r, &p.pid, false); }

        // Botões por cima da imagem: somem com o mouse parado
        let own = parts(&p.key);
        let (over, hold) = (own.contains(&ui.hot), own[1..].iter().any(|i| *i == ui.active || *i == ui.focus));
        let on = {
            let now = Instant::now();
            let a = self.awake.entry(p.key.clone()).or_insert(Awake { until: now + REST, over: false, at: ui.inp.mouse });
            if over && (!a.over || a.at != ui.inp.mouse) || hold { a.until = now + REST; }
            if !over && a.over { a.until = a.until.min(now + Duration::from_millis(400)); }
            (a.over, a.at) = (over, ui.inp.mouse);
            let on = now < a.until;
            // Aceso: confere de meio em meio segundo se o mouse andou. Apagado: qualquer movimento acende.
            if !mini { if on { ui.after(if over { (a.until - now).min(Duration::from_millis(500)) } else { a.until - now }); } else if over { ui.follow.push(r); } }
            on || mini
        };
        if full && over && !on { ui.cursor = Cursor::Hidden; }
        let show = if mini { 1.0 } else { ui.ease(key("aparece"), if on { 1.0 } else { 0.0 }, 0.18) };
        let bar = if mini { rect(r.x + 5.0, r.b() - 35.0, r.w - 10.0, 30.0) } else { rect(r.x + 8.0, r.b() - 52.0, r.w - 16.0, 44.0) };
        ui.g.layer(bar.inset(-12.0), show);
        ui.g.fill(bar, if mini { 8.0 } else { 11.0 }, DARK.a(0.9));
        if !mini { menu |= ui.hit(key("barra"), bar).right; }
        let bw = if mini { 26.0 } else if r.w <= 330.0 { 28.0 } else { 34.0 };
        let mut b = if mini { bar.pad(9.0, 0.0, 2.0, 0.0) } else { bar.pad(14.0, 0.0, 5.0, 0.0) };
        let button = |ui: &mut Ui, b: &mut Rect, name: &str, icon: &str, tip: &str, color: Rgb| {
            let q = b.right(bw).mid(bw, if mini { 26.0 } else { 34.0 });
            b.right(2.0);
            let p = ui.icon_button(key(name), q, icon, if mini { 16.0 } else { 18.0 }, color, color, WHITE.a(0.16), 8.0, tip);
            ui.tip(&p, tip, Side::Above);
            p.click
        };
        if button(ui, &mut b, "fechar", "close", if p.split { "Fechar este monitor" } else { "Parar de assistir" }, WHITE) { acts.push(Act::Close(p.key.clone())); }
        if !mini {
            if button(ui, &mut b, "cheia", "fs", if full { "Sair da tela cheia (Esc)" } else { "Tela cheia (ou clique duas vezes)" }, WHITE) { acts.push(Act::Full(p.key.clone())); }
            let part = p.split.then(|| p.idx[0]);
            if button(ui, &mut b, "janela", "popout", "Abrir numa janela do Windows", WHITE) { acts.push(Act::Pop(p.pid.clone(), part)); }
            if r.w > 470.0 && button(ui, &mut b, "obs", "link", "Copiar o link desta imagem para o OBS (Fonte de navegador)", WHITE) { acts.push(Act::Link(p.pid.clone(), part)); }
            if p.many && button(ui, &mut b, "separar", if p.split { "join" } else { "split" }, if p.split { "Juntar monitores" } else { "Separar monitores" }, WHITE) { acts.push(if p.split { Act::Join(p.pid.clone()) } else { Act::Apart(p.pid.clone()) }); }
            if p.audio && live && r.w > 330.0 {
                b.right(2.0);
                if r.w > 470.0 {
                    let q = b.right(84.0);
                    b.right(4.0);
                    if let Some(v) = ui.slider(key("volume"), q.mid(84.0, 24.0), if muted { 0.0 } else { vol }, WHITE, "volume") { acts.push(Act::Sound(p.pid.clone(), v, v == 0.0)); }
                }
                if button(ui, &mut b, "som", if muted { "mute" } else { "vol" }, if muted { "Ativar som" } else { "Silenciar" }, if muted { t.live } else { WHITE }) { acts.push(Act::Mute(p.pid.clone())); }
            }
            if r.w > 620.0 {
                b.right(4.0);
                for e in EMOJIS.iter().rev() {
                    let q = b.right(30.0).mid(30.0, 32.0);
                    let h = ui.hit_as(key(e), q, e);
                    ui.hand(&h);
                    if h.hover { ui.g.fill(q, 8.0, WHITE.a(0.16)); }
                    ui.label_mid(q, e, txt(17.0).lh(1.0), WHITE);
                    ui.tip(&h, "Reagir", Side::Above);
                    if h.click { acts.push(Act::React(p.pid.clone(), e)); }
                }
            }
            if !p.audio && live && r.w > 330.0 { let f = txt(12.5); let w = ui.width("sem som", f) + 16.0; ui.label_mid(b.right(w), "sem som", f, hex(0xb9bec4)); }
            b.right(8.0);
        }
        let f = if mini { txt(12.5).w(600) } else { txt(14.5).w(600) };
        if show > 0.0 {   // apagado não anima nome com efeito
            let w = kit::name(c, ui, &p.uid, &p.name, f, b.x, b.cy(), b.w, WHITE);
            if !p.tail.is_empty() && b.w - w > 30.0 { ui.label(b.pad(w, 0.0, 0.0, 0.0), &p.tail, f, WHITE); }
        }
        ui.g.unlayer();

        // Entrou mudo: um aviso só, até a pessoa ligar o som
        if p.audio && live && p.first && hush && muted && !mini {
            let (f, text) = (txt(13.0).w(600), if r.w > 260.0 { "Sem som. Clique para ouvir" } else { "Ouvir" });
            let w = 26.0 + 24.0 + ui.width(text, f);
            let q = crisp(ui, rect(r.cx() - w / 2.0, r.y + 10.0, w, 33.0));
            let h = ui.hit_as(key("ouvir"), q, "Sem som. Clique para ouvir");
            ui.hand(&h);
            ui.g.fill(q, 16.5, if h.hover { hex(0xdfe2e5) } else { WHITE });
            ui.g.icon("mute", rect(q.x + 13.0, q.cy() - 8.0, 16.0, 16.0), t.live);
            ui.label(q.pad(37.0, 0.0, 0.0, 0.0), text, f, hex(0x0b0c0e));
            if h.click { acts.push(Act::Mute(p.pid.clone())); }
        }
        // Bordas e cantos de puxar (no automático, puxar já passa para o tamanho livre)
        if matches!(kind, Kind::Free | Kind::Big) {
            for d in EDGES {
                let (h, v) = (d & (E | W), d & (N | S));
                let q = match (h, v) {
                    (0, v) => rect(r.x + 14.0, if v == N { r.y } else { r.b() - 8.0 }, r.w - 28.0, 8.0),
                    (h, 0) => rect(if h == W { r.x } else { r.r() - 8.0 }, r.y + 14.0, 8.0, r.h - 28.0),
                    (h, v) => rect(if h == W { r.x } else { r.r() - 18.0 }, if v == N { r.y } else { r.b() - 18.0 }, 18.0, 18.0),
                };
                let g = ui.hit_as(id(("alça", p.key.as_str(), d)), q, &format!("alça {d} {}{}", p.name, p.tail));
                if g.hover || g.down { ui.cursor = match (h, v) { (0, _) => Cursor::NS, (_, 0) => Cursor::EW, _ if (h == W) == (v == N) => Cursor::NWSE, _ => Cursor::NESW }; }
                if g.press { self.grab(ui, p, d, g.id, r); }
            }
            let a = ui.ease(key("cantos"), if on && over || held { 0.9 } else { 0.0 }, 0.15);
            if a > 0.0 { for (x, y, dx, dy) in [(r.x + 6.0, r.y + 6.0, 7.0, 7.0), (r.r() - 6.0, r.y + 6.0, -7.0, 7.0), (r.x + 6.0, r.b() - 6.0, 7.0, -7.0), (r.r() - 6.0, r.b() - 6.0, -7.0, -7.0)] { ui.g.line(x, y, x + dx, y, 2.0, WHITE.a(a)); ui.g.line(x, y, x, y + dy, 2.0, WHITE.a(a)); } }
        }
        if mini && body.hover { ui.g.ring(r, k, 2.0, t.text); } else if !full && !held { ui.g.ring(r, k, 1.0, t.line); }
        if menu { acts.push(Act::Menu(p.key.clone())); }
    }
    /// Botão direito: as mesmas opções da barra (que some em quadro pequeno).
    fn menu(&mut self, c: &mut Core, ui: &mut Ui, key: &str) {
        let Some(p) = self.find(c, key) else { return };
        let act = |icon, text: &str, a: Act| Item::new(icon, text, move |sp: &mut Sp, ui: &mut Ui| sp.stage.run(&mut sp.c, ui, a));
        let live = p.tiles.iter().any(|s| s.get().is_some());
        let mut v = vec![];
        if p.audio && live { let m = self.looks.get(&p.pid).is_some_and(|l| l.muted); v.push(act(if m { "vol" } else { "mute" }, if m { "Ativar som" } else { "Silenciar" }, Act::Mute(p.pid.clone()))); }
        v.push(act("smile", "Reagir", Act::Moods(p.pid.clone())));
        v.push(Item::line());
        v.push(act("fs", if self.full.is_empty() { "Tela cheia" } else { "Sair da tela cheia" }, Act::Full(p.key.clone())));
        if p.many { v.push(if p.split { act("join", "Juntar monitores", Act::Join(p.pid.clone())) } else { act("split", "Separar monitores", Act::Split(p.pid.clone())) }); }
        let part = p.split.then(|| p.idx[0]);
        v.push(act("popout", "Abrir numa janela do Windows", Act::Pop(p.pid.clone(), part)));
        v.push(act("link", "Copiar link para o OBS", Act::Link(p.pid.clone(), part)));
        if self.full.is_empty() { v.push(act("layout", if self.free { "Arrumar sozinho" } else { "Tamanho livre" }, Act::Free)); }
        v.push(Item::line());
        v.push(act("close", if p.split { "Fechar este monitor" } else { "Parar de assistir" }, Act::Close(p.key.clone())).danger());
        c.toggle_menu(Menu { items: v, at: ui.mouse(), up: false, from: 0, w: 0.0 });
    }
    /// "Reagir" do menu: os cinco emojis perto do mouse.
    fn mood_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some((pid, at)) = self.moods.clone() else { return };
        let w = EMOJIS.len() as f32 * 42.0 + 10.0;
        let r = crisp(ui, rect(keep(at.0 - w / 2.0, 8.0, ui.win.w - w - 8.0), keep(at.1 - 62.0, 8.0, ui.win.h - 60.0), w, 52.0));
        if ui.inp.press && !r.has(ui.mouse()) { self.moods = None; return; }
        ui.hit(id("reagir"), r);
        kit::float(ui, r, 14.0, ui.th.line2);
        for (i, e) in EMOJIS.iter().enumerate() {
            let q = rect(r.x + 6.0 + i as f32 * 42.0, r.y + 6.0, 40.0, 40.0);
            let h = ui.hit_as(id(("reagir", i)), q, &format!("reagir {e}"));
            ui.hand(&h);
            if h.hover { ui.g.fill(q, 10.0, ui.th.text.a(0.10)); }
            ui.label_mid(q, e, txt(23.0).lh(1.0), WHITE);
            if h.click { acts.push(Act::React(pid.clone(), e)); self.moods = None; }
        }
    }
    /// Reações subindo. As da minha transmissão sobem no canto direito do palco; as dos outros, por cima da imagem deles.
    fn flying(&mut self, ui: &mut Ui, area: Rect, target: &str, mine: bool) {
        if !self.fly.iter().any(|f| f.target == target) { return; }
        ui.g.clip(area);
        let out = |v: f32| { let v = v.clamp(0.0, 1.0); 1.0 - (1.0 - v) * (1.0 - v) };
        let low = if area.h < 200.0 { 38.0 } else { 70.0 };
        let rise = keep(area.h - low - 60.0, 16.0, 220.0);   // em quadro pequeno, sobe menos
        for f in self.fly.iter().filter(|f| f.target == target) {
            let k = f.born.elapsed().as_secs_f32() / FLY;
            let (dy, scale, alpha) = if k < 0.12 { let e = out(k / 0.12); (24.0 * (1.0 - e), 0.6 + 0.4 * e, e) } else { (-rise * out((k - 0.12) / 0.88), 1.0, if k < 0.7 { 1.0 } else { 1.0 - out((k - 0.7) / 0.3) }) };
            let f11 = txt(11.0).w(700);
            let w = ui.width(&f.who, f11) + 14.0;
            let x = area.x + area.w * if mine { 0.62 + 0.28 * f.x } else { 0.08 + 0.72 * f.x };
            let (cx, b) = (x + w.max(46.0) / 2.0, area.b() - low + dy);
            let size = (18.0 * scale).round() * 2.0;
            ui.g.layer(rect(cx - 60.0, b - 90.0, 120.0, 100.0).pad((60.0 - w / 2.0).min(0.0), 0.0, (60.0 - w / 2.0).min(0.0), 0.0), alpha);
            ui.label_mid(rect(cx - 40.0, b - 40.0 - size / 2.0, 80.0, size), &f.emoji, txt(size).lh(1.0), WHITE);
            let q = rect(cx - w / 2.0, b - 18.0, w, 18.0);
            ui.g.fill(q, 5.0, BLACK.a(0.72));
            ui.label_mid(q, &f.who, f11, WHITE);
            ui.g.unlayer();
        }
        ui.g.unclip();
        ui.moving = true;
    }
}
/// Todos os pedaços clicáveis de um quadro, a começar pela imagem.
fn parts(key: &str) -> Vec<Id> { ["imagem", "barra", "fechar", "cheia", "janela", "obs", "separar", "volume", "som", "ouvir"].iter().chain(&EMOJIS).map(|s| id(("quadro", key, *s))).chain(EDGES.iter().map(|d| id(("alça", key, *d)))).collect() }
/// Ainda não chegou imagem.
fn waiting(ui: &mut Ui, r: Rect, mini: bool, since: Instant) {
    let gone = since.elapsed();
    let text = if gone < Duration::from_secs(20) { "Conectando à transmissão…" } else { "Ainda conectando… Se não abrir, a rede de um de vocês pode estar bloqueando a conexão direta." };
    let f = txt(14.0);
    let n = if mini { 0 } else { ui.lines(text, f, r.w - 40.0).len() };
    let tall = 26.0 + if n > 0 { 12.0 + n as f32 * 20.3 } else { 0.0 };
    let b = r.mid(r.w - 40.0, tall);
    let y = if mini { r.y + (r.h - 35.0) / 2.0 } else { b.y + 13.0 };
    let turn = ui.secs() % 0.9 / 0.9;
    ui.g.ring(rect(r.cx() - 13.0, y - 13.0, 26.0, 26.0), 13.0, 3.0, WHITE.a(0.2));
    ui.g.arc(r.cx(), y, 11.5, turn, 0.25, 3.0, WHITE);
    if n > 0 { ui.para_mid(rect(b.x, b.y + 38.0, b.w, tall), text, f, SOFT); }
    ui.moving = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Rect = rect(100.0, 50.0, 1000.0, 600.0);
    fn inside(r: &Rect) -> bool { r.x >= A.x - 0.6 && r.y >= A.y - 0.6 && r.r() <= A.r() + 0.6 && r.b() <= A.b() + 0.6 }
    fn apart(l: &[Rect]) -> bool { l.iter().enumerate().all(|(i, a)| l[i + 1..].iter().all(|b| a.and(*b).empty() || a.and(*b).w < 0.1 || a.and(*b).h < 0.1)) }

    #[test]
    fn grande_e_miniaturas_cabem_sem_encostar() {
        for (big, small) in [(vec![WIDE], vec![]), (vec![WIDE], vec![CARD]), (vec![WIDE, WIDE], vec![WIDE; 3]), (vec![3.55], vec![0.5625, WIDE, CARD]), (vec![0.5625], vec![CARD; 12]), (vec![WIDE], vec![CARD; 30])] {
            let (b, m) = spotlight(A, &big, &small);
            let all: Vec<Rect> = b.iter().chain(&m).copied().collect();
            assert_eq!(all.len(), big.len() + small.len());
            assert!(all.iter().all(inside), "{big:?} {small:?} {all:?}");
            assert!(apart(&all), "{all:?}");
            for (r, s) in b.iter().zip(&big) { assert!((r.w / r.h / s - 1.0).abs() < 0.01); }
        }
        let (b, m) = spotlight(A, &[WIDE], &[CARD]);
        assert!((m[0].h - MINI).abs() < 0.1 && (m[0].w - 206.0).abs() < 0.1 && b[0].h > 400.0);
    }
    #[test]
    fn cartoes_cabem_e_seguem_as_colunas() {
        for n in 1..=9 { let d = deck(A, n); assert!(d.iter().all(inside) && apart(&d), "{n}: {d:?}"); }
        assert_eq!(deck(A, 1)[0].w, 720.0);
        let two = deck(A, 2);
        assert!(two[0].y == two[1].y && (two[0].w - 495.0).abs() < 0.1);
        let low = deck(rect(0.0, 0.0, 478.0, 486.0), 4);
        assert!(low[0].w > 200.0 && low[1].y == low[0].y);
    }
    #[test]
    fn monitores_lado_a_lado_ou_empilhados() {
        let wide = cells(rect(0.0, 0.0, 1600.0, 450.0), &[WIDE, WIDE]);
        assert!(wide[1].x == wide[0].r() && wide[0].y == wide[1].y && (wide[0].w - 800.0).abs() < 0.1);
        let tall = cells(rect(0.0, 0.0, 800.0, 900.0), &[WIDE, WIDE]);
        assert!(tall[1].y == tall[0].b() && (tall[0].w - 800.0).abs() < 0.1);
        assert_eq!(cells(A, &[WIDE]), vec![A]);
        assert!(cells(A, &[]).is_empty());
    }
    #[test]
    fn puxar_respeita_minimo_limite_e_formato() {
        let (f, a) = (rect(100.0, 100.0, 640.0, 360.0), (1000.0, 600.0));
        let r = stretch(f, E, (-600.0, 0.0), a, &[WIDE], false);
        assert_eq!((r.w, r.h), (200.0, 360.0));
        let r = stretch(f, S | E, (900.0, 900.0), a, &[5.0], false);
        assert_eq!((r.r(), r.b()), (1000.0, 600.0));
        let r = stretch(f, S | E, (160.0, 85.0), a, &[WIDE], false);   // quase no formato: encosta
        assert!((r.w / r.h - WIDE).abs() < 0.001 && (r.x, r.y) == (100.0, 100.0));
        let r = stretch(f, N | W, (-50.0, 60.0), a, &[WIDE], true);
        assert!((r.w / r.h - WIDE).abs() < 0.001 && (r.r(), r.b()) == (740.0, 460.0));
        let r = stretch(f, S, (0.0, 100.0), a, &[WIDE], true);
        assert!((r.w / r.h - WIDE).abs() < 0.001 && r.h == 460.0);
    }
    #[test]
    fn separar_divide_o_palco() {
        let h = halves((1000.0, 600.0), rect(0.0, 100.0, 1000.0, 281.0), &[WIDE, WIDE]);
        assert!((h[0].w - 494.0).abs() < 0.1 && (h[1].x - 506.0).abs() < 0.1 && (h[0].cy() - 240.5).abs() < 0.5);
        for n in 1..=6 { for r in halves((1000.0, 600.0), rect(0.0, 0.0, 1000.0, 600.0), &vec![0.5625; n]) { assert!(r.x >= -0.1 && r.y >= -0.1 && r.r() <= 1000.1 && r.b() <= 600.1, "{n} {r:?}"); } }
    }
    #[test]
    fn dica_do_ping() {
        let p = |pid: &str, name: &str, ping| Person { pid: pid.into(), name: name.into(), ping, ..Default::default() };
        let s = |people| Snap { me: "eu".into(), people, ..Default::default() };
        assert_eq!(ping(&s(vec![p("eu", "Ana", None)])).0, 0);
        assert_eq!(ping(&s(vec![p("eu", "Ana", None), p("b", "Bia", None)])).1, "Medindo ping…");
        assert_eq!(ping(&s(vec![p("b", "Bia", Some(80))])), (4, "Ping: 80 ms".into()));
        assert_eq!(ping(&s(vec![p("b", "Bia", Some(20)), p("c", "Caio", Some(150))])), (3, "Ping\nBia: 20 ms\nCaio: 150 ms".into()));
        assert_eq!(ping(&s(vec![p("b", "Bia", Some(151))])).0, 1);
    }
}
