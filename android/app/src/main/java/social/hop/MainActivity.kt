package social.hop

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import social.hop.data.InviteCodes
import social.hop.ui.HopRoot
import social.hop.ui.Routes

class MainActivity : ComponentActivity() {

    private var deepLink by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.auto(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.auto(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) deepLink = routeFrom(intent)
        val container = (application as HopApp).container
        setContent {
            HopRoot(container, deepLink, onDeepLinkHandled = { deepLink = null })
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        routeFrom(intent)?.let { deepLink = it }
    }

    private fun routeFrom(intent: Intent?): String? {
        if (intent == null) return null
        intent.getStringExtra(EXTRA_ROUTE)?.let { return it }
        val container = (application as HopApp).container
        val invite = when {
            intent.action == Intent.ACTION_VIEW && intent.data?.scheme == "hop" -> intent.dataString
            intent.action == Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)
            else -> return null
        }
        val code = InviteCodes.find(invite)
        if (code == null) {
            container.toast("There's no Hop invite in that. Invites start with hop1.")
            return null
        }
        container.pendingInvite.value = code
        // Before onboarding the onboarding flow picks the code up itself.
        return Routes.INVITE
    }

    companion object {
        /** A navigation route to open once the app is ready (notifications; screenshot tooling in debug). */
        const val EXTRA_ROUTE = "route"
    }
}
