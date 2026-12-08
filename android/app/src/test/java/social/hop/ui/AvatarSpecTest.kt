package social.hop.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.hop.ui.avatar.AvatarSpec
import social.hop.ui.avatar.ShapeKind
import java.security.MessageDigest
import kotlin.random.Random

class AvatarSpecTest {

    private fun seed(i: Int): ByteArray = MessageDigest.getInstance("SHA-256").digest("seed-$i".toByteArray())

    @Test
    fun sameSeedGivesIdenticalAvatar() {
        repeat(200) { i ->
            val a = AvatarSpec.from(seed(i))
            val b = AvatarSpec.from(seed(i).copyOf())
            assertEquals(a, b)
        }
    }

    @Test
    fun knownSeedIsStableAcrossReleases() {
        // Pins the algorithm: if this changes, every avatar on every phone changes.
        val s = ByteArray(32) { it.toByte() }
        val spec = AvatarSpec.from(s)
        assertEquals(0, spec.palette)
        assertEquals(0xFFF2E8D5, spec.background)
        assertEquals(
            listOf(ShapeKind.Square, ShapeKind.Half, ShapeKind.Square, ShapeKind.Circle, ShapeKind.Square, ShapeKind.Triangle, ShapeKind.Square),
            spec.shapes.map { it.kind },
        )
    }

    @Test
    fun differentSeedsGiveVariedAvatars() {
        val specs = (0 until 1000).map { AvatarSpec.from(seed(it)) }
        assertTrue("expected high diversity", specs.toSet().size > 950)
        assertEquals("all palettes used", AvatarSpec.PALETTES.size, specs.map { it.palette }.toSet().size)
        val heroes = specs.count { it.shapes.size == 2 }
        assertTrue("heroes about a quarter, got $heroes", heroes in 180..320)
    }

    @Test
    fun gridAvatarsAlwaysHaveAtLeastThreeFigures() {
        repeat(2000) { i ->
            val spec = AvatarSpec.from(seed(i))
            if (spec.shapes.size > 2) {
                val figures = spec.shapes.count { it.kind != ShapeKind.Square }
                assertTrue("seed $i has $figures figures", figures >= 3)
            }
        }
    }

    @Test
    fun figuresContrastWithTheirTile() {
        repeat(2000) { i ->
            val spec = AvatarSpec.from(seed(i))
            val tiles = spec.shapes.filter { it.kind == ShapeKind.Square }
            spec.shapes.filter { it.kind != ShapeKind.Square && it.order >= 4 }.forEach { f ->
                val tile = tiles.first { it.x == f.x && it.y == f.y }
                assertNotEquals("seed $i", tile.color, f.color)
            }
        }
    }

    @Test
    fun shapesStayInsideTheUnitSquare() {
        val r = Random(7)
        repeat(500) {
            val spec = AvatarSpec.from(r.nextBytes(32))
            spec.shapes.forEach { s ->
                assertTrue(s.x >= 0f && s.y >= 0f && s.x + s.size <= 1f && s.y + s.size <= 1f)
            }
        }
    }

    @Test
    fun shortAndEmptySeedsDoNotCrash() {
        AvatarSpec.from(ByteArray(0))
        AvatarSpec.from(byteArrayOf(1, 2, 3))
    }
}
