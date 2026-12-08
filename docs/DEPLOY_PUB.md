# Deploying a Hop pub

**To run a pub, see [RUN_A_PUB.md](RUN_A_PUB.md)**: one-line installers for
Mac, Linux, Raspberry Pi and Windows, Docker, cloud VMs, private pubs and
moving the default pub's identity. This page has the internals.

## How a pub works

A pub is an ordinary Hop node with `is_pub = true` in its profile. It follows
everyone who joins it, and clients ignore a pub's follow edges when computing
hops (see `ARCHITECTURE.md`, "Pubs"), so joining a pub does not make members
two hops from each other. A pub cannot read DMs (they are end-to-end
encrypted) and cannot forge posts (every message is signed by its author).
It replicates its members (hop 1) and their follows (hop 2) like any client,
capped at 20 000 feeds, and never re-shares feeds that left its set.

By default a pub joins the pubs in `pubs.json` (cached in its data dir and
refreshed daily), which list it in their pub directory so phones find it, and
it accepts anyone who joins by its node id. `--no-default-pubs` and
`--invite-only` turn those off.

## Running the binary by hand

```sh
cargo build --release -p hop-pub
./target/release/hop-pub --data-dir ./hop-pub-data --name "My pub"
```

On start it prints its node id and a stable **multi-use invite**
(`hop1....`). All flags have environment equivalents; see `hop-pub --help`
or the table in RUN_A_PUB.md. Logging uses `RUST_LOG` (default
`info,iroh=warn,noq=warn`; set `NO_COLOR=1` when writing to a file).
SIGINT/SIGTERM (Ctrl-C on Windows) shut down gracefully.

The status line every `--status-every` seconds reports connected peers,
members, held feeds, messages and the relay. A `FORK` error means another
machine runs the same identity: stop one of them.

## Packaging

| File | Purpose |
|---|---|
| `scripts/build-pub-all.sh VERSION OUTDIR` | builds Linux (x86_64, arm64, armv7; static musl), macOS (arm64, x86_64) and Windows (x86_64) archives + `SHA256SUMS` |
| `scripts/make-sums.sh DIR` | regenerates `SHA256SUMS` over a release folder |
| `scripts/install-pub.sh` | Linux (systemd) / macOS (launchd) installer and updater |
| `scripts/install-pub.ps1` | Windows installer (scheduled task, firewall rule) |
| `deploy/hop-pub.service` | systemd unit, for manual setups |
| `deploy/social.hop.pub.plist` | launchd job, for manual setups |
| `crates/hop-pub/Dockerfile`, `docker-compose.yml` | container image (multi-arch) |

Both installers honour `HOP_RELEASE_BASE` (default
`https://api.github.com/repos/nareshkarthigeyan/hop`) and read
`$HOP_RELEASE_BASE/releases/latest` (or `/releases/tags/vX.Y.Z` with
`HOP_VERSION`), so they can be tested against a local server that serves a
fake release JSON whose `browser_download_url`s point at local files.
