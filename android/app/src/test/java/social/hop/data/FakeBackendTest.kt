package social.hop.data

import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import social.hop.data.fake.FakeBackend
import social.hop.data.model.HopException
import social.hop.data.model.NodeConfig
import social.hop.data.model.NotificationKind

class FakeBackendTest {
    private val dispatcher = StandardTestDispatcher()
    private val clock = { 1_765_190_000_000L }
    private fun backend(onboarded: Boolean = true) = FakeBackend(clock, dispatcher = dispatcher, startOnboarded = onboarded)

    @Test
    fun createIdentityJoinsDemoNetwork() = runTest(dispatcher) {
        val b = backend(onboarded = false)
        assertFalse(b.hasIdentity())
        val me = b.createIdentity(NodeConfig())
        assertTrue(b.hasIdentity())
        assertTrue(me.isMe)
        assertEquals(0, me.hop)
        assertEquals(6, me.followingCount)
        assertTrue(me.handle.matches(Regex("[a-z]+\\.[a-z2-7]{4}")))
        assertEquals(24, b.exportMnemonic().split(" ").size)
    }

    @Test
    fun deterministicAcrossInstances() = runTest(dispatcher) {
        val a = backend().homeTimeline(20).map { it.id to it.likeCount }
        val b = backend().homeTimeline(20).map { it.id to it.likeCount }
        assertEquals(a, b)
    }

    @Test
    fun restoreGivesBackTheSameIdentity() = runTest(dispatcher) {
        val first = backend()
        val words = first.exportMnemonic()
        val me = first.me()
        val second = backend(onboarded = false)
        val restored = second.restoreIdentity(words, NodeConfig())
        assertEquals(me.feed, restored.feed)
        assertEquals(me.handle, restored.handle)
    }

    @Test
    fun restoreRejectsWrongWordCount() = runTest(dispatcher) {
        try {
            backend(onboarded = false).restoreIdentity("one two three", NodeConfig())
            fail()
        } catch (e: HopException.Invalid) {
            assertTrue(e.message!!.contains("24"))
        }
    }

    @Test
    fun timelinesSplitByHop() = runTest(dispatcher) {
        val b = backend()
        val home = b.homeTimeline(100)
        val network = b.networkTimeline(100)
        assertTrue(home.isNotEmpty() && network.isNotEmpty())
        assertTrue(home.all { (it.repostedBy?.hop ?: it.author.hop) in setOf(0, 1) })
        assertTrue(network.all { (it.repostedBy?.hop ?: it.author.hop) == 2 })
        assertEquals(home.sortedByDescending { it.cursorTs }.map { it.rowKey }, home.map { it.rowKey })
    }

    @Test
    fun paginationHasNoGapsOrDuplicates() = runTest(dispatcher) {
        val b = backend()
        val all = b.homeTimeline(1000).map { it.rowKey }
        val paged = ArrayList<String>()
        var cursor: Long? = null
        while (true) {
            val page = b.homeTimeline(7, cursor)
            if (page.isEmpty()) break
            paged += page.map { it.rowKey }
            cursor = page.last().cursorTs
        }
        assertEquals(all, paged)
    }

    @Test
    fun postLikeReplyRoundTrip() = runTest(dispatcher) {
        val b = backend()
        val post = b.post("Hello from the test")
        assertEquals(post.id, b.homeTimeline(1).first().id)
        b.like(post.id)
        assertEquals(1, b.thread(post.id).post.likeCount)
        assertTrue(b.thread(post.id).post.likedByMe)
        b.unlike(post.id)
        assertEquals(0, b.thread(post.id).post.likeCount)
        val reply = b.post("And a reply", replyTo = post.id)
        val t = b.thread(reply.id)
        assertEquals(post.id, t.ancestors.single().id)
        assertEquals(1, b.thread(post.id).replies.size)
        assertEquals(1, b.thread(post.id).post.replyCount)
    }

    @Test
    fun postLimits() = runTest(dispatcher) {
        val b = backend()
        try { b.post("   "); fail() } catch (_: HopException.Invalid) {}
        try { b.post("x".repeat(501)); fail() } catch (_: HopException.Invalid) {}
        b.post("x".repeat(500))
    }

    @Test
    fun followSuggestionMovesToHopOne() = runTest(dispatcher) {
        val b = backend()
        val s = b.suggestions(10)
        assertTrue(s.isNotEmpty())
        assertTrue(s.all { it.hop == 2 && !it.iFollow })
        val first = s.first()
        b.follow(first.feed)
        assertEquals(1, b.profile(first.feed).hop)
        assertFalse(b.suggestions(10).any { it.feed == first.feed })
    }

    @Test
    fun blockHidesEverywhere() = runTest(dispatcher) {
        val b = backend()
        val maya = b.feedOf("maya")
        b.block(maya)
        assertTrue(b.homeTimeline(200).none { it.author.feed == maya || it.repostedBy?.feed == maya })
        assertTrue(b.profile(maya).blocked)
        b.unblock(maya)
        assertFalse(b.profile(maya).blocked)
    }

    @Test
    fun directMessagesWithinTwoHops() = runTest(dispatcher) {
        val b = backend()
        val kenji = b.feedOf("kenji")
        assertEquals(2, b.profile(kenji).hop)
        b.sendMessage(kenji, "Hi Kenji")
        assertEquals("Hi Kenji", b.messages(kenji, 50).last().text)
        assertTrue(b.conversations().any { it.peer.feed == kenji })
        try {
            b.sendMessage(b.feedOf("rowan"), "out of reach")
            fail()
        } catch (_: HopException.Invalid) {}
    }

    @Test
    fun invitesConnectBothWays() = runTest(dispatcher) {
        val b = backend()
        val own = b.createInvite()
        assertTrue(own.startsWith("hop1."))
        try { b.acceptInvite(own); fail() } catch (_: HopException.Invalid) {}
        try { b.acceptInvite("not an invite"); fail() } catch (_: HopException.Invalid) {}
        val inviter = b.acceptInvite("hop1.abcdefghijklmnopqrstuvwxyz234567")
        assertTrue(inviter.iFollow)
        assertTrue(inviter.followsMe)
        assertTrue(b.notifications(50).any { it.kind == NotificationKind.InviteAccepted && it.actor.feed == inviter.feed })
    }

    @Test
    fun searchFindsPeopleAndPosts() = runTest(dispatcher) {
        val b = backend()
        val r = b.search("maya")
        assertTrue(r.people.any { it.feed == b.feedOf("maya") })
        val posts = b.search("tram").posts
        assertTrue(posts.isNotEmpty())
        assertTrue(b.search("").people.isEmpty())
    }

    @Test
    fun notificationsIncludeWelcomeMention() = runTest(dispatcher) {
        val b = backend()
        val n = b.notifications(50)
        val mention = n.first { it.kind == NotificationKind.Mention }
        assertNotNull(mention.post)
        assertTrue(mention.post!!.text!!.contains(b.me().handle))
        assertTrue(n.any { !it.read })
        b.markNotificationsRead()
        assertTrue(b.notifications(50).all { it.read })
    }

    @Test
    fun deleteLeavesTombstone() = runTest(dispatcher) {
        val b = backend()
        val p = b.post("temporary")
        b.deletePost(p.id)
        assertEquals(null, b.thread(p.id).post.text)
        try { b.deletePost(b.homeTimeline(50).first { !it.author.isMe }.id); fail() } catch (_: HopException.Invalid) {}
    }

    @Test
    fun statusReflectsNetwork() = runTest(dispatcher) {
        val b = backend()
        assertFalse(b.status().online)
        b.start()
        val s = b.status()
        assertTrue(s.online)
        assertTrue(s.peers in 1..8)
        assertEquals(b.me().feed.removePrefix("@"), s.nodeId)
    }
}
