package social.hop.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CropFrameTest {
    private val eps = 0.01f

    @Test
    fun initialFillsTheViewportCentred() {
        val f = CropFrame.initial(2000, 1000, side = 500f)
        assertEquals(0.5f, f.scale, eps)
        val r = f.cropRect()
        // A centred 1000×1000 square of the 2000×1000 image.
        assertEquals(500f, r[0], eps)
        assertEquals(0f, r[1], eps)
        assertEquals(1500f, r[2], eps)
        assertEquals(1000f, r[3], eps)
    }

    @Test
    fun panningIsClampedSoTheImageAlwaysCovers() {
        val f = CropFrame.initial(2000, 1000, 500f).transform(dx = 10_000f, dy = 10_000f, zoom = 1f, fx = 0f, fy = 0f)
        val r = f.cropRect()
        assertEquals(0f, r[0], eps)
        assertEquals(0f, r[1], eps)
    }

    @Test
    fun zoomIsBoundedAndKeepsTheFocusPointStill() {
        val f0 = CropFrame.initial(1000, 1000, 500f)
        val f1 = f0.transform(0f, 0f, zoom = 2f, fx = 250f, fy = 250f)
        assertEquals(1.0f, f1.scale, eps)
        // The centre of the image stays under the centre of the viewport.
        val r = f1.cropRect()
        assertEquals(500f, (r[0] + r[2]) / 2, eps)
        assertEquals(500f, (r[1] + r[3]) / 2, eps)
        val tooFar = f0.transform(0f, 0f, zoom = 100f, fx = 0f, fy = 0f)
        assertEquals(f0.maxScale, tooFar.scale, eps)
        val tooSmall = f0.transform(0f, 0f, zoom = 0.01f, fx = 0f, fy = 0f)
        assertEquals(f0.minScale, tooSmall.scale, eps)
    }

    @Test
    fun cropIsAlwaysSquareAndInsideTheImage() {
        var f = CropFrame.initial(1200, 1800, 400f)
        val moves = listOf(Triple(30f, -50f, 1.4f), Triple(-400f, 900f, 0.7f), Triple(5f, 5f, 3f), Triple(-9999f, -9999f, 1f))
        for ((dx, dy, z) in moves) {
            f = f.transform(dx, dy, z, 200f, 200f)
            val r = f.cropRect()
            assertEquals(r[2] - r[0], r[3] - r[1], 0.5f)
            assertTrue(r[0] >= -eps && r[1] >= -eps && r[2] <= 1200 + 0.5f && r[3] <= 1800 + 0.5f)
        }
    }
}
