package social.hop.ui.notifications

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import social.hop.AppContainer
import social.hop.data.model.HopEvent
import social.hop.data.model.Notification
import social.hop.data.model.NotificationKind
import social.hop.ui.LocalNavigator
import social.hop.ui.avatar.Avatar
import social.hop.ui.common.friendly
import social.hop.ui.common.hopViewModel
import social.hop.ui.components.CenteredLoader
import social.hop.ui.components.EmptyState
import social.hop.ui.components.ErrorState
import social.hop.ui.components.Hairline
import social.hop.ui.components.HopIcons
import social.hop.ui.components.HopRefreshBox
import social.hop.ui.components.HopTopBar
import social.hop.ui.components.LocalNow
import social.hop.ui.components.UnreadDot
import social.hop.ui.theme.HopTheme
import social.hop.ui.theme.Space
import social.hop.util.Format

data class NotificationsState(
    val items: List<Notification> = emptyList(),
    val loading: Boolean = true,
    val refreshing: Boolean = false,
    val error: String? = null,
)

class NotificationsViewModel(private val container: AppContainer) : ViewModel() {
    private val _state = MutableStateFlow(NotificationsState())
    val state = _state.asStateFlow()

    init {
        load()
        viewModelScope.launch {
            container.backend.events.filter { it is HopEvent.NotificationsChanged || it is HopEvent.TimelineChanged }.collect { load(silent = true) }
        }
    }

    fun load(silent: Boolean = false, refreshing: Boolean = false) {
        if (refreshing) _state.update { it.copy(refreshing = true) }
        viewModelScope.launch {
            val t0 = System.currentTimeMillis()
            runCatching { container.backend.notifications(100) }
                .onSuccess { list ->
                    if (refreshing) kotlinx.coroutines.delay((650 - (System.currentTimeMillis() - t0)).coerceAtLeast(0))
                    // Keep this session's unread markers visible even after marking read.
                    val unread = _state.value.items.filter { !it.read }.mapTo(HashSet()) { it.id }
                    _state.value = NotificationsState(items = list.map { if (it.id in unread) it.copy(read = false) else it }, loading = false)
                    if (list.any { !it.read }) runCatching { container.backend.markNotificationsRead() }
                }
                .onFailure { e -> _state.update { it.copy(loading = false, refreshing = false, error = if (silent) it.error else e.friendly()) } }
        }
    }
}

@Composable
fun NotificationsScreen() {
    val vm = hopViewModel { NotificationsViewModel(it) }
    val state by vm.state.collectAsStateWithLifecycle()
    val nav = LocalNavigator.current
    Column(Modifier.fillMaxSize().background(HopTheme.colors.background)) {
        HopTopBar("Notifications")
        when {
            state.loading -> CenteredLoader()
            state.error != null && state.items.isEmpty() -> ErrorState(state.error!!, { vm.load() })
            else -> HopRefreshBox(state.refreshing, { vm.load(refreshing = true) }) {
                if (state.items.isEmpty()) {
                    EmptyState("Nothing yet", "Likes, replies and new followers arrive here as your friends' phones sync with yours.")
                } else {
                    LazyColumn(Modifier.fillMaxSize().testTag("notifications")) {
                        items(state.items, key = { it.id }) { n ->
                            NotificationRow(n) {
                                val post = n.post
                                if (post != null) nav.thread(post.id) else nav.profile(n.actor.feed)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun NotificationRow(n: Notification, onClick: () -> Unit) {
    val c = HopTheme.colors
    val now = LocalNow.current
    val (icon, tint) = when (n.kind) {
        NotificationKind.Like -> HopIcons.HeartFilled to c.accent
        NotificationKind.Reply -> HopIcons.Reply to c.text
        NotificationKind.Repost -> HopIcons.Repost to c.text
        NotificationKind.Mention -> HopIcons.Reply to c.text
        NotificationKind.Follow -> HopIcons.PersonAdd to c.text
        NotificationKind.Quote -> HopIcons.Quote to c.text
        NotificationKind.InviteAccepted -> HopIcons.Qr to c.text
    }
    val verb = when (n.kind) {
        NotificationKind.Like -> "liked your post"
        NotificationKind.Reply -> "replied to you"
        NotificationKind.Repost -> "reposted your post"
        NotificationKind.Mention -> "mentioned you"
        NotificationKind.Follow -> "followed you"
        NotificationKind.Quote -> "quoted your post"
        NotificationKind.InviteAccepted -> "connected with you through an invite"
    }
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(remember { MutableInteractionSource() }, ripple(), onClick = onClick)
            .testTag("notification-${n.kind}"),
    ) {
        Row(Modifier.padding(start = Space.page, end = Space.page, top = 14.dp, bottom = 14.dp)) {
            Box(Modifier.width(Space.gutter), contentAlignment = Alignment.TopEnd) {
                Icon(icon, null, Modifier.size(22.dp).padding(top = 2.dp), tint = tint)
                if (!n.read) UnreadDot(Modifier.align(Alignment.TopStart).padding(top = 9.dp), size = 6.dp)
            }
            Spacer(Modifier.width(Space.m))
            Column(Modifier.weight(1f)) {
                Avatar(n.actor.avatarSeed, 32.dp)
                Spacer(Modifier.height(8.dp))
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = c.text)) { append(n.actor.name) }
                        append(" $verb")
                        withStyle(SpanStyle(color = c.secondary)) { append(" · ${Format.relative(n.ts, now)}") }
                    },
                    style = HopTheme.type.body,
                    color = c.text,
                )
                n.post?.text?.let { text ->
                    Text(
                        text,
                        style = HopTheme.type.callout,
                        color = if (n.kind == NotificationKind.Reply || n.kind == NotificationKind.Mention) c.text else c.secondary,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }
        Hairline()
    }
}
