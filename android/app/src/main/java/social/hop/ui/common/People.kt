package social.hop.ui.common

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import social.hop.AppContainer
import social.hop.data.model.Profile

/** Optimistic follow/unfollow for any list of people. */
fun CoroutineScope.toggleFollow(
    container: AppContainer,
    person: Profile,
    apply: ((Profile) -> Profile) -> Unit,
) {
    val now = !person.iFollow
    val flip: (Profile) -> Profile = { if (it.feed == person.feed) it.copy(iFollow = now, followersCount = it.followersCount + if (now) 1 else -1) else it }
    apply(flip)
    launch {
        runCatching { if (now) container.backend.follow(person.feed) else container.backend.unfollow(person.feed) }
            .onSuccess { if (now) container.toast("Following ${person.name}. Their posts start hopping your way.") }
            .onFailure { e ->
                apply { if (it.feed == person.feed) it.copy(iFollow = !now, followersCount = it.followersCount + if (now) -1 else 1) else it }
                container.toast(e.friendly())
            }
    }
}
