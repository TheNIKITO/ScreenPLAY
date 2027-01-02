//! O que estou fazendo no ScreenPLAY, no meu perfil do Discord. Fala direto com o Discord aberto neste PC, sem servidor.
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::windows::named_pipe::{ClientOptions, NamedPipeClient}, sync::watch, time::{Instant, sleep, sleep_until, timeout}};

const APP: &str = "1562274053866127552";
const ICON: &str = "https://raw.githubusercontent.com/TheNIKITO/ScreenPLAY/main/assets/icon.png";
const DOWNLOAD: &str = "https://github.com/TheNIKITO/ScreenPLAY/releases/latest";
const RETRY: Duration = Duration::from_secs(15);
const GAP: Duration = Duration::from_secs(4);        // o Discord aceita umas 5 mudanças a cada 20 s
const CALM: Duration = Duration::from_millis(800);   // várias mudanças juntas viram uma

#[derive(Clone, PartialEq, Debug)]
pub enum Doing { Share { viewers: usize, only: bool }, Watch(Vec<String>), Room }
#[derive(Clone, PartialEq, Debug)]
pub struct State { pub doing: Doing, pub people: usize, pub since: i64 }

pub struct Discord(watch::Sender<Option<State>>);
impl Discord {
    /// `quiet` = teste: não encosta no Discord de verdade.
    pub fn new(quiet: bool) -> Discord {
        let (tx, rx) = watch::channel(None);
        #[cfg(feature = "teste")]
        let pipe = std::env::var("SP_DISCORD").ok().or((!quiet).then(|| "discord-ipc-".to_string()));
        #[cfg(not(feature = "teste"))]
        let pipe = (!quiet).then(|| "discord-ipc-".to_string());
        if let Some(p) = pipe { crate::rt().spawn(run(rx, p)); }
        Discord(tx)
    }
    /// `None` = nada para mostrar (fora de sala ou desligado nas configurações).
    pub fn set(&self, s: Option<State>) { self.0.send_if_modified(|o| if *o == s { false } else { *o = s; true }); }
}

fn cut(s: &str, max: usize) -> String { if s.chars().count() > max { s.chars().take(max - 1).chain(['…']).collect() } else { s.into() } }
fn build(s: &State) -> Value {
    let n = s.people.max(1);
    let room = format!("Na sala com {n} {}", if n == 1 { "pessoa" } else { "pessoas" });
    let mut a = json!({ "assets": { "large_image": ICON, "large_text": "ScreenPLAY" }, "buttons": [{ "label": "Baixar ScreenPLAY", "url": DOWNLOAD }], "instance": false, "type": 0 });
    if s.since > 0 { a["timestamps"] = json!({ "start": s.since }); }
    let (details, state) = match &s.doing {
        Doing::Watch(l) => {
            a["type"] = 3.into();                  // Assistindo
            a["status_display_type"] = 2.into();   // na lista de membros aparece o nome da pessoa
            let who = match &l[..] { [] => "alguém".into(), [a] => a.clone(), [h @ .., z] => format!("{} e {z}", h.join(", ")) };
            (cut(&who, 40), room)
        }
        Doing::Share { viewers: v, only: true } => ("Transmitindo áudio".into(), match v { 0 => "Esperando alguém ouvir".into(), 1 => "1 pessoa ouvindo".into(), v => format!("{v} pessoas ouvindo") }),
        Doing::Share { viewers: v, .. } => ("Transmitindo a tela".into(), match v { 0 => "Esperando alguém assistir".into(), 1 => "1 pessoa assistindo".into(), v => format!("{v} pessoas assistindo") }),
        Doing::Room => ("Na sala".into(), room),
    };
    (a["details"], a["state"]) = (details.into(), state.into());
    a
}
fn frame(op: i32, v: &Value) -> Vec<u8> { let b = v.to_string().into_bytes(); [&op.to_le_bytes()[..], &(b.len() as i32).to_le_bytes(), &b].concat() }

async fn run(mut rx: watch::Receiver<Option<State>>, pipe: String) {
    loop {
        // Fora de sala não precisa nem procurar o Discord.
        while rx.borrow_and_update().is_none() { if rx.changed().await.is_err() { return; } }
        // Ele usa o primeiro número livre.
        for i in 0..10 {
            let Ok(p) = ClientOptions::new().open(format!(r"\\.\pipe\{pipe}{i}")) else { continue };
            if talk(p, &mut rx).await.is_none() { crate::log("[discord] desligou"); }
            break;
        }
        sleep(RETRY).await;
    }
}
/// Uma ligação com o Discord, até ele fechar.
async fn talk(p: NamedPipeClient, rx: &mut watch::Receiver<Option<State>>) -> Option<()> {
    let (mut r, mut w) = tokio::io::split(p);
    w.write_all(&frame(0, &json!({ "v": 1, "client_id": APP }))).await.ok()?;
    let (mut inbox, mut ready, mut sent, mut next) = (vec![], false, Value::Null, Instant::now() + CALM);
    let mut nonce = 0u64;
    loop {
        while inbox.len() >= 8 {
            let n = |i: usize| i32::from_le_bytes([inbox[i], inbox[i + 1], inbox[i + 2], inbox[i + 3]]);
            let (op, len) = (n(0), n(4));
            if !(0..=1 << 20).contains(&len) { return None; }
            let end = 8 + len as usize;
            if inbox.len() < end { break; }
            let v: Value = serde_json::from_slice(&inbox[8..end]).unwrap_or_default();
            inbox.drain(..end);
            match op {
                1 if v["evt"] == "READY" => { ready = true; crate::log("[discord] ligado"); }
                1 if v["evt"] == "ERROR" => crate::log(&format!("[discord] {}", v["data"])),
                2 => { crate::log(&format!("[discord] recusou: {v}")); return None; }
                3 => w.write_all(&frame(4, &v)).await.ok()?,
                _ => {}
            }
        }
        let want = rx.borrow_and_update().as_ref().map_or(Value::Null, build);
        let due = ready && want != sent;
        tokio::select! {
            n = r.read_buf(&mut inbox) => if n.ok()? == 0 { return None; },
            c = rx.changed() => { if c.is_err() { return None; } next = next.max(Instant::now() + CALM); }
            _ = sleep_until(next), if due => {
                nonce += 1;
                let mut args = json!({ "pid": std::process::id() });
                if !want.is_null() { args["activity"] = want.clone(); }
                timeout(GAP, w.write_all(&frame(1, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce.to_string() })))).await.ok()?.ok()?;
                sent = want;
                next = Instant::now() + GAP;
            }
        }
    }
}
