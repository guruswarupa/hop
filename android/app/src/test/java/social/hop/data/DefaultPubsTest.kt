package social.hop.data

import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.hop.data.fake.FakeBackend
import social.hop.data.model.DefaultPub
import social.hop.data.model.FeedId
import social.hop.data.model.HopException
import social.hop.data.model.Profile

/** A backend whose pub calls are scripted; the rest is the demo backend. */
private class PubBackend(private val inner: HopBackend = FakeBackend()) : HopBackend by inner {
    var baked = listOf(DefaultPub("Hop", "hop1.aaa", "@aaa"))
    val accepted = mutableListOf<String>()
    val removed = mutableListOf<FeedId>()
    val joined = mutableListOf<FeedId>()

    /** Accepts `{"pubs":["name=invite=feed", ...]}`-free test format: lines of name|invite|feed. */
    override suspend fun parsePubsJson(text: String): List<DefaultPub> {
        if (!text.startsWith("PUBS\n")) throw HopException.Invalid("bad")
        return text.lines().drop(1).filter { it.isNotBlank() }.map {
            val (n, i, f) = it.split("|")
            DefaultPub(n, i, f)
        }
    }

    override suspend fun bakedDefaultPubs() = baked
    override suspend fun inviteFeed(code: String): FeedId? =
        if (code.startsWith("hop1.")) "@" + code.removePrefix("hop1.") else null

    override suspend fun acceptInvite(code: String): Profile {
        accepted += code
        return social.hop.ui.TestData.person("pub")
    }

    override suspend fun removePub(feed: FeedId) {
        removed += feed
    }

    override suspend fun joinPub(feed: FeedId) {
        joined += feed
    }
}

private class ScriptedFetcher(var next: PubsFetcher.Result?) : PubsFetcher {
    var calls = 0
    var lastEtag: String? = null
    override suspend fun fetch(url: String, etag: String?): PubsFetcher.Result? {
        calls++
        lastEtag = etag
        assertEquals(DefaultPubs.URL_PUBS_JSON, url)
        return next
    }
}

class DefaultPubsTest {
    private val day = DefaultPubs.DAY_MS

    @Test
    fun newUserJoinsBakedDefaults() = runTest {
        val b = PubBackend()
        val prefs = MemoryPrefs()
        val pubs = DefaultPubs(b, prefs, MemoryDefaultPubsStore(), null)
        assertEquals(listOf("hop1.aaa"), pubs.apply().map { it.invite })
        assertEquals(listOf("hop1.aaa"), prefs.current().pubs)
        assertEquals(listOf("hop1.aaa"), b.accepted)
        // Idempotent.
        assertTrue(pubs.apply().isEmpty())
        assertEquals(1, b.accepted.size)
    }

    @Test
    fun newlyListedDefaultsAreAddedAndRemovedOnesStayRemoved() = runTest {
        val b = PubBackend()
        val prefs = MemoryPrefs()
        var now = 10 * day
        val fetcher = ScriptedFetcher(PubsFetcher.Result.Fresh("PUBS\nHop|hop1.aaa|@aaa\nTwo|hop1.bbb|@bbb\n", "\"e1\""))
        val store = MemoryDefaultPubsStore()
        val pubs = DefaultPubs(b, prefs, store, fetcher) { now }
        pubs.apply()
        pubs.remove("@aaa")
        assertEquals(listOf("@aaa"), b.removed)
        assertTrue(prefs.current().pubs.isEmpty())

        assertTrue(pubs.refreshIfDue())
        assertEquals("\"e1\"", store.etag)
        assertEquals(listOf("hop1.bbb"), pubs.apply().map { it.invite })
        assertEquals(listOf("hop1.bbb"), prefs.current().pubs)

        // At most once a day; then with the ETag.
        assertFalse(pubs.refreshIfDue())
        assertEquals(1, fetcher.calls)
        now += day
        fetcher.next = PubsFetcher.Result.NotModified
        assertFalse(pubs.refreshIfDue())
        assertEquals("\"e1\"", fetcher.lastEtag)
    }

    @Test
    fun badDownloadsAreIgnored() = runTest {
        val b = PubBackend()
        val store = MemoryDefaultPubsStore()
        for (bad in listOf<PubsFetcher.Result?>(null, PubsFetcher.Result.Fresh("{not json", null), PubsFetcher.Result.Fresh("PUBS\n", null))) {
            store.lastCheck = 0
            val pubs = DefaultPubs(b, MemoryPrefs(), store, ScriptedFetcher(bad))
            assertFalse(pubs.refreshIfDue())
            assertEquals(b.baked, pubs.list())
        }
    }

    @Test
    fun userAddsByInviteOrNodeId() = runTest {
        val b = PubBackend()
        val prefs = MemoryPrefs()
        val pubs = DefaultPubs(b, prefs, MemoryDefaultPubsStore(), null)
        pubs.add("join my pub: hop1.cccccccccccccccccc")
        assertEquals(listOf("hop1.cccccccccccccccccc"), prefs.current().pubs)
        pubs.add("@0123456789abcdef")
        assertEquals(listOf("@0123456789abcdef"), b.joined)
        assertTrue(runCatching { pubs.add("nonsense") }.isFailure)
    }
}
