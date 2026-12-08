//! Safe wrappers around libopus 1.3.1 (`unsafe-libopus`: the C library
//! translated to Rust, so it cross-compiles to Android with no C toolchain).
//!
//! Mono, 48 kHz, 20 ms frames (960 samples). Decoding untrusted packets runs
//! under `catch_unwind` as a last line of defence: a panic resets the
//! decoder and yields silence instead of unwinding into the caller.

use std::panic::{AssertUnwindSafe, catch_unwind};

#[allow(clippy::unsafe_removed_from_name)]
use unsafe_libopus as ffi;
use unsafe_libopus::{opus_decoder_ctl, opus_encoder_ctl};

pub const SAMPLE_RATE: i32 = 48_000;
pub const FRAME: usize = 960;
/// Upper bound on an encoded 20 ms packet we produce.
const MAX_PACKET: usize = 1275;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusError(pub i32);

impl std::fmt::Display for OpusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "opus error {}", self.0)
    }
}

impl std::error::Error for OpusError {}

pub struct Encoder {
    st: *mut ffi::OpusEncoder,
}

// The encoder state is plain memory owned by this value; libopus has no
// thread affinity.
unsafe impl Send for Encoder {}

impl Encoder {
    /// VoIP encoder with in-band FEC enabled.
    pub fn new(bitrate: i32) -> Result<Encoder, OpusError> {
        let mut err = 0i32;
        let st = unsafe {
            ffi::opus_encoder_create(SAMPLE_RATE, 1, ffi::OPUS_APPLICATION_VOIP, &mut err)
        };
        if st.is_null() || err != ffi::OPUS_OK {
            return Err(OpusError(err));
        }
        let mut e = Encoder { st };
        unsafe {
            opus_encoder_ctl!(e.st, ffi::OPUS_SET_INBAND_FEC_REQUEST, 1);
            opus_encoder_ctl!(e.st, ffi::OPUS_SET_SIGNAL_REQUEST, ffi::OPUS_SIGNAL_VOICE);
            opus_encoder_ctl!(e.st, ffi::OPUS_SET_COMPLEXITY_REQUEST, 5);
        }
        e.set_bitrate(bitrate);
        e.set_packet_loss(5);
        Ok(e)
    }

    pub fn set_bitrate(&mut self, bps: i32) {
        let bps = bps.clamp(8_000, 64_000);
        unsafe {
            opus_encoder_ctl!(self.st, ffi::OPUS_SET_BITRATE_REQUEST, bps);
        }
    }

    /// Expected loss percentage (tunes how much FEC is spent).
    pub fn set_packet_loss(&mut self, pct: i32) {
        unsafe {
            opus_encoder_ctl!(
                self.st,
                ffi::OPUS_SET_PACKET_LOSS_PERC_REQUEST,
                pct.clamp(0, 50)
            );
        }
    }

    /// Encodes one 20 ms frame. `pcm` shorter than 960 samples is padded
    /// with silence, longer is truncated.
    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<u8>, OpusError> {
        let mut frame = [0i16; FRAME];
        let n = pcm.len().min(FRAME);
        frame[..n].copy_from_slice(&pcm[..n]);
        let mut out = vec![0u8; MAX_PACKET];
        let len = unsafe {
            ffi::opus_encode(
                self.st,
                frame.as_ptr(),
                FRAME as i32,
                out.as_mut_ptr(),
                MAX_PACKET as i32,
            )
        };
        if len < 0 {
            return Err(OpusError(len));
        }
        out.truncate(len as usize);
        Ok(out)
    }
}

fn rms(x: &[i16]) -> f32 {
    (x.iter().map(|&s| (s as f32).powi(2)).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { ffi::opus_encoder_destroy(self.st) }
    }
}

pub struct Decoder {
    st: *mut ffi::OpusDecoder,
    /// RMS of the last frame decoded from a real packet: concealment is
    /// never allowed to be louder than what was actually heard.
    last_rms: f32,
    /// Last sample of the previous output frame, to fade out from if a frame is rejected.
    last_sample: i16,
    /// The previous frame was concealed. The translated decoder's first real packet after
    /// concealment can come out as a full-scale burst, so it decodes from a fresh state.
    after_conceal: bool,
    /// The previous frame came from a loss-recovery path (concealment, FEC, or a rejected
    /// burst), so this one is checked for a burst too.
    recovering: bool,
}

unsafe impl Send for Decoder {}

/// Consecutive samples at (nearly) full scale: the translated decoder's loss-recovery paths
/// emit runs like this as garbage, heard as a loud tick. Real audio can have them too (a hot
/// microphone clips, and the codec overshoots on loud speech from phones without a limiter,
/// such as 0.2.x), so only frames on a loss-recovery path are checked.
const GARBAGE_RUN: usize = 12;

fn has_garbage_run(x: &[i16]) -> bool {
    let mut run = 0;
    for &s in x {
        if s >= 32_700 || s <= -32_700 {
            run += 1;
            if run >= GARBAGE_RUN {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

impl Decoder {
    pub fn new() -> Result<Decoder, OpusError> {
        let mut err = 0i32;
        let st = unsafe { ffi::opus_decoder_create(SAMPLE_RATE, 1, &mut err) };
        if st.is_null() || err != ffi::OPUS_OK {
            return Err(OpusError(err));
        }
        Ok(Decoder {
            st,
            last_rms: 0.0,
            last_sample: 0,
            after_conceal: false,
            recovering: false,
        })
    }

    fn reset(&mut self) {
        unsafe {
            opus_decoder_ctl!(self.st, ffi::OPUS_RESET_STATE);
        }
    }

    fn run(&mut self, data: Option<&[u8]>, fec: bool) -> Vec<i16> {
        if let Some(d) = data
            && (d.is_empty() || d.len() > MAX_PACKET)
        {
            return vec![0i16; FRAME];
        }
        if data.is_some() && !fec && self.after_conceal {
            self.reset();
        }
        self.after_conceal = data.is_none();
        let recovery = data.is_none() || fec || self.recovering;
        self.recovering = data.is_none() || fec;
        let mut pcm = vec![0f32; FRAME];
        let st = self.st;
        let res = catch_unwind(AssertUnwindSafe(|| unsafe {
            let (ptr, len) = match data {
                Some(d) => (d.as_ptr(), d.len() as i32),
                None => (std::ptr::null(), 0),
            };
            ffi::opus_decode_float(st, ptr, len, pcm.as_mut_ptr(), FRAME as i32, fec as i32)
        }));
        let n = match res {
            Ok(n) if n > 0 => (n as usize).min(FRAME),
            Ok(_) => return vec![0i16; FRAME],
            Err(_) => {
                tracing::warn!("opus decoder panicked on a packet; resetting");
                self.reset();
                return vec![0i16; FRAME];
            }
        };
        pcm[n..].fill(0.0);
        // The translated decoder's PLC can produce non-finite samples (e.g.
        // concealing after digital silence); drop such frames and reset.
        if pcm.iter().any(|x| !x.is_finite()) {
            self.reset();
            return vec![0i16; FRAME];
        }
        let mut out: Vec<i16> = pcm
            .iter()
            .map(|&x| (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16)
            .collect();
        if recovery && has_garbage_run(&out) {
            // A loud burst out of a loss-recovery path: not audio. Fade out from where the
            // last frame ended and start the decoder afresh.
            tracing::debug!("opus decoder produced a full-scale burst; dropped");
            self.reset();
            self.after_conceal = false;
            self.recovering = true;
            return self.fade_out_frame();
        }
        let r = rms(&out);
        if data.is_some() {
            self.last_rms = r;
        } else {
            // Concealment: never louder than the last real audio, fading.
            let cap = self.last_rms * 1.2 + 30.0;
            if r > cap {
                let g = cap / r;
                for x in &mut out {
                    *x = (*x as f32 * g) as i16;
                }
            }
            self.last_rms *= 0.7;
        }
        self.last_sample = out.last().copied().unwrap_or(0);
        out
    }

    /// A frame that ramps the previous frame's last sample to zero, so rejecting a frame does
    /// not add a click of its own.
    fn fade_out_frame(&mut self) -> Vec<i16> {
        let from = self.last_sample as i32;
        let n = 192usize;
        let mut out = vec![0i16; FRAME];
        for (i, x) in out.iter_mut().take(n).enumerate() {
            *x = (from * (n - i) as i32 / n as i32) as i16;
        }
        self.last_sample = 0;
        self.last_rms *= 0.5;
        out
    }

    /// Decodes one packet into a 20 ms frame (silence on a bad packet).
    pub fn decode(&mut self, packet: &[u8]) -> Vec<i16> {
        self.run(Some(packet), false)
    }

    /// Recovers the frame *before* `next_packet` from its in-band FEC data.
    pub fn decode_fec(&mut self, next_packet: &[u8]) -> Vec<i16> {
        self.run(Some(next_packet), true)
    }

    /// Packet-loss concealment for one missing frame.
    pub fn conceal(&mut self) -> Vec<i16> {
        self.run(None, false)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { ffi::opus_decoder_destroy(self.st) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    pub fn sine(freq: f32, start: usize, amp: f32) -> Vec<i16> {
        (0..FRAME)
            .map(|i| {
                let t = (start + i) as f32 / SAMPLE_RATE as f32;
                (amp * (2.0 * std::f32::consts::PI * freq * t).sin()) as i16
            })
            .collect()
    }

    #[test]
    fn sine_roundtrip_fec_and_plc() {
        let mut enc = Encoder::new(24_000).unwrap();
        let mut dec = Decoder::new().unwrap();
        let mut packets = Vec::new();
        for f in 0..50 {
            let p = enc.encode(&sine(440.0, f * FRAME, 8000.0)).unwrap();
            assert!(!p.is_empty() && p.len() < 400, "len {}", p.len());
            packets.push(p);
        }
        let mut out = Vec::new();
        for p in &packets[..40] {
            out.extend(dec.decode(p));
        }
        // Steady state: energy close to the input's (8000/√2 ≈ 5657).
        let tail = &out[20 * FRAME..40 * FRAME];
        let r = rms(tail);
        assert!((3500.0..8000.0).contains(&r), "rms {r}");
        // Zero crossings ≈ 2·440 per second.
        let zc = tail.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        let hz = zc as f32 / 2.0 / (tail.len() as f32 / SAMPLE_RATE as f32);
        assert!((400.0..480.0).contains(&hz), "hz {hz}");
        // Lost packet 40: FEC from 41, then PLC.
        let rec = dec.decode_fec(&packets[41]);
        assert!(rms(&rec) > 1000.0);
        let plc = dec.conceal();
        assert_eq!(plc.len(), FRAME);
        // Garbage is not fatal.
        assert_eq!(dec.decode(&[0xff; 3]).len(), FRAME);
        assert_eq!(dec.decode(&[]).len(), FRAME);
        enc.set_bitrate(1);
        enc.set_packet_loss(100);
        assert!(enc.encode(&[0; 10]).is_ok());
    }

    #[test]
    fn concealment_never_exceeds_recent_energy() {
        let mut enc = Encoder::new(24_000).unwrap();
        let mut dec = Decoder::new().unwrap();
        // Tone, then silence, then the stream stops.
        for f in 0..25 {
            dec.decode(&enc.encode(&sine(440.0, f * FRAME, 8000.0)).unwrap());
        }
        let mut last = Vec::new();
        for _ in 0..25 {
            last = dec.decode(&enc.encode(&[0i16; FRAME]).unwrap());
        }
        assert!(rms(&last) < 50.0, "silence rms {}", rms(&last));
        for i in 0..10 {
            let r = rms(&dec.conceal());
            assert!(r < 500.0, "conceal {i} after silence: rms {r}");
        }
        // Concealing a tone stays below the tone's level and fades.
        let mut dec = Decoder::new().unwrap();
        for f in 0..25 {
            dec.decode(&enc.encode(&sine(440.0, f * FRAME, 8000.0)).unwrap());
        }
        for i in 0..10 {
            let r = rms(&dec.conceal());
            assert!(r < 8000.0, "conceal {i} after tone: rms {r}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]
        #[test]
        fn decoder_survives_random_packets(
            packets in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..400), 1..8)
        ) {
            let mut dec = Decoder::new().unwrap();
            for p in &packets {
                prop_assert_eq!(dec.decode(p).len(), FRAME);
                prop_assert_eq!(dec.decode_fec(p).len(), FRAME);
                prop_assert_eq!(dec.conceal().len(), FRAME);
            }
        }
    }

    /// Regression: with a quiet line (the phone's noise processing sends digital silence), the
    /// decoder's concealment and FEC paths used to emit full-scale bursts, heard as ticks.
    #[test]
    fn loss_during_silence_never_bursts() {
        for fec in [false, true] {
            let mut enc = Encoder::new(24_000).unwrap();
            let mut dec = Decoder::new().unwrap();
            let silence = vec![0i16; FRAME];
            let packets: Vec<Vec<u8>> = (0..120).map(|_| enc.encode(&silence).unwrap()).collect();
            for (i, p) in packets.iter().enumerate() {
                let out = if i % 7 == 3 {
                    if fec {
                        dec.decode_fec(&packets[i + 1])
                    } else {
                        dec.conceal()
                    }
                } else {
                    dec.decode(p)
                };
                let peak = out.iter().map(|x| (*x as i32).abs()).max().unwrap();
                assert!(peak < 2_000, "fec={fec} frame {i}: peak {peak}");
            }
        }
    }

    /// Loud speech from a phone that clips (0.2.x has no limiter) decodes to runs of full-scale
    /// samples. Those are real audio: only loss-recovery frames may be rejected as bursts.
    #[test]
    fn loud_clipped_speech_is_never_rejected() {
        let voice = |i: usize| -> i16 {
            let t = i as f32 / 48_000.0;
            let env = 0.6 + 0.4 * (2.0 * std::f32::consts::PI * 3.0 * t).sin();
            let s: f32 = (1..=12)
                .map(|h| (2.0 * std::f32::consts::PI * 140.0 * h as f32 * t).sin() / h as f32)
                .sum();
            (60_000.0 * env * s).clamp(-32768.0, 32767.0) as i16
        };
        for bitrate in [16_000, 24_000, 32_000] {
            let mut enc = Encoder::new(bitrate).unwrap();
            let mut dec = Decoder::new().unwrap();
            let mut rail_runs = 0;
            for f in 0..250 {
                let frame: Vec<i16> = (0..FRAME).map(|j| voice(f * FRAME + j)).collect();
                let out = dec.decode(&enc.encode(&frame).unwrap());
                rail_runs += has_garbage_run(&out) as usize;
                // A rejected frame is a short fade into silence.
                assert!(
                    out[400..].iter().any(|&x| x != 0),
                    "bitrate {bitrate} frame {f} rejected"
                );
            }
            // The input really does decode to full-scale runs, so the test means something.
            if bitrate == 16_000 {
                assert!(rail_runs > 0);
            }
        }
    }
}
