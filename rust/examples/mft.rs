//! O que o Windows deste PC oferece para codificar e abrir vídeo.
use windows::{Win32::Media::MediaFoundation::*, core::*};
fn main() -> Result<()> {
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        for (cat, nome) in [(MFT_CATEGORY_VIDEO_ENCODER, "codifica"), (MFT_CATEGORY_VIDEO_DECODER, "abre")] {
            for (sub, c) in [(MFVideoFormat_HEVC, "HEVC"), (MFVideoFormat_H264, "H264"), (MFVideoFormat_VP80, "VP8")] {
                let info = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: sub };
                for (f, q) in [(MFT_ENUM_FLAG_HARDWARE, "placa"), (MFT_ENUM_FLAG_SYNCMFT, "sync"), (MFT_ENUM_FLAG_ASYNCMFT, "async")] {
                    let (mut p, mut n) = (std::ptr::null_mut(), 0);
                    let (i, o) = if cat == MFT_CATEGORY_VIDEO_ENCODER { (None, Some(&info as *const _)) } else { (Some(&info as *const _), None) };
                    MFTEnumEx(cat, f | MFT_ENUM_FLAG_SORTANDFILTER, i, o, &mut p, &mut n)?;
                    for k in 0..n as usize {
                        let a = (*p.add(k)).clone().unwrap();
                        let mut b = [0u16; 200];
                        let mut l = 0;
                        let _ = a.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut b, Some(&mut l));
                        println!("{nome} {c} [{q}] {}", String::from_utf16_lossy(&b[..l as usize]));
                    }
                }
            }
        }
    }
    Ok(())
}
