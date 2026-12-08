package social.hop.call

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LegMixerTest {
    private fun frame(v: Int) = ShortArray(960) { v.toShort() }

    /** Introduces both legs and leaves every queue empty. */
    private fun LegMixer.prime(out: MutableList<ShortArray>) {
        push("a", frame(1))
        push("b", frame(1))
        push("a", frame(1))
        out.clear()
    }

    @Test
    fun oneLegPassesStraightThrough() {
        val out = mutableListOf<ShortArray>()
        val m = LegMixer { out += it }
        m.push("a", frame(100))
        assertEquals(1, out.size)
        assertEquals(100, out[0][0].toInt())
    }

    @Test
    fun twoLegsAreSummedOneFrameEach() {
        val out = mutableListOf<ShortArray>()
        val m = LegMixer { out += it }
        m.push("a", frame(100)) // alone so far: straight through
        assertEquals(1, out.size)
        m.push("b", frame(30)) // b is known now; a has nothing waiting
        assertEquals(1, out.size)
        m.push("a", frame(100)) // both have a frame: one mixed frame
        assertEquals(2, out.size)
        assertEquals(130, out[1][0].toInt())
    }

    @Test
    fun loudSumsAreClippedNotWrapped() {
        val out = mutableListOf<ShortArray>()
        val m = LegMixer { out += it }
        m.prime(out)
        m.push("a", frame(30000)); m.push("b", frame(30000))
        assertEquals(32767, out.single()[0].toInt())
        m.push("a", frame(-30000)); m.push("b", frame(-30000))
        assertEquals(-32768, out.last()[0].toInt())
    }

    @Test
    fun aStalledLegDoesNotHoldTheOthersUp() {
        val out = mutableListOf<ShortArray>()
        val m = LegMixer { out += it }
        m.prime(out)
        // b goes quiet; a keeps delivering. After 3 frames a goes out alone.
        repeat(2) { m.push("a", frame(10)) }
        assertTrue(out.isEmpty())
        m.push("a", frame(10))
        assertTrue(out.isNotEmpty())
        assertEquals(10, out[0][0].toInt())
    }

    @Test
    fun removingALegReleasesWhatWasWaitingOnIt() {
        val out = mutableListOf<ShortArray>()
        val m = LegMixer { out += it }
        m.prime(out)
        m.push("a", frame(7))
        assertTrue(out.isEmpty())
        m.remove("b")
        assertEquals(1, out.size)
        assertEquals(7, out[0][0].toInt())
        assertEquals(setOf("a"), m.legs())
    }
}
