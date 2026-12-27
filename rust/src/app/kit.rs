//! Desenhos que se repetem em várias telas: foto, nome com efeito, bolinha de status, etiquetas e molduras.
use super::*;
use crate::{data::cut, picture};

/// Nome como aparece na tela: sem quebras, no máximo 24 letras.
pub fn clean(s: &str) -> String { let t = cut(&s.split_whitespace().collect::<Vec<_>>().join(" "), 24); if t.is_empty() { "Anônimo".into() } else { t } }
pub fn initial(name: &str) -> String { name.trim().chars().next().map_or("?".into(), |c| c.to_uppercase().collect()) }
/// Duas letras para o grupo sem foto.
pub fn initials(name: &str) -> String {
    let w: Vec<&str> = name.split_whitespace().collect();
    let s: String = match w[..] { [] => return "?".into(), [one] => one.chars().take(2).collect(), [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect() };
    s.to_uppercase()
}
/// Cinza de quem não tem foto (o mesmo da versão em Electron).
pub fn gray(s: &str) -> Rgb { let h = s.chars().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c.encode_utf16(&mut [0; 2])[0] as u32)); let v = 0.22 + (h % 21) as f32 / 100.0; Rgb(v, v, v, 1.0) }

pub fn photo(ui: &mut Ui, p: &Pic, r: Rect, radius: f32) -> bool {
    if p.key == 0 { return false; }
    if ui.g.dry { return true; }
    let img = ui.g.img(p.key).or_else(|| {
        if ui.mem::<HashSet<u64>>(id("fotos ruins")).contains(&p.key) { return None; }
        let i = picture::from_url(&p.url, 320).and_then(|x| ui.g.load(p.key, &x));
        if i.is_none() { ui.mem::<HashSet<u64>>(id("fotos ruins")).insert(p.key); }
        i
    });
    if let Some(i) = &img { ui.g.image(i, r, radius, Fit::Cover, 0); }
    img.is_some()
}
pub fn avatar(c: &mut Core, ui: &mut Ui, uid: &str, name: &str, r: Rect) {
    let w = c.who(uid);
    if photo(ui, &w.photo, r, r.w / 2.0) { return; }
    ui.g.fill(r, r.w / 2.0, gray(if uid.is_empty() { name } else { uid }));
    ui.label_mid(r, &initial(name), txt((r.w * 0.41).round()).w(700), WHITE);
}
/// Foto com a bolinha de status no canto. `back` = cor de trás, para o anel em volta da bolinha.
pub fn avatar_dot(c: &mut Core, ui: &mut Ui, uid: &str, name: &str, r: Rect, s: Option<St>, back: Rgb) {
    avatar(c, ui, uid, name, r);
    if let Some(s) = s { dot(ui, s, r.r() - 5.0, r.b() - 5.0, 8.0, 3.0, back); }
}
/// Bolinha de status: verde, lua amarela, vermelho com traço ou cinza (vazada = invisível).
pub fn dot(ui: &Ui, s: St, x: f32, y: f32, size: f32, edge: f32, back: Rgb) {
    let (t, k) = (ui.th, size / 2.0);
    if edge > 0.0 { ui.g.circle(x, y, k + edge, back); }
    ui.g.circle(x, y, k, match s { St::Online => t.good, St::Idle => t.warn, St::Dnd => t.bad, _ => t.faint });
    match s { St::Idle => ui.g.circle(x - size * 0.3, y - size * 0.3, size * 0.43, back), St::Dnd => ui.g.fill(rect(x - size * 0.29, y - size * 0.12, size * 0.58, size * 0.24), 0.0, back), St::Invisible => ui.g.circle(x, y, size * 0.24, back), _ => {} }
}
/// Nome de alguém, com o efeito que a pessoa escolheu. Devolve a largura.
pub fn name(c: &mut Core, ui: &mut Ui, uid: &str, text: &str, f: Font, x: f32, cy: f32, max: f32, color: Rgb) -> f32 { let fx = c.who(uid).fx; effect(ui, &fx, text, f, x, cy, max, color) }
pub fn effect(ui: &mut Ui, fx: &str, text: &str, f: Font, x: f32, cy: f32, max: f32, color: Rgb) -> f32 {
    let t = ui.g.text(text, f, max, Wrap::One);
    let y = cy - t.h / 2.0;
    if ui.g.dry { return t.w; }
    if fx.is_empty() || !crate::data::FX.contains(&fx) { ui.g.put(&t, x, y, color); return t.w; }
    // Anda devagar (12 quadros por segundo) e só com a janela em uso: enfeite não pode pesar.
    let s = if ui.focused { ui.after(Duration::from_millis(80)); ui.secs() } else { 0.5 };
    // Vai e volta de 0 a 1, com as pontas suaves.
    let wave = |per: f32| { let p = s / per % 2.0; let p = if p > 1.0 { 2.0 - p } else { p }; p * p * (3.0 - 2.0 * p) };
    match fx {
        "fire" => {
            let p = wave(1.2) * 4.0;
            let (i, k) = ((p as usize).min(3), p - (p as usize).min(3) as f32);
            let at = |v: [f32; 5]| v[i] + (v[i + 1] - v[i]) * k;
            ui.g.glow(&t, x + at([0.0, 1.0, -1.0, 0.0, 1.0]), y + at([-5.0, -6.0, -7.0, -6.0, -8.0]), 12.0, hex(0xd81b00));
            ui.g.glow(&t, x + at([0.0, -1.0, 1.0, 0.0, -1.0]), y + at([-3.0, -4.0, -3.0, -5.0, -4.0]), 8.0, hex(0xff5e00));
            ui.g.glow(&t, x + at([0.0, 1.0, -1.0, 1.0, 0.0]), y + at([-1.0, -2.0, -1.0, -2.0, -1.0]), 4.5, hex(0xffa000));
            ui.g.glow(&t, x, y, 2.0, WHITE.a(0.27));
            ui.g.put(&t, x, y, hex(0xffc46b));
        }
        "bolt" => {
            let p = s % 2.6 / 2.6;
            if (0.08..0.125).contains(&p) || (0.46..0.495).contains(&p) {
                ui.g.glow(&t, x, y, 26.0, hex(0xffcc00));
                ui.g.glow(&t, x, y, 13.0, hex(0xffe600));
                ui.g.glow(&t, x, y, 4.0, WHITE);
                ui.g.put(&t, x + if p < 0.1 { 1.0 } else { 0.0 }, y, WHITE);
            } else { ui.g.glow(&t, x, y, 8.0, hex(0xffbf00).a(0.5)); ui.g.glow(&t, x, y, 3.0, hex(0xffe600)); ui.g.put(&t, x, y, hex(0xfff3a0)); }
        }
        "neon" => {
            let k = 1.0 - wave(1.8);
            ui.g.glow(&t, x, y, 18.0, hex(0xa21caf).a(0.35 + 0.65 * k));
            ui.g.glow(&t, x, y, 10.0, hex(0xc026d3).a(0.55 + 0.45 * k));
            ui.g.glow(&t, x, y, 5.0, hex(0xff3df2).a(0.6 + 0.4 * k));
            ui.g.glow(&t, x, y, 1.5, WHITE.a(0.5 + 0.5 * k));
            ui.g.put(&t, x, y, hex(0xffd6fb));
        }
        "water" => { ui.g.glow(&t, x, y, 4.0, hex(0x38bdf8).a(0.4)); ui.g.put_flow(&t, x, y, &[(0.0, hex(0x38bdf8)), (0.25, hex(0xa5f3fc)), (0.5, hex(0x2563eb)), (0.75, hex(0x22d3ee)), (1.0, hex(0x38bdf8))], t.w.max(40.0) * 3.0, s % 3.6 / 3.6); }
        "ice" => { ui.g.glow(&t, x, y, 3.0, hex(0x7dd3fc).a(0.53)); let p = s % 2.8 / 2.8; ui.g.put_flow(&t, x, y, &[(0.0, hex(0x7dd3fc)), (0.34, hex(0xbae6fd)), (0.48, WHITE), (0.62, hex(0xbae6fd)), (1.0, hex(0x7dd3fc))], t.w.max(40.0) * 2.5, p * p * (3.0 - 2.0 * p)); }
        _ => ui.g.put_flow(&t, x, y, &[(0.0, hex(0xff4d4d)), (0.14, hex(0xffb84d)), (0.28, hex(0xf9f871)), (0.43, hex(0x4dff88)), (0.57, hex(0x4dc3ff)), (0.71, hex(0xa64dff)), (0.86, hex(0xff4dd2)), (1.0, hex(0xff4d4d))], t.w.max(40.0) * 3.0, s % 4.0 / 4.0),
    }
    t.w
}
/// "AO VIVO" encostado à direita de `x`. Devolve a largura.
pub fn live(ui: &mut Ui, x: f32, cy: f32) -> f32 {
    let f = head(11.0).w(700).sp(0.03);
    let w = ui.width("AO VIVO", f) + 14.0;
    let r = rect(x - w, cy - 9.8, w, 19.6);
    ui.g.fill(r, 5.0, ui.th.live);
    ui.label_mid(r, "AO VIVO", f, WHITE);
    w
}
/// Bolinha vermelha com número (até 9). `x`, `y` = canto de cima à direita.
pub fn badge(ui: &mut Ui, x: f32, y: f32, n: usize) {
    let s = if n > 9 { "9+".to_string() } else { n.to_string() };
    let f = txt(11.0).w(700);
    let w = (ui.width(&s, f) + 10.0).max(18.0);
    let r = rect(x - w, y, w, 18.0);
    ui.g.fill(r, 9.0, ui.th.bad);
    ui.label_mid(r, &s, f, WHITE);
}
pub fn logo(ui: &mut Ui, r: Rect) {
    if ui.g.dry { return; }
    let key = id("logo do app");
    let img = ui.g.img(key).or_else(|| picture::decode(include_bytes!("../../../assets/icon.png"), 160).and_then(|p| ui.g.load(key, &p)));
    if let Some(i) = img { ui.g.image(&i, r, 0.0, Fit::Contain, 0); }
}
/// "ScreenPLAY" escrito; devolve a largura.
pub fn brand(ui: &mut Ui, x: f32, cy: f32, size: f32, soft: Rgb, strong: Rgb) -> f32 {
    let a = ui.label(rect(x, cy - size, 400.0, size * 2.0), "Screen", head(size).w(400), soft);
    a + ui.label(rect(x + a, cy - size, 400.0, size * 2.0), "PLAY", head(size).w(700), strong)
}
/// Sombra e contorno do que flutua (menus, cartões, avisos).
pub fn float(ui: &Ui, r: Rect, radius: f32, edge: Rgb) { ui.g.shadow(r, radius, 30.0, 11.0, 0.45); ui.g.fill(r, radius, ui.th.panel3); ui.g.halo(r, radius, 1.0, edge); }
/// Lista de escolher uma opção: parece um campo e abre um menu (quem usa abre, com `from: key`).
pub fn select(ui: &mut Ui, key: Id, r: Rect, text: &str, open: bool, label: &str) -> Resp {
    let t = ui.th;
    let p = ui.hit_as(key, r, label);
    ui.hand(&p);
    ui.g.fill(r, 9.0, t.bg);
    ui.g.ring(r, 9.0, 1.0, if open { t.text } else if p.hover { t.faint } else { t.line2 });
    ui.label(r.pad(12.0, 0.0, 34.0, 0.0), text, txt(14.5), t.text);
    chevron(ui, r.r() - 18.0, r.cy(), open, t.muted);
    p
}
pub fn chevron(ui: &Ui, x: f32, y: f32, up: bool, c: Rgb) { let k = if up { -2.2 } else { 2.2 }; ui.g.line(x - 4.5, y - k, x, y + k, 1.6, c); ui.g.line(x, y + k, x + 4.5, y - k, 1.6, c); }
/// Escurece o app e abre uma folha no meio. Devolve onde desenhar e se clicaram fora.
pub fn modal(ui: &mut Ui, key: Id, w: f32, h: f32) -> (Rect, bool) {
    let win = ui.win;
    let out = ui.block(key, win).press;
    ui.g.fill(win, 0.0, BLACK.a(0.68));
    let room = win.pad(24.0, 52.0, 24.0, 24.0);
    let r = room.mid(w.min(room.w), h.min(room.h));
    let r = rect(ui.g.snap(r.x), ui.g.snap(r.y), r.w, r.h);
    ui.hit(id((key, "folha")), r);
    ui.g.shadow(r, 18.0, 40.0, 14.0, 0.5);
    ui.g.fill(r, 18.0, ui.th.panel);
    ui.g.halo(r, 18.0, 1.0, ui.th.line2);
    (r, out)
}
/// Minimizar, maximizar e fechar, no canto de cima.
pub fn win_buttons(ui: &mut Ui, h: f32) {
    let t = ui.th;
    let mut r = rect(ui.win.w - 138.0, 0.0, 138.0, h);
    let max = if ui.maximized { "win_restore" } else { "win_max" };
    for (i, (icon, tip)) in [("win_min", "Minimizar"), (max, "Maximizar"), ("win_close", "Fechar")].into_iter().enumerate() {
        let b = r.left(46.0);
        let p = ui.hit_as(id(("janela", i)), b, tip);
        if i == 1 { ui.max_btn = b; }
        let on = p.hover || p.down;
        if on { ui.g.fill(b, 0.0, if i == 2 { hex(0xe81123) } else { t.hover() }); }
        ui.g.icon(icon, b.mid(24.0, 24.0), if on && i == 2 { WHITE } else { t.text });
        if p.click { ui.cmds.push(match i { 0 => Cmd::Minimize, 1 => Cmd::Maximize, _ => Cmd::Close }); }
    }
}
/// Quadradinho com ícone (24 px nas listas, 36 px nos cabeçalhos).
pub fn mini(ui: &mut Ui, key: Id, r: Rect, icon: &str, size: f32, tip: &str) -> Resp { let t = ui.th; ui.icon_button(key, r, icon, size, t.muted, t.text, t.panel3, if r.w > 30.0 { 9.0 } else { 7.0 }, tip) }
/// Nome do campo em cima e o campo embaixo (66 px ao todo).
pub fn field(ui: &mut Ui, key: Id, r: &mut Rect, label: &str, extra: &str, s: &mut String, o: &EditOpt) -> EditResp {
    let l = r.top(19.0);
    let t = ui.th;
    let w = ui.label(l, label, txt(13.0), t.muted);
    if !extra.is_empty() { ui.label(l.pad(w + 4.0, 0.0, 0.0, 0.0), extra, txt(12.0), t.faint); }
    r.top(5.0);
    ui.field(key, r.top(40.0), s, o)
}
/// "há pouco", "14:32", "ontem"… ficam com quem usa; aqui só a hora do PC.
pub fn local(ms: i64) -> windows::Win32::Foundation::SYSTEMTIME {
    use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    let t = ((ms + 11_644_473_600_000).max(0) as u64) * 10_000;
    let (mut a, mut b) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { let _ = FileTimeToSystemTime(&FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }, &mut a); let _ = SystemTimeToTzSpecificLocalTime(None, &a, &mut b); }
    b
}
/// "1,2 MB", "340 KB"
pub fn size(n: u64) -> String {
    let f = n as f64;
    let s = if n >= 1 << 30 { format!("{:.2} GB", f / 1073741824.0) } else if n >= 1 << 20 { format!("{:.1} MB", f / 1048576.0) } else if n >= 1024 { format!("{:.0} KB", f / 1024.0) } else { format!("{n} bytes") };
    s.replace('.', ",")
}
