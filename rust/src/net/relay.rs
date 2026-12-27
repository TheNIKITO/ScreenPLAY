//! Senha do servidor de ajuda (relé): vem do mesmo serviço da versão atual, na Cloudflare, só para quem está na conta.
use super::{stun, turn::{Got, Turn}};
use crate::fb::{auth::Auth, http};
use std::{net::SocketAddr, sync::{Arc, OnceLock}, time::{Duration, Instant}};
use tokio::sync::Mutex;

#[derive(Clone, Debug)]
pub struct Pass { pub host: String, pub user: String, pub pass: String }
struct Kept { got: Result<Pass, String>, until: Instant }

static AUTH: OnceLock<Arc<Auth>> = OnceLock::new();
/// Uma vez, quando o app abre: de quem é a conta.
pub fn init(auth: &Arc<Auth>) { let _ = AUTH.set(auth.clone()); }
/// Nos testes (conta de mentira) nunca fala com o serviço de verdade.
fn service() -> Option<String> {
    #[cfg(feature = "teste")]
    { if let Ok(u) = std::env::var("SP_RELE") { return Some(u); } if crate::fb::fake().is_some() { return None; } }
    Some("https://screenplay-turn.streamplay-pix.workers.dev/".into())
}

/// A senha vale 48 h e é reaproveitada por metade disso; se o serviço falhar, só tenta de novo depois de 1 minuto.
pub async fn pass(fresh: bool) -> Result<Pass, String> {
    static KEPT: Mutex<Option<Kept>> = Mutex::const_new(None);
    let mut kept = KEPT.lock().await;   // quem chegar junto espera o mesmo pedido
    if let Some(k) = kept.as_ref().filter(|k| !fresh && Instant::now() < k.until) { return k.got.clone(); }
    let (got, secs) = match ask().await { Ok((p, ttl)) => (Ok(p), (ttl / 2).max(600)), Err(e) => { crate::log(&format!("[ajuda] {e}")); (Err(e), 60) } };
    *kept = Some(Kept { got: got.clone(), until: Instant::now() + Duration::from_secs(secs) });
    got
}
async fn ask() -> Result<(Pass, u64), String> {
    let url = service().ok_or("desligado nos testes")?;
    let token = match AUTH.get() { Some(a) => a.token().await.map_err(|e| e.code)?, None if cfg!(feature = "teste") => String::new(), None => return Err("sem conta".into()) };
    let r = http::request("GET", &url, &[("Authorization", &format!("Bearer {token}"))], b"", 1 << 16, Duration::from_secs(6)).await.map_err(|_| "o serviço não respondeu".to_string())?;
    if r.status != 200 { return Err(format!("o serviço respondeu {}", r.status)); }
    let v = r.json();
    for s in v["iceServers"].as_array().into_iter().flatten() {
        let urls: Vec<&str> = match &s["urls"] { serde_json::Value::String(u) => vec![u], l => l.as_array().into_iter().flatten().filter_map(|u| u.as_str()).collect() };
        // turn:servidor:porta?transport=udp (a ligação é toda por UDP)
        let Some(host) = urls.iter().filter(|u| !u.contains("transport=tcp")).find_map(|u| u.strip_prefix("turn:")).map(|u| u.split('?').next().unwrap_or(u)) else { continue };
        let (Some(user), Some(pass)) = (s["username"].as_str(), s["credential"].as_str()) else { continue };
        let host = if host.contains(':') { host.to_string() } else { format!("{host}:3478") };
        return Ok((Pass { host, user: user.into(), pass: pass.into() }, v["ttl"].as_u64().unwrap_or(0)));
    }
    Err("o serviço veio vazio".into())
}
/// Servidor e senha, prontos para usar.
pub async fn server() -> Option<(SocketAddr, Pass)> {
    let p = pass(false).await.ok()?;
    let to = tokio::net::lookup_host(&p.host).await.ok()?.find(|a| a.is_ipv4())?;
    Some((to, p))
}

/// Para o botão "Testar conexão": (endereços vistos de fora por dois servidores, relé funcionou?).
pub async fn test() -> Option<(Vec<SocketAddr>, Result<(), String>)> {
    let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let mut to = vec![];
    for name in stun::SERVERS {
        let Ok(mut l) = tokio::net::lookup_host(name).await else { continue };
        if let Some(a) = l.find(|a| a.is_ipv4()) { let mut id = [0u8; 12]; crate::util::random(&mut id); to.push((a, id, None)); }
    }
    if to.is_empty() { return None; }
    let help = async {
        let p = pass(true).await?;
        let to = tokio::net::lookup_host(&p.host).await.ok().and_then(|mut l| l.find(|a| a.is_ipv4())).ok_or("não achei o servidor")?;
        let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
        let mut t = Turn::new(to, &p.user, &p.pass, Instant::now());
        let (mut buf, end) = ([0u8; 1500], Instant::now() + Duration::from_secs(6));
        while !t.dead && Instant::now() < end {
            while let Some(m) = t.poll(Instant::now()) { let _ = s.send_to(&m, to).await; }
            let Ok(Ok((n, _))) = tokio::time::timeout(Duration::from_millis(200), s.recv_from(&mut buf)).await else { continue };
            if let Got::Ready(_) = t.input(&buf[..n], Instant::now()) { if let Some(m) = t.bye() { let _ = s.send_to(&m, to).await; } return Ok(()); }
        }
        Err(if t.dead { "o servidor recusou".to_string() } else { "o servidor não respondeu".to_string() })
    };
    let direct = async {
        let mut buf = [0u8; 1500];
        for _ in 0..4 {
            for (a, id, got) in &to { if got.is_none() { let _ = s.send_to(&stun::request(id), a).await; } }
            let end = tokio::time::Instant::now() + Duration::from_millis(900);
            while to.iter().any(|x| x.2.is_none()) {
                let Ok(Ok((n, _))) = tokio::time::timeout_at(end, s.recv_from(&mut buf)).await else { break };
                for (_, id, got) in &mut to { if let Some(a) = stun::response(&buf[..n], id) { *got = Some(a); } }
            }
            if to.iter().all(|x| x.2.is_some()) { break; }
        }
        to.iter().filter_map(|x| x.2).collect()
    };
    Some(tokio::join!(direct, help))
}
