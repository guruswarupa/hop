package social.hop.data

import kotlinx.coroutines.flow.Flow
import social.hop.data.model.ChatMessage
import social.hop.data.model.Conversation
import social.hop.data.model.FeedId
import social.hop.data.model.HopEvent
import social.hop.data.model.MsgId
import social.hop.data.model.NodeConfig
import social.hop.data.model.NodeStatus
import social.hop.data.model.Notification
import social.hop.data.model.Post
import social.hop.data.model.Profile
import social.hop.data.model.SearchResults
import social.hop.data.model.Thread

/**
 * Everything the app needs from a Hop node. Mirrors the `HopNode` uniffi API in
 * docs/ARCHITECTURE.md one to one, plus the identity lifecycle that the core
 * expresses as `HopNode.open` / `HopNode.restore`.
 *
 * Every call suspends and implementations run blocking work on Dispatchers.IO.
 * Failures are thrown as [social.hop.data.model.HopException].
 */
interface HopBackend {

    /** Node events: timeline, notifications, messages, status. Hot, never completes. */
    val events: Flow<HopEvent>

    // ---- Identity lifecycle -------------------------------------------------

    /** True if an identity exists on this device (the node can be opened). */
    suspend fun hasIdentity(): Boolean

    /** `HopNode.open` on an empty data dir: creates a new key pair. */
    suspend fun createIdentity(config: NodeConfig): Profile

    /** `HopNode.open` on an existing data dir. */
    suspend fun open(config: NodeConfig): Profile

    /** `HopNode.restore`: rebuilds the identity from 24 BIP39 words. */
    suspend fun restoreIdentity(mnemonic: String, config: NodeConfig): Profile

    /** `start()`: begin networking. */
    suspend fun start()

    /** `stop()`: stop networking (the store stays open). */
    suspend fun stop()

    suspend fun me(): Profile

    suspend fun exportMnemonic(): String

    // ---- Writing ------------------------------------------------------------

    suspend fun post(text: String, replyTo: MsgId? = null, quote: MsgId? = null): Post
    suspend fun like(id: MsgId)
    suspend fun unlike(id: MsgId)
    suspend fun repost(id: MsgId)
    suspend fun deletePost(id: MsgId)
    suspend fun follow(feed: FeedId)
    suspend fun unfollow(feed: FeedId)
    suspend fun block(feed: FeedId)
    suspend fun unblock(feed: FeedId)
    suspend fun setProfile(displayName: String?, bio: String?)

    // ---- Reading ------------------------------------------------------------

    /** Hops 0..1, including reposts. Newest first; page with [beforeTs]. */
    suspend fun homeTimeline(limit: Int, beforeTs: Long? = null): List<Post>

    /** Hop 2 only ("friends of friends"). */
    suspend fun networkTimeline(limit: Int, beforeTs: Long? = null): List<Post>

    suspend fun thread(id: MsgId): Thread
    suspend fun profile(feed: FeedId): Profile
    suspend fun postsBy(feed: FeedId, limit: Int, beforeTs: Long? = null): List<Post>
    suspend fun repliesBy(feed: FeedId, limit: Int, beforeTs: Long? = null): List<Post>
    suspend fun likesBy(feed: FeedId, limit: Int, beforeTs: Long? = null): List<Post>
    suspend fun following(feed: FeedId): List<Profile>
    suspend fun followers(feed: FeedId): List<Profile>

    /** Hop 2, not followed, ranked by mutuals. */
    suspend fun suggestions(limit: Int): List<Profile>
    suspend fun search(query: String): SearchResults
    suspend fun notifications(limit: Int): List<Notification>
    suspend fun markNotificationsRead()

    // ---- Private messages -----------------------------------------------------

    suspend fun conversations(): List<Conversation>
    suspend fun messages(withFeed: FeedId, limit: Int): List<ChatMessage>
    suspend fun sendMessage(toFeed: FeedId, text: String): ChatMessage

    // ---- Invites and status -------------------------------------------------

    suspend fun createInvite(): String

    /** Returns the inviter. Both sides follow each other. */
    suspend fun acceptInvite(code: String): Profile

    suspend fun status(): NodeStatus
}

/** Number of user-perceived characters, as counted against the 500 limit. */
fun String.hopLength(): Int = codePointCount(0, length)
