package social.hop

import android.app.Notification
import android.app.NotificationManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import social.hop.call.CallNotifications
import social.hop.call.CallUi
import social.hop.data.fake.FakeBackend
import social.hop.data.model.CallState

/**
 * Regression: the incoming-call notification was built with setSilent(true), which
 * NotificationCompat turns into a "silent" group with GROUP_ALERT_SUMMARY; the system
 * then suppressed the full-screen intent, so calls never rang on a sleeping phone.
 */
@RunWith(AndroidJUnit4::class)
class CallNotificationsTest {

    @Test
    fun incomingCallNotificationCanAlertFullScreen() {
        val ins = InstrumentationRegistry.getInstrumentation()
        val context = ins.targetContext
        runCatching { ins.uiAutomation.grantRuntimePermission(context.packageName, android.Manifest.permission.POST_NOTIFICATIONS) }
        val peer = runBlocking { FakeBackend().me() }
        val notes = CallNotifications(context)
        notes.incoming(CallUi(callId = "test", peer = peer, outgoing = false, state = CallState.Incoming, video = false, cameraOn = false))
        try {
            val nm = context.getSystemService(NotificationManager::class.java)
            val n = nm.activeNotifications.first { it.id == CallNotifications.ID_INCOMING }.notification
            assertNotNull("full-screen intent", n.fullScreenIntent)
            assertNotEquals("must not be in the 'silent' group", "silent", n.group)
            assertTrue("group alert behavior must not suppress alerts", n.group == null || n.groupAlertBehavior == Notification.GROUP_ALERT_ALL)
            assertTrue(n.category == Notification.CATEGORY_CALL)
        } finally {
            notes.cancelIncoming()
        }
    }
}
