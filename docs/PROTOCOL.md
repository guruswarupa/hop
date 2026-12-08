# Hop protocol notes

Precise wire formats and rules implemented by `hop-proto`, `hop-store` and
`hop-net`. `ARCHITECTURE.md` is the contract; this file is the detail.

## Encodings

- **base32**: RFC 4648 alphabet, lowercase, no padding. Decoders accept either case.
- **Feed id**: `@` + base32(32-byte ed25519 public key). The same key is the
  iroh `EndpointId`, so a feed id is dialable. Parsers also accept 64-char hex.
- **Message id**: `%` + base32(blake3(raw message bytes)).
- **postcard**: all structs/enums below are postcard 1.x; field and variant
  order is part of the format and never changes within a version.

## Messages

```
Unsigned = { version: u8 (=1), author: [u8;32], seq: u64, prev: Option<[u8;32]>,
             ts: i64, content: Content }
raw      = postcard(Unsigned) ‖ sig[64]
sig      = ed25519_sign(b"hop/msg/1" ‖ postcard(Unsigned))     (verify_strict)
id       = blake3(raw)
```

`Content` variant indices: 0 Post{text, reply_to, root, quote}, 1 Like{target},
2 Unlike, 3 Repost, 4 Delete, 5 Follow{feed}, 6 Unfollow, 7 Block, 8 Unblock,
9 Profile{display_name, bio, is_pub}, 10 Dm{envelope}, 11 Invite{nonce[16]}.

Decoding rejects (never panics): raw > 16 KiB, trailing bytes, unknown
version, `seq == 0`, `prev` present iff `seq > 1` violated, any limit below,
**non-canonical encodings** (the decoder re-encodes and requires identical
bytes, so ids are unique), bad or malleable signatures, weak keys.

Limits: post text ≤ 500 chars, non-empty unless quoting, no control
characters except `\n`/`\t`; `root` requires `reply_to`; display name ≤ 50
chars single line; bio ≤ 300 chars; DM envelope ≤ 12 KiB (plaintext ≤ 2000 chars).

## Ingest (store)

Per message, inside a transaction (batches use one savepoint per message):

1. Decode + verify as above.
2. If the author's feed is **forked**: an exact duplicate is accepted as a
   no-op, anything else is refused (`Forked`). Replication stops past the fork.
3. `seq <= head`: same id → duplicate (no-op); different id → **fork
   detected**: both messages recorded in `forks`, feed frozen at that seq.
4. `seq > head + 1` → `Gap` (sender resends in order; receiver re-Hellos).
5. `prev != id(head)` → `PrevMismatch`.
6. Append; index content; create notifications for me.

Timeline sort key is `min(ts, received_at)`, so future-dated messages cannot
pin themselves to the top. `Delete` only affects posts/reposts of the same
author; the raw message stays (chains must remain verifiable) but text is
dropped from indexes and views.

## Hops and replication set

- hop 0 = me; hop 1 = latest Follow/Unfollow per (me, feed) is Follow;
  hop 2 = followed by a hop-1 feed. Latest by `seq` wins.
- Feeds I block are excluded everywhere (and their data is deleted).
- **Pubs**: follow edges of any feed whose latest `Profile` has
  `is_pub = true` are ignored for hop 2. A pub follows every member, so without
  this every member would be two hops from every other.
- Replication set = {me} ∪ hop 1 ∪ configured pubs ∪ DM correspondents ∪ hop 2,
  minus blocked, in that priority order, capped at 20 000 feeds.
- **DM correspondents**: feeds that sent me a DM I could decrypt (learned
  through ingest or a `DmNotify` hint). Needed because the recipient of a DM
  must replicate the sender's feed to read it, and the sender may be 2 hops
  from the recipient only in one direction.
- Feeds that leave the set are pruned (my DMs and notifications are kept).

## Private messages

```
envelope = 0x01 ‖ eph_pub[32] ‖ slot_a[48] ‖ slot_b[48] ‖ nonce[12] ‖ body
slot     = ChaCha20-Poly1305(wrap_key, nonce = 0^12, content_key[32])
wrap_key = HKDF-SHA256(salt = eph_pub ‖ X(party), ikm = X25519(eph, X(party)),
                       info = "hop/dm/1/wrap")
body     = ChaCha20-Poly1305(content_key, nonce, postcard({from, to, text}),
                             aad = envelope[0 .. 129])      // version, eph, both slots
```

`X(k)` is the X25519 key derived from an ed25519 key (Montgomery form of the
public key; clamped SHA-512 scalar of the seed). One slot is for the recipient
and one for the sender, in random order. Readers trial-decrypt both slots.
Acceptance requires `from == author of the containing message` (prevents
replaying someone else's envelope in another feed) and `to == me` unless I am
the author. The recipient never appears in clear.

## Invites

`hop1.` + base32(postcard(`{ inviter: [u8;32], addr: { relay_url:
Option<String>, direct: Vec<SocketAddr> }, nonce: [u8;16], flags: u8 }`)).
`flags & 1` = the inviter is a pub. Codes are ≤ 2048 chars, ≤ 16 direct
addresses, relay URL ≤ 256 bytes. The inviter records `Invite{nonce}` in its
own feed; any recorded nonce is valid (invites are multi-use).

Accepting: the acceptor follows the inviter (or, for a pub invite, adds it as a
pub and does not follow it), stores `(inviter, nonce)` as pending, dials the
inviter and sends `AcceptInvite{nonce}` — immediately if connected, otherwise
on the next connection. The inviter checks the nonce, follows the acceptor
(the connection authenticates the acceptor's key), records an
`InviteAccepted` notification and replies `InviteAccepted{nonce}`; the
acceptor then clears the pending entry.

## Sync protocol `hop/sync/1`

One QUIC connection per peer pair, one bi-stream opened by the dialer.
Frames: `u32 big-endian length ‖ postcard(Frame)`, length ≤ 1 MiB.

```
Frame = 0 Hello { version: u16 (=1), heads: Vec<([u8;32], u64)>, flags: u32 }  // flags&1 = pub
      | 1 Messages(Vec<raw>)          // ≤ 256 messages, ~≤ 512 KiB
      | 2 Done { round: u32 }
      | 3 Push(raw)
      | 4 AcceptInvite { nonce }
      | 5 InviteAccepted { nonce }
      | 6 DmNotify(raw)
```

Both sides run the same symmetric state machine with **independent reader and
writer tasks** (a slow peer can never deadlock us):

1. Each side sends `Hello` listing its whole replication set with its head
   seq per feed (0 if it holds nothing yet).
2. On a peer's `Hello`, a side replaces its view of what the peer wants and
   sends, for every listed feed where it has more, the missing messages in
   seq order (batched across feeds), then `Done{round}`. Only feeds the peer
   **listed** are ever sent — a node is never offered feeds outside its own
   set, which is what makes "zero leakage" hold on the wire, not just on disk.
3. Received messages for feeds outside the receiver's set are dropped
   unindexed. After ingest, if the follow graph changed, the receiver
   recomputes its set and sends a new `Hello` (to every peer); this repeats
   to a fixpoint. Up to 8 ingest-triggered re-Hellos per 10 s per connection
   go out immediately; past that they are coalesced and sent at most every
   500 ms.
4. The connection stays open. New messages — published locally or ingested
   from any other connection — are pushed (`Push`, or `Messages` for several)
   to every connected peer whose last `Hello` listed that feed. This gives
   multi-hop live propagation (C → B → A) without flooding.
5. Every `catchup_every` (30 s; 3 s in tests) each side re-sends anything a
   peer still lacks, repairing pushes dropped by full queues. A `Gap`
   rejection makes the receiver re-Hello so the sender learns its real heads.

`Done` lets the receiver observe the end of a round; a restored node uses it
to know its own feed has been fetched (see Restore).

`DmNotify(raw)`: after a `Hello` shows the peer does not replicate us and we
have DMs for it (or right after sending one), we send our latest DM message.
The peer verifies it (signature, author = connection key, decryptable by it,
addressed to it, author not blocked) and adds the author as a correspondent.

### Peer management

- A feed in my set is **covered** if some connected peer listed it in its
  Hello (or is its author). Dial candidates, in priority order: explicitly
  requested (DM just sent, invites, follows), pubs, pending inviters, DM
  recipients, hop 1 (uncovered first), my known followers when no connected
  peer replicates *my* feed (otherwise my posts cannot leave my node), other
  uncovered feeds, correspondents, hop 2 (shuffled).
- At most `max_outbound` live outbound connections (8; 4 in light mode), plus
  up to 2 extra for explicit requests; `max_inbound` inbound (32 clients, 512
  pubs; excess refused at handshake).
- Rotation: when at capacity with candidates waiting, every `rotate_every`
  (120 s) — or every 4 ticks (8 s) when an uncovered feed is waiting or we are
  over the limit — one outbound non-pub connection is closed and put in
  back-off: the one whose loss uncovers the fewest feeds, oldest first.
- Exponential back-off per peer after failed dials: 2 s · 2ⁿ, capped at
  10 min, ±25 % jitter; reset on success.
- Duplicate connections (both sides dialed at once) are resolved
  deterministically: the one initiated by the smaller key wins on both sides.
- Inbound connections from blocked feeds are refused.
- Timeouts: dial 15 s, stream/handshake 20 s, every frame write 30 s (a peer
  that stops reading is disconnected); QUIC keep-alives detect dead peers.

### Discovery

Production: n0 DNS/pkarr publishing + resolution and n0 public relays
(hole-punching, relay fallback), plus local-network discovery (mDNS-style
swarm discovery) for LAN. Addresses from invites and pub configs are added to
an in-memory address book and persisted. Tests and `hop sim` disable relays
and DNS and share one in-memory address book across nodes on 127.0.0.1.

## Restore

`HopNode.restore` writes the identity and marks the store `restore_pending`
if the local feed is empty. While pending, publishing is refused (otherwise a
fresh `seq = 1` would fork the user's existing feed). The flag clears when a
peer that replicates our feed (its `Hello` lists us) finishes a round (`Done`)
— by then our own messages have been ingested — or after 120 s online with
peers (a brand-new account has nothing to fetch). Followers dial us by our
unchanged node id, so restore normally completes within seconds.
