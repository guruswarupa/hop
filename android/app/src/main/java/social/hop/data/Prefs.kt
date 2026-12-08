package social.hop.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update

enum class SyncMode(val title: String, val detail: String) {
    FullRelay(
        "Full relay",
        "When charging on Wi-Fi, stay connected and carry friends' posts to each other. Otherwise sync lightly.",
    ),
    Light(
        "Light",
        "Sync every 15 minutes or so. Easiest on the battery.",
    ),
    AlwaysOn(
        "Always on",
        "Stay connected all the time. Posts and messages arrive instantly. Uses more battery.",
    ),
}

data class AppSettings(
    // Always on by default: with no servers, posts and messages only flow while
    // some phone is online, and new users judge Hop by whether things arrive.
    val syncMode: SyncMode = SyncMode.AlwaysOn,
    val pubs: List<String> = emptyList(),
    val onboardingDone: Boolean = false,
    val demoMode: Boolean = false,
)

/** App settings. An interface so tests and previews can keep them in memory. */
interface Prefs {
    val settings: Flow<AppSettings>
    suspend fun current(): AppSettings = settings.first()
    suspend fun setSyncMode(mode: SyncMode)
    suspend fun setPubs(pubs: List<String>)
    suspend fun setOnboardingDone(done: Boolean)
    suspend fun setDemoMode(on: Boolean)
}

private val Context.dataStore: DataStore<Preferences> by preferencesDataStore(name = "hop_settings")

class DataStorePrefs(private val context: Context, private val demoDefault: Boolean) : Prefs {
    private object Keys {
        val syncMode = stringPreferencesKey("sync_mode")
        val pubs = stringSetPreferencesKey("pubs")
        val onboardingDone = booleanPreferencesKey("onboarding_done")
        val demoMode = booleanPreferencesKey("demo_mode")
    }

    override val settings: Flow<AppSettings> = context.dataStore.data.map { p ->
        AppSettings(
            syncMode = p[Keys.syncMode]?.let { runCatching { SyncMode.valueOf(it) }.getOrNull() } ?: SyncMode.AlwaysOn,
            pubs = p[Keys.pubs]?.sorted() ?: emptyList(),
            onboardingDone = p[Keys.onboardingDone] ?: false,
            demoMode = p[Keys.demoMode] ?: demoDefault,
        )
    }

    override suspend fun setSyncMode(mode: SyncMode) {
        context.dataStore.edit { it[Keys.syncMode] = mode.name }
    }

    override suspend fun setPubs(pubs: List<String>) {
        context.dataStore.edit { it[Keys.pubs] = pubs.toSet() }
    }

    override suspend fun setOnboardingDone(done: Boolean) {
        context.dataStore.edit { it[Keys.onboardingDone] = done }
    }

    override suspend fun setDemoMode(on: Boolean) {
        context.dataStore.edit { it[Keys.demoMode] = on }
    }
}

class MemoryPrefs(initial: AppSettings = AppSettings()) : Prefs {
    private val state = MutableStateFlow(initial)
    override val settings: Flow<AppSettings> = state
    override suspend fun setSyncMode(mode: SyncMode) = state.update { it.copy(syncMode = mode) }
    override suspend fun setPubs(pubs: List<String>) = state.update { it.copy(pubs = pubs) }
    override suspend fun setOnboardingDone(done: Boolean) = state.update { it.copy(onboardingDone = done) }
    override suspend fun setDemoMode(on: Boolean) = state.update { it.copy(demoMode = on) }
}
