//! Adaptive jitter buffer for 20 ms audio packets.
//!
//! Packets are pushed as they arrive (any order, duplicates, late) and the
//! playout clock pops one decision per 20 ms: play this packet, recover it
//! from the next packet's FEC, conceal it, or (before playout starts / while
//! rebuffering) play silence.
//!
//! The target depth is the larger of two estimates, clamped to 40..300 ms:
//! the RFC 3550 interarrival-jitter estimate (`3·jitter + 10 ms`), and the
//! 97th-percentile arrival delay over the last five seconds plus one frame.
//! The mean alone under-sizes the buffer when most packets are punctual and a
//! few are very late (a busy phone's capture thread), and each late packet is
//! an audible tick. When the buffer holds more than target + 80 ms (e.g. after
//! a burst), the oldest packets are dropped so latency comes back down.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

pub const FRAME_MS: f64 = 20.0;
const MIN_TARGET: usize = 2;
const MAX_TARGET: usize = 15;
/// Extra frames tolerated above target before dropping to catch up.
const SLACK: usize = 4;
/// Arrival delays remembered for the percentile estimate (5 s of packets).
const DELAY_WINDOW: usize = 250;
/// Fewer samples than this and the percentile is not trusted yet.
const DELAY_MIN_SAMPLES: usize = 25;
/// Ticks between stretches (12 = 240 ms) while the buffer is deepening toward its target.
const GROW_EVERY: u32 = 12;
/// Consecutive misses before we stop concealing and rebuffer.
const MAX_CONCEAL: u32 = 5;
/// Never hold more than this many packets (bounded memory under abuse).
const MAX_HELD: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Playout {
    /// Decode this packet.
    Packet(Vec<u8>),
    /// The packet is missing but the next one is here: decode its FEC.
    Fec(Vec<u8>),
    /// Missing: run packet-loss concealment.
    Conceal,
    /// Not playing (buffering, or the stream paused): output silence.
    Silence,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct JitterStats {
    pub received: u64,
    pub duplicates: u64,
    pub late: u64,
    pub played: u64,
    pub fec: u64,
    pub concealed: u64,
    pub dropped_for_latency: u64,
    pub jitter_ms: f64,
    pub target_ms: f64,
    pub depth_ms: f64,
}

#[derive(Debug)]
pub struct JitterBuffer {
    packets: BTreeMap<u32, Vec<u8>>,
    /// Next sequence number to play (relative ordering uses wrapping math).
    next: Option<u32>,
    playing: bool,
    misses: u32,
    /// Ticks since the buffer last stretched to deepen.
    since_grow: u32,
    jitter_ms: f64,
    last_transit: Option<f64>,
    last_pushed: Option<u32>,
    /// Recent one-way transit times (arrival minus send clock), for the percentile.
    transits: VecDeque<f64>,
    /// 97th-percentile delay above the quickest recent packet, in ms.
    delay_p97_ms: f64,
    /// Scratch space for the percentile, kept so a packet arriving costs no allocation.
    scratch: Vec<f64>,
    epoch: Instant,
    stats: JitterStats,
}

/// `a - b` for wrapping sequence numbers.
fn seq_diff(a: u32, b: u32) -> i64 {
    a.wrapping_sub(b) as i32 as i64
}

impl Default for JitterBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl JitterBuffer {
    pub fn new() -> Self {
        JitterBuffer {
            packets: BTreeMap::new(),
            next: None,
            playing: false,
            misses: 0,
            since_grow: GROW_EVERY,
            jitter_ms: 0.0,
            last_transit: None,
            last_pushed: None,
            transits: VecDeque::with_capacity(DELAY_WINDOW),
            delay_p97_ms: 0.0,
            scratch: Vec::with_capacity(DELAY_WINDOW),
            epoch: Instant::now(),
            stats: JitterStats::default(),
        }
    }

    pub fn target_frames(&self) -> usize {
        let by_mean = (3.0 * self.jitter_ms + 10.0) / FRAME_MS;
        let by_tail = (self.delay_p97_ms + FRAME_MS) / FRAME_MS;
        (by_mean.max(by_tail).ceil() as usize).clamp(MIN_TARGET, MAX_TARGET)
    }

    /// Records a packet's transit time and refreshes the tail-delay estimate.
    fn note_transit(&mut self, transit: f64, near: bool) {
        if !near {
            // A jump in sequence numbers (sender restart, long pause) resets the baseline.
            self.transits.clear();
        }
        if self.transits.len() == DELAY_WINDOW {
            self.transits.pop_front();
        }
        self.transits.push_back(transit);
        if self.transits.len() < DELAY_MIN_SAMPLES {
            self.delay_p97_ms = 0.0;
            return;
        }
        // Partial selection over a reused buffer: O(n) and allocation-free (`at` < len, which
        // is at least DELAY_MIN_SAMPLES here).
        self.scratch.clear();
        self.scratch.extend(self.transits.iter().copied());
        let at = ((self.scratch.len() - 1) as f64 * 0.97) as usize;
        let (below, p97, _) = self
            .scratch
            .select_nth_unstable_by(at, |a, b| a.total_cmp(b));
        let p97 = *p97;
        let min = below.iter().copied().fold(p97, f64::min);
        self.delay_p97_ms = (p97 - min).max(0.0);
    }

    /// Reference point for wrap-aware ordering.
    fn reference(&self) -> Option<u32> {
        self.next.or(self.last_pushed)
    }

    fn newest(&self) -> Option<u32> {
        let r = self.reference()?;
        self.packets.keys().copied().max_by_key(|s| seq_diff(*s, r))
    }

    fn depth(&self) -> usize {
        match (self.next, self.newest()) {
            (Some(n), Some(last)) => (seq_diff(last, n) + 1).max(0) as usize,
            (None, Some(_)) => self.packets.len(),
            _ => 0,
        }
    }

    /// Adds a packet that arrived at `now`.
    pub fn push(&mut self, seq: u32, payload: Vec<u8>, now: Instant) {
        self.stats.received += 1;
        // RFC 3550 jitter: transit = arrival - send time (seq · 20 ms).
        let arrival = now.saturating_duration_since(self.epoch).as_secs_f64() * 1000.0;
        let transit = arrival - seq as f64 * FRAME_MS;
        // Only consecutive-ish packets say anything about jitter; a jump in
        // sequence numbers (sender restart, long pause) resets the baseline.
        let near = self
            .last_pushed
            .is_some_and(|l| seq_diff(seq, l).abs() <= 50);
        if let (Some(prev), true) = (self.last_transit, near) {
            let d = (transit - prev).abs();
            if d < 2_000.0 {
                self.jitter_ms += (d - self.jitter_ms) / 16.0;
            }
        }
        self.note_transit(transit, near || self.last_pushed.is_none());
        self.last_transit = Some(transit);
        self.last_pushed = Some(seq);
        if let Some(n) = self.next
            && seq_diff(seq, n) < 0
        {
            self.stats.late += 1;
            return;
        }
        if self.packets.contains_key(&seq) {
            self.stats.duplicates += 1;
            return;
        }
        // Wildly far ahead (or a restarted sender): start over from here.
        if let Some(n) = self.next
            && seq_diff(seq, n) > 1_000
        {
            self.packets.clear();
            self.next = None;
            self.playing = false;
        }
        self.packets.insert(seq, payload);
        while self.packets.len() > MAX_HELD {
            let first = self.oldest();
            if let Some(f) = first {
                self.packets.remove(&f);
                self.stats.dropped_for_latency += 1;
            }
        }
    }

    fn oldest(&self) -> Option<u32> {
        // BTreeMap order is numeric; order by wrap-aware distance instead.
        let r = self.reference()?;
        self.packets.keys().copied().min_by_key(|s| seq_diff(*s, r))
    }

    /// One playout decision (call every 20 ms).
    pub fn pop(&mut self) -> Playout {
        let target = self.target_frames();
        if !self.playing {
            if self.packets.len() >= target || (self.next.is_some() && self.depth() >= target) {
                self.playing = true;
                if self.next.is_none() || self.next.is_some_and(|n| !self.packets.contains_key(&n))
                {
                    self.next = self.oldest();
                }
            } else {
                return Playout::Silence;
            }
        }
        let Some(mut n) = self.next else {
            return Playout::Silence;
        };
        // Too deep: drop the oldest frames to bring latency back to target.
        if self.depth() > target + SLACK
            && let Some(newest) = self.newest()
        {
            let start = newest.wrapping_sub(target as u32 - 1);
            let before = self.packets.len();
            self.packets.retain(|s, _| seq_diff(*s, start) >= 0);
            self.stats.dropped_for_latency += (before - self.packets.len()) as u64;
            n = start;
            self.next = Some(n);
        }
        self.since_grow = self.since_grow.saturating_add(1);
        // Well below target while the next packet is here: the target has risen (the line got
        // jittery) but playout only ever shrinks the buffer. Conceal one frame without
        // consuming a packet to deepen it, a little at a time, instead of waiting to be caught
        // out by every late packet.
        if self.depth() + 2 <= target
            && self.since_grow >= GROW_EVERY
            && self.packets.contains_key(&n)
        {
            self.since_grow = 0;
            self.next = Some(n);
            self.stats.concealed += 1;
            return Playout::Conceal;
        }
        self.next = Some(n.wrapping_add(1));
        if let Some(p) = self.packets.remove(&n) {
            self.misses = 0;
            self.stats.played += 1;
            return Playout::Packet(p);
        }
        self.misses += 1;
        if let Some(p) = self.packets.get(&n.wrapping_add(1)) {
            self.stats.fec += 1;
            return Playout::Fec(p.clone());
        }
        if self.misses > MAX_CONCEAL && self.packets.is_empty() {
            // The stream paused (muted, or a long outage): rebuffer.
            self.playing = false;
            self.next = None;
            return Playout::Silence;
        }
        self.stats.concealed += 1;
        if self.misses == 1 && self.packets.is_empty() {
            // The buffer ran dry: nothing newer is held either, so this is a late packet,
            // not a lost one. Conceal this tick but wait for it instead of moving on, so
            // it still plays in order when it arrives rather than being discarded as late.
            // It also leaves one frame more cushion, which is what the jitter calls for.
            self.next = Some(n);
        }
        Playout::Conceal
    }

    pub fn stats(&self) -> JitterStats {
        JitterStats {
            jitter_ms: self.jitter_ms,
            target_ms: self.target_frames() as f64 * FRAME_MS,
            depth_ms: self.depth() as f64 * FRAME_MS,
            ..self.stats
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::time::Duration;

    fn pkt(s: u32) -> Vec<u8> {
        s.to_be_bytes().to_vec()
    }

    #[test]
    fn in_order_plays_everything_after_prebuffer() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        let mut out = Vec::new();
        for s in 0..100u32 {
            jb.push(s, pkt(s), t0 + Duration::from_millis(20 * s as u64));
            out.push(jb.pop());
        }
        let played: Vec<_> = out
            .iter()
            .filter_map(|p| match p {
                Playout::Packet(b) => Some(u32::from_be_bytes(b[..].try_into().unwrap())),
                _ => None,
            })
            .collect();
        assert_eq!(played.len(), 99);
        assert!(played.windows(2).all(|w| w[1] == w[0] + 1));
        assert_eq!(out.iter().filter(|p| **p == Playout::Silence).count(), 1);
    }

    #[test]
    fn reorder_loss_fec_and_late() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        for s in [1u32, 0, 3, 2] {
            jb.push(s, pkt(s), t0);
        }
        assert_eq!(jb.pop(), Playout::Packet(pkt(0)));
        assert_eq!(jb.pop(), Playout::Packet(pkt(1)));
        // 4 lost, 5 present → FEC from 5.
        jb.push(5, pkt(5), t0);
        assert_eq!(jb.pop(), Playout::Packet(pkt(2)));
        assert_eq!(jb.pop(), Playout::Packet(pkt(3)));
        assert_eq!(jb.pop(), Playout::Fec(pkt(5)));
        assert_eq!(jb.pop(), Playout::Packet(pkt(5)));
        // Late arrival of 4 is ignored.
        jb.push(4, pkt(4), t0);
        assert_eq!(jb.stats().late, 1);
        assert_eq!(jb.pop(), Playout::Conceal);
        // Duplicate.
        jb.push(7, pkt(7), t0);
        jb.push(7, pkt(7), t0);
        assert_eq!(jb.stats().duplicates, 1);
    }

    /// Plays `n` packets that arrive on time except every 12th, which is `late_ms` late,
    /// with the playout clock ticking every 20 ms. Returns the final stats.
    fn simulate_late_packets(n: u32, late_ms: u64) -> JitterStats {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        let mut arrivals: Vec<(u64, u32)> = (0..n)
            .map(|s| (20 * s as u64 + if s % 12 == 7 { late_ms } else { 0 }, s))
            .collect();
        arrivals.sort();
        let mut next = 0;
        for tick in 0..n as u64 {
            let now = tick * 20;
            while next < arrivals.len() && arrivals[next].0 <= now {
                jb.push(
                    arrivals[next].1,
                    pkt(arrivals[next].1),
                    t0 + Duration::from_millis(arrivals[next].0),
                );
                next += 1;
            }
            jb.pop();
        }
        jb.stats()
    }

    #[test]
    fn occasional_very_late_packets_no_longer_cause_glitches() {
        // 1 packet in 12 arrives 70 ms late; the mean jitter is small, the tail is not.
        let st = simulate_late_packets(1500, 70);
        let glitches = st.late + st.concealed + st.dropped_for_latency;
        assert!(glitches <= 20, "{st:?}");
        assert!(st.target_ms >= 80.0, "{st:?}");
    }

    #[test]
    fn clean_stream_keeps_the_minimum_depth() {
        let st = simulate_late_packets(500, 0);
        assert!(st.target_ms <= 40.0, "{st:?}");
        assert_eq!(st.late + st.concealed, 0, "{st:?}");
    }

    #[test]
    fn a_late_packet_after_a_dry_buffer_still_plays_in_order() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        for s in 0..3u32 {
            jb.push(s, pkt(s), t0);
        }
        for s in 0..3u32 {
            assert_eq!(jb.pop(), Playout::Packet(pkt(s)));
        }
        // Dry: conceal once, but keep waiting for packet 3.
        assert_eq!(jb.pop(), Playout::Conceal);
        jb.push(3, pkt(3), t0);
        assert_eq!(jb.pop(), Playout::Packet(pkt(3)));
        assert_eq!(jb.stats().late, 0);
        assert_eq!(jb.stats().concealed, 1);
    }

    #[test]
    fn a_packet_that_never_comes_is_skipped_after_one_wait() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        for s in 0..3u32 {
            jb.push(s, pkt(s), t0);
        }
        for _ in 0..3 {
            jb.pop();
        }
        assert_eq!(jb.pop(), Playout::Conceal); // waits for 3
        assert_eq!(jb.pop(), Playout::Conceal); // gives up, moves to 4
        jb.push(4, pkt(4), t0);
        assert_eq!(jb.pop(), Playout::Packet(pkt(4)));
    }

    #[test]
    fn pauses_then_rebuffers() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        for s in 0..5 {
            jb.push(s, pkt(s), t0);
        }
        for _ in 0..5 {
            assert!(matches!(jb.pop(), Playout::Packet(_)));
        }
        let mut silent = 0;
        for _ in 0..20 {
            if jb.pop() == Playout::Silence {
                silent += 1;
            }
        }
        assert!(silent >= 10, "stops concealing after a while");
        jb.push(100, pkt(100), t0);
        jb.push(101, pkt(101), t0);
        assert_eq!(jb.pop(), Playout::Packet(pkt(100)));
    }

    #[test]
    fn adapts_to_jitter_and_trims_latency() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        let mut rng = 1u64;
        for s in 0..300u32 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            let j = (rng >> 33) % 60;
            jb.push(s, pkt(s), t0 + Duration::from_millis(20 * s as u64 + j));
            jb.pop();
        }
        let st = jb.stats();
        assert!(st.jitter_ms > 5.0, "{st:?}");
        assert!(st.target_ms >= 60.0, "{st:?}");
        // A burst of 30 packets at once is trimmed back near target.
        for s in 300..330u32 {
            jb.push(s, pkt(s), t0 + Duration::from_millis(6000));
        }
        jb.pop();
        assert!(
            jb.stats().depth_ms <= jb.stats().target_ms + 80.0,
            "{:?}",
            jb.stats()
        );
        assert!(jb.stats().dropped_for_latency > 0);
    }

    #[test]
    fn wraparound() {
        let t0 = Instant::now();
        let mut jb = JitterBuffer::new();
        let start = u32::MAX - 3;
        let mut got = Vec::new();
        for i in 0..10u32 {
            jb.push(
                start.wrapping_add(i),
                pkt(i),
                t0 + Duration::from_millis(20 * i as u64),
            );
            if let Playout::Packet(p) = jb.pop() {
                got.push(u32::from_be_bytes(p[..].try_into().unwrap()));
            }
        }
        assert_eq!(got, (0..9).collect::<Vec<_>>());
    }

    proptest! {
        #[test]
        fn never_panics_and_bounded(ops in proptest::collection::vec((any::<u32>(), any::<bool>()), 0..500)) {
            let t0 = Instant::now();
            let mut jb = JitterBuffer::new();
            for (i, (s, pop)) in ops.into_iter().enumerate() {
                if pop {
                    let _ = jb.pop();
                } else {
                    jb.push(s, vec![1], t0 + Duration::from_millis(i as u64));
                }
                prop_assert!(jb.packets.len() <= MAX_HELD);
            }
        }
    }
}
