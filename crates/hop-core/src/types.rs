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
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct NodeConfig {
    pub pubs: Vec<String>,
    pub relay_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileView {
    pub feed: String,
    pub handle: String,
    pub generated_name: String,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub avatar_seed: Vec<u8>,
    pub hop: Option<u8>,
    pub following_count: u32,
    pub followers_count: u32,
    pub posts_count: u32,
    pub is_me: bool,
    pub i_follow: bool,
    pub follows_me: bool,
    pub blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuotedPost {
    pub id: String,
    pub author: ProfileView,
    pub text: Option<String>,
    pub ts: i64,
}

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
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThreadView {
    pub ancestors: Vec<PostView>,
    pub post: PostView,
    pub replies: Vec<PostView>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchResults {
    pub people: Vec<ProfileView>,
    pub posts: Vec<PostView>,
}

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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NotificationView {
    pub id: String,
    pub kind: NotificationKind,
    pub actor: ProfileView,
    pub post: Option<PostView>,
    pub ts: i64,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ConversationView {
    pub peer: ProfileView,
    pub last_text: String,
    pub last_ts: i64,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatMessageView {
    pub id: String,
    pub from_me: bool,
    pub text: String,
    pub ts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NodeStatus {
    pub online: bool,
    pub peers: u32,
    pub feeds: u32,
    pub messages: u64,
    pub node_id: String,
    pub relay_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HopEvent {
    TimelineChanged,
    NotificationsChanged,
    MessagesChanged { with_feed: String },
    StatusChanged,
}

#[uniffi::export(callback_interface)]
pub trait HopListener: Send + Sync {
    fn on_event(&self, event: HopEvent);
}
