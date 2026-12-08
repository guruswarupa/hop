package social.hop.ui.messages

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
import social.hop.data.model.Conversation
import social.hop.data.model.Group
import social.hop.data.model.HopEvent
import social.hop.data.model.Profile
import social.hop.ui.LocalNavigator
import social.hop.ui.Routes
import social.hop.ui.avatar.Avatar
import social.hop.ui.common.friendly
import social.hop.ui.common.hopViewModel
import social.hop.ui.components.CenteredLoader
import social.hop.ui.components.EmptyState
import social.hop.ui.components.ErrorState
import social.hop.ui.components.Hairline
import social.hop.ui.components.HopIconButton
import social.hop.ui.components.HopIcons
import social.hop.ui.components.HopRefreshBox
import social.hop.ui.components.HopTopBar
import social.hop.ui.components.LocalNow
import social.hop.ui.components.PersonRow
import social.hop.ui.components.UnreadDot
import social.hop.ui.theme.HopTheme
import social.hop.ui.theme.Space
import social.hop.util.Format

/** A row in Messages: a one-to-one conversation or a group. */
sealed interface Inbox {
    val key: String
    val ts: Long
    data class Direct(val convo: Conversation) : Inbox {
        override val key get() = "dm-" + convo.peer.feed
        override val ts get() = convo.lastTs
    }
    data class InGroup(val group: Group) : Inbox {
        override val key get() = "group-" + group.id
        override val ts get() = group.lastTs ?: 0L
    }
}

data class MessagesState(
    val conversations: List<Conversation> = emptyList(),
    val groups: List<Group> = emptyList(),
    val loading: Boolean = true,
    val refreshing: Boolean = false,
    val error: String? = null,
) {
    val inbox: List<Inbox> get() =
        (conversations.map { Inbox.Direct(it) } + groups.filter { it.iAmMember }.map { Inbox.InGroup(it) }).sortedByDescending { it.ts }
}

class MessagesViewModel(private val container: AppContainer) : ViewModel() {
    private val _state = MutableStateFlow(MessagesState())
    val state = _state.asStateFlow()

    init {
        load()
        viewModelScope.launch {
            container.backend.events.filter { it is HopEvent.MessagesChanged || it is HopEvent.GroupsChanged }.collect { load(silent = true) }
        }
    }

    fun load(silent: Boolean = false, refreshing: Boolean = false) {
        if (refreshing) _state.update { it.copy(refreshing = true) }
        viewModelScope.launch {
            val t0 = System.currentTimeMillis()
            runCatching { container.backend.conversations() to runCatching { container.backend.groups() }.getOrDefault(emptyList()) }
                .onSuccess { (convos, groups) ->
                    if (refreshing) kotlinx.coroutines.delay((650 - (System.currentTimeMillis() - t0)).coerceAtLeast(0))
                    _state.value = MessagesState(convos, groups, loading = false)
                }
                .onFailure { e -> _state.update { it.copy(loading = false, refreshing = false, error = if (silent) it.error else e.friendly()) } }
        }
    }
}

@Composable
fun MessagesScreen() {
    val vm = hopViewModel { MessagesViewModel(it) }
    val state by vm.state.collectAsStateWithLifecycle()
    val nav = LocalNavigator.current
    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) {
        vm.load(silent = true)
        onPauseOrDispose { }
    }
    Column(Modifier.fillMaxSize().background(HopTheme.colors.background)) {
        HopTopBar("Messages", actions = {
            HopIconButton(HopIcons.People, "New group", { nav.go(Routes.NEW_GROUP) }, modifier = Modifier.testTag("new-group"))
            HopIconButton(HopIcons.Pen, "New message", { nav.go(Routes.NEW_MESSAGE) })
        })
        when {
            state.loading -> CenteredLoader()
            state.error != null && state.inbox.isEmpty() -> ErrorState(state.error!!, { vm.load() })
            else -> HopRefreshBox(state.refreshing, { vm.load(refreshing = true) }) {
                LazyColumn(Modifier.fillMaxSize().testTag("conversations")) {
                    item("privacy") { PrivacyNote() }
                    if (state.inbox.isEmpty()) {
                        item("empty") {
                            EmptyState(
                                "No messages yet",
                                "Message anyone within two hops. Only you and they can read it; the friends who carry it can't.",
                                action = "New message",
                                onAction = { nav.go(Routes.NEW_MESSAGE) },
                            )
                        }
                    }
                    items(state.inbox, key = { it.key }) { row ->
                        when (row) {
                            is Inbox.Direct -> ConversationRow(row.convo) { nav.chat(row.convo.peer.feed) }
                            is Inbox.InGroup -> GroupRow(row.group) { nav.group(row.group.id) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PrivacyNote() {
    val c = HopTheme.colors
    Row(Modifier.fillMaxWidth().padding(horizontal = Space.page, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(HopIcons.Lock, null, Modifier.size(14.dp), tint = c.secondary)
        Spacer(Modifier.width(8.dp))
        Text(
            "Messages are sealed for one person. Friends' phones carry them without being able to read them.",
            style = HopTheme.type.caption,
            color = c.secondary,
        )
    }
    Hairline()
}

@Composable
private fun ConversationRow(convo: Conversation, onClick: () -> Unit) {
    val c = HopTheme.colors
    val now = LocalNow.current
    val unread = convo.unread > 0
    Column(Modifier.fillMaxWidth().clickable(remember { MutableInteractionSource() }, ripple(), onClick = onClick).testTag("conversation-${convo.peer.handle}")) {
        Row(Modifier.padding(horizontal = Space.page, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Avatar(convo.peer, 48.dp)
            Spacer(Modifier.width(Space.m))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(convo.peer.name, style = HopTheme.type.headline, color = c.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
                    Text(" @${convo.peer.handle}", style = HopTheme.type.callout, color = c.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
                    Text(" · ${Format.relative(convo.lastTs, now)}", style = HopTheme.type.callout, color = c.secondary, maxLines = 1)
                }
                Text(
                    convo.lastText,
                    style = HopTheme.type.callout.copy(fontWeight = if (unread) FontWeight.Medium else FontWeight.Normal),
                    color = if (unread) c.text else c.secondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
            if (unread) {
                Spacer(Modifier.width(Space.m))
                UnreadDot()
            }
        }
        Hairline(Modifier.padding(start = Space.page + 48.dp + Space.m))
    }
}

class NewMessageViewModel(private val container: AppContainer) : ViewModel() {
    val people = MutableStateFlow<List<Profile>?>(null)

    init {
        viewModelScope.launch {
            people.value = runCatching {
                val me = container.backend.me()
                (container.backend.following(me.feed) + container.backend.suggestions(50))
                    .filter { it.reachable && !it.isMe }
                    .distinctBy { it.feed }
            }.getOrDefault(emptyList())
        }
    }
}

@Composable
fun NewMessageScreen() {
    val vm = hopViewModel { NewMessageViewModel(it) }
    val people by vm.people.collectAsStateWithLifecycle()
    val nav = LocalNavigator.current
    Column(Modifier.fillMaxSize().background(HopTheme.colors.background)) {
        HopTopBar("New message", onBack = nav::back)
        val list = people
        when {
            list == null -> CenteredLoader()
            list.isEmpty() -> EmptyState("No one to message yet", "Follow someone first. You can message anyone within two hops.")
            else -> LazyColumn(Modifier.fillMaxSize()) {
                items(list, key = { it.feed }) { p ->
                    PersonRow(p, onClick = {
                        nav.controller.popBackStack()
                        nav.chat(p.feed)
                    }, onFollow = null, context = Format.hops(p.hop), showBio = false)
                }
            }
        }
    }
}
