//! `HopNode`: the facade the Android app (via uniffi) and the CLI/pub use.
//!
//! The node owns its tokio runtime; every exported method is blocking from
//! the caller's point of view (call it from `Dispatchers.IO` on Android).

#[cfg(target_os = "android")]
mod android;
mod calls;
mod logging;
mod node;
mod types;
mod v02;
mod views;

pub use node::{HopNode, NodeOptions, has_identity};
pub use types::*;

pub use hop_net::{self, NetConfig, RelayChoice, StatsSnapshot};
pub use hop_proto;
pub use hop_store;

uniffi::setup_scaffolding!("hop");
