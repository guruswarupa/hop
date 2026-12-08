package social.hop.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.hop.data.model.Limits

/**
 * The encoders are stood in for by a size model: bytes grow with pixels and
 * quality, the way WebP does. The rules must hold whatever the encoder does.
 */
class ImageBudgetTest {
    private fun model(bytesPerPixelAtQ100: Double) = { w: Int, h: Int, q: Int -> ByteArray((w * h * bytesPerPixelAtQ100 * (q / 100.0)).toInt().coerceAtLeast(30)) }

    @Test
    fun fitWithinKeepsAspectAndNeverUpscales() {
        assertEquals(1280 to 960, ImageBudget.fitWithin(4000, 3000, 1280))
        assertEquals(720 to 1280, ImageBudget.fitWithin(1080, 1920, 1280))
        assertEquals(300 to 200, ImageBudget.fitWithin(300, 200, 1280))
        assertEquals(32 to 1, ImageBudget.fitWithin(10_000, 10, 32))
    }

    @Test
    fun avatarAlwaysFitsInFourKilobytes() {
        for (bpp in listOf(0.05, 0.2, 0.4, 0.8, 1.5)) {
            val side = Limits.AVATAR_SIDE
            val e = ImageBudget.encodeAvatar { q -> model(bpp)(side, side, q) }
            assertTrue("bpp=$bpp gave ${e.bytes.size}", e.bytes.size <= Limits.AVATAR_MAX_BYTES)
        }
    }

    @Test
    fun avatarKeepsTheHighestQualityThatFits() {
        // 96×96 at 0.4 bytes/px: q=90 → 3317 bytes, already under the cap.
        val e = ImageBudget.encodeAvatar { q -> model(0.4)(96, 96, q) }
        assertEquals(90, e.quality)
        // A busy photo must step down.
        val busy = ImageBudget.encodeAvatar { q -> model(1.5)(96, 96, q) }
        assertTrue(busy.quality < 90)
        assertTrue(busy.bytes.size <= Limits.AVATAR_MAX_BYTES)
    }

    @Test
    fun encodeUnderReturnsNullWhenNothingFits() {
        assertNull(ImageBudget.encodeUnder(10, listOf(90, 50)) { ByteArray(100) })
    }

    @Test
    fun postImagesRespectEdgeAndByteLimits() {
        for ((w, h) in listOf(4032 to 3024, 1080 to 1920, 800 to 600, 12_000 to 400)) {
            for (bpp in listOf(0.1, 0.5, 1.2, 3.0)) {
                val (e, tw, th) = ImageBudget.encodeImage(w, h, model(bpp))
                assertTrue("$w×$h bpp=$bpp edge", maxOf(tw, th) <= Limits.IMAGE_LONG_EDGE)
                assertTrue("$w×$h bpp=$bpp bytes ${e.bytes.size}", e.bytes.size <= Limits.IMAGE_MAX_BYTES)
            }
        }
    }

    @Test
    fun previewsAreTinyAndUnderTwelveHundredBytes() {
        var lastEdge = 0
        for (bpp in listOf(0.2, 1.0, 4.0, 12.0)) {
            val e = ImageBudget.encodePreview(4000, 3000) { w, h, q -> lastEdge = maxOf(w, h); model(bpp)(w, h, q) }
            assertTrue(e.bytes.size <= Limits.PREVIEW_MAX_BYTES)
            assertTrue(lastEdge <= Limits.PREVIEW_LONG_EDGE)
        }
    }
}
