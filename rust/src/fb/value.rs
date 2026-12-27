//! Valores e documentos do Firestore.
use super::pb::{F, R, W};
use std::{cmp::Ordering, collections::BTreeMap};

pub type Map = BTreeMap<String, V>;
#[derive(Clone, Debug, PartialEq)]
pub enum V { Null, Bool(bool), Int(i64), Num(f64), /** microssegundos desde 1970 */ Time(i64), Str(String), Bytes(Vec<u8>), Ref(String), List(Vec<V>), Map(Map) }

impl From<&str> for V { fn from(s: &str) -> V { V::Str(s.into()) } }
impl From<String> for V { fn from(s: String) -> V { V::Str(s) } }
impl From<bool> for V { fn from(b: bool) -> V { V::Bool(b) } }
impl From<i64> for V { fn from(i: i64) -> V { V::Int(i) } }
impl From<Vec<V>> for V { fn from(l: Vec<V>) -> V { V::List(l) } }
impl From<Map> for V { fn from(m: Map) -> V { V::Map(m) } }

/// map! { "nome" => valor, … }
#[macro_export]
macro_rules! map { ($($k:expr => $v:expr),* $(,)?) => {{ #[allow(unused_mut)] let mut m = $crate::fb::value::Map::new(); $( m.insert($k.to_string(), $crate::fb::value::V::from($v)); )* m }}; }

static NULL: V = V::Null;
impl V {
    pub fn get(&self, k: &str) -> &V { if let V::Map(m) = self { m.get(k).unwrap_or(&NULL) } else { &NULL } }
    pub fn str(&self) -> &str { if let V::Str(s) = self { s } else { "" } }
    pub fn bool(&self) -> bool { matches!(self, V::Bool(true)) }
    pub fn int(&self) -> i64 { match self { V::Int(i) => *i, V::Num(n) => *n as i64, _ => 0 } }
    pub fn num(&self) -> f64 { match self { V::Int(i) => *i as f64, V::Num(n) => *n, _ => 0.0 } }
    /// Data em milissegundos (0 se não for data).
    pub fn ms(&self) -> i64 { if let V::Time(t) = self { t.div_euclid(1000) } else { 0 } }
    pub fn list(&self) -> &[V] { if let V::List(l) = self { l } else { &[] } }
    pub fn map(&self) -> Option<&Map> { if let V::Map(m) = self { Some(m) } else { None } }

    pub fn write(&self, w: &mut W) {
        match self {
            V::Null => { w.int(11, 0); }
            V::Bool(b) => { w.bool(1, *b); }
            V::Int(i) => { w.int(2, *i); }
            V::Num(n) => { w.double(3, *n); }
            V::Time(t) => { w.msg(10, |m| time(m, *t)); }
            V::Str(s) => { w.str(17, s); }
            V::Bytes(b) => { w.bytes(18, b); }
            V::Ref(r) => { w.str(5, r); }
            V::List(l) => { w.msg(9, |m| for v in l { m.msg(1, |x| v.write(x)); }); }
            V::Map(o) => { w.msg(6, |m| fields(m, 1, o)); }
        }
    }
    pub fn read(b: &[u8]) -> V {
        let mut out = V::Null;
        for (n, f) in R(b) {
            out = match (n, f) {
                (1, f) => V::Bool(f.int() != 0),
                (2, f) => V::Int(f.int()),
                (3, F::Fix64(v)) => V::Num(f64::from_bits(v)),
                (10, f) => V::Time(read_time(f.bytes())),
                (17, f) => V::Str(f.str()),
                (18, f) => V::Bytes(f.bytes().to_vec()),
                (5, f) => V::Ref(f.str()),
                (9, f) => V::List(R(f.bytes()).filter(|(n, _)| *n == 1).map(|(_, f)| V::read(f.bytes())).collect()),
                (6, f) => V::Map(read_fields(f.bytes(), 1)),
                _ => V::Null,
            };
        }
        out
    }
    /// Ordem do Firestore, para os tipos que o app usa para ordenar.
    pub fn order(&self, o: &V) -> Ordering {
        match (self, o) {
            (V::Time(a), V::Time(b)) => a.cmp(b),
            (V::Str(a), V::Str(b)) | (V::Ref(a), V::Ref(b)) => a.cmp(b),
            (V::Int(_) | V::Num(_), V::Int(_) | V::Num(_)) => self.num().total_cmp(&o.num()),
            _ => self.rank().cmp(&o.rank()),
        }
    }
    fn rank(&self) -> u8 { match self { V::Null => 0, V::Bool(_) => 1, V::Int(_) | V::Num(_) => 2, V::Time(_) => 3, V::Str(_) => 5, V::Bytes(_) => 6, V::Ref(_) => 7, V::List(_) => 9, V::Map(_) => 10 } }
}

fn time(w: &mut W, micros: i64) {
    let (s, u) = (micros.div_euclid(1_000_000), micros.rem_euclid(1_000_000));
    if s != 0 { w.int(1, s); }
    if u != 0 { w.int(2, u * 1000); }
}
pub fn read_time(b: &[u8]) -> i64 {
    let (mut s, mut n) = (0, 0);
    for (i, f) in R(b) { match i { 1 => s = f.int(), 2 => n = f.int(), _ => {} } }
    s * 1_000_000 + n / 1000
}
/// Mapas viajam como lista de pares {1: chave, 2: valor}.
pub fn fields(w: &mut W, field: u32, m: &Map) { for (k, v) in m { w.msg(field, |p| { p.str(1, k); p.msg(2, |x| v.write(x)); }); } }
pub fn read_fields(b: &[u8], field: u32) -> Map {
    let mut out = Map::new();
    for (_, f) in R(b).filter(|(n, _)| *n == field) {
        let (mut k, mut v) = (String::new(), V::Null);
        for (n, f) in R(f.bytes()) { match n { 1 => k = f.str(), 2 => v = V::read(f.bytes()), _ => {} } }
        out.insert(k, v);
    }
    out
}

/// Um documento: `name` é o caminho depois de ".../documents/".
#[derive(Clone, Debug, PartialEq)]
pub struct Doc { pub path: String, pub data: V }
impl Doc {
    pub fn id(&self) -> &str { self.path.rsplit('/').next().unwrap_or("") }
    pub fn read(b: &[u8]) -> Doc {
        let mut d = Doc { path: String::new(), data: V::Null };
        for (n, f) in R(b) { if n == 1 { d.path = short(&f.str()).into(); } }
        d.data = V::Map(read_fields(b, 2));
        d
    }
}
pub fn short(name: &str) -> &str { name.split_once("/documents/").map_or(name, |x| x.1) }

/// Caminho de campo como o Firestore espera: `membros.fulano`, com crase quando o nome não é simples.
pub fn field_path(parts: &[&str]) -> String {
    parts.iter().map(|p| {
        let simple = p.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if simple { p.to_string() } else { format!("`{}`", p.replace('\\', "\\\\").replace('`', "\\`")) }
    }).collect::<Vec<_>>().join(".")
}
