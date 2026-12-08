package social.hop

import android.app.Application
import androidx.work.Configuration
import social.hop.data.DataStorePrefs
import social.hop.data.HopBackend
import social.hop.data.UnavailableBackend
import social.hop.data.fake.FakeBackend
import social.hop.data.rust.RustBackendFactory
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking

class HopApp : Application(), Configuration.Provider {

    lateinit var container: AppContainer
        private set

    override fun onCreate() {
        super.onCreate()
        // Debug builds without the native core default to the demo network.
        val prefs = DataStorePrefs(this, demoDefault = BuildConfig.DEMO_AVAILABLE && !RustBackendFactory.AVAILABLE)
        val settings = runBlocking { prefs.settings.first() }
        val demo = BuildConfig.DEMO_AVAILABLE && settings.demoMode
        val backend: HopBackend = when {
            // The demo network lives in memory; after onboarding once it comes back joined.
            demo -> FakeBackend(simulateActivity = true, startOnboarded = settings.onboardingDone, peerMedia = social.hop.call.SyntheticPeerMedia())
            else -> RustBackendFactory.create(this)
                ?: UnavailableBackend("This build of Hop doesn't include the Hop core.")
        }
        container = AppContainer(this, backend, prefs, isDemo = demo)
        container.notifier?.start()
        container.sync?.start()
    }

    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().setMinimumLoggingLevel(android.util.Log.INFO).build()
}
