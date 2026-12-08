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

    @Test
    fun silenceGetsAFloorOfInaudibleNoise() {
        val pcm = ShortArray(960)
        keepAmpAwake(pcm)
        assertTrue(pcm.any { it.toInt() != 0 })
        assertTrue(pcm.all { it in -1..1 })
    }

    @Test
    fun framesWithSignalAreLeftAlone() {
        val pcm = ShortArray(960).also { it[500] = 3 }
        val copy = pcm.copyOf()
        keepAmpAwake(pcm)
        assertTrue(pcm.contentEquals(copy))
    }

    private fun sine(amp: Int, n: Int = 960, hz: Double = 200.0) = ShortArray(n) { (amp * Math.sin(2 * Math.PI * hz * it / 48000)).toInt().toShort() }

    @Test
    fun limiterLeavesNormalSpeechUntouched() {
        val limiter = PeakLimiter()
        val pcm = sine(6000)
        val copy = pcm.copyOf()
        limiter.process(pcm)
        assertTrue(pcm.contentEquals(copy))
    }

    @Test
    fun limiterKeepsHotPeaksBelowTheCeiling() {
        val limiter = PeakLimiter(threshold = 12_000)
        repeat(5) {
            val pcm = sine(32_000)
            limiter.process(pcm)
            // After the first millisecond of ramp, nothing exceeds the threshold (plus rounding).
            assertTrue(pcm.drop(48).all { Math.abs(it.toInt()) <= 12_050 })
            assertTrue(pcm.all { Math.abs(it.toInt()) <= 32_000 })
        }
    }

    @Test
    fun limiterReleasesAfterTheLoudPartPasses() {
        val limiter = PeakLimiter()
        limiter.process(sine(32_000))
        var last = ShortArray(0)
        repeat(100) { last = sine(6000).also { limiter.process(it) } } // 2 s of normal speech
        assertTrue(last.maxOf { Math.abs(it.toInt()) } >= 5_900)
    }

    @Test
    fun onlyPausesCountAsQuiet() {
        assertTrue(isQuiet(ShortArray(960)))
        assertTrue(isQuiet(ShortArray(960).also { keepAmpAwake(it) }))
        assertTrue(isQuiet(sine(400)))
        assertTrue(!isQuiet(sine(6000)))
        assertTrue(!isQuiet(ShortArray(960).also { it[700] = -2000 }))
    }
}
