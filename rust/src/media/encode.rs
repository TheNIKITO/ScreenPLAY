//! Codificador de vídeo da placa (Media Foundation). Se a placa não tiver, usa o do Windows, no processador.
use super::gpu::Gpu;
use crate::net::rtc::Codec;
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL},
        Graphics::Direct3D11::ID3D11Texture2D,
        Media::MediaFoundation::*,
        System::{Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree}, Variant::VARIANT},
    },
    core::{GUID, Interface, Result},
};

pub struct Packet { pub key: bool, pub at: Instant, pub data: Arc<[u8]> }
pub type OnPacket = Arc<dyn Fn(Packet) + Send + Sync>;

#[derive(Default)]
struct State { need: u32, busy: u32, failed: bool, empty: bool, times: VecDeque<(i64, Instant)> }

struct Shared { mft: IMFTransform, state: Mutex<State>, ready: Condvar, header: Mutex<Vec<u8>>, out: OnPacket }
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

pub struct Encoder {
    sh: Arc<Shared>,
    api: Option<ICodecAPI>,
    gpu: Arc<Gpu>,
    events: Option<std::thread::JoinHandle<()>>,   // só na placa; no processador é tudo na hora
    start: Instant,
    bitrate: u32,
    pub hardware: bool,
}
unsafe impl Send for Encoder {}

pub fn subtype(c: Codec) -> GUID { if c == Codec::Hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 } }

/// Procura codificadores/decodificadores do Windows para este formato.
pub fn find(category: GUID, codec: Codec, flags: MFT_ENUM_FLAG) -> Vec<IMFActivate> {
    let info = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: subtype(codec) };
    let (i, o) = if category == MFT_CATEGORY_VIDEO_ENCODER { (None, Some(&info as *const _)) } else { (Some(&info as *const _), None) };
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    unsafe {
        if MFTEnumEx(category, flags | MFT_ENUM_FLAG_SORTANDFILTER, i, o, &mut p, &mut n).is_err() || p.is_null() { return vec![]; }
        let v = (0..n as usize).filter_map(|k| std::ptr::read(p.add(k))).collect();
        CoTaskMemFree(Some(p as _));
        v
    }
}

/// Esta placa codifica HEVC? (Sem isso, ofereço só H.264.) Abre um de verdade: tem placa antiga que promete e não cumpre.
pub fn hevc_ok() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| !(cfg!(feature = "teste") && std::env::var("SP_SEM_HEVC").is_ok())
        && Gpu::get().and_then(|g| Encoder::new(&g, Codec::Hevc, (1280, 720), 30, 3_000_000, Arc::new(|_| {}))).is_ok_and(|e| e.hardware))
}

pub fn pair(a: u32, b: u32) -> u64 { (a as u64) << 32 | b as u64 }

fn video_type(sub: &GUID, (w, h): (u32, u32), fps: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // Cores de HD (BT.709), faixa de vídeo: é o que a conversão na placa entrega.
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

impl Encoder {
    pub fn new(gpu: &Arc<Gpu>, codec: Codec, size: (u32, u32), fps: u32, bitrate: u32, out: OnPacket) -> Result<Encoder> { Self::with(gpu, codec, size, fps, bitrate, out, false) }
    /// `soft` = nem tenta a placa (ela já falhou várias vezes nesta transmissão).
    #[allow(clippy::too_many_arguments)]
    pub fn with(gpu: &Arc<Gpu>, codec: Codec, size: (u32, u32), fps: u32, bitrate: u32, out: OnPacket, soft: bool) -> Result<Encoder> {
        let mut err = E_NOTIMPL.into();
        for hardware in [true, false] {
            if hardware && (soft || super::gpu::none() > 0) { continue; }
            for a in find(MFT_CATEGORY_VIDEO_ENCODER, codec, if hardware { MFT_ENUM_FLAG_HARDWARE } else { MFT_ENUM_FLAG_SYNCMFT }) {
                match Self::open(gpu, &a, hardware, codec, size, fps, bitrate, out.clone()) {
                    Ok(e) => return Ok(e),
                    Err(e) => { crate::log(&format!("[codifica] {codec:?} placa={hardware}: {e}")); err = e; unsafe { let _ = a.ShutdownObject(); } }
                }
            }
        }
        Err(err)
    }

    #[allow(clippy::too_many_arguments)]
    fn open(gpu: &Arc<Gpu>, a: &IMFActivate, hardware: bool, codec: Codec, size: (u32, u32), fps: u32, bitrate: u32, out: OnPacket) -> Result<Encoder> {
        unsafe {
            let mft: IMFTransform = a.ActivateObject()?;
            if hardware {
                mft.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager.as_raw() as usize)?;
            }
            if let Ok(at) = mft.GetAttributes() { let _ = at.SetUINT32(&MF_LOW_LATENCY, 1); }
            let api: Option<ICodecAPI> = mft.cast().ok();
            // Cada fabricante olha as opções numa hora: a NVIDIA só obedece antes de escolher o formato, outras só depois.
            let options = || {
                let set = |id: &GUID, v: VARIANT| if let Some(a) = &api { let _ = a.SetValue(id, &v); };
                set(&CODECAPI_AVEncCommonRateControlMode, (eAVEncCommonRateControlMode_CBR.0 as u32).into());
                set(&CODECAPI_AVLowLatencyMode, true.into());
                set(&CODECAPI_AVEncCommonMeanBitRate, bitrate.into());
                // Quadro completo só quando alguém pede: ele é grande e atrasaria todos os outros.
                set(&CODECAPI_AVEncMPVGOPSize, (fps * 3600).into());
                set(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into());
            };
            options();
            let t = video_type(&subtype(codec), size, fps)?;
            t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, if codec == Codec::Hevc { eAVEncH265VProfile_Main_420_8.0 } else { eAVEncH264VProfile_High.0 } as u32)?;
            mft.SetOutputType(0, &t, 0)?;
            mft.SetInputType(0, &video_type(&MFVideoFormat_NV12, size, fps)?, 0)?;
            options();
            if hardware { mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?; }   // o do processador recusa isso antes do primeiro quadro
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

            let sh = Arc::new(Shared { mft, state: Mutex::default(), ready: Condvar::new(), header: Mutex::default(), out });
            sh.read_header();
            let events = if hardware {
                let (s, gen_) = (sh.clone(), SendGen(sh.mft.cast()?));
                Some(std::thread::Builder::new().name("codificador".into()).stack_size(256 << 10).spawn(move || s.events(gen_)).map_err(|_| E_FAIL)?)
            } else { None };
            let now = Instant::now();
            Ok(Encoder { sh, api, gpu: gpu.clone(), events, start: now.checked_sub(Duration::from_secs(1)).unwrap_or(now), bitrate, hardware })
        }
    }

    pub fn failed(&self) -> bool { self.sh.state.lock().unwrap().failed }
    /// Quadros que entraram e ainda não saíram.
    pub fn busy(&self) -> u32 { self.sh.state.lock().unwrap().busy }

    pub fn set_bitrate(&mut self, b: u32) {
        if b.abs_diff(self.bitrate) * 25 < self.bitrate { return; }   // mudou menos de 4%: não vale mexer
        self.bitrate = b;
        if let Some(a) = &self.api { unsafe { let _ = a.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &b.into()); } }
    }

    /// Codifica uma imagem NV12. Devolve `false` se o codificador não deu conta (pula este quadro).
    pub fn encode(&mut self, tex: &ID3D11Texture2D, at: Instant, key: bool) -> Result<bool> {
        if self.events.is_some() {
            let s = self.sh.state.lock().unwrap();
            let (mut s, _) = self.sh.ready.wait_timeout_while(s, Duration::from_millis(12), |s| s.need == 0 && !s.failed).unwrap();
            if s.failed { return Err(E_FAIL.into()); }
            if s.need == 0 { return Ok(false); }
            s.need -= 1;
        }
        unsafe {
            let buf = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, tex, 0, false)?;
            let len = buf.cast::<IMF2DBuffer>()?.GetContiguousLength()?;
            buf.SetCurrentLength(len)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            let t = (at.saturating_duration_since(self.start).as_nanos() / 100) as i64;
            sample.SetSampleTime(t)?;
            sample.SetSampleDuration(10_000_000 / 60)?;
            if key { if let Some(a) = &self.api { let _ = a.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &1u32.into()); } }
            {
                let mut s = self.sh.state.lock().unwrap();
                s.busy += 1;
                s.times.push_back((t, at));
                if s.times.len() > 32 { s.times.pop_front(); }
            }
            self.sh.mft.ProcessInput(0, &sample, 0)?;
        }
        if self.events.is_none() { while self.sh.output()? {} }
        Ok(true)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // Longe daqui: fechar espera a placa terminar o que tem na mão.
        let (sh, gpu, events) = (self.sh.clone(), self.gpu.clone(), self.events.take());
        let _ = std::thread::Builder::new().name("fechando".into()).stack_size(256 << 10).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = sh.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            if let Some(t) = events {
                let _ = sh.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
                drop(sh.ready.wait_timeout_while(sh.state.lock().unwrap(), Duration::from_millis(500), |s| !s.empty && !s.failed));
                let _ = sh.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
                if let Ok(s) = sh.mft.cast::<IMFShutdown>() { let _ = s.Shutdown(); }
                let _ = t.join();
                // O codificador da NVIDIA ainda tem tarefas na fila do Windows depois de desligado: soltar já derruba o programa.
                std::thread::sleep(Duration::from_secs(2));
            }
            drop(sh);
            drop(gpu);
        });
    }
}

struct SendGen(IMFMediaEventGenerator);
unsafe impl Send for SendGen {}

impl Shared {
    /// Avisos do codificador da placa: "quero mais um" e "ficou pronto".
    fn events(&self, g: SendGen) {
        loop {
            let e = unsafe { g.0.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) };
            let kind = e.and_then(|e| unsafe { e.GetType() });
            let ok = match kind {
                Ok(k) if k == METransformNeedInput.0 as u32 => { self.state.lock().unwrap().need += 1; self.ready.notify_all(); Ok(true) }
                Ok(k) if k == METransformHaveOutput.0 as u32 => self.output(),
                Ok(k) if k == METransformDrainComplete.0 as u32 => { self.state.lock().unwrap().empty = true; self.ready.notify_all(); Ok(true) }
                Ok(k) if k == MEError.0 as u32 => Err(E_FAIL.into()),
                Ok(_) => Ok(true),
                Err(e) => Err(e),
            };
            if let Err(e) = ok {
                if e.code() != MF_E_SHUTDOWN { crate::log(&format!("[codifica] parou: {e}")); }
                self.state.lock().unwrap().failed = true;
                self.ready.notify_all();
                return;
            }
        }
    }

    fn read_header(&self) {
        let mut b = vec![0u8; 1024];
        let mut n = 0;
        unsafe {
            if self.mft.GetOutputCurrentType(0).and_then(|t| t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut b, Some(&mut n))).is_ok() {
                b.truncate(n as usize);
                *self.header.lock().unwrap() = b;
            }
        }
    }

    /// Pega um quadro pronto. `false` = ainda não tem.
    fn output(&self) -> Result<bool> {
        unsafe {
            let info = self.mft.GetOutputStreamInfo(0)?;
            let own = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
            let mut o = MFT_OUTPUT_DATA_BUFFER::default();
            if !own {
                let s = MFCreateSample()?;
                s.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(2 << 20))?)?;
                o.pSample = std::mem::ManuallyDrop::new(Some(s));
            }
            let mut st = 0;
            let r = self.mft.ProcessOutput(0, std::slice::from_mut(&mut o), &mut st);
            let sample = std::mem::ManuallyDrop::take(&mut o.pSample);
            drop(std::mem::ManuallyDrop::take(&mut o.pEvents));
            match r {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let t = self.mft.GetOutputAvailableType(0, 0)?;
                    self.mft.SetOutputType(0, &t, 0)?;
                    self.read_header();
                    return Ok(true);
                }
                Err(e) => return Err(e),
            }
            let Some(sample) = sample else { return Ok(true) };
            let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let time = sample.GetSampleTime().unwrap_or(0);
            let buf = sample.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            buf.Lock(&mut p, None, Some(&mut n))?;
            let bytes = std::slice::from_raw_parts(p, n as usize);
            let header = self.header.lock().unwrap();
            // Quadro completo precisa levar junto a "ficha técnica" do vídeo (SPS/PPS), senão quem chega depois não abre.
            let data: Arc<[u8]> = if key && !header.is_empty() && !has_parameter_sets(bytes) { [&header[..], bytes].concat().into() } else { bytes.into() };
            drop(header);
            let _ = buf.Unlock();
            let at = {
                let mut s = self.state.lock().unwrap();
                s.busy = s.busy.saturating_sub(1);
                match s.times.iter().position(|(t, _)| *t == time) { Some(i) => { let at = s.times[i].1; s.times.drain(..=i); at } None => Instant::now() }
            };
            (self.out)(Packet { key, at, data });
            Ok(true)
        }
    }
}

/// O quadro começa com SPS (H.264 tipo 7) ou VPS/SPS (HEVC 32/33)?
fn has_parameter_sets(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 < b.len().min(400) {
        if b[i..].starts_with(&[0, 0, 1]) {
            let (h264, hevc) = (b[i + 3] & 31, b[i + 3] >> 1 & 63);
            if h264 == 7 || hevc == 32 || hevc == 33 { return true; }
        }
        i += 1;
    }
    false
}
