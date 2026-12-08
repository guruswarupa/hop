package social.hop.call

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.hop.data.HopBackend
import social.hop.data.fake.FakeBackend
import social.hop.data.model.CallState
import social.hop.data.model.CallStats
import social.hop.data.model.CallUpdate
import social.hop.data.model.Group
import social.hop.data.model.HopEvent

/** Several calls at once, scripted by the test: everything else is the demo backend. */
private class ScriptedCalls(private val inner: FakeBackend, var group: Group? = null) : HopBackend by inner {
    private val mine = MutableSharedFlow<HopEvent>(extraBufferCapacity = 64)
    override val events: Flow<HopEvent> = merge(inner.events, mine)
    val started = mutableListOf<Triple<String, Boolean, String?>>()
    val accepted = mutableListOf<String>()
    val declined = mutableListOf<String>()
    val ended = mutableListOf<String>()
    private var n = 0

    override suspend fun groups(): List<Group> = listOfNotNull(group)
    override suspend fun callStart(feed: String, video: Boolean, session: String?): String {
        started += Triple(feed, video, session)
        return "call${n++}"
    }
    override suspend fun callAccept(callId: String, video: Boolean) { accepted += callId }
    override suspend fun callDecline(callId: String) { declined += callId }
    override suspend fun callEnd(callId: String) { ended += callId }
    override suspend fun callSetMuted(callId: String, muted: Boolean) {}
    override suspend fun callSetCamera(callId: String, on: Boolean) {}
    override fun callRequestKeyframe(callId: String) {}
    override suspend fun callStats(callId: String): CallStats = CallStats(20, 0f, 5, 12, 0, true)

    fun update(callId: String, peer: String, state: CallState, session: String?, video: Boolean = false) {
        mine.tryEmit(HopEvent.CallChanged(CallUpdate(callId, peer, state, video, remoteMuted = false, remoteCameraOn = false, session = session)))
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class GroupCallTest {
    private val dispatcher = StandardTestDispatcher()
    private var now = 1_765_190_000_000L
    private val clock = { now }

    private class Rig(val fake: FakeBackend, val b: ScriptedCalls, val m: CallManager, val group: Group, val session: String, val me: String, val others: List<String>)

    private suspend fun TestScope.rig(): Rig {
        val fake = FakeBackend(clock, dispatcher = dispatcher, startOnboarded = true, activityDispatcher = dispatcher)
        val maya = fake.feedOf("maya")
        val theo = fake.feedOf("theo")
        val group = fake.createGroup("Trio", listOf(maya, theo))
        val b = ScriptedCalls(fake, group)
        val m = CallManager(null, b, backgroundScope, clock)
        m.start()
        runCurrent()
        return Rig(fake, b, m, group, group.id.take(24), fake.me().feed, listOf(maya, theo))
    }

    @Test
    fun placingRingsEveryoneInOneSession() = runTest(dispatcher) {
        val r = rig()
        assertTrue(r.m.placeGroup(r.group, video = false).isSuccess)
        runCurrent()
        assertEquals(2, r.b.started.size)
        val session = r.b.started.map { it.third }.toSet().single()!!
        assertEquals("one session for the whole call, naming the group", r.group.id.take(16), session.take(16))
        assertEquals(24, session.length)
        assertEquals(r.others.toSet(), r.b.started.map { it.first }.toSet())
        val s = r.m.state.value!!
        assertTrue(s.isGroup)
        assertEquals("Trio", s.groupName)
        assertEquals(2, s.legs.size)
        assertEquals(CallState.Outgoing, s.state)
    }

    @Test
    fun oneLegAnsweringMakesTheGroupCallActiveAndLeavingKeepsItGoing() = runTest(dispatcher) {
        val r = rig()
        r.m.placeGroup(r.group, false)
        runCurrent()
        val legs = r.m.state.value!!.legs
        val session = r.b.started.first().third!!
        r.b.update(legs[0].callId, legs[0].peer.feed, CallState.Ringing, session)
        r.b.update(legs[1].callId, legs[1].peer.feed, CallState.Ended("declined"), session)
        runCurrent()
        assertEquals(CallState.Ringing, r.m.state.value!!.state)
        r.b.update(legs[0].callId, legs[0].peer.feed, CallState.Active, session)
        runCurrent()
        val active = r.m.state.value!!
        assertEquals(CallState.Active, active.state)
        assertNotNull(active.activeSince)
        assertEquals("the one who declined is gone, the other stays", 1, active.liveLegs.size)
        // The last person leaves: the call is over.
        r.b.update(legs[0].callId, legs[0].peer.feed, CallState.Ended("hangup"), session)
        runCurrent()
        assertTrue(r.m.state.value!!.ended)
    }

    @Test
    fun anInvitationRingsOnceAndAcceptingAnswersEveryLegAndJoinsTheMesh() = runTest(dispatcher) {
        val r = rig()
        val caller = r.others[0]
        val third = r.others[1]
        r.b.update("in1", caller, CallState.Incoming, r.session)
        runCurrent()
        val ringing = r.m.state.value!!
        assertTrue(ringing.ringing && ringing.isGroup)
        assertEquals("Trio", ringing.groupName)
        // The same group call is rung again from the other member: still one ring, now two legs.
        r.b.update("in2", third, CallState.Incoming, r.session)
        runCurrent()
        assertEquals(2, r.m.state.value!!.legs.size)
        assertTrue(r.m.state.value!!.ringing)

        r.m.accept(video = false)
        runCurrent()
        assertEquals(setOf("in1", "in2"), r.b.accepted.toSet())
        assertEquals(CallState.Connecting, r.m.state.value!!.state)
        assertTrue("both legs are already connected, so nobody is dialled", r.b.started.isEmpty())
    }

    @Test
    fun theSmallerFeedDialsTheLargerOneSoEachPairConnectsOnce() = runTest(dispatcher) {
        val r = rig()
        val caller = r.others[0]
        val third = r.others[1]
        r.b.update("in1", caller, CallState.Incoming, r.session)
        runCurrent()
        r.m.accept(video = false)
        runCurrent()
        r.b.update("in1", caller, CallState.Active, r.session)
        runCurrent()
        val dialled = r.b.started.map { it.first }
        if (third > r.me) {
            assertEquals(listOf(third), dialled)
            assertEquals(r.session, r.b.started.single().third)
        } else {
            assertTrue("the larger feed dials us instead", dialled.isEmpty())
        }
    }

    @Test
    fun somebodyDiallingUsWhileWeAreInIsPickedUpAtOnce() = runTest(dispatcher) {
        val r = rig()
        r.m.placeGroup(r.group, false)
        runCurrent()
        val legs = r.m.state.value!!.legs
        val session = r.b.started.first().third!!
        r.b.update(legs[0].callId, legs[0].peer.feed, CallState.Active, session)
        runCurrent()
        // The two others also connect to each other; one of them dials us (a new leg) while we are in.
        r.b.update("extra", legs[1].peer.feed, CallState.Incoming, session)
        runCurrent()
        assertTrue("picked up without ringing", "extra" in r.b.accepted)
        assertFalse(r.m.state.value!!.ringing)
    }

    @Test
    fun decliningTurnsEveryLegAwayAndLaterOffersOfTheSameCallAreRefusedQuietly() = runTest(dispatcher) {
        val r = rig()
        r.b.update("in1", r.others[0], CallState.Incoming, r.session)
        runCurrent()
        r.m.decline()
        runCurrent()
        assertEquals(listOf("in1"), r.b.declined)
        assertTrue(r.m.state.value!!.ended)
        advanceTimeBy(CallManager.ENDED_LINGER_MS + 1)
        runCurrent()
        r.b.update("late", r.others[1], CallState.Incoming, r.session)
        runCurrent()
        assertEquals(listOf("in1", "late"), r.b.declined)
        assertTrue("no ring for it", r.m.state.value == null)
    }

    @Test
    fun hangingUpEndsEveryLeg() = runTest(dispatcher) {
        val r = rig()
        r.m.placeGroup(r.group, false)
        runCurrent()
        val legs = r.m.state.value!!.legs
        legs.forEach { r.b.update(it.callId, it.peer.feed, CallState.Active, r.session) }
        runCurrent()
        r.m.end()
        runCurrent()
        assertEquals(legs.map { it.callId }.toSet(), r.b.ended.toSet())
        assertTrue(r.m.state.value!!.ended)
    }

    @Test
    fun aDifferentCallWhileInAGroupCallIsDeclined() = runTest(dispatcher) {
        val r = rig()
        r.m.placeGroup(r.group, false)
        runCurrent()
        r.b.update("oneToOne", r.others[0], CallState.Incoming, session = null)
        runCurrent()
        assertTrue("oneToOne" in r.b.declined)
        assertTrue(r.m.state.value!!.isGroup)
    }

    @Test
    fun groupsAreLimitedToFourPeople() = runTest(dispatcher) {
        val r = rig()
        val big = r.group.copy(members = r.group.members + r.group.members.map { it.copy(feed = it.feed + "x") } + r.group.members.map { it.copy(feed = it.feed + "y") })
        assertTrue(r.m.placeGroup(big, false).isFailure)
        assertTrue(r.b.started.isEmpty())
    }

    private val outsider = "0f".repeat(32)

    @Test
    fun aLegFromSomeoneOutsideTheGroupIsRefusedWhileInTheCall() = runTest(dispatcher) {
        val r = rig()
        r.m.placeGroup(r.group, false)
        runCurrent()
        val s = r.m.state.value!!
        val legs = s.legs
        r.b.update(legs[0].callId, legs[0].peer.feed, CallState.Active, s.session)
        runCurrent()
        r.b.update("intruder", outsider, CallState.Incoming, s.session)
        runCurrent()
        assertTrue("intruder" in r.b.declined)
        assertFalse("never picked up", "intruder" in r.b.accepted)
        assertTrue(r.m.state.value!!.legs.none { it.callId == "intruder" })
    }

    @Test
    fun anInvitationFromSomeoneOutsideTheGroupDoesNotRing() = runTest(dispatcher) {
        val r = rig()
        r.b.update("x", outsider, CallState.Incoming, r.session)
        runCurrent()
        assertEquals(listOf("x"), r.b.declined)
        assertTrue(r.m.state.value == null)
    }

    @Test
    fun anInvitationForAGroupWeDoNotKnowDoesNotRing() = runTest(dispatcher) {
        val r = rig()
        r.b.group = null
        r.b.update("x", r.others[0], CallState.Incoming, r.session)
        runCurrent()
        assertEquals(listOf("x"), r.b.declined)
        assertTrue(r.m.state.value == null)
    }

    @Test
    fun decliningOneCallDoesNotBlockTheNextCallFromTheSameGroup() = runTest(dispatcher) {
        val r = rig()
        val first = CallManager.newSession(r.group.id)
        r.b.update("in1", r.others[0], CallState.Incoming, first)
        runCurrent()
        r.m.decline()
        runCurrent()
        advanceTimeBy(CallManager.ENDED_LINGER_MS + 1)
        runCurrent()
        val second = CallManager.newSession(r.group.id)
        assertTrue(first != second)
        r.b.update("in2", r.others[0], CallState.Incoming, second)
        runCurrent()
        assertEquals(listOf("in1"), r.b.declined)
        assertTrue("the next call rings", r.m.state.value!!.ringing)
    }
}
