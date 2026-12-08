//! Records, enums and errors exported over uniffi. Names are binding (see
//! docs/ARCHITECTURE.md).

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum HopError {
    #[error("invalid: {msg}")]
    Invalid { msg: String },
    #[error("not found")]
    NotFound,
    #[error("network: {msg}")]
    Network { msg: String },
    #[error("storage: {msg}")]
    Storage { msg: String },
    #[error("crypto: {msg}")]
    Crypto { msg: String },
}

impl HopError {
    pub fn invalid(m: impl Into<String>) -> Self {
        HopError::Invalid { msg: m.into() }
    }
}

impl From<hop_store::StoreError> for HopError {
    fn from(e: hop_store::StoreError) -> Self {
        match e {
            hop_store::StoreError::Invalid(p) => p.into(),
            hop_store::StoreError::NotFound => HopError::NotFound,
            other => HopError::Storage {
                msg: other.to_string(),
            },
        }
    }
}

impl From<hop_proto::ProtoError> for HopError {
    fn from(e: hop_proto::ProtoError) -> Self {
        match e {
            hop_proto::ProtoError::Crypto(m) => HopError::Crypto { msg: m },
            hop_proto::ProtoError::BadSignature | hop_proto::ProtoError::BadKey => {
                HopError::Crypto { msg: e.to_string() }
            }
            other => HopError::Invalid {
                msg: other.to_string(),
            },
        }
    }
}

impl From<std::io::Error> for HopError {
    fn from(e: std::io::Error) -> Self {
        HopError::Storage { msg: e.to_string() }
    }
}

/// `pubs`: invite codes of pub servers to use as sync peers/caches.
/// `relay_mode`: "full relay" (charging + Wi-Fi): more connections, serves more.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct NodeConfig {
    pub pubs: Vec<String>,
    pub relay_mode: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileView {
    pub feed: String,
    pub handle: String,
    pub generated_name: String,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    #[cfg_attr(feature = "serde", serde(serialize_with = "b64::bytes"))]
    pub avatar_seed: Vec<u8>,
    pub hop: Option<u8>,
    pub following_count: u32,
    pub followers_count: u32,
    pub posts_count: u32,
    pub is_me: bool,
    pub i_follow: bool,
    pub follows_me: bool,
    pub blocked: bool,
    /// Latest profile photo (WebP/JPEG/PNG, ≤ 4 KiB); `None` = use the
    /// generated avatar.
    #[cfg_attr(feature = "serde", serde(serialize_with = "b64::opt_bytes"))]
    pub avatar_image: Option<Vec<u8>>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuotedPost {
    pub id: String,
    pub author: ProfileView,
    pub text: Option<String>,
    pub ts: i64,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PostView {
    pub id: String,
    pub author: ProfileView,
    /// `None` if deleted.
    pub text: Option<String>,
    pub ts: i64,
    pub reply_to: Option<String>,
    pub reply_to_handle: Option<String>,
    pub quote: Option<QuotedPost>,
    pub reply_count: u32,
    pub like_count: u32,
    pub repost_count: u32,
    pub liked_by_me: bool,
    pub reposted_by_me: bool,
    /// Set when shown as a repost in a timeline.
    pub reposted_by: Option<ProfileView>,
    /// When `reposted_by` reposted it (only set together with `reposted_by`).
    pub repost_ts: Option<i64>,
    /// Paging cursor of the list this view came from: pass the smallest
    /// `sort_ts` of a page as `before_ts` to get the next page. Timelines and
    /// `posts_by`/`replies_by` sort by `min(ts, received_at)` (or the repost's),
    /// `likes_by` by the time of the like.
    pub sort_ts: i64,
    /// Attached images (0..4).
    pub images: Vec<ImageView>,
    /// For replies: the parent post, if held locally and visible.
    pub parent: Option<QuotedPost>,
    /// For replies: id of the thread's root post.
    pub root: Option<String>,
}

/// An image attached to a post. `hash` is the lowercase hex blake3 of the
/// full image; `available` means `image(hash)` returns it right now.
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImageView {
    pub hash: String,
    pub width: u16,
    pub height: u16,
    #[cfg_attr(feature = "serde", serde(serialize_with = "b64::bytes"))]
    pub preview: Vec<u8>,
    pub available: bool,
}

/// An image to attach to a new post. `data`: WebP (or JPEG/PNG), long edge
/// ≤ 1280 px, ≤ 200 KiB. `preview`: ≤ 32 px long edge, ≤ 1200 bytes.
/// `mime`: "image/webp", "image/jpeg" or "image/png".
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImageInput {
    #[cfg_attr(feature = "serde", serde(serialize_with = "b64::bytes"))]
    pub data: Vec<u8>,
    #[cfg_attr(feature = "serde", serde(serialize_with = "b64::bytes"))]
    pub preview: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub mime: String,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageUsage {
    /// The feed database on disk.
    pub feeds_bytes: u64,
    /// All image blobs (mine and cached).
    pub images_bytes: u64,
    /// My own images (pinned, never evicted).
    pub own_images_bytes: u64,
    /// Cache limit for other people's images.
    pub limit_bytes: u64,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplySummary {
    /// Direct replies held locally (not deleted, not blocked).
    pub count: u32,
    /// Authors of the most recent replies, newest first, distinct, ≤ 3.
    pub recent_authors: Vec<ProfileView>,
    /// Time of the newest reply (0 if none).
    pub last_ts: i64,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThreadView {
    pub ancestors: Vec<PostView>,
    pub post: PostView,
    pub replies: Vec<PostView>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchResults {
    pub people: Vec<ProfileView>,
    pub posts: Vec<PostView>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotificationKind {
    Like,
    Reply,
    Repost,
    Mention,
    Follow,
    Quote,
    InviteAccepted,
    /// Someone added me to a group chat.
    GroupMessage,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotificationPriority {
    /// Reply, mention, quote.
    High,
    /// Follow, invite accepted, added to a group.
    Medium,
    /// Like, repost.
    Low,
}

impl NotificationKind {
    pub fn priority(self) -> NotificationPriority {
        match self {
            NotificationKind::Reply | NotificationKind::Mention | NotificationKind::Quote => {
                NotificationPriority::High
            }
            NotificationKind::Follow
            | NotificationKind::InviteAccepted
            | NotificationKind::GroupMessage => NotificationPriority::Medium,
            NotificationKind::Like | NotificationKind::Repost => NotificationPriority::Low,
        }
    }
}

impl From<hop_store::NotifKind> for NotificationKind {
    fn from(k: hop_store::NotifKind) -> Self {
        use hop_store::NotifKind as K;
        match k {
            K::Like => NotificationKind::Like,
            K::Reply => NotificationKind::Reply,
            K::Repost => NotificationKind::Repost,
            K::Mention => NotificationKind::Mention,
            K::Follow => NotificationKind::Follow,
            K::Quote => NotificationKind::Quote,
            K::InviteAccepted => NotificationKind::InviteAccepted,
            K::GroupMessage => NotificationKind::GroupMessage,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationView {
    pub id: String,
    pub kind: NotificationKind,
    pub actor: ProfileView,
    pub post: Option<PostView>,
    pub ts: i64,
    pub read: bool,
    pub priority: NotificationPriority,
}

/// Like/Repost/Follow notifications on the same target within 24 h, folded
/// into one row ("Maya and 4 others liked your post"). High-priority kinds
/// are never grouped (one group per notification).
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationGroup {
    /// Stable id: the id of the group's newest notification.
    pub id: String,
    pub kind: NotificationKind,
    pub priority: NotificationPriority,
    /// Most recent first, ≤ 5.
    pub actors: Vec<ProfileView>,
    /// Distinct actors in the group.
    pub actor_count: u32,
    pub post: Option<PostView>,
    /// Time of the newest notification in the group.
    pub ts: i64,
    /// True when every notification in the group is read.
    pub read: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupView {
    /// 32 lowercase hex chars.
    pub id: String,
    pub name: String,
    /// Current members (admin first).
    pub members: Vec<ProfileView>,
    /// Feed id of the admin (creator).
    pub admin: String,
    pub last_text: Option<String>,
    pub last_ts: Option<i64>,
    pub unread: u32,
    pub i_am_member: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupMessageView {
    pub id: String,
    pub author: ProfileView,
    pub from_me: bool,
    /// Set for chat messages.
    pub text: Option<String>,
    /// Set for membership events, e.g. "Maya added Kenji".
    pub event: Option<String>,
    pub ts: i64,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CallState {
    Outgoing,
    Ringing,
    Incoming,
    Connecting,
    Active,
    /// `reason`: "hangup", "ended", "declined", "busy", "no answer", "missed",
    /// "unreachable", "refused", "connection lost".
    Ended {
        reason: String,
    },
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CallStats {
    pub rtt_ms: u32,
    /// Audio packets lost (after the last second), percent.
    pub loss_pct: f32,
    pub jitter_ms: f32,
    /// Receive rates over the last second.
    pub audio_kbps: u32,
    pub video_kbps: u32,
    /// True when the media path is direct (hole-punched), false via a relay.
    pub direct: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ConversationView {
    pub peer: ProfileView,
    pub last_text: String,
    pub last_ts: i64,
    pub unread: u32,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatMessageView {
    pub id: String,
    pub from_me: bool,
    pub text: String,
    pub ts: i64,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NodeStatus {
    pub online: bool,
    pub peers: u32,
    pub feeds: u32,
    pub messages: u64,
    pub node_id: String,
    pub relay_url: Option<String>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HopEvent {
    TimelineChanged,
    NotificationsChanged,
    MessagesChanged {
        with_feed: String,
    },
    StatusChanged,
    /// Newer profiles (name, bio or photo) of these feeds were ingested.
    ProfilesChanged {
        feeds: Vec<String>,
    },
    /// The image is now available through `image(hash)`.
    ImageReady {
        hash: String,
    },
    GroupsChanged {
        group_id: String,
    },
    CallState {
        call_id: String,
        peer: String,
        state: CallState,
        video: bool,
        remote_muted: bool,
        remote_camera_on: bool,
        /// The group call this call is one leg of (24 hex characters), if any.
        session: Option<String>,
    },
}

#[uniffi::export(callback_interface)]
pub trait HopListener: Send + Sync {
    fn on_event(&self, event: HopEvent);
}

/// Receives call media. Called from a dedicated thread per call.
#[uniffi::export(callback_interface)]
pub trait CallMediaListener: Send + Sync {
    /// 960 samples (20 ms, 48 kHz mono) of decoded audio, every 20 ms.
    fn on_audio(&self, call_id: String, pcm: Vec<i16>);
    /// One encoded H.264 access unit from the peer, in order.
    fn on_video(&self, call_id: String, frame: Vec<u8>, keyframe: bool, ts_us: i64);
    /// Suggested video encoder bitrate (300–1200 kbps).
    fn on_bitrate_hint(&self, call_id: String, kbps: u32);
    /// Produce a keyframe as soon as possible (peer lost sync, or frames
    /// were dropped under congestion).
    fn on_keyframe_request(&self, call_id: String);
}

/// Byte fields (avatars, image previews) serialize as base64 text, not as arrays of numbers,
/// so the desktop app can use them directly in `data:` URLs.
#[cfg(feature = "serde")]
pub(crate) mod b64 {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(b: &[u8]) -> String {
        let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            out.push(T[(n >> 18) as usize & 63] as char);
            out.push(T[(n >> 12) as usize & 63] as char);
            out.push(if c.len() > 1 {
                T[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if c.len() > 2 {
                T[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    pub fn bytes<S: serde::Serializer>(b: &Vec<u8>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&encode(b))
    }

    pub fn opt_bytes<S: serde::Serializer>(b: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match b {
            Some(b) => s.serialize_str(&encode(b)),
            None => s.serialize_none(),
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn matches_the_standard_alphabet_and_padding() {
            assert_eq!(super::encode(b""), "");
            assert_eq!(super::encode(b"f"), "Zg==");
            assert_eq!(super::encode(b"fo"), "Zm8=");
            assert_eq!(super::encode(b"foo"), "Zm9v");
            assert_eq!(super::encode(b"foob"), "Zm9vYg==");
            assert_eq!(super::encode(&[0xff, 0xfe, 0xfd]), "//79");
        }
    }
}
