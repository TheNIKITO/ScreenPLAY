//! Endereço emprestado no servidor de ajuda (TURN), para quando a internet de alguém não deixa ligar direto.
//! Aqui ficam só as contas e os recados: quem manda e recebe os pacotes é a ligação (`rtc.rs`), pelo socket dela.
use std::{net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr}, time::{Duration, Instant}};
use windows::Win32::Security::Cryptography::{BCRYPT_ALG_HANDLE, BCRYPT_HMAC_SHA1_ALG_HANDLE, BCRYPT_MD5_ALG_HANDLE, BCryptHash};

const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
const ALLOCATE: u16 = 3;
const REFRESH: u16 = 4;
const CHANNEL: u16 = 9;
const DATA: u16 = 0x17;
const TRIES: u32 = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What { Allocate, Refresh, Channel(u16) }
struct Ask { id: [u8; 12], what: What, next: Instant, tries: u32 }
struct Channel { peer: SocketAddr, open: bool, again: Instant }

pub struct Turn {
    pub server: SocketAddr,
    user: String, pass: String,
    realm: Vec<u8>, nonce: Vec<u8>, key: Option<[u8; 16]>,
    asks: Vec<Ask>,
    /// Canal n = 0x4000 + posição: cada amigo (endereço) tem o seu, com só 4 bytes a mais por pacote.
    channels: Vec<Channel>,
    refresh: Option<Instant>,
    /// O endereço emprestado, quando já veio.
    pub addr: Option<SocketAddr>,
    /// Não deu (senha recusada, servidor não responde).
    pub dead: bool,
}
pub enum Got<'a> { Nothing, /** ganhei o endereço emprestado */ Ready(SocketAddr), /** pacote que um amigo mandou para ele */ Data(SocketAddr, &'a [u8]) }

fn hash<const N: usize>(alg: BCRYPT_ALG_HANDLE, key: Option<&[u8]>, data: &[u8]) -> [u8; N] { let mut h = [0; N]; let _ = unsafe { BCryptHash(alg, key, data, &mut h) }; h }
fn new_id() -> [u8; 12] { let mut b = [0; 12]; crate::util::random(&mut b); b }
fn put(m: &mut Vec<u8>, kind: u16, v: &[u8]) { m.extend(kind.to_be_bytes()); m.extend((v.len() as u16).to_be_bytes()); m.extend(v); m.resize(m.len().next_multiple_of(4), 0); }
/// Endereço embaralhado com o cabeçalho, como o STUN manda.
fn xor(a: SocketAddr, id: &[u8; 12]) -> Vec<u8> {
    let mut mask = COOKIE.to_vec();
    mask.extend(id);
    let mut v = vec![0, if a.is_ipv4() { 1 } else { 2 }];
    v.extend(a.port().to_be_bytes().iter().zip(&mask).map(|(x, y)| x ^ y));
    match a.ip() { IpAddr::V4(i) => v.extend(i.octets().iter().zip(&mask).map(|(x, y)| x ^ y)), IpAddr::V6(i) => v.extend(i.octets().iter().zip(&mask).map(|(x, y)| x ^ y)) }
    v
}
fn unxor(v: &[u8], head: &[u8]) -> Option<SocketAddr> {
    if v.len() < 8 { return None; }
    let port = u16::from_be_bytes([v[2] ^ head[4], v[3] ^ head[5]]);
    let ip = if v[1] == 1 { IpAddr::V4(Ipv4Addr::from(std::array::from_fn::<u8, 4, _>(|i| v[4 + i] ^ head[4 + i]))) } else if v.len() >= 20 { IpAddr::V6(Ipv6Addr::from(std::array::from_fn::<u8, 16, _>(|i| v[4 + i] ^ head[4 + i]))) } else { return None };
    Some(SocketAddr::new(ip, port))
}
fn attr(m: &[u8], want: u16) -> Option<&[u8]> {
    let mut at = 20;
    while at + 4 <= m.len() {
        let (kind, len) = (u16::from_be_bytes([m[at], m[at + 1]]), u16::from_be_bytes([m[at + 2], m[at + 3]]) as usize);
        let v = m.get(at + 4..at + 4 + len)?;
        if kind == want { return Some(v); }
        at += 4 + len.next_multiple_of(4);
    }
    None
}

impl Turn {
    pub fn new(server: SocketAddr, user: &str, pass: &str, now: Instant) -> Turn {
        let mut t = Turn { server, user: user.into(), pass: pass.into(), realm: vec![], nonce: vec![], key: None, asks: vec![], channels: vec![], refresh: None, addr: None, dead: false };
        t.ask(What::Allocate, now);
        t
    }
    fn ask(&mut self, what: What, now: Instant) { if !self.asks.iter().any(|a| a.what == what) { self.asks.push(Ask { id: new_id(), what, next: now, tries: 0 }); } }
    /// Monta um recado; com a senha já conhecida, assinado.
    fn build(&self, kind: u16, id: &[u8; 12], attrs: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut m = kind.to_be_bytes().to_vec();
        m.extend([0, 0]);
        m.extend(COOKIE);
        m.extend(id);
        for (k, v) in attrs { put(&mut m, *k, v); }
        if let Some(key) = &self.key {
            for (k, v) in [(6, self.user.as_bytes()), (0x14, &self.realm[..]), (0x15, &self.nonce[..])] { put(&mut m, k, v); }
            let len = (m.len() - 20 + 24) as u16;   // a assinatura conta no tamanho
            m[2..4].copy_from_slice(&len.to_be_bytes());
            let sign: [u8; 20] = hash(BCRYPT_HMAC_SHA1_ALG_HANDLE, Some(key), &m);
            put(&mut m, 8, &sign);
        }
        let len = (m.len() - 20) as u16;
        m[2..4].copy_from_slice(&len.to_be_bytes());
        m
    }
    /// Próximo recado para o servidor (chamar até dar `None`).
    pub fn poll(&mut self, now: Instant) -> Option<Vec<u8>> {
        if self.dead { return None; }
        if self.refresh.is_some_and(|t| t <= now) { self.refresh = Some(now + Duration::from_secs(240)); self.ask(What::Refresh, now); }
        let old: Vec<u16> = self.channels.iter().enumerate().filter(|(_, c)| c.open && c.again <= now).map(|(i, _)| i as u16).collect();
        for i in old { self.channels[i as usize].again = now + Duration::from_secs(240); self.ask(What::Channel(i), now); }
        let i = self.asks.iter().position(|a| a.next <= now)?;
        if self.asks[i].tries >= TRIES {   // ninguém respondeu
            match self.asks.remove(i).what { What::Channel(_) => {} _ => self.dead = true }
            return self.poll(now);
        }
        let a = &mut self.asks[i];
        a.next = now + Duration::from_millis(400 << a.tries.min(3));
        a.tries += 1;
        let (id, what) = (a.id, a.what);
        Some(match what {
            What::Allocate => self.build(ALLOCATE, &id, &[(0x19, vec![17, 0, 0, 0])]),   // quero UDP
            What::Refresh => self.build(REFRESH, &id, &[(0x0d, 600u32.to_be_bytes().to_vec())]),
            What::Channel(n) => { let c = &self.channels[n as usize]; self.build(CHANNEL, &id, &[(0x0c, [(0x4000 + n).to_be_bytes(), [0, 0]].concat()), (0x12, xor(c.peer, &id))]) }
        })
    }
    /// Quando chamar `poll` de novo.
    pub fn due(&self) -> Option<Instant> {
        if self.dead { return None; }
        self.asks.iter().map(|a| a.next).chain(self.refresh).chain(self.channels.iter().filter(|c| c.open).map(|c| c.again)).min()
    }
    /// Pacote saindo do endereço emprestado para um amigo. `None` = o canal ainda está abrindo (a ligação tenta de novo sozinha).
    pub fn wrap(&mut self, to: SocketAddr, data: &[u8], now: Instant) -> Option<Vec<u8>> {
        self.addr?;
        let Some(i) = self.channels.iter().position(|c| c.peer == to) else {
            if self.channels.len() < 200 { self.channels.push(Channel { peer: to, open: false, again: now }); self.ask(What::Channel(self.channels.len() as u16 - 1), now); }
            return None;
        };
        if !self.channels[i].open { self.ask(What::Channel(i as u16), now); return None; }
        let mut m = Vec::with_capacity(data.len() + 4);
        m.extend((0x4000 + i as u16).to_be_bytes());
        m.extend((data.len() as u16).to_be_bytes());
        m.extend(data);
        Some(m)
    }
    /// Pacote que chegou do servidor.
    pub fn input<'a>(&mut self, m: &'a [u8], now: Instant) -> Got<'a> {
        if m.len() < 4 { return Got::Nothing; }
        if m[0] & 0xc0 == 0x40 {
            let (n, len) = (u16::from_be_bytes([m[0], m[1]]) - 0x4000, u16::from_be_bytes([m[2], m[3]]) as usize);
            return match (self.channels.get(n as usize), m.get(4..4 + len)) { (Some(c), Some(d)) => Got::Data(c.peer, d), _ => Got::Nothing };
        }
        if m.len() < 20 || m[4..8] != COOKIE { return Got::Nothing; }
        let kind = u16::from_be_bytes([m[0], m[1]]);
        if kind == DATA { return match (attr(m, 0x12).and_then(|v| unxor(v, m)), attr(m, 0x13)) { (Some(p), Some(d)) => Got::Data(p, d), _ => Got::Nothing }; }
        let Some(i) = self.asks.iter().position(|a| a.id == m[8..20]) else { return Got::Nothing };
        let what = self.asks[i].what;
        if kind & 0x110 == 0x110 {
            let code = attr(m, 9).filter(|v| v.len() >= 4).map_or(0, |v| v[2] as u32 * 100 + v[3] as u32);
            // Primeira vez (401) ou senha do momento vencida (438): assina com o que o servidor mandou e pede de novo.
            if (code == 401 && self.key.is_none()) || code == 438 {
                if let Some(v) = attr(m, 0x14) { self.realm = v.to_vec(); }
                if let Some(v) = attr(m, 0x15) { self.nonce = v.to_vec(); }
                self.key = Some(hash(BCRYPT_MD5_ALG_HANDLE, None, &[self.user.as_bytes(), b":", &self.realm, b":", self.pass.as_bytes()].concat()));
                let a = &mut self.asks[i];
                (a.id, a.next) = (new_id(), now);
                if code == 438 && a.tries >= TRIES { self.dead = true; }
                return Got::Nothing;
            }
            self.asks.remove(i);
            if !matches!(what, What::Channel(_)) { crate::log(&format!("[ajuda] o servidor recusou ({code})")); self.dead = true; }
            return Got::Nothing;
        }
        self.asks.remove(i);
        match what {
            What::Allocate => {
                let Some(a) = attr(m, 0x16).and_then(|v| unxor(v, m)) else { self.dead = true; return Got::Nothing };
                (self.addr, self.refresh) = (Some(a), Some(now + Duration::from_secs(240)));
                return Got::Ready(a);
            }
            What::Channel(n) => { let c = &mut self.channels[n as usize]; (c.open, c.again) = (true, now + Duration::from_secs(240)); }
            What::Refresh => {}
        }
        Got::Nothing
    }
    /// Devolve o endereço emprestado (na saída).
    pub fn bye(&self) -> Option<Vec<u8>> { self.addr?; Some(self.build(REFRESH, &new_id(), &[(0x0d, vec![0; 4])])) }
}
