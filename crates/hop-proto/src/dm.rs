//! Private message envelopes.
//!
//! ```text
//! envelope = version(1) ‖ eph_pub(32) ‖ slot_a(48) ‖ slot_b(48) ‖ nonce(12) ‖ body
//! slot     = ChaCha20-Poly1305(wrap_key, nonce = 0, content_key)          // 32 + 16 tag
//! wrap_key = HKDF-SHA256(salt = eph_pub ‖ x25519(party), ikm = DH(eph, party),
//!                        info = "hop/dm/1/wrap")
//! body     = ChaCha20-Poly1305(content_key, nonce, postcard({from, to, text}),
//!                              aad = version ‖ eph_pub ‖ slot_a ‖ slot_b)
//! ```
//! One slot is wrapped for the recipient and one for the sender (so the
//! sender can read their own sent messages on any device). Slot order is
//! random. Nothing in the envelope names the recipient: readers trial-decrypt.

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::ProtoError;
use crate::keys::{Identity, PublicKey, random_bytes, x25519_public};
use crate::message::MAX_DM_CHARS;

const VERSION: u8 = 1;
const SLOT: usize = 48;
const HEADER: usize = 1 + 32 + SLOT * 2 + 12;

#[derive(Serialize, Deserialize)]
struct Plain {
    from: PublicKey,
    to: PublicKey,
    text: String,
}

/// A decrypted DM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedDm {
    pub from: PublicKey,
    pub to: PublicKey,
    pub text: String,
}

fn wrap_key(dh: &[u8; 32], eph_pub: &[u8; 32], party_x: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(eph_pub);
    salt[32..].copy_from_slice(party_x);
    let hk = Hkdf::<Sha256>::new(Some(&salt), dh);
    let mut okm = Zeroizing::new([0u8; 32]);
    // 32 bytes is always a valid HKDF-SHA256 output length.
    let _ = hk.expand(b"hop/dm/1/wrap", okm.as_mut());
    okm
}

fn cipher(key: &[u8; 32]) -> Result<ChaCha20Poly1305, ProtoError> {
    ChaCha20Poly1305::new_from_slice(key).map_err(|_| ProtoError::Crypto("key".into()))
}

fn nonce_from(bytes: &[u8]) -> Result<chacha20poly1305::Nonce, ProtoError> {
    chacha20poly1305::Nonce::try_from(bytes).map_err(|_| ProtoError::Crypto("nonce".into()))
}

/// Encrypts `text` from `sender` to `to`.
pub fn seal(sender: &Identity, to: &PublicKey, text: &str) -> Result<Vec<u8>, ProtoError> {
    if text.chars().count() > MAX_DM_CHARS {
        return Err(ProtoError::Invalid("message too long".into()));
    }
    if text.trim().is_empty() {
        return Err(ProtoError::Invalid("empty message".into()));
    }
    let recipient_x = x25519_public(to)?;
    let sender_x = x25519_public(&sender.public())?;

    let mut eph_bytes = Zeroizing::new([0u8; 32]);
    random_bytes(eph_bytes.as_mut());
    let eph = x25519_dalek::StaticSecret::from(*eph_bytes);
    let eph_pub = x25519_dalek::PublicKey::from(&eph).to_bytes();

    let mut content_key = Zeroizing::new([0u8; 32]);
    random_bytes(content_key.as_mut());

    let mut slots = Vec::with_capacity(2);
    for party in [recipient_x, sender_x] {
        let dh = eph.diffie_hellman(&party);
        if !dh.was_contributory() {
            return Err(ProtoError::Crypto("low-order key".into()));
        }
        let k = wrap_key(dh.as_bytes(), &eph_pub, party.as_bytes());
        let ct = cipher(&k)?
            .encrypt(&nonce_from(&[0u8; 12])?, content_key.as_ref())
            .map_err(|_| ProtoError::Crypto("wrap".into()))?;
        slots.push(ct);
    }
    let mut flip = [0u8; 1];
    random_bytes(&mut flip);
    if flip[0] & 1 == 1 {
        slots.swap(0, 1);
    }

    let mut nonce = [0u8; 12];
    random_bytes(&mut nonce);
    let plain = postcard::to_allocvec(&Plain {
        from: sender.public(),
        to: *to,
        text: text.to_string(),
    })
    .map_err(|e| ProtoError::Encoding(e.to_string()))?;
    let plain = Zeroizing::new(plain);
    let mut aad = Vec::with_capacity(1 + 32 + 2 * SLOT);
    aad.push(VERSION);
    aad.extend_from_slice(&eph_pub);
    aad.extend_from_slice(&slots[0]);
    aad.extend_from_slice(&slots[1]);
    let body = cipher(&content_key)?
        .encrypt(
            &nonce_from(&nonce)?,
            Payload {
                msg: &plain,
                aad: &aad,
            },
        )
        .map_err(|_| ProtoError::Crypto("seal".into()))?;

    let mut out = Vec::with_capacity(HEADER + body.len());
    out.push(VERSION);
    out.extend_from_slice(&eph_pub);
    out.extend_from_slice(&slots[0]);
    out.extend_from_slice(&slots[1]);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Trial-decrypts an envelope found in `author`'s feed. Returns `None` if it
/// is not readable by `me` or is malformed or inconsistent. Never panics.
pub fn open(me: &Identity, author: &PublicKey, envelope: &[u8]) -> Option<OpenedDm> {
    if envelope.len() < HEADER + 16 || envelope[0] != VERSION {
        return None;
    }
    let eph_pub: [u8; 32] = envelope[1..33].try_into().ok()?;
    let my_x = me.x25519_secret();
    let my_x_pub = x25519_dalek::PublicKey::from(&my_x);
    let dh = my_x.diffie_hellman(&x25519_dalek::PublicKey::from(eph_pub));
    if !dh.was_contributory() {
        return None;
    }
    let k = wrap_key(dh.as_bytes(), &eph_pub, my_x_pub.as_bytes());
    let wrap = cipher(&k).ok()?;
    let zero = nonce_from(&[0u8; 12]).ok()?;
    let mut content_key = None;
    for i in 0..2 {
        let start = 33 + i * SLOT;
        if let Ok(ck) = wrap.decrypt(&zero, &envelope[start..start + SLOT]) {
            content_key = Some(Zeroizing::new(ck));
            break;
        }
    }
    let content_key = content_key?;
    let ck: [u8; 32] = content_key.as_slice().try_into().ok()?;
    let ck = Zeroizing::new(ck);
    let nonce = nonce_from(&envelope[33 + 2 * SLOT..HEADER]).ok()?;
    // Header (version, eph_pub, both slots) is authenticated as AAD.
    let aad = &envelope[..33 + 2 * SLOT];
    let plain = cipher(&ck)
        .ok()?
        .decrypt(
            &nonce,
            Payload {
                msg: &envelope[HEADER..],
                aad,
            },
        )
        .ok()?;
    let plain = Zeroizing::new(plain);
    let (p, rest): (Plain, &[u8]) = postcard::take_from_bytes(&plain).ok()?;
    if !rest.is_empty() || p.from != *author || p.text.chars().count() > MAX_DM_CHARS {
        return None;
    }
    let me_pk = me.public();
    if p.to != me_pk && p.from != me_pk {
        return None;
    }
    Some(OpenedDm {
        from: p.from,
        to: p.to,
        text: p.text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn recipient_and_sender_can_read_third_party_cannot() {
        let a = Identity::generate();
        let c = Identity::generate();
        let eve = Identity::generate();
        let env = seal(&a, &c.public(), "hi C").unwrap();
        let got = open(&c, &a.public(), &env).unwrap();
        assert_eq!(got.text, "hi C");
        assert_eq!(got.from, a.public());
        assert_eq!(got.to, c.public());
        let mine = open(&a, &a.public(), &env).unwrap();
        assert_eq!(mine.text, "hi C");
        assert!(open(&eve, &a.public(), &env).is_none());
    }

    #[test]
    fn recipient_not_in_clear() {
        let a = Identity::generate();
        let c = Identity::generate();
        let env = seal(&a, &c.public(), "secret").unwrap();
        let pk = c.public();
        assert!(!env.windows(32).any(|w| w == pk.as_bytes()));
        assert!(!env.windows(6).any(|w| w == b"secret"));
    }

    #[test]
    fn replay_by_other_author_rejected() {
        let a = Identity::generate();
        let c = Identity::generate();
        let mallory = Identity::generate();
        let env = seal(&a, &c.public(), "hi").unwrap();
        // Mallory copies the envelope into her own feed.
        assert!(open(&c, &mallory.public(), &env).is_none());
    }

    #[test]
    fn tamper_rejected() {
        let a = Identity::generate();
        let c = Identity::generate();
        let env = seal(&a, &c.public(), "hello").unwrap();
        for i in 0..env.len() {
            let mut t = env.clone();
            t[i] ^= 0x80;
            assert!(open(&c, &a.public(), &t).is_none(), "byte {i}");
        }
    }

    #[test]
    fn limits() {
        let a = Identity::generate();
        let c = Identity::generate();
        assert!(seal(&a, &c.public(), &"x".repeat(2001)).is_err());
        let env = seal(&a, &c.public(), &"€".repeat(2000)).unwrap();
        assert!(env.len() <= crate::message::MAX_ENVELOPE_BYTES);
        assert!(seal(&a, &c.public(), " ").is_err());
    }

    proptest! {
        #[test]
        fn open_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
            let me = Identity::generate();
            let _ = open(&me, &me.public(), &bytes);
        }
    }
}
