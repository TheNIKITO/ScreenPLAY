//! O lado do Rust que usa o servidor de ajuda, contra o servidor de mentira (testes/apoio/rele.mjs), que o Chromium também aceita.
//! uso: rele <ip:porta do servidor> <usuário> <senha>
use screenplay::net::turn::{Got, Turn};
use std::{net::{SocketAddr, UdpSocket}, time::{Duration, Instant}};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let server: SocketAddr = a[0].parse().unwrap();
    let ip = server.ip();
    let me = UdpSocket::bind((ip, 0)).unwrap();   // eu, atrás do servidor
    let friend = UdpSocket::bind((ip, 0)).unwrap();   // o amigo, que só enxerga o endereço emprestado
    for s in [&me, &friend] { s.set_read_timeout(Some(Duration::from_millis(5))).unwrap(); }
    let mut bad = 0;
    let mut ok = |n: &str, x: bool, e: String| { if !x { bad += 1; } println!("{} {n} {e}", if x { "ok   " } else { "FALHA" }); };
    // senha errada: desiste logo, sem insistir
    let mut w = Turn::new(server, &a[1], "errada", Instant::now());
    let (mut buf, t0) = ([0u8; 2000], Instant::now());
    while !w.dead && t0.elapsed() < Duration::from_secs(3) { while let Some(m) = w.poll(Instant::now()) { me.send_to(&m, server).unwrap(); } if let Ok((n, _)) = me.recv_from(&mut buf) { w.input(&buf[..n], Instant::now()); } }
    ok("senha errada: desiste", w.dead, format!("em {} ms", t0.elapsed().as_millis()));
    // endereço emprestado
    let me = UdpSocket::bind((ip, 0)).unwrap();
    me.set_read_timeout(Some(Duration::from_millis(2))).unwrap();
    let mut t = Turn::new(server, &a[1], &a[2], Instant::now());
    let (t0, fa) = (Instant::now(), friend.local_addr().unwrap());
    let (mut sent, mut got_friend, mut got_me, mut wrong) = (0u32, 0u32, 0u32, 0u32);
    let mut lent = None;
    while t0.elapsed() < Duration::from_secs(4) && got_me < 500 {
        while let Some(m) = t.poll(Instant::now()) { me.send_to(&m, server).unwrap(); }
        if let Some(l) = lent {   // mando para o amigo; ele devolve o mesmo para o endereço emprestado
            let _: SocketAddr = l;
            let body: Vec<u8> = (0..1200).map(|i| (i as u32 + sent) as u8).collect();
            if let Some(m) = t.wrap(fa, &body, Instant::now()) { me.send_to(&m, server).unwrap(); sent += 1; }
            if let Ok((n, from)) = friend.recv_from(&mut buf) { if from == l && n == 1200 { got_friend += 1; } else { wrong += 1; } friend.send_to(&buf[..n], l).unwrap(); }
        }
        if let Ok((n, _)) = me.recv_from(&mut buf) { match t.input(&buf[..n], Instant::now()) { Got::Ready(x) => { ok("ganhei um endereço", x.port() > 0, format!("em {} ms", t0.elapsed().as_millis())); lent = Some(x); } Got::Data(p, d) => { if p == fa && d.len() == 1200 { got_me += 1; } else { wrong += 1; } } Got::Nothing => {} } }
    }
    ok("os pacotes vão e voltam inteiros", got_friend >= 500 && got_me >= 500 && wrong == 0, format!("{sent} mandados, {got_friend} no amigo, {got_me} de volta, {wrong} errados"));
    // alguém com permissão, mas por outra porta (internet que troca de porta a cada destino): chega como recado solto
    let other = UdpSocket::bind((ip, 0)).unwrap();
    other.send_to(b"oi", lent.unwrap()).unwrap();
    let (t1, mut seen) = (Instant::now(), false);
    while t1.elapsed() < Duration::from_secs(1) && !seen { if let Ok((n, _)) = me.recv_from(&mut buf) { if let Got::Data(p, d) = t.input(&buf[..n], Instant::now()) { seen = p == other.local_addr().unwrap() && d == b"oi"; } } }
    ok("aceita quem aparece por outra porta", seen, String::new());
    // renova sozinho
    let later = Instant::now() + Duration::from_secs(241);
    let mut n = 0;
    while t.poll(later).is_some() { n += 1; }
    ok("renova o endereço e o canal", n == 2, format!("{n} pedidos"));
    me.send_to(&t.bye().unwrap(), server).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    println!("falhas {bad}");
}
