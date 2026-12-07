//! Signed, hash-chained feed messages and their canonical encoding.
//!
//! Wire form (`raw`) = `postcard(Unsigned) ‖ sig[64]`, where
//! `Unsigned = { version: u8 = 1, author, seq, prev, ts, content }`.
//! The signature covers `b"hop/msg/1" ‖ postcard(Unsigned)`.
//! `id = blake3(raw)`.

use serde::{Deserialize, Serialize};

use crate::ProtoError;
use crate::keys::{Hash, Identity, MsgId, PublicKey, Signature};

pub const MESSAGE_VERSION: u8 = 1;
pub const MAX_MESSAGE_SIZE: usize = 16 * 1024;
pub const MAX_POST_CHARS: usize = 500;
pub const MAX_DM_CHARS: usize = 2000;
pub const MAX_DISPLAY_NAME_CHARS: usize = 50;
pub const MAX_BIO_CHARS: usize = 300;
/// Upper bound on an encrypted DM envelope.
pub const MAX_ENVELOPE_BYTES: usize = 12 * 1024;
const SIG_DOMAIN: &[u8] = b"hop/msg/1";

/// Message content. Variant order is part of the wire format: never reorder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Post {
        text: String,
        reply_to: Option<MsgId>,
        root: Option<MsgId>,
        quote: Option<MsgId>,
    },
    Like {
        target: MsgId,
    },
    Unlike {
        target: MsgId,
    },
    Repost {
        target: MsgId,
    },
    Delete {
        target: MsgId,
    },
    Follow {
        feed: PublicKey,
    },
    Unfollow {
        feed: PublicKey,
    },
    Block {
        feed: PublicKey,
    },
    Unblock {
        feed: PublicKey,
    },
    /// `is_pub` marks an always-on pub server; clients ignore its follow edges
    /// when computing hop distances.
    Profile {
        display_name: Option<String>,
        bio: Option<String>,
        is_pub: bool,
    },
    Dm {
        envelope: Vec<u8>,
    },
    Invite {
        nonce: [u8; 16],
    },
}

/// Stable small integer for indexing (`messages.kind` column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ContentKind {
    Post = 0,
    Like = 1,
    Unlike = 2,
    Repost = 3,
    Delete = 4,
    Follow = 5,
    Unfollow = 6,
    Block = 7,
    Unblock = 8,
    Profile = 9,
    Dm = 10,
    Invite = 11,
}

impl Content {
    pub fn kind(&self) -> ContentKind {
        match self {
            Content::Post { .. } => ContentKind::Post,
            Content::Like { .. } => ContentKind::Like,
            Content::Unlike { .. } => ContentKind::Unlike,
            Content::Repost { .. } => ContentKind::Repost,
            Content::Delete { .. } => ContentKind::Delete,
            Content::Follow { .. } => ContentKind::Follow,
            Content::Unfollow { .. } => ContentKind::Unfollow,
            Content::Block { .. } => ContentKind::Block,
            Content::Unblock { .. } => ContentKind::Unblock,
            Content::Profile { .. } => ContentKind::Profile,
            Content::Dm { .. } => ContentKind::Dm,
            Content::Invite { .. } => ContentKind::Invite,
        }
    }

    /// Checks content-level limits. Called on both publish and ingest.
    pub fn validate(&self) -> Result<(), ProtoError> {
        fn chars(s: &str) -> usize {
            s.chars().count()
        }
        fn bad_chars(s: &str) -> bool {
            // Disallow NUL and other C0 controls except newline and tab.
            s.chars()
                .any(|c| (c.is_control() && c != '\n' && c != '\t') || c == '\u{FEFF}')
        }
        match self {
            Content::Post {
                text,
                reply_to,
                root,
                quote,
            } => {
                if chars(text) > MAX_POST_CHARS {
                    return Err(ProtoError::Invalid("post too long".into()));
                }
                if text.trim().is_empty() && quote.is_none() {
                    return Err(ProtoError::Invalid("empty post".into()));
                }
                if bad_chars(text) {
                    return Err(ProtoError::Invalid("control characters in post".into()));
                }
                if root.is_some() && reply_to.is_none() {
                    return Err(ProtoError::Invalid("root without reply_to".into()));
                }
                Ok(())
            }
            Content::Profile {
                display_name, bio, ..
            } => {
                if let Some(n) = display_name {
                    if chars(n) > MAX_DISPLAY_NAME_CHARS || n.contains('\n') || bad_chars(n) {
                        return Err(ProtoError::Invalid("bad display name".into()));
                    }
                }
                if let Some(b) = bio {
                    if chars(b) > MAX_BIO_CHARS || bad_chars(b) {
                        return Err(ProtoError::Invalid("bad bio".into()));
                    }
                }
                Ok(())
            }
            Content::Dm { envelope } => {
                if envelope.len() > MAX_ENVELOPE_BYTES || envelope.is_empty() {
                    return Err(ProtoError::Invalid("bad envelope size".into()));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Serialize)]
struct UnsignedRef<'a> {
    version: u8,
    author: &'a PublicKey,
    seq: u64,
    prev: &'a Option<Hash>,
    ts: i64,
    content: &'a Content,
}

#[derive(Deserialize)]
struct WireOwned {
    version: u8,
    author: PublicKey,
    seq: u64,
    prev: Option<Hash>,
    ts: i64,
    content: Content,
    sig: Signature,
}

/// A decoded message whose signature, encoding and limits have been checked.
/// Chain validity (seq/prev) is checked by the store against the feed head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub author: PublicKey,
    pub seq: u64,
    pub prev: Option<Hash>,
    pub ts: i64,
    pub content: Content,
    pub sig: Signature,
    /// Canonical wire bytes.
    pub raw: Vec<u8>,
    /// blake3(raw).
    pub id: MsgId,
}

fn unsigned_bytes(
    author: &PublicKey,
    seq: u64,
    prev: &Option<Hash>,
    ts: i64,
    content: &Content,
) -> Result<Vec<u8>, ProtoError> {
    postcard::to_allocvec(&UnsignedRef {
        version: MESSAGE_VERSION,
        author,
        seq,
        prev,
        ts,
        content,
    })
    .map_err(|e| ProtoError::Encoding(e.to_string()))
}

fn signing_input(unsigned: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(SIG_DOMAIN.len() + unsigned.len());
    v.extend_from_slice(SIG_DOMAIN);
    v.extend_from_slice(unsigned);
    v
}

impl Message {
    /// Builds and signs a message. `prev` must be the id of message `seq - 1`.
    pub fn create(
        identity: &Identity,
        seq: u64,
        prev: Option<Hash>,
        ts: i64,
        content: Content,
    ) -> Result<Message, ProtoError> {
        if seq == 0 || (seq == 1) != prev.is_none() {
            return Err(ProtoError::Invalid("seq/prev mismatch".into()));
        }
        content.validate()?;
        let author = identity.public();
        let unsigned = unsigned_bytes(&author, seq, &prev, ts, &content)?;
        let sig = identity.sign(&signing_input(&unsigned));
        let mut raw = unsigned;
        raw.extend_from_slice(&sig.0);
        if raw.len() > MAX_MESSAGE_SIZE {
            return Err(ProtoError::TooLarge);
        }
        let id = Hash::of(&raw);
        Ok(Message {
            author,
            seq,
            prev,
            ts,
            content,
            sig,
            raw,
            id,
        })
    }

    /// Decodes and fully verifies wire bytes. Never panics on any input.
    pub fn decode(raw: &[u8]) -> Result<Message, ProtoError> {
        if raw.len() > MAX_MESSAGE_SIZE {
            return Err(ProtoError::TooLarge);
        }
        if raw.len() < 64 + 1 + 32 {
            return Err(ProtoError::Encoding("message too short".into()));
        }
        let (w, rest): (WireOwned, &[u8]) =
            postcard::take_from_bytes(raw).map_err(|e| ProtoError::Encoding(e.to_string()))?;
        if !rest.is_empty() {
            return Err(ProtoError::Encoding("trailing bytes".into()));
        }
        if w.version != MESSAGE_VERSION {
            return Err(ProtoError::UnsupportedVersion(w.version));
        }
        if w.seq == 0 || (w.seq == 1) != w.prev.is_none() {
            return Err(ProtoError::Invalid("seq/prev mismatch".into()));
        }
        w.content.validate()?;
        // Canonicity: re-encoding must reproduce the exact bytes, so ids are unique.
        let unsigned = unsigned_bytes(&w.author, w.seq, &w.prev, w.ts, &w.content)?;
        if unsigned.len() + 64 != raw.len() || unsigned[..] != raw[..unsigned.len()] {
            return Err(ProtoError::Encoding("non-canonical encoding".into()));
        }
        w.author.verify(&signing_input(&unsigned), &w.sig)?;
        Ok(Message {
            author: w.author,
            seq: w.seq,
            prev: w.prev,
            ts: w.ts,
            content: w.content,
            sig: w.sig,
            raw: raw.to_vec(),
            id: Hash::of(raw),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn post(text: &str) -> Content {
        Content::Post {
            text: text.into(),
            reply_to: None,
            root: None,
            quote: None,
        }
    }

    #[test]
    fn roundtrip() {
        let id = Identity::generate();
        let m1 = Message::create(&id, 1, None, 1000, post("hello")).unwrap();
        let d = Message::decode(&m1.raw).unwrap();
        assert_eq!(d, m1);
        let m2 =
            Message::create(&id, 2, Some(m1.id), 1001, Content::Like { target: m1.id }).unwrap();
        assert_eq!(Message::decode(&m2.raw).unwrap(), m2);
    }

    #[test]
    fn all_variants_roundtrip() {
        let id = Identity::generate();
        let other = Identity::generate().public();
        let h = Hash::of(b"x");
        let contents = vec![
            post("p"),
            Content::Post {
                text: "r".into(),
                reply_to: Some(h),
                root: Some(h),
                quote: Some(h),
            },
            Content::Like { target: h },
            Content::Unlike { target: h },
            Content::Repost { target: h },
            Content::Delete { target: h },
            Content::Follow { feed: other },
            Content::Unfollow { feed: other },
            Content::Block { feed: other },
            Content::Unblock { feed: other },
            Content::Profile {
                display_name: Some("Ann".into()),
                bio: None,
                is_pub: false,
            },
            Content::Dm {
                envelope: vec![1, 2, 3],
            },
            Content::Invite { nonce: [7; 16] },
        ];
        let mut prev = None;
        for (i, c) in contents.into_iter().enumerate() {
            let m = Message::create(&id, i as u64 + 1, prev, 5, c).unwrap();
            assert_eq!(Message::decode(&m.raw).unwrap(), m);
            prev = Some(m.id);
        }
    }

    #[test]
    fn tamper_detected() {
        let id = Identity::generate();
        let m = Message::create(&id, 1, None, 1000, post("hello world")).unwrap();
        for i in 0..m.raw.len() {
            let mut t = m.raw.clone();
            t[i] ^= 0x01;
            assert!(Message::decode(&t).is_err(), "tamper at byte {i} accepted");
        }
        let mut t = m.raw.clone();
        t.push(0);
        assert!(Message::decode(&t).is_err());
        assert!(Message::decode(&m.raw[..m.raw.len() - 1]).is_err());
    }

    #[test]
    fn signature_by_other_key_rejected() {
        let a = Identity::generate();
        let b = Identity::generate();
        let m = Message::create(&a, 1, None, 1, post("x")).unwrap();
        // Replace author bytes with b's key: signature no longer valid.
        let mut t = m.raw.clone();
        t[1..33].copy_from_slice(b.public().as_bytes());
        assert!(matches!(Message::decode(&t), Err(ProtoError::BadSignature)));
    }

    #[test]
    fn limits() {
        let id = Identity::generate();
        assert!(Message::create(&id, 1, None, 1, post(&"a".repeat(501))).is_err());
        assert!(Message::create(&id, 1, None, 1, post(&"é".repeat(500))).is_ok());
        assert!(Message::create(&id, 1, None, 1, post("   ")).is_err());
        assert!(Message::create(&id, 1, None, 1, post("a\0b")).is_err());
        assert!(Message::create(&id, 2, None, 1, post("a")).is_err());
        assert!(Message::create(&id, 1, Some(Hash::of(b"")), 1, post("a")).is_err());
        assert!(Message::create(&id, 0, None, 1, post("a")).is_err());
        let big = Content::Dm {
            envelope: vec![0; MAX_ENVELOPE_BYTES + 1],
        };
        assert!(Message::create(&id, 1, None, 1, big).is_err());
        assert!(Message::decode(&vec![0u8; MAX_MESSAGE_SIZE + 1]).is_err());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]
        #[test]
        fn decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
            let _ = Message::decode(&bytes);
        }

        #[test]
        fn decode_mutations_never_panic(
            text in "[a-zA-Z0-9][a-zA-Z0-9 ]{0,199}",
            flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..8),
        ) {
            let id = Identity::generate();
            let m = Message::create(&id, 1, None, 42, post(&text)).unwrap();
            let mut raw = m.raw.clone();
            for (pos, val) in flips {
                let p = pos % raw.len();
                raw[p] = val;
            }
            if let Ok(d) = Message::decode(&raw) {
                // Only an identical message may decode.
                prop_assert_eq!(d.raw, m.raw);
            }
        }

        #[test]
        fn roundtrip_any_text(text in "\\PC{1,500}", ts in any::<i64>(), seq in 1u64..u64::MAX) {
            let id = Identity::generate();
            let prev = if seq == 1 { None } else { Some(Hash::of(b"p")) };
            if let Ok(m) = Message::create(&id, seq, prev, ts, post(&text)) {
                prop_assert_eq!(Message::decode(&m.raw).unwrap(), m);
            }
        }
    }
}
