package social.hop.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material3.ripple
import androidx.compose.runtime.remember
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import social.hop.AppContainer
import social.hop.data.model.HopEvent
import social.hop.ui.LocalNavigator
import social.hop.ui.Routes
import social.hop.ui.common.PostList
import social.hop.ui.common.PostListViewModel
import social.hop.ui.common.PostPager
import social.hop.ui.common.hopViewModel
import social.hop.ui.common.rememberPostActions
import social.hop.ui.components.EmptyState
import social.hop.ui.components.HopIconButton
import social.hop.ui.components.HopIcons
import social.hop.ui.components.HopMark
import social.hop.ui.components.HopTabs
import social.hop.ui.components.HopTopBar
import social.hop.ui.theme.HopTheme
import social.hop.util.rememberHaptics

class HomeViewModel(container: AppContainer) : PostListViewModel(container) {
    val following = PostPager(viewModelScope) { limit, before -> backend.homeTimeline(limit, before) }
    val network = PostPager(viewModelScope) { limit, before -> backend.networkTimeline(limit, before) }
    val justPosted = container.justPosted

    override fun pagers() = listOf(following, network)

    init {
        following.start()
        network.start()
        viewModelScope.launch {
            backend.events.filter { it is HopEvent.TimelineChanged }.collect {
                following.reloadSilently()
                network.reloadSilently()
            }
        }
    }

    fun trailFinished() {
        container.justPosted.value = null
    }
}

@Composable
fun HomeScreen() {
    val vm = hopViewModel { HomeViewModel(it) }
    val nav = LocalNavigator.current
    val haptics = rememberHaptics()
    val actions = rememberPostActions(vm)
    val pager = rememberPagerState { 2 }
    val scope = rememberCoroutineScope()
    val following by vm.following.state.collectAsStateWithLifecycle()
    val network by vm.network.state.collectAsStateWithLifecycle()
    val justPosted by vm.justPosted.collectAsStateWithLifecycle()
    val followingList = rememberLazyListState()
    val networkList = rememberLazyListState()

    LaunchedEffect(justPosted) {
        if (justPosted != null) {
            pager.scrollToPage(0)
            followingList.animateScrollToItem(0)
        }
    }

    Column(Modifier.fillMaxSize().background(HopTheme.colors.background)) {
        HopTopBar(
            showDivider = false,
            centered = true,
            titleContent = { HopMark(size = 26.dp) },
            actions = {
                HopIconButton(HopIcons.PersonAdd, "Invite a friend", { nav.go(Routes.INVITE) })
            },
        )
        HopTabs(
            tabs = listOf("Following", "Network"),
            selected = pager.currentPage,
            onSelect = {
                haptics.select()
                if (pager.currentPage == it) {
                    scope.launch { (if (it == 0) followingList else networkList).animateScrollToItem(0) }
                } else {
                    scope.launch { pager.animateScrollToPage(it) }
                }
            },
        )
        Box(Modifier.weight(1f)) {
            HorizontalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, key = { it }) { page ->
                if (page == 0) {
                    PostList(
                        state = following,
                        actions = actions,
                        onRefresh = vm.following::refresh,
                        onLoadMore = vm.following::loadMore,
                        onRetry = vm.following::retry,
                        listState = followingList,
                        justPosted = justPosted,
                        onTrailFinished = vm::trailFinished,
                        testTag = "home-following",
                        empty = {
                            EmptyState(
                                title = "Quiet in here",
                                body = "Follow a few people and their posts will arrive here, carried phone to phone.",
                                action = "Find people",
                                onAction = { nav.tab(Routes.DISCOVER) },
                            )
                        },
                    )
                } else {
                    PostList(
                        state = network,
                        actions = actions,
                        onRefresh = vm.network::refresh,
                        onLoadMore = vm.network::loadMore,
                        onRetry = vm.network::retry,
                        listState = networkList,
                        testTag = "home-network",
                        empty = {
                            EmptyState(
                                title = "Your network is still small",
                                body = "Network shows posts from friends of friends: people two hops away. It grows as the people you follow follow others.",
                            )
                        },
                    )
                }
            }
            ComposeFab(
                onClick = { haptics.tick(); nav.compose() },
                modifier = Modifier.align(Alignment.BottomEnd).padding(20.dp),
            )
        }
    }
}

@Composable
fun ComposeFab(onClick: () -> Unit, modifier: Modifier = Modifier) {
    val c = HopTheme.colors
    Box(
        modifier
            .size(56.dp)
            .clip(CircleShape)
            .background(c.accent)
            .semantics { contentDescription = "New post" }
            .testTag("compose-fab")
            .clickable(remember { MutableInteractionSource() }, ripple(color = c.onAccent), onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(HopIcons.Pen, null, Modifier.size(24.dp), tint = c.onAccent)
    }
}

