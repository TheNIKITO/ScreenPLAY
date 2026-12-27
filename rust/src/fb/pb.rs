//! Protocol Buffers na mão: só escrever e ler campos (o Firestore usa poucas mensagens).
#[derive(Default)]
pub struct W(pub Vec<u8>);
impl W {
    fn raw(&mut self, mut v: u64) { while v >= 0x80 { self.0.push(v as u8 | 0x80); v >>= 7; } self.0.push(v as u8); }
    fn tag(&mut self, f: u32, wire: u32) { self.raw((f << 3 | wire) as u64); }
    pub fn int(&mut self, f: u32, v: i64) -> &mut Self { self.tag(f, 0); self.raw(v as u64); self }
    pub fn bool(&mut self, f: u32, v: bool) -> &mut Self { self.int(f, v as i64) }
    pub fn double(&mut self, f: u32, v: f64) -> &mut Self { self.tag(f, 1); self.0.extend(v.to_le_bytes()); self }
    pub fn bytes(&mut self, f: u32, v: &[u8]) -> &mut Self { self.tag(f, 2); self.raw(v.len() as u64); self.0.extend(v); self }
    pub fn str(&mut self, f: u32, v: &str) -> &mut Self { self.bytes(f, v.as_bytes()) }
    pub fn msg(&mut self, f: u32, fill: impl FnOnce(&mut W)) -> &mut Self { let mut m = W::default(); fill(&mut m); self.bytes(f, &m.0) }
}

#[derive(Clone, Copy, Debug)]
pub enum F<'a> { Int(u64), Fix64(u64), Len(&'a [u8]), Fix32(u32) }
impl<'a> F<'a> {
    pub fn int(self) -> i64 { if let F::Int(v) = self { v as i64 } else { 0 } }
    pub fn bytes(self) -> &'a [u8] { if let F::Len(b) = self { b } else { &[] } }
    pub fn str(self) -> String { String::from_utf8_lossy(self.bytes()).into_owned() }
}

/// Percorre os campos de uma mensagem: (número, valor). Para no primeiro pedaço estragado.
pub struct R<'a>(pub &'a [u8]);
impl<'a> R<'a> {
    fn raw(&mut self) -> Option<u64> {
        let (mut v, mut s) = (0u64, 0);
        loop {
            let (&b, rest) = self.0.split_first()?;
            self.0 = rest;
            if s < 64 { v |= ((b & 0x7f) as u64) << s; }
            if b < 0x80 { return Some(v); }
            s += 7;
            if s > 70 { return None; }
        }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> { if n > self.0.len() { return None; } let (a, b) = self.0.split_at(n); self.0 = b; Some(a) }
}
impl<'a> Iterator for R<'a> {
    type Item = (u32, F<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() { return None; }
        let t = self.raw()?;
        let v = match t & 7 {
            0 => F::Int(self.raw()?),
            1 => F::Fix64(u64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            2 => { let n = self.raw()? as usize; F::Len(self.take(n)?) }
            5 => F::Fix32(u32::from_le_bytes(self.take(4)?.try_into().ok()?)),
            _ => return None,
        };
        Some(((t >> 3) as u32, v))
    }
}
/// Lista de números repetidos: pode vir um a um ou empacotada.
pub fn ints(f: F, out: &mut Vec<i32>) {
    match f { F::Int(v) => out.push(v as i32), F::Len(b) => { let mut r = R(b); while let Some(v) = r.raw() { out.push(v as i32); if r.0.is_empty() { break; } } } _ => {} }
}
