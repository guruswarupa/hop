package social.hop.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import social.hop.util.Format
import java.util.Locale
import java.util.TimeZone

class FormatTest {
    private val utc = TimeZone.getTimeZone("UTC")
    private val now = 1_765_190_000_000L // Dec 2025

    @Test
    fun relativeTimes() {
        assertEquals("now", Format.relative(now - 10_000, now, utc, Locale.US))
        assertEquals("5m", Format.relative(now - 5 * 60_000, now, utc, Locale.US))
        assertEquals("3h", Format.relative(now - 3 * 3_600_000, now, utc, Locale.US))
        assertEquals("2d", Format.relative(now - 2 * 86_400_000L, now, utc, Locale.US))
        assertEquals("Nov 18", Format.relative(now - 20 * 86_400_000L, now, utc, Locale.US))
        assertEquals("Dec 8, 2024", Format.relative(now - 365 * 86_400_000L, now, utc, Locale.US))
    }

    @Test
    fun counts() {
        assertEquals("", Format.count(0))
        assertEquals("0", Format.count(0, showZero = true))
        assertEquals("999", Format.count(999))
        assertEquals("1.2K", Format.count(1_234))
        assertEquals("12K", Format.count(12_345))
        assertEquals("1.5M", Format.count(1_500_000))
    }

    @Test
    fun hops() {
        assertEquals("1 hop away", Format.hops(1))
        assertEquals("2 hops away", Format.hops(2))
        assertEquals(null, Format.hops(null))
    }
}
