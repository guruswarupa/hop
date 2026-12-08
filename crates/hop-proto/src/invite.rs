//! Invite codes: `hop1.<base32(postcard(InvitePayload))>`.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::ProtoError;
use crate::keys::{Identity, PublicKey, base32_decode, base32_encode};

pub const INVITE_PREFIX: &str = "hop1.";
const MAX_CODE_LEN: usize = 2048;
const MAX_DIRECT: usize = 16;
const MAX_URL: usize = 256;
/// Invite flag: the inviter is a pub (always-on cache server).
pub const FLAG_PUB: u8 = 1;

/// A pub's multi-use invite nonce, derived from its identity so the invite
/// code is the same on every machine that runs the pub (only the key file
/// needs to move).
pub fn pub_nonce(id: &Identity) -> [u8; 16] {
    let k = blake3::derive_key("hop/pub-invite-nonce/1", id.seed().as_ref());
    let mut n = [0u8; 16];
    n.copy_from_slice(&k[..16]);
    n
}

/// How to reach the inviter, independent of iroh's types.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteAddr {
    pub relay_url: Option<String>,
    pub direct: Vec<SocketAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub inviter: PublicKey,
    pub addr: InviteAddr,
    pub nonce: [u8; 16],
    pub flags: u8,
}

impl Invite {
    pub fn is_pub(&self) -> bool {
        self.flags & FLAG_PUB != 0
    }

    pub fn encode(&self) -> String {
        let mut inv = self.clone();
        inv.addr.direct.truncate(MAX_DIRECT);
        if inv
            .addr
            .relay_url
            .as_ref()
            .is_some_and(|u| u.len() > MAX_URL)
        {
            inv.addr.relay_url = None;
        }
        let bytes = postcard::to_allocvec(&inv).unwrap_or_default();
        format!("{INVITE_PREFIX}{}", base32_encode(&bytes))
    }

    pub fn decode(code: &str) -> Result<Invite, ProtoError> {
        let code = code.trim();
        if code.len() > MAX_CODE_LEN {
            return Err(ProtoError::Invalid("invite code too long".into()));
        }
        let body = code
            .strip_prefix(INVITE_PREFIX)
            .or_else(|| code.strip_prefix("HOP1."))
            .ok_or_else(|| {
                ProtoError::Invalid("that isn't a Hop invite. Invite codes start with hop1.".into())
            })?;
        // Truncated or mangled codes are the common failure (a partial copy):
        // say so in words a person can act on.
        let damaged = || {
            ProtoError::Invalid(
                "this invite code is incomplete or damaged. Copy the whole code and try again"
                    .into(),
            )
        };
        let bytes = base32_decode(body).map_err(|_| damaged())?;
        let (inv, rest): (Invite, &[u8]) =
            postcard::take_from_bytes(&bytes).map_err(|_| damaged())?;
        if !rest.is_empty() {
            return Err(damaged());
        }
        if inv.addr.direct.len() > MAX_DIRECT
            || inv
                .addr
                .relay_url
                .as_ref()
                .is_some_and(|u| u.len() > MAX_URL)
        {
            return Err(ProtoError::Invalid("bad invite: address too large".into()));
        }
        Ok(inv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_code_gets_a_human_error() {
        let code = Invite {
            inviter: PublicKey([7; 32]),
            addr: InviteAddr {
                relay_url: Some("https://relay.example/".into()),
                direct: vec!["192.0.2.1:7777".parse().unwrap()],
            },
            nonce: [1; 16],
            flags: 0,
        }
        .encode();
        for cut in [10, 30, code.len() - 3] {
            let err = Invite::decode(&code[..cut]).unwrap_err().to_string();
            assert!(err.contains("incomplete or damaged"), "{cut}: {err}");
        }
    }
    use proptest::prelude::*;

    #[test]
    fn pub_nonce_is_stable_per_identity() {
        let id = Identity::generate();
        let again = Identity::from_seed(&id.seed());
        assert_eq!(pub_nonce(&id), pub_nonce(&again));
        assert_ne!(pub_nonce(&id), pub_nonce(&Identity::generate()));
    }

    #[test]
    fn roundtrip() {
        let inv = Invite {
            inviter: Identity::generate().public(),
            addr: InviteAddr {
                relay_url: Some("https://relay.example/".into()),
                direct: vec![
                    "127.0.0.1:1234".parse().unwrap(),
                    "[::1]:9".parse().unwrap(),
                ],
            },
            nonce: [3; 16],
            flags: FLAG_PUB,
        };
        let code = inv.encode();
        assert!(code.starts_with("hop1."));
        assert_eq!(Invite::decode(&code).unwrap(), inv);
        assert!(Invite::decode(&format!(" {code}\n")).is_ok());
        assert!(Invite::decode("hop1.").is_err());
        assert!(Invite::decode("garbage").is_err());
    }

    proptest! {
        #[test]
        fn decode_never_panics(s in "\\PC{0,300}") {
            let _ = Invite::decode(&s);
            let _ = Invite::decode(&format!("hop1.{s}"));
        }
    }
}
