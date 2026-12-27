//! O mínimo de STUN para descobrir o meu endereço visto de fora (candidato "srflx").
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
pub const SERVERS: [&str; 2] = ["stun.cloudflare.com:3478", "stun.l.google.com:19302"];

pub fn request(id: &[u8; 12]) -> [u8; 20] {
    let mut m = [0u8; 20];
    m[1] = 1;   // Binding Request, sem atributos
    m[4..8].copy_from_slice(&COOKIE);
    m[8..].copy_from_slice(id);
    m
}

/// Resposta ao pedido `id`? Devolve o meu endereço público.
pub fn response(m: &[u8], id: &[u8; 12]) -> Option<SocketAddr> {
    if m.len() < 20 || m[..2] != [1, 1] || m[4..8] != COOKIE || &m[8..20] != id {
        return None;
    }
    let mut at = 20;
    let mut plain = None;
    while at + 4 <= m.len() {
        let kind = u16::from_be_bytes([m[at], m[at + 1]]);
        let len = u16::from_be_bytes([m[at + 2], m[at + 3]]) as usize;
        let v = m.get(at + 4..at + 4 + len)?;
        if (kind == 0x20 || kind == 1) && len >= 8 {
            let xor = kind == 0x20;
            let mask: Vec<u8> = if xor { m[4..20].to_vec() } else { vec![0; 16] };
            let port = u16::from_be_bytes([v[2] ^ mask[0], v[3] ^ mask[1]]);
            let ip = match (v[1], len) {
                (1, 8..) => IpAddr::V4(Ipv4Addr::new(v[4] ^ mask[0], v[5] ^ mask[1], v[6] ^ mask[2], v[7] ^ mask[3])),
                (2, 20..) => IpAddr::V6(Ipv6Addr::from(std::array::from_fn::<u8, 16, _>(|i| v[4 + i] ^ mask[i]))),
                _ => return None,
            };
            if xor {
                return Some(SocketAddr::new(ip, port));
            }
            plain = Some(SocketAddr::new(ip, port));
        }
        at += 4 + len.next_multiple_of(4);
    }
    plain
}
