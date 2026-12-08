package social.hop.call

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioFadeTest {
    @Test
    fun fadeOutStartsAtTheLastSampleAndReachesZero() {
        val out = fadeOutFrom(8000, 960)
        assertTrue(out[0] in 7900..8000)
        assertTrue(out.all { it in 0..8000 })
        assertEquals(0, out[4 * FADE_SAMPLES].toInt())
        assertEquals(0, out[959].toInt())
        for (i in 1 until 4 * FADE_SAMPLES) assertTrue(out[i] <= out[i - 1])
    }

    @Test
    fun fadeOutKeepsTheSignOfANegativeTail() {
        val out = fadeOutFrom(-6000, 960)
        assertTrue(out[0] in -6000..-5900)
        assertTrue(out.all { it <= 0 })
    }

    @Test
    fun fadeOutOfSilenceStaysSilent() {
        assertTrue(fadeOutFrom(0, 960).all { it.toInt() == 0 })
    }

    @Test
    fun fadeInRampsFromZeroAndLeavesTheRestAlone() {
        val pcm = ShortArray(960) { 1000 }
        fadeIn(pcm)
        assertEquals(0, pcm[0].toInt())
        assertTrue(pcm[FADE_SAMPLES - 1] in 900..1000)
        for (i in 1 until FADE_SAMPLES) assertTrue(pcm[i] >= pcm[i - 1])
        assertEquals(1000, pcm[FADE_SAMPLES].toInt())
        assertEquals(1000, pcm[959].toInt())
    }

    @Test
    fun fadeInToleratesShortFrames() {
        val pcm = ShortArray(10) { 500 }
        fadeIn(pcm)
        assertEquals(0, pcm[0].toInt())
    }
}
