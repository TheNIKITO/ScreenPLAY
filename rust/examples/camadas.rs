//! Teste de esforço: um monitor transmitindo com a camada normal sempre ligada e a lenta ligando e desligando sem parar.
//! uso: camadas <voltas> <ms entre trocas> [hwnd]. Se o programa cair, diz em que parte do Windows ou do driver foi.
use screenplay::{media::{capture::*, video_out::*}, net::rtc::Codec};
use std::{collections::HashMap, sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::Win32::{Foundation::HMODULE, System::LibraryLoader::*};

#[repr(C)] struct Record { code: u32, flags: u32, next: *const Record, address: *const u16 }
#[repr(C)] struct Pointers { record: *const Record, context: *const u8 }
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetUnhandledExceptionFilter(f: Option<unsafe extern "system" fn(*const Pointers) -> i32>) -> *const u8;
    fn RtlCaptureStackBackTrace(skip: u32, n: u32, out: *mut *const u16, hash: *mut u32) -> u16;
}
unsafe extern "system" fn fell(p: *const Pointers) -> i32 {
    unsafe {
        let r = &*(*p).record;
        let (mut m, mut name) = (HMODULE::default(), [0u16; 260]);
        let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, windows::core::PCWSTR(r.address), &mut m);
        let n = GetModuleFileNameW(Some(m), &mut name) as usize;
        println!("CAIU: {:08X} em {} +{:X}, thread {:?}", r.code, String::from_utf16_lossy(&name[..n]), r.address as usize - m.0 as usize, std::thread::current().name());
        let mut st = [std::ptr::null(); 40];
        let k = RtlCaptureStackBackTrace(0, 40, st.as_mut_ptr(), std::ptr::null_mut()) as usize;
        for a in &st[..k] {
            let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, windows::core::PCWSTR(*a), &mut m);
            let n = GetModuleFileNameW(Some(m), &mut name) as usize;
            println!("   {} +{:X}", String::from_utf16_lossy(&name[..n]).rsplit('\\').next().unwrap(), *a as usize - m.0 as usize);
        }
        std::process::exit(3);
    }
}
fn main() {
    unsafe { SetUnhandledExceptionFilter(Some(fell)); }
    let a: Vec<u64> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let source = a.get(2).map_or_else(|| Source::Screen(screens()[0].handle), |h| Source::Window(*h as isize));
    let n: Arc<[AtomicU64; 2]> = Arc::default();
    let c = n.clone();
    let v = VideoOut::start(0, source, Quality { w: 1920, h: 1080, fps: 60 }, Arc::new(move |l, _| { c[l.low as usize].fetch_add(1, Relaxed); }), None);
    let (main, low) = (LayerId { codec: Codec::Hevc, low: false, local: false }, LayerId { codec: Codec::Hevc, low: true, local: false });
    let t = Instant::now();
    let mut worst = Duration::ZERO;
    for i in 0..a[0] {
        let r = 3_000_000 + (i as u32 * 777_777) % 17_000_000;
        let k = Instant::now();
        v.set_layers(if i % 2 == 0 { HashMap::from([(main, r)]) } else { HashMap::from([(main, r), (low, r / 5)]) });
        v.key(if i % 2 == 0 { main } else { low });
        worst = worst.max(k.elapsed());
        std::thread::sleep(Duration::from_millis(a[1]));
        if v.gone() { println!("acabou: {:?}", v.error()); return; }
    }
    println!("{} trocas em {:.1} s: normal {} quadros, lenta {} quadros, maior espera de quem pede {:?}", a[0], t.elapsed().as_secs_f64(), n[0].load(Relaxed), n[1].load(Relaxed), worst);
    let k = Instant::now();
    drop(v);
    println!("fechou em {:?}", k.elapsed());
    // Sem isto a saída às vezes leva segundos: a DLL da NVIDIA espera threads que o Windows já matou.
    unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), 0); }
}
