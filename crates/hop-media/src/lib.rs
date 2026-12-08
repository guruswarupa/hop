//! Call media: Opus encode/decode, an adaptive jitter buffer with FEC and
//! packet-loss concealment, and sender rate control.

pub mod jitter;
pub mod opus;
pub mod rate;

pub use jitter::{JitterBuffer, JitterStats, Playout};
pub use opus::{Decoder, Encoder, FRAME, SAMPLE_RATE};
pub use rate::RateController;
