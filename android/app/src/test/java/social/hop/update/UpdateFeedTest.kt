package social.hop.update

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateFeedTest {

    /** Debug and release builds check GitHub; only the updateTest build type has a feed URL. */
    @Test
    fun normalBuildsHaveNoUpdateFeedOverride() {
        assertEquals("", social.hop.BuildConfig.UPDATE_FEED_URL)
    }

    @Test
    fun testTagsWithASuffixAreNewerThanTheRelease() {
        assertTrue(Version.isNewer("v0.2.1-test", "0.2.0"))
    }
}
