//! Credencial (ID token) das contas: confere a assinatura do Google. Quem cuida da sala usa o nome que está DENTRO
//! dela, então ninguém entra com o nome de outro.
use super::{PROJECT, fake, http};
use serde_json::Value;
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
use windows::Win32::Security::Cryptography::*;

const JWKS: &str = "https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount.com";

pub fn b64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut acc, mut n) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes() {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' | b'\r' | b'\n' => continue, _ => return None };
        acc = acc << 6 | v as u32; n += 6;
        if n >= 8 { n -= 8; out.push((acc >> n) as u8); }
    }
    Some(out)
}
pub fn to_b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { s.push(if i > c.len() { '=' } else { A[(v >> (18 - 6 * i) & 63) as usize] as char }); }
    }
    s
}
pub fn sha256(data: &[u8]) -> [u8; 32] { let mut h = [0; 32]; let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut h) }; h }

/// O miolo da credencial, sem conferir nada (serve para a minha própria conta).
pub fn claims(token: &str) -> Option<Value> { serde_json::from_slice(&b64(token.split('.').nth(1)?)?).ok() }

fn rsa_ok(n: &[u8], e: &[u8], hash: &[u8; 32], sig: &[u8]) -> bool {
    let n = &n[n.iter().position(|b| *b != 0).unwrap_or(0)..];
    let mut blob = Vec::new();
    for v in [BCRYPT_RSAPUBLIC_MAGIC.0, n.len() as u32 * 8, e.len() as u32, n.len() as u32, 0, 0] { blob.extend(v.to_le_bytes()); }
    blob.extend(e); blob.extend(n);
    unsafe {
        let mut key = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, None, BCRYPT_RSAPUBLIC_BLOB, &mut key, &blob, 0).is_err() { return false; }
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let ok = BCryptVerifySignature(key, Some(&pad as *const _ as _), hash, sig, BCRYPT_PAD_PKCS1).is_ok();
        let _ = BCryptDestroyKey(key);
        ok
    }
}

struct Keys { at: Instant, by: HashMap<String, (Vec<u8>, Vec<u8>)> }
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
/// Já deixa as chaves do Google à mão (quem vai cuidar de uma sala chama ao entrar, para conferir as pessoas sem esperar).
/// Devolve quantas são; 0 = não deu para baixar.
pub async fn warm() -> usize { key("").await; KEYS.lock().unwrap().as_ref().map_or(0, |k| k.by.len()) }
async fn key(kid: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    if let Some(k) = &*KEYS.lock().unwrap() {
        if k.at.elapsed() < Duration::from_secs(3600) { if let Some(v) = k.by.get(kid) { return Some(v.clone()); } }
        if k.at.elapsed() < Duration::from_secs(60) { return None; }   // chave inventada não me faz baixar tudo de novo a cada tentativa
    }
    let u = match fake() { Some((h, p, _)) => format!("http://{h}:{p}/jwks"), None => JWKS.into() };
    let r = http::request("GET", &u, &[], &[], 1 << 20, Duration::from_secs(10)).await.ok()?.json();
    let by: HashMap<_, _> = r["keys"].as_array()?.iter().filter_map(|k| Some((k["kid"].as_str()?.to_string(), (b64(k["n"].as_str()?)?, b64(k["e"].as_str()?)?)))).collect();
    let found = by.get(kid).cloned();
    *KEYS.lock().unwrap() = Some(Keys { at: Instant::now(), by });
    found
}

pub struct Who { pub uid: String, pub name: String }
/// Confere tudo: projeto, validade e assinatura. `None` = não aceita.
pub async fn verify(token: &str) -> Option<Who> {
    let mut p = token.split('.');
    let (h, c, s) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some() { return None; }
    if cfg!(feature = "teste") && h == "mock" {   // contas de mentira das cópias de teste em Electron: mock.<uid>.<nome>
        return Some(Who { uid: c.into(), name: crate::util::unescape(s) });
    }
    let head: Value = serde_json::from_slice(&b64(h)?).ok()?;
    let c: Value = serde_json::from_slice(&b64(c)?).ok()?;
    let now = crate::util::now_ms() / 1000;
    if c["aud"] != PROJECT || c["iss"] != format!("https://securetoken.google.com/{PROJECT}") { return None; }
    let uid = c["sub"].as_str().filter(|s| !s.is_empty())?;
    if c["exp"].as_i64()? < now - 60 || c["iat"].as_i64().unwrap_or(0) > now + 300 { return None; }
    if head["alg"] != "RS256" { return None; }
    let (n, e) = key(head["kid"].as_str()?).await?;
    let signed = &token.as_bytes()[..token.rfind('.')?];
    if !rsa_ok(&n, &e, &sha256(signed), &b64(s)?) { return None; }
    Some(Who { uid: uid.into(), name: c["name"].as_str().unwrap_or("").into() })
}
