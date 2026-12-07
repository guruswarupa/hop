//! 24-word BIP39 backup of the 32-byte identity seed.

use zeroize::Zeroizing;

use crate::ProtoError;
use crate::keys::Identity;

/// Exports the identity seed as 24 English BIP39 words.
pub fn to_mnemonic(identity: &Identity) -> String {
    let seed = identity.seed();
    // 32 bytes of entropy is always valid for BIP39 (24 words).
    match bip39::Mnemonic::from_entropy(seed.as_ref()) {
        Ok(m) => m.to_string(),
        Err(_) => String::new(),
    }
}

/// Restores an identity from 24 words (case and whitespace are normalised).
pub fn from_mnemonic(words: &str) -> Result<Identity, ProtoError> {
    let normalised = words
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    if normalised.len() > 1024 {
        return Err(ProtoError::Invalid("mnemonic too long".into()));
    }
    let m = bip39::Mnemonic::parse(normalised.as_str())
        .map_err(|e| ProtoError::Invalid(format!("bad mnemonic: {e}")))?;
    if m.word_count() != 24 {
        return Err(ProtoError::Invalid("mnemonic must have 24 words".into()));
    }
    let entropy = Zeroizing::new(m.to_entropy());
    let seed: [u8; 32] = entropy
        .as_slice()
        .try_into()
        .map_err(|_| ProtoError::Invalid("bad mnemonic entropy".into()))?;
    let seed = Zeroizing::new(seed);
    Ok(Identity::from_seed(&seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let id = Identity::generate();
        let words = to_mnemonic(&id);
        assert_eq!(words.split(' ').count(), 24);
        let back = from_mnemonic(&words).unwrap();
        assert_eq!(back.public(), id.public());
        let messy = format!("  {}  ", words.to_uppercase().replace(' ', "\n "));
        assert_eq!(from_mnemonic(&messy).unwrap().public(), id.public());
    }

    #[test]
    fn rejects_bad() {
        assert!(from_mnemonic("").is_err());
        assert!(from_mnemonic("abandon abandon").is_err());
        let id = Identity::generate();
        let words = to_mnemonic(&id);
        let mut w: Vec<&str> = words.split(' ').collect();
        w.swap(0, 1);
        // Swapping words almost always breaks the checksum.
        let swapped = w.join(" ");
        if swapped != words {
            let r = from_mnemonic(&swapped);
            assert!(r.is_err() || r.unwrap().public() != id.public());
        }
        // 12 valid words are refused.
        assert!(from_mnemonic("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about").is_err());
    }
}
