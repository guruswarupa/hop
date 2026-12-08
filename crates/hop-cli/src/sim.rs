//! `hop sim`: runs N real nodes in-process (real iroh endpoints on
//! localhost, no internet), drives a random workload and measures
//! convergence against a ground-truth model of who should hold what.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use clap::Args;
use hop_core::hop_net::iroh::address_lookup::MemoryLookup;
use hop_core::hop_proto::PublicKey;
use hop_core::{HopNode, NetConfig, NodeConfig, NodeOptions, StatsSnapshot};

#[derive(Args, Clone, Debug)]
pub struct SimArgs {
    /// Number of nodes.
    #[arg(long, default_value_t = 30)]
    pub nodes: usize,
    /// RNG seed (graph and workload are deterministic per seed).
    #[arg(long, default_value_t = 1)]
    pub seed: u64,
    /// Average follows per node.
    #[arg(long, default_value_t = 3)]
    pub follows: usize,
    /// Posts per node.
    #[arg(long, default_value_t = 3)]
    pub posts: usize,
    /// Likes per node (of followees' posts).
    #[arg(long, default_value_t = 2)]
    pub likes: usize,
    /// Fraction of nodes that send one DM (percent).
    #[arg(long, default_value_t = 30)]
    pub dm_percent: u64,
    /// Max outbound connections per node.
    #[arg(long, default_value_t = 8)]
    pub max_conns: usize,
    /// Per-phase convergence timeout in seconds.
    #[arg(long, default_value_t = 90)]
    pub timeout: u64,
    /// Skip the unfollow/block churn phase.
    #[arg(long)]
    pub no_churn: bool,
    /// Print a markdown report section.
    #[arg(long)]
    pub markdown: bool,
}

/// splitmix64: tiny deterministic PRNG.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn percent(&mut self, p: u64) -> bool {
        self.next() % 100 < p
    }
}

/// Ground truth.
#[derive(Default)]
struct Model {
    follows: Vec<BTreeSet<usize>>,
    blocks: Vec<BTreeSet<usize>>,
    /// recipient -> senders
    dm_from: Vec<BTreeSet<usize>>,
}

impl Model {
    fn expected(&self, i: usize) -> BTreeSet<usize> {
        let blocked = &self.blocks[i];
        let mut set = BTreeSet::from([i]);
        let hop1: BTreeSet<usize> = self.follows[i]
            .iter()
            .copied()
            .filter(|f| *f != i && !blocked.contains(f))
            .collect();
        set.extend(&hop1);
        for j in &hop1 {
            for k in &self.follows[*j] {
                if !blocked.contains(k) {
                    set.insert(*k);
                }
            }
        }
        for s in &self.dm_from[i] {
            if !blocked.contains(s) {
                set.insert(*s);
            }
        }
        set
    }
}

struct PhaseResult {
    name: &'static str,
    converged: bool,
    time: Duration,
    max_leak: usize,
    final_leak: usize,
    missing: usize,
    stats: StatsSnapshot,
}

struct Sim {
    nodes: Vec<Arc<HopNode>>,
    keys: Vec<PublicKey>,
    index: HashMap<PublicKey, usize>,
    model: Model,
    _dirs: Vec<std::path::PathBuf>,
}

fn sub(a: StatsSnapshot, b: StatsSnapshot) -> StatsSnapshot {
    StatsSnapshot {
        msgs_sent: a.msgs_sent - b.msgs_sent,
        msgs_recv: a.msgs_recv - b.msgs_recv,
        msgs_new: a.msgs_new - b.msgs_new,
        msgs_dup: a.msgs_dup - b.msgs_dup,
        msgs_rejected: a.msgs_rejected - b.msgs_rejected,
        msgs_unwanted: a.msgs_unwanted - b.msgs_unwanted,
        bytes_sent: a.bytes_sent - b.bytes_sent,
        bytes_recv: a.bytes_recv - b.bytes_recv,
        frames_sent: a.frames_sent - b.frames_sent,
        frames_recv: a.frames_recv - b.frames_recv,
        dials_ok: a.dials_ok - b.dials_ok,
        dials_failed: a.dials_failed - b.dials_failed,
        conns_accepted: a.conns_accepted - b.conns_accepted,
    }
}

impl Sim {
    fn total_stats(&self) -> StatsSnapshot {
        let mut t = StatsSnapshot::default();
        for n in &self.nodes {
            if let Some(s) = n.net_stats() {
                t.msgs_sent += s.msgs_sent;
                t.msgs_recv += s.msgs_recv;
                t.msgs_new += s.msgs_new;
                t.msgs_dup += s.msgs_dup;
                t.msgs_rejected += s.msgs_rejected;
                t.msgs_unwanted += s.msgs_unwanted;
                t.bytes_sent += s.bytes_sent;
                t.bytes_recv += s.bytes_recv;
                t.frames_sent += s.frames_sent;
                t.frames_recv += s.frames_recv;
                t.dials_ok += s.dials_ok;
                t.dials_failed += s.dials_failed;
                t.conns_accepted += s.conns_accepted;
            }
        }
        t
    }

    /// (leaked feeds, missing feeds/messages) across all nodes.
    fn check(&self) -> (usize, usize) {
        let heads: Vec<u64> = (0..self.nodes.len())
            .map(|i| self.nodes[i].head_seq(&self.keys[i]))
            .collect();
        let mut leak = 0;
        let mut missing = 0;
        for (i, n) in self.nodes.iter().enumerate() {
            let expected = self.model.expected(i);
            let held: BTreeSet<usize> = n
                .held_feeds()
                .unwrap_or_default()
                .iter()
                .filter_map(|k| self.index.get(k).copied())
                .collect();
            leak += held.difference(&expected).count();
            for e in &expected {
                if heads[*e] == 0 {
                    continue;
                }
                if n.head_seq(&self.keys[*e]) != heads[*e] {
                    missing += 1;
                }
            }
        }
        (leak, missing)
    }

    /// Describe up to `max` missing (node, feed) pairs, for HOP_SIM_DEBUG.
    fn describe_missing(&self, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let conns = n.connected_peers();
            for e in self.model.expected(i) {
                let want = self.nodes[e].head_seq(&self.keys[e]);
                let have = n.head_seq(&self.keys[e]);
                if want != 0 && have != want && out.len() < max {
                    let holders: Vec<usize> = conns
                        .iter()
                        .filter_map(|c| self.index.get(c).copied())
                        .filter(|c| self.model.expected(*c).contains(&e))
                        .collect();
                    out.push(format!(
                        "node {i} feed {e}: have {have}/{want}, follows={}, direct={}, conns={}, connected holders={holders:?}",
                        self.model.follows[i].contains(&e),
                        conns.contains(&self.keys[e]),
                        conns.len()
                    ));
                }
            }
        }
        out
    }

    /// Baseline taken before a phase's actions, so background sync that starts
    /// while the actions run is included in the phase's time and traffic.
    fn begin(&self) -> (Instant, StatsSnapshot) {
        (Instant::now(), self.total_stats())
    }

    fn converge(
        &self,
        name: &'static str,
        (start, before): (Instant, StatsSnapshot),
        timeout: Duration,
    ) -> PhaseResult {
        let mut max_leak = 0;
        let debug = std::env::var_os("HOP_SIM_DEBUG").is_some();
        let mut next_debug = Duration::from_secs(1);
        let (converged, leak, missing) = loop {
            let (leak, missing) = self.check();
            max_leak = max_leak.max(leak);
            if leak == 0 && missing == 0 {
                break (true, leak, missing);
            }
            if start.elapsed() > timeout {
                break (false, leak, missing);
            }
            if debug && start.elapsed() > next_debug {
                next_debug += Duration::from_secs(1);
                eprintln!(
                    "[{name}] {:.1}s leak={leak} missing={missing}",
                    start.elapsed().as_secs_f64()
                );
                for line in self.describe_missing(8) {
                    eprintln!("  {line}");
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let time = start.elapsed();
        // Let in-flight duplicates land so byte counts are complete.
        std::thread::sleep(Duration::from_millis(300));
        PhaseResult {
            name,
            converged,
            time,
            max_leak,
            final_leak: leak,
            missing,
            stats: sub(self.total_stats(), before),
        }
    }
}

pub fn run(args: &SimArgs) -> Result<()> {
    if args.nodes < 2 {
        bail!("need at least 2 nodes");
    }
    let mut rng = Rng(args.seed ^ 0xA5A5_5A5A_DEAD_BEEF);
    let lookup = MemoryLookup::new();
    let base = std::env::temp_dir().join(format!("hop-sim-{}-{}", args.seed, std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base)?;
    let mut cfg = NetConfig::local_test(lookup.clone());
    cfg.max_outbound = args.max_conns;

    eprintln!("starting {} nodes…", args.nodes);
    let t0 = Instant::now();
    let mut nodes = Vec::new();
    let mut dirs = Vec::new();
    for i in 0..args.nodes {
        let dir = base.join(format!("n{i}"));
        let node = HopNode::open_with(
            &dir.to_string_lossy(),
            NodeConfig::default(),
            NodeOptions {
                net: Some(cfg.clone()),
                ..NodeOptions::default()
            },
        )?;
        node.start()?;
        nodes.push(node);
        dirs.push(dir);
    }
    let keys: Vec<PublicKey> = nodes.iter().map(|n| n.public_key()).collect();
    let index = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let n = args.nodes;
    let mut sim = Sim {
        nodes,
        keys,
        index,
        model: Model {
            follows: vec![BTreeSet::new(); n],
            blocks: vec![BTreeSet::new(); n],
            dm_from: vec![BTreeSet::new(); n],
        },
        _dirs: dirs,
    };
    eprintln!("nodes up in {:?}", t0.elapsed());
    let timeout = Duration::from_secs(args.timeout);
    let mut results = Vec::new();

    // Phase 1: random follow graph + posts.
    let phase = sim.begin();
    let mut posts: Vec<Vec<String>> = vec![Vec::new(); n];
    for (i, mine) in posts.iter_mut().enumerate() {
        let k = 1 + rng.below(2 * args.follows.max(1) - 1);
        while sim.model.follows[i].len() < k.min(n - 1) {
            let j = rng.below(n);
            if j != i {
                sim.model.follows[i].insert(j);
            }
        }
        for j in sim.model.follows[i].clone() {
            sim.nodes[i].follow(sim.keys[j].to_feed_id())?;
        }
        for p in 0..args.posts {
            let v = sim.nodes[i].post(format!("post {p} from node {i}"), None, None)?;
            mine.push(v.id);
        }
    }
    let edges: usize = sim.model.follows.iter().map(|f| f.len()).sum();
    results.push(sim.converge("follows + posts", phase, timeout));
    eprintln!(
        "phase 1: {:?}",
        results.last().map(|r| (r.converged, r.time))
    );

    // Phase 2: likes and replies on followees' posts, DMs within 2 hops.
    let phase = sim.begin();
    let mut dms = Vec::new();
    for i in 0..n {
        let followees: Vec<usize> = sim.model.follows[i].iter().copied().collect();
        for _ in 0..args.likes {
            let j = followees[rng.below(followees.len())];
            if posts[j].is_empty() {
                continue;
            }
            let id = posts[j][rng.below(posts[j].len())].clone();
            sim.nodes[i].like(id.clone())?;
            if rng.percent(30) {
                sim.nodes[i].post(format!("reply from {i}"), Some(id), None)?;
            }
        }
        if rng.percent(args.dm_percent) {
            let reach: Vec<usize> = sim
                .model
                .expected(i)
                .into_iter()
                .filter(|x| *x != i)
                .collect();
            if !reach.is_empty() {
                let r = reach[rng.below(reach.len())];
                let text = format!("secret {i}->{r}");
                sim.nodes[i].send_message(sim.keys[r].to_feed_id(), text.clone())?;
                sim.model.dm_from[r].insert(i);
                dms.push((i, r, text));
            }
        }
    }
    results.push(sim.converge("likes + replies + DMs", phase, timeout));
    eprintln!(
        "phase 2: {:?}",
        results.last().map(|r| (r.converged, r.time))
    );
    let delivered = dms
        .iter()
        .filter(|(s, r, text)| {
            sim.nodes[*r]
                .messages(sim.keys[*s].to_feed_id(), 100)
                .map(|m| m.iter().any(|x| &x.text == text && !x.from_me))
                .unwrap_or(false)
        })
        .count();
    // Nobody but sender and recipient can read a DM.
    let mut dm_leaks = 0;
    for (s, r, text) in &dms {
        for (k, node) in sim.nodes.iter().enumerate() {
            if k == *s || k == *r {
                continue;
            }
            // Texts are unique per DM, so seeing this one anywhere else is a leak
            // (k may legitimately have its own conversation with s).
            if node
                .messages(sim.keys[*s].to_feed_id(), 100)
                .map(|m| m.iter().any(|x| &x.text == text))
                .unwrap_or(false)
            {
                dm_leaks += 1;
            }
        }
    }

    // Phase 3: churn — some unfollows and blocks.
    if !args.no_churn {
        let phase = sim.begin();
        for i in 0..n {
            if rng.percent(20) && !sim.model.follows[i].is_empty() {
                let f: Vec<usize> = sim.model.follows[i].iter().copied().collect();
                let j = f[rng.below(f.len())];
                sim.nodes[i].unfollow(sim.keys[j].to_feed_id())?;
                sim.model.follows[i].remove(&j);
            }
            if rng.percent(10) {
                let reach: Vec<usize> = sim
                    .model
                    .expected(i)
                    .into_iter()
                    .filter(|x| *x != i)
                    .collect();
                if !reach.is_empty() {
                    let j = reach[rng.below(reach.len())];
                    sim.nodes[i].block(sim.keys[j].to_feed_id())?;
                    sim.model.follows[i].remove(&j);
                    sim.model.blocks[i].insert(j);
                }
            }
        }
        results.push(sim.converge("unfollow + block churn", phase, timeout));
        eprintln!(
            "phase 3: {:?}",
            results.last().map(|r| (r.converged, r.time))
        );
    }

    let sizes: Vec<usize> = (0..n).map(|i| sim.model.expected(i).len()).collect();
    let avg_set = sizes.iter().sum::<usize>() as f64 / n as f64;
    let total_msgs: u64 = (0..n).map(|i| sim.nodes[i].head_seq(&sim.keys[i])).sum();
    let all_ok = results.iter().all(|r| r.converged && r.final_leak == 0)
        && delivered == dms.len()
        && dm_leaks == 0;

    if args.markdown {
        println!(
            "### seed {} — {} nodes, {} follow edges, {} messages authored\n",
            args.seed, n, edges, total_msgs
        );
        println!(
            "Replication set per node: avg {:.1}, min {}, max {} (of {} nodes). DMs delivered {}/{}, readable by third parties: {}.\n",
            avg_set,
            sizes.iter().min().copied().unwrap_or(0),
            sizes.iter().max().copied().unwrap_or(0),
            n,
            delivered,
            dms.len(),
            dm_leaks
        );
        println!(
            "| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |"
        );
        println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
        for r in &results {
            println!(
                "| {} | {} | {:.2}s | {} / {} | {} | {} | {} | {} | {} | {} | {:.1} | {}/{} |",
                r.name,
                if r.converged { "yes" } else { "NO" },
                r.time.as_secs_f64(),
                r.max_leak,
                r.final_leak,
                r.missing,
                r.stats.msgs_sent,
                r.stats.msgs_new,
                r.stats.msgs_dup,
                r.stats.msgs_rejected,
                r.stats.msgs_unwanted,
                r.stats.bytes_sent as f64 / 1024.0,
                r.stats.dials_ok,
                r.stats.dials_failed
            );
        }
        println!();
    } else {
        println!(
            "nodes={n} edges={edges} avg_set={avg_set:.1} dms={}/{} dm_leaks={dm_leaks}",
            delivered,
            dms.len()
        );
        for r in &results {
            println!(
                "{:<24} converged={} time={:.2}s leak(max/final)={}/{} missing={} sent={} new={} dup={} bytes={}",
                r.name,
                r.converged,
                r.time.as_secs_f64(),
                r.max_leak,
                r.final_leak,
                r.missing,
                r.stats.msgs_sent,
                r.stats.msgs_new,
                r.stats.msgs_dup,
                r.stats.bytes_sent
            );
        }
        println!("{}", if all_ok { "PASS" } else { "FAIL" });
    }

    // Stop in parallel: each node's endpoint close waits briefly for its peers.
    std::thread::scope(|sc| {
        for node in &sim.nodes {
            sc.spawn(move || node.stop());
        }
    });
    drop(sim);
    let _ = std::fs::remove_dir_all(&base);
    if !all_ok {
        bail!("simulation did not converge cleanly");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Wrap {
        #[command(flatten)]
        sim: SimArgs,
    }

    #[test]
    fn small_simulation_converges_without_leaks() {
        let w = Wrap::parse_from(["sim", "--nodes", "12", "--seed", "3", "--timeout", "60"]);
        run(&w.sim).expect("simulation converges with zero leakage");
    }
}
