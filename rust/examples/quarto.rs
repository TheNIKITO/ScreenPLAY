//! Teste: uma pessoa de mentira numa sala, comandada por linhas no teclado e contando tudo em JSON (uma linha por acontecimento).
//! uso: SP_CONTA=ub.Bia quarto <canal>          (compilar com --features teste; nada fala com o Firebase; sem som nas caixas)
//! comandos: assiste <nome> [mudo] · deixa <nome> · som <nome> <0..1> <0|1> · visivel <nome> <tela> <0|1> · transmite <0|0,1|j<hwnd>> <altura> <fps> [som]
//!           rede <kbps> [fila ms] · para · reage <nome|eu> <emoji> · nick <nome> · numeros · cores <nome|eu> <tela> · sai · morre
use screenplay::{data::Db, fb::auth::Auth, media::{capture::{self, Source}, present::Slot, video_out::Quality}, room::*};
use serde_json::{Value, json};
use std::{io::BufRead, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::{Win32::Graphics::Direct3D11::*, core::Interface};

fn say(v: Value) { println!("{v}"); }
fn who(s: &Snap, pid: &str) -> String { s.people.iter().find(|p| p.pid == pid).map_or(pid.to_string(), |p| p.name.clone()) }
fn tiles(l: &[Tile]) -> Vec<Value> { l.iter().map(|t| json!({ "nome": t.label, "tamanho": t.slot.get().map(|s| [s.size.0, s.size.1]) })).collect() }
fn snap(s: &Snap) -> Value {
    json!({ "ev": "snap", "dentro": s.entered, "rede": s.net, "ok": s.net_ok, "eu": s.me, "dono": s.owner, "desde": s.since,
        "gente": s.people.iter().map(|p| json!({ "pid": p.pid, "nome": p.name, "uid": p.uid, "tx": p.sharing, "seq": p.seq, "som": p.audio, "cam": p.cam, "so": p.only, "telas": p.screens, "ordem": p.order, "ping": p.ping })).collect::<Vec<_>>(),
        "vendo": s.watching.iter().map(|w| json!({ "pid": w.pid, "nome": who(s, &w.pid), "seq": w.seq, "telas": tiles(&w.tiles), "som": w.audio, "volume": w.volume, "mudo": w.muted })).collect::<Vec<_>>(),
        "minha": s.mine.as_ref().map(|m| json!({ "seq": m.seq, "telas": tiles(&m.screens), "vendo": m.viewers.iter().map(|v| who(s, v)).collect::<Vec<_>>(), "som": m.audio, "codec": m.codec, "placa": m.hardware, "qualidade": [m.quality.w, m.quality.h, m.quality.fps] })) })
}
/// As cores no meio de cada casa de uma grade 3x2 da última imagem mostrada.
fn colors(slot: &Slot) -> windows::core::Result<Vec<[u8; 3]>> {
    let Some(s) = slot.get() else { return Ok(vec![]) };
    unsafe {
        let dev: ID3D11Device = s.swap.GetDevice()?;
        let ctx = dev.GetImmediateContext()?;
        let lock: ID3D11Multithread = ctx.cast()?;
        let shown: ID3D11Texture2D = s.swap.GetBuffer(0)?;   // a penúltima mostrada: a última o Windows não deixa ler
        let mut d = D3D11_TEXTURE2D_DESC::default();
        shown.GetDesc(&mut d);
        (d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0);
        let mut copy = None;
        dev.CreateTexture2D(&d, None, Some(&mut copy))?;
        let copy = copy.unwrap();
        lock.Enter();
        ctx.CopyResource(&copy, &shown);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        let r = ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m));
        let out = (0..6).map(|i| {
            let (x, y) = ((d.Width * (2 * (i % 3) + 1) / 6) as usize, (d.Height * (2 * (i / 3) + 1) / 4) as usize);
            let p = (m.pData as *const u8).add(y * m.RowPitch as usize + x * 4);
            [*p.add(2), *p.add(1), *p]
        }).collect();
        ctx.Unmap(&copy, 0);
        lock.Leave();
        r.map(|_| out)
    }
}

fn main() {
    let canal = std::env::args().nth(1).expect("canal");
    assert!(std::env::var("SP_CONTA").is_ok(), "falta SP_CONTA=<uid>.<nome>");
    if std::env::var_os("SP_OUVE").is_none() { unsafe { std::env::set_var("SP_MUDO", "1"); } }   // SP_OUVE: só com o tom inaudível do `toca`
    let _ = windows::Win32::System::Com::CoIncrementMTAUsage;
    let db = Db::new(Auth::new(std::env::temp_dir().join("sala-teste-sem-conta.bin")), Arc::new(|_| {}));
    let last: Arc<Mutex<Arc<Snap>>> = Arc::default();
    let (l, t0) = (last.clone(), Instant::now());
    let room = Room::join(db, "gteste", &canal, Arc::new(move |e| match e {
        Ev::Snap(s) => { let mut v = snap(&s); v["t"] = json!(t0.elapsed().as_millis() as u64); *l.lock().unwrap() = s; say(v); }
        Ev::Toast(t, tone) => say(json!({ "ev": "aviso", "texto": t, "tom": format!("{tone:?}"), "t": t0.elapsed().as_millis() as u64 })),
        Ev::Sfx(s) => say(json!({ "ev": "toque", "qual": format!("{s:?}"), "t": t0.elapsed().as_millis() as u64 })),
        Ev::React { target, emoji, who: w } => { let n = who(&l.lock().unwrap(), &target); say(json!({ "ev": "reacao", "em": n, "emoji": emoji, "de": w })) }
        Ev::Over(m) => say(json!({ "ev": "fim", "motivo": m, "t": t0.elapsed().as_millis() as u64 })),
    }));
    let mut room = Some(room);
    let pid = |n: &str| { let s = last.lock().unwrap(); if n == "eu" { s.me.clone() } else { s.people.iter().find(|p| p.name == n).map_or(n.to_string(), |p| p.pid.clone()) } };
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let a: Vec<&str> = line.split_whitespace().collect();
        let arg = |i: usize| a.get(i).copied().unwrap_or("");
        let Some(r) = &room else { break };
        match arg(0) {
            "assiste" => r.watch(&pid(arg(1)), arg(2) == "mudo"),
            "deixa" => r.unwatch(&pid(arg(1))),
            "som" => r.sound(&pid(arg(1)), arg(2).parse().unwrap_or(1.0), arg(3) == "1"),
            "visivel" => r.visible(&pid(arg(1)), arg(2).parse().unwrap_or(0), arg(3) == "1"),
            // câmera de mentira (SP_CAMERA): camera <nome|-> <altura> <fps> [microfone, SP_MIC]
            "camera" => {
                let (h, fps) = (arg(2).parse().unwrap_or(720), arg(3).parse().unwrap_or(30));
                let q = Quality { w: h * 16 / 9, h, fps };
                let c = screenplay::media::camera::Camera::open(&format!("falsa-{}", arg(1)), q, None, Arc::new(|| {}));
                r.share(Share { sources: vec![], quality: q, audio: false, camera: Some((c, if arg(4).is_empty() { String::new() } else { format!("falso-{}", arg(4)) })) });
            }
            "transmite" => {
                let all = capture::screens();
                let sources = arg(1).split(',').enumerate().map(|(i, s)| match s.strip_prefix('j') {
                    Some(h) => (Source::Window(h.parse().expect("hwnd")), "Janela de teste".to_string()),
                    None => (Source::Screen(s.parse::<usize>().ok().and_then(|n| all.get(n)).map_or(1, |m| m.handle)), format!("Tela {}", i + 1)),
                }).collect();
                let h: u32 = arg(2).parse().unwrap_or(1080);
                r.share(Share { sources, quality: Quality { w: h * 16 / 9, h, fps: arg(3).parse().unwrap_or(60) }, audio: arg(4) == "som", camera: None });
            }
            // só o áudio do programa dono da janela: audio <hwnd>
            "audio" => {
                use screenplay::media::program;
                let pid = program::of(arg(1).parse().unwrap_or(0));
                r.share(Share { sources: vec![(Source::Sound(pid), program::name(pid).unwrap_or_default())], quality: Quality { w: 1280, h: 720, fps: 10 }, audio: true, camera: None });
            }
            "para" => r.stop(),
            "reage" => r.react(&pid(arg(1)), arg(2)),
            "nick" => { let uid = std::env::var("SP_CONTA").unwrap(); let uid = uid.split('.').next().unwrap().to_string(); unsafe { std::env::set_var("SP_CONTA", format!("{uid}.{}", arg(1))); } r.renamed(); }
            "numeros" => { let mut v = r.numbers(); v["ev"] = json!("numeros"); say(v); }
            "cores" => {
                let s = last.lock().unwrap().clone();
                let i: usize = arg(2).parse().unwrap_or(0);
                let t = if arg(1) == "eu" { s.mine.as_ref().and_then(|m| m.screens.get(i).cloned()) } else { let p = pid_of(&s, arg(1)); s.watching.iter().find(|w| w.pid == p).and_then(|w| w.tiles.get(i).cloned()) };
                match t.map(|t| colors(&t.slot)) { Some(Ok(c)) => say(json!({ "ev": "cores", "de": arg(1), "tela": i, "cores": c })), Some(Err(e)) => say(json!({ "ev": "cores", "erro": e.to_string() })), None => say(json!({ "ev": "cores", "erro": "sem imagem" })) }
            }
            // internet ruim de mentira em tudo que chega aqui: rede <kbps, 0 = normal> [fila em ms]
            "rede" => { use std::sync::atomic::Ordering::Relaxed; let s = &screenplay::net::rtc::SLOW; s.1.store(arg(2).parse().unwrap_or(400), Relaxed); s.0.store(arg(1).parse::<u64>().unwrap_or(0) * 1000, Relaxed); }
            "morre" => std::process::abort(),
            "sai" => {
                let t = Instant::now();
                room.take().unwrap().finish(Duration::from_secs(4));
                say(json!({ "ev": "saiu", "ms": t.elapsed().as_millis() as u64, "publicado": *PUBLISHED.lock().unwrap() }));
                return;
            }
            "solta" => {   // o que a interface faz ao sair da sala: não pode segurar a tela
                let t = Instant::now();
                drop(room.take());
                say(json!({ "ev": "saiu", "us": t.elapsed().as_micros() as u64 }));
                std::thread::sleep(Duration::from_millis(1500));
                say(json!({ "ev": "depois", "publicado": *PUBLISHED.lock().unwrap() }));
                return;
            }
            _ => {}
        }
    }
}
fn pid_of(s: &Snap, n: &str) -> String { s.people.iter().find(|p| p.name == n).map_or(n.to_string(), |p| p.pid.clone()) }
