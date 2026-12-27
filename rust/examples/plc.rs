//! Só contas, sem tocar: o que o decodificador inventa quando falta um pacote.
use screenplay::media::opus;
fn main() {
    let mut enc = opus::Encoder::new(160_000).unwrap();
    let pk: Vec<Vec<u8>> = (0..100u64).map(|n| enc.encode(&(0..opus::FRAME).flat_map(|i| { let v = 0.002 * (std::f32::consts::TAU * 440.0 * ((n * 960 + i as u64) % 48000) as f32 / 48000.0).sin(); [v, v] }).collect::<Vec<_>>())).collect();
    let peak = |v: &[f32]| v.iter().fold(0f32, |a, b| a.max(b.abs()));
    for (name, mode) in [("nada perdido", 0), ("inventa (PLC)", 1), ("recupera (FEC)", 2), ("PLC de 2 e FEC", 3), ("PLC com espaço de 5760", 4)] {
        let mut d = opus::Decoder::new().unwrap();
        let mut worst = (0f32, 0);
        let mut n = 0;
        while n < 100 {
            let mut o = vec![];
            if n % 10 == 5 && mode > 0 {
                match mode {
                    1 => { d.decode(None, false, 960, &mut o); }
                    2 => { d.decode(Some(&pk[n + 1]), true, 960, &mut o); }
                    3 => { d.decode(None, false, 960, &mut o); d.decode(None, false, 960, &mut o); n += 2; d.decode(Some(&pk[n + 1]), true, 960, &mut o); }
                    _ => { d.decode(None, false, 5760, &mut o); }
                }
            } else { d.decode(Some(&pk[n]), false, 5760, &mut o); }
            let p = peak(&o);
            if p > worst.0 { worst = (p, n); }
            n += 1;
        }
        println!("{name}: pico {:.4} no pacote {}", worst.0, worst.1);
    }
}
