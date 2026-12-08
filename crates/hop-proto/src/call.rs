//! 1:1 calls (ALPN `hop/call/1`).
//!
//! One QUIC connection per call. The caller opens one bi-stream for
//! signalling: `u32 BE length ‖ postcard(Signal)`, each ≤ [`MAX_SIGNAL`].
//! Audio travels as QUIC datagrams ([`AudioPacket`]), video as one
//! unidirectional stream per encoded frame ([`VideoHeader`] + payload).

use serde::{Deserialize, Serialize};

use crate::ProtoError;

pub const ALPN: &[u8] = b"hop/call/1";
pub const MAX_SIGNAL: usize = 4096;
pub const MAX_CODECS: usize = 8;
pub const MAX_CODEC_NAME: usize = 32;
/// Largest Opus packet (RFC 6716).
pub const MAX_OPUS_PACKET: usize = 1275;
/// Largest encoded video frame accepted.
pub const MAX_VIDEO_FRAME: usize = 1024 * 1024;
pub const AUDIO_MAGIC: u8 = 0xA1;
pub const VIDEO_MAGIC: u8 = 0xB1;
pub const VIDEO_HEADER_LEN: usize = 1 + 4 + 1 + 8 + 4;
/// Audio: 48 kHz mono, 20 ms frames.
pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: usize = 960;

pub type CallId = [u8; 16];

/// Calls that belong to one group call carry the same session id. It rides in the Offer's
/// codec list as `s:<24 hex>`, which older builds ignore, so the wire format is unchanged.
/// The first 16 hex characters are the first 8 bytes of the group's id (so every member can
/// find the group, and who may join, from the session alone); the last 8 are random, so each
/// group call has its own session and turning one down never turns down the next.
const SESSION_PREFIX: &str = "s:";
const SESSION_LEN: usize = 24;
/// Bytes of the group id at the start of a session.
pub const SESSION_GROUP_BYTES: usize = 8;

/// A new session for a call in group `gid`, with `nonce` making it unique to this call.
pub fn group_session(gid: &crate::group::GroupId, nonce: [u8; 4]) -> String {
    gid[..SESSION_GROUP_BYTES]
        .iter()
        .chain(nonce.iter())
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The group-id prefix a valid session starts with.
pub fn session_group_prefix(session: &str) -> Option<[u8; SESSION_GROUP_BYTES]> {
    if !valid_session(session) {
        return None;
    }
    let mut out = [0u8; SESSION_GROUP_BYTES];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(session.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The codec-list entry that tags an offer with `session`, or `None` if it is not a valid id.
pub fn session_codec(session: &str) -> Option<String> {
    valid_session(session).then(|| format!("{SESSION_PREFIX}{session}"))
}

/// The group-call session an offer belongs to, if it carries a valid tag.
pub fn session_of(codecs: &[String]) -> Option<String> {
    codecs
        .iter()
        .find_map(|c| c.strip_prefix(SESSION_PREFIX))
        .filter(|s| valid_session(s))
        .map(str::to_string)
}

pub fn valid_session(s: &str) -> bool {
    s.len() == SESSION_LEN
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Why a call ended (in `Signal::End`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndReason {
    Hangup,
    Timeout,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    Offer {
        call_id: CallId,
        video: bool,
        codecs: Vec<String>,
    },
    Ringing,
    Accept {
        video: bool,
    },
    Decline,
    Busy,
    End {
        reason: EndReason,
    },
    MediaState {
        muted: bool,
        camera_on: bool,
    },
    Ping {
        t_us: u64,
    },
    Pong {
        t_us: u64,
    },
    KeyframeRequest,
    /// Receiver feedback, about once a second.
    Report {
        /// Audio packets received / expected since the last report.
        audio_received: u32,
        audio_expected: u32,
        jitter_us: u32,
        /// Video frames received / lost since the last report.
        video_frames: u32,
        video_lost: u32,
        /// Bytes of media received since the last report.
        recv_bytes: u32,
        interval_ms: u32,
    },
}

impl Signal {
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let body = postcard::to_allocvec(self).map_err(|e| ProtoError::Encoding(e.to_string()))?;
        if body.len() > MAX_SIGNAL {
            return Err(ProtoError::TooLarge);
        }
        let mut out = (body.len() as u32).to_be_bytes().to_vec();
        out.extend(body);
        Ok(out)
    }

    /// Decodes a frame body (without the 4-byte length prefix).
    pub fn decode(body: &[u8]) -> Result<Signal, ProtoError> {
        if body.len() > MAX_SIGNAL {
            return Err(ProtoError::TooLarge);
        }
        let (s, rest): (Signal, &[u8]) =
            postcard::take_from_bytes(body).map_err(|e| ProtoError::Encoding(e.to_string()))?;
        if !rest.is_empty() {
            return Err(ProtoError::Encoding("trailing bytes".into()));
        }
        if let Signal::Offer { codecs, .. } = &s
            && (codecs.len() > MAX_CODECS || codecs.iter().any(|c| c.len() > MAX_CODEC_NAME))
        {
            return Err(ProtoError::Invalid("bad codec list".into()));
        }
        Ok(s)
    }
}

/// `AUDIO_MAGIC ‖ seq u32 BE ‖ opus packet`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPacket {
    pub seq: u32,
    pub payload: Vec<u8>,
}

impl AudioPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + self.payload.len());
        out.push(AUDIO_MAGIC);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(b: &[u8]) -> Result<AudioPacket, ProtoError> {
        if b.len() < 6 || b[0] != AUDIO_MAGIC {
            return Err(ProtoError::Encoding("bad audio packet".into()));
        }
        if b.len() - 5 > MAX_OPUS_PACKET {
            return Err(ProtoError::TooLarge);
        }
        let seq = u32::from_be_bytes([b[1], b[2], b[3], b[4]]);
        Ok(AudioPacket {
            seq,
            payload: b[5..].to_vec(),
        })
    }
}

/// Header at the start of each video uni-stream:
/// `VIDEO_MAGIC ‖ frame_seq u32 ‖ flags u8 (bit 0 = keyframe) ‖ ts_us i64 ‖ len u32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoHeader {
    pub seq: u32,
    pub keyframe: bool,
    pub ts_us: i64,
    pub len: u32,
}

impl VideoHeader {
    pub fn encode(&self) -> [u8; VIDEO_HEADER_LEN] {
        let mut out = [0u8; VIDEO_HEADER_LEN];
        out[0] = VIDEO_MAGIC;
        out[1..5].copy_from_slice(&self.seq.to_be_bytes());
        out[5] = self.keyframe as u8;
        out[6..14].copy_from_slice(&self.ts_us.to_be_bytes());
        out[14..18].copy_from_slice(&self.len.to_be_bytes());
        out
    }

    pub fn decode(b: &[u8]) -> Result<VideoHeader, ProtoError> {
        if b.len() != VIDEO_HEADER_LEN || b[0] != VIDEO_MAGIC || b[5] > 1 {
            return Err(ProtoError::Encoding("bad video header".into()));
        }
        let mut ts = [0u8; 8];
        ts.copy_from_slice(&b[6..14]);
        let len = u32::from_be_bytes([b[14], b[15], b[16], b[17]]);
        if len == 0 || len as usize > MAX_VIDEO_FRAME {
            return Err(ProtoError::Invalid("bad video frame length".into()));
        }
        Ok(VideoHeader {
            seq: u32::from_be_bytes([b[1], b[2], b[3], b[4]]),
            keyframe: b[5] == 1,
            ts_us: i64::from_be_bytes(ts),
            len,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_tag_roundtrips_through_the_codec_list() {
        let sid = "0123456789abcdef01234567";
        let tag = session_codec(sid).unwrap();
        assert!(tag.len() <= MAX_CODEC_NAME);
        let offer = Signal::Offer {
            call_id: [7; 16],
            video: true,
            codecs: vec!["opus".into(), "h264".into(), tag],
        };
        let wire = offer.encode().unwrap();
        let Signal::Offer { codecs, .. } = Signal::decode(&wire[4..]).unwrap() else {
            panic!("not an offer")
        };
        assert_eq!(session_of(&codecs).as_deref(), Some(sid));
        // A plain 1:1 offer has no session.
        assert_eq!(session_of(&["opus".into(), "h264".into()]), None);
    }

    #[test]
    fn group_sessions_name_their_group_and_differ_per_call() {
        let gid: crate::group::GroupId = core::array::from_fn(|i| i as u8 * 17);
        let a = group_session(&gid, [1, 2, 3, 4]);
        let b = group_session(&gid, [9, 9, 9, 9]);
        assert!(valid_session(&a) && valid_session(&b));
        assert_ne!(a, b);
        assert_eq!(&a[..16], &b[..16]);
        let prefix = session_group_prefix(&a).unwrap();
        assert_eq!(prefix[..], gid[..SESSION_GROUP_BYTES]);
        assert_eq!(session_group_prefix("nope"), None);
        assert_eq!(session_group_prefix("0123456789ABCDEF01234567"), None);
    }

    #[test]
    fn bad_session_ids_are_refused() {
        assert!(session_codec("short").is_none());
        assert!(session_codec("0123456789ABCDEF01234567").is_none());
        assert!(session_codec("0123456789abcdef0123456z").is_none());
        assert_eq!(session_of(&["s:nothex".into()]), None);
    }

    use super::*;
    use proptest::prelude::*;

    #[test]
    fn roundtrips() {
        let sigs = vec![
            Signal::Offer {
                call_id: [1; 16],
                video: true,
                codecs: vec!["opus".into(), "h264".into()],
            },
            Signal::Ringing,
            Signal::Accept { video: false },
            Signal::Decline,
            Signal::Busy,
            Signal::End {
                reason: EndReason::Timeout,
            },
            Signal::MediaState {
                muted: true,
                camera_on: false,
            },
            Signal::Ping { t_us: 5 },
            Signal::Pong { t_us: 5 },
            Signal::KeyframeRequest,
            Signal::Report {
                audio_received: 49,
                audio_expected: 50,
                jitter_us: 3000,
                video_frames: 24,
                video_lost: 0,
                recv_bytes: 100_000,
                interval_ms: 1000,
            },
        ];
        for s in sigs {
            let e = s.encode().unwrap();
            assert_eq!(Signal::decode(&e[4..]).unwrap(), s);
        }
        let a = AudioPacket {
            seq: u32::MAX,
            payload: vec![1, 2, 3],
        };
        assert_eq!(AudioPacket::decode(&a.encode()).unwrap(), a);
        assert!(AudioPacket::decode(&[AUDIO_MAGIC, 0, 0, 0, 1]).is_err());
        let big = AudioPacket {
            seq: 1,
            payload: vec![0; MAX_OPUS_PACKET + 1],
        };
        assert!(AudioPacket::decode(&big.encode()).is_err());
        let v = VideoHeader {
            seq: 7,
            keyframe: true,
            ts_us: -3,
            len: 1000,
        };
        assert_eq!(VideoHeader::decode(&v.encode()).unwrap(), v);
        let bad = VideoHeader {
            len: MAX_VIDEO_FRAME as u32 + 1,
            ..v
        };
        assert!(VideoHeader::decode(&bad.encode()).is_err());
        let many = Signal::Offer {
            call_id: [0; 16],
            video: false,
            codecs: vec!["x".into(); 9],
        };
        assert!(Signal::decode(&many.encode().unwrap()[4..]).is_err());
    }

    proptest! {
        #[test]
        fn sessions_parse_back_and_junk_never_panics(
            gid in proptest::array::uniform16(any::<u8>()),
            nonce in proptest::array::uniform4(any::<u8>()),
            junk in "\\PC{0,40}",
        ) {
            let s = group_session(&gid, nonce);
            prop_assert!(valid_session(&s));
            prop_assert_eq!(&session_group_prefix(&s).unwrap()[..], &gid[..SESSION_GROUP_BYTES]);
            prop_assert_eq!(session_of(&[session_codec(&s).unwrap()]), Some(s));
            if let Some(p) = session_group_prefix(&junk) {
                prop_assert!(valid_session(&junk));
                let hex: String = p.iter().map(|b| format!("{b:02x}")).collect();
                prop_assert_eq!(&junk[..16], hex.as_str());
            }
            let _ = session_of(&[junk]);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]
        #[test]
        fn decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..1500)) {
            let _ = Signal::decode(&bytes);
            let _ = AudioPacket::decode(&bytes);
            if bytes.len() >= VIDEO_HEADER_LEN {
                let _ = VideoHeader::decode(&bytes[..VIDEO_HEADER_LEN]);
            }
        }
    }
}
