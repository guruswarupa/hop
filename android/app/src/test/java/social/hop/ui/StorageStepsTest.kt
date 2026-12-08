package social.hop.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import social.hop.data.AppSettings
import social.hop.ui.settings.CacheSteps

class StorageStepsTest {
    @Test
    fun cacheStepsSpanFiftyMegabytesToTwoGigabytes() {
        assertEquals(50L * 1024 * 1024, CacheSteps.stops.first())
        assertEquals(2048L * 1024 * 1024, CacheSteps.stops.last())
        assertEquals(CacheSteps.stops.sorted(), CacheSteps.stops)
    }

    @Test
    fun defaultLimitIsOnAStep() {
        val i = CacheSteps.indexOf(AppSettings().imageCacheBytes)
        assertEquals(200L * 1024 * 1024, CacheSteps.stops[i])
        assertEquals(0, CacheSteps.indexOf(1))
        assertEquals(CacheSteps.stops.lastIndex, CacheSteps.indexOf(Long.MAX_VALUE / 2))
    }
}
