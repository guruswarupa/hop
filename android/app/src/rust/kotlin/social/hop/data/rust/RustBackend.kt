package social.hop.data.rust

import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import social.hop.data.HopBackend
import social.hop.data.InviteCodes
import social.hop.data.model.ChatMessage
import social.hop.data.model.Conversation
import social.hop.data.model.FeedId
import social.hop.data.model.HopEvent
import social.hop.data.model.HopException
import social.hop.data.model.MsgId
import social.hop.data.model.NodeConfig
import social.hop.data.model.NodeStatus
import social.hop.data.model.Notification
import social.hop.data.model.NotificationKind
import social.hop.data.model.Post
import social.hop.data.model.Profile
import social.hop.data.model.QuotedPost
import social.hop.data.model.SearchResults
import social.hop.data.model.Thread
import uniffi.hop.ChatMessageView
import uniffi.hop.ConversationView
import uniffi.hop.HopListener
import uniffi.hop.HopNode
import uniffi.hop.NotificationView
import uniffi.hop.PostView
import uniffi.hop.ProfileView
import uniffi.hop.ThreadView
import uniffi.hop.HopEvent as CoreEvent
import uniffi.hop.HopException as CoreException
import uniffi.hop.NodeConfig as CoreConfig
import uniffi.hop.NodeStatus as CoreStatus
import uniffi.hop.NotificationKind as CoreKind
import uniffi.hop.QuotedPost as CoreQuoted
import uniffi.hop.SearchResults as CoreResults

/**
 * [HopBackend] over the uniffi `HopNode` from hop-core.
 *
 * Every HopNode call blocks (the node runs its own tokio runtime), so each one
 * hops to [io]. Core errors become the app's [HopException]s, and a missing
 * native library becomes [HopException.Unavailable] instead of a crash.
 */
class RustBackend(
    private val dataDir: File,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : HopBackend {

    @Volatile private var node: HopNode? = null
    private val openLock = Mutex()

    private val _events = MutableSharedFlow<HopEvent>(extraBufferCapacity = 64, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    override val events: Flow<HopEvent> = _events.asSharedFlow()

    private val listener = object : HopListener {
        override fun onEvent(event: CoreEvent) {
            _events.tryEmit(event.toApp())
        }
    }

    // ---- lifecycle -------------------------------------------------------

    override suspend fun hasIdentity(): Boolean = withContext(io) {
        try {
            uniffi.hop.hasIdentity(dataDir.path)
        } catch (e: UnsatisfiedLinkError) {
            // Without the native library nothing can be opened anyway; fall back to the file check.
            File(dataDir, IDENTITY_FILE).isFile
        }
    }

    override suspend fun createIdentity(config: NodeConfig): Profile =
        openWith { HopNode.open(dataDir.path, config.toCore()) }

    override suspend fun open(config: NodeConfig): Profile =
        openWith { HopNode.open(dataDir.path, config.toCore()) }

    override suspend fun restoreIdentity(mnemonic: String, config: NodeConfig): Profile {
        val words = mnemonic.trim().lowercase().split(Regex("\\s+")).joinToString(" ")
        return openWith(replace = true) { HopNode.restore(dataDir.path, words, config.toCore()) }
    }

    private suspend fun openWith(replace: Boolean = false, open: () -> HopNode): Profile = openLock.withLock {
        withContext(io) {
            guard {
                val current = node
                if (current != null && !replace) return@guard current.me().toApp()
                if (current != null) {
                    runCatching { current.stop() }
                    current.close()
                    node = null
                }
                dataDir.mkdirs()
                val opened = open()
                opened.setListener(listener)
                node = opened
                opened.me().toApp()
            }
        }
    }

    /** Stops networking and releases the node (tests; the app keeps one node per process). */
    suspend fun close() = openLock.withLock {
        withContext(io) {
            node?.let { n ->
                runCatching { n.stop() }
                n.close()
            }
            node = null
        }
    }

    override suspend fun start() = call { start() }
    override suspend fun stop() = call { stop() }
    override suspend fun me(): Profile = call { me().toApp() }
    override suspend fun exportMnemonic(): String = call { exportMnemonic() }

    // ---- writing ---------------------------------------------------------

    override suspend fun post(text: String, replyTo: MsgId?, quote: MsgId?): Post = call { post(text, replyTo, quote).toApp() }
    override suspend fun like(id: MsgId) = call { like(id) }
    override suspend fun unlike(id: MsgId) = call { unlike(id) }
    override suspend fun repost(id: MsgId) = call { repost(id) }
    override suspend fun deletePost(id: MsgId) = call { deletePost(id) }
    override suspend fun follow(feed: FeedId) = call { follow(feed) }
    override suspend fun unfollow(feed: FeedId) = call { unfollow(feed) }
    override suspend fun block(feed: FeedId) = call { block(feed) }
    override suspend fun unblock(feed: FeedId) = call { unblock(feed) }
    override suspend fun setProfile(displayName: String?, bio: String?) = call { setProfile(displayName, bio) }

    // ---- reading ---------------------------------------------------------

    override suspend fun homeTimeline(limit: Int, beforeTs: Long?): List<Post> =
        call { homeTimeline(limit.u(), beforeTs).map { it.toApp() } }

    override suspend fun networkTimeline(limit: Int, beforeTs: Long?): List<Post> =
        call { networkTimeline(limit.u(), beforeTs).map { it.toApp() } }

    override suspend fun thread(id: MsgId): Thread = call { thread(id).toApp() }
    override suspend fun profile(feed: FeedId): Profile = call { profile(feed).toApp() }

    override suspend fun postsBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> =
        call { postsBy(feed, limit.u(), beforeTs).map { it.toApp() } }

    override suspend fun repliesBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> =
        call { repliesBy(feed, limit.u(), beforeTs).map { it.toApp() } }

    override suspend fun likesBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> =
        call { likesBy(feed, limit.u(), beforeTs).map { it.toApp() } }

    override suspend fun following(feed: FeedId): List<Profile> = call { following(feed).map { it.toApp() } }
    override suspend fun followers(feed: FeedId): List<Profile> = call { followers(feed).map { it.toApp() } }
    override suspend fun suggestions(limit: Int): List<Profile> = call { suggestions(limit.u()).map { it.toApp() } }
    override suspend fun search(query: String): SearchResults = call { search(query).toApp() }

    override suspend fun notifications(limit: Int): List<Notification> = call { notifications(limit.u()).map { it.toApp() } }
    override suspend fun markNotificationsRead() = call { markNotificationsRead() }

    override suspend fun conversations(): List<Conversation> = call { conversations().map { it.toApp() } }

    override suspend fun messages(withFeed: FeedId, limit: Int): List<ChatMessage> =
        call { messages(withFeed, limit.u()).map { it.toApp() } }

    override suspend fun sendMessage(toFeed: FeedId, text: String): ChatMessage = call { sendMessage(toFeed, text).toApp() }

    override suspend fun createInvite(): String = call { createInvite() }
    override suspend fun acceptInvite(code: String): Profile = call { acceptInvite(InviteCodes.normalize(code)).toApp() }
    override suspend fun status(): NodeStatus = call { status().toApp() }

    // ---- plumbing --------------------------------------------------------

    private suspend fun <T> call(block: HopNode.() -> T): T = withContext(io) {
        val n = node ?: throw HopException.Unavailable("Hop hasn't started yet.")
        guard { n.block() }
    }

    private inline fun <T> guard(block: () -> T): T = try {
        block()
    } catch (e: CoreException) {
        throw e.toApp()
    } catch (e: UnsatisfiedLinkError) {
        throw HopException.Unavailable("The Hop core library isn't installed for this device.")
    }

    private companion object {
        /** Written by hop-core next to its database; its presence means an identity exists. */
        const val IDENTITY_FILE = "identity.key"
    }
}

// ---- mapping: core records -> app models -----------------------------------

private fun Int.u(): UInt = coerceAtLeast(0).toUInt()

private fun NodeConfig.toCore() = CoreConfig(pubs = pubs, relayMode = relayMode)

internal fun CoreException.toApp(): HopException = when (this) {
    is CoreException.Invalid -> HopException.Invalid(msg)
    is CoreException.NotFound -> HopException.NotFound()
    is CoreException.Network -> HopException.Network(msg)
    is CoreException.Storage -> HopException.Storage(msg)
    is CoreException.Crypto -> HopException.Crypto(msg)
}

internal fun CoreEvent.toApp(): HopEvent = when (this) {
    is CoreEvent.TimelineChanged -> HopEvent.TimelineChanged
    is CoreEvent.NotificationsChanged -> HopEvent.NotificationsChanged
    is CoreEvent.MessagesChanged -> HopEvent.MessagesChanged(withFeed)
    is CoreEvent.StatusChanged -> HopEvent.StatusChanged
}

internal fun ProfileView.toApp() = Profile(
    feed = feed,
    handle = handle,
    generatedName = generatedName,
    displayName = displayName,
    bio = bio,
    avatarSeed = avatarSeed,
    hop = hop?.toInt(),
    followingCount = followingCount.toInt(),
    followersCount = followersCount.toInt(),
    postsCount = postsCount.toInt(),
    isMe = isMe,
    iFollow = iFollow,
    followsMe = followsMe,
    blocked = blocked,
)

internal fun CoreQuoted.toApp() = QuotedPost(id = id, author = author.toApp(), text = text, ts = ts)

internal fun PostView.toApp() = Post(
    id = id,
    author = author.toApp(),
    text = text,
    ts = ts,
    replyTo = replyTo,
    replyToHandle = replyToHandle,
    quote = quote?.toApp(),
    replyCount = replyCount.toInt(),
    likeCount = likeCount.toInt(),
    repostCount = repostCount.toInt(),
    likedByMe = likedByMe,
    repostedByMe = repostedByMe,
    repostedBy = repostedBy?.toApp(),
    repostTs = repostTs,
    sortTs = sortTs,
)

internal fun ThreadView.toApp() = Thread(
    ancestors = ancestors.map { it.toApp() },
    post = post.toApp(),
    replies = replies.map { it.toApp() },
)

internal fun CoreResults.toApp() = SearchResults(people = people.map { it.toApp() }, posts = posts.map { it.toApp() })

internal fun CoreKind.toApp(): NotificationKind = when (this) {
    CoreKind.LIKE -> NotificationKind.Like
    CoreKind.REPLY -> NotificationKind.Reply
    CoreKind.REPOST -> NotificationKind.Repost
    CoreKind.MENTION -> NotificationKind.Mention
    CoreKind.FOLLOW -> NotificationKind.Follow
    CoreKind.QUOTE -> NotificationKind.Quote
    CoreKind.INVITE_ACCEPTED -> NotificationKind.InviteAccepted
}

internal fun NotificationView.toApp() = Notification(
    id = id,
    kind = kind.toApp(),
    actor = actor.toApp(),
    post = post?.toApp(),
    ts = ts,
    read = read,
)

internal fun ConversationView.toApp() = Conversation(peer = peer.toApp(), lastText = lastText, lastTs = lastTs, unread = unread.toInt())

internal fun ChatMessageView.toApp() = ChatMessage(id = id, fromMe = fromMe, text = text, ts = ts)

internal fun CoreStatus.toApp() = NodeStatus(
    online = online,
    peers = peers.toInt(),
    feeds = feeds.toInt(),
    messages = messages.toLong(),
    nodeId = nodeId,
    relayUrl = relayUrl,
)
