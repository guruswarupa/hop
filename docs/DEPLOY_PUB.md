# Running a Hop pub

A pub is an always-on Hop node that stores and forwards the feeds of its
members, so posts reach people even when the author's phone is offline. It is
an ordinary node with `is_pub = true` in its profile: it follows everyone who
accepts its invite, and clients ignore a pub's follow edges when computing
hops (see `ARCHITECTURE.md`, "Pubs"), so joining a pub does not make members
two hops from each other. A pub cannot read DMs (they are end-to-end
encrypted) and cannot forge posts (every message is signed by its author).

## Requirements

- Any Linux/macOS host; ~50 MB RAM idle, disk grows with member feeds
  (text only, a few KB per post).
- One UDP port reachable from the internet (default 7777) for direct QUIC
  connections. Without it the pub still works through the n0 relays, just
  with extra latency.

## Binary

```sh
cargo build --release -p hop-pub
./target/release/hop-pub --data-dir /var/lib/hop-pub --listen 0.0.0.0:7777 --name "My pub"
```

On start it prints its node id and a **multi-use invite** (`hop1....`).
The invite is stable across restarts (same identity, same nonce) — share it
with people who should join. Anyone who accepts it adds the pub as a pub and
is automatically followed (replicated) by it.

| Flag | Env | Default | Meaning |
|---|---|---|---|
| `--data-dir` | `HOP_PUB_DIR` | `./hop-pub-data` | identity key + SQLite database |
| `--listen` | `HOP_PUB_LISTEN` | `0.0.0.0:7777` | UDP bind address |
| `--name` | `HOP_PUB_NAME` | `Hop pub` | profile display name |
| `--relay` | `HOP_PUB_RELAY` | `default` | `default` (n0 relays), `none`, or a relay URL |
| `--no-dns` | | off | disable n0 DNS/pkarr discovery |
| `--no-mdns` | | off | disable local-network discovery |
| `--max-inbound` | `HOP_PUB_MAX_INBOUND` | `512` | simultaneous inbound connections |
| `--status-every` | | `60` | seconds between status log lines |

Logging uses `RUST_LOG` (default `info,iroh=warn,noq=warn`). SIGINT/SIGTERM
shut down gracefully (connections closed, database checkpointed).

**Back up `identity.key`** in the data dir: it is the pub's identity. Losing
it means members must accept a new invite.

## Docker

```sh
docker build -f crates/hop-pub/Dockerfile -t hop-pub .
docker run -d --name hop-pub --restart unless-stopped \
  -p 7777:7777/udp -v hop-pub:/data -e HOP_PUB_NAME="My pub" hop-pub
docker logs hop-pub | grep hop1.     # the invite
```

## systemd

```ini
[Unit]
Description=Hop pub
After=network-online.target
Wants=network-online.target

[Service]
User=hop
ExecStart=/usr/local/bin/hop-pub --data-dir /var/lib/hop-pub --name "My pub"
Restart=on-failure
StateDirectory=hop-pub

[Install]
WantedBy=multi-user.target
```

## Firewall / cloud

Allow inbound UDP on the listen port (e.g. `ufw allow 7777/udp`, or a
security-group rule). No TCP ports are needed.

## Operating notes

- The status line reports connected peers, members (feeds it follows),
  held feeds, messages, and its relay.
- The pub replicates its members (hop 1) and their follows (hop 2) like any
  client, capped at 20 000 feeds.
- To remove a member, there is no admin CLI yet; block them from a client
  identity or stop the pub. A pub never re-shares feeds that left its set.
