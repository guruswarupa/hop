package social.hop.call

import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Test

class YuvTest {
    /** A 4×2 luma image whose values encode their coordinates: 10*y + x. */
    private fun luma(w: Int, h: Int, stride: Int = w) = ByteBuffer.wrap(ByteArray(stride * h) { i -> val y = i / stride; val x = i % stride; (10 * y + x).toByte() })
    private fun chroma(w: Int, h: Int, base: Int) = ByteBuffer.wrap(ByteArray(w * h) { (base + it).toByte() })

    private fun run(rotation: Int, srcW: Int, srcH: Int, dstW: Int, dstH: Int, stride: Int = srcW, mirror: Boolean = false): ByteArray {
        val y = ByteArray(dstW * dstH)
        Yuv.toUprightI420(
            PlaneIn(luma(srcW, srcH, stride), stride, 1),
            PlaneIn(chroma(srcW / 2, srcH / 2, 100), srcW / 2, 1),
            PlaneIn(chroma(srcW / 2, srcH / 2, 50), srcW / 2, 1),
            srcW, srcH, rotation, dstW, dstH, y, ByteArray(dstW * dstH / 4), ByteArray(dstW * dstH / 4), mirror,
        )
        return y
    }

    @Test
    fun mirroringFlipsEachRowLeftToRight() {
        val y = run(0, 4, 2, 4, 2, mirror = true)
        assertEquals(listOf(3, 2, 1, 0, 13, 12, 11, 10), y.map { it.toInt() })
    }

    @Test
    fun mirroringAfterRotationFlipsTheUprightPicture() {
        // Upright (rotated 90) rows read [10,0] [11,1] ...; mirrored, each row reverses.
        val y = run(90, 4, 2, 2, 4, mirror = true)
        assertEquals(listOf(0, 10, 1, 11, 2, 12, 3, 13), y.map { it.toInt() })
    }

    @Test
    fun noRotationCopiesAndRespectsRowStride() {
        val y = run(0, 4, 2, 4, 2, stride = 6)
        assertEquals(listOf(0, 1, 2, 3, 10, 11, 12, 13), y.map { it.toInt() })
    }

    @Test
    fun ninetyDegreesTurnsLandscapeUpright() {
        // Source 4×2 rotated clockwise becomes 2×4: first row reads the left column bottom-up.
        val y = run(90, 4, 2, 2, 4)
        assertEquals(listOf(10, 0, 11, 1, 12, 2, 13, 3), y.map { it.toInt() })
    }

    @Test
    fun twoSeventyDegrees() {
        val y = run(270, 4, 2, 2, 4)
        assertEquals(listOf(3, 13, 2, 12, 1, 11, 0, 10), y.map { it.toInt() })
    }

    @Test
    fun centreCropsToTheTargetAspect() {
        // 4×2 into 2×2: keeps the middle two columns.
        val y = run(0, 4, 2, 2, 2)
        assertEquals(listOf(1, 2, 11, 12), y.map { it.toInt() })
    }
}
