package social.hop.update

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class UpdateTest {

    @Test
    fun versionsCompareSemantically() {
        assertTrue(Version.isNewer("v0.2.0", "0.1.0"))
        assertTrue(Version.isNewer("v0.10.0", "0.9.9"))
        assertTrue(Version.isNewer("v1.0.0", "0.99.99"))
        assertTrue(Version.isNewer("0.2.1", "0.2.0"))
        assertFalse(Version.isNewer("v0.2.0", "0.2.0"))
        assertFalse(Version.isNewer("v0.1.9", "0.2.0"))
        assertFalse("a pre-release is older than its release", Version.isNewer("v0.2.0-rc.1", "0.2.0"))
        assertTrue(Version.isNewer("v0.3.0-rc.1", "0.2.0"))
        assertTrue(Version.isNewer("v0.2.0-rc.10", "0.2.0-rc.9"))
        assertTrue(Version.isNewer("v0.2", "0.1.5"))
        assertFalse("junk tags are never newer", Version.isNewer("nightly", "0.2.0"))
        assertEquals(Version(1, 2, 3, listOf("beta", "2")), Version.parse("V1.2.3-beta.2+build.7"))
    }

    @Test
    fun checksumFileParses() {
        val a = "a".repeat(64)
        val b = "B".repeat(64)
        val sums = Checksums.parse(
            """
            # SHA-256
            $a  hop-0.2.0.apk
            $b *dist/hop-0.2.0-universal.apk
            not a line
            """.trimIndent(),
        )
        assertEquals(a, sums["hop-0.2.0.apk"])
        assertEquals("b".repeat(64), sums["hop-0.2.0-universal.apk"])
        assertEquals(2, sums.size)
        assertEquals("00ff10", Checksums.hex(byteArrayOf(0, -1, 16)))
    }

    @Test
    fun releaseNotesBecomePlainBlocks() {
        val blocks = ReleaseNotes.parse(
            """
            ## What's new
            - **Photos** in posts, up to four
            * Calls with [video](https://example.com)
            Hop now folds replies
            into their parent.

            `code` and _emphasis_
            """.trimIndent(),
        )
        assertEquals(
            listOf(
                NoteBlock.Heading("What's new"),
                NoteBlock.Bullet("Photos in posts, up to four"),
                NoteBlock.Bullet("Calls with video"),
                NoteBlock.Paragraph("Hop now folds replies into their parent."),
                NoteBlock.Paragraph("code and emphasis"),
            ),
            blocks,
        )
    }

    private val release = Release("v0.3.0", "Hop 0.3.0", "- Faster", "hop-0.3.0.apk", "https://x/hop.apk", 1000, "https://x/SHA256SUMS", "https://x")
    private var now = 1_765_190_000_000L

    private fun TestScope.manager(source: FakeReleaseSource, store: UpdateStore = MemoryUpdateStore()) =
        UpdateManager(null, source, store, backgroundScope, "0.2.0") { now }

    @Test
    fun checksAtMostEveryTwelveHours() = runTest(StandardTestDispatcher()) {
        val source = FakeReleaseSource(release)
        val store = MemoryUpdateStore()
        manager(source, store).checkIfDue()
        runCurrent()
        assertEquals(1, source.calls)
        now += 11 * 60 * 60_000L
        manager(source, store).checkIfDue()
        runCurrent()
        assertEquals(1, source.calls)
        now += 2 * 60 * 60_000L
        manager(source, store).checkIfDue()
        runCurrent()
        assertEquals(2, source.calls)
    }

    @Test
    fun laterHidesTheCardForThatVersionOnly() = runTest(StandardTestDispatcher()) {
        val source = FakeReleaseSource(release)
        val store = MemoryUpdateStore()
        val m = manager(source, store)
        m.check()
        runCurrent()
        assertTrue(m.state.value.showCard)
        m.later()
        assertFalse(m.state.value.showCard)
        assertEquals("v0.3.0", m.state.value.available?.tag)
        // Same version again: still dismissed.
        val again = manager(source, store)
        again.check()
        runCurrent()
        assertFalse(again.state.value.showCard)
        // A newer one shows again.
        source.release = release.copy(tag = "v0.3.1")
        again.check()
        runCurrent()
        assertTrue(again.state.value.showCard)
    }

    @Test
    fun sameOrOlderReleasesAreNotOffered() = runTest(StandardTestDispatcher()) {
        val m = manager(FakeReleaseSource(release.copy(tag = "v0.2.0")))
        m.check()
        runCurrent()
        assertNull(m.state.value.available)
        assertTrue(m.state.value.lastChecked > 0)
    }
}
