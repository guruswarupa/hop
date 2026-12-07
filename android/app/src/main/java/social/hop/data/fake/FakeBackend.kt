package social.hop.data.fake

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.hop.data.HopBackend
import social.hop.data.hopLength
import social.hop.data.model.ChatMessage
import social.hop.data.model.Conversation
import social.hop.data.model.FeedId
import social.hop.data.model.HopEvent
import social.hop.data.model.HopException
import social.hop.data.model.Limits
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

/**
 * A complete in-memory Hop node. Used for previews, tests and the debug-only demo
 * mode. Everything is deterministic given the [clock]; with [simulateActivity]
 * friends react to your posts and answer your messages a moment later.
 */
class FakeBackend(
    private val clock: () -> Long = System::currentTimeMillis,
    private val simulateActivity: Boolean = false,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
    /** Start with an identity already joined to the demo network. */
    startOnboarded: Boolean = false,
) : HopBackend {

    // ---- State ----------------------------------------------------------------

    private class UserRec(
        val feed: FeedId,
        val key: ByteArray,
        val generatedName: String,
        val handle: String,
        var displayName: String?,
        var bio: String?,
    )

    private class PostRec(
        val id: MsgId,
        val author: FeedId,
        var text: String?,
        val ts: Long,
        val replyTo: MsgId?,
        val quote: MsgId?,
    )

    private class RepostRec(val by: FeedId, val target: MsgId, val ts: Long)
    private class LikeRec(val by: FeedId, val target: MsgId, val ts: Long)
    private class NotifRec(
        val id: String,
        val kind: NotificationKind,
        val actor: FeedId,
        val post: MsgId?,
        val ts: Long,
        var read: Boolean = false,
    )

    private class ChatRec(val id: String, val fromMe: Boolean, val text: String, val ts: Long)

    private val lock = Any()
    private val users = LinkedHashMap<FeedId, UserRec>()
    private val slugs = HashMap<String, FeedId>()
    private val follows = HashMap<FeedId, MutableSet<FeedId>>()
    private val blocked = HashSet<FeedId>()
    private val posts = ArrayList<PostRec>()
    private val postsById = HashMap<MsgId, PostRec>()
    private val reposts = ArrayList<RepostRec>()
    private val likes = ArrayList<LikeRec>()
    private val notifs = ArrayList<NotifRec>()
    private val chats = LinkedHashMap<FeedId, MutableList<ChatRec>>()
    private val unreadChats = HashMap<FeedId, Int>()
    private var me: FeedId? = null
    private var mnemonic: String? = null
    private var online = false
    private var counter = 0
    private var identities = 0
    private var invites = 0

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val _events = MutableSharedFlow<HopEvent>(extraBufferCapacity = 64)
    override val events: Flow<HopEvent> = _events.asSharedFlow()

    private val baseTs: Long = clock()

    init {
        seedNetwork()
        if (startOnboarded) {
            synchronized(lock) { createIdentityLocked() }
        }
    }

    private fun seedNetwork() {
        for (u in DemoData.users) {
            val key = FakeIds.sha256("hop-demo-key:${u.slug}")
            val generated = FakeIds.generatedName(key)
            val feed = FakeIds.feedId(key)
            users[feed] = UserRec(feed, key, generated, FakeIds.handle(generated, key), u.displayName, u.bio)
            slugs[u.slug] = feed
            follows[feed] = linkedSetOf()
        }
        for ((from, tos) in DemoData.follows) {
            follows.getValue(feed(from)).addAll(tos.map(::feed))
        }
        for (p in DemoData.posts) {
            addPost(
                PostRec(
                    id = FakeIds.msgId("seed:${p.key}"),
                    author = feed(p.author),
                    text = p.text,
                    ts = baseTs - p.minutesAgo * MINUTE,
                    replyTo = p.replyTo?.let { FakeIds.msgId("seed:$it") },
                    quote = p.quote?.let { FakeIds.msgId("seed:$it") },
                ),
            )
        }
        for (r in DemoData.reposts) {
            reposts += RepostRec(feed(r.by), FakeIds.msgId("seed:${r.post}"), baseTs - r.minutesAgo * MINUTE)
        }
        // Deterministic likes: each post is liked by a stable subset of the author's neighbourhood.
        val all = users.keys.toList()
        for ((i, p) in posts.withIndex()) {
            for ((j, u) in all.withIndex()) {
                if (u == p.author) continue
                if ((i * 7 + j * 13 + p.text!!.length) % 5 == 0) {
                    likes += LikeRec(u, p.id, p.ts + (j + 1) * MINUTE)
                }
            }
        }
    }

    private fun feed(slug: String): FeedId = slugs.getValue(slug)

    private fun addPost(p: PostRec) {
        posts += p
        postsById[p.id] = p
    }

    // ---- Identity -------------------------------------------------------------

    private fun createIdentityLocked(words: String? = null): Profile {
        val phrase = words ?: run {
            identities++
            val seed = FakeIds.sha256("hop-demo-identity:$identities")
            (0 until 24).joinToString(" ") { i ->
                FakeIds.mnemonicWords[(seed[i].toInt() and 0xFF) % FakeIds.mnemonicWords.size]
            }
        }
        val key = FakeIds.sha256("hop-demo-mnemonic:$phrase")
        val generated = FakeIds.generatedName(key)
        val myFeed = FakeIds.feedId(key)
        users[myFeed] = UserRec(myFeed, key, generated, FakeIds.handle(generated, key), null, null)
        follows[myFeed] = linkedSetOf()
        me = myFeed
        mnemonic = phrase
        joinDemoNetwork(myFeed)
        return profileLocked(myFeed)
    }

    /** The demo network adopts a new identity: follows both ways, a welcome, a few DMs. */
    private fun joinDemoNetwork(myFeed: FeedId) {
        follows.getValue(myFeed).addAll(DemoData.myFollows.map(::feed))
        for ((i, slug) in DemoData.followMe.withIndex()) {
            follows.getValue(feed(slug)).add(myFeed)
            notifs += NotifRec(nextId("n"), NotificationKind.Follow, feed(slug), null, baseTs - (40 + i * 25) * MINUTE)
        }
        val myHandle = users.getValue(myFeed).handle
        val welcome = PostRec(
            nextId("p"), feed("theo"),
            "Say hello to @$myHandle, who just joined through Maya's invite. Their posts reach you the moment one of us syncs.",
            baseTs - 3 * MINUTE, null, null,
        )
        addPost(welcome)
        notifs += NotifRec(nextId("n"), NotificationKind.Mention, feed("theo"), welcome.id, welcome.ts)
        notifs += NotifRec(nextId("n"), NotificationKind.InviteAccepted, feed("maya"), null, baseTs - 120 * MINUTE, read = true)
        for ((slug, lines) in DemoData.conversations) {
            val peer = feed(slug)
            val list = chats.getOrPut(peer) { mutableListOf() }
            for ((i, line) in lines.withIndex()) {
                val ts = baseTs - (lines.size - i) * 7 * MINUTE - DemoData.conversations.indexOfFirst { it.first == slug } * 50 * MINUTE
                list += ChatRec(nextId("dm"), line.first, line.second, ts)
            }
            if (!lines.last().first) unreadChats[peer] = 1
        }
    }

    private fun nextId(prefix: String): String = FakeIds.msgId("$prefix:${++counter}")

    private fun requireMe(): FeedId = me ?: throw HopException.Invalid("No identity yet")

    override suspend fun hasIdentity(): Boolean = io { me != null }

    override suspend fun createIdentity(config: NodeConfig): Profile = io {
        if (me != null) throw HopException.Invalid("An identity already exists on this device")
        createIdentityLocked()
    }

    override suspend fun open(config: NodeConfig): Profile = io { profileLocked(requireMe()) }

    override suspend fun restoreIdentity(mnemonic: String, config: NodeConfig): Profile = io {
        val words = mnemonic.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
        if (words.size != 24) throw HopException.Invalid("Backup phrases have 24 words. This one has ${words.size}.")
        if (words.any { w -> !w.all { it in 'a'..'z' } }) throw HopException.Invalid("Backup words contain only letters")
        if (me != null) throw HopException.Invalid("An identity already exists on this device")
        createIdentityLocked(words.joinToString(" "))
    }

    override suspend fun start() {
        io { online = true }
        emit(HopEvent.StatusChanged)
    }

    override suspend fun stop() {
        io { online = false }
        emit(HopEvent.StatusChanged)
    }

    override suspend fun me(): Profile = io { profileLocked(requireMe()) }

    override suspend fun exportMnemonic(): String = io { requireMe(); mnemonic!! }

    // ---- Writing ----------------------------------------------------------------

    override suspend fun post(text: String, replyTo: MsgId?, quote: MsgId?): Post {
        val trimmed = text.trim()
        val created = io {
            val author = requireMe()
            if (trimmed.isEmpty()) throw HopException.Invalid("Write something first")
            if (trimmed.hopLength() > Limits.POST_MAX_CHARS) {
                throw HopException.Invalid("Posts are limited to ${Limits.POST_MAX_CHARS} characters")
            }
            replyTo?.let { if (it !in postsById) throw HopException.NotFound("The post you're replying to isn't here") }
            quote?.let { if (it !in postsById) throw HopException.NotFound("The quoted post isn't here") }
            val rec = PostRec(nextId("p"), author, trimmed, clock(), replyTo, quote)
            addPost(rec)
            postLocked(rec, null)
        }
        emit(HopEvent.TimelineChanged)
        if (simulateActivity) simulateReactions(created)
        return created
    }

    override suspend fun like(id: MsgId) {
        io {
            val m = requireMe()
            if (id !in postsById) throw HopException.NotFound()
            if (likes.none { it.by == m && it.target == id }) likes += LikeRec(m, id, clock())
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun unlike(id: MsgId) {
        io {
            val m = requireMe()
            likes.removeAll { it.by == m && it.target == id }
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun repost(id: MsgId) {
        io {
            val m = requireMe()
            if (id !in postsById) throw HopException.NotFound()
            // Toggle: reposting twice undoes it, as in the app's UI.
            if (!reposts.removeAll { it.by == m && it.target == id }) reposts += RepostRec(m, id, clock())
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun deletePost(id: MsgId) {
        io {
            val p = postsById[id] ?: throw HopException.NotFound()
            if (p.author != requireMe()) throw HopException.Invalid("You can only delete your own posts")
            p.text = null
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun follow(feed: FeedId) {
        io {
            val m = requireMe()
            if (feed == m) throw HopException.Invalid("You can't follow yourself")
            if (feed !in users) throw HopException.NotFound()
            blocked.remove(feed)
            follows.getValue(m).add(feed)
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun unfollow(feed: FeedId) {
        io { follows.getValue(requireMe()).remove(feed) }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun block(feed: FeedId) {
        io {
            val m = requireMe()
            if (feed == m) throw HopException.Invalid("You can't block yourself")
            follows.getValue(m).remove(feed)
            blocked.add(feed)
        }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun unblock(feed: FeedId) {
        io { blocked.remove(feed) }
        emit(HopEvent.TimelineChanged)
    }

    override suspend fun setProfile(displayName: String?, bio: String?) {
        io {
            val u = users.getValue(requireMe())
            u.displayName = displayName?.trim()?.take(Limits.DISPLAY_NAME_MAX)?.ifEmpty { null }
            u.bio = bio?.trim()?.take(Limits.BIO_MAX)?.ifEmpty { null }
        }
        emit(HopEvent.TimelineChanged)
    }

    // ---- Graph ---------------------------------------------------------------------

    private fun hopOf(feed: FeedId): Int? {
        val m = me ?: return null
        if (feed == m) return 0
        if (feed in blocked) return null
        val one = follows.getValue(m)
        if (feed in one) return 1
        if (one.any { f -> f !in blocked && feed in follows.getValue(f) }) return 2
        return null
    }

    private fun visible(feed: FeedId): Boolean = feed !in blocked && hopOf(feed) != null

    private fun profileLocked(feed: FeedId): Profile {
        val u = users[feed] ?: throw HopException.NotFound("Unknown feed")
        val m = me
        return Profile(
            feed = feed,
            handle = u.handle,
            generatedName = u.generatedName,
            displayName = u.displayName,
            bio = u.bio,
            avatarSeed = FakeIds.avatarSeed(u.key),
            hop = hopOf(feed),
            followingCount = follows.getValue(feed).size,
            followersCount = follows.count { (_, set) -> feed in set },
            postsCount = posts.count { it.author == feed && it.text != null },
            isMe = feed == m,
            iFollow = m != null && feed in follows.getValue(m),
            followsMe = m != null && m in follows.getValue(feed),
            blocked = feed in blocked,
        )
    }

    private fun postLocked(p: PostRec, repostedBy: FeedId?, repostTs: Long? = null): Post {
        val m = me
        val quoted = p.quote?.let { postsById[it] }?.let { q ->
            QuotedPost(q.id, profileLocked(q.author), q.text, q.ts)
        }
        return Post(
            id = p.id,
            author = profileLocked(p.author),
            text = p.text,
            ts = p.ts,
            replyTo = p.replyTo,
            replyToHandle = p.replyTo?.let { postsById[it] }?.let { users.getValue(it.author).handle },
            quote = quoted,
            replyCount = posts.count { it.replyTo == p.id && it.text != null && it.author !in blocked },
            likeCount = likes.count { it.target == p.id && it.by !in blocked },
            repostCount = reposts.count { it.target == p.id && it.by !in blocked },
            likedByMe = m != null && likes.any { it.by == m && it.target == p.id },
            repostedByMe = m != null && reposts.any { it.by == m && it.target == p.id },
            repostedBy = repostedBy?.let { profileLocked(it) },
            repostTs = repostTs,
        )
    }

    private class Row(val post: PostRec, val by: FeedId?, val ts: Long)

    private fun timeline(limit: Int, beforeTs: Long?, include: (FeedId) -> Boolean): List<Post> {
        val rows = ArrayList<Row>()
        posts.filter { include(it.author) && it.text != null }.mapTo(rows) { Row(it, null, it.ts) }
        reposts.filter { include(it.by) }.forEach { r ->
            postsById[r.target]?.takeIf { it.text != null && it.author !in blocked }?.let { rows += Row(it, r.by, r.ts) }
        }
        return rows.asSequence()
            .filter { beforeTs == null || it.ts < beforeTs }
            .sortedByDescending { it.ts }
            .take(limit)
            .map { postLocked(it.post, it.by, if (it.by != null) it.ts else null) }
            .toList()
    }

    // ---- Reading -------------------------------------------------------------------

    override suspend fun homeTimeline(limit: Int, beforeTs: Long?): List<Post> = io {
        requireMe()
        timeline(limit, beforeTs) { hopOf(it).let { h -> h == 0 || h == 1 } }
    }

    override suspend fun networkTimeline(limit: Int, beforeTs: Long?): List<Post> = io {
        requireMe()
        timeline(limit, beforeTs) { hopOf(it) == 2 }
    }

    override suspend fun thread(id: MsgId): Thread = io {
        val p = postsById[id] ?: throw HopException.NotFound("This post hasn't reached your phone")
        val ancestors = ArrayList<Post>()
        var cursor = p.replyTo?.let { postsById[it] }
        var guard = 0
        while (cursor != null && guard++ < 64) {
            ancestors.add(0, postLocked(cursor, null))
            cursor = cursor.replyTo?.let { postsById[it] }
        }
        val replies = posts.filter { it.replyTo == id && it.author !in blocked }
            .sortedBy { it.ts }
            .map { postLocked(it, null) }
        Thread(ancestors, postLocked(p, null), replies)
    }

    override suspend fun profile(feed: FeedId): Profile = io { profileLocked(feed) }

    override suspend fun postsBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> = io {
        val rows = ArrayList<Row>()
        posts.filter { it.author == feed && it.replyTo == null && it.text != null }.mapTo(rows) { Row(it, null, it.ts) }
        reposts.filter { it.by == feed }.forEach { r -> postsById[r.target]?.let { rows += Row(it, feed, r.ts) } }
        rows.asSequence()
            .filter { beforeTs == null || it.ts < beforeTs }
            .sortedByDescending { it.ts }
            .take(limit)
            .map { postLocked(it.post, it.by, if (it.by != null) it.ts else null) }
            .toList()
    }

    override suspend fun repliesBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> = io {
        posts.asSequence()
            .filter { it.author == feed && it.replyTo != null && it.text != null }
            .filter { beforeTs == null || it.ts < beforeTs }
            .sortedByDescending { it.ts }
            .take(limit)
            .map { postLocked(it, null) }
            .toList()
    }

    override suspend fun likesBy(feed: FeedId, limit: Int, beforeTs: Long?): List<Post> = io {
        likes.asSequence()
            .filter { it.by == feed }
            .filter { beforeTs == null || it.ts < beforeTs }
            .sortedByDescending { it.ts }
            .mapNotNull { l -> postsById[l.target]?.takeIf { it.text != null && it.author !in blocked } }
            .take(limit)
            .map { postLocked(it, null) }
            .toList()
    }

    override suspend fun following(feed: FeedId): List<Profile> = io {
        follows.getValue(feed).filter { it !in blocked }.map(::profileLocked)
    }

    override suspend fun followers(feed: FeedId): List<Profile> = io {
        follows.filter { (f, set) -> feed in set && f !in blocked }.keys.map(::profileLocked)
    }

    override suspend fun suggestions(limit: Int): List<Profile> = io {
        val m = requireMe()
        val mine = follows.getValue(m)
        users.keys
            .filter { hopOf(it) == 2 }
            .map { f -> f to mine.count { mf -> f in follows.getValue(mf) } }
            .sortedWith(compareByDescending<Pair<FeedId, Int>> { it.second }.thenBy { users.getValue(it.first).handle })
            .take(limit)
            .map { profileLocked(it.first) }
    }

    /** How many of the people I follow also follow [feed]. */
    suspend fun mutuals(feed: FeedId): Int = io {
        val m = requireMe()
        follows.getValue(m).count { feed in follows.getValue(it) }
    }

    override suspend fun search(query: String): SearchResults = io {
        val q = query.trim().removePrefix("@").lowercase()
        if (q.isEmpty()) return@io SearchResults(emptyList(), emptyList())
        val people = users.values
            .filter { visible(it.feed) }
            .filter { u ->
                u.handle.contains(q) || u.generatedName.lowercase().contains(q) ||
                    (u.displayName?.lowercase()?.contains(q) == true) || (u.bio?.lowercase()?.contains(q) == true)
            }
            .sortedBy { hopOf(it.feed) ?: 9 }
            .map { profileLocked(it.feed) }
        val found = posts.asSequence()
            .filter { it.text?.lowercase()?.contains(q) == true && visible(it.author) }
            .sortedByDescending { it.ts }
            .take(40)
            .map { postLocked(it, null) }
            .toList()
        SearchResults(people, found)
    }

    override suspend fun notifications(limit: Int): List<Notification> = io {
        requireMe()
        notifs.asSequence()
            .filter { it.actor !in blocked }
            .sortedByDescending { it.ts }
            .take(limit)
            .map { n ->
                Notification(n.id, n.kind, profileLocked(n.actor), n.post?.let { postsById[it] }?.let { postLocked(it, null) }, n.ts, n.read)
            }
            .toList()
    }

    override suspend fun markNotificationsRead() {
        io { notifs.forEach { it.read = true } }
        emit(HopEvent.NotificationsChanged)
    }

    // ---- Messages --------------------------------------------------------------------

    override suspend fun conversations(): List<Conversation> = io {
        requireMe()
        chats.filter { (peer, list) -> list.isNotEmpty() && peer !in blocked }
            .map { (peer, list) ->
                val last = list.maxBy { it.ts }
                Conversation(profileLocked(peer), last.text, last.ts, unreadChats[peer] ?: 0)
            }
            .sortedByDescending { it.lastTs }
    }

    override suspend fun messages(withFeed: FeedId, limit: Int): List<ChatMessage> {
        val result = io {
            requireMe()
            unreadChats.remove(withFeed)
            (chats[withFeed] ?: emptyList<ChatRec>())
                .sortedBy { it.ts }
                .takeLast(limit)
                .map { ChatMessage(it.id, it.fromMe, it.text, it.ts) }
        }
        return result
    }

    override suspend fun sendMessage(toFeed: FeedId, text: String): ChatMessage {
        val msg = io {
            requireMe()
            val trimmed = text.trim()
            if (trimmed.isEmpty()) throw HopException.Invalid("Write something first")
            if (trimmed.hopLength() > Limits.DM_MAX_CHARS) throw HopException.Invalid("Messages are limited to ${Limits.DM_MAX_CHARS} characters")
            val hop = hopOf(toFeed)
            if (hop == null || hop == 0) throw HopException.Invalid("You can message people up to two hops away")
            val rec = ChatRec(nextId("dm"), true, trimmed, clock())
            chats.getOrPut(toFeed) { mutableListOf() } += rec
            ChatMessage(rec.id, true, rec.text, rec.ts)
        }
        emit(HopEvent.MessagesChanged(toFeed))
        if (simulateActivity) simulateDmReply(toFeed)
        return msg
    }

    // ---- Invites & status ------------------------------------------------------------

    override suspend fun createInvite(): String = io {
        val m = requireMe()
        invites++
        "hop1." + FakeIds.base32(FakeIds.sha256("invite:$m:$invites")).take(48)
    }

    override suspend fun acceptInvite(code: String): Profile {
        val inviter = io {
            val m = requireMe()
            val c = code.trim().removePrefix("https://hop.invalid/i#")
            if (!c.startsWith("hop1.") || c.length < 20) {
                throw HopException.Invalid("That doesn't look like a Hop invite. Codes start with hop1.")
            }
            val payload = c.removePrefix("hop1.")
            if (payload.any { it !in "abcdefghijklmnopqrstuvwxyz234567" }) {
                throw HopException.Invalid("This invite code is damaged. Try copying it again.")
            }
            for (i in 1..invites) {
                if (c == "hop1." + FakeIds.base32(FakeIds.sha256("invite:$m:$i")).take(48)) {
                    throw HopException.Invalid("That's your own invite. Send it to a friend.")
                }
            }
            val candidates = DemoData.outsiders.map(::feed)
            val pick = candidates.firstOrNull { it !in follows.getValue(m) } ?: candidates.first()
            follows.getValue(m).add(pick)
            follows.getValue(pick).add(m)
            blocked.remove(pick)
            notifs += NotifRec(nextId("n"), NotificationKind.InviteAccepted, pick, null, clock())
            profileLocked(pick)
        }
        emit(HopEvent.TimelineChanged)
        emit(HopEvent.NotificationsChanged)
        return inviter
    }

    override suspend fun status(): NodeStatus = io {
        val m = requireMe()
        val set = users.keys.filter { hopOf(it) != null }
        NodeStatus(
            online = online,
            peers = if (online) follows.getValue(m).count { it !in blocked }.coerceAtMost(8) else 0,
            feeds = set.size,
            messages = (posts.count { it.author in set } + likes.size + reposts.size).toLong(),
            nodeId = m.removePrefix("@"),
            relayUrl = if (online) "https://relay.demo.hop.invalid" else null,
        )
    }

    // ---- Simulation -------------------------------------------------------------------

    private fun simulateReactions(post: Post) {
        scope.launch {
            delay(2_500)
            val m = me ?: return@launch
            val friend = synchronized(lock) {
                follows.getValue(m).firstOrNull { it !in blocked && m in follows.getValue(it) }
            } ?: return@launch
            synchronized(lock) {
                likes += LikeRec(friend, post.id, clock())
                notifs += NotifRec(nextId("n"), NotificationKind.Like, friend, post.id, clock())
            }
            _events.tryEmit(HopEvent.TimelineChanged)
            _events.tryEmit(HopEvent.NotificationsChanged)
            if (post.replyTo != null) return@launch
            delay(3_000)
            synchronized(lock) {
                val reply = PostRec(nextId("p"), friend, "Got this one a few seconds after you posted it. Hello from two phones over.", clock(), post.id, null)
                addPost(reply)
                notifs += NotifRec(nextId("n"), NotificationKind.Reply, friend, reply.id, clock())
            }
            _events.tryEmit(HopEvent.TimelineChanged)
            _events.tryEmit(HopEvent.NotificationsChanged)
        }
    }

    private fun simulateDmReply(peer: FeedId) {
        scope.launch {
            delay(2_000)
            synchronized(lock) {
                chats.getOrPut(peer) { mutableListOf() } += ChatRec(nextId("dm"), false, "Got it. Talk soon.", clock())
                unreadChats[peer] = (unreadChats[peer] ?: 0) + 1
            }
            _events.tryEmit(HopEvent.MessagesChanged(peer))
        }
    }

    // ---- Plumbing ------------------------------------------------------------------------

    private suspend fun <T> io(block: () -> T): T = withContext(dispatcher) { synchronized(lock) { block() } }

    private fun emit(event: HopEvent) {
        _events.tryEmit(event)
    }

    /** Test hook: the demo slug's feed id. */
    fun feedOf(slug: String): FeedId = slugs.getValue(slug)

    private companion object {
        const val MINUTE = 60_000L
    }
}
