package social.hop.ui

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.hop.ui.TestData.person
import social.hop.ui.TestData.post
import social.hop.ui.home.FeedFolding
import social.hop.ui.home.FeedItem

@OptIn(ExperimentalCoroutinesApi::class)
class FeedFoldingTest {
    private val maya = person("maya", "Maya Okafor")
    private val theo = person("theo", "Theo Lindqvist")
    private val ines = person("ines", "Inês Duarte")
    private val kenji = person("kenji", "Kenji Sato")
    private val parent = post("p", kenji, 1_000)

    @Test
    fun repliesFoldUnderTheirParentAtTheNewestPosition() {
        val r1 = post("r1", maya, 2_000, replyTo = parent)
        val other = post("o", theo, 2_500)
        val r2 = post("r2", theo, 3_000, replyTo = parent)
        // Newest first, as feeds are.
        val items = FeedFolding.build(listOf(r2, other, r1), seen = emptySet())
        assertEquals(2, items.size)
        val thread = items[0] as FeedItem.Thread
        assertEquals("p", thread.parentId)
        assertEquals(listOf("r1", "r2"), thread.fresh.map { it.id })
        assertTrue(thread.folded.isEmpty())
        assertNull("parent not in the feed: drawn compactly", thread.parentPost)
        assertEquals("o", (items[1] as FeedItem.Single).post.id)
    }

    @Test
    fun parentInTheFeedIsDrawnOnceAsTheHead() {
        val r1 = post("r1", maya, 2_000, replyTo = parent)
        val items = FeedFolding.build(listOf(r1, parent), seen = emptySet())
        assertEquals(1, items.size)
        val thread = items[0] as FeedItem.Thread
        assertEquals("p", thread.parentPost?.id)
    }

    @Test
    fun seenRepliesLoadFolded() {
        val r1 = post("r1", maya, 2_000, replyTo = parent)
        val r2 = post("r2", theo, 3_000, replyTo = parent)
        val thread = FeedFolding.build(listOf(r2, r1), seen = setOf("r1")).single() as FeedItem.Thread
        assertEquals(listOf("r2"), thread.fresh.map { it.id })
        assertEquals(listOf("r1"), thread.folded.map { it.id })
        assertEquals(listOf("r1", "r2"), thread.replies.map { it.id })
    }

    @Test
    fun repostsAreNeverFolded() {
        val r1 = post("r1", maya, 2_000, replyTo = parent, repostedBy = theo)
        val items = FeedFolding.build(listOf(r1), emptySet())
        assertTrue(items.single() is FeedItem.Single)
    }

    @Test
    fun summaryText() {
        assertEquals("Maya replied", FeedFolding.summaryText(listOf(maya)))
        assertEquals("Maya and Theo replied", FeedFolding.summaryText(listOf(maya, theo)))
        assertEquals("Maya and 2 others replied", FeedFolding.summaryText(listOf(maya, theo, ines)))
        assertEquals("Maya replied", FeedFolding.summaryText(listOf(maya, maya)))
    }

    @Test
    fun recentRepliersAreDistinctNewestFirstAndCapped() {
        val replies = listOf(
            post("a", maya, 1), post("b", theo, 2), post("c", maya, 3), post("d", ines, 4), post("e", kenji, 5),
        )
        assertEquals(listOf(kenji, ines, maya), FeedFolding.recentRepliers(replies))
    }

    @Test
    fun foldsOnlyAfterSixUninterruptedSecondsOnScreen() = runTest {
        val visible = MutableStateFlow(false)
        var seen = false
        launch { FeedFolding.awaitSeen(visible); seen = true }
        runCurrent()
        advanceTimeBy(10_000)
        assertFalse("never visible: never seen", seen)

        visible.value = true
        runCurrent()
        advanceTimeBy(5_000)
        runCurrent()
        assertFalse(seen)
        // Scrolled away before six seconds: the clock restarts.
        visible.value = false
        runCurrent()
        visible.value = true
        runCurrent()
        advanceTimeBy(5_999)
        runCurrent()
        assertFalse(seen)
        advanceTimeBy(2)
        runCurrent()
        assertTrue(seen)
    }
}
