# Hop evaluations

All numbers below come from `hop sim`, an in-process network of real `HopNode`s
(real iroh QUIC endpoints on 127.0.0.1, real SQLite stores, the production sync
protocol), with relays and DNS discovery disabled and a shared in-memory address
book. Measured on an Apple M5 Pro (15 cores), release build, 2026-12-08.

Reproduce:

```sh
cargo build --release -p hop-cli
./target/release/hop sim --nodes 30 --seed 1 --markdown           # seeds 1-5
./target/release/hop sim --nodes 100 --seed 1 --follows 4 --markdown
./target/release/hop sim --nodes 30 --seed 7 --max-conns 3 --markdown
HOP_SIM_DEBUG=1 ./target/release/hop sim ...   # print what is missing while converging
```

## What a run does

1. Starts N nodes (no follows yet, so nobody dials anyone).
2. **follows + posts**: every node follows ~`--follows` random others (3 by default)
   and publishes `--posts` posts (3 by default) — some quoting.
3. **likes + replies + DMs**: every node likes and replies to followees' posts;
   ~30 % of nodes DM a random feed within their 2-hop reach.
4. **unfollow + block churn**: 20 % of nodes unfollow someone, 10 % block someone
   in reach.

After each phase the harness polls every node (10 ms period) and compares with a
ground-truth model computed independently from the follow/block actions:

- **converged** = every node holds exactly the latest head of every feed in its
  expected replication set (me ∪ hop 1 ∪ hop 2 − blocked), and nothing else.
- **leaked feeds** = feeds a node holds that are *outside* its expected set.
  "max seen" is the worst value seen while converging (transient: after an
  unfollow, a feed stays until the node learns it left the set and prunes it);
  "final" must be 0.
- **DMs delivered** = recipient can decrypt and read the DM; **readable by third
  parties** = any other node can read that DM text (must be 0).
- Time is measured from the start of the phase's actions until convergence.
- Traffic counters come from the nodes' own network stats: messages sent, newly
  stored, duplicates (already held), rejected (e.g. gaps), unwanted (outside the
  receiver's set, dropped unindexed), bytes sent, dials.

A run fails (non-zero exit) on non-convergence within the timeout, any final
leak, any undelivered DM, or any DM readable by a third party.

## Summary

| network | seeds | result | phase 1 (cold start) | phase 2 | phase 3 | final leaks | DMs delivered / leaked |
|---|---|---|---|---|---|---|---|
| 30 nodes, 3 follows, 8 conns | 1–5 | 5/5 pass | 0.17–0.24 s | 0.10–0.16 s | 0.02–0.05 s | 0 | 47/47 / 0 |
| 100 nodes, 4 follows, 8 conns | 1–3 | 3/3 pass | 1.2–3.3 s | 0.39–0.51 s | 0.10–0.14 s | 0 | 89/89 / 0 |
| 30 nodes, 3 follows, **3 conns** | 7 | pass | 0.14 s | 7.2 s | 5.1 s | 0 | 10/10 / 0 |

Live propagation (from the integration tests, two and three nodes on localhost):
a post reaches a direct follower in ~58 ms and a 2-hop reader in ~60 ms.

Observations:

- **Zero leakage** in every run: nodes never stored or were sent a feed outside
  their replication set ("unwanted" counts are messages that were in flight when
  the receiver's set shrank during churn; they were dropped, not stored).
- **Redundancy**: messages sent ≈ 2.5–7× messages newly stored. Each node is
  connected to up to 8 peers that replicate overlapping feeds, and all of them
  answer a Hello or push a new message at the same moment, so the extra copies
  arrive as duplicates. Bytes stay small (≈ 1–2.5 MiB per phase for 30 nodes,
  ≈ 4–11 MiB for 100) because messages are tiny, but see "Known limitations".
- **Connection limits** dominate latency when they bind: with 3 outbound
  connections a node often has no connected peer holding a feed it needs and
  waits for rotation (here every 5 s; 120 s in production), so phases 2–3 take
  5–7 s instead of 0.1–0.5 s.
- Before coverage-aware dialing and debounced re-Hellos (see `PROTOCOL.md`) the same
  100-node runs took 5 s / 25 s / 10 s per phase; prioritising feeds no
  connected peer replicates, and dialing one's own followers when nobody
  replicates one's feed, cut that to the numbers above.

## Known limitations

- Duplicate suppression is naive (no per-feed "who sends me this" choice as in
  SSB's epidemic broadcast trees). An EBT-style request/notify split per feed
  would bring sent/new close to 1.
- The simulation runs on one machine: no packet loss, NAT, relays or mobile
  sleep. Real-world latency is bounded below by QUIC handshakes over relays
  (typically 100–500 ms) and above by rotation and catch-up intervals.

## Full results

### seed 1 — 30 nodes, 98 follow edges, 287 messages authored

Replication set per node: avg 11.2, min 3, max 19 (of 30 nodes). DMs delivered 13/13, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.24s | 0 / 0 | 0 | 12363 | 2150 | 10207 | 0 | 0 | 2471.7 | 212/0 |
| likes + replies + DMs | yes | 0.16s | 0 / 0 | 0 | 7207 | 1014 | 6193 | 0 | 0 | 1509.0 | 0/0 |
| unfollow + block churn | yes | 0.04s | 0 / 0 | 0 | 855 | 122 | 704 | 0 | 29 | 280.8 | 0/0 |

### seed 2 — 30 nodes, 94 follow edges, 267 messages authored

Replication set per node: avg 11.7, min 4, max 18 (of 30 nodes). DMs delivered 9/9, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.22s | 0 / 0 | 0 | 10278 | 2109 | 8106 | 0 | 0 | 2106.5 | 221/0 |
| likes + replies + DMs | yes | 0.14s | 0 / 0 | 0 | 6622 | 970 | 5652 | 0 | 0 | 1351.1 | 2/0 |
| unfollow + block churn | yes | 0.02s | 0 / 0 | 0 | 463 | 49 | 403 | 0 | 11 | 163.9 | 0/0 |

### seed 3 — 30 nodes, 91 follow edges, 273 messages authored

Replication set per node: avg 9.5, min 1, max 17 (of 30 nodes). DMs delivered 7/7, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.18s | 0 / 0 | 0 | 7361 | 1744 | 5617 | 0 | 0 | 1549.0 | 209/0 |
| likes + replies + DMs | yes | 0.12s | 0 / 0 | 0 | 5511 | 878 | 4633 | 0 | 0 | 1144.0 | 0/0 |
| unfollow + block churn | yes | 0.04s | 0 / 0 | 0 | 618 | 94 | 498 | 1 | 25 | 222.6 | 0/0 |

### seed 4 — 30 nodes, 85 follow edges, 266 messages authored

Replication set per node: avg 8.7, min 1, max 19 (of 30 nodes). DMs delivered 9/9, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.18s | 0 / 0 | 0 | 5619 | 1512 | 4103 | 0 | 0 | 1222.5 | 192/0 |
| likes + replies + DMs | yes | 0.10s | 0 / 0 | 0 | 3644 | 764 | 2880 | 0 | 0 | 805.6 | 1/0 |
| unfollow + block churn | yes | 0.03s | 0 / 0 | 0 | 467 | 82 | 365 | 0 | 20 | 170.7 | 0/0 |

### seed 5 — 30 nodes, 81 follow edges, 274 messages authored

Replication set per node: avg 8.5, min 1, max 17 (of 30 nodes). DMs delivered 9/9, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.17s | 0 / 0 | 0 | 6806 | 1525 | 5233 | 0 | 0 | 1381.6 | 196/0 |
| likes + replies + DMs | yes | 0.13s | 0 / 0 | 0 | 5039 | 878 | 4161 | 0 | 0 | 1053.1 | 0/0 |
| unfollow + block churn | yes | 0.05s | 0 / 0 | 0 | 683 | 117 | 562 | 0 | 4 | 205.7 | 0/0 |

### seed 1 — 100 nodes, 398 follow edges, 1015 messages authored

Replication set per node: avg 16.7, min 1, max 35 (of 100 nodes). DMs delivered 30/30, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 1.20s | 0 / 0 | 0 | 37750 | 11642 | 26077 | 0 | 0 | 9285.8 | 757/0 |
| likes + replies + DMs | yes | 0.50s | 0 / 0 | 0 | 18673 | 5140 | 13531 | 0 | 0 | 4060.5 | 14/0 |
| unfollow + block churn | yes | 0.12s | 0 / 0 | 0 | 2187 | 574 | 1596 | 0 | 17 | 1225.2 | 0/0 |

### seed 2 — 100 nodes, 344 follow edges, 955 messages authored

Replication set per node: avg 13.4, min 1, max 33 (of 100 nodes). DMs delivered 33/33, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 1.90s | 0 / 0 | 0 | 24414 | 8660 | 15733 | 0 | 0 | 6288.2 | 708/0 |
| likes + replies + DMs | yes | 0.39s | 0 / 0 | 0 | 13796 | 4013 | 9781 | 0 | 0 | 3106.9 | 11/0 |
| unfollow + block churn | yes | 0.10s | 0 / 0 | 0 | 1604 | 432 | 1165 | 0 | 7 | 929.5 | 0/0 |

### seed 3 — 100 nodes, 392 follow edges, 996 messages authored

Replication set per node: avg 17.6, min 1, max 37 (of 100 nodes). DMs delivered 26/26, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 3.25s | 0 / 0 | 0 | 43703 | 12723 | 30929 | 0 | 0 | 10972.4 | 768/0 |
| likes + replies + DMs | yes | 0.51s | 0 / 0 | 0 | 19937 | 5103 | 14832 | 0 | 0 | 4230.5 | 14/0 |
| unfollow + block churn | yes | 0.14s | 0 / 0 | 0 | 2604 | 615 | 1959 | 2 | 27 | 1262.4 | 25/0 |

### seed 7 — 30 nodes, 91 follow edges, 283 messages authored

Replication set per node: avg 8.6, min 1, max 15 (of 30 nodes). DMs delivered 10/10, readable by third parties: 0.

| phase | converged | time | leaked feeds (max seen / final) | missing at end | msgs sent | new | dup | rejected | unwanted | KiB sent | dials ok/failed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| follows + posts | yes | 0.14s | 0 / 0 | 0 | 4201 | 1638 | 2563 | 0 | 0 | 859.9 | 102/0 |
| likes + replies + DMs | yes | 7.19s | 0 / 0 | 0 | 2800 | 909 | 1891 | 0 | 0 | 619.0 | 33/0 |
| unfollow + block churn | yes | 5.07s | 2 / 0 | 0 | 301 | 122 | 179 | 0 | 0 | 124.4 | 32/0 |

