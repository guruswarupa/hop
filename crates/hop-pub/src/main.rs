//! `hop-pub`: an always-on Hop peer. It stores and serves the feeds of its
//! members and their follows (a store-and-forward cache), auto-follows
//! anyone who accepts its multi-use invite, and prints that invite on start.
//!
//! A pub marks itself with `Profile { is_pub: true }`; clients ignore a pub's
//! follow edges when computing hops, so joining a pub never makes its
//! members two hops apart.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use hop_core::{HopNode, NetConfig, NodeConfig, NodeOptions, RelayChoice};
use tracing::info;

#[derive(Parser, Debug)]
#[command(
    name = "hop-pub",
    version,
    about = "Always-on Hop peer (store-and-forward cache)"
)]
struct Args {
    /// Where the pub keeps its identity and database.
    #[arg(long, env = "HOP_PUB_DIR", default_value = "./hop-pub-data")]
    data_dir: PathBuf,
    /// UDP address to listen on (QUIC). Open this port for direct connections.
    #[arg(long, env = "HOP_PUB_LISTEN", default_value = "0.0.0.0:7777")]
    listen: SocketAddr,
    /// Display name of the pub.
    #[arg(long, env = "HOP_PUB_NAME", default_value = "Hop pub")]
    name: String,
    /// Relays: "default" (n0 public relays), "none", or a relay URL.
    #[arg(long, env = "HOP_PUB_RELAY", default_value = "default")]
    relay: String,
    /// Disable n0 DNS/pkarr discovery (LAN/testing).
    #[arg(long)]
    no_dns: bool,
    /// Disable local-network discovery.
    #[arg(long)]
    no_mdns: bool,
    /// Maximum simultaneous inbound connections.
    #[arg(long, env = "HOP_PUB_MAX_INBOUND", default_value_t = 512)]
    max_inbound: usize,
    /// Seconds between status log lines.
    #[arg(long, default_value_t = 60)]
    status_every: u64,
    /// Bytes of members' images to keep (older ones are evicted first), in MB.
    #[arg(long, env = "HOP_PUB_IMAGE_CACHE_MB", default_value_t = 2048)]
    image_cache_mb: u64,
}

fn main() -> Result<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info,iroh=warn,noq=warn".into()),
        )
        .init();

    let relay = match args.relay.as_str() {
        "default" => RelayChoice::Default,
        "none" | "disabled" => RelayChoice::Disabled,
        url => RelayChoice::Custom(vec![url.to_string()]),
    };
    let net = NetConfig {
        relay,
        n0_discovery: !args.no_dns,
        mdns: !args.no_mdns,
        bind_addr: Some(args.listen),
        max_inbound: args.max_inbound,
        max_outbound: 8,
        ..NetConfig::default()
    };
    std::fs::create_dir_all(&args.data_dir).context("creating data dir")?;
    let node = HopNode::open_with(
        &args.data_dir.to_string_lossy(),
        NodeConfig {
            pubs: vec![],
            relay_mode: true,
        },
        NodeOptions {
            net: Some(net),
            is_pub: true,
            pub_name: Some(args.name.clone()),
            image_cache_limit: Some(args.image_cache_mb.saturating_mul(1_000_000)),
        },
    )?;
    node.start()?;
    info!(feed = %node.feed_id(), listen = %args.listen, "hop-pub started");

    // Give the endpoint a moment to learn its relay and addresses so the
    // invite is as useful as possible.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if node.status()?.relay_url.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let invite = node.pub_invite()?;
    println!(
        "\nHop pub invite (multi-use; share it or put it in clients' pub list):\n\n{invite}\n"
    );
    info!("invite: {invite}");

    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    ctrlc::set_handler(move || s2.store(true, Ordering::SeqCst)).context("signal handler")?;

    let mut last = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(250));
        if last.elapsed() >= Duration::from_secs(args.status_every) {
            last = Instant::now();
            let s = node.status()?;
            let members = node.hops().map(|h| h.at(1).len()).unwrap_or(0);
            info!(
                peers = s.peers,
                members,
                feeds = s.feeds,
                messages = s.messages,
                relay = s.relay_url.as_deref().unwrap_or("-"),
                "status"
            );
        }
    }
    info!("shutting down");
    node.stop();
    info!("bye");
    Ok(())
}
