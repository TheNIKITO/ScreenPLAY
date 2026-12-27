//! Os desenhos da versão em Electron (SVG 24×24), prontos para virar traço na tela.
use std::{f32::consts::{PI, TAU}, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg { Move(f32, f32), Line(f32, f32), /** dois controles e o fim */ Curve([f32; 6]), Close }
/// `fill`: pinta por dentro; senão é traço arredondado de `width` (em pontos do desenho 24×24).
#[derive(Clone, Debug)]
pub struct Shape { pub segs: Vec<Seg>, pub fill: bool, pub width: f32 }
pub struct Icon { pub name: &'static str, pub shapes: Vec<Shape> }

/// (nome, espessura do traço, desenho). Espessura 0 = pintado por dentro.
const ALL: &[(&str, f32, &str)] = &[
    // ---- os de `ICON` em renderer.js, com o mesmo nome
    ("smile", 2.0, r#"<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/>"#),
    ("vol", 2.0, r#"<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M19 5a10 10 0 0 1 0 14"/>"#),
    ("mute", 2.0, r#"<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="m22 9-6 6M16 9l6 6"/>"#),
    ("fs", 2.0, r#"<path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/>"#),
    ("split", 2.0, r#"<rect x="2" y="5" width="8.5" height="14" rx="1.5"/><rect x="13.5" y="5" width="8.5" height="14" rx="1.5"/>"#),
    ("join", 2.0, r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="m7 9 3 3-3 3M17 9l-3 3 3 3"/>"#),
    ("close", 2.0, r#"<path d="M18 6 6 18M6 6l12 12"/>"#),
    ("screen", 2.0, r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#),
    ("cam", 2.0, r#"<path d="m16 13 5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 11"/><rect x="2" y="6" width="14" height="12" rx="2"/>"#),
    ("link", 2.0, r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>"#),
    ("popout", 2.0, r#"<path d="M15 3h6v6M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#),
    ("file", 2.0, r#"<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/>"#),
    ("download", 2.0, r#"<path d="M12 3v12M7 10l5 5 5-5M5 21h14"/>"#),
    ("folder", 2.0, r#"<path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#),
    ("hash", 2.0, r#"<path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18"/>"#),
    ("plus", 2.0, r#"<path d="M12 5v14M5 12h14"/>"#),
    ("more", 2.0, r#"<circle cx="5" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="19" cy="12" r="1.2"/>"#),
    ("trash", 2.0, r#"<path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6"/>"#),
    ("pencil", 2.0, r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#),
    ("invite", 2.0, r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M19 8v6M22 11h-6"/>"#),
    ("reload", 2.0, r#"<path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/>"#),
    ("door", 2.0, r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="m16 17 5-5-5-5"/><path d="M21 12H9"/>"#),
    ("crown", 2.0, r#"<path d="M3 7l4.5 5L12 5l4.5 7L21 7l-2 11H5L3 7z"/>"#),
    ("cog", 2.0, r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"#),
    // ---- os que estão soltos em index.html
    ("enter", 2.0, r#"<path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><path d="m10 17 5-5-5-5"/><path d="M15 12H3"/>"#),
    ("chevron", 2.0, r#"<path d="m6 9 6 6 6-6"/>"#),
    ("gear", 2.0, r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#),
    ("shield", 2.0, r#"<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>"#),
    ("members", 2.0, r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75"/>"#),
    ("attach", 2.0, r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v8M8 12h8"/>"#),
    ("layout", 2.0, r#"<path d="M15 3h6v6M21 3l-7 7M9 21H3v-6M3 21l7-7"/>"#),
    ("person", 2.0, r#"<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>"#),
    ("sliders", 2.0, r#"<path d="M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4"/>"#),
    ("palette", 2.0, r#"<circle cx="13.5" cy="6.5" r="1.2"/><circle cx="17.5" cy="10.5" r="1.2"/><circle cx="8.5" cy="7.5" r="1.2"/><circle cx="6.5" cy="12.5" r="1.2"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.93 0 1.65-.75 1.65-1.69 0-.44-.18-.84-.44-1.13-.29-.29-.44-.65-.44-1.13a1.64 1.64 0 0 1 1.67-1.67h2c3.05 0 5.55-2.5 5.55-5.55C21.97 6.01 17.46 2 12 2z"/>"#),
    ("info", 2.0, r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>"#),
    ("send", 2.0, r#"<path d="m22 2-7 20-4-9-9-4z"/><path d="M22 2 11 13"/>"#),
    // Os grandes das telas vazias têm traço mais fino; o da barra de atualização, mais grosso.
    ("hash_big", 1.5, r#"<path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18"/>"#),
    ("screen_big", 1.5, r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#),
    ("download_bold", 2.2, r#"<path d="M12 3v12M7 10l5 5 5-5M5 21h14"/>"#),
    // Barrinhas do ping, da menor para a maior. No original são 20×16; aqui, 24×19,2 no meio do 24×24.
    ("ping", 0.0, r#"<rect x="1.2" y="15.6" width="3.6" height="4.8" rx="1.2"/><rect x="7.2" y="12" width="3.6" height="8.4" rx="1.2"/><rect x="13.2" y="8.4" width="3.6" height="12" rx="1.2"/><rect x="19.2" y="4.8" width="3.6" height="15.6" rx="1.2"/>"#),
    // ---- só da versão em Rust: botões da janela (que no Electron são do Windows) e o "certo" dos menus
    ("win_min", 1.0, r#"<path d="M7 12.5h10"/>"#),
    ("win_max", 1.0, r#"<rect x="7.5" y="7.5" width="9" height="9" rx="1.2"/>"#),
    ("win_restore", 1.0, r#"<rect x="7.5" y="9.5" width="7" height="7" rx="1.2"/><path d="M9.5 7.5h5.6a1.4 1.4 0 0 1 1.4 1.4v5.6"/>"#),
    ("win_close", 1.0, r#"<path d="M7.5 7.5l9 9M16.5 7.5l-9 9"/>"#),
    ("check", 2.0, r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#),
];

/// Todos, já abertos (na primeira vez que alguém pede).
pub fn all() -> &'static [Icon] {
    static I: OnceLock<Vec<Icon>> = OnceLock::new();
    I.get_or_init(|| ALL.iter().map(|&(name, width, svg)| Icon { name, shapes: shapes(svg, width) }).collect())
}
/// `None` = nome errado.
pub fn get(name: &str) -> Option<&'static Icon> { all().iter().find(|i| i.name == name) }
/// O desenho original (para comparar nos testes).
pub fn source(name: &str) -> Option<(f32, &'static str)> { ALL.iter().find(|i| i.0 == name).map(|i| (i.1, i.2)) }

// ---------------- SVG → traços ----------------
/// Miolo de um SVG: path, circle, ellipse, rect, line, polyline e polygon. O que não conhece, ignora.
pub fn shapes(svg: &str, width: f32) -> Vec<Shape> {
    let (fill, mut out) = (width <= 0.0, vec![]);
    for tag in svg.split('<').skip(1) {
        let kind = tag.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or("");
        let attr = |k: &str| tag.match_indices(k).find(|(i, _)| tag[..*i].ends_with(char::is_whitespace) && tag[i + k.len()..].starts_with("=\"")).map(|(i, _)| tag[i + k.len() + 2..].split('"').next().unwrap_or(""));
        let num = |k: &str| attr(k).and_then(|v| v.trim().parse::<f32>().ok());
        let n = |k: &str| num(k).unwrap_or(0.0);
        let mut p = Pen::default();
        match kind {
            "path" => p.path(attr("d").unwrap_or("")),
            "circle" => p.oval(n("cx"), n("cy"), n("r"), n("r")),
            "ellipse" => p.oval(n("cx"), n("cy"), n("rx"), n("ry")),
            "rect" => {
                let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
                let rx = num("rx").or(num("ry")).unwrap_or(0.0).clamp(0.0, w / 2.0);
                let ry = num("ry").or(num("rx")).unwrap_or(0.0).clamp(0.0, h / 2.0);
                p.go(x + rx, y);
                p.line(x + w - rx, y); p.arc(rx, ry, 0.0, false, true, x + w, y + ry);
                p.line(x + w, y + h - ry); p.arc(rx, ry, 0.0, false, true, x + w - rx, y + h);
                p.line(x + rx, y + h); p.arc(rx, ry, 0.0, false, true, x, y + h - ry);
                p.line(x, y + ry); p.arc(rx, ry, 0.0, false, true, x + rx, y);
                p.close();
            }
            "line" => { p.go(n("x1"), n("y1")); p.line(n("x2"), n("y2")); }
            "polyline" | "polygon" => {
                let mut r = Read(attr("points").unwrap_or("").as_bytes());
                while let (Some(x), Some(y)) = (r.num(), r.num()) { if p.segs.is_empty() { p.go(x, y) } else { p.line(x, y) } }
                if kind == "polygon" && !p.segs.is_empty() { p.close(); }
            }
            _ => continue,
        }
        if !p.segs.is_empty() { out.push(Shape { segs: p.segs, fill, width }); }
    }
    out
}

/// Lê os números colados do SVG ("a2 2 0 0 1-2 2", ".5.5", "0 01-1").
struct Read<'a>(&'a [u8]);
impl Read<'_> {
    fn skip(&mut self) { while let [b' ' | b',' | b'\t' | b'\r' | b'\n', r @ ..] = self.0 { self.0 = r; } }
    fn num(&mut self) -> Option<f32> {
        self.skip();
        let (b, mut i, mut dot, mut digits) = (self.0, 0, false, false);
        while i < b.len() {
            match b[i] {
                b'0'..=b'9' => digits = true,
                b'.' if !dot => dot = true,
                b'+' | b'-' if i == 0 => {}
                b'e' | b'E' if digits && b.get(i + 1).is_some_and(|c| c.is_ascii_digit() || b"+-".contains(c)) => {
                    i += 2;
                    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
                    break;
                }
                _ => break,
            }
            i += 1;
        }
        if !digits { return None; }
        self.0 = &b[i..];
        std::str::from_utf8(&b[..i]).ok()?.parse().ok()
    }
    /// 0 ou 1, que pode vir colado no próximo número.
    fn flag(&mut self) -> Option<bool> { self.skip(); let (c, r) = self.0.split_first()?; if !b"01".contains(c) { return None; } self.0 = r; Some(*c == b'1') }
    fn letter(&mut self) -> Option<u8> { self.skip(); let (c, r) = self.0.split_first()?; if !c.is_ascii_alphabetic() { return None; } self.0 = r; Some(*c) }
}

#[derive(Default)]
struct Pen { segs: Vec<Seg>, x: f32, y: f32, /** começo deste pedaço */ sx: f32, sy: f32 }
impl Pen {
    fn go(&mut self, x: f32, y: f32) { self.segs.push(Seg::Move(x, y)); (self.x, self.y, self.sx, self.sy) = (x, y, x, y); }
    fn line(&mut self, x: f32, y: f32) { self.segs.push(Seg::Line(x, y)); (self.x, self.y) = (x, y); }
    fn curve(&mut self, c: [f32; 6]) { self.segs.push(Seg::Curve(c)); (self.x, self.y) = (c[4], c[5]); }
    fn close(&mut self) { self.segs.push(Seg::Close); (self.x, self.y) = (self.sx, self.sy); }
    fn oval(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) {
        if rx <= 0.0 || ry <= 0.0 { return; }
        self.go(cx + rx, cy);
        self.arc(rx, ry, 0.0, false, true, cx - rx, cy);
        self.arc(rx, ry, 0.0, false, true, cx + rx, cy);
        self.close();
    }
    /// Arco do SVG (raios, giro, volta grande, sentido, fim) em curvas de até 90°.
    #[allow(clippy::too_many_arguments)]
    fn arc(&mut self, rx: f32, ry: f32, turn: f32, large: bool, sweep: bool, x: f32, y: f32) {
        let (x0, y0, mut rx, mut ry) = (self.x, self.y, rx.abs(), ry.abs());
        if x0 == x && y0 == y { return; }
        if rx < 1e-6 || ry < 1e-6 { return self.line(x, y); }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (dx, dy) = ((x0 - x) / 2.0, (y0 - y) / 2.0);
        let (px, py) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let big = (px / rx).powi(2) + (py / ry).powi(2);
        if big > 1.0 { rx *= big.sqrt(); ry *= big.sqrt(); }   // raio pequeno demais: cresce até alcançar
        let (a, b, c, d) = (rx * rx, ry * ry, px * px, py * py);
        let k = ((a * b - a * d - b * c) / (a * d + b * c)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
        let (cx1, cy1) = (k * rx * py / ry, -k * ry * px / rx);
        let (cx, cy) = (cos * cx1 - sin * cy1 + (x0 + x) / 2.0, sin * cx1 + cos * cy1 + (y0 + y) / 2.0);
        let from = ((py - cy1) / ry).atan2((px - cx1) / rx);
        let mut span = ((-py - cy1) / ry).atan2((-px - cx1) / rx) - from;
        if sweep && span < 0.0 { span += TAU; } else if !sweep && span > 0.0 { span -= TAU; }
        let n = (span.abs() / (PI / 2.0) - 1e-3).ceil().max(1.0);
        let step = span / n;
        let h = 4.0 / 3.0 * (step / 4.0).tan();
        let at = |t: f32, along: f32| { let (s, c) = t.sin_cos(); let (u, v) = (rx * (c - along * s), ry * (s + along * c)); (cx + cos * u - sin * v, cy + sin * u + cos * v) };
        for i in 0..n as i32 {
            let (t0, t1) = (from + step * i as f32, from + step * (i + 1) as f32);
            let (a, b, mut e) = (at(t0, h), at(t1, -h), at(t1, 0.0));
            if i + 1 == n as i32 { e = (x, y); }
            self.curve([a.0, a.1, b.0, b.1, e.0, e.1]);
        }
    }
    fn path(&mut self, d: &str) {
        let mut r = Read(d.as_bytes());
        let mut cmd = 0u8;
        // Último controle, para S e T continuarem a curva: (é cúbica?, x, y)
        let mut ctrl: Option<(bool, f32, f32)> = None;
        while { r.skip(); !r.0.is_empty() } {
            match r.letter() { Some(c) => cmd = c, None => match cmd { b'M' => cmd = b'L', b'm' => cmd = b'l', 0 | b'z' | b'Z' => return, _ => {} } }
            if self.segs.is_empty() && !matches!(cmd, b'M' | b'm') { return; }
            if self.segs.last() == Some(&Seg::Close) && !matches!(cmd, b'M' | b'm' | b'z' | b'Z') { self.go(self.x, self.y); }
            let (ox, oy) = if cmd.is_ascii_lowercase() { (self.x, self.y) } else { (0.0, 0.0) };
            let old = ctrl.take();
            let mirror = |cubic: bool, p: &Pen| match old { Some((c, x, y)) if c == cubic => (2.0 * p.x - x, 2.0 * p.y - y), _ => (p.x, p.y) };
            let quad = |p: &mut Pen, qx: f32, qy: f32, x: f32, y: f32| { let (a, b) = (p.x, p.y); p.curve([a + (qx - a) * 2.0 / 3.0, b + (qy - b) * 2.0 / 3.0, x + (qx - x) * 2.0 / 3.0, y + (qy - y) * 2.0 / 3.0, x, y]); };
            macro_rules! n { () => { match r.num() { Some(v) => v, None => return } } }
            macro_rules! xy { () => { (n!() + ox, n!() + oy) } }
            match cmd.to_ascii_uppercase() {
                b'M' => { let (x, y) = xy!(); self.go(x, y); }
                b'L' => { let (x, y) = xy!(); self.line(x, y); }
                b'H' => { let x = n!() + ox; self.line(x, self.y); }
                b'V' => { let y = n!() + oy; self.line(self.x, y); }
                b'C' => { let (a, b, e) = (xy!(), xy!(), xy!()); self.curve([a.0, a.1, b.0, b.1, e.0, e.1]); ctrl = Some((true, b.0, b.1)); }
                b'S' => { let a = mirror(true, self); let (b, e) = (xy!(), xy!()); self.curve([a.0, a.1, b.0, b.1, e.0, e.1]); ctrl = Some((true, b.0, b.1)); }
                b'Q' => { let (q, e) = (xy!(), xy!()); quad(self, q.0, q.1, e.0, e.1); ctrl = Some((false, q.0, q.1)); }
                b'T' => { let q = mirror(false, self); let e = xy!(); quad(self, q.0, q.1, e.0, e.1); ctrl = Some((false, q.0, q.1)); }
                b'A' => {
                    let (rx, ry, turn) = (n!(), n!(), n!());
                    let (Some(large), Some(sweep)) = (r.flag(), r.flag()) else { return };
                    let e = xy!();
                    self.arc(rx, ry, turn, large, sweep, e.0, e.1);
                }
                b'Z' => self.close(),
                _ => return,
            }
        }
    }
}
