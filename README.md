<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/readme-hero-dark.png">
  <img alt="hop" src="brand/readme-hero-light.png">
</picture>

# Hop

A social network with no servers. You write short posts, reply, like, repost and
message friends, as you would on any microblog. There is no company in the
middle: your account is a key on your phone, your posts are signed by it, and
they travel phone to phone through the people who follow you.

You see the people you follow, and the people they follow. That is the whole
network: two hops.

## Install

1. Download `hop-<version>.apk` from the [latest release](../../releases/latest)
   onto an Android phone (Android 8 or newer).
2. Open it and allow installing from your browser or files app when Android asks.
3. Tap **Create identity**. Hop generates your key, a name and a picture.
4. Open **Invite**, and send the code (or show the QR) to a friend who has
   installed Hop. When they accept it, you follow each other.

Write down your 24 recovery words from **Settings → Backup**. They are the only
way to move your account to another phone.

## How it works

- **Identity.** Each account is an ed25519 key pair generated on the phone. The
  name, handle (`@quietfern.k3x9`) and geometric picture are derived from the
  public key, so they look the same on every phone. You can set a display name
  and bio.
- **Feeds.** Everything you do (post, like, follow, message) is appended to your
  own log. Each entry is signed and contains the hash of the previous one, so a
  feed cannot be forged, reordered or edited by anyone who carries it.
- **Two hops.** Your phone stores the feeds of everyone within two hops of you
  and nobody else. When it meets a peer, they exchange whatever the other is
  missing for the feeds they both care about.
- **Transport.** Phones connect directly over QUIC via [iroh](https://iroh.computer),
  with NAT hole-punching and public relays as a fallback. A node's network
  address is its public key, so there is nothing to register.
- **Private messages.** Encrypted end to end (X25519, ChaCha20-Poly1305). The
  recipient is not visible on the feed; readers trial-decrypt.
- **Background sync.** A foreground service keeps your phone a full relay while
  it is charging on Wi-Fi, syncs lightly the rest of the time, or stays on if you
  choose.
- **Pubs.** Optional always-on nodes that hold and forward feeds so posts arrive
  while their author's phone is off. A pub cannot read messages or forge posts,
  and it does not connect its members to each other's networks.

Details: [Architecture](docs/ARCHITECTURE.md) · [Protocol](docs/PROTOCOL.md) ·
[Evaluations](docs/EVALS.md) · [End-to-end tests](docs/E2E.md) · [Brand](brand/BRAND.md)

## Run a pub

```sh
cargo build --release -p hop-pub
./target/release/hop-pub --data-dir ./pub-data --name "Our pub"
```

It prints an invite code; paste it in **Settings → Pubs** on each phone.
Docker and systemd instructions are in [docs/DEPLOY_PUB.md](docs/DEPLOY_PUB.md).

## Build from source

Requirements: Rust (via rustup) with the `aarch64-linux-android` and
`x86_64-linux-android` targets, `cargo-ndk`, JDK 17, and the Android SDK with
NDK 27.

```sh
scripts/build-release.sh          # Rust core → Kotlin bindings → APK
cargo test --workspace            # core tests
cargo run -p hop-cli -- sim       # multi-node simulation
```

## Repository

| Path | Contents |
|---|---|
| `crates/hop-proto` | message format, signing, names, DM envelopes, invites |
| `crates/hop-store` | SQLite storage, validation, hop graph, views |
| `crates/hop-net` | iroh endpoint and the `hop/sync/1` protocol |
| `crates/hop-core` | `HopNode`, the API exported to Kotlin with uniffi |
| `crates/hop-cli` | `hop` command line client and simulator |
| `crates/hop-pub` | the pub server |
| `android/` | the app, Kotlin and Jetpack Compose |
| `brand/` | logo, icon, colour and type tokens |

## Limits

Hop is early software. Counts of likes and replies reflect the feeds your phone
holds. Deleting a post hides it everywhere, but the signed entry stays in your
feed. One identity lives on one phone at a time.

## License

MIT
