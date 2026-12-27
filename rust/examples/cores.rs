//! As cores chegam iguais? Pega uma imagem com cores conhecidas, codifica, abre e compara. uso: cores <hevc|h264>
use screenplay::{media::{decode::*, encode::*, gpu::*}, net::rtc::Codec};
use std::{sync::{Arc, mpsc}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::{Direct3D11::*, Dxgi::Common::*}}};

/// Janela fora da tela com seis cores conhecidas, para conferir se chegam iguais do outro lado.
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
    let codec = if a[1] == "hevc" { Codec::Hevc } else { Codec::H264 };
    let (tx, rx) = mpsc::channel::<Packet>();
    let gpu = Gpu::get().unwrap();
    let img = imagem(&gpu);
    let mut e = Encoder::new(&gpu, codec, (960, 540), 30, 8_000_000, Arc::new(move |p| { let _ = tx.send(p); })).unwrap();
    let mut d = Decoder::new(&gpu, codec).unwrap();
    let mut out = vec![];
    for i in 0..12 { e.encode(&img, Instant::now(), i == 0).unwrap(); if out.len() > 1 { out.remove(0); } if let Ok(f) = rx.recv_timeout(Duration::from_millis(800)) { d.decode(&f.data, 0, &mut out).unwrap(); } }
    let p = out.last().expect("nada chegou");
    let mut desc = Default::default();
    unsafe { p.tex.GetDesc(&mut desc) };
    let mut s = Scaler::new(&gpu, (desc.Width, desc.Height), p.size, false).unwrap();
    let t = gpu.texture(p.size.0, p.size.1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET, Default::default()).unwrap();
    let all = RECT { left: 0, top: 0, right: p.size.0 as i32, bottom: p.size.1 as i32 };
    s.run(&p.tex, p.index, all, &t, all).unwrap();
    unsafe {
        let mut dd = D3D11_TEXTURE2D_DESC::default();
        t.GetDesc(&mut dd);
        dd.Usage = D3D11_USAGE_STAGING; dd.BindFlags = 0; dd.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut st = None;
        gpu.dev.CreateTexture2D(&dd, None, Some(&mut st)).unwrap();
        let st = st.unwrap();
        gpu.ctx.CopyResource(&st, &t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let px = |x: u32, y: u32| { let p = (m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize); (*p.add(2), *p.add(1), *p) };
        let mut worst = 0;
        for (i, c) in CORES.iter().enumerate() {
            let i = i as u32;
            let g = px(p.size.0 * (2 * (i % 3) + 1) / 6, p.size.1 * (2 * (i / 3) + 1) / 4);
            worst = worst.max((g.0 as i32 - c.0 as i32).abs()).max((g.1 as i32 - c.1 as i32).abs()).max((g.2 as i32 - c.2 as i32).abs());
            print!("{c:?}→{g:?}  ");
        }
        println!("\n{codec:?} {}x{} (textura {}x{}): maior diferença {worst}", p.size.0, p.size.1, desc.Width, desc.Height);
    }
}
