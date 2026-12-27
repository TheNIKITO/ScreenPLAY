//! O que fica guardado neste PC (um arquivo JSON na pasta do app) e os temas prontos.
use crate::ui::{Rgb, Theme, hex};
use serde_json::{Map, Value};
use std::{path::{Path, PathBuf}, time::{Duration, Instant}};

pub struct Prefs { file: PathBuf, v: Map<String, Value>, dirty: Option<Instant> }
impl Prefs {
    pub fn open(dir: &Path) -> Prefs {
        let file = dir.join("ajustes.json");
        let v = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Prefs { file, v, dirty: None }
    }
    pub fn get(&self, k: &str) -> &Value { self.v.get(k).unwrap_or(&Value::Null) }
    pub fn str(&self, k: &str) -> &str { self.get(k).as_str().unwrap_or("") }
    pub fn flag(&self, k: &str, or: bool) -> bool { self.get(k).as_bool().unwrap_or(or) }
    pub fn num(&self, k: &str, or: f64) -> f64 { self.get(k).as_f64().unwrap_or(or) }
    pub fn set(&mut self, k: &str, v: impl Into<Value>) {
        let v = v.into();
        if self.get(k) == &v { return; }
        if v.is_null() { self.v.remove(k); } else { self.v.insert(k.into(), v); }
        self.dirty.get_or_insert_with(Instant::now);
    }
    /// Grava se mudou há mais de `wait` (arrastar um volume muda dezenas de vezes por segundo).
    pub fn flush(&mut self, wait: Duration) -> bool {
        if self.dirty.is_none_or(|t| t.elapsed() < wait) { return self.dirty.is_some(); }
        self.dirty = None;
        let tmp = self.file.with_extension("novo");
        let _ = std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")));
        if std::fs::write(&tmp, serde_json::to_vec_pretty(&self.v).unwrap_or_default()).is_ok() { let _ = std::fs::rename(&tmp, &self.file); }
        false
    }

    pub fn theme(&self) -> Theme {
        let mut c = PRESETS[0].1.map(hex);
        for (i, v) in self.get("tema").as_array().into_iter().flatten().enumerate().take(15) { if let Some(x) = v.as_str().and_then(parse) { c[i] = x; } }
        of(c)
    }
    pub fn set_theme(&mut self, t: &Theme) {
        let c = colors(t);
        if c == PRESETS[0].1.map(hex) { self.set("tema", Value::Null); } else { self.set("tema", c.iter().map(|c| Value::from(show(*c))).collect::<Vec<_>>()); }
    }
}
/// "#1D2024" ou "1d2024".
pub fn parse(s: &str) -> Option<Rgb> { let s = s.trim().trim_start_matches('#'); (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex(u32::from_str_radix(s, 16).unwrap_or(0))) }
pub fn show(c: Rgb) -> String { let b = |v: f32| (v * 255.0).round() as u8; format!("#{:02X}{:02X}{:02X}", b(c.0), b(c.1), b(c.2)) }

pub const COLORS: [&str; 15] = ["Fundo", "Painéis", "Caixas", "Destaques e avisos", "Bordas", "Bordas fortes", "Texto", "Texto secundário", "Texto apagado", "Botão principal", "Texto do botão principal", "AO VIVO", "Conectado / ping bom", "Ping regular", "Ping ruim / erros"];
pub fn colors(t: &Theme) -> [Rgb; 15] { [t.bg, t.panel, t.panel2, t.panel3, t.line, t.line2, t.text, t.muted, t.faint, t.accent, t.on_accent, t.live, t.good, t.warn, t.bad] }
pub fn of(c: [Rgb; 15]) -> Theme {
    let [bg, panel, panel2, panel3, line, line2, text, muted, faint, accent, on_accent, live, good, warn, bad] = c;
    Theme { bg, panel, panel2, panel3, line, line2, text, muted, faint, accent, on_accent, live, good, warn, bad }
}
pub const PRESETS: [(&str, [u32; 15]); 6] = [
    ("Preto e branco", [0x0b0c0e, 0x15171a, 0x1d2024, 0x282c31, 0x24282d, 0x3a4047, 0xf3f4f5, 0xa0a7af, 0x6b737c, 0xf3f4f5, 0x0b0c0e, 0xff3b47, 0x3ba55d, 0xf0b232, 0xed4245]),
    ("Azul meia-noite", [0x0a0f1e, 0x0f162b, 0x151e38, 0x1c2747, 0x222c4d, 0x33406b, 0xedf1ff, 0x98a3c7, 0x5b668c, 0x5b8cff, 0xffffff, 0xff3b47, 0x3ba55d, 0xf0b232, 0xed4245]),
    ("Roxo", [0x0e0915, 0x150e20, 0x1d142c, 0x271b3b, 0x2c2040, 0x3f2f5c, 0xf4eeff, 0xa899c4, 0x675a87, 0x9b6bff, 0xffffff, 0xff4d7a, 0x3ba55d, 0xf0b232, 0xed4245]),
    ("Verde", [0x07110c, 0x0b1912, 0x10231a, 0x172f23, 0x1a3126, 0x284a3a, 0xeafff3, 0x8db6a1, 0x557566, 0x34d07a, 0x04140b, 0xff3b47, 0x34d07a, 0xf0b232, 0xed4245]),
    ("Vermelho", [0x120909, 0x1a0d0d, 0x231212, 0x2e1818, 0x331b1b, 0x4d2828, 0xfff0f0, 0xc79a9a, 0x875b5b, 0xff4d5e, 0xffffff, 0xff8a3d, 0x3ba55d, 0xf0b232, 0xff6b6b]),
    ("Claro", [0xeef0f3, 0xffffff, 0xf5f6f8, 0xe9ecf0, 0xdfe3e8, 0xc9cfd8, 0x121418, 0x5c6370, 0x9aa1ad, 0x121418, 0xffffff, 0xe5394a, 0x2e9e57, 0xc78a10, 0xd93b3e]),
];
