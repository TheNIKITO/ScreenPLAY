//! O cartão dos links do chat: título, descrição e miniatura, como no Discord. Só abre site público: nunca o roteador, este PC
//! ou outra coisa da rede de casa, nem quando o site manda para lá (redirecionamento) ou o nome dele aponta para lá.
use crate::{fb::http::{self, Url}, picture::{self, Picture}};
use std::{net::{IpAddr, SocketAddr}, time::Duration};
use windows::core::link;

const TIMEOUT: Duration = Duration::from_secs(6);
const HTML_MAX: usize = 600 << 10;   // só o começo da página: as informações ficam nele
const IMAGE_MAX: usize = 4 << 20;
const THUMB: u32 = 400;
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36 ScreenPLAY";

pub struct Preview { pub url: String, pub site: String, pub title: String, pub desc: String, pub image: Option<Picture>, /** imagem grande embaixo do texto */ pub big: bool }

/// Endereço que não é da internet pública.
pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => { let [a, b, c, _] = v.octets(); a == 0 || a == 10 || a == 127 || a >= 224 || a == 169 && b == 254 || a == 172 && (16..32).contains(&b) || a == 192 && (b == 168 || b == 0 && c == 0) || a == 100 && (64..128).contains(&b) || a == 198 && (b & 254) == 18 }
        IpAddr::V6(v) => {
            let s = v.segments();
            // IPv4 disfarçado de IPv6: vale a regra do IPv4 que está dentro.
            let inner = |a: u16, b: u16| private(IpAddr::from([(a >> 8) as u8, a as u8, (b >> 8) as u8, b as u8]));
            if s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) { return s[5] == 0 || inner(s[6], s[7]); }   // também :: e ::1
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] { return inner(s[6], s[7]); }
            if s[0] == 0x2002 { return inner(s[1], s[2]); }
            s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfe80 || s[0] & 0xffc0 == 0xfec0 || s[0] & 0xff00 == 0xff00 || s[..2] == [0x2001, 0]
        }
    }
}
/// Nos testes automáticos a prévia fica desligada, a não ser que peçam ("local" libera também o servidor de mentira deste PC).
#[cfg(feature = "teste")]
fn test(what: &str) -> bool { std::env::var("SP_LINKS").is_ok_and(|v| v == what) }
#[cfg(not(feature = "teste"))]
fn test(_: &str) -> bool { false }
pub fn off(quiet: bool) -> bool { cfg!(feature = "teste") && quiet && !test("local") && !test("normal") }

/// Confere o endereço e devolve para onde ligar. A ligação usa exatamente os endereços conferidos aqui: o nome não é
/// procurado de novo, então ele não consegue mudar de lugar no meio.
async fn safe(raw: &str) -> Option<(Url, Vec<SocketAddr>)> {
    let rest = raw.split_once("://")?.1;
    if rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())].contains(['@', '\\']) { return None; }   // usuário:senha no endereço (ou truque com a barra)
    let mut u = http::url(raw)?;
    u.path = escape(&u.path);
    let host = u.host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_lowercase();
    let host = if host.is_ascii() { host } else { puny(&host)? };
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)) { return None; }
    let local = test("local");
    if !local && (host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local")) { return None; }
    let all: Vec<SocketAddr> = match host.parse::<IpAddr>() { Ok(ip) => vec![(ip, u.port).into()], Err(_) => tokio::net::lookup_host((&*host, u.port)).await.ok()?.collect() };
    if all.is_empty() || !local && all.iter().any(|a| private(a.ip())) { return None; }
    u.host = if host.contains(':') { format!("[{host}]") } else { host };
    Some((u, all))
}
link!("kernel32.dll" "system" fn IdnToAscii(flags: u32, from: *const u16, n: i32, to: *mut u16, max: i32) -> i32);
/// Site com acento no nome ("notícias.com.br") do jeito que a internet entende.
fn puny(h: &str) -> Option<String> {
    let (from, mut to) = (h.encode_utf16().collect::<Vec<_>>(), [0u16; 256]);
    let n = unsafe { IdnToAscii(0, from.as_ptr(), from.len() as i32, to.as_mut_ptr(), 256) };
    (n > 0).then(|| String::from_utf16_lossy(&to[..n as usize]).to_lowercase())
}
fn escape(s: &str) -> String { s.bytes().map(|b| if b <= 32 || b >= 127 || b"\"<>".contains(&b) { format!("%{b:02X}") } else { (b as char).to_string() }).collect() }
/// Endereço escrito dentro de outra página: pode ser completo, só o caminho…
fn join(at: &Url, to: &str) -> String {
    let to = to.trim();
    let base = format!("{}://{}{}", if at.tls { "https" } else { "http" }, at.host, if at.port == if at.tls { 443 } else { 80 } { String::new() } else { format!(":{}", at.port) });
    let scheme = to.split_once(':').is_some_and(|(s, _)| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)));
    let path = at.path.split('?').next().unwrap_or("/");
    if scheme { to.into() } else if to.starts_with("//") { format!("{}:{to}", if at.tls { "https" } else { "http" }) } else if to.starts_with('/') { base + to } else if to.starts_with('?') { base + path + to } else { format!("{base}{}{to}", &path[..path.rfind('/').map_or(0, |i| i + 1)]) }
}

struct Got { url: Url, kind: String, body: Vec<u8> }
/// Baixa até `max` bytes; segue redirecionamentos conferindo cada destino.
async fn get(raw: &str, max: usize, accept: &str) -> Option<Got> {
    let mut to = raw.to_string();
    for _ in 0..5 {
        let (u, all) = tokio::time::timeout(TIMEOUT, safe(&to)).await.ok()??;
        let r = http::get_at(&u, &all, &[("User-Agent", UA), ("Accept", accept), ("Accept-Language", "pt-BR,pt;q=0.9,en;q=0.8")], max, TIMEOUT).await.ok()?;
        if let (300..400, Some(l)) = (r.status, r.header("location")) { to = join(&u, l); continue; }
        if !(200..300).contains(&r.status) { return None; }
        return Some(Got { url: u, kind: r.header("content-type").unwrap_or("").to_lowercase(), body: r.body });
    }
    None
}
async fn thumb(raw: &str) -> Option<Picture> {
    let r = get(raw, IMAGE_MAX, "image/*").await?;
    if !r.kind.starts_with("image/") || r.body.len() >= IMAGE_MAX { return None; }
    small(r.body).await
}
async fn small(b: Vec<u8>) -> Option<Picture> { tokio::task::spawn_blocking(move || picture::thumb(&b, THUMB)).await.ok()? }

/// "aacute" → á (os acentos do português e dos vizinhos).
fn accent(n: &str) -> Option<char> {
    let (c, mark) = (n.chars().next()?, n.get(1..)?);
    let row = ["acute áéíóúýÁÉÍÓÚÝ aeiouyAEIOUY", "grave àèìòùÀÈÌÒÙ aeiouAEIOU", "circ âêîôûÂÊÎÔÛ aeiouAEIOU", "tilde ãñõÃÑÕ anoANO", "uml äëïöüÄËÏÖÜ aeiouAEIOU", "cedil çÇ cC"].iter().find_map(|r| r.strip_prefix(mark)?.strip_prefix(' '))?;
    let (to, from) = row.split_once(' ')?;
    to.chars().nth(from.chars().position(|x| x == c)?)
}
/// &amp; &#39; e companhia viram letras; espaços repetidos viram um só.
fn decode(s: &str) -> String {
    let (mut o, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(i) = rest.find('&') {
        o += &rest[..i];
        rest = &rest[i + 1..];
        let end = rest.find(';').filter(|e| *e < 10);
        let c = end.and_then(|e| match &rest[..e].to_ascii_lowercase()[..] {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''), "nbsp" => Some(' '),
            "ndash" => Some('–'), "mdash" => Some('—'), "hellip" => Some('…'), "lsquo" => Some('‘'), "rsquo" => Some('’'), "ldquo" => Some('“'), "rdquo" => Some('”'), "ordm" => Some('º'), "ordf" => Some('ª'),
            n if !n.starts_with('#') => accent(&rest[..e]),
            n => n.strip_prefix('#').and_then(|n| match n.strip_prefix('x') { Some(h) => u32::from_str_radix(h, 16), None => n.parse() }.ok()).and_then(char::from_u32),
        });
        match c { Some(c) => { o.push(c); rest = &rest[end.unwrap() + 1..]; } None => o.push('&') }
    }
    o += rest;
    o.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect()
}
fn cut(s: &str, n: usize) -> String { s.chars().take(n).collect() }
/// Os pares nome="valor" de dentro de uma etiqueta.
fn attrs(tag: &str) -> Vec<(String, &str)> {
    let (mut l, mut s) = (vec![], tag);
    while let Some(i) = s.find('=') {
        let name = s[..i].trim_end().rsplit(|c: char| c.is_whitespace() || c == '/' || c == '"' || c == '\'').next().unwrap_or("").to_ascii_lowercase();
        let v = s[i + 1..].trim_start();
        let (val, rest) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => match v[1..].split_once(q) { Some(x) => x, None => break },
            _ => v.split_once(char::is_whitespace).unwrap_or((v, "")),
        };
        l.push((name, val));
        s = rest;
    }
    l
}
/// Onde a etiqueta termina (um ">" dentro de aspas não conta).
fn tag_end(s: &str) -> Option<usize> { let mut q = None; s.char_indices().find(|(_, c)| { match q { Some(x) if x == *c => q = None, None if *c == '"' || *c == '\'' => q = Some(*c), None if *c == '>' => return true, _ => {} } false }).map(|x| x.0) }
struct Head { title: String, meta: Vec<(String, String)> }
impl Head { fn first(&self, l: &[&str]) -> String { l.iter().find_map(|k| self.meta.iter().find(|m| m.0 == *k && !m.1.is_empty())).map(|m| m.1.clone()).unwrap_or_default() } }
fn read(html: &str) -> Head {
    let low = html.to_ascii_lowercase();   // mesmo tamanho: as posições servem para os dois
    let mut h = Head { title: String::new(), meta: vec![] };
    for (i, _) in low.match_indices("<meta") {
        let Some(end) = tag_end(&html[i..]) else { break };
        let a = attrs(&html[i + 5..i + end]);
        let val = |n: &str| a.iter().find(|x| x.0 == n).map(|x| x.1);
        if let (Some(k), Some(v)) = (val("property").or(val("name")), val("content")) { let k = k.to_lowercase(); if !h.meta.iter().any(|m| m.0 == k) { h.meta.push((k, decode(v))); } }
    }
    if let Some(t) = low.find("<title").and_then(|i| { let a = i + html[i..].find('>')? + 1; Some(&html[a..a + html[a..].find('<')?]) }) { h.title = decode(t); }
    h
}
fn text(b: &[u8], kind: &str) -> String {
    let start = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_lowercase();
    let set = [kind, &start].iter().find_map(|s| s.split_once("charset=").map(|x| x.1.trim_start_matches(['"', '\'']).to_string())).unwrap_or_default();
    // Página antiga em português: cada byte é uma letra.
    if ["iso-8859-1", "windows-1252", "latin1"].iter().any(|n| set.starts_with(n)) { return b.iter().map(|b| *b as char).collect(); }
    String::from_utf8_lossy(b).into_owned()
}

pub async fn preview(raw: &str) -> Option<Preview> {
    if raw.len() > 2000 { return None; }
    let (u, _) = safe(raw).await?;
    let host = u.host.trim_start_matches("www.").to_string();
    // YouTube: o resumo dele traz título e canal sem baixar a página inteira.
    if ["youtube.com", "youtu.be"].contains(&host.trim_start_matches("m.").trim_start_matches("music.")) {
        if let Some(r) = get(&format!("https://www.youtube.com/oembed?format=json&url={}", http::encode(raw)), 64 << 10, "application/json").await {
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            if let Some(t) = v["title"].as_str() {
                let image = match v["thumbnail_url"].as_str() { Some(i) => thumb(i).await, None => None };
                return Some(Preview { url: raw.into(), site: "YouTube".into(), title: cut(&decode(t), 200), desc: cut(&decode(v["author_name"].as_str().unwrap_or("")), 300), image, big: true });
            }
        }
    }
    let r = get(raw, HTML_MAX.max(IMAGE_MAX), "text/html,application/xhtml+xml,image/*;q=0.8,*/*;q=0.5").await?;
    let site = r.url.host.trim_start_matches("www.").to_string();
    if r.kind.starts_with("image/") {   // link direto para uma imagem: o cartão é ela mesma
        if r.body.len() >= IMAGE_MAX { return None; }
        return Some(Preview { url: raw.into(), site, title: String::new(), desc: String::new(), image: Some(small(r.body).await?), big: true });
    }
    if !r.kind.contains("html") { return None; }
    let h = read(&text(&r.body[..r.body.len().min(HTML_MAX)], &r.kind));
    let title = Some(h.first(&["og:title", "twitter:title"])).filter(|t| !t.is_empty()).unwrap_or(h.title.clone());
    let image = h.first(&["og:image:secure_url", "og:image", "og:image:url", "twitter:image", "twitter:image:src"]);
    if title.is_empty() && image.is_empty() { return None; }
    let big = h.first(&["twitter:card"]).to_lowercase().contains("summary_large_image") || h.first(&["og:type"]) == "video.other";
    let named = h.first(&["og:site_name"]);
    Some(Preview {
        url: raw.into(), site: if named.is_empty() { site } else { cut(&named, 80) }, title: cut(&title, 200), desc: cut(&h.first(&["og:description", "twitter:description", "description"]), 300),
        image: if image.is_empty() { None } else { thumb(&join(&r.url, &image)).await }, big,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_home_network() {
        for ip in ["127.0.0.1", "10.0.0.1", "192.168.0.1", "172.16.0.1", "172.31.255.1", "169.254.1.1", "100.64.0.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "::1", "::", "fc00::1", "fd12::1", "fe80::1", "ff02::1", "::ffff:192.168.0.1", "::ffff:127.0.0.1", "64:ff9b::7f00:1", "2002:c0a8:1::"] { assert!(private(ip.parse().unwrap()), "{ip}"); }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "192.169.0.1", "2800:3f0:4001::1", "::ffff:8.8.8.8", "2606:4700::1111"] { assert!(!private(ip.parse().unwrap()), "{ip}"); }
    }
    #[tokio::test]
    async fn refuses_addresses() {
        for u in ["http://127.0.0.1:80/", "http://localhost/", "http://a.localhost/", "http://impressora.local/", "http://[::1]/", "http://[::ffff:10.0.0.1]/", "http://2130706433/", "http://0x7f.1/", "http://127.1/", "ftp://example.com/", "file:///c:/", "http://u:p@8.8.8.8/", "http://8.8.8.8@127.0.0.1/", "http://127.0.0.1\\@8.8.8.8/", "http://localtest.me/", "javascript:alert(1)", "http://localhost./"] { assert!(safe(u).await.is_none(), "{u}"); }
        assert!(safe("http://8.8.8.8/a b?c=ç").await.is_some_and(|x| x.0.path == "/a%20b?c=%C3%A7"));
    }
    #[test]
    fn reads_page() {
        let h = read("<html><head><title>Oi &amp; tchau\n x</title><META content='It\"s > 1' property=\"og:title\"/><meta name=description content=\"d'água &#39;x&#x27;\"><meta property=og:image content=/a.png>");
        assert_eq!((h.title.as_str(), h.first(&["og:title"]).as_str(), h.first(&["description"]).as_str(), h.first(&["og:image"]).as_str()), ("Oi & tchau x", "It\"s > 1", "d'água 'x'", "/a.png"));
        let u = http::url("https://a.com/b/c.html?x=1").unwrap();
        for (a, b) in [("/i.png", "https://a.com/i.png"), ("i.png", "https://a.com/b/i.png"), ("//c.com/i", "https://c.com/i"), ("http://z.com", "http://z.com"), ("?q", "https://a.com/b/c.html?q")] { assert_eq!(join(&u, a), b); }
        assert_eq!(decode("Not&iacute;cia &Ccedil;&atilde;o &x; &ndash; &;"), "Notícia Ção &x; – &;");
        assert_eq!(puny("notícias.com.br").as_deref(), Some("xn--notcias-9ya.com.br"));
    }
    /// Com a internet de verdade: cargo test --features teste links -- --ignored
    #[tokio::test]
    #[ignore]
    async fn real_sites() {
        for u in ["https://www.youtube.com/watch?v=dQw4w9WgXcQ", "https://github.com/rust-lang/rust", "https://pt.wikipedia.org/wiki/Brasil"] {
            let t = std::time::Instant::now();
            let p = preview(u).await.expect(u);
            println!("{} | {} | {} | imagem {:?} grande {} | {} ms", p.site, p.title, p.desc.chars().take(50).collect::<String>(), p.image.map(|i| (i.w, i.h)), p.big, t.elapsed().as_millis());
        }
    }
}
