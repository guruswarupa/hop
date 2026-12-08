//! Sender-side rate control from receiver reports.
//!
//! Video: additive increase (+5 % per clean report), multiplicative decrease
//! (−15 % past 2 % loss, −30 % past 10 %), bounded to 300–1200 kbps and
//! capped by the congestion controller's bandwidth estimate when known. A
//! new hint is surfaced when the target moved by ≥ 10 % since the last one.
//! Audio: Opus bitrate and expected-loss setting follow the same loss signal.

pub const VIDEO_MIN_KBPS: u32 = 300;
pub const VIDEO_MAX_KBPS: u32 = 1200;
pub const VIDEO_START_KBPS: u32 = 600;

#[derive(Debug, Clone)]
pub struct RateController {
    video_kbps: f64,
    last_hint: u32,
    pub audio_bps: i32,
    pub audio_loss_pct: i32,
}

impl Default for RateController {
    fn default() -> Self {
        Self::new()
    }
}

impl RateController {
    pub fn new() -> Self {
        RateController {
            video_kbps: VIDEO_START_KBPS as f64,
            last_hint: VIDEO_START_KBPS,
            audio_bps: 24_000,
            audio_loss_pct: 5,
        }
    }

    pub fn video_kbps(&self) -> u32 {
        self.video_kbps.round() as u32
    }

    /// Feeds one receiver report. `loss` is the fraction (0..1) of media
    /// lost; `bandwidth_kbps` the transport's estimate if any. Returns a new
    /// video bitrate hint when it changed enough to be worth applying.
    pub fn on_report(&mut self, loss: f64, bandwidth_kbps: Option<u32>) -> Option<u32> {
        let loss = if loss.is_finite() {
            loss.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if loss > 0.10 {
            self.video_kbps *= 0.70;
        } else if loss > 0.02 {
            self.video_kbps *= 0.85;
        } else {
            self.video_kbps *= 1.05;
        }
        if let Some(bw) = bandwidth_kbps.filter(|b| *b > 0) {
            // Leave room for audio and overhead.
            self.video_kbps = self.video_kbps.min(bw as f64 * 0.8);
        }
        self.video_kbps = self
            .video_kbps
            .clamp(VIDEO_MIN_KBPS as f64, VIDEO_MAX_KBPS as f64);
        self.audio_loss_pct = ((loss * 100.0).round() as i32 + 2).clamp(0, 30);
        self.audio_bps = if loss > 0.10 { 16_000 } else { 24_000 };
        let now = self.video_kbps();
        let moved = (now as f64 - self.last_hint as f64).abs() / self.last_hint.max(1) as f64;
        if moved >= 0.10 {
            self.last_hint = now;
            Some(now)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backs_off_and_recovers_within_bounds() {
        let mut r = RateController::new();
        let mut hints = Vec::new();
        for _ in 0..10 {
            if let Some(h) = r.on_report(0.2, None) {
                hints.push(h);
            }
        }
        assert_eq!(r.video_kbps(), VIDEO_MIN_KBPS);
        assert!(!hints.is_empty());
        assert_eq!(r.audio_bps, 16_000);
        for _ in 0..60 {
            r.on_report(0.0, None);
        }
        assert_eq!(r.video_kbps(), VIDEO_MAX_KBPS);
        r.on_report(0.0, Some(500));
        assert_eq!(r.video_kbps(), 400);
        r.on_report(f64::NAN, None);
        assert!(r.video_kbps() >= VIDEO_MIN_KBPS);
    }
}
