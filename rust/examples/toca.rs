//! Teste: uma janela invisível (minimizada, se pedir) de um programa que toca um tom de 440 Hz inaudível (-54 dB).
//! uso: toca <segundos> [min] — escreve o número da janela. comandos: esconde (destrói só a janela, o som segue) · fecha
use screenplay::media::{audio_in::mixer, opus};
use std::{io::BufRead, sync::mpsc, thread::sleep, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute}, System::Com::{COINIT_MULTITHREADED, CoInitializeEx}, UI::WindowsAndMessaging::*}, core::{BOOL, w}};
unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, a, b) } }
fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let end = Instant::now() + Duration::from_secs(a[1].parse().unwrap());
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || for l in std::io::stdin().lock().lines().map_while(Result::ok) { let _ = tx.send(l); });
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let class = w!("toca_teste");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() });
        let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class, w!("TITULO SECRETO"), WS_POPUP, 60, 60, 400, 300, None, None, None, None)?;
        let on = BOOL(1);
        DwmSetWindowAttribute(h, DWMWA_CLOAK, &on as *const _ as _, 4)?;
        let _ = ShowWindow(h, if a.get(2).is_some() { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE });
        println!("{}", h.0 as isize);
        let id = mixer().add(1.0).expect("mixer");
        let mut enc = opus::Encoder::new(160_000).unwrap();
        let (t0, mut n) = (Instant::now(), 0u64);
        while Instant::now() < end {
            while let Ok(l) = rx.try_recv() { match l.trim() { "fecha" => return Ok(()), "esconde" => { let _ = DestroyWindow(h); } _ => {} } }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            while t0.elapsed() >= Duration::from_millis(n * 20) {
                let pcm: Vec<f32> = (0..opus::FRAME).flat_map(|i| { let v = 0.002 * (std::f32::consts::TAU * 440.0 * ((n * 960 + i as u64) % 48000) as f32 / 48000.0).sin(); [v, v] }).collect();
                mixer().push(id, n * 960, Instant::now(), &enc.encode(&pcm));
                n += 1;
            }
            sleep(Duration::from_millis(5));
        }
    }
    Ok(())
}
