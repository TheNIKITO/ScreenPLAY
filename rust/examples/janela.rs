//! Teste: janela com seis cores conhecidas, invisível para quem usa o PC (o Windows continua desenhando ela: DWMWA_CLOAK).
//! uso: janela <segundos> [largura altura] — escreve o número da janela. comandos: tamanho <l> <a> · congela · chuvisco (pede o máximo de banda) · cores · fecha
use std::{io::BufRead, sync::mpsc, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::{DWMWA_CLOAK, DwmFlush, DwmSetWindowAttribute}, Gdi::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, w},
};
const CORES: [(u8, u8, u8); 6] = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255), (128, 128, 128), (200, 60, 20)];
unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe { if m == WM_ERASEBKGND { return LRESULT(1); } DefWindowProcW(h, m, a, b) }
}
fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize, d: i32| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let end = Instant::now() + Duration::from_secs(n(1, 30) as u64);
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || for l in std::io::stdin().lock().lines().map_while(Result::ok) { let _ = tx.send(l); });
    unsafe {
        let class = w!("sala_teste_cores");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, style: CS_OWNDC, ..Default::default() });
        let h = CreateWindowExW(WS_EX_NOACTIVATE, class, w!("sala-teste-cores"), WS_POPUP, 60, 60, n(2, 960), n(3, 540), None, None, None, None)?;
        let on = BOOL(1);
        DwmSetWindowAttribute(h, DWMWA_CLOAK, &on as *const _ as _, size_of::<BOOL>() as u32)?;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        println!("{}", h.0 as isize);
        let dc = GetDC(Some(h));
        let (mut i, mut frozen, mut noise) = (0i32, false, false);
        // Chuvisco em quadradinhos: duas imagens sorteadas, somadas a cada quadro em posições diferentes.
        let mem = [CreateCompatibleDC(Some(dc)), CreateCompatibleDC(Some(dc))];
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut rnd = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 16) as u32 };
        for m in mem {
            let mut bits = std::ptr::null_mut();
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: 2560, biHeight: -1600, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let b = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, 2560 * 1600);
            for y in (0..1600).step_by(4) { for x in (0..2560).step_by(4) { let c = rnd() & 0x3F3F3F; for k in 0..4 { px[(y + k) * 2560 + x..][..4].fill(c); } } }
            SelectObject(m, b.into());
        }
        while Instant::now() < end {
            while let Ok(l) = rx.try_recv() {
                let p: Vec<&str> = l.split_whitespace().collect();
                match p[..] {
                    ["fecha"] => { let _ = DestroyWindow(h); std::thread::sleep(Duration::from_secs(3)); return Ok(()); }
                    ["congela"] => frozen = true,
                    ["chuvisco"] => noise = true,
                    ["cores"] => noise = false,
                    ["tamanho", x, y] => { let _ = SetWindowPos(h, None, 0, 0, x.parse().unwrap(), y.parse().unwrap(), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
                    _ => {}
                }
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            if frozen { std::thread::sleep(Duration::from_millis(20)); continue; }
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            if noise {
                for (m, how) in mem.into_iter().zip([SRCCOPY, SRCINVERT]) { let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(m), (rnd() % 600) as i32, (rnd() % 500) as i32, how); }
                let _ = DwmFlush();
                continue;
            }
            for (k, c) in CORES.iter().enumerate() {
                let (x, y) = (k as i32 % 3, k as i32 / 3);
                let cell = RECT { left: r.right * x / 3, top: r.bottom * y / 2, right: r.right * (x + 1) / 3, bottom: r.bottom * (y + 1) / 2 };
                let b = CreateSolidBrush(COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16));
                FillRect(dc, &cell, b);
                let _ = DeleteObject(b.into());
            }
            // Um quadradinho andando no canto: imagem nova a cada quadro.
            let b = CreateSolidBrush(COLORREF(0));
            FillRect(dc, &RECT { left: 4 + i % 40, top: 4, right: 12 + i % 40, bottom: 12 }, b);
            let _ = DeleteObject(b.into());
            i += 1;
            let _ = DwmFlush();
        }
        let _ = DestroyWindow(h);
    }
    Ok(())
}
