//! Contas com o texto da conversa: links, menções, dias e tamanhos (as mesmas da versão em Electron). Nada de tela aqui.
use crate::app::kit;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug)]
pub enum What { Link(String), At { uid: String, name: String, me: bool } }
/// Pedaço do texto que dá para clicar (posições em bytes).
#[derive(Clone, PartialEq, Debug)]
pub struct Part { pub from: usize, pub to: usize, pub what: What }
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Parts { pub list: Vec<Part>, /** alguém me marcou aqui */ pub me: bool }
/// Alguém que dá para marcar.
#[derive(Clone, PartialEq, Debug)]
pub struct Nick { pub uid: String, pub name: String, pub low: String }

/// Os mais compridos primeiro: "@Ana Clara" ganha de "@Ana".
pub fn nicks(names: &BTreeMap<String, String>) -> Vec<Nick> {
    let mut l: Vec<Nick> = names.iter().map(|(u, n)| { let name = kit::clean(n); Nick { uid: u.clone(), low: name.to_lowercase(), name } }).collect();
    l.sort_by_key(|n| std::cmp::Reverse(n.name.encode_utf16().count()));
    l
}
fn word(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' || ('À'..='ÿ').contains(&c) && c != '×' && c != '÷' }
/// `s` começa com `low`, sem ligar para maiúsculas? Devolve quantos bytes isso ocupa em `s`.
fn begins(s: &str, low: &str) -> Option<usize> {
    let mut want = low.chars();
    let mut next = want.next();
    for (i, c) in s.char_indices() {
        if next.is_none() { return Some(i); }
        for l in c.to_lowercase() { if next != Some(l) { return None; } next = want.next(); }
    }
    next.is_none().then_some(s.len())
}
/// Os "@nick" de quem é do grupo: (de, até, qual em `nicks`).
pub fn mentions(text: &str, nicks: &[Nick]) -> Vec<(usize, usize, usize)> {
    let (mut out, mut end) = (vec![], 0);
    for (i, _) in text.match_indices('@') {
        if i < end || text[..i].chars().next_back().is_some_and(word) { continue; }   // e-mail (fulano@site.com)
        let hit = nicks.iter().enumerate().find_map(|(k, n)| { let w = begins(&text[i + 1..], &n.low)?; (!text[i + 1 + w..].chars().next().is_some_and(word)).then_some((k, w)) });
        if let Some((k, w)) = hit { end = i + 1 + w; out.push((i, end, k)); }
    }
    out
}
/// Pontuação no fim não faz parte do link ("veja www.site.com." → sem o ponto), nem um ")" que fecha a frase.
fn trim(mut u: &str) -> &str {
    loop {
        let old = u;
        u = u.trim_end_matches(['.', ',', '!', '?', ';', ':', '\'', '"']);
        if u.ends_with(')') && u.matches(')').count() > u.matches('(').count() { u = &u[..u.len() - 1]; }
        if u == old { return u; }
    }
}
fn links(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let has = |p: &str| b.len() - i >= p.len() && b[i..i + p.len()].eq_ignore_ascii_case(p.as_bytes());
        let p = if has("https://") { 8 } else if has("http://") { 7 } else if has("www.") { 4 } else { 0 };
        if p == 0 || i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') { i += 1; continue; }
        let rest = &text[i + p..];
        let end = i + p + rest.find(|c: char| c.is_whitespace() || "<>\"\u{feff}".contains(c)).unwrap_or(rest.len());
        let n = trim(&text[i..end]).len();
        if n > p { out.push((i, i + n)); }
        i = end;
    }
    out
}
pub fn parse(text: &str, nicks: &[Nick], me: &str) -> Parts {
    let links = links(text);
    let ats = mentions(text, nicks);
    let mut o = Parts { me: ats.iter().any(|x| nicks[x.2].uid == me), list: vec![] };
    for &(from, to) in &links { let u = &text[from..to]; o.list.push(Part { from, to, what: What::Link(if u[..4].eq_ignore_ascii_case("http") { u.into() } else { format!("https://{u}") }) }); }
    for (from, to, k) in ats { if links.iter().all(|l| to <= l.0 || from >= l.1) { let n = &nicks[k]; o.list.push(Part { from, to, what: What::At { uid: n.uid.clone(), name: n.name.clone(), me: n.uid == me } }); } }
    o.list.sort_by_key(|p| p.from);
    o
}
/// A menção que está sendo escrita antes do cursor: onde fica o @ e o que já foi escrito.
pub fn query(text: &str, caret: usize) -> Option<(usize, String)> {
    let head = text.get(..caret)?;
    let at = head.rfind('@')?;
    let q = &head[at + 1..];
    (!q.contains('\n') && q.encode_utf16().count() <= 20 && !head[..at].chars().next_back().is_some_and(word)).then(|| (at, q.to_lowercase()))
}

pub type Day = (u16, u16, u16);
const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
const WEEK: [&str; 7] = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];
fn month(m: u16) -> &'static str { MONTHS[(m.clamp(1, 12) - 1) as usize] }
/// O dia e a hora ("14:32") no relógio deste PC.
pub fn clock(ms: i64) -> (Day, String) { let t = kit::local(ms); ((t.wYear, t.wMonth, t.wDay), format!("{:02}:{:02}", t.wHour, t.wMinute)) }
pub fn day_label(d: Day, now: i64) -> String {
    if d == clock(now).0 { "Hoje".into() } else if d == clock(now - 86_400_000).0 { "Ontem".into() } else { format!("{} de {} de {}", d.2, month(d.1), d.0) }
}
/// "sábado, 26 de dezembro de 2026 às 18:37"
pub fn full_date(ms: i64) -> String { let t = kit::local(ms); format!("{}, {} de {} de {} às {:02}:{:02}", WEEK[t.wDayOfWeek as usize % 7], t.wDay, month(t.wMonth), t.wYear, t.wHour, t.wMinute) }
/// "820 B", "340 KB", "1,2 MB", "350 MB", "1,3 GB"
pub fn size(n: u64) -> String {
    let f = n as f64;
    if n < 1 << 10 { return format!("{n} B"); }
    if n < 1 << 20 { return format!("{:.0} KB", f / 1024.0); }
    if n < 1 << 30 { return format!("{:.*} MB", (n < 100 << 20) as usize, f / 1048576.0).replace('.', ","); }
    let s = format!("{:.2}", f / 1073741824.0);
    format!("{} GB", s.trim_end_matches('0').trim_end_matches('.').replace('.', ","))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gente() -> Vec<Nick> { nicks(&[("a", "Ana"), ("b", "Ana Clara"), ("c", "Zé  do Ônibus"), ("d", "Bia")].map(|(u, n)| (u.to_string(), n.to_string())).into()) }
    fn quem(text: &str) -> Vec<(String, String)> { let n = gente(); mentions(text, &n).into_iter().map(|(a, b, k)| (text[a..b].to_string(), n[k].uid.clone())).collect() }
    fn um(a: &str, b: &str) -> Vec<(String, String)> { vec![(a.into(), b.into())] }

    #[test]
    fn mencoes() {
        assert_eq!(quem("oi @ana!"), um("@ana", "a"));
        assert_eq!(quem("oi @Ana Clara, tudo bem?"), um("@Ana Clara", "b"));
        assert_eq!(quem("@ANA CLARINHA"), um("@ANA", "a"));           // "Clarinha" não é ninguém: vale só a Ana
        assert_eq!(quem("fala com fulano@ana.com"), vec![]);           // e-mail
        assert_eq!(quem("@anabela e @Aná"), vec![]);                   // continua a palavra (com e sem acento)
        assert_eq!(quem("ei @zé do ônibus"), um("@zé do ônibus", "c"));
        assert_eq!(quem("@Bia@Ana"), um("@Bia", "d"));                 // o segundo está colado numa palavra
        assert_eq!(quem("@"), vec![]);
        assert_eq!(quem("😀@Bia😀").len(), 1);
    }
    #[test]
    fn enderecos() {
        let l = |t: &str| links(t).into_iter().map(|(a, b)| t[a..b].to_string()).collect::<Vec<_>>();
        assert_eq!(l("veja www.site.com."), ["www.site.com"]);
        assert_eq!(l("(https://a.com/x_(y))"), ["https://a.com/x_(y)"]);
        assert_eq!(l("HTTPS://A.com/é?q=1&b=2, http://b.com!"), ["HTTPS://A.com/é?q=1&b=2", "http://b.com"]);
        assert_eq!(l("ohttp://nao.com xwww.nao.com"), Vec::<String>::new());
        assert_eq!(l("http:// www. e www..."), Vec::<String>::new());
        assert_eq!(l("<https://a.com>"), ["https://a.com"]);
        let p = parse("www.a.com e @Bia https://x.com/@Ana", &gente(), "a");
        assert_eq!(p.list.len(), 3);
        assert_eq!(p.list[0].what, What::Link("https://www.a.com".into()));
        assert!(matches!(&p.list[1].what, What::At { uid, me: false, .. } if uid == "d"));
        assert!(p.me);   // o endereço tem @Ana dentro: a versão em Electron também destaca
    }
    #[test]
    fn escrevendo() {
        assert_eq!(query("oi @an", 6), Some((3, "an".into())));
        assert_eq!(query("oi @An e", 6), Some((3, "an".into())));
        assert_eq!(query("oi@an", 5), None);
        assert_eq!(query("@Ana Cl", 7), Some((0, "ana cl".into())));
        assert_eq!(query("@a\nb", 4), None);
        assert_eq!(query("@aaaaaaaaaaaaaaaaaaaaa", 22), None);
        assert_eq!(query("sem nada", 8), None);
    }
    #[test]
    fn tamanhos() {
        for (n, s) in [(0, "0 B"), (820, "820 B"), (1024, "1 KB"), (348_000, "340 KB"), (1_300_000, "1,2 MB"), (99 << 20, "99,0 MB"), (350 << 20, "350 MB"), (1 << 30, "1 GB"), (1_395_864_372, "1,3 GB"), (1_116_691_497, "1,04 GB")] { assert_eq!(size(n), s, "{n}"); }
    }
    #[test]
    fn datas() {
        let agora = crate::util::now_ms();
        assert_eq!(day_label(clock(agora).0, agora), "Hoje");
        assert_eq!(day_label(clock(agora - 86_400_000).0, agora), "Ontem");
        assert_eq!(day_label((2026, 12, 6), agora), "6 de dezembro de 2026");
        assert!(full_date(1_798_300_800_000).contains(" de dezembro de 2026 às "), "{}", full_date(1_798_300_800_000));
    }
}
