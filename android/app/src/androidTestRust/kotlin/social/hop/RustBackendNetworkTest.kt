package social.hop

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import social.hop.data.model.NodeConfig
import social.hop.data.model.NotificationKind
import social.hop.data.rust.HopAndroid
import social.hop.data.rust.RustBackend

/**
 * Two real hop-core nodes in this process, each with its own identity, store and
 * iroh endpoint, talking over the device's network (relays, discovery or the LAN).
 * Exercises the RustBackend mapping end to end: invite, follow, post, like, reply,
 * notifications, DMs, profile edits, restart persistence.
 */
@RunWith(AndroidJUnit4::class)
class RustBackendNetworkTest {

    private val root = File(
        InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
        "rust-e2e-" + UUID.randomUUID().toString().take(8),
    )
    private val opened = mutableListOf<RustBackend>()
    private val config = NodeConfig(pubs = emptyList(), relayMode = true)

    private fun backend(name: String): RustBackend {
        HopAndroid.init(InstrumentationRegistry.getInstrumentation().targetContext)
        return RustBackend(File(root, name)).also { opened += it }
    }

    @After
    fun tearDown() = runBlocking {
        opened.forEach { runCatching { it.close() } }
        root.deleteRecursively()
        Unit
    }

    private suspend fun eventually(what: String, timeoutMs: Long = 90_000, check: suspend () -> Boolean) {
        val ok = withTimeoutOrNull(timeoutMs) {
            while (!runCatching { check() }.getOrDefault(false)) delay(500)
            true
        }
        assertTrue("timed out waiting for: $what", ok == true)
    }

    @Test
    fun twoNodesInviteFollowPostReplyLikeAndMessage() = runBlocking {
        val a = backend("a")
        val b = backend("b")
        assertFalse(a.hasIdentity())
        val meA = a.createIdentity(config)
        val meB = b.createIdentity(config)
        assertTrue(a.hasIdentity())
        a.start()
        b.start()

        val code = a.createInvite()
        assertTrue(code.startsWith("hop1."))
        // A whole shared message works, not just the bare code.
        val inviter = b.acceptInvite("Join me on Hop!\n\n$code")
        assertEquals(meA.feed, inviter.feed)
        eventually("A follows B back") { a.me().followingCount == 1 && b.me().followersCount == 1 }
        eventually("B sees A follows them") { b.profile(meA.feed).followsMe }

        val post = a.post("Hello from node A")
        eventually("B's home shows A's post") { b.homeTimeline(20).any { it.id == post.id } }

        b.like(post.id)
        val reply = b.post("Reply from node B", replyTo = post.id)
        eventually("A gets the like notification") { a.notifications(20).any { it.kind == NotificationKind.Like } }
        eventually("A sees the reply in the thread") { a.thread(post.id).replies.any { it.id == reply.id } }
        eventually("like count reaches A") { a.thread(post.id).post.likeCount == 1 }

        a.sendMessage(meB.feed, "psst, B")
        eventually("B receives the DM") { b.messages(meA.feed, 20).any { it.text == "psst, B" && !it.fromMe } }
        b.sendMessage(meA.feed, "hi A")
        eventually("A receives the reply DM") { a.messages(meB.feed, 20).any { it.text == "hi A" && !it.fromMe } }
        assertTrue(a.conversations().any { it.peer.feed == meB.feed })

        b.setProfile("Bee", "testing")
        eventually("A sees B's new name") { a.profile(meB.feed).displayName == "Bee" }

        // Paging cursors from the core walk the whole timeline exactly once.
        repeat(5) { a.post("filler $it"); delay(3) }
        val first = a.homeTimeline(3)
        val rest = a.homeTimeline(50, first.minOf { it.cursorTs })
        val ids = (first + rest).map { it.rowKey }
        assertEquals(ids.size, ids.toSet().size)
        assertEquals(a.homeTimeline(50).size, ids.size)
    }

    @Test
    fun identityAndPostsSurviveRestart() = runBlocking {
        val dir = "persist"
        val first = backend(dir)
        val me = first.createIdentity(config)
        val post = first.post("kept across restarts")
        first.close()

        val second = backend(dir)
        assertTrue(second.hasIdentity())
        val again = second.open(config)
        assertEquals(me.feed, again.feed)
        assertTrue(second.postsBy(me.feed, 10).any { it.id == post.id })
        assertEquals(me.feed, second.status().nodeId)
    }
}
