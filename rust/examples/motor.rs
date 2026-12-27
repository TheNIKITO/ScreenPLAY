//! Teste do motor de vídeo sozinho: captura um monitor, codifica, abre de novo e mede. Nada é gravado nem mostrado.
//! uso: motor <hevc|h264> <monitor> <segundos> [kbps]
use screenplay::{media::{capture::*, decode::*, gpu::*, video_out::*}, net::rtc::{Codec, VideoFrame}};
use std::{collections::HashMap, sync::{Arc, mpsc}, time::{Duration, Instant}};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let codec = if a[1] == "hevc" { Codec::Hevc } else { Codec::H264 };
    let (mon, seg) = (a[2].parse::<usize>().unwrap(), a[3].parse::<u64>().unwrap());
    let kbps: u32 = a.get(4).map_or(20000, |x| x.parse().unwrap());
    let s = screens();
    println!("{} monitores; HEVC abre aqui: {}", s.len(), hevc_ok());
    let (tx, rx) = mpsc::channel::<Arc<VideoFrame>>();
    let id = LayerId { codec, low: false, local: false };
    let v = VideoOut::start(0, Source::Screen(s[mon].handle), Quality { w: 1920, h: 1080, fps: 60 }, Arc::new(move |_, f| { let _ = tx.send(f); }), None);
    v.set_layers(HashMap::from([(id, kbps * 1000)]));
    let gpu = Gpu::get().unwrap();
    let mut d = Decoder::new(&gpu, codec).unwrap();
    let t0 = Instant::now();
    let (mut n, mut keys, mut bytes, mut imgs, mut size) = (0u32, 0u32, 0usize, 0u32, (0, 0));
    let (mut enc, mut dec, mut gaps, mut last) = (vec![], vec![], vec![], None::<u64>);
    let mut out = vec![];
    while t0.elapsed() < Duration::from_secs(seg) {
        if v.gone() { println!("parou sozinho"); break; }
        let Ok(f) = rx.recv_timeout(Duration::from_millis(300)) else { continue };
        enc.push(f.at.elapsed().as_secs_f64() * 1e3);
        if let Some(l) = last { gaps.push((f.ts90 - l) as f64 / 90.0); }
        last = Some(f.ts90);
        n += 1; keys += f.key as u32; bytes += f.data.len();
        let t = Instant::now();
        out.clear();
        if let Err(e) = d.decode(&f.data, f.ts90 as i64, &mut out) { println!("não abriu: {e}"); break; }
        dec.push(t.elapsed().as_secs_f64() * 1e3);
        imgs += out.len() as u32;
        if let Some(p) = out.last() { size = p.size; }
        if n == 200 { v.key(id); }
    }
    let q = |v: &mut Vec<f64>, p: f64| { v.sort_by(f64::total_cmp); v.get((v.len() as f64 * p) as usize).copied().unwrap_or(0.0) };
    println!("{codec:?} {}x{}: {:.1} quadros/s, {imgs} abertos de {n}, {keys} completos, {:.1} Mbps", size.0, size.1, n as f64 / t0.elapsed().as_secs_f64(), bytes as f64 * 8.0 / t0.elapsed().as_secs_f64() / 1e6);
    println!("captura→codificado ms: meio {:.1} · 95% {:.1} · pior {:.1} | abrir ms: meio {:.1} · 95% {:.1}", q(&mut enc, 0.5), q(&mut enc, 0.95), q(&mut enc, 0.999), q(&mut dec, 0.5), q(&mut dec, 0.95));
    println!("intervalo entre quadros ms: 5% {:.1} · meio {:.1} · 95% {:.1} · 99% {:.1}", q(&mut gaps, 0.05), q(&mut gaps, 0.5), q(&mut gaps, 0.95), q(&mut gaps, 0.99));
}
