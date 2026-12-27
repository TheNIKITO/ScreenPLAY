//! Teste do som inteiro, inaudível: tom de 440 Hz a -54 dB → Opus → rede com oscilação → alto-falante → captura do próprio programa.
//! uso: som <oscilação ms> <% de perda>
use screenplay::media::{audio, audio_in::mixer, opus};
use std::{time::{Duration, Instant}, thread::sleep};
use windows::Win32::{Media::Audio::AUDCLNT_BUFFERFLAGS_SILENT, System::{Com::{COINIT_MULTITHREADED, CoInitializeEx}, Threading::GetCurrentProcessId}};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (jit, loss): (u64, u64) = (a[1].parse().unwrap(), a[2].parse().unwrap());
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let id = mixer().add(1.0).unwrap();
    let (c, r) = audio::capture_process(unsafe { GetCurrentProcessId() }).expect("captura");
    let mut enc = opus::Encoder::new(160_000).unwrap();
    let t0 = Instant::now();
    let mut heard: Vec<f32> = vec![];
    let (mut seed, mut arrive) = (7u64, vec![]);
    let mut size = 0usize;
    for n in 0..300u64 {
        let pcm: Vec<f32> = (0..opus::FRAME).flat_map(|i| { let v = 0.002 * (std::f32::consts::TAU * 440.0 * ((n * 960 + i as u64) % 48000) as f32 / 48000.0).sin(); [v, v] }).collect();
        let d = enc.encode(&pcm);
        size += d.len();
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let extra = if jit > 0 { (seed >> 33) % jit } else { 0 };
        if (seed >> 40) % 100 >= loss { arrive.push((Duration::from_millis(n * 20 + extra), n * 960, d)); }
    }
    // A conexão entrega em ordem: um pacote atrasado segura os de trás.
    for i in 1..arrive.len() { arrive[i].0 = arrive[i].0.max(arrive[i - 1].0); }
    let mut it = arrive.into_iter().peekable();
    while t0.elapsed() < Duration::from_millis(6200) {
        while it.peek().is_some_and(|x| x.0 <= t0.elapsed()) { let (_, ts, d) = it.next().unwrap(); mixer().push(id, ts, Instant::now(), &d); }
        unsafe {
            while r.GetNextPacketSize().unwrap() > 0 {
                let (mut p, mut n, mut f) = (std::ptr::null_mut(), 0, 0);
                r.GetBuffer(&mut p, &mut n, &mut f, None, None).unwrap();
                if f & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { heard.extend(std::iter::repeat_n(0.0, n as usize)); }
                else { heard.extend(std::slice::from_raw_parts(p as *const f32, n as usize * 2).iter().step_by(2)); }
                r.ReleaseBuffer(n).unwrap();
            }
        }
        sleep(Duration::from_millis(2));
    }
    let _ = &c;
    let st = mixer().stats(id);
    let s0 = heard.iter().position(|v| v.abs() > 0.0005).unwrap_or(0);
    let s = &heard[s0..(s0 + 48000 * 5).min(heard.len())];
    let cross = s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let peak = s.iter().fold(0f32, |a, b| a.max(b.abs()));
    // Estalo = salto entre duas amostras muito maior que o de um tom limpo.
    let step = 0.002 * std::f32::consts::TAU * 440.0 / 48000.0;
    let clicks = s.windows(2).filter(|w| (w[1] - w[0]).abs() > step * 2.2).count();
    let quiet = s.chunks(480).filter(|c| c.iter().all(|v| v.abs() < 0.0003)).count() * 10;
    println!("oscilação {jit} ms, perda {loss}% → começou em {:.0} ms · {:.1} Hz · pico {peak:.4} · {clicks} estalos · {quiet} ms mudos · {:.0} kbps · {st:?}", s0 as f64 / 48.0, cross as f64 / (s.len() as f64 / 48000.0), size as f64 * 8.0 / 6000.0);
}
