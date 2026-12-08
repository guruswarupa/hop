package social.hop

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import social.hop.call.CallService
import social.hop.call.CallUi
import social.hop.data.fake.FakeBackend
import social.hop.data.model.CallState

/**
 * Regression: a call that ends right after it starts (the callee is busy or declines at once)
 * stopped the call service before it had called startForeground(). Android then killed the app
 * with ForegroundServiceDidNotStartInTimeException.
 */
@RunWith(AndroidJUnit4::class)
class CallServiceTest {

    @Test
    fun callThatEndsBeforeTheServiceStartsDoesNotCrash() {
        val ins = InstrumentationRegistry.getInstrumentation()
        val context = ins.targetContext
        runCatching { ins.uiAutomation.grantRuntimePermission(context.packageName, android.Manifest.permission.POST_NOTIFICATIONS) }
        val peer = runBlocking { FakeBackend().me() }
        val call = CallUi(callId = "busy", peer = peer, outgoing = true, state = CallState.Outgoing, video = false, cameraOn = false)
        ins.runOnMainSync {
            repeat(3) {
                CallService.start(context, call)
                CallService.stop(context)
            }
        }
        // Without the fix the process dies here, on the main thread, and the test run reports a crash.
        Thread.sleep(3_000)
        ins.waitForIdleSync()
        assertEquals("every start was answered by onStartCommand", 0, CallService.pending)
    }
}
