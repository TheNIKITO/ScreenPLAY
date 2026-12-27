//! Os avisos sonoros do app (entrou, saiu, começou a transmitir…), feitos na hora com ondas simples.
use crate::media::audio_in::mixer;
use std::f64::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sfx { Join, Leave, Live, LiveEnd, Viewer, Message }

/// Toca o aviso sem segurar quem chamou. `volume` de 0.0 a 1.0 (0 = não toca nem abre o som).
/// Sai pela mesma saída das transmissões, por cima do que estiver tocando.
pub fn play(s: Sfx, volume: f32) { let v = volume.min(1.0); if v > 0.0 { mixer().beep(s, v); } }

/// (nota em Hz, quando começa, quanto dura): as mesmas da versão em Electron.
fn notes(s: Sfx) -> &'static [(f64, f64, f64)] {
    match s {
        Sfx::Join => &[(587.33, 0.0, 0.16), (880.0, 0.09, 0.24)],
        Sfx::Leave => &[(880.0, 0.0, 0.16), (523.25, 0.09, 0.26)],
        Sfx::Live => &[(523.25, 0.0, 0.3), (659.25, 0.07, 0.3), (783.99, 0.14, 0.3), (1046.5, 0.21, 0.4)],
        Sfx::LiveEnd => &[(783.99, 0.0, 0.24), (659.25, 0.07, 0.24), (523.25, 0.14, 0.3)],
        Sfx::Viewer => &[(1318.5, 0.0, 0.12), (1760.0, 0.06, 0.2)],
        Sfx::Message => &[(987.77, 0.0, 0.1), (1318.5, 0.07, 0.16)],
    }
}
const TAIL: f64 = 0.05;   // depois da nota sobra um restinho inaudível, para não estalar
/// Quantas amostras (48 kHz) o aviso tem.
pub fn len(s: Sfx) -> usize { (notes(s).iter().fold(0.0, |a: f64, n| a.max(n.1 + n.2 + TAIL)) * 48000.0) as usize }
/// A amostra `n` do aviso (a mesma nos dois lados): sobe em 15 ms e cai até sumir, em curva exponencial.
pub fn sample(s: Sfx, volume: f32, n: usize) -> f32 {
    let (t, top) = (n as f64 / 48000.0, 0.16 * volume as f64);
    let ramp = |a: f64, b: f64, k: f64| a * (b / a).powf(k);
    notes(s).iter().map(|&(f, at, dur)| {
        let t = t - at;
        if t < 0.0 || t >= dur + TAIL { return 0.0; }
        let gain = if t < 0.015 { ramp(0.0001, top, t / 0.015) } else if t < dur { ramp(top, 0.0001, (t - 0.015) / (dur - 0.015)) } else { 0.0001 };
        let p = (f * t).fract();
        gain * if matches!(s, Sfx::Join | Sfx::Leave) { if p < 0.25 { 4.0 * p } else if p < 0.75 { 2.0 - 4.0 * p } else { 4.0 * p - 4.0 } } else { (TAU * p).sin() }
    }).sum::<f64>() as f32
}
