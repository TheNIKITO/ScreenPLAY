//! Pedidos HTTPS simples (contas do Firebase, chaves do Google, prévia de links), com o TLS do Windows.
use super::{Error, Res};
use std::{net::SocketAddr, time::Duration};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, net::TcpStream, time::timeout};

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub struct Reply { pub status: u16, pub headers: Vec<(String, String)>, pub body: Vec<u8> }
impl Reply {
    pub fn header(&self, k: &str) -> Option<&str> { self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()) }
    pub fn json(&self) -> serde_json::Value { serde_json::from_slice(&self.body).unwrap_or_default() }
}
pub struct Url { pub tls: bool, pub host: String, pub port: u16, pub path: String }
pub fn url(u: &str) -> Option<Url> {
    let (scheme, rest) = u.split_once("://")?;
    let tls = match scheme.to_ascii_lowercase().as_str() { "https" => true, "http" => false, _ => return None };
    let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(cut);
    let host = host.rsplit('@').next()?;
    let (host, port) = match host.rsplit_once(':') { Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, p.parse().ok()?), _ => (host, if tls { 443 } else { 80 }) };
    let path = path.split('#').next().unwrap_or("");
    Some(Url { tls, host: host.into(), port, path: if path.starts_with('/') { path.into() } else { format!("/{path}") } })
}

fn net(e: impl ToString) -> Error { Error::new("rede", e) }
/// Tenta os endereços do servidor com um tiquinho de diferença e fica com o primeiro que atender: um IPv6 quebrado
/// (comum em roteador de casa) não trava o app.
pub async fn dial(host: &str, port: u16) -> std::io::Result<TcpStream> { let l: Vec<_> = tokio::net::lookup_host((host, port)).await?.collect(); dial_any(&l).await }
async fn dial_any(l: &[SocketAddr]) -> std::io::Result<TcpStream> {
    let (v6, v4): (Vec<_>, Vec<_>) = l.iter().copied().partition(SocketAddr::is_ipv6);
    let (mut v6, mut v4, mut all) = (v6.into_iter(), v4.into_iter(), vec![]);
    loop { let (a, b) = (v6.next(), v4.next()); if a.is_none() && b.is_none() { break; } all.extend(a); all.extend(b); }
    let (mut next, mut set) = (all.into_iter().take(6), tokio::task::JoinSet::new());
    let mut last = std::io::Error::from(std::io::ErrorKind::NotFound);
    loop {   // o próximo entra quando o anterior falha ou passa de 250 ms
        match next.next() { Some(a) => { set.spawn(TcpStream::connect(a)); } None if set.is_empty() => return Err(last), None => {} }
        let more = next.len() > 0;
        tokio::select! {
            r = set.join_next() => match r { Some(Ok(Ok(s))) => return Ok(s), Some(Ok(Err(e))) => last = e, _ => {} },
            _ = tokio::time::sleep(Duration::from_millis(250)), if more => {}
        }
    }
}
/// Abre a conexão (com TLS se for https). `alpn` = protocolos oferecidos.
pub async fn open(host: &str, port: u16, tls: bool, alpn: &[&str]) -> Res<Box<dyn Io>> {
    let tcp = timeout(Duration::from_secs(10), dial(host, port)).await.map_err(|_| net("tempo esgotado"))?.map_err(net)?;
    wrap(tcp, host, tls, alpn).await
}
async fn wrap(tcp: TcpStream, host: &str, tls: bool, alpn: &[&str]) -> Res<Box<dyn Io>> {
    let _ = tcp.set_nodelay(true);
    if !tls { return Ok(Box::new(tcp)); }
    let mut b = native_tls::TlsConnector::builder();
    if !alpn.is_empty() { b.request_alpns(alpn); }
    let c = tokio_native_tls::TlsConnector::from(b.build().map_err(net)?);
    Ok(Box::new(timeout(Duration::from_secs(10), c.connect(host, tcp)).await.map_err(|_| net("tempo esgotado"))?.map_err(net)?))
}

/// Um pedido só (fecha no fim). `max` = tamanho máximo da resposta (o que passar é cortado).
pub async fn request(method: &str, u: &str, headers: &[(&str, &str)], body: &[u8], max: usize, limit: Duration) -> Res<Reply> {
    send(method, &url(u).ok_or_else(|| net("endereço inválido"))?, None, headers, body, max, limit).await
}
/// Busca uma página ligando só nestes endereços (quem chama já conferiu cada um).
pub async fn get_at(u: &Url, to: &[SocketAddr], headers: &[(&str, &str)], max: usize, limit: Duration) -> Res<Reply> { send("GET", u, Some(to), headers, &[], max, limit).await }
async fn send(method: &str, u: &Url, to: Option<&[SocketAddr]>, headers: &[(&str, &str)], body: &[u8], max: usize, limit: Duration) -> Res<Reply> {
    timeout(limit, async {
        let mut io = match to { Some(l) => wrap(dial_any(l).await.map_err(net)?, &u.host, u.tls, &[]).await?, None => open(&u.host, u.port, u.tls, &[]).await? };
        let port = if u.port == if u.tls { 443 } else { 80 } { String::new() } else { format!(":{}", u.port) };
        let mut head = format!("{method} {} HTTP/1.1\r\nHost: {}{port}\r\nConnection: close\r\nAccept-Encoding: identity\r\n", u.path, u.host);
        if !body.is_empty() || method == "POST" { head += &format!("Content-Length: {}\r\n", body.len()); }
        for (k, v) in headers { head += &format!("{k}: {v}\r\n"); }
        head += "\r\n";
        io.write_all(head.as_bytes()).await.map_err(net)?;
        io.write_all(body).await.map_err(net)?;
        let mut buf = Vec::with_capacity(4096);
        let end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i; }
            if buf.len() > 64 * 1024 || io.read_buf(&mut buf).await.map_err(net)? == 0 { return Err(net("resposta estranha")); }
        };
        let text = String::from_utf8_lossy(&buf[..end]).into_owned();
        let mut lines = text.split("\r\n");
        let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|s| s.parse().ok()).ok_or_else(|| net("resposta estranha"))?;
        let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().into(), v.trim().into()))).collect();
        let mut r = Reply { status, headers, body: buf.split_off(end + 4) };
        let chunked = r.header("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let len: Option<usize> = if chunked { None } else { r.header("content-length").and_then(|v| v.parse().ok()) };
        if status == 204 || status == 304 || method == "HEAD" { r.body.clear(); return Ok(r); }
        while r.body.len() < len.unwrap_or(usize::MAX).min(max) {
            if chunked && finished(&r.body) { break; }
            match io.read_buf(&mut r.body).await { Ok(0) => break, Ok(_) => {} Err(e) if r.body.is_empty() => return Err(net(e)), Err(_) => break }   // alguns sites fecham o TLS sem avisar
        }
        if chunked { r.body = unchunk(&r.body); }
        if let Some(l) = len { r.body.truncate(l); }
        r.body.truncate(max);
        Ok(r)
    }).await.map_err(|_| net("tempo esgotado"))?
}
fn finished(b: &[u8]) -> bool { b.ends_with(b"0\r\n\r\n") && { let mut i = 0; loop { let Some(e) = b[i..].windows(2).position(|w| w == b"\r\n") else { break false }; let n = size(&b[i..i + e]); if n == Some(0) { break true } let Some(n) = n else { break false }; i += e + 2 + n + 2; if i >= b.len() { break false } } } }
fn size(line: &[u8]) -> Option<usize> { usize::from_str_radix(std::str::from_utf8(line).ok()?.split(';').next()?.trim(), 16).ok() }
fn unchunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    while let Some(e) = b.windows(2).position(|w| w == b"\r\n") {
        let Some(n) = size(&b[..e]).filter(|n| *n > 0) else { break };
        let data = &b[e + 2..];
        out.extend(&data[..n.min(data.len())]);
        if data.len() < n + 2 { break; }
        b = &data[n + 2..];
    }
    out
}
pub async fn post_json(u: &str, body: &serde_json::Value, headers: &[(&str, &str)]) -> Res<Reply> {
    let mut h = vec![("Content-Type", "application/json")];
    h.extend(headers);
    request("POST", u, &h, body.to_string().as_bytes(), 1 << 20, Duration::from_secs(20)).await
}
pub fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
