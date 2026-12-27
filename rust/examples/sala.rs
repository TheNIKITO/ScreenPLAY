//! Teste da conexão: entra como "Bia" na sala de uma cópia de teste (Electron) e assiste quem transmitir.
//! uso: sala <canal> <segundos>
use screenplay::{log, media::{audio_in::mixer, present::Slot, video_in::*}, net::{peer::*, rtc::{Cmd, Codec, Ev}}, util};
use serde_json::{Value, json};
use std::{sync::{Arc, mpsc}, time::{Duration, Instant}};

enum M { Peer(PeerEv), Sala(Ev), Video(Ev) }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (canal, seg) = (&a[1], a[2].parse::<u64>().unwrap());
    let sala = format!("screenplay-v3-{canal}");
    let eu = format!("{sala}-{}", util::code(8));
    let (tx, rx) = mpsc::channel::<M>();
    let t = tx.clone();
    let p = Peer::open(eu.clone(), Arc::new(move |e| { let _ = t.send(M::Peer(e)); }));
    let t0 = Instant::now();
    let (mut c, mut calls) = (None, vec![]);
    let (mut frames, mut keys, mut bytes, mut perdas, mut audio) = (0u32, 0u32, 0usize, 0u32, 0u32);
    let mut vendo = false;
    let mut tela: Option<VideoIn> = None;
    let som = mixer().add(0.0).unwrap();   // mudo: é só teste
    let mut vivo = Instant::now();
    let state = json!({ "sharing": false, "seq": 0, "audio": false, "cam": false, "screens": [] });
    while t0.elapsed() < Duration::from_secs(seg) {
        let Ok(m) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
        if vivo.elapsed() > Duration::from_secs(5) { vivo = Instant::now(); if let Some(c) = &c { let c: &Conn = c; c.json(&json!({"t":"alive"})); } }
        match m {
            M::Peer(PeerEv::Open) => { println!("{:.2}s achável", t0.elapsed().as_secs_f32()); let t = tx.clone(); c = Some(p.connect(&sala, Arc::new(move |e| { let _ = t.send(M::Sala(e)); }))); }
            M::Peer(PeerEv::Incoming(i)) => {
                println!("{:.2}s chamada de {} media={} {}", t0.elapsed().as_secs_f32(), i.from, i.media, i.metadata);
                let t = tx.clone();
                calls.push(p.accept(&i.conn, true, Arc::new(move |e| { let _ = t.send(M::Video(e)); })).unwrap());
                let c = calls.last().unwrap().clone();
                tela = Some(VideoIn::start(Slot::new(Arc::new(|| println!("superfície pronta"))), Arc::new(move || { println!("peço quadro completo"); c.cmd(Cmd::WantKey(0)); })));
            }
            M::Peer(PeerEv::Missing(m)) => println!("não está lá: {m}"),
            M::Peer(PeerEv::Failed(f)) => { println!("falhou {f:?}"); return; }
            M::Peer(PeerEv::Disconnected) => println!("servidor caiu"),
            M::Sala(Ev::Open) => {
                println!("{:.2}s canal da sala aberto", t0.elapsed().as_secs_f32());
                let mut h = state.clone();
                h["t"] = "hello".into(); h["token"] = "mock.ub.Bia".into(); h["name"] = "Bia".into(); h["screens"] = 1.into();
                c.as_ref().unwrap().json(&h);
            }
            M::Sala(Ev::Data(d)) => {
                let v: Value = serde_json::from_slice(&d).unwrap_or_default();
                if v["t"] != "alive" { println!("{:.2}s sala: {}", t0.elapsed().as_secs_f32(), v); }
                if v["t"] == "roster" && !vendo {
                    if let Some(x) = v["list"].as_array().unwrap().iter().find(|x| x["sharing"] == true) {
                        vendo = true;
                        c.as_ref().unwrap().json(&json!({ "t": "relay", "to": x["id"], "msg": { "t": "watch", "on": true, "seq": x["seq"] } }));
                    }
                }
            }
            M::Sala(Ev::Closed(w)) => println!("sala fechou: {w}"),
            M::Video(Ev::Video { codec, key, intact, data, ts90, at, .. }) => {
                tela.as_ref().unwrap().push(Frame { codec, key, intact, ts90, at, data: data.clone() });
                if frames == 0 { println!("{:.2}s primeiro quadro {codec:?} completo={key} {} bytes", t0.elapsed().as_secs_f32(), data.len()); }
                frames += 1; keys += key as u32; bytes += data.len(); perdas += !intact as u32;
                let _ = Codec::H264;
            }
            M::Video(Ev::Audio { ts48, at, data }) => { audio += 1; mixer().push(som, ts48, at, &data); }
            M::Video(Ev::Connected { .. }) => { println!("{:.2}s vídeo conectado", t0.elapsed().as_secs_f32()); }
            M::Video(Ev::Closed(w)) => println!("vídeo fechou: {w}"),
            _ => {}
        }
    }
    println!("quadros {frames} (completos {keys}, com perda antes {perdas}), {:.1} Mbps, som {audio} pacotes", bytes as f64 * 8.0 / seg as f64 / 1e6);
    if let Some(t) = &tela { println!("na tela: {:?}", t.stats()); }
    println!("som: {:?}", mixer().stats(som));
    log("fim");
    p.destroy();
    std::thread::sleep(Duration::from_millis(300));
}
