package social.hop

import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import social.hop.data.AppSettings
import social.hop.data.MemoryPrefs
import social.hop.data.fake.FakeBackend
import social.hop.ui.HopRoot

/**
 * Not a test of behaviour: renders the 0.2 screens on the demo network and saves
 * PNGs to the app's external files dir (shots/), in whatever night mode the device
 * is in. scripts/v02-screenshots.sh runs it in light and dark and pulls the files.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class ScreenshotTest {

    @get:Rule
    val rule = createComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val mode: String
        get() = if ((context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES) "dark" else "light"

    private fun shot(name: String) {
        rule.waitForIdle()
        val bmp = rule.onRoot().captureToImage().asAndroidBitmap()
        val dir = File(context.getExternalFilesDir(null), "shots").apply { mkdirs() }
        File(dir, "${mode}_$name.png").outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun waitTag(tag: String, timeout: Long = 15_000) = rule.waitUntilAtLeastOneExists(hasTestTag(tag), timeout)
    private fun waitText(text: String, timeout: Long = 15_000) = rule.waitUntilAtLeastOneExists(hasText(text, substring = true), timeout)
    private fun prefix(p: String) = SemanticsMatcher("tag starts with $p") { n ->
        n.config.getOrElseNullable(SemanticsProperties.TestTag) { null }?.startsWith(p) == true
    }

    private fun start(onboarded: Boolean = true): FakeBackend {
        val backend = FakeBackend(startOnboarded = onboarded)
        val container = AppContainer(null, backend, MemoryPrefs(AppSettings(onboardingDone = onboarded)), isDemo = true)
        rule.setContent { HopRoot(container, reducedMotion = false) }
        return backend
    }

    @Test
    fun guidelines() {
        start(onboarded = false)
        waitTag("create-identity")
        rule.onNodeWithTag("create-identity").performClick()
        waitTag("reveal-continue")
        rule.mainClock.advanceTimeBy(4_000)
        rule.onNodeWithTag("reveal-continue").performClick()
        waitTag("guidelines")
        rule.mainClock.advanceTimeBy(3_500)
        shot("20_guidelines_1")
        rule.onNodeWithTag("guidelines-next").performClick()
        rule.mainClock.advanceTimeBy(1_400)
        shot("21_guidelines_2_mid")
        rule.mainClock.advanceTimeBy(3_000)
        shot("22_guidelines_2")
        rule.onNodeWithTag("guidelines-next").performClick()
        rule.mainClock.advanceTimeBy(3_500)
        shot("23_guidelines_3")
    }

    @Test
    fun homeFoldAndImages() {
        start()
        waitTag("compose-fab")
        rule.mainClock.autoAdvance = false
        rule.mainClock.advanceTimeBy(1_500)
        shot("30_home_new_replies")
        rule.mainClock.advanceTimeBy(7_000)
        rule.mainClock.advanceTimeBy(1_500)
        rule.mainClock.autoAdvance = true
        shot("31_home_folded")
        rule.onNodeWithTag("home-following").performScrollToNode(prefix("images-"))
        rule.mainClock.advanceTimeBy(1_000)
        shot("32_home_images")
        rule.onAllNodes(prefix("image-")).onFirst().performClick()
        waitTag("image-viewer")
        rule.mainClock.advanceTimeBy(1_000)
        shot("33_image_viewer")
    }

    @Test
    fun networkImagesTapToLoad() {
        start()
        waitTag("compose-fab")
        rule.onNodeWithText("Network").performClick()
        waitTag("home-network")
        rule.onNodeWithTag("home-network").performScrollToNode(prefix("images-"))
        rule.mainClock.advanceTimeBy(1_000)
        shot("34_network_tap_to_load")
    }

    @Test
    fun notifications() {
        start()
        waitTag("compose-fab")
        rule.onNodeWithTag("tab-notifications").performClick()
        waitTag("notifications")
        rule.mainClock.advanceTimeBy(1_000)
        shot("40_notifications")
        rule.onNodeWithText("Mentions").performClick()
        rule.mainClock.advanceTimeBy(800)
        shot("41_notifications_mentions")
    }
}
