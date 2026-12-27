//! Confere a lista do que dá para transmitir sem mostrar nada do PC: só tamanhos, tempos e se a imagem veio.
use screenplay::media::{capture::Source, sources};
use std::time::Instant;
fn main() {
    let t = Instant::now();
    let l = sources::list();
    println!("{} monitores e {} janelas em {:.1} ms", l.iter().filter(|i| i.screen()).count(), l.iter().filter(|i| !i.screen()).count(), t.elapsed().as_secs_f32() * 1000.0);
    let all = Instant::now();
    for i in &l {
        let t = Instant::now();
        let p = sources::thumb(i.source, (300, 169));
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let t = Instant::now();
        let icon = match i.source { Source::Window(h) => sources::icon(h), _ => None };
        let ic = t.elapsed().as_secs_f32() * 1000.0;
        // Quanto a imagem varia: 0 = lisa (preta ou de uma cor só).
        let vary = p.as_ref().map(|p| { let px = &p.frames[0].px; let v: Vec<f32> = px.chunks_exact(4).map(|c| (c[0] as f32 + c[1] as f32 + c[2] as f32) / 3.0).collect(); let m = v.iter().sum::<f32>() / v.len() as f32; (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() });
        println!("{} nome de {} letras · miniatura {} em {ms:.1} ms, variação {:.0} · ícone {} em {ic:.1} ms", if i.screen() { "monitor" } else { "janela " }, if i.screen() { i.label.clone() } else { i.label.chars().count().to_string() },
            p.as_ref().map_or("não veio".into(), |p| format!("{}x{}", p.w, p.h)), vary.unwrap_or(0.0), icon.map_or("não veio".into(), |p| format!("ok ({} pontos cheios)", p.frames[0].px.chunks_exact(4).filter(|c| c[3] > 200).count())));
    }
    println!("tudo em {:.0} ms", all.elapsed().as_secs_f32() * 1000.0);
}
