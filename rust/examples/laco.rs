//! Dois lados da conexão no mesmo programa, com quadros numerados: mostra se algum some ou atrasa.
//! uso: laco <segundos> <bytes por quadro> [fps]
use screenplay::{net::rtc::*, rt};
use std::{sync::{Arc, Mutex, OnceLock, mpsc}, time::{Duration, Instant}};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (seg, size) = (a[1].parse::<u64>().unwrap(), a[2].parse::<usize>().unwrap());
    let fps: u64 = a.get(3).map_or(60, |x| x.parse().unwrap());
    if std::env::var("SP_1MS").is_ok() { unsafe { windows::Win32::Media::timeBeginPeriod(1); } }
    let _g = rt().enter();
    let (out, inn): (Arc<OnceLock<Handle>>, Arc<OnceLock<Handle>>) = Default::default();
    let (got_tx, got) = mpsc::channel::<(u32, Instant, bool)>();
    let (ready_tx, ready) = mpsc::channel::<()>();
    let bw = Arc::new(Mutex::new(vec![]));
    let t0 = Instant::now();
    let (o1, i1, b1) = (out.clone(), inn.clone(), bw.clone());
    let h = spawn(Kind::MediaOut { videos: 1, audio: false, hevc: true, max: 20_000_000 }, Arc::new(move |e| match e {
        Ev::Sdp { sdp, .. } => {
            let (o, i) = (o1.clone(), i1.clone());
            let got_tx = got_tx.clone();
            let h = spawn(Kind::MediaIn { offer: sdp, hevc: true }, Arc::new(move |e| match e {
                Ev::Sdp { sdp, .. } => { while o.get().is_none() { std::thread::yield_now(); } o.get().unwrap().send(Cmd::Answer(sdp)); }
                Ev::Candidate(c) => { o.get().unwrap().send(Cmd::Candidate(c)); }
                Ev::Video { data, intact, .. } => { let n = data[6..14].iter().fold(0u32, |a, b| a * 10 + (*b - 10) as u32); let _ = got_tx.send((n, Instant::now(), intact)); }
                Ev::Closed(w) => println!("recebe fechou {w}"),
                _ => {}
            }));
            let _ = i.set(h);
        }
        Ev::Candidate(c) => { if let Some(i) = i1.get() { i.send(Cmd::Candidate(c)); } }
        Ev::Connected { .. } => { let _ = ready_tx.send(()); }
        Ev::Bitrate(b) => b1.lock().unwrap().push((t0.elapsed().as_secs_f32(), b as f64 / 1e6)),
        Ev::Closed(w) => println!("manda fechou {w}"),
        _ => {}
    }));
    let _ = out.set(h);
    // O endereço da rede local vai na oferta/resposta; sem ele, espera o candidato.
    ready.recv_timeout(Duration::from_secs(10)).expect("não conectou");
    println!("conectou em {:.2}s", t0.elapsed().as_secs_f32());
    let start = Instant::now();
    let mut sent = vec![];
    for n in 0..(seg * fps) as u32 {
        let at = start + Duration::from_micros(n as u64 * 1_000_000 / fps);
        if let Some(d) = at.checked_duration_since(Instant::now()) { std::thread::sleep(d); }
        let key = n == 0;
        let mut d = vec![0, 0, 0, 1, if key { 0x26 } else { 0x02 }, 1];
        d.extend(format!("{n:08}").bytes().map(|b| b - b'0' + 10));
        d.resize(if key { 90_000 } else { size + (n as usize * 7919) % (size / 2 + 1) }, 0x55);
        sent.push(Instant::now());
        out.get().unwrap().send(Cmd::Video(Arc::new(VideoFrame { track: 0, codec: Codec::Hevc, key, at: Instant::now(), ts90: n as u64 * 90_000 / fps, data: d.into() })));
    }
    std::thread::sleep(Duration::from_millis(700));
    let g: Vec<_> = got.try_iter().collect();
    let ids: Vec<u32> = g.iter().map(|x| x.0).collect();
    let missing: Vec<u32> = (0..sent.len() as u32).filter(|n| !ids.contains(n)).collect();
    let mut lat: Vec<f64> = g.iter().map(|(n, t, _)| (*t - sent[*n as usize]).as_secs_f64() * 1e3).collect();
    lat.sort_by(f64::total_cmp);
    println!("mandados {} chegaram {} faltaram {} {:?}", sent.len(), ids.len(), missing.len(), &missing[..missing.len().min(25)]);
    println!("não contíguos {}, atraso ms: meio {:.1} 95% {:.1} pior {:.1}", g.iter().filter(|x| !x.2).count(), lat[lat.len() / 2], lat[lat.len() * 95 / 100], lat[lat.len() - 1]);
    let b = bw.lock().unwrap();
    println!("banda: {}", b.iter().step_by((b.len() / 14).max(1)).map(|(t, b)| format!("{t:.1}s {b:.1}")).collect::<Vec<_>>().join(" · "));
}
