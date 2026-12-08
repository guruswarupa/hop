package social.hop.call

import android.Manifest
import android.app.Notification
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import social.hop.R
import social.hop.data.model.CallState

/**
 * Keeps a call alive with the screen off or the app in the background: a
 * foreground service of type microphone (plus camera while it's on).
 */
class CallService : android.app.Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val call = current
        if (call == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        CallNotifications.createChannels(this)
        val type = if (Build.VERSION.SDK_INT >= 30) {
            var t = 0
            if (granted(this, Manifest.permission.RECORD_AUDIO)) t = t or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            if (call.cameraOn && granted(this, Manifest.permission.CAMERA)) t = t or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
            if (t == 0 && Build.VERSION.SDK_INT >= 34) t = ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            t
        } else 0
        val ok = runCatching { ServiceCompat.startForeground(this, CallNotifications.ID_ONGOING, notification(this, call), type) }.isSuccess
        if (!ok) stopSelf()
        return START_NOT_STICKY
    }

    companion object {
        @Volatile private var current: CallUi? = null

        fun start(context: Context?, call: CallUi) {
            context ?: return
            current = call
            runCatching { ContextCompat.startForegroundService(context, Intent(context, CallService::class.java)) }
        }

        /** Refreshes the notification, and the service type when the camera changes. */
        fun update(context: Context?, call: CallUi) {
            context ?: return
            val wasCamera = current?.cameraOn
            current = call
            if (wasCamera != call.cameraOn) {
                start(context, call)
            } else if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED || Build.VERSION.SDK_INT < 33) {
                runCatching { NotificationManagerCompat.from(context).notify(CallNotifications.ID_ONGOING, notification(context, call)) }
            }
        }

        fun stop(context: Context?) {
            current = null
            context ?: return
            runCatching { context.stopService(Intent(context, CallService::class.java)) }
        }

        private fun granted(context: Context, perm: String) = ContextCompat.checkSelfPermission(context, perm) == PackageManager.PERMISSION_GRANTED

        private fun notification(context: Context, call: CallUi): Notification {
            val person = CallNotifications.person(context, call.peer)
            val text = when (call.state) {
                CallState.Outgoing -> "Calling…"
                CallState.Ringing -> "Ringing…"
                CallState.Connecting -> "Connecting…"
                else -> if (call.cameraOn) "Video call" else "Call in progress"
            }
            return NotificationCompat.Builder(context, CallNotifications.CHANNEL_ONGOING)
                .setSmallIcon(R.drawable.ic_stat_hop)
                .setColor(0xFFFF5B2E.toInt())
                .setContentTitle(call.peer.name)
                .setContentText(text)
                .setOngoing(true)
                .setSilent(true)
                .setCategory(NotificationCompat.CATEGORY_CALL)
                .setUsesChronometer(call.activeSince != null)
                .apply { call.activeSince?.let { setWhen(it) } }
                .setContentIntent(CallNotifications.openCall(context, answer = false))
                .setStyle(NotificationCompat.CallStyle.forOngoingCall(person, CallNotifications.action(context, CallActionReceiver.ACTION_HANG_UP)))
                .addPerson(person)
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
                .build()
        }
    }
}
