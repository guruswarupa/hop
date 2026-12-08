package social.hop.data.model

/*
 * App-side mirrors of the records in docs/ARCHITECTURE.md (HopNode API).
 * They are plain immutable Kotlin types so the UI never depends on uniffi.
 */

/** A feed id string: "@" + lowercase base32 of the ed25519 public key. */
typealias FeedId = String

/** A message id string: "%" + base32 of the blake3 hash. */
typealias MsgId = String

data class NodeConfig(
    val pubs: List<String> = emptyList(),
    val relayMode: Boolean = false,
)

data class Profile(
    val feed: FeedId,
    val handle: String,
    val generatedName: String,
    val displayName: String?,
    val bio: String?,
    /** 32 bytes: blake3("hop-avatar" || pubkey). Drives the procedural avatar. */
    val avatarSeed: ByteArray,
    /** 0 = me, 1 = I follow, 2 = they follow. Null when outside the replication set. */
    val hop: Int?,
    val followingCount: Int,
    val followersCount: Int,
    val postsCount: Int,
    val isMe: Boolean,
    val iFollow: Boolean,
    val followsMe: Boolean,
    val blocked: Boolean,
) {
    /** What to show as the person's name. */
    val name: String get() = displayName?.takeIf { it.isNotBlank() } ?: generatedName

    val atHandle: String get() = "@$handle"

    /** Within the replication set, so DMs are possible. */
    val reachable: Boolean get() = hop != null && hop <= 2 && !blocked

    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is Profile) return false
        return feed == other.feed && handle == other.handle && generatedName == other.generatedName &&
            displayName == other.displayName && bio == other.bio &&
            avatarSeed.contentEquals(other.avatarSeed) && hop == other.hop &&
            followingCount == other.followingCount && followersCount == other.followersCount &&
            postsCount == other.postsCount && isMe == other.isMe && iFollow == other.iFollow &&
            followsMe == other.followsMe && blocked == other.blocked
    }

    override fun hashCode(): Int {
        var result = feed.hashCode()
        result = 31 * result + (displayName?.hashCode() ?: 0)
        result = 31 * result + (bio?.hashCode() ?: 0)
        result = 31 * result + avatarSeed.contentHashCode()
        result = 31 * result + (hop ?: -1)
        result = 31 * result + followingCount
        result = 31 * result + followersCount
        result = 31 * result + postsCount
        result = 31 * result + iFollow.hashCode()
        result = 31 * result + followsMe.hashCode()
        result = 31 * result + blocked.hashCode()
        return result
    }
}

data class QuotedPost(
    val id: MsgId,
    val author: Profile,
    /** Null when the post was deleted (tombstone). */
    val text: String?,
    val ts: Long,
)

data class Post(
    val id: MsgId,
    val author: Profile,
    /** Null when the post was deleted (tombstone). */
    val text: String?,
    val ts: Long,
    val replyTo: MsgId?,
    val replyToHandle: String?,
    val quote: QuotedPost?,
    val replyCount: Int,
    val likeCount: Int,
    val repostCount: Int,
    val likedByMe: Boolean,
    val repostedByMe: Boolean,
    /** Set when this entry appears in a timeline because someone reposted it. */
    val repostedBy: Profile?,
    /** When [repostedBy] is set: the time of the repost. */
    val repostTs: Long? = null,
    /**
     * The core's paging key for the list this row came from (`PostView.sort_ts`):
     * `min(ts, received_at)` for posts, the repost time for reposts, the like time
     * in a likes list. Null (fake data) falls back to [repostTs] or [ts].
     */
    val sortTs: Long? = null,
) {
    /** Pagination cursor: pass the smallest value of a page as `beforeTs`. */
    val cursorTs: Long get() = sortTs ?: repostTs ?: ts

    val deleted: Boolean get() = text == null

    /** Unique per timeline row: the same post can appear once as itself and once as a repost. */
    val rowKey: String get() = repostedBy?.let { "$id/r/${it.feed}" } ?: id
}

data class Thread(
    val ancestors: List<Post>,
    val post: Post,
    val replies: List<Post>,
)

data class SearchResults(
    val people: List<Profile>,
    val posts: List<Post>,
)

enum class NotificationKind { Like, Reply, Repost, Mention, Follow, Quote, InviteAccepted }

data class Notification(
    val id: String,
    val kind: NotificationKind,
    val actor: Profile,
    val post: Post?,
    val ts: Long,
    val read: Boolean,
)

data class Conversation(
    val peer: Profile,
    val lastText: String,
    val lastTs: Long,
    val unread: Int,
)

data class ChatMessage(
    val id: String,
    val fromMe: Boolean,
    val text: String,
    val ts: Long,
)

data class NodeStatus(
    val online: Boolean,
    val peers: Int,
    val feeds: Int,
    val messages: Long,
    val nodeId: String,
    val relayUrl: String?,
)

sealed interface HopEvent {
    data object TimelineChanged : HopEvent
    data object NotificationsChanged : HopEvent
    data class MessagesChanged(val withFeed: FeedId) : HopEvent
    data object StatusChanged : HopEvent
}

/** Mirrors `HopError` from the core. */
sealed class HopException(message: String) : Exception(message) {
    class Invalid(message: String) : HopException(message)
    class NotFound(message: String = "Not found") : HopException(message)
    class Network(message: String) : HopException(message)
    class Storage(message: String) : HopException(message)
    class Crypto(message: String) : HopException(message)
    /** The native core is not bundled in this build. */
    class Unavailable(message: String) : HopException(message)
}

object Limits {
    const val POST_MAX_CHARS = 500
    const val DM_MAX_CHARS = 2000
    const val DISPLAY_NAME_MAX = 50
    const val BIO_MAX = 160
}
