//! Blob transfer (ALPN `hop/blob/1`): content-addressed image bytes.
//!
//! One bi-stream per request. The client sends a length-prefixed
//! `BlobRequest`; the server answers with a length-prefixed `BlobResponse`
//! and, for `Found`, exactly `size` raw bytes, then finishes the stream.
//! The client checks `size` against its limit and blake3 against the hash.

use serde::{Deserialize, Serialize};

use crate::ProtoError;
use crate::message::MAX_IMAGE_BYTES;

pub const ALPN: &[u8] = b"hop/blob/1";
/// Largest blob anyone serves or accepts.
pub const MAX_BLOB: usize = MAX_IMAGE_BYTES as usize;
/// Largest request/response header frame.
pub const MAX_HEADER: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlobRequest {
    Get { hash: [u8; 32] },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlobResponse {
    Found {
        size: u32,
    },
    NotFound,
    /// Too many concurrent requests; try another peer.
    Busy,
}

fn frame<T: Serialize>(v: &T) -> Result<Vec<u8>, ProtoError> {
    let body = postcard::to_allocvec(v).map_err(|e| ProtoError::Encoding(e.to_string()))?;
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend(body);
    Ok(out)
}

fn unframe<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, ProtoError> {
    if body.len() > MAX_HEADER {
        return Err(ProtoError::TooLarge);
    }
    let (v, rest): (T, &[u8]) =
        postcard::take_from_bytes(body).map_err(|e| ProtoError::Encoding(e.to_string()))?;
    if !rest.is_empty() {
        return Err(ProtoError::Encoding("trailing bytes".into()));
    }
    Ok(v)
}

impl BlobRequest {
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        frame(self)
    }
    /// Decodes a frame body (without the 4-byte length prefix).
    pub fn decode(body: &[u8]) -> Result<Self, ProtoError> {
        unframe(body)
    }
}

impl BlobResponse {
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        frame(self)
    }
    pub fn decode(body: &[u8]) -> Result<Self, ProtoError> {
        let r: BlobResponse = unframe(body)?;
        if let BlobResponse::Found { size } = r
            && (size == 0 || size as usize > MAX_BLOB)
        {
            return Err(ProtoError::Invalid("bad blob size".into()));
        }
        Ok(r)
    }
}

/// True if `bytes` hash to `hash`.
pub fn verify(hash: &[u8; 32], bytes: &[u8]) -> bool {
    blake3::hash(bytes).as_bytes() == hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn roundtrip_and_limits() {
        let r = BlobRequest::Get { hash: [7; 32] };
        let e = r.encode().unwrap();
        assert_eq!(
            u32::from_be_bytes(e[..4].try_into().unwrap()) as usize,
            e.len() - 4
        );
        assert_eq!(BlobRequest::decode(&e[4..]).unwrap(), r);
        for resp in [
            BlobResponse::Found { size: 9 },
            BlobResponse::NotFound,
            BlobResponse::Busy,
        ] {
            let e = resp.encode().unwrap();
            assert_eq!(BlobResponse::decode(&e[4..]).unwrap(), resp);
        }
        let big = BlobResponse::Found {
            size: MAX_BLOB as u32 + 1,
        };
        assert!(BlobResponse::decode(&big.encode().unwrap()[4..]).is_err());
        let zero = BlobResponse::Found { size: 0 };
        assert!(BlobResponse::decode(&zero.encode().unwrap()[4..]).is_err());
        assert!(BlobRequest::decode(&[0u8; 200]).is_err());
        assert!(verify(blake3::hash(b"x").as_bytes(), b"x"));
        assert!(!verify(blake3::hash(b"x").as_bytes(), b"y"));
    }

    proptest! {
        #[test]
        fn decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = BlobRequest::decode(&bytes);
            let _ = BlobResponse::decode(&bytes);
        }
    }
}
