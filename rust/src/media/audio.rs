//! Peças comuns de som do Windows (WASAPI).
use std::{sync::mpsc, time::Duration};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HANDLE, PROPERTYKEY},
        Media::Audio::*,
        System::{
            Com::{BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ, StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0}},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, HSTRING, Interface, PCWSTR, Ref, Result, implement},
};

pub const FLAGS: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

/// 48 kHz, estéreo, amostras em número real.
pub fn format() -> WAVEFORMATEX {
    WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: 48000, nAvgBytesPerSec: 48000 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> { let _ = self.0.send(()); Ok(()) }
}

fn activate(path: PCWSTR, params: Option<*const PROPVARIANT>) -> Result<IAudioClient> {
    unsafe {
        let (tx, rx) = mpsc::channel();
        let h: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
        let op = ActivateAudioInterfaceAsync(path, &IAudioClient::IID, params, &h)?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| windows::core::Error::from(E_FAIL))?;
        let (mut hr, mut client) = (HRESULT(0), None);
        op.GetActivateResult(&mut hr, &mut client)?;
        hr.ok()?;
        client.ok_or(E_FAIL)?.cast()
    }
}

/// Som de um programa (e dos filhos dele). Precisa do Windows 10 2004+/11.
pub fn capture_process(pid: u32) -> Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let mut p = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } },
        };
        let v = std::mem::ManuallyDrop::new(PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
            vt: VT_BLOB, wReserved1: 0, wReserved2: 0, wReserved3: 0,
            Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&p) as u32, pBlobData: &mut p as *mut _ as *mut u8 } },
        }) } });
        let c = activate(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, Some(&*v))?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | FLAGS, 2_000_000, 0, &format(), None)?;
        let r = c.GetService::<IAudioCaptureClient>()?;
        c.Start()?;
        Ok((c, r))
    }
}

/// Um microfone. Vazio ou "default" = o padrão do Windows (acompanha a troca).
pub fn microphone(id: &str) -> Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let c = if id.is_empty() || id == "default" {
            let path: Vec<u16> = format!("{{{:?}}}", DEVINTERFACE_AUDIO_CAPTURE).encode_utf16().chain([0]).collect();
            activate(PCWSTR(path.as_ptr()), None)?
        } else {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            en.GetDevice(&HSTRING::from(id))?.Activate::<IAudioClient>(CLSCTX_ALL, None)?
        };
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, FLAGS, 2_000_000, 0, &format(), None)?;
        let r = c.GetService::<IAudioCaptureClient>()?;
        c.Start()?;
        Ok((c, r))
    }
}
/// Os microfones ligados: (número do Windows, nome). Chamar fora da thread da janela.
pub fn microphones() -> Vec<(String, String)> {
    // Nome da peça, como aparece nas configurações do Windows (PKEY_Device_FriendlyName).
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let go = || -> Result<Vec<(String, String)>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let l = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut out = vec![];
            for i in 0..l.GetCount()? {
                let d = l.Item(i)?;
                let p = d.GetId()?;
                let id = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                let name = d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&NAME)).map(|v| v.to_string()).unwrap_or_default();
                out.push((id, if name.trim().is_empty() { format!("Microfone {}", i + 1) } else { name }));
            }
            Ok(out)
        }
    };
    go().unwrap_or_default()
}

/// Saída de som. Sem `device`, acompanha a saída padrão do Windows (mesmo se você trocar no meio).
pub fn render(device: Option<&str>, event: HANDLE) -> Result<(IAudioClient, IAudioRenderClient, u32)> {
    unsafe {
        let path: Vec<u16> = match device {
            Some(d) => d.encode_utf16().chain([0]).collect(),
            None => format!("{{{:?}}}", DEVINTERFACE_AUDIO_RENDER).encode_utf16().chain([0]).collect(),
        };
        let c = activate(PCWSTR(path.as_ptr()), None)?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | FLAGS, 300_000, 0, &format(), None)?;
        c.SetEventHandle(event)?;
        let r = c.GetService::<IAudioRenderClient>()?;
        let n = c.GetBufferSize()?;
        Ok((c, r, n))
    }
}
