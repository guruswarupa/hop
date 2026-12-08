# Hop — architecture & API contract

Hop is a Twitter-style social network with no central server. Every account is an
ed25519 key pair. Every account writes one signed, hash-chained, append-only log
("feed"). Phones replicate the feeds of everyone within **2 hops** of the follow
graph and sync directly with each other over iroh (QUIC, NAT hole-punching,
public relay fallback). A `hop-pub` server binary is an always-on peer anyone
can run; it is optional, never required.

This document is the contract between the Rust core and the Android app. Names
here are binding; change them only by editing this file in the same commit.

## Repository layout

```
Cargo.toml                 workspace
crates/hop-proto           message types, canonical encoding, signing, hashing, names
crates/hop-store           SQLite store + indexes (rusqlite, bundled)
crates/hop-net             iroh endpoint, sync protocol, peer management
crates/hop-core            facade `HopNode` + uniffi exports (cdylib + lib)
crates/hop-cli             `hop` CLI for local multi-node testing
crates/hop-pub             always-on server peer (`hop-pub`), Dockerfile
android/                   Kotlin + Jetpack Compose app (package `social.hop`)
brand/                     logo, icon, colour & type tokens, README art
docs/                      this file, protocol notes, deploy guide
scripts/                   build-android.sh, e2e scripts
```

## Identity

- One ed25519 key per installation. The **same key is the iroh node key**, so a
  feed id is also a dialable network address (`NodeId`).
- Feed id string form: `@` + base32 (lowercase, no padding) of the 32-byte public key.
- Backup: 24-word BIP39 mnemonic of the 32-byte secret seed.
- Procedural identity (deterministic from the public key, computed in hop-proto):
  - `generated_name`: "Adjective Noun" from curated word lists (≥256 each), e.g. "Quiet Fern".
  - `handle`: lowercase adjective+noun + "." + first 4 base32 chars of the key, e.g. `quietfern.k3x9`.
  - The user may set a display name and bio via a `profile` message; the handle never changes.
- Procedural avatar: rendered by the client from `avatar_seed` = blake3("hop-avatar" ‖ pubkey).
  The Android `Avatar` composable is the single reference implementation.

## Messages

```
Message {
  author:  PublicKey (32 bytes)
  seq:     u64            // starts at 1
  prev:    Option<Hash>   // blake3 hash of previous message, None iff seq == 1
  ts:      i64            // unix millis, author's clock
  content: Content
  sig:     Signature      // ed25519 over canonical encoding of all fields above
}
id = blake3(canonical encoding including sig)   // string form "%" + base32
```

Canonical encoding: `postcard` of a versioned struct (field order fixed). Max
encoded message size 16 KiB. Post text max 500 chars. DM plaintext max 2000 chars.

```
Content =
  Post   { text, reply_to: Option<MsgId>, root: Option<MsgId>, quote: Option<MsgId> }
  Like   { target: MsgId }   Unlike { target: MsgId }
  Repost { target: MsgId }
  Delete { target: MsgId }   // author may delete own posts: clients drop text, keep a tombstone
  Follow { feed }  Unfollow { feed }  Block { feed }  Unblock { feed }
  Profile { display_name: Option<String>, bio: Option<String>, is_pub: bool }  // is_pub: see Pubs
  Dm     { envelope: Vec<u8> }   // see Private messages
  Invite { nonce: [u8;16] }      // records that an invite was issued
```

Validation on ingest: signature, `seq == last+1`, `prev == hash(last)`, size
limits. A fork (two valid messages with the same author+seq) marks the feed as
forked and stops replicating it past the fork point. Never panic on bad input.

## Private messages

- Sender and recipient X25519 keys are derived from their ed25519 keys.
- Envelope: random 32-byte content key; ChaCha20-Poly1305 over the plaintext
  `{to, text}`; the content key is wrapped twice (for recipient and for sender) with
  ephemeral-static X25519 + HKDF. The recipient is **not** visible in clear:
  readers trial-decrypt `Dm` envelopes in feeds they replicate.
- DMs are allowed to anyone within your replication set (hop ≤ 2). The UI offers
  "Message" on profiles of people within 2 hops.
- The plaintext is `{from, to, text}`; readers require `from` == the containing
  message's author. The header (version, ephemeral key, both key slots) is the AEAD
  associated data. Exact layout: `PROTOCOL.md`.
- Hop distance is not symmetric, so the recipient may not replicate the sender.
  The sender therefore also hands the DM message directly to the recipient
  (`DmNotify`, see Replication); the recipient verifies it and adds the sender to
  its **DM correspondents**, which are part of its replication set.

## Replication

- Hop distance computed from the latest Follow/Unfollow per (author, feed).
  hop 0 = me, hop 1 = I follow, hop 2 = they follow. Blocked feeds (by me) are
  never replicated, never shown.
- Replication set = me ∪ hop 1 ∪ configured pubs ∪ DM correspondents ∪ hop 2,
  minus blocked, in that priority order, capped at 20 000 feeds. Feeds that leave
  the set are pruned from storage.
- **Pubs and the hop graph.** A pub follows everyone who accepts its invite, so its
  follow edges would make every member hop 2 of every other member. To prevent
  that, a pub publishes `Profile { is_pub: true }`, and when computing hop 2 a node
  **ignores the Follow edges of every feed whose latest Profile has `is_pub = true`**
  (and the feeds of configured pubs). A pub's own feed is still replicated (via
  "configured pubs"), and the pub replicates members' feeds normally; it simply
  never contributes edges to clients' hop graphs. Clients accepting a pub invite
  (invite `flags & 1`) add the inviter as a configured pub instead of following it,
  so the pub is never hop 1 either.
- Sync protocol (ALPN `hop/sync/1`, length-prefixed postcard frames over a bi-stream):
  1. Both sides send `Hello { version, heads: Vec<(feed, seq)>, flags }` for their
     replication set (`flags & 1` = sender is a pub).
  2. Each side sends messages the other lacks, **only for feeds the other listed**
     in its Hello, in seq order, batched (`Messages`), then `Done { round }`. (The
     contract's "plus its own set so the other can learn new follows" is unnecessary:
     follows are learned from the hop-1 feeds the other already lists, and sending
     unlisted feeds would leak data outside the receiver's set.)
  3. After ingest, if the follow graph changed, each side recomputes its replication
     set and sends a new Hello, until fixpoint; at most 8 such rounds per 10 s per
     connection (the rest are coalesced into a periodic catch-up).
  4. Connection stays open; new messages — local, or ingested from another
     connection — are pushed live as `Push(msg)` to every peer whose Hello listed
     that feed, so posts propagate across hops without flooding.
  Extra frames: `AcceptInvite { nonce }` / `InviteAccepted { nonce }` (invite
  handshake) and `DmNotify(msg)` (see Private messages). Full state machine,
  limits and timeouts: `PROTOCOL.md`.
- Peers to dial: every feed in hops 1..2 (its key is its NodeId; resolved through
  iroh discovery), invite inviters, configured pubs, DM correspondents. Keep ≤ 8
  live outbound connections (4 when `NodeConfig.relay_mode` is false; inbound limit
  32 / 8), rotate the rest every 2 min. Exponential back-off with jitter on failure.
- Accepting an invite: the acceptor follows the inviter (or adds it as a pub), dials
  it and sends `AcceptInvite { nonce }`; the inviter checks the nonce against its own
  `Invite` messages and follows the acceptor (whose key the connection
  authenticates), then confirms with `InviteAccepted`. Pending acceptances are
  retried on every later connection.

## Invites

`hop1.<base32 payload>` where payload = postcard `{ inviter: PublicKey, addr:
NodeAddr (relay url + direct addrs), nonce, flags: u8 }` (`flags & 1` = inviter is a
pub). Invites are multi-use. Shown as text, QR code, and an
`https://hop.invalid/i#<payload>`-free plain string (no web dependency).

## HopNode API (uniffi, crate hop-core)

All methods are blocking from Kotlin's point of view (call from Dispatchers.IO);
internally the node owns a tokio runtime. Errors: `HopError { Invalid(msg), NotFound,
Network(msg), Storage(msg), Crypto(msg) }` — uniffi needs named fields, so the
payload field is called `msg` (Kotlin: `HopException.Invalid(msg: String)` etc.).
`set_listener` takes a uniffi callback interface (Kotlin: `object : HopListener`).
After `restore`, publishing (post, follow, …) fails with `Invalid` until the node has
fetched its own feed from a peer (or 120 s online), to avoid forking the feed.

```
fn has_identity(data_dir: String) -> bool       // top-level (uniffi has no static methods): uniffi.hop.hasIdentity(dir)
constructor HopNode.open(data_dir: String, config: NodeConfig) -> HopNode   // creates identity if absent
static      HopNode.restore(data_dir: String, mnemonic: String, config: NodeConfig) -> HopNode
fn start()                  // begin networking
fn stop()
fn set_listener(listener: Box<dyn HopListener>)
fn me() -> ProfileView
fn export_mnemonic() -> String

fn post(text: String, reply_to: Option<String>, quote: Option<String>) -> PostView
fn like(id: String)  fn unlike(id: String)  fn repost(id: String)  fn delete_post(id: String)
fn follow(feed: String)  fn unfollow(feed: String)  fn block(feed: String)  fn unblock(feed: String)
fn set_profile(display_name: Option<String>, bio: Option<String>)

fn home_timeline(limit: u32, before_ts: Option<i64>) -> Vec<PostView>     // hop 0..1, incl. reposts
fn network_timeline(limit: u32, before_ts: Option<i64>) -> Vec<PostView>  // hop 2 only
fn thread(id: String) -> ThreadView
fn profile(feed: String) -> ProfileView
fn posts_by(feed: String, limit: u32, before_ts: Option<i64>) -> Vec<PostView>
fn replies_by(feed: String, limit: u32, before_ts: Option<i64>) -> Vec<PostView>
fn likes_by(feed: String, limit: u32, before_ts: Option<i64>) -> Vec<PostView>
fn following(feed: String) -> Vec<ProfileView>
fn followers(feed: String) -> Vec<ProfileView>
fn suggestions(limit: u32) -> Vec<ProfileView>        // hop 2, not followed, ranked by mutuals
fn search(query: String) -> SearchResults
fn notifications(limit: u32) -> Vec<NotificationView>
fn mark_notifications_read()
fn conversations() -> Vec<ConversationView>
fn messages(with_feed: String, limit: u32) -> Vec<ChatMessageView>
fn send_message(to_feed: String, text: String) -> ChatMessageView
fn create_invite() -> String
fn accept_invite(code: String) -> ProfileView         // returns inviter
fn status() -> NodeStatus
```

Records:

```
NodeConfig { pubs: Vec<String> /* hop1. invite codes of pubs (as printed by hop-pub) */, relay_mode: bool /* true: full peer limits */ }
ProfileView { feed, handle, generated_name, display_name: Option, bio: Option,
              avatar_seed: Vec<u8> (32), hop: Option<u8>, following_count: u32,
              followers_count: u32, posts_count: u32, is_me, i_follow, follows_me,
              blocked }
PostView { id, author: ProfileView, text: Option<String> /* None if deleted */,
           ts, reply_to: Option<String>, reply_to_handle: Option<String>,
           quote: Option<PostView-lite: QuotedPost>, reply_count, like_count,
           repost_count, liked_by_me, reposted_by_me,
           reposted_by: Option<ProfileView> /* when shown as a repost in a timeline */,
           repost_ts: Option<i64> /* time of that repost */,
           sort_ts: i64 /* paging cursor: pass the page's smallest sort_ts as before_ts */ }
QuotedPost { id, author: ProfileView, text: Option<String>, ts }
ThreadView { ancestors: Vec<PostView>, post: PostView, replies: Vec<PostView> }
SearchResults { people: Vec<ProfileView>, posts: Vec<PostView> }
NotificationView { id, kind: NotificationKind { Like, Reply, Repost, Mention, Follow, Quote, InviteAccepted },
                   actor: ProfileView, post: Option<PostView>, ts, read: bool }
ConversationView { peer: ProfileView, last_text, last_ts, unread: u32 }
ChatMessageView { id, from_me: bool, text, ts }
NodeStatus { online: bool, peers: u32, feeds: u32, messages: u64, node_id: String /* = feed id */, relay_url: Option<String> }
callback HopListener { fn on_event(event: HopEvent) }
HopEvent = TimelineChanged | NotificationsChanged | MessagesChanged { with_feed } | StatusChanged
```

Counts (likes, replies, reposts) are computed from the feeds this node holds, so
they are local views, as in any decentralized network.

Paging: every list taking `before_ts` returns items newest first by its own key,
reported as `PostView.sort_ts` — `min(ts, received_at)` for posts, the repost's
for reposts, the like's time for `likes_by`. Pass the smallest `sort_ts` of a page
as the next `before_ts` (`ts` alone is wrong for reposts and future-dated posts).

Logging: on Android the core sends `tracing` output to logcat under the tag `hop`
(`adb logcat -s hop`); elsewhere the host program installs its own subscriber.

## Android

- Kotlin, Jetpack Compose, Material 3 as a base only — the visual language is Hop's own.
- `social.hop.data.HopBackend` interface mirrors the API above with app-side models;
  `FakeBackend` (rich, deterministic demo data, used by previews and UI tests) and
  `RustBackend` (wraps the uniffi `HopNode`).
- `HopService`: foreground service (`specialUse`) runs the node. Modes: Full relay
  (charging + Wi-Fi), Light sync (WorkManager every 15 min), Always on (opt-in).
- minSdk 26, targetSdk 35, ABIs arm64-v8a + x86_64 (emulator).
