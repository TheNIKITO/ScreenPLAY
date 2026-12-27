//! Teste das peças de apoio (sons, desenhos, imagens e Windows). Não abre janela na tela, não faz barulho e não
//! encosta no que está copiado: copiar, colar e arrastar rodam numa "estação" do Windows só deste teste.
//! uso: apoio [pasta com imagens de teste e respostas .ref] [pasta para as figuras]
use screenplay::{icons, media::{audio_in::mixer, gpu::create_device}, os, picture, sfx::{self, Sfx}};
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::{Common::*, *}, Dxgi::{Common::*, IDXGIDevice}, Gdi::*},
        System::{Com::*, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::*, Power::*, SystemServices::MODIFIERKEYS_FLAGS, Threading::{GetCurrentProcess, GetPriorityClass}},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Interface, PCWSTR, w},
};
use windows_numerics::{Matrix3x2, Vector2};

const ALL: [Sfx; 6] = [Sfx::Join, Sfx::Leave, Sfx::Live, Sfx::LiveEnd, Sfx::Viewer, Sfx::Message];

fn sounds(dir: Option<&Path>) {
    for (i, s) in ALL.into_iter().enumerate() {
        let v: Vec<f32> = (0..sfx::len(s)).map(|n| sfx::sample(s, 1.0, n)).collect();
        let peak = v.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        assert!(v[0].abs() < 1e-3 && v.last().unwrap().abs() < 1e-3, "{s:?}: estala na ponta");
        assert!((0.12..0.5).contains(&peak), "{s:?}: volume {peak}");
        assert!(sfx::sample(s, 1.0, sfx::len(s) + 10) == 0.0);
        // Contra o som feito pelo próprio navegador da versão em Electron (arquivo de amostras, sem tocar).
        if let Some(r) = dir.and_then(|d| std::fs::read(d.join(format!("som{i}.f32"))).ok()) {
            let r: Vec<f32> = r.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            let worst = v.iter().zip(&r).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            println!("  {s:?}: {} ms, pico {peak:.3}, maior diferença do navegador {worst:.5}", v.len() / 48);
            assert!(worst < 0.004, "{s:?}: diferente do navegador");
        }
    }
    // Volume zero não abre nada; quase zero (inaudível) abre, toca e fecha sozinho.
    sfx::play(Sfx::Live, 0.0);
    assert!(!mixer().open(), "abriu o som à toa");
    let t = Instant::now();
    sfx::play(Sfx::Message, 0.002);
    let back = t.elapsed();
    sfx::play(Sfx::Join, 0.002);
    assert!(mixer().open() && back < Duration::from_millis(30), "play segurou quem chamou: {back:?}");
    while mixer().open() { assert!(t.elapsed() < Duration::from_secs(4), "o som ficou aberto"); std::thread::sleep(Duration::from_millis(10)); }
    println!("  play voltou em {back:?}; saída aberta por {:?}", t.elapsed());
    // Escuta só este programa (nada do que a pessoa estiver ouvindo) e confere o aviso que saiu, baixinho demais para ouvir.
    let heard = std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (c, r) = screenplay::media::audio::capture_process(std::process::id()).ok()?;
        sfx::play(Sfx::Live, 0.002);
        let (t, mut v) = (Instant::now(), vec![]);
        while t.elapsed() < Duration::from_millis(1300) {
            std::thread::sleep(Duration::from_millis(8));
            while r.GetNextPacketSize().is_ok_and(|n| n > 0) {
                let (mut p, mut n, mut f) = (std::ptr::null_mut(), 0, 0);
                r.GetBuffer(&mut p, &mut n, &mut f, None, None).ok()?;
                v.extend(std::slice::from_raw_parts(p as *const f32, n as usize * 2).chunks_exact(2).map(|x| x[0]));
                r.ReleaseBuffer(n).ok()?;
            }
        }
        let _ = c.Stop();
        Some(v)
    }).join().unwrap();
    match heard {
        None => println!("  (este Windows não deixa escutar só o próprio programa)"),
        Some(v) => {
            let want: Vec<f32> = (0..sfx::len(Sfx::Live)).map(|n| sfx::sample(Sfx::Live, 0.002, n)).collect();
            let peak = v.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            // Encaixa o que saiu no que devia sair (o começo é incerto) e mede a semelhança.
            let dot = |o: usize| v[o..].iter().zip(&want).map(|(a, b)| (*a * *b) as f64).sum::<f64>();
            let e = |x: &[f32]| x.iter().map(|a| (*a * *a) as f64).sum::<f64>().sqrt();
            let at = (0..v.len().saturating_sub(want.len())).max_by(|a, b| dot(*a).total_cmp(&dot(*b)));
            let same = at.map_or(0.0, |o| dot(o) / (e(&v[o..o + want.len()]) * e(&want)).max(1e-12));
            println!("  o que saiu do programa: pico {peak:.6} (feito: {:.6}), semelhança {:.2}%", want.iter().fold(0.0f32, |a, x| a.max(x.abs())), same * 100.0);
            if let (Some(o), Some(d)) = (at, std::env::var_os("OUVIDO")) { std::fs::write(&d, v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).unwrap(); std::fs::write(PathBuf::from(d).with_extension("certo"), want.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).unwrap(); println!("  começo em {o}"); }
            assert!(peak == 0.0 || same > 0.9, "saiu diferente");
        }
    }
    let wait = |ms: u64| { let t = Instant::now(); while mixer().open() { assert!(t.elapsed() < Duration::from_millis(ms), "o som ficou aberto"); std::thread::sleep(Duration::from_millis(10)); } t.elapsed() };
    wait(2000);
    // Saída que não existe mais (fone desligado): vai para a padrão.
    mixer().device(Some("{saida-que-nao-existe}".into()));
    sfx::play(Sfx::Message, 0.002);
    assert!(mixer().open());
    wait(3000);
    mixer().device(None);
    // Aviso por cima de uma transmissão aberta: não fecha o som dela; depois que ela sai, fecha.
    let id = mixer().add(0.0).unwrap();
    for _ in 0..30 { sfx::play(Sfx::Message, 0.001); }
    std::thread::sleep(Duration::from_millis(1300));
    assert!(mixer().open(), "o aviso fechou o som da transmissão");
    mixer().remove(id);
    println!("ok sons (fechou {:?} depois da última transmissão)", wait(3500));
}

/// Uma telinha de desenho sem janela.
struct Canvas { d2: ID2D1DeviceContext5, f: ID2D1Factory1, size: u32 }
impl Canvas {
    unsafe fn new(size: u32) -> Canvas {
        unsafe {
            let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let d = f.CreateDevice(&create_device(false).unwrap().0.cast::<IDXGIDevice>().unwrap()).unwrap();
            Canvas { d2: d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap().cast().unwrap(), f, size }
        }
    }
    unsafe fn draw(&self, paint: impl Fn(&ID2D1DeviceContext5)) -> Vec<u8> {
        unsafe {
            let p = |o| D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: o, ..Default::default() };
            let s = D2D_SIZE_U { width: self.size, height: self.size };
            let t = self.d2.CreateBitmap(s, None, 0, &p(D2D1_BITMAP_OPTIONS_TARGET)).unwrap();
            let r = self.d2.CreateBitmap(s, None, 0, &p(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)).unwrap();
            self.d2.SetTarget(&t);
            self.d2.BeginDraw();
            self.d2.Clear(None);
            paint(&self.d2);
            self.d2.EndDraw(None, None).unwrap();
            r.CopyFromBitmap(None, &t, None).unwrap();
            let m = r.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let v = (0..self.size as usize).flat_map(|y| std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), self.size as usize * 4).to_vec()).collect();
            r.Unmap().unwrap();
            v
        }
    }
    unsafe fn icon(&self, d2: &ID2D1DeviceContext5, i: &icons::Icon) {
        unsafe {
            let style = self.f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() }, None).unwrap();
            let white = d2.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None).unwrap();
            for s in &i.shapes {
                let g = self.f.CreatePathGeometry().unwrap();
                let k = g.Open().unwrap();
                let mut open = false;
                for x in &s.segs {
                    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
                    match *x {
                        icons::Seg::Move(x, y) => { if open { k.EndFigure(D2D1_FIGURE_END_OPEN); } k.BeginFigure(v(x, y), if s.fill { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW }); open = true; }
                        icons::Seg::Line(x, y) => k.AddLine(v(x, y)),
                        icons::Seg::Curve(c) => k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(c[0], c[1]), point2: v(c[2], c[3]), point3: v(c[4], c[5]) }),
                        icons::Seg::Close => { k.EndFigure(D2D1_FIGURE_END_CLOSED); open = false; }
                    }
                }
                if open { k.EndFigure(D2D1_FIGURE_END_OPEN); }
                k.Close().unwrap();
                if s.fill { d2.FillGeometry(&g, &white, None) } else { d2.DrawGeometry(&g, &white, s.width, &style) }
            }
        }
    }
}
/// Os meus traços contra o leitor de SVG do próprio Windows.
fn drawings(out: Option<&Path>) {
    unsafe {
        const K: u32 = 8;
        let c = Canvas::new(24 * K);
        assert!(icons::get("não existe").is_none() && icons::get("smile").is_some());
        for i in icons::all() {
            let (width, svg) = icons::source(i.name).unwrap();
            assert!(!i.shapes.is_empty() && icons::all().iter().filter(|x| x.name == i.name).count() == 1, "{}", i.name);
            let paint = if width == 0.0 { "fill='#fff'".into() } else { format!("fill='none' stroke='#fff' stroke-width='{width}' stroke-linecap='round' stroke-linejoin='round'") };
            let doc = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' width='24' height='24' {paint}>{svg}</svg>");
            let stream = SHCreateMemStream(Some(doc.as_bytes())).unwrap();
            let doc = c.d2.CreateSvgDocument(&stream, D2D_SIZE_F { width: 24.0, height: 24.0 }).unwrap();
            let zoom = Matrix3x2 { M11: K as f32, M22: K as f32, ..Default::default() };
            let mine = c.draw(|d| { d.SetTransform(&zoom); c.icon(d, i); });
            let theirs = c.draw(|d| { d.SetTransform(&zoom); d.DrawSvgDocument(&doc); });
            let ink: u64 = theirs.iter().map(|v| *v as u64).sum();
            let off: u64 = mine.iter().zip(&theirs).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            assert!(ink > 0 && off * 200 < ink, "{}: {:.2}% diferente", i.name, off as f64 * 100.0 / ink as f64);
        }
        // Os casos que os desenhos de hoje não usam: relativos, colados, refletidos, elipse girada, polígonos.
        for svg in ["<path d='M2 12q3-8 6 0t6 0T20 12'/>", "<path d='M3 12c1-6 4-6 5 0s4 6 5 0S17 6 21 12'/>", "<path d='M6 12a6 3 30 1012.5.5'/>", "<path d='M4 4a.5.25 0 01.5.5l3e0 1.5e1-2-2z'/>",
                    "<polyline points='3,20 9,4 15 20 21,4'/>", "<polygon points='12,3 21,20 3,20'/>", "<line x1='3' y1='4' x2='20' y2='19'/>", "<ellipse cx='12' cy='12' rx='9' ry='4'/>", "<rect x='3' y='5' width='18' height='12'/>", "<rect x='3' y='5' width='18' height='12' rx='7' ry='3'/>",
                    "<path d='M5 5h6v6H5zl8 8h3'/>", "<path d='M2 2 10 4 6 12m4 0 3 3 4-6'/>"] {
            let i = icons::Icon { name: "", shapes: icons::shapes(&svg.replace('\'', "\""), 1.5) };
            let doc = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' width='24' height='24' fill='none' stroke='#fff' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'>{svg}</svg>");
            let doc = c.d2.CreateSvgDocument(&SHCreateMemStream(Some(doc.as_bytes())).unwrap(), D2D_SIZE_F { width: 24.0, height: 24.0 }).unwrap();
            let zoom = Matrix3x2 { M11: K as f32, M22: K as f32, ..Default::default() };
            let (mine, theirs) = (c.draw(|d| { d.SetTransform(&zoom); c.icon(d, &i); }), c.draw(|d| { d.SetTransform(&zoom); d.DrawSvgDocument(&doc); }));
            let ink: u64 = theirs.iter().map(|v| *v as u64).sum();
            let off: u64 = mine.iter().zip(&theirs).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            assert!(ink > 0 && off * 100 < ink, "{svg}: {:.2}% diferente", off as f64 * 100.0 / ink.max(1) as f64);
        }
        for bad in ["<path d=''/>", "<path d='M'/>", "<path d='L5 5'/>", "<path d='M1 1a1 1 0 5 5 9 9'/>", "<path d='M1 1 L'/>", "<path", "<circle r='x'/>", "<path d='M1 1zz 5'/>", "<polyline points='1'/>", "é<é"] { let _ = icons::shapes(&bad.replace('\'', "\""), 2.0); }
        if let Some(out) = out {
            let n = icons::all().len() as u32;
            let (cols, cell) = (10, 84);
            let sheet = Canvas::new(cols * cell);
            let px = sheet.draw(|d| {
                d.Clear(Some(&D2D1_COLOR_F { r: 0.08, g: 0.09, b: 0.1, a: 1.0 }));
                for (k, i) in icons::all().iter().enumerate() { let k = k as u32; d.SetTransform(&Matrix3x2 { M11: 2.0, M22: 2.0, M31: (k % cols * cell + 18) as f32, M32: (k / cols * cell + 18) as f32, ..Default::default() }); sheet.icon(d, i); }
            });
            std::fs::write(out.join("icones.png"), picture::png(cols * cell, cols * cell, &px).unwrap()).unwrap();
            println!("  folha com {n} desenhos em icones.png");
        }
    }
    println!("ok desenhos ({} conferidos com o SVG do Windows)", icons::all().len());
}

fn difference(a: &[u8], b: &[u8]) -> f32 { a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f32 / a.len() as f32 }
fn images(dir: &Path, out: Option<&Path>) {
    let t0 = Instant::now();
    assert!(picture::webp_ok(), "este Windows não abre webp");
    let mut n = 0;
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    for r in names.iter().filter(|p| p.extension().is_some_and(|e| e == "ref")) {
        let (file, b) = (r.with_extension(""), std::fs::read(r).unwrap());
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let (w, h, frames, tol, max) = (u(0), u(4), u(8) as usize, f32::from_bits(u(12)), u(16));
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&file).unwrap();
        let p = picture::decode(&bytes, if max == 0 { 4000 } else { max }).unwrap_or_else(|| panic!("{name}: não abriu"));
        assert_eq!((p.w, p.h, p.frames.len()), (w, h, frames), "{name}: tamanho ou quadros");
        if max == 0 { assert_eq!(picture::size(&bytes), Some((w, h)), "{name}: size()"); }
        let mut worst = 0.0f32;
        for (i, f) in p.frames.iter().enumerate() {
            let at = 20 + i * (4 + (w * h * 4) as usize);
            if frames > 1 { assert_eq!(f.ms, u(at), "{name}: tempo do quadro {i}"); }
            worst = worst.max(difference(&f.px, &b[at + 4..at + 4 + (w * h * 4) as usize]));
        }
        println!("  {name}: diferença média {worst:.2} (limite {tol:.2})");
        if worst > tol { if let Some(o) = out { std::fs::write(o.join(format!("{name}.saiu.png")), picture::png(w, h, &picture::straight(&p.frames[0].px)).unwrap()).unwrap(); } }
        assert!(worst <= tol, "{name}: imagem diferente");
        n += 1;
    }
    // Impressão em CMYK: papel branco, preto e vermelho no lugar.
    let p = picture::decode(&std::fs::read(dir.join("cmyk.jpg")).unwrap(), 500).unwrap();
    let at = |x: usize| { let i = (30 * p.w as usize + x) * 4; let v = &p.frames[0].px[i..i + 3]; [v[2], v[1], v[0]] };
    let (white, cyan, black, red) = (at(10), at(30), at(90), at(110));
    println!("  cmyk: branco {white:?} ciano {cyan:?} preto {black:?} vermelho {red:?}");
    assert!(white.iter().all(|v| *v > 245) && black.iter().all(|v| *v < 70) && cyan[0] < 90 && cyan[2] > 170 && red[0] > 180 && red[1] < 90, "cores trocadas no cmyk");

    // Foto de perfil: o corte sai do lugar certo, também na foto deitada do celular.
    for (name, x, y, side) in [("comum.png", 200usize, 110usize, 60usize), ("gira6.jpg", 6, 40, 30), ("gira3.jpg", 50, 4, 44), ("anima1.gif", 0, 0, 40)] {
        let (b, file) = (std::fs::read(dir.join(format!("{name}.ref"))).unwrap(), std::fs::read(dir.join(name)).unwrap());
        let w = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        let a = picture::from_url(&picture::avatar(&file, x as f32, y as f32, side as f32).unwrap(), 1000).unwrap();
        // Compara cor média de cada quarto do recorte.
        for (qx, qy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let mean = |px: &[u8], w: usize, x: usize, y: usize, s: usize| { let mut t = [0u64; 3]; for j in 0..s { for i in 0..s { for c in 0..3 { t[c] += px[((y + j) * w + x + i) * 4 + c] as u64; } } } t.map(|v| v as f32 / (s * s) as f32) };
            let (got, want) = (mean(&a.frames[0].px, 160, qx * 80, qy * 80, 80), mean(&b[24..], w, x + qx * side / 2, y + qy * side / 2, side / 2));
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 6.0), "{name}: quarto {qx},{qy}: {got:?} em vez de {want:?}");
        }
    }

    // Fotos de perfil e o que vai na conversa.
    for f in names.iter().filter(|p| p.extension().is_none_or(|e| e != "ref" && e != "f32")) {
        let (name, bytes) = (f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(f).unwrap());
        let (w, h) = picture::size(&bytes).unwrap();
        let side = w.min(h) as f32;
        for (x, y, s) in [((w as f32 - side) / 2.0, (h as f32 - side) / 2.0, side), (-50.0, f32::NAN, 1e9), (w as f32 * 0.6, h as f32 * 0.7, side * 0.2)] {
            let u = picture::avatar(&bytes, x, y, s).unwrap_or_else(|| panic!("{name}: foto de perfil"));
            let p = picture::from_url(&u, 1000).unwrap();
            assert!((p.w, p.h) == (160, 160) && u.len() <= 150_000 && (u.starts_with("data:image/jpeg;base64,") || u.starts_with("data:image/png;base64,")), "{name}: {} letras", u.len());
        }
        let t = Instant::now();
        let r = picture::ready(bytes.clone(), &name).unwrap_or_else(|| panic!("{name}: não ficou pronta"));
        let (full, thumb) = (picture::decode(&r.bytes, 4000).unwrap(), picture::from_url(&r.thumb, 4000).unwrap());
        assert!(r.thumb.len() <= 78_000 && r.bytes.len() <= screenplay::data::FILE_MAX && full.w.max(full.h) <= 2048 && (r.w, r.h) == (w, h), "{name}");
        assert_eq!(picture::kind(&r.bytes).unwrap().mime(), r.mime, "{name}");
        // Do jeito que o banco e os outros apps aceitam: data:image/(webp|jpeg|png|gif);base64,letras
        let (k, d) = r.thumb.strip_prefix("data:image/").unwrap().split_once(";base64,").unwrap();
        assert!(["jpeg", "png", "gif"].contains(&k) && d.bytes().all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c)), "{name}: miniatura fora do formato");
        assert!(r.name.len() <= 120 && r.name.ends_with(match &*r.mime { "image/gif" => ".gif", "image/png" => ".png", _ => ".jpg" }), "{}", r.name);
        assert!((thumb.w as f32 / thumb.h as f32 - w as f32 / h as f32).abs() < 0.03, "{name}: miniatura deformada");
        if name.starts_with("anima") { assert!(thumb.frames.len() == 6 && r.bytes == bytes, "{name}: parou de animar"); }
        assert!(!r.bytes.windows(4).any(|x| x == b"Exif"), "{name}: levou os dados da câmera junto");
        if name.starts_with("so_") || name.starts_with("grande") {
            println!("  {name}: {w}×{h} {} KB → {} {} KB, miniatura {}×{} {} {} letras, {:?}", bytes.len() / 1024, r.mime, r.bytes.len() / 1024, thumb.w, thumb.h, &r.thumb[11..15], r.thumb.len(), t.elapsed());
            if let Some(o) = out { std::fs::write(o.join(format!("{name}.mini.png")), picture::to_png(&screenplay::fb::jwt::b64(r.thumb.split_once(',').unwrap().1).unwrap()).unwrap()).unwrap(); }
        }
    }
    println!("ok imagens ({n} comparadas com o PIL) em {:?}", t0.elapsed());
}

/// Arquivos estragados e mentirosos: pode não abrir, mas nunca derruba o app nem demora.
fn broken(dir: &Path) {
    let t0 = Instant::now();
    let mut seed = std::env::var("SEMENTE").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut rnd = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n.max(1) as u64) as usize };
    let (mut opened, mut total, mut slow) = (0, 0, (Duration::ZERO, String::new()));
    for f in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_none_or(|e| e != "ref" && e != "f32")) {
        let good = std::fs::read(&f).unwrap();
        if good.len() > 400_000 { continue; }
        for k in 0..60 {
            let mut b = good.clone();
            if k % 3 == 0 { b.truncate(rnd(b.len())); } else { for _ in 0..1 + rnd(12) { let top = if k % 3 == 1 { 200.min(b.len()) } else { b.len() }; let i = rnd(top); b[i] = rnd(256) as u8; } }
            let t = Instant::now();
            let p = picture::decode(&b, 480);
            if let Some(p) = &p { opened += 1; assert!(p.w <= 480 && p.h <= 480 && p.frames.iter().all(|f| f.px.len() == (p.w * p.h * 4) as usize)); }
            if k % 6 == 0 { let _ = (picture::size(&b), picture::ready(b.clone(), "x"), picture::avatar(&b, 0.0, 0.0, 100.0)); }
            total += 1;
            if t.elapsed() > slow.0 { slow = (t.elapsed(), f.file_name().unwrap().to_string_lossy().into_owned()); }
        }
    }
    // Diz que tem 60.000 × 60.000 pontos.
    let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec(); huge.extend([0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60, 8, 6, 0, 0, 0]);
    let mut gif = b"GIF89a\xff\xff\xff\xff\0\0\0,".to_vec(); gif.extend([0; 40]);
    for b in [&b""[..], b"GIF8", b"BM", b"\x89PNG", b"\xff\xd8\xff", b"RIFF\0\0\0\0WEBP", b"<svg/>", &huge, &gif] { assert!(picture::decode(b, 480).is_none() && picture::ready(b.to_vec(), "x").is_none() && picture::avatar(b, 0.0, 0.0, 1.0).is_none()); let _ = picture::size(b); }
    for u in ["", "data:", "data:image/png;base64,", "data:image/png;base64,!!!!", "http://x/y.png"] { assert!(picture::from_url(u, 100).is_none()); }
    assert!(picture::png(0, 0, &[]).is_none() && picture::png(5, 5, &[0; 3]).is_none());
    println!("ok arquivos estragados ({opened} de {total} ainda abriram, pior tempo {:?} em {}) em {:?}", slow.0, slow.1, t0.elapsed());
}

fn general() {
    let url = |u: &str| os::clean_url(u);
    assert_eq!(url(" HTTPS://Exemplo.com/a b"), None);
    assert_eq!(url("https://exemplo.com/a?b=\"c\"&d=é|x").as_deref(), Some("https://exemplo.com/a?b=%22c%22&d=%C3%A9%7Cx"));
    for u in ["file:///c:/windows/system32/calc.exe", "calc.exe", "c:\\x.bat", "javascript:alert(1)", "ms-settings:", "https://", "http:///x", "https://a\nb", "\\\\pc\\pasta", "https:/a.com", ""] { assert!(url(u).is_none() && !os::open_url(u), "{u}"); }
    for (a, b) in [("foto.png", "foto.png"), ("../../a/..\\b?.txt", "b_.txt"), ("  oi. ", "oi"), ("", "arquivo"), ("...", "arquivo"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("compra.txt", "compra.txt"), ("a:b*c|d<e>\"f\".zip", "a_b_c_d_e__f_.zip"), ("nota\u{7}fiscal\n.pdf", "nota_fiscal_.pdf"), ("a/", "arquivo")] { assert_eq!(os::safe_name(a), b, "{a:?}"); }
    let long = os::safe_name(&format!("{}.mp4", "ç".repeat(400)));
    assert!(long.ends_with(".mp4") && long.chars().count() <= 150);
    let dir = std::env::temp_dir().join(format!("sp-apoio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for want in ["foto.png", "foto (1).png", "foto (2).png"] { let p = os::unique_path(&dir, "foto.png"); assert_eq!(p, dir.join(want)); std::fs::write(p, b"x").unwrap(); }
    std::fs::create_dir(dir.join("pasta")).unwrap();
    assert_eq!(os::unique_path(&dir, "pasta"), dir.join("pasta (1)"));
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(os::downloads().is_dir(), "{:?}", os::downloads());
    println!("  tipos: txt={} mp4={} sem={:?}", os::mime("a.TXT"), os::mime("b.mp4"), os::mime("c.naoexiste9"));
    assert_eq!((&*os::mime("a.txt"), &*os::mime("x.png"), &*os::mime("semponto"), &*os::mime("x.a b")), ("text/plain", "image/png", "", ""));
    assert!(os::idle_secs() < 60 * 60 * 24 * 40);
    // Tela acesa: cria numa thread e solta em outra; confere com o próprio Windows.
    let state = || { let mut v = 0u32; let _ = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some(&mut v as *mut _ as *mut _), 4) }; v & 3 };
    let before = state();
    let a = std::thread::spawn(os::awake).join().unwrap();
    let during = state();
    std::thread::spawn(move || drop(a)).join().unwrap();
    println!("  energia: antes {before:b}, com o app {during:b}, depois {:b} (1 = PC, 10 = tela)", state());
    assert_eq!(during, 3, "a tela apagaria");
    assert_eq!(state(), before, "ficou preso");
    let class = || unsafe { GetPriorityClass(GetCurrentProcess()) };
    let normal = class();
    { let _b = os::boost(); assert_eq!(class(), 0x8000, "não subiu na fila"); }
    assert_eq!(class(), normal);
    // Janelas de arquivo: sempre em "apartamento", chame de onde chamar, e sem mudar a thread de quem chamou.
    let kind = || unsafe { let (mut a, mut q) = (APTTYPE(-9), APTTYPEQUALIFIER(0)); let r = CoGetApartmentType(&mut a, &mut q); if r.is_err() { None } else { Some((a.0, q.0)) } };
    for start in [None, Some(COINIT_MULTITHREADED), Some(COINIT_APARTMENTTHREADED)] {
        std::thread::spawn(move || {
            if let Some(m) = start { unsafe { CoInitializeEx(None, m) }.unwrap(); }
            let before = kind();
            let inside = os::sta(kind).unwrap().0;
            assert!(inside == APTTYPE_STA.0 || inside == APTTYPE_MAINSTA.0, "{start:?}: {inside}");
            assert_eq!(kind(), before, "{start:?}: mudou a thread de quem chamou");
        }).join().unwrap();
    }
    println!("ok geral");
}

// ---------------- na estação separada ----------------
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowStationW(name: PCWSTR, flags: u32, access: u32, sec: *const core::ffi::c_void) -> isize;
    fn SetProcessWindowStation(h: isize) -> BOOL;
    fn CreateDesktopW(name: PCWSTR, device: PCWSTR, mode: *const core::ffi::c_void, flags: u32, access: u32, sec: *const core::ffi::c_void) -> isize;
    fn SetThreadDesktop(h: isize) -> BOOL;
    fn GetThreadDesktop(thread: u32) -> isize;
    fn GetUserObjectInformationW(h: isize, index: i32, info: *mut u16, len: u32, need: *mut u32) -> BOOL;
}
static SHOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT { if m >= 0xc000 && m == os::show_msg("teste-apoio") { SHOWN.fetch_add(1, std::sync::atomic::Ordering::SeqCst); } unsafe { DefWindowProcW(h, m, a, b) } }
fn pump(ms: u64) { let t = Instant::now(); unsafe { let mut m = MSG::default(); while t.elapsed() < Duration::from_millis(ms) { while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } std::thread::sleep(Duration::from_millis(2)); } } }

fn station(second: bool, dir: Option<PathBuf>) {
    unsafe {
        // Sem nome, o Windows cria uma só para este programa. Se não for separada mesmo, não encosta em nada.
        let ws = CreateWindowStationW(PCWSTR::null(), 0, 0x37f, std::ptr::null());
        assert!(ws != 0, "não criei a estação: {}", windows::core::Error::from_thread());
        let (mut name, mut need) = ([0u16; 200], 0);
        assert!(GetUserObjectInformationW(ws, 2, name.as_mut_ptr(), 400, &mut need).as_bool());
        let name = String::from_utf16_lossy(&name[..(need as usize / 2).saturating_sub(1)]);
        assert!(!name.eq_ignore_ascii_case("WinSta0") && SetProcessWindowStation(ws).as_bool(), "estação errada: {name}");
        let desk = CreateDesktopW(w!("teste"), PCWSTR::null(), std::ptr::null(), 0, 0x1ff, std::ptr::null());
        assert!(desk != 0 && SetThreadDesktop(desk).as_bool(), "sem área de trabalho separada");
        let inst = GetModuleHandleW(None).unwrap();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("teste"), ..Default::default() });
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("teste"), w!("teste"), WS_OVERLAPPEDWINDOW, 100, 50, 600, 400, None, None, Some(inst.into()), None).unwrap();
        let hw = h.0 as isize;
        if second { println!("{}", if os::single("teste-apoio").is_none() { "já aberto" } else { "abri outro" }); return; }
        println!("  estação separada: {name}");
        std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(45)); eprintln!("demorou demais"); std::process::exit(3); });

        // ---- copiar e colar
        OpenClipboard(Some(h)).unwrap(); EmptyClipboard().unwrap(); CloseClipboard().unwrap();   // a do teste (outro teste pode ter deixado algo), nunca a da pessoa
        assert!(matches!(os::paste(hw), os::Paste::Nothing));
        assert!(os::copy_text(hw, "oi, Pão de queijo 😀\nsegunda\r\nterceira"));
        match os::paste(hw) { os::Paste::Text(t) => assert_eq!(t, "oi, Pão de queijo 😀\nsegunda\nterceira"), _ => panic!("texto não voltou") }
        OpenClipboard(Some(h)).unwrap(); let raw = GetClipboardData(CF_UNICODETEXT.0 as u32).unwrap(); let n = GlobalSize(HGLOBAL(raw.0)) / 2; let p = GlobalLock(HGLOBAL(raw.0)) as *const u16;
        assert!(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).contains("queijo 😀\r\nsegunda\r\nterceira\0"), "quebra de linha do Windows"); let _ = GlobalUnlock(HGLOBAL(raw.0)); CloseClipboard().unwrap();
        // Imagem com transparência: ida e volta pelos dois formatos.
        let (iw, ih) = (37u32, 21u32);
        let px: Vec<u8> = (0..ih).flat_map(|y| (0..iw).flat_map(move |x| { let a = if x < 5 { 0 } else if x < 10 { 128 } else { 255u32 }; [(x * 6 * a / 255) as u8, (y * 11 * a / 255) as u8, (200 * a / 255) as u8, a as u8] })).collect();
        assert!(os::copy_image(hw, iw, ih, &px));
        let back = |what: &str| { let os::Paste::Image(b) = os::paste(hw) else { panic!("{what}: imagem não voltou") }; let p = picture::decode(&b, 4000).unwrap(); assert_eq!((p.w, p.h), (iw, ih), "{what}"); let d = difference(&p.frames[0].px, &px); println!("  {what}: diferença média {d:.3}"); d };
        assert!(back("copiar imagem (PNG)") < 0.6);
        // Tira o PNG: fica só o formato antigo.
        let keep = |f: u32| { OpenClipboard(Some(h)).unwrap(); let g = HGLOBAL(GetClipboardData(f).unwrap().0); let v = std::slice::from_raw_parts(GlobalLock(g) as *const u8, GlobalSize(g)).to_vec(); let _ = GlobalUnlock(g); CloseClipboard().unwrap(); v };
        let put = |f: u32, v: &[u8]| { OpenClipboard(Some(h)).unwrap(); EmptyClipboard().unwrap(); let g = GlobalAlloc(GMEM_MOVEABLE, v.len()).unwrap(); std::ptr::copy_nonoverlapping(v.as_ptr(), GlobalLock(g) as *mut u8, v.len()); let _ = GlobalUnlock(g); SetClipboardData(f, Some(HANDLE(g.0))).unwrap(); CloseClipboard().unwrap(); };
        let v5 = keep(CF_DIBV5.0 as u32);
        put(CF_DIBV5.0 as u32, &v5);
        assert!(back("só o formato antigo (DIBV5)") < 0.6);
        // Como o PrintScreen: 32 bits com a transparência zerada → tem de sair opaco.
        let mut zero = v5.clone(); for p in zero[124..].chunks_exact_mut(4) { p[3] = 0; }
        put(CF_DIBV5.0 as u32, &zero);
        let os::Paste::Image(b) = os::paste(hw) else { panic!("transparência zerada") };
        assert!(picture::decode(&b, 4000).unwrap().frames[0].px.chunks_exact(4).all(|p| p[3] == 255), "o print sairia invisível");
        // DIB comum de 24 bits, de 8 bits com paleta e lixo.
        let dib = |bits: u16, colors: &[u8], body: &[u8]| { let mut d = vec![]; d.extend(40u32.to_le_bytes()); d.extend(4i32.to_le_bytes()); d.extend(2i32.to_le_bytes()); d.extend(1u16.to_le_bytes()); d.extend(bits.to_le_bytes()); d.extend([0u8; 24]); d.extend(colors); d.extend(body); d };
        put(CF_DIB.0 as u32, &dib(24, &[], &[[10u8, 20, 30].repeat(4), [200, 100, 50].repeat(4)].concat()));
        let os::Paste::Image(b) = os::paste(hw) else { panic!("24 bits") };
        let p = picture::decode(&b, 100).unwrap(); assert_eq!((p.w, p.h, &p.frames[0].px[..4], &p.frames[0].px[16..20]), (4, 2, &[200u8, 100, 50, 255][..], &[10u8, 20, 30, 255][..]));
        let mut pal = vec![0u8; 1024]; pal[4..8].copy_from_slice(&[1, 2, 250, 0]);
        put(CF_DIB.0 as u32, &dib(8, &pal, &[1; 8]));
        let os::Paste::Image(b) = os::paste(hw) else { panic!("8 bits") };
        assert_eq!(&picture::decode(&b, 100).unwrap().frames[0].px[..4], &[1, 2, 250, 255]);
        for junk in [vec![1u8, 2, 3], vec![0xff; 60], dib(24, &[], &[])] { put(CF_DIB.0 as u32, &junk); assert!(!matches!(os::paste(hw), os::Paste::Files(_) | os::Paste::Text(_))); }
        // Arquivos copiados no Explorador (ganham do texto e da imagem).
        let list = [PathBuf::from(r"C:\Windows\win.ini"), PathBuf::from(r"C:\Pasta com espaço\ação 😀.png")];
        let mut d = vec![]; d.extend(20u32.to_le_bytes()); d.extend([0u8; 12]); d.extend(1u32.to_le_bytes());
        for f in &list { d.extend(f.to_str().unwrap().encode_utf16().chain([0]).flat_map(u16::to_le_bytes)); } d.extend([0u8; 2]);
        put(CF_HDROP.0 as u32, &d);
        match os::paste(hw) { os::Paste::Files(l) => assert_eq!(l, list), _ => panic!("arquivos não voltaram") }
        println!("ok copiar e colar");

        // ---- arrastar para dentro (o mesmo objeto que o Explorador entrega)
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let s = seen.clone();
        OleInitialize(None).unwrap();
        let zone = os::drop_zone(hw, Box::new(move |d| { let (t, ok) = match d { os::Drag::Over(x, y, f) => (format!("over {x} {y} {f}"), x < 300), os::Drag::Leave => ("leave".into(), false), os::Drag::Drop(x, y, l) => (format!("drop {x} {y} {}", l.len()), true) }; s.lock().unwrap().push(t); ok })).expect("não registrou");
        assert!(os::drop_zone(hw, Box::new(|_| true)).is_none(), "registrou duas vezes");
        let target = GetPropW(h, w!("OleDropTargetInterface"));
        let target = IDropTarget::from_raw_borrowed(&target.0).expect("alvo").clone();
        let data = OleGetClipboard().unwrap();
        let org = { let mut p = POINT::default(); let _ = ClientToScreen(h, &mut p); p };
        let at = |x: i32, y: i32| POINTL { x: org.x + x, y: org.y + y };
        let mut e = DROPEFFECT(7);
        target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), at(20, 30), &mut e).unwrap(); assert_eq!(e, DROPEFFECT_COPY);
        e = DROPEFFECT(7); target.DragOver(MODIFIERKEYS_FLAGS(0), at(400, 30), &mut e).unwrap(); assert_eq!(e, DROPEFFECT_NONE);
        e = DROPEFFECT(7); target.Drop(&data, MODIFIERKEYS_FLAGS(0), at(21, 31), &mut e).unwrap(); assert_eq!(e, DROPEFFECT_COPY);
        assert!(os::copy_text(hw, "só texto"));
        let data = OleGetClipboard().unwrap();
        e = DROPEFFECT(7); target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), at(20, 30), &mut e).unwrap(); assert_eq!(e, DROPEFFECT_NONE);
        target.DragLeave().unwrap();
        assert_eq!(*seen.lock().unwrap(), ["over 20 30 true", "over 400 30 true", "over 21 31 true", "drop 21 31 2", "over 20 30 false", "leave"]);
        drop(zone);
        assert!(GetPropW(h, w!("OleDropTargetInterface")).0.is_null(), "continuou registrado");
        println!("ok arrastar");

        // ---- uma cópia só
        let me = os::single("teste-apoio").expect("primeira cópia");
        let ask = |station: &str| String::from_utf8_lossy(&std::process::Command::new(std::env::current_exe().unwrap()).arg(station).output().unwrap().stdout).trim().to_string();
        assert!(os::single("teste-apoio").is_none(), "deixou abrir duas vezes");
        pump(100);
        let got = SHOWN.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(got, 1, "a primeira cópia não foi avisada");
        assert_eq!(ask("--segunda"), "já aberto");
        drop(me);
        assert_eq!(ask("--segunda"), "abri outro");
        os::front(hw); os::flash(hw);
        println!("ok uma cópia só");

        // ---- janelas de abrir e salvar (na área separada: ninguém vê)
        if let Some(dir) = dir.map(|d| PathBuf::from(d.to_string_lossy().replace('/', "\\"))) {
            let run = |f: &(dyn Fn() -> Vec<PathBuf> + Sync), press: i32, text: Option<&str>| {
                // Nunca na tela da pessoa: só segue se esta thread estiver mesmo na área separada.
                let _ = SetThreadDesktop(desk);
                let (mut n, mut need) = ([0u16; 64], 0);
                assert!(GetUserObjectInformationW(GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId()), 2, n.as_mut_ptr(), 128, &mut need).as_bool() && n[..6] == [116, 101, 115, 116, 101, 0], "thread fora da área separada");
                let text = text.map(str::to_string);
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let d2 = done.clone();
                let spy = std::thread::spawn(move || {
                    assert!(SetThreadDesktop(desk).as_bool());
                    unsafe extern "system" fn find(h: HWND, out: LPARAM) -> BOOL { unsafe { let mut c = [0u16; 32]; let n = GetClassNameW(h, &mut c); if String::from_utf16_lossy(&c[..n as usize]) == "#32770" { *(out.0 as *mut isize) = h.0 as isize; } true.into() } }
                    unsafe extern "system" fn edit(h: HWND, out: LPARAM) -> BOOL { unsafe { let mut c = [0u16; 32]; let n = GetClassNameW(h, &mut c); let l = &mut *(out.0 as *mut Vec<isize>); if String::from_utf16_lossy(&c[..n as usize]) == "Edit" {
                            // Só o campo do nome: o de abrir fica num ComboBoxEx32; o de salvar, num ComboBox solto. (Os outros são a busca e o endereço.)
                            let up = |h: HWND| { let p = GetParent(h).unwrap_or_default(); let mut c = [0u16; 32]; let n = GetClassNameW(p, &mut c); (p, String::from_utf16_lossy(&c[..n as usize])) };
                            let (a, ca) = up(h); let (b, cb) = up(a); let (_, cc) = up(b);
                            if std::env::var_os("VER").is_some() { let mut t = [0u16; 200]; let n = SendMessageW(h, WM_GETTEXT, Some(WPARAM(200)), Some(LPARAM(t.as_mut_ptr() as isize))); println!("    campo {} em {ca} > {cb} > {cc}: {}", GetDlgCtrlID(h), String::from_utf16_lossy(&t[..n.0 as usize])); }
                            if ca == "ComboBox" && (cb == "ComboBoxEx32" && cc == "#32770" || cb == "FloatNotifySink") { l.push(h.0 as isize); }
                        } true.into() } }
                    let t = Instant::now();
                    while !d2.load(std::sync::atomic::Ordering::SeqCst) && t.elapsed() < Duration::from_secs(12) {
                        std::thread::sleep(Duration::from_millis(150));
                        let mut dlg = 0isize;
                        let _ = EnumDesktopWindows(desk, Some(find), LPARAM(&mut dlg as *mut _ as isize));
                        if dlg == 0 { continue; }
                        std::thread::sleep(Duration::from_millis(900));
                        let dlg = HWND(dlg as *mut _);
                        if let Some(t) = &text {
                            let mut l: Vec<isize> = vec![];
                            let _ = EnumChildWindows(Some(dlg), Some(edit), LPARAM(&mut l as *mut _ as isize));
                            let w: Vec<u16> = t.encode_utf16().chain([0]).collect();
                            for e in l { SendMessageW(HWND(e as *mut _), WM_SETTEXT, None, Some(LPARAM(w.as_ptr() as isize))); }
                        }
                        let _ = PostMessageW(Some(dlg), WM_COMMAND, WPARAM(press as usize), LPARAM(GetDlgItem(Some(dlg), press).unwrap_or_default().0 as isize));
                        std::thread::sleep(Duration::from_millis(700));
                    }
                });
                let r = f();
                done.store(true, std::sync::atomic::Ordering::SeqCst);
                spy.join().unwrap();
                r
            };
            assert!(run(&|| os::pick(hw, "Escolher", &[("Imagens", "*.png;*.jpg")], true), IDCANCEL.0, None).is_empty());
            println!("ok janela de abrir: cancelar");
            // Como o app deve usar: numa thread à parte, com a janela viva e travada enquanto a pessoa escolhe.
            let locked = std::sync::atomic::AtomicBool::new(false);
            std::thread::scope(|s| {
                let t = s.spawn(|| run(&|| os::pick(hw, "Escolher", &[], false), IDCANCEL.0, None));
                while !t.is_finished() { pump(20); if !windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(HWND(hw as *mut _)).as_bool() { locked.store(true, std::sync::atomic::Ordering::SeqCst); } }
                assert!(t.join().unwrap().is_empty());
            });
            assert!(locked.load(std::sync::atomic::Ordering::SeqCst) && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool(), "a janela não travou ou não destravou");
            let want = dir.join("comum.png");
            let got = run(&|| os::pick(hw, "Escolher", &[], false), IDOK.0, Some(want.to_str().unwrap()));
            println!("  escolheu {got:?}");
            assert_eq!(got.len(), 1);
            assert!(got[0].to_string_lossy().eq_ignore_ascii_case(&want.to_string_lossy()));
            // Salvar: já vem em Downloads com o nome limpo; a janela só devolve o lugar, não cria nada.
            let to = os::downloads().join("nome_ruim_ (teste do apoio).zip");
            let got = run(&|| os::save_as(hw, "nome:ruim? (teste do apoio).zip").into_iter().collect(), IDOK.0, None);
            assert_eq!(got, [to.clone()]);
            assert!(!to.exists(), "criou o arquivo antes da hora");
            assert!(run(&|| os::save_as(hw, "x.zip").into_iter().collect(), IDCANCEL.0, None).is_empty());
            println!("ok janelas de abrir e salvar");
        }
        let _ = DestroyWindow(h);
    }
}
#[link(name = "user32")]
unsafe extern "system" { fn EnumDesktopWindows(desk: isize, f: WNDENUMPROC, p: LPARAM) -> BOOL; }

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let path = |i: usize| a.get(i).map(PathBuf::from);
    match a.first().map(String::as_str) {
        Some("--estacao") => return station(false, path(1)),
        Some("--segunda") => return station(true, None),
        _ => {}
    }
    let (dir, out) = (path(0), path(1));
    let only = std::env::var("SO").unwrap_or_default();
    let want = |k: &str| only.is_empty() || only == k;
    if want("sons") { sounds(dir.as_deref()); }
    if want("desenhos") { drawings(out.as_deref()); }
    if want("geral") { general(); }
    if let Some(d) = &dir { if want("imagens") { images(d, out.as_deref()); } if want("estragados") { broken(d); } }
    if want("estacao") {
        // O que está copiado no PC da pessoa não pode mudar.
        let count = || unsafe { GetClipboardSequenceNumber() };
        let before = count();
        let ok = std::process::Command::new(std::env::current_exe().unwrap()).arg("--estacao").args(dir).status().unwrap().success();
        println!("  área de transferência da pessoa: {}", if count() == before { "intocada" } else { "mudou durante o teste (pode ter sido a própria pessoa)" });
        assert!(ok, "falhou na estação separada");
    }
    println!("TUDO CERTO");
}
