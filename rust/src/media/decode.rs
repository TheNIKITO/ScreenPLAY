//! Abre o vídeo recebido na placa (Media Foundation).
use super::{encode::{find, pair, subtype}, gpu::Gpu};
use crate::net::rtc::Codec;
use std::sync::{Arc, OnceLock};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::Common::DXGI_FORMAT},
        Media::MediaFoundation::*,
    },
    core::{Interface, Result},
};

/// Uma imagem aberta: fica na placa (textura + posição) e vale enquanto `_keep` existir.
pub struct Picture { pub tex: ID3D11Texture2D, pub index: u32, pub size: (u32, u32), pub time: i64, _keep: IMFSample }
unsafe impl Send for Picture {}

pub struct Decoder { mft: IMFTransform, _gpu: Arc<Gpu>, size: (u32, u32), pub codec: Codec }
unsafe impl Send for Decoder {}

/// Este PC abre HEVC? (No Windows é uma extensão que pode faltar; sem ela, peço H.264 para o amigo.)
pub fn hevc_ok() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| !(cfg!(feature = "teste") && std::env::var("SP_SEM_HEVC").is_ok()) && Gpu::get().and_then(|g| Decoder::new(&g, Codec::Hevc)).is_ok())
}

impl Decoder {
    pub fn new(gpu: &Arc<Gpu>, codec: Codec) -> Result<Decoder> {
        let mut err = E_FAIL.into();
        for a in find(MFT_CATEGORY_VIDEO_DECODER, codec, MFT_ENUM_FLAG_SYNCMFT) {
            match Self::open(gpu, &a, codec) { Ok(d) => return Ok(d), Err(e) => { crate::log(&format!("[abre] {codec:?}: {e}")); err = e; } }
        }
        Err(err)
    }

    fn open(gpu: &Arc<Gpu>, a: &IMFActivate, codec: Codec) -> Result<Decoder> {
        unsafe {
            let mft: IMFTransform = a.ActivateObject()?;
            if let Ok(at) = mft.GetAttributes() {
                if at.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) != 0 { mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager.as_raw() as usize)?; }
                let _ = at.SetUINT32(&MF_LOW_LATENCY, 1);       // entrega cada quadro na hora, sem guardar fila
            }
            if let Ok(api) = mft.cast::<ICodecAPI>() { let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &true.into()); }
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &subtype(codec))?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pair(1920, 1080))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pair(60, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            mft.SetInputType(0, &t, 0)?;
            let mut d = Decoder { mft, _gpu: gpu.clone(), size: (0, 0), codec };
            d.output_type()?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }

    fn output_type(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let t = self.mft.GetOutputAvailableType(0, i)?;
                if t.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 { continue; }
                self.mft.SetOutputType(0, &t, 0)?;
                let s = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
                self.size = ((s >> 32) as u32, s as u32);
                // O vídeo é guardado em blocos (1088 linhas); a parte que vale é menor (1080).
                let mut a = MFVideoArea::default();
                let b = std::slice::from_raw_parts_mut(&mut a as *mut _ as *mut u8, size_of::<MFVideoArea>());
                if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, b, None).is_ok() && a.Area.cx > 0 && a.Area.cy > 0 {
                    self.size = (a.Area.cx as u32, a.Area.cy as u32);
                }
                return Ok(());
            }
            Err(E_FAIL.into())
        }
    }

    /// Entra um quadro comprimido, saem as imagens prontas.
    pub fn decode(&mut self, data: &[u8], time: i64, out: &mut Vec<Picture>) -> Result<()> {
        unsafe {
            let buf = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            buf.Unlock()?;
            buf.SetCurrentLength(data.len() as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buf)?;
            s.SetSampleTime(time)?;
            for _ in 0..4 {
                match self.mft.ProcessInput(0, &s, 0) {
                    Ok(()) => { self.drain(out)?; return Ok(()); }
                    Err(e) if e.code() == MF_E_NOTACCEPTING => self.drain(out)?,
                    Err(e) => return Err(e),
                }
            }
            Err(E_FAIL.into())
        }
    }

    fn drain(&mut self, out: &mut Vec<Picture>) -> Result<()> {
        unsafe {
            loop {
                let mut o = MFT_OUTPUT_DATA_BUFFER::default();
                let mut st = 0;
                let r = self.mft.ProcessOutput(0, std::slice::from_mut(&mut o), &mut st);
                let sample = std::mem::ManuallyDrop::take(&mut o.pSample);
                drop(std::mem::ManuallyDrop::take(&mut o.pEvents));
                match r {
                    Ok(()) => {
                        let Some(s) = sample else { continue };
                        let b = s.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>()?;
                        let mut tex: Option<ID3D11Texture2D> = None;
                        b.GetResource(&ID3D11Texture2D::IID, &mut tex as *mut _ as *mut _)?;
                        let _ = DXGI_FORMAT::default();
                        out.push(Picture { tex: tex.ok_or(E_FAIL)?, index: b.GetSubresourceIndex()?, size: self.size, time: s.GetSampleTime().unwrap_or(0), _keep: s });
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.output_type()?,
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
