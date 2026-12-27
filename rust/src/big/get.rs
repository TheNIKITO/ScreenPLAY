//! Quem baixa: pede os blocos, regula quantos pedidos ficam no ar, grava e confere. Se cair, continua de onde parou.
use super::{give::ice, *};
use crate::net::{peer::Conn, rtc::{Cmd, Ev, Handle, Kind}};
use serde_json::json;
use std::{collections::VecDeque, fs::File, io::ErrorKind, os::windows::fs::FileExt};
use tokio::sync::mpsc;

pub enum In { Ctl(Ev), Line(usize, u64, Instant, Ev), Echo(Instant, Vec<u8>), Wrote(u64, Result<(), &'static str>), Retry(usize), End(&'static str) }

const QUEUE: f64 = 50.0;       // fila que pode ficar no roteador (ms): enche a internet sem estragar o ping
const QUEUE_SHY: f64 = 20.0;   // idem com alguém transmitindo ou assistindo

fn disk_why(e: &std::io::Error) -> &'static str { if matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) { "space" } else { "disk" } }

impl Big {
    /// Mexe no download, se ele ainda é o mesmo (`None` = cancelado, ou saiu da conta).
    fn with<T>(&self, fid: &str, s: u64, f: impl FnOnce(&mut Down) -> T) -> Option<T> { self.st().downs.get_mut(fid).filter(|d| d.serial == s).map(f) }
    fn state(&self, fid: &str, s: u64, state: State, why: &'static str) {
        self.with(fid, s, |d| (d.state, d.why) = (state, why));
        self.moving(&mut self.st());
        self.paint();
    }
}

/// Baixa até o fim: se cair, espera e continua de onde parou.
pub async fn run(b: Arc<Big>, fid: String, s: u64) {
    let _ = work(&b, &fid, s).await;
    b.with(&fid, s, |d| d.running = false);
}
async fn work(b: &Arc<Big>, fid: &str, s: u64) -> Option<()> {
    let mut fails = 0u32;
    loop {
        let (got, size, name, author, from, wake) = b.with(fid, s, |d| (d.got, d.size, d.name.clone(), d.author.clone(), d.from.clone(), d.wake.clone()))?;
        let mut conn = None;
        if got < size {
            b.with(fid, s, |d| if d.state != State::Waiting { d.state = State::Connecting; });
            b.paint();
            let (why, c) = session(b, fid, s).await;
            b.with(fid, s, |d| { d.ctl = None; d.speed = 0.0; d.live = d.got; })?;
            if FINAL.contains(&why) {
                b.with(fid, s, |d| d.reset());
                forget(b, fid, s, why).await;
                b.toast(format!("“{name}”: {}", view::why(why, &author)), true, 7000, None);
                return None;
            }
            if why == "space" || why == "disk" { b.state(fid, s, State::Error, why); return None; }
            if why != "full" {
                fails = if b.with(fid, s, |d| d.got)? > got { 0 } else { fails + 1 };
                b.state(fid, s, State::Waiting, why);
                let most = if why == "offline" && !b.st().online.contains(&from) { 60_000 } else { 15_000 };   // se a pessoa abrir o app, acorda na hora
                let _ = tokio::time::timeout(Duration::from_millis((1500u64 << fails.min(10)).min(most)), wake.notified()).await;
                continue;
            }
            conn = c;
        }
        // Chegou tudo: confere com a impressão digital que está na mensagem.
        b.with(fid, s, |d| d.check = 0.0);
        b.state(fid, s, State::Checking, "");
        let r = finish(b, fid, s, conn.clone()).await;
        if let Some(c) = conn {
            if r.is_ok() { c.json(&json!({ "t": "fim" })); }
            tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(1500)).await; c.close(); });
        }
        let why = match r {
            Ok(path) => {
                b.with(fid, s, |d| d.done = true)?;
                b.state(fid, s, State::Done, "");
                b.save(&mut b.st());
                b.toast(format!("“{name}” baixado — clique para mostrar na pasta."), false, 7000, Some(path));
                return None;
            }
            Err(w) => w,
        };
        // Não bateu (ou apagaram o pedaço): baixa de novo, uma vez.
        if ["hash", "part"].contains(&why) && !b.with(fid, s, |d| std::mem::replace(&mut d.redo, true))? { continue; }
        if why == "hash" { forget(b, fid, s, "changed").await; } else { b.state(fid, s, State::Error, if why == "space" { "space" } else { "disk" }); }
        return None;
    }
}
/// Não adianta insistir: apaga o pedaço e tira das anotações (na tela o motivo continua até a pessoa tentar de novo).
async fn forget(b: &Arc<Big>, fid: &str, s: u64, why: &'static str) {
    if let Some(p) = b.with(fid, s, |d| d.part.clone()).filter(|p| disk::part_ok(p)) { block(move || std::fs::remove_file(p)).await; }
    b.state(fid, s, State::Error, why);
    b.save(&mut b.st());
}
/// Confere e põe o nome certo.
async fn finish(b: &Arc<Big>, fid: &str, s: u64, conn: Option<Conn>) -> Result<PathBuf, &'static str> {
    let Some((part, path, sha, size)) = b.with(fid, s, |d| (d.part.clone(), d.path.clone(), d.sha.clone(), d.size)) else { return Err("stop") };
    let (b2, f2, mut told) = (b.clone(), fid.to_string(), Instant::now());
    let r = block(move || -> std::io::Result<Option<PathBuf>> {
        let got = hash_file(&part, &mut |at| {
            b2.with(&f2, s, |d| d.check = at as f32 / size as f32);
            b2.paint();
            // "Ainda estou aqui" para quem mandou.
            if told.elapsed() > Duration::from_secs(3) { told = Instant::now(); if let Some(c) = &conn { c.json(&json!({ "t": "p", "done": size, "speed": 0 })); } }
        })?;
        if got != sha { return Ok(None); }
        for i in 0.. {
            match std::fs::rename(&part, &path) {
                Ok(()) => break,
                Err(e) if i < 10 && e.kind() != ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(400)),   // antivírus olhando: espera um pouco
                Err(e) => return Err(e),
            }
        }
        Ok(Some(path))
    }).await;
    match r {
        Some(Ok(Some(p))) => Ok(p),
        Some(Ok(None)) => { b.with(fid, s, |d| d.reset()); b.save(&mut b.st()); Err("hash") }
        Some(Err(e)) if e.kind() == ErrorKind::NotFound => {   // apagaram ou moveram o pedaço no meio do download: recomeça num novo
            let Some(path) = b.with(fid, s, |d| d.path.clone()) else { return Err("stop") };
            match block(move || new_part(&path)).await { Some(Ok(p)) => { b.with(fid, s, |d| { d.part = p; d.reset(); }); b.save(&mut b.st()); Err("part") } _ => Err("disk") }
        }
        Some(Err(e)) => Err(disk_why(&e)),
        None => Err("disk"),
    }
}

struct Line { handle: Handle, key: u64, open: bool, /** bloco -> hora do pedido */ out: HashMap<u64, Instant>, order: VecDeque<u64> }
/// Quantos pedidos deixar no ar. `best` = eco mais rápido que já vi (a internet sem fila); o que passar disso é fila: até o
/// limite, pede mais; acima, pede menos. No começo cresce rápido, até a primeira fila. Perda de pacotes não mexe no eco,
/// então internet ruim não faz ele frear à toa. Com alguém transmitindo ou assistindo, fica bem mais tímido.
struct Tune { n: u32, sent: HashMap<u32, Instant>, back: VecDeque<(Instant, f64)>, live: bool, crowd: bool, first: f64, best: f64, rtt: f64, /** abaixo de 2, vira intervalo entre um pedido e outro */ air: f64, /** quanto já coube sem fila */ peak: f64, ramp: bool, held: bool, next: Instant, low: Option<Instant> }
struct Get<'a> {
    b: &'a Arc<Big>, fid: &'a str, s: u64, size: u64, tx: UnboundedSender<In>, conn: Conn, ok: bool, start: Instant,
    lines: HashMap<usize, Line>, bufs: HashMap<u64, (Vec<u8>, u64)>, /** blocos pedidos em conexões que caíram */ again: VecDeque<u64>, seen: VecDeque<(Instant, u64)>,
    seg: u64, block: u64, out: usize, writing: usize, came: u64, last: Instant, told: Instant, next_ask: Instant, /** demora comum de um bloco, em ms */ usual: f64, t: Tune, file: Option<Arc<File>>, have: Vec<bool>, got: u64,
}
const fn ms(n: u64) -> Duration { Duration::from_millis(n) }

/// Uma ligação com o PC de quem mandou. "full" = chegou tudo (a ligação volta junto, para avisar quando terminar de conferir).
async fn session(b: &Arc<Big>, fid: &str, s: u64) -> (&'static str, Option<Conn>) {
    let (peer, token) = tokio::join!(b.peer(), b.db.auth.token());
    let (Some(peer), Ok(token)) = (peer, token) else { return ("net", None) };
    let Some((to, part, size, have, got)) = b.with(fid, s, |d| (format!("{PREFIX}{}", d.peer), d.part.clone(), d.size, d.have.clone(), d.got)) else { return ("stop", None) };
    let file = match block(move || File::options().write(true).open(part)).await { Some(Ok(f)) => Some(Arc::new(f)), Some(Err(e)) if e.kind() == ErrorKind::NotFound => None, _ => return ("disk", None) };
    let (tx, mut rx) = mpsc::unbounded_channel();
    if b.with(fid, s, |d| d.ctl = Some(tx.clone())).is_none() { return ("stop", None); }
    let t2 = tx.clone();
    let conn = peer.connect(&to, Arc::new(move |e| { let _ = t2.send(if let Ev::Echo(d) = e { In::Echo(Instant::now(), d) } else { In::Ctl(e) }); }));
    let now = Instant::now();
    let shy = b.limit_down();
    let t = Tune { n: 0, sent: HashMap::new(), back: VecDeque::new(), live: false, crowd: false, first: f64::INFINITY, best: f64::INFINITY, rtt: 100.0, air: if shy { 2.0 } else { 8.0 }, peak: 0.0, ramp: true, held: false, next: now, low: None };
    let mut g = Get { b, fid, s, size, tx, conn, ok: false, start: now, lines: HashMap::new(), bufs: HashMap::new(), again: VecDeque::new(), seen: VecDeque::new(), seg: 0, block: 0, out: 0, writing: 0, came: 0, last: now, told: now - ms(5000), next_ask: now, usual: 200.0, t, file, have, got };
    let why = match g.run(&mut rx, &token).await { Err(w) => w, Ok(()) => "lost" };
    for l in g.lines.values() { l.handle.send(Cmd::Close); }
    let conn = g.conn.clone();
    util::log(&format!("[arquivo grande] {why}: {} KB em {:.1} s, {} conexões, eco de {:.1} ms", g.came / 1024, g.start.elapsed().as_secs_f32(), g.lines.len(), if g.t.best.is_finite() { g.t.best } else { -1.0 }));
    if why == "full" { return (why, Some(conn)); }
    conn.close();
    // As gravações que já saíram terminam antes de outra ligação começar.
    while g.writing > 0 { match tokio::time::timeout(ms(5000), rx.recv()).await { Ok(Some(In::Wrote(n, r))) => { g.writing -= 1; if r.is_ok() { g.keep(n); } } Ok(Some(_)) => {} _ => break } }
    (why, None)
}
type Stop = Result<(), &'static str>;
impl Get<'_> {
    async fn run(&mut self, rx: &mut mpsc::UnboundedReceiver<In>, token: &str) -> Stop {
        let mut tick = tokio::time::interval(ms(50));   // 20 vezes por segundo
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let (mut ticks, mut opened) = (0u32, false);
        loop {
            let ask = (self.ok && self.t.air < 2.0 && self.next_ask > Instant::now()).then_some(self.next_ask);
            tokio::select! {
                m = rx.recv() => match m.ok_or("lost")? {
                    In::End(w) => return Err(w),
                    In::Ctl(Ev::Open) => { opened = true; let done = self.got; self.say(json!({ "t": "oi", "fid": self.fid, "token": token, "done": done })); }
                    In::Ctl(Ev::Closed(_)) => return Err(if opened { "lost" } else { "route" }),
                    In::Ctl(Ev::Data(d)) => if let Ok(v) = serde_json::from_slice(&d) { self.said(v)?; },
                    In::Ctl(_) => {}
                    In::Echo(at, d) => self.echo(at, &d),
                    In::Line(k, key, at, e) => self.line(k, key, at, e)?,
                    In::Wrote(n, r) => { self.writing -= 1; r?; self.last = Instant::now(); self.keep(n); if self.got >= self.size { return Err("full"); } self.pump(); }
                    In::Retry(k) => if !self.lines.contains_key(&k) { self.add_line(k); },
                },
                _ = tokio::time::sleep_until(ask.unwrap_or(self.start).into()), if ask.is_some() => self.pump(),
                _ = tick.tick() => {
                    let now = Instant::now();
                    if !self.ok { if now - self.start > ms(25_000) { return Err("route"); } continue; }
                    self.ping(now);
                    self.tune(now);
                    ticks += 1;
                    if ticks % 5 == 0 { self.look(now)?; }
                    self.pump();
                }
            }
        }
    }
    fn say(&self, v: Value) { self.conn.json(&v); }
    fn said(&mut self, m: Value) -> Stop {
        let k = m["k"].as_u64().map(|k| k as usize);
        match m["t"].as_str().unwrap_or("") {
            "no" => return Err(m["why"].as_str().and_then(|w| FINAL.iter().find(|f| **f == w)).copied().unwrap_or("lost")),
            "ok" if !self.ok => {
                if m["size"].as_u64() != Some(self.size) { return Err("changed"); }
                self.ok = true;
                self.last = Instant::now();
                self.conn.cmd(Cmd::Echo);
                self.b.state(self.fid, self.s, State::Running, "");
                for k in 0..((self.size - self.got).div_ceil(4 * SEG) as usize).clamp(2, LINES) { self.add_line(k); }
            }
            "sdp" => if let (Some(l), Some(s)) = (k.and_then(|k| self.lines.get(&k)), m["sdp"].as_str()) { l.handle.send(Cmd::Answer(s.into())); },
            "ice" => if let (Some(l), Some(c)) = (k.and_then(|k| self.lines.get(&k)), m["c"]["candidate"].as_str()) { l.handle.send(Cmd::Candidate(c.into())); },
            _ => {}
        }
        Ok(())
    }

    // ---------------- conexões de dados ----------------
    fn add_line(&mut self, k: usize) {
        let (key, tx, c) = (serial(), self.tx.clone(), self.conn.clone());
        let handle = rtc::spawn(Kind::FileOut, Arc::new(move |e| match e {
            Ev::Sdp { sdp, .. } => { c.json(&json!({ "t": "sdp", "k": k, "sdp": sdp })); }
            Ev::Candidate(x) => { c.json(&json!({ "t": "ice", "k": k, "c": ice(&x) })); }
            e => { let _ = tx.send(In::Line(k, key, Instant::now(), e)); }
        }));
        self.lines.insert(k, Line { handle, key, open: false, out: HashMap::new(), order: VecDeque::new() });
    }
    /// Caiu: os blocos dela vão por outra, e ela tenta voltar.
    fn gone(&mut self, k: usize) {
        let Some(l) = self.lines.remove(&k) else { return };
        self.out -= l.out.len();
        self.again.extend(l.order.iter().filter(|i| l.out.contains_key(i)));
        l.handle.send(Cmd::Close);
        let tx = self.tx.clone();
        tokio::spawn(async move { tokio::time::sleep(ms(2000)).await; let _ = tx.send(In::Retry(k)); });
        self.pump();
    }
    fn line(&mut self, k: usize, key: u64, at: Instant, e: Ev) -> Stop {
        let Some(l) = self.lines.get_mut(&k).filter(|l| l.key == key) else { return Ok(()) };
        match e {
            Ev::Open => { l.open = true; self.pump(); }
            Ev::Closed(_) => self.gone(k),
            Ev::Data(d) => return self.block(k, at, &d),
            _ => {}
        }
        Ok(())
    }

    // ---------------- pedir ----------------
    fn next_block(&mut self) -> Option<u64> {
        if let Some(i) = self.again.pop_front() { return Some(i); }
        while self.have.get(self.seg as usize) == Some(&true) { self.seg += 1; self.block = 0; }
        if self.seg >= segs(self.size) { return None; }
        let i = self.seg * PER + self.block;
        self.block += 1;
        if self.block * BLOCK >= seg_size(self.size, self.seg) { self.seg += 1; self.block = 0; }
        Some(i)
    }
    fn pump(&mut self) {
        if !self.ok || self.writing > 24 { return; }   // disco lento: espera gravar
        let (now, slow) = (Instant::now(), self.b.limit_down());
        loop {
            if self.out >= (self.t.air as usize).max(1) || now < self.next_ask { self.t.held = true; return; }
            if slow && DOWN.lock().unwrap().until.is_some_and(|t| t > now + ms(40)) { return; }
            let Some(k) = self.lines.iter().filter(|(_, l)| l.open && l.out.len() < 64).min_by_key(|(k, l)| (l.out.len(), **k)).map(|x| *x.0) else { return };
            let Some(i) = self.next_block() else { return };
            DOWN.lock().unwrap().delay(if slow { SLOW } else { 0.0 }, BLOCK);
            let l = self.lines.get_mut(&k).unwrap();
            if !l.handle.send(Cmd::Send((i as u32).to_be_bytes().to_vec())) { self.again.push_back(i); return self.gone(k); }
            l.out.insert(i, now);
            l.order.push_back(i);
            self.out += 1;
            if self.t.air < 2.0 { self.next_ask = now + Duration::from_secs_f64(self.t.rtt / self.t.air / 1000.0); }
        }
    }
    fn block(&mut self, k: usize, at: Instant, d: &[u8]) -> Stop {
        if d.len() < 5 { return Ok(()); }
        let (head, bytes) = d.split_at(4);
        let i = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
        let Some(l) = self.lines.get_mut(&k) else { return Ok(()) };
        let Some(asked) = l.out.remove(&i) else { return Ok(()) };   // não pedi
        while l.order.front().is_some_and(|x| !l.out.contains_key(x)) { l.order.pop_front(); }
        self.out -= 1;
        let (n, from) = (i / PER, (i % PER) * BLOCK);
        let full = seg_size(self.size, n);
        if bytes.len() as u64 != BLOCK.min(full - from) { return Err("lost"); }
        self.last = Instant::now();
        self.came += bytes.len() as u64;
        self.b.with(self.fid, self.s, |d| d.live += bytes.len() as u64);
        let buf = self.bufs.entry(n).or_insert_with(|| (vec![0; full as usize], full));
        buf.0[from as usize..from as usize + bytes.len()].copy_from_slice(bytes);
        buf.1 -= bytes.len() as u64;
        self.usual += (at.saturating_duration_since(asked).as_secs_f64() * 1000.0 - self.usual) * 0.05;
        if buf.1 == 0 { if let Some((data, _)) = self.bufs.remove(&n) { self.write(n, data); } }
        self.pump();
        Ok(())
    }
    fn write(&mut self, n: u64, data: Vec<u8>) {
        self.writing += 1;
        let (tx, f) = (self.tx.clone(), self.file.clone());
        tokio::task::spawn_blocking(move || {
            let run = || -> std::io::Result<()> {
                let Some(f) = &f else { return Ok(()) };   // apagaram o pedaço: descobre no final e recomeça num novo
                let mut at = 0;
                while at < data.len() { match f.seek_write(&data[at..], n * SEG + at as u64)? { 0 => return Err(ErrorKind::WriteZero.into()), k => at += k } }
                Ok(())
            };
            let _ = tx.send(In::Wrote(n, run().map_err(|e| { util::log(&format!("[arquivo grande] gravar: {e}")); disk_why(&e) })));
        });
    }
    /// Este MB está no disco.
    fn keep(&mut self, n: u64) {
        if std::mem::replace(&mut self.have[n as usize], true) { return; }
        self.got += seg_size(self.size, n);
        let got = self.got;
        let mut st = self.b.st();
        if let Some(d) = st.downs.get_mut(self.fid).filter(|d| d.serial == self.s) { d.have[n as usize] = true; d.got = got; }
        self.b.save_soon(&mut st);
    }

    // ---------------- medir ----------------
    fn ping(&mut self, now: Instant) {
        let t = &mut self.t;
        t.n += 1;
        let mut d = t.n.to_be_bytes().to_vec();
        d.push(t.crowd as u8);
        self.conn.cmd(Cmd::EchoSend(d));
        t.sent.insert(t.n, now);
        t.sent.remove(&t.n.wrapping_sub(50));
    }
    fn echo(&mut self, at: Instant, d: &[u8]) {
        if d.len() != 5 { return; }
        let Some(sent) = self.t.sent.remove(&u32::from_be_bytes([d[0], d[1], d[2], d[3]])) else { return };
        let t = &mut self.t;
        t.live = d[4] == 1;
        let (live, ms) = (t.live, at.saturating_duration_since(sent).as_secs_f64() * 1000.0);
        t.first = t.first.min(ms);
        t.best = t.best.min(ms);
        t.back.push_back((at, ms));
        self.b.with(self.fid, self.s, |d| d.slow = live);
    }
    fn tune(&mut self, now: Instant) {
        let shy = self.t.live || self.b.limit_down();
        let t = &mut self.t;
        while t.back.front().is_some_and(|x| now.saturating_duration_since(x.0) > ms(350)) { t.back.pop_front(); }
        if now < t.next { return; }
        if t.back.is_empty() {   // o eco não volta: sem medida, fica no meio-termo
            if now.saturating_duration_since(self.last) < ms(1000) && now - self.start > ms(4000) && t.best.is_infinite() { t.air = 32.0; }
            return;
        }
        let room = if shy { QUEUE_SHY } else { QUEUE };
        let least = if shy { 0.5 } else { (t.peak / 4.0).max(1.0) };
        // O menor eco dos últimos instantes: um atraso solto do Wi-Fi não engana. No arranque, só os três últimos, para notar
        // logo que encheu.
        let skip = if t.ramp { t.back.len().saturating_sub(3) } else { 0 };
        t.rtt = t.back.iter().skip(skip).map(|x| x.1).fold(f64::INFINITY, f64::min).max(0.05);
        t.crowd = t.rtt - t.best > room;
        let effect = Duration::from_secs_f64(t.rtt.max(100.0) / 1000.0);   // espera fazer efeito
        if t.crowd {
            t.ramp = false;
            t.peak *= 0.97;
            t.air = (t.air * (t.best + room) / t.rtt * 0.95).max(least);
            // Já no mínimo e continua alto: a demora não é por minha causa (PC ocupado, mais gente usando a internet). Aceita essa
            // demora como normal, com um teto, em vez de quase parar.
            if t.air > least { t.low = None; }
            else if now - *t.low.get_or_insert(now) > ms(if shy { 5000 } else { 1200 }) { t.best = t.rtt.min(t.first + 150.0); t.low = None; }
            t.next = now + effect;
        } else {
            t.low = None;
            t.peak = (t.peak * 0.99).max(t.air);
            if !t.held { return; }
            // Nunca muito mais que o necessário para encher o caminho (vazão × ida e volta).
            let old = if self.seen.len() > 5 { self.seen.get(self.seen.len() - 5) } else { self.seen.front() };
            let rate = old.filter(|o| now > o.0).map_or(0.0, |o| (self.came - o.1) as f64 / ((now - o.0).as_secs_f64() * 1000.0));   // bytes por ms, no último segundo
            let cap = (4.0 * rate * t.rtt / BLOCK as f64).max(if shy { 16.0 } else { 64.0 }).min(AIR as f64);
            let more = if shy { (t.air * if t.ramp { 0.15 } else { 0.02 }).max(0.25) } else if t.ramp { t.air * 0.5 } else { (t.air * 0.06).max(0.5) };
            t.air = t.air.max(cap.min(t.air + more));
            t.next = now + effect;
        }
        t.held = false;
    }
    fn look(&mut self, now: Instant) -> Stop {
        if now.saturating_duration_since(self.last) > STALL && self.writing == 0 { return Err("lost"); }
        // Uma conexão emperrada enquanto as outras andam: troca por uma nova.
        let old = Duration::from_secs_f64((self.usual * 8.0).max(6000.0) / 1000.0);
        if now.saturating_duration_since(self.last) < ms(2000) {
            let stuck: Vec<usize> = self.lines.iter().filter(|(_, l)| l.order.front().and_then(|i| l.out.get(i)).is_some_and(|t| now.saturating_duration_since(*t) > old)).map(|x| *x.0).collect();
            for k in stuck { self.gone(k); }
        }
        self.seen.push_back((now, self.came));
        while self.seen.len() > 17 { self.seen.pop_front(); }   // os últimos 4 s
        let (t0, n0) = self.seen[0];
        let speed = if now > t0 { (self.came - n0) as f64 / (now - t0).as_secs_f64() } else { 0.0 };
        let live = self.b.with(self.fid, self.s, |d| { d.speed = speed; d.live }).ok_or("stop")?;
        if now.saturating_duration_since(self.told) > ms(1000) { self.told = now; self.say(json!({ "t": "p", "done": live, "speed": speed.round() })); }
        self.b.paint();
        Ok(())
    }
}
