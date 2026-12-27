//! Teste: entra como "Bia" na sala de uma cópia de teste (Electron) e transmite um monitor para quem pedir.
//! uso: transmite <canal> <segundos> <monitor> [som]
use screenplay::{media::{capture::*, video_out::*}, net::{peer::*, rtc::{Cmd, Codec, Ev, Kind}}, util};
use serde_json::{Value, json};
use screenplay::media::audio_out::*;
use screenplay::{media::{encode::Encoder, gpu::*}, net::rtc::VideoFrame};
use windows::Win32::{Foundation::RECT, Graphics::{Direct3D11::*, Dxgi::Common::*}};
use std::{collections::HashMap, sync::{Arc, Mutex, mpsc}, time::{Duration, Instant}};

static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static G: Mutex<(u64,)> = Mutex::new((0,));
enum M { Peer(PeerEv), Sala(Ev), Video(usize, Ev) }

/// Seis cores conhecidas, para conferir se chegam iguais do outro lado.
const CORES: [(u8, u8, u8); 6] = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255), (128, 128, 128), (200, 60, 20)];
/// Imagem de teste (960x540) já na placa, em NV12 pronta para codificar.
fn imagem(gpu: &Arc<Gpu>) -> ID3D11Texture2D {
    let (w, h) = (960u32, 540u32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h { for x in 0..w { let c = CORES[(x * 3 / w + y * 2 / h * 3) as usize]; let i = ((y * w + x) * 4) as usize; px[i..i + 4].copy_from_slice(&[c.2, c.1, c.0, 255]); } }
    let bgra = gpu.texture(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0), Default::default()).unwrap();
    unsafe { gpu.ctx.UpdateSubresource(&bgra, 0, None, px.as_ptr() as _, w * 4, 0) };
    let nv12 = gpu.texture(w, h, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET, Default::default()).unwrap();
    let all = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
    Scaler::new(gpu, (w, h), (w, h), true).unwrap().run(&bgra, 0, all, &nv12, all).unwrap();
    nv12
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (canal, seg, mon) = (&a[1], a[2].parse::<u64>().unwrap(), a[3].parse::<usize>());
    let com_som = a.get(4).is_some();
    let cores = mon.is_err();
    let fonte = Source::Screen(screens()[mon.unwrap_or(0)].handle);
    let sala = format!("screenplay-v3-{canal}");
    let (tx, rx) = mpsc::channel::<M>();
    let t = tx.clone();
    let p = Peer::open(format!("{sala}-{}", util::code(8)), Arc::new(move |e| { let _ = t.send(M::Peer(e)); }));
    // Quem assiste e em que camada está.
    let viewers: Arc<Mutex<Vec<(Conn, Option<LayerId>)>>> = Arc::default();
    if cores {
        // Em vez da tela, manda uma imagem de cores conhecidas.
        let (g, v) = (Gpu::get().unwrap(), viewers.clone());
        std::thread::spawn(move || {
            let (img, t0) = (imagem(&g), Instant::now());
            let mut e = Encoder::new(&g, Codec::Hevc, (960, 540), 30, 6_000_000, Arc::new(move |p| {
                let f = Arc::new(VideoFrame { track: 0, codec: Codec::Hevc, key: p.key, at: p.at, ts90: p.at.duration_since(t0).as_micros() as u64 * 9 / 100, data: p.data });
                for (c, id) in v.lock().unwrap().iter() { if id.is_some() { c.cmd(Cmd::Video(f.clone())); } }
            })).unwrap();
            for i in 0u32.. { e.encode(&img, Instant::now(), i % 30 == 0).unwrap(); std::thread::sleep(Duration::from_millis(33)); }
        });
    }
    let v2 = viewers.clone();
    let out = VideoOut::start(0, fonte, Quality { w: 1920, h: 1080, fps: 60 }, Arc::new(move |l, f| {
        { let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed); let mut g = G.lock().unwrap(); if n > 300 && n < 312 { println!("quadro {n}: ts {} (+{:.1} ms), {} bytes, completo {}", f.ts90, f.ts90.saturating_sub(g.0) as f64 / 90.0, f.data.len(), f.key); } g.0 = f.ts90; }
        if !cores { for (c, id) in v2.lock().unwrap().iter() { if *id == Some(l) { c.cmd(Cmd::Video(f.clone())); } } }
    }), None);
    let v3 = viewers.clone();
    let _som = com_som.then(|| AudioOut::start(Sound::Computer, Arc::new(move |f| { for (c, _) in v3.lock().unwrap().iter() { c.cmd(Cmd::Audio(f.clone())); } })));
    let t0 = Instant::now();
    let mut c: Option<Conn> = None;
    let mut vivo = Instant::now();
    let (mut est, mut rtt, mut keys) = (0u64, 0, 0);
    while t0.elapsed() < Duration::from_secs(seg) {
        if vivo.elapsed() > Duration::from_secs(5) { vivo = Instant::now(); if let Some(c) = &c { c.json(&json!({"t":"alive"})); } }
        let Ok(m) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
        match m {
            M::Peer(PeerEv::Open) => { let t = tx.clone(); c = Some(p.connect(&sala, Arc::new(move |e| { let _ = t.send(M::Sala(e)); }))); }
            M::Sala(Ev::Open) => { c.as_ref().unwrap().json(&json!({ "t": "hello", "token": "mock.ub.Bia", "name": "Bia", "sharing": true, "seq": 1, "audio": com_som, "cam": false, "screens": 1 })); println!("na sala"); }
            M::Sala(Ev::Data(d)) => {
                let v: Value = serde_json::from_slice(&d).unwrap_or_default();
                if v["t"] == "relayed" && v["msg"]["t"] == "watch" && v["msg"]["on"] == true {
                    println!("{:.2}s {} pediu para ver", t0.elapsed().as_secs_f32(), v["from"]);
                    let (t, i) = (tx.clone(), viewers.lock().unwrap().len());
                    let k = p.call(v["from"].as_str().unwrap(), json!({ "seq": 1, "screens": ["Tela 1"] }), Kind::MediaOut { videos: 1, audio: com_som, hevc: true, max: 20_000_000 },
                        Arc::new(move |e| { let _ = t.send(M::Video(i, e)); }));
                    viewers.lock().unwrap().push((k, None));
                }
            }
            M::Video(i, Ev::Connected { codec }) => {
                println!("{:.2}s conectado, codec combinado {codec:?}", t0.elapsed().as_secs_f32());
                let id = LayerId { codec: codec.unwrap_or(Codec::H264), low: false, local: false };
                viewers.lock().unwrap()[i].1 = Some(id);
                out.set_layers(HashMap::from([(id, 4_000_000)]));
                out.key(id);
            }
            M::Video(i, Ev::KeyWanted(_)) => { keys += 1; if let Some(id) = viewers.lock().unwrap()[i].1 { out.key(id); } }
            M::Video(i, Ev::Bitrate(b)) => { if est.abs_diff(b) * 8 > est { println!("{:.2}s cabe {:.1} Mbps", t0.elapsed().as_secs_f32(), b as f64 / 1e6); } est = b; if let Some(id) = viewers.lock().unwrap()[i].1 { out.set_layers(HashMap::from([(id, (b * 9 / 10).clamp(1_000_000, 20_000_000) as u32)])); } }
            M::Video(_, Ev::Rtt(r)) => rtt = r,
            M::Video(_, Ev::Closed(w)) => println!("fechou: {w}"),
            _ => {}
        }
    }
    println!("fim: cabe {:.1} Mbps, ida e volta {rtt} ms, pedidos de quadro completo {keys}, voltas {}, quadros codificados {}", est as f64 / 1e6, out.frames(), N.load(std::sync::atomic::Ordering::Relaxed));
    p.destroy();
    std::thread::sleep(Duration::from_millis(300));
}
