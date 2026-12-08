//! Voice calls: the microphone and speakers of the computer (WASAPI, CoreAudio or ALSA through cpal), joined to the core's
//! 48 kHz mono, 20 ms frames. The core does the encoding, the jitter buffer and the concealment;
//! this turns whatever the sound card runs at into those frames and back.
//!
//! No echo cancellation: use headphones, or the other person hears themselves.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream};
use hop_core::HopNode;
use hop_core::hop_net::MediaSink;
use serde_json::json;

const RATE: f32 = 48_000.0;
const FRAME: usize = 960;
/// Played audio held at most this long (400 ms); more means we are falling behind, so it is trimmed.
const MAX_QUEUED: usize = 19_200;
/// Wait for this much (40 ms) before playing after the queue ran dry, so one late frame is not a click.
const PRIME: usize = 1_920;

#[derive(Default)]
struct Shared {
    play: Mutex<VecDeque<i16>>,
    call: Mutex<Option<String>>,
    muted: AtomicBool,
}

/// Receives the call's decoded audio from the core.
struct Sink(Arc<Shared>);

impl MediaSink for Sink {
    fn on_audio(&self, call_id: &str, pcm: Vec<i16>) {
        if self.0.call.lock().ok().and_then(|c| c.clone()).as_deref() != Some(call_id) {
            return;
        }
        if let Ok(mut q) = self.0.play.lock() {
            q.extend(pcm);
            let over = q.len().saturating_sub(MAX_QUEUED);
            q.drain(..over);
        }
    }
    fn on_video(&self, _: &str, _: Vec<u8>, _: bool, _: i64) {}
    fn on_bitrate_hint(&self, _: &str, _: u32) {}
    fn on_keyframe_request(&self, _: &str) {}
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub struct CallAudio {
    shared: Arc<Shared>,
    running: Mutex<Option<Running>>,
}

impl Default for CallAudio {
    fn default() -> Self {
        CallAudio {
            shared: Arc::new(Shared::default()),
            running: Mutex::new(None),
        }
    }
}

impl CallAudio {
    pub fn sink(&self) -> Arc<dyn MediaSink> {
        Arc::new(Sink(self.shared.clone()))
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    /// Opens the microphone and speakers for `call_id` and starts sending its audio. Anything that
    /// cannot be opened is passed to `report` (the window shows it), so a call without sound is never silent
    /// about why.
    pub fn start(
        &self,
        node: Arc<HopNode>,
        call_id: String,
        report: Arc<dyn Fn(String) + Send + Sync>,
    ) {
        self.stop();
        *self.shared.call.lock().unwrap() = Some(call_id.clone());
        self.shared.play.lock().unwrap().clear();
        self.shared.muted.store(false, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let shared = self.shared.clone();
        let stop2 = stop.clone();
        // The streams live on their own thread: cpal streams must stay where they were made.
        let thread = std::thread::Builder::new()
            .name("hop-call-audio".into())
            .spawn(move || {
                let (tx, rx) = mpsc::channel::<Vec<i16>>();
                let streams = open_streams(shared, tx, &*report);
                let id = call_id.clone();
                let sender = std::thread::spawn(move || {
                    while let Ok(frame) = rx.recv() {
                        let _ = node.call_send_audio(id.clone(), frame);
                    }
                });
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                drop(streams); // closes the input stream, which ends the sender
                let _ = sender.join();
            });
        *self.running.lock().unwrap() = thread.ok().map(|t| Running {
            stop,
            thread: Some(t),
        });
    }

    pub fn stop(&self) {
        if let Some(mut r) = self.running.lock().unwrap().take() {
            r.stop.store(true, Ordering::Relaxed);
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
        }
        *self.shared.call.lock().unwrap() = None;
        self.shared.play.lock().unwrap().clear();
    }
}

fn open_streams(
    shared: Arc<Shared>,
    tx: mpsc::Sender<Vec<i16>>,
    report: &(dyn Fn(String) + Send + Sync),
) -> (Option<Stream>, Option<Stream>) {
    let host = cpal::default_host();
    let input = match host.default_input_device() {
        None => {
            report("No microphone found, so the other person can't hear you. Plug one in, then call again.".into());
            None
        }
        Some(d) => match input_stream(&d, shared.clone(), tx) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("hop: microphone: {e}");
                report(format!(
                    "Couldn't open the microphone ({e}). Check Windows Settings, Privacy, Microphone, and allow desktop apps."
                ));
                None
            }
        },
    };
    let output = match host.default_output_device() {
        None => {
            report("No speakers or headphones found, so you can't hear the call.".into());
            None
        }
        Some(d) => match output_stream(&d, shared) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("hop: speakers: {e}");
                report(format!("Couldn't open the speakers ({e})."));
                None
            }
        },
    };
    (input, output)
}

/// The computer's default microphone and speakers, for the Settings page.
pub fn describe() -> serde_json::Value {
    let host = cpal::default_host();
    let info = |d: Option<cpal::Device>, input: bool| -> serde_json::Value {
        let Some(d) = d else {
            return serde_json::Value::Null;
        };
        let name = d.name().unwrap_or_else(|_| "Unknown device".into());
        let cfg = if input {
            d.default_input_config()
        } else {
            d.default_output_config()
        };
        match cfg {
            Ok(c) => json!({ "name": name, "rate": c.sample_rate().0, "channels": c.channels() }),
            Err(e) => json!({ "name": name, "error": e.to_string() }),
        }
    };
    json!({ "input": info(host.default_input_device(), true), "output": info(host.default_output_device(), false) })
}

/// Plays a short beep on the default speakers so the person can tell whether they work.
pub fn test_tone() -> Result<(), String> {
    let dev = cpal::default_host()
        .default_output_device()
        .ok_or("No speakers or headphones found.")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let (channels, rate) = (cfg.channels() as usize, cfg.sample_rate().0 as f32);
    let conf = cfg.config();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => tone::<f32>(&dev, &conf, channels, rate),
        SampleFormat::I16 => tone::<i16>(&dev, &conf, channels, rate),
        SampleFormat::U16 => tone::<u16>(&dev, &conf, channels, rate),
        f => Err(format!("unsupported output format {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(750));
    Ok(())
}

fn tone<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    conf: &cpal::StreamConfig,
    channels: usize,
    rate: f32,
) -> Result<Stream, String> {
    let mut t = 0f32;
    dev.build_output_stream(
        conf,
        move |data: &mut [T], _| {
            for frame in data.chunks_mut(channels) {
                // 0.6 s of 660 Hz, faded in and out so it does not click.
                let env = (t * 25.0).min(1.0) * ((0.6 - t) * 25.0).clamp(0.0, 1.0);
                let v = (t * std::f32::consts::TAU * 660.0).sin() * 0.2 * env;
                t += 1.0 / rate;
                let s = T::from_sample(v);
                frame.iter_mut().for_each(|o| *o = s);
            }
        },
        |e| eprintln!("hop: test tone: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

/// Listens to the default microphone for a moment and returns the loudest level heard, 0.0 to 1.0.
pub fn mic_level() -> Result<f32, String> {
    let dev = cpal::default_host()
        .default_input_device()
        .ok_or("No microphone found.")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let conf = cfg.config();
    let peak = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => level::<f32>(&dev, &conf, peak.clone()),
        SampleFormat::I16 => level::<i16>(&dev, &conf, peak.clone()),
        SampleFormat::U16 => level::<u16>(&dev, &conf, peak.clone()),
        f => Err(format!("unsupported input format {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(1500));
    drop(stream);
    Ok(f32::from_bits(peak.load(Ordering::Relaxed)).min(1.0))
}

fn level<T: SizedSample>(
    dev: &cpal::Device,
    conf: &cpal::StreamConfig,
    peak: Arc<std::sync::atomic::AtomicU32>,
) -> Result<Stream, String>
where
    f32: FromSample<T>,
{
    dev.build_input_stream(
        conf,
        move |data: &[T], _| {
            for s in data {
                // Positive floats order the same as their bits, so a plain max works.
                peak.fetch_max(f32::from_sample(*s).abs().to_bits(), Ordering::Relaxed);
            }
        },
        |e| eprintln!("hop: microphone test: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

fn output_stream(dev: &cpal::Device, shared: Arc<Shared>) -> Result<Stream, String> {
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let (channels, rate) = (cfg.channels() as usize, cfg.sample_rate().0 as f32);
    let conf = cfg.config();
    match cfg.sample_format() {
        SampleFormat::F32 => build_out::<f32>(dev, &conf, channels, rate, shared),
        SampleFormat::I16 => build_out::<i16>(dev, &conf, channels, rate, shared),
        SampleFormat::U16 => build_out::<u16>(dev, &conf, channels, rate, shared),
        f => Err(format!("unsupported output format {f:?}")),
    }
}

fn build_out<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    conf: &cpal::StreamConfig,
    channels: usize,
    rate: f32,
    shared: Arc<Shared>,
) -> Result<Stream, String> {
    let step = RATE / rate; // source samples consumed per output sample
    let (mut prev, mut cur, mut phase, mut primed) = (0f32, 0f32, 1f32, false);
    let stream = dev
        .build_output_stream(
            conf,
            move |data: &mut [T], _| {
                let mut q = shared.play.lock().unwrap();
                if !primed && q.len() >= PRIME {
                    primed = true;
                }
                for frame in data.chunks_mut(channels) {
                    let v = if primed {
                        phase += step;
                        while phase >= 1.0 {
                            prev = cur;
                            match q.pop_front() {
                                Some(s) => cur = s as f32 / 32768.0,
                                None => {
                                    cur = 0.0;
                                    primed = false; // ran dry: refill before playing on
                                }
                            }
                            phase -= 1.0;
                        }
                        prev + (cur - prev) * phase
                    } else {
                        0.0
                    };
                    let t = T::from_sample(v);
                    frame.iter_mut().for_each(|o| *o = t);
                }
            },
            |e| eprintln!("hop: speaker stream: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn input_stream(
    dev: &cpal::Device,
    shared: Arc<Shared>,
    tx: mpsc::Sender<Vec<i16>>,
) -> Result<Stream, String> {
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let (channels, rate) = (cfg.channels() as usize, cfg.sample_rate().0 as f32);
    let conf = cfg.config();
    match cfg.sample_format() {
        SampleFormat::F32 => build_in::<f32>(dev, &conf, channels, rate, shared, tx),
        SampleFormat::I16 => build_in::<i16>(dev, &conf, channels, rate, shared, tx),
        SampleFormat::U16 => build_in::<u16>(dev, &conf, channels, rate, shared, tx),
        f => Err(format!("unsupported input format {f:?}")),
    }
}

fn build_in<T: SizedSample>(
    dev: &cpal::Device,
    conf: &cpal::StreamConfig,
    channels: usize,
    rate: f32,
    shared: Arc<Shared>,
    tx: mpsc::Sender<Vec<i16>>,
) -> Result<Stream, String>
where
    f32: FromSample<T>,
{
    let step = rate / RATE; // input samples consumed per output sample
    let (mut prev, mut pos) = (0f32, 0f32);
    let mut acc: Vec<f32> = Vec::with_capacity(FRAME * 2);
    let stream = dev
        .build_input_stream(
            conf,
            move |data: &[T], _| {
                for frame in data.chunks(channels) {
                    let x =
                        frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32;
                    while pos < 1.0 {
                        acc.push(prev + (x - prev) * pos);
                        pos += step;
                    }
                    pos -= 1.0;
                    prev = x;
                }
                while acc.len() >= FRAME {
                    let muted = shared.muted.load(Ordering::Relaxed);
                    let pcm: Vec<i16> = acc
                        .drain(..FRAME)
                        .map(|v| {
                            if muted {
                                0
                            } else {
                                (v * 32767.0).clamp(-32768.0, 32767.0) as i16
                            }
                        })
                        .collect();
                    let _ = tx.send(pcm);
                }
            },
            |e| eprintln!("hop: microphone stream: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_calls_audio_is_queued_and_the_queue_is_bounded() {
        let a = CallAudio::default();
        let sink = a.sink();
        sink.on_audio("c1", vec![1; 960]); // no call yet: ignored
        assert!(a.shared.play.lock().unwrap().is_empty());
        *a.shared.call.lock().unwrap() = Some("c1".into());
        sink.on_audio("other", vec![1; 960]);
        assert!(a.shared.play.lock().unwrap().is_empty());
        for _ in 0..100 {
            sink.on_audio("c1", vec![1; 960]);
        }
        assert_eq!(a.shared.play.lock().unwrap().len(), MAX_QUEUED);
    }
}
