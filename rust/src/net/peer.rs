//! O servidor de encontro (PeerJS): um endereço para os amigos me acharem e as ligações com cada um.
//! Fala o mesmo protocolo da biblioteca peerjs 1.5.5 usada na versão em Electron.
use super::rtc::{self, Cmd, Ev, Handle, Kind};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::{Instant, interval_at, timeout}};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const SERVER: &str = "wss://0.peerjs.com:443/peerjs?key=peerjs";
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fail { Taken, Network, Timeout, Server }

pub enum PeerEv {
    /// Pronto para ser achado (de novo = voltou depois de cair).
    Open,
    Disconnected,
    /// Nem chegou a abrir. Depois de aberto, só `Taken`: caí e outra pessoa ficou com o endereço (as ligações se fecham).
    Failed(Fail),
    /// Tentei ligar para alguém que não está lá.
    Missing(String),
    Incoming(Incoming),
}
pub struct Incoming { pub conn: String, pub from: String, pub media: bool, pub metadata: Value }

pub type OnPeer = Arc<dyn Fn(PeerEv) + Send + Sync>;
pub type OnConn = Arc<dyn Fn(Ev) + Send + Sync>;

enum Op {
    Add { conn: String, handle: Handle },
    Accept { conn: String, hevc: bool, sink: OnConn, back: mpsc::UnboundedSender<Handle> },
    Refuse(String),
    Gone(String),
    Out(Value),
    Destroy,
}

#[derive(Clone)]
pub struct Peer { pub id: Arc<str>, tx: mpsc::UnboundedSender<Op> }

/// Uma ligação. Soltar não fecha: use `close`.
#[derive(Clone)]
pub struct Conn { pub id: Arc<str>, handle: Handle }
impl Conn {
    pub fn cmd(&self, c: Cmd) -> bool { self.handle.send(c) }
    pub fn close(&self) { self.handle.send(Cmd::Close); }
    /// Recado da sala: JSON em bytes, como o canal "json" do PeerJS (que recusa mais de 16300 bytes).
    pub fn json(&self, v: &Value) -> bool {
        let b = v.to_string().into_bytes();
        b.len() < 16300 && self.handle.send(Cmd::Send(b))
    }
}

struct Entry { from: String, handle: Option<Handle>, offer: Option<(bool, String)>, early: Vec<Cmd> }

impl Peer {
    pub fn open(id: String, on: OnPeer) -> Peer { Self::open_as(id, crate::util::code(10).to_lowercase(), on) }
    /// Com a mesma senha, fechar e abrir o app rápido não dá "endereço em uso".
    pub fn open_as(id: String, token: String, on: OnPeer) -> Peer {
        let (tx, rx) = mpsc::unbounded_channel();
        let peer = Peer { id: id.into(), tx };
        crate::rt().spawn(run(peer.clone(), token, rx, on));
        peer
    }

    /// Canal de recados com outra pessoa (ou com a sala).
    pub fn connect(&self, to: &str, sink: OnConn) -> Conn {
        let conn = format!("dc_{}", crate::util::code(12).to_lowercase());
        let extra = json!({ "type": "data", "connectionId": conn, "label": conn, "reliable": true, "serialization": "json" });
        self.start(to, conn.clone(), Kind::DataOut { label: conn }, extra, sink)
    }

    /// Manda minha transmissão para uma pessoa.
    pub fn call(&self, to: &str, metadata: Value, kind: Kind, sink: OnConn) -> Conn {
        let conn = format!("mc_{}", crate::util::code(12).to_lowercase());
        let extra = json!({ "type": "media", "connectionId": conn, "metadata": metadata });
        self.start(to, conn, kind, extra, sink)
    }

    fn start(&self, to: &str, conn: String, kind: Kind, extra: Value, sink: OnConn) -> Conn {
        let _rt = crate::rt().enter();
        let handle = rtc::spawn(kind, self.wire(to.to_string(), conn.clone(), extra, sink));
        let _ = self.tx.send(Op::Add { conn: conn.clone(), handle: handle.clone() });
        Conn { id: conn.into(), handle }
    }

    /// Aceita uma ligação que chegou (`Incoming`). A resposta sai sozinha.
    pub fn accept(&self, conn: &str, hevc: bool, sink: OnConn) -> Option<Conn> {
        let (back, mut rx) = mpsc::unbounded_channel();
        self.tx.send(Op::Accept { conn: conn.into(), hevc, sink, back }).ok()?;
        let handle = rx.blocking_recv()?;
        Some(Conn { id: conn.into(), handle })
    }
    pub fn refuse(&self, conn: &str) { let _ = self.tx.send(Op::Refuse(conn.into())); }
    /// Some do servidor e fecha todas as ligações.
    pub fn destroy(&self) { let _ = self.tx.send(Op::Destroy); }

    /// Leva a negociação da conexão para o servidor; o resto vai para quem pediu a ligação.
    fn wire(&self, to: String, conn: String, extra: Value, sink: OnConn) -> rtc::Sink {
        let tx = self.tx.clone();
        let kind = extra["type"].clone();
        Arc::new(move |ev| match ev {
            Ev::Sdp { offer, sdp } => {
                let mut payload = if offer { extra.clone() } else { json!({ "type": kind, "connectionId": conn }) };
                payload["sdp"] = json!({ "type": if offer { "offer" } else { "answer" }, "sdp": sdp });
                let _ = tx.send(Op::Out(json!({ "type": if offer { "OFFER" } else { "ANSWER" }, "payload": payload, "dst": to })));
            }
            Ev::Candidate(c) => {
                let candidate = json!({ "candidate": c, "sdpMid": null, "sdpMLineIndex": 0 });
                let _ = tx.send(Op::Out(json!({ "type": "CANDIDATE", "payload": { "candidate": candidate, "type": kind, "connectionId": conn }, "dst": to })));
            }
            Ev::Closed(why) => { let _ = tx.send(Op::Gone(conn.clone())); sink(Ev::Closed(why)); }
            other => sink(other),
        })
    }
}

async fn run(peer: Peer, token: String, mut ops: mpsc::UnboundedReceiver<Op>, on: OnPeer) {
    let url = format!("{SERVER}&id={}&token={token}&version=1.5.5", peer.id);
    let mut conns: HashMap<String, Entry> = HashMap::new();
    let mut opened = false;
    let mut wait = Duration::from_millis(1500);
    let born = Instant::now();

    'server: loop {
        let ws = match timeout(OPEN_TIMEOUT, connect_async(&url)).await {
            Ok(Ok((ws, _))) => Some(ws),
            Ok(Err(e)) => { crate::log(&format!("[peer] {e}")); None }
            Err(_) => None,
        };
        if let Some(ws) = ws {
            let (mut out, mut inp) = ws.split();
            let mut beat = interval_at(Instant::now() + Duration::from_secs(5), Duration::from_secs(5));
            let mut ready = false;
            // Na volta, se o servidor ainda lembrava de mim, ele me aceita calado (não manda "OPEN").
            let patience = Instant::now() + if opened { Duration::from_secs(2) } else { OPEN_TIMEOUT };
            loop {
                tokio::select! {
                    m = inp.next() => {
                        let text = match m {
                            Some(Ok(Message::Text(t))) => t,
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            _ => continue,
                        };
                        let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
                        match msg["type"].as_str().unwrap_or("") {
                            "OPEN" => { ready = true; opened = true; wait = Duration::from_millis(1500); on(PeerEv::Open); }
                            "ID-TAKEN" if !opened => { on(PeerEv::Failed(Fail::Taken)); return; }
                            // Voltei com a mesma senha e ele recusou: enquanto eu estava fora, outra pessoa pegou o endereço.
                            "ID-TAKEN" => { on(PeerEv::Failed(Fail::Taken)); break 'server; }
                            "ERROR" | "INVALID-KEY" => { if opened { break; } on(PeerEv::Failed(Fail::Server)); return; }
                            "EXPIRE" => on(PeerEv::Missing(msg["src"].as_str().unwrap_or("").into())),
                            "LEAVE" => {
                                let who = msg["src"].as_str().unwrap_or("");
                                for e in conns.values().filter(|e| e.from == who) { if let Some(h) = &e.handle { h.send(Cmd::Close); } }
                                conns.retain(|_, e| e.from != who);
                            }
                            t => signal(t, &msg, &mut conns, &on),
                        }
                    }
                    op = ops.recv() => match op {
                        Some(Op::Out(v)) => { if out.send(Message::text(v.to_string())).await.is_err() { break; } }
                        None | Some(Op::Destroy) => { let _ = out.close().await; break 'server; }
                        Some(op) => local(op, &peer, &mut conns),
                    },
                    _ = beat.tick() => { if out.send(Message::text(r#"{"type":"HEARTBEAT"}"#)).await.is_err() { break; } }
                    _ = tokio::time::sleep_until(patience), if !ready => { if !opened { break; } ready = true; wait = Duration::from_millis(1500); on(PeerEv::Open); }
                }
            }
        }
        if !opened {
            if born.elapsed() > OPEN_TIMEOUT { on(PeerEv::Failed(Fail::Timeout)); } else { on(PeerEv::Failed(Fail::Network)); }
            break;
        }
        // Caiu a ligação com o servidor de encontro: as conexões diretas continuam; volta com o mesmo endereço.
        on(PeerEv::Disconnected);
        let again = Instant::now() + wait;
        wait = (wait * 2).min(Duration::from_secs(12));
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(again) => break,
                op = ops.recv() => match op { None | Some(Op::Destroy) => break 'server, Some(op) => local(op, &peer, &mut conns) },
            }
        }
    }
    for e in conns.values() { if let Some(h) = &e.handle { h.send(Cmd::Close); } }
}

fn local(op: Op, peer: &Peer, conns: &mut HashMap<String, Entry>) {
    match op {
        Op::Add { conn, handle } => {
            // A resposta não chega antes disto: a oferta sai por esta mesma fila.
            conns.insert(conn, Entry { from: String::new(), handle: Some(handle), offer: None, early: vec![] });
        }
        Op::Accept { conn, hevc, sink, back } => {
            let Some(e) = conns.get_mut(&conn) else { return };
            let Some((media, offer)) = e.offer.take() else { return };
            let kind = if media { Kind::MediaIn { offer, hevc } } else { Kind::DataIn { offer } };
            let extra = json!({ "type": if media { "media" } else { "data" } });
            let handle = rtc::spawn(kind, peer.wire(e.from.clone(), conn, extra, sink));
            for c in e.early.drain(..) { handle.send(c); }
            e.handle = Some(handle.clone());
            let _ = back.send(handle);
        }
        Op::Refuse(conn) | Op::Gone(conn) => { conns.remove(&conn); }
        Op::Out(_) | Op::Destroy => {}
    }
}

/// OFFER / ANSWER / CANDIDATE vindos de outra pessoa.
fn signal(kind: &str, msg: &Value, conns: &mut HashMap<String, Entry>, on: &OnPeer) {
    let (from, p) = (msg["src"].as_str().unwrap_or(""), &msg["payload"]);
    let Some(conn) = p["connectionId"].as_str() else { return };
    match kind {
        "OFFER" => {
            let Some(sdp) = p["sdp"]["sdp"].as_str() else { return };
            let media = p["type"] == "media";
            // Só entendo o canal "json" (o único que o ScreenPLAY usa para os recados).
            if !media && p["serialization"] != "json" { return; }
            if let Some(old) = conns.remove(conn) { if let Some(h) = old.handle { h.send(Cmd::Close); } }
            conns.insert(conn.into(), Entry { from: from.into(), handle: None, offer: Some((media, sdp.into())), early: vec![] });
            on(PeerEv::Incoming(Incoming { conn: conn.into(), from: from.into(), media, metadata: p["metadata"].clone() }));
        }
        "ANSWER" | "CANDIDATE" => {
            let cmd = if kind == "ANSWER" { p["sdp"]["sdp"].as_str().map(|s| Cmd::Answer(s.into())) }
                else { p["candidate"]["candidate"].as_str().map(|s| Cmd::Candidate(s.into())) };
            let (Some(cmd), Some(e)) = (cmd, conns.get_mut(conn)) else { return };
            if e.from.is_empty() { e.from = from.into(); }
            if e.from != from { return; }
            match &e.handle { Some(h) => { h.send(cmd); } None if e.early.len() < 100 => e.early.push(cmd), None => {} }
        }
        _ => {}
    }
}
