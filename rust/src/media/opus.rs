//! Som comprimido (Opus), 48 kHz estéreo.
use opusic_sys as o;

pub const FRAME: usize = 960;   // 20 ms

pub struct Encoder(*mut o::OpusEncoder);
unsafe impl Send for Encoder {}
impl Encoder {
    pub fn new(bitrate: i32) -> Option<Encoder> {
        unsafe {
            let mut e = 0;
            let p = o::opus_encoder_create(48000, 2, o::OPUS_APPLICATION_AUDIO, &mut e);
            if p.is_null() || e != 0 { return None; }
            o::opus_encoder_ctl(p, o::OPUS_SET_BITRATE_REQUEST, bitrate);
            o::opus_encoder_ctl(p, o::OPUS_SET_COMPLEXITY_REQUEST, 8i32);
            // Cada pacote leva uma cópia simples do anterior: perder um não dá estalo.
            o::opus_encoder_ctl(p, o::OPUS_SET_INBAND_FEC_REQUEST, 1i32);
            o::opus_encoder_ctl(p, o::OPUS_SET_PACKET_LOSS_PERC_REQUEST, 5i32);
            Some(Encoder(p))
        }
    }
    /// 20 ms (`FRAME` amostras por lado, intercaladas).
    pub fn encode(&mut self, pcm: &[f32]) -> Vec<u8> {
        debug_assert_eq!(pcm.len(), FRAME * 2);
        let mut out = vec![0u8; 1275];
        let n = unsafe { o::opus_encode_float(self.0, pcm.as_ptr(), FRAME as i32, out.as_mut_ptr(), out.len() as i32) };
        out.truncate(n.max(0) as usize);
        out
    }
}
impl Drop for Encoder { fn drop(&mut self) { unsafe { o::opus_encoder_destroy(self.0) } } }

pub struct Decoder(*mut o::OpusDecoder);
unsafe impl Send for Decoder {}
impl Decoder {
    pub fn new() -> Option<Decoder> {
        let mut e = 0;
        let p = unsafe { o::opus_decoder_create(48000, 2, &mut e) };
        (!p.is_null() && e == 0).then_some(Decoder(p))
    }
    /// `None` = pacote perdido: inventa um som parecido com o anterior. `fec`: recupera o pacote ANTERIOR a este.
    pub fn decode(&mut self, data: Option<&[u8]>, fec: bool, frames: usize, out: &mut Vec<f32>) -> usize {
        let at = out.len();
        out.resize(at + frames * 2, 0.0);
        let (p, n) = data.map_or((std::ptr::null(), 0), |d| (d.as_ptr(), d.len() as i32));
        let got = unsafe { o::opus_decode_float(self.0, p, n, out[at..].as_mut_ptr(), frames as i32, fec as i32) }.max(0) as usize;
        out.truncate(at + got * 2);
        got
    }
}
impl Drop for Decoder { fn drop(&mut self) { unsafe { o::opus_decoder_destroy(self.0) } } }
