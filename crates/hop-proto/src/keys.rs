//! Keys, hashes, signatures and their string forms.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zeroize::Zeroizing;

use crate::ProtoError;

/// Lowercase RFC 4648 base32 without padding.
pub fn base32_encode(bytes: &[u8]) -> String {
    data_encoding::BASE32_NOPAD
        .encode(bytes)
        .to_ascii_lowercase()
}

/// Decodes lowercase or uppercase base32 without padding.
pub fn base32_decode(s: &str) -> Result<Vec<u8>, ProtoError> {
    if s.len() > 64 * 1024 {
        return Err(ProtoError::Encoding("base32 string too long".into()));
    }
    data_encoding::BASE32_NOPAD
        .decode(s.to_ascii_uppercase().as_bytes())
        .map_err(|e| ProtoError::Encoding(format!("bad base32: {e}")))
}

fn decode_fixed<const N: usize>(s: &str, what: &str) -> Result<[u8; N], ProtoError> {
    let v = base32_decode(s)?;
    v.try_into()
        .map_err(|_| ProtoError::Encoding(format!("{what}: wrong length")))
}

/// An ed25519 public key: identifies a feed and (as an iroh `EndpointId`) a node.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PublicKey(pub [u8; 32]);

impl PublicKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// `@` + base32 form.
    pub fn to_feed_id(&self) -> String {
        format!("@{}", base32_encode(&self.0))
    }

    /// Parses `@base32`, plain base32, or 64-char hex (iroh's display form).
    pub fn parse(s: &str) -> Result<Self, ProtoError> {
        let s = s.trim();
        let body = s.strip_prefix('@').unwrap_or(s);
        if body.len() == 64 && body.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut out = [0u8; 32];
            for (i, chunk) in body.as_bytes().chunks(2).enumerate() {
                let hex =
                    std::str::from_utf8(chunk).map_err(|_| ProtoError::Encoding("hex".into()))?;
                out[i] =
                    u8::from_str_radix(hex, 16).map_err(|_| ProtoError::Encoding("hex".into()))?;
            }
            return Ok(PublicKey(out));
        }
        Ok(PublicKey(decode_fixed::<32>(body, "feed id")?))
    }

    pub(crate) fn verifying_key(&self) -> Result<VerifyingKey, ProtoError> {
        VerifyingKey::from_bytes(&self.0).map_err(|_| ProtoError::BadKey)
    }

    pub fn verify(&self, msg: &[u8], sig: &Signature) -> Result<(), ProtoError> {
        let vk = self.verifying_key()?;
        if vk.is_weak() {
            return Err(ProtoError::BadKey);
        }
        let sig = ed25519_dalek::Signature::from_bytes(&sig.0);
        // verify_strict rejects malleable / small-order encodings.
        vk.verify_strict(msg, &sig)
            .map_err(|_| ProtoError::BadSignature)
    }

    /// The first 4 base32 chars, used in handles.
    pub fn short(&self) -> String {
        base32_encode(&self.0)[..4].to_string()
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "@{}", &base32_encode(&self.0)[..10])
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_feed_id())
    }
}

/// A blake3 hash; message ids are hashes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hash(pub [u8; 32]);

pub type MsgId = Hash;

impl Hash {
    pub fn of(bytes: &[u8]) -> Self {
        Hash(*blake3::hash(bytes).as_bytes())
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// `%` + base32 form.
    pub fn to_msg_id(&self) -> String {
        format!("%{}", base32_encode(&self.0))
    }

    pub fn parse(s: &str) -> Result<Self, ProtoError> {
        let s = s.trim();
        let body = s.strip_prefix('%').unwrap_or(s);
        Ok(Hash(decode_fixed::<32>(body, "message id")?))
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "%{}", &base32_encode(&self.0)[..10])
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_msg_id())
    }
}

/// An ed25519 signature (64 bytes, serialized as a fixed-size tuple).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub [u8; 64]);

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sig({})", &base32_encode(&self.0)[..8])
    }
}

impl Serialize for Signature {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let mut t = s.serialize_tuple(64)?;
        for b in &self.0 {
            t.serialize_element(b)?;
        }
        t.end()
    }
}

impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Signature;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("64 signature bytes")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Signature, A::Error> {
                let mut out = [0u8; 64];
                for (i, slot) in out.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(i, &self))?;
                }
                Ok(Signature(out))
            }
        }
        d.deserialize_tuple(64, V)
    }
}

/// Fills `buf` with OS randomness.
pub fn random_bytes(buf: &mut [u8]) {
    // getrandom only fails if the OS has no entropy source at all, which is
    // not a situation we can recover from in a meaningful way.
    if getrandom::fill(buf).is_err() {
        // Fallback: mix time + address entropy through blake3. Never panics.
        let mut h = blake3::Hasher::new();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        h.update(&now.to_le_bytes());
        h.update(&(buf.as_ptr() as usize).to_le_bytes());
        let mut xof = h.finalize_xof();
        xof.fill(buf);
    }
}

/// The node's identity: an ed25519 secret seed. Same key as the iroh node key.
pub struct Identity {
    signing: SigningKey,
}

impl Clone for Identity {
    fn clone(&self) -> Self {
        Identity::from_seed(&self.seed())
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({:?})", self.public())
    }
}

impl Identity {
    pub fn generate() -> Self {
        let mut seed = Zeroizing::new([0u8; 32]);
        random_bytes(seed.as_mut());
        Self::from_seed(&seed)
    }

    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Identity {
            signing: SigningKey::from_bytes(seed),
        }
    }

    /// The 32-byte secret seed (also the iroh `SecretKey` bytes).
    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.signing.to_bytes())
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.signing.verifying_key().to_bytes())
    }

    pub fn sign(&self, msg: &[u8]) -> Signature {
        Signature(self.signing.sign(msg).to_bytes())
    }

    /// X25519 secret derived from the ed25519 seed (RFC 8032 expanded scalar).
    pub(crate) fn x25519_secret(&self) -> x25519_dalek::StaticSecret {
        x25519_dalek::StaticSecret::from(self.signing.to_scalar_bytes())
    }
}

/// X25519 public key derived from an ed25519 public key (birational map).
pub(crate) fn x25519_public(pk: &PublicKey) -> Result<x25519_dalek::PublicKey, ProtoError> {
    let vk = pk.verifying_key()?;
    Ok(x25519_dalek::PublicKey::from(vk.to_montgomery().to_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_id_roundtrip() {
        let id = Identity::generate();
        let pk = id.public();
        let s = pk.to_feed_id();
        assert!(s.starts_with('@'));
        assert_eq!(s, s.to_lowercase());
        assert!(!s.contains('='));
        assert_eq!(PublicKey::parse(&s).unwrap(), pk);
        let hex: String = pk.0.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(PublicKey::parse(&hex).unwrap(), pk);
    }

    #[test]
    fn msg_id_roundtrip() {
        let h = Hash::of(b"hello");
        assert_eq!(Hash::parse(&h.to_msg_id()).unwrap(), h);
        assert!(Hash::parse("%abc").is_err());
        assert!(Hash::parse("").is_err());
    }

    #[test]
    fn sign_verify() {
        let id = Identity::generate();
        let sig = id.sign(b"abc");
        id.public().verify(b"abc", &sig).unwrap();
        assert!(id.public().verify(b"abd", &sig).is_err());
        let mut bad = sig;
        bad.0[3] ^= 1;
        assert!(id.public().verify(b"abc", &bad).is_err());
    }

    #[test]
    fn seed_roundtrip() {
        let id = Identity::generate();
        let id2 = Identity::from_seed(&id.seed());
        assert_eq!(id.public(), id2.public());
    }
}
