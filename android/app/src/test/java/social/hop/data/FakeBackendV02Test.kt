package social.hop.data

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.async
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import social.hop.data.fake.FakeBackend
import social.hop.data.model.CallMediaListener
import social.hop.data.model.CallState
import social.hop.data.model.HopEvent
import social.hop.data.model.HopException
import social.hop.data.model.ImageInput
import social.hop.data.model.Limits
import social.hop.data.model.NotificationKind
import social.hop.data.model.NotificationPriority

@OptIn(ExperimentalCoroutinesApi::class)
class FakeBackendV02Test {
    private val dispatcher = StandardTestDispatcher()
    private val clock = { 1_765_190_000_000L }
    private fun backend() = FakeBackend(clock, dispatcher = dispatcher, startOnboarded = true, activityDispatcher = dispatcher)

    private val webp = byteArrayOf('R'.code.toByte(), 'I'.code.toByte(), 'F'.code.toByte(), 'F'.code.toByte(), 0, 0, 0, 0, 'W'.code.toByte(), 'E'.code.toByte(), 'B'.code.toByte(), 'P'.code.toByte(), 1, 2, 3)

    @Test
    fun avatarIsCappedAtFourKilobytesAndMustBeAnImage() = runTest(dispatcher) {
        val b = backend()
        b.setAvatar(webp + ByteArray(2000))
        assertEquals(2015, b.me().avatarImage?.size)
        try {
            b.setAvatar(webp + ByteArray(Limits.AVATAR_MAX_BYTES)); fail()
        } catch (e: HopException.Invalid) { assertTrue(e.message!!.contains("4 KB")) }
        try {
            b.setAvatar(ByteArray(100)); fail()
        } catch (e: HopException.Invalid) { }
        b.setAvatar(null)
        assertNull(b.me().avatarImage)
    }

    @Test
    fun profileChangesAreAnnounced() = runTest(dispatcher) {
        val b = backend()
        val event = async { b.events.filterIsInstance<HopEvent.ProfilesChanged>().first() }
        runCurrent()
        b.simulateProfileChange("maya", avatar = webp)
        val e = event.await()
        assertEquals(listOf(b.feedOf("maya")), e.feeds)
        assertNotNull(b.profile(b.feedOf("maya")).avatarImage)
    }

    @Test
    fun postWithImagesKeepsOrderAndChecksLimits() = runTest(dispatcher) {
        val b = backend()
        val img = { n: Int -> ImageInput(webp + ByteArray(n), webp, 640, 480, "image/webp") }
        val post = b.postWithImages("Kiln day", null, null, listOf(img(10), img(20), img(30)))
        assertEquals(3, post.images.size)
        assertTrue(post.images.all { it.available })
        assertNotNull(b.image(post.images[0].hash))
        try {
            b.postWithImages("too many", null, null, List(5) { img(it) }); fail()
        } catch (e: HopException.Invalid) { }
        try {
            b.postWithImages("too big", null, null, listOf(img(Limits.IMAGE_MAX_BYTES))); fail()
        } catch (e: HopException.Invalid) { }
        // Image-only posts are fine.
        assertEquals(1, b.postWithImages("", null, null, listOf(img(5))).images.size)
    }

    @Test
    fun friendsOfFriendsImagesWaitForWifiOrATap() = runTest(dispatcher) {
        val b = backend()
        val far = b.networkTimeline(200).flatMap { p -> p.images.map { p.author.hop to it } }.firstOrNull { it.first == 2 }?.second
        assertNotNull("demo data has a 2-hop image", far)
        b.setNetworkMetered(true)
        b.setAutoDownloadNetwork(true)
        assertNull("metered: no auto download", b.image(far!!.hash))
        b.setNetworkMetered(false)
        assertNotNull("Wi-Fi and auto download on", b.image(far.hash))
        b.setAutoDownloadNetwork(false)
        assertNull(b.image(far.hash))
        val ready = async { b.events.filterIsInstance<HopEvent.ImageReady>().first() }
        runCurrent()
        b.fetchImage(far.hash)
        advanceTimeBy(FakeBackend.FETCH_MS + 1)
        assertEquals(far.hash, ready.await().hash)
        assertNotNull(b.image(far.hash))
    }

    @Test
    fun likesGroupButRepliesStandAlone() = runTest(dispatcher) {
        val b = backend()
        val groups = b.notificationsGrouped(50)
        val likes = groups.filter { it.kind == NotificationKind.Like }
        assertTrue(likes.isNotEmpty())
        assertTrue("likes on one post collapse", likes.any { it.actorCount > 1 })
        assertTrue(likes.all { it.priority == NotificationPriority.Low })
        val replies = groups.filter { it.kind == NotificationKind.Reply }
        assertTrue(replies.all { it.actorCount == 1 && it.priority == NotificationPriority.High })
        assertTrue(groups.zipWithNext().all { (a, c) -> a.ts >= c.ts })
    }

    @Test
    fun groupLifecycle() = runTest(dispatcher) {
        val b = backend()
        val maya = b.feedOf("maya")
        val theo = b.feedOf("theo")
        val g = b.createGroup("Plot 14", listOf(maya))
        assertEquals(2, g.members.size)
        assertEquals(b.me().feed, g.admin)
        b.groupAdd(g.id, listOf(theo))
        b.groupRename(g.id, "Plot fourteen")
        b.sendGroupMessage(g.id, "Seeds on Saturday?")
        val msgs = b.groupMessages(g.id, 50)
        assertTrue(msgs.any { it.event != null && it.event!!.contains("added") })
        assertTrue(msgs.any { it.fromMe && it.text == "Seeds on Saturday?" })
        assertEquals("Plot fourteen", b.groups().first { it.id == g.id }.name)
        b.groupRemove(g.id, listOf(theo))
        assertEquals(2, b.groups().first { it.id == g.id }.members.size)
        b.leaveGroup(g.id)
        assertFalse(b.groups().firstOrNull { it.id == g.id }?.iAmMember ?: false)
        try {
            b.sendGroupMessage(g.id, "hello?"); fail()
        } catch (e: HopException) { }
    }

    @Test
    fun onlyTheAdminChangesAGroup() = runTest(dispatcher) {
        val b = backend()
        val theirs = b.groups().first { it.admin != b.me().feed && it.iAmMember }
        try {
            b.groupRename(theirs.id, "Mine now"); fail()
        } catch (e: HopException.Invalid) { }
    }

    @Test
    fun outgoingCallRingsConnectsAndEnds() = runTest(dispatcher) {
        val b = backend()
        val states = mutableListOf<CallState>()
        val collector = async { b.events.filterIsInstance<HopEvent.CallChanged>().collect { states += it.update.state } }
        runCurrent()
        val id = b.callStart(b.feedOf("maya"), video = false)
        advanceTimeBy(FakeBackend.CALL_RING_MS + FakeBackend.CALL_ANSWER_MS + FakeBackend.CALL_CONNECT_MS + 10)
        runCurrent()
        assertEquals(listOf(CallState.Outgoing, CallState.Ringing, CallState.Connecting, CallState.Active), states)
        b.callSetMuted(id, true)
        assertTrue(b.currentCallMuted())
        b.callEnd(id)
        runCurrent()
        assertTrue(states.last() is CallState.Ended)
        assertNull(b.currentCallId())
        collector.cancel()
    }

    @Test
    fun callsReachTwoHopsAtMost() = runTest(dispatcher) {
        val b = backend()
        val far = b.suggestions(100).firstOrNull { it.hop == null }
        if (far != null) {
            try { b.callStart(far.feed, false); fail() } catch (e: HopException.Invalid) { }
        }
    }

    @Test
    fun loopbackAudioReturnsAfterTheJitterDelay() = runTest(dispatcher) {
        val b = backend()
        val heard = mutableListOf<ShortArray>()
        b.setCallMediaListener(object : CallMediaListener {
            override fun onAudio(callId: String, pcm: ShortArray) { heard += pcm }
            override fun onVideo(callId: String, frame: ByteArray, keyframe: Boolean, tsUs: Long) {}
            override fun onBitrateHint(callId: String, kbps: Int) {}
        })
        val id = b.simulateIncomingCall("theo")
        b.callAccept(id, video = false)
        advanceTimeBy(FakeBackend.CALL_CONNECT_MS + 10)
        runCurrent()
        repeat(FakeBackend.LOOPBACK_FRAMES + 3) { b.callSendAudio(id, ShortArray(960) { 1000 }) }
        assertEquals(3, heard.size)
        assertEquals(500.toShort(), heard[0][0])
        b.callEnd(id)
        advanceUntilIdle()
    }

    @Test
    fun unansweredIncomingCallIsMissed() = runTest(dispatcher) {
        val b = backend()
        val ended = async { b.events.filterIsInstance<HopEvent.CallChanged>().first { it.update.state is CallState.Ended } }
        runCurrent()
        b.simulateIncomingCall("maya", video = true)
        advanceTimeBy(FakeBackend.CALL_RING_TIMEOUT_MS + 10)
        assertEquals("missed", (ended.await().update.state as CallState.Ended).reason)
    }
}
