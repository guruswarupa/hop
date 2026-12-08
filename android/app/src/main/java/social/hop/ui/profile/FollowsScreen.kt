package social.hop.ui.profile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import social.hop.AppContainer
import social.hop.data.model.Profile
import social.hop.ui.LocalNavigator
import social.hop.ui.common.friendly
import social.hop.ui.common.hopViewModel
import social.hop.ui.common.toggleFollow
import social.hop.ui.components.CenteredLoader
import social.hop.ui.components.EmptyState
import social.hop.ui.components.ErrorState
import social.hop.ui.components.HopTabs
import social.hop.ui.components.HopTopBar
import social.hop.ui.components.PersonRow
import social.hop.ui.theme.HopTheme

data class FollowsState(
    val owner: Profile? = null,
    val following: List<Profile> = emptyList(),
    val followers: List<Profile> = emptyList(),
    val loading: Boolean = true,
    val error: String? = null,
)

class FollowsViewModel(private val container: AppContainer, private val feed: String) : ViewModel() {
    private val _state = MutableStateFlow(FollowsState())
    val state = _state.asStateFlow()

    init { load() }

    fun load() {
        viewModelScope.launch {
            runCatching {
                FollowsState(
                    owner = container.backend.profile(feed),
                    following = container.backend.following(feed),
                    followers = container.backend.followers(feed),
                    loading = false,
                )
            }.onSuccess { _state.value = it }
                .onFailure { e -> _state.update { it.copy(loading = false, error = e.friendly()) } }
        }
    }

    fun follow(p: Profile) = viewModelScope.toggleFollow(container, p) { f ->
        _state.update { it.copy(following = it.following.map(f), followers = it.followers.map(f)) }
    }
}

@Composable
fun FollowsScreen(feed: String, which: String) {
    val vm = hopViewModel(key = "follows-$feed") { FollowsViewModel(it, feed) }
    val state by vm.state.collectAsStateWithLifecycle()
    val nav = LocalNavigator.current
    var tab by androidx.compose.runtime.saveable.rememberSaveable { androidx.compose.runtime.mutableIntStateOf(if (which == "followers") 1 else 0) }
    Column(Modifier.fillMaxSize().background(HopTheme.colors.background)) {
        HopTopBar(state.owner?.name ?: "", onBack = nav::back, showDivider = false)
        HopTabs(listOf("Following", "Followers"), tab, { tab = it })
        val people = if (tab == 0) state.following else state.followers
        when {
            state.loading -> CenteredLoader()
            state.error != null -> ErrorState(state.error!!, vm::load)
            people.isEmpty() -> EmptyState(
                title = if (tab == 0) "Not following anyone yet" else "No followers yet",
                body = if (tab == 0) "People they follow appear here once their follow list reaches your phone."
                else "Followers appear here as their phones sync with yours.",
            )
            else -> LazyColumn(Modifier.fillMaxSize()) {
                items(people, key = { it.feed }) { p ->
                    PersonRow(p, onClick = { nav.profile(p.feed) }, onFollow = { vm.follow(p) }, context = social.hop.util.Format.hops(p.hop)?.takeIf { p.hop != 0 })
                }
            }
        }
    }
}
