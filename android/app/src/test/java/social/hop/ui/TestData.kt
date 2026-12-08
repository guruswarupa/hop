package social.hop.ui

import social.hop.data.model.NotificationGroup
import social.hop.data.model.NotificationKind
import social.hop.data.model.Post
import social.hop.data.model.Profile
import social.hop.data.model.QuotedPost
import social.hop.data.model.priority

/** Small builders for pure-logic tests. */
object TestData {
    fun person(slug: String, name: String? = slug.replaceFirstChar { it.uppercase() } + " Test", hop: Int? = 1) = Profile(
        feed = "@$slug.ed25519",
        handle = "$slug.test",
        generatedName = "Generated $slug",
        displayName = name,
        bio = null,
        avatarSeed = ByteArray(32) { slug.hashCode().toByte() },
        hop = hop,
        followingCount = 0,
        followersCount = 0,
        postsCount = 0,
        isMe = hop == 0,
        iFollow = hop == 1,
        followsMe = false,
        blocked = false,
    )

    fun post(id: String, author: Profile, ts: Long, replyTo: Post? = null, text: String = "text $id", repostedBy: Profile? = null) = Post(
        id = id,
        author = author,
        text = text,
        ts = ts,
        replyTo = replyTo?.id,
        replyToHandle = replyTo?.author?.handle,
        quote = null,
        replyCount = 0,
        likeCount = 0,
        repostCount = 0,
        likedByMe = false,
        repostedByMe = false,
        repostedBy = repostedBy,
        parent = replyTo?.let { QuotedPost(it.id, it.author, it.text, it.ts) },
    )

    fun group(id: String, kind: NotificationKind, ts: Long, read: Boolean, vararg actors: Profile, count: Int = actors.size) =
        NotificationGroup(id, kind, kind.priority, actors.toList(), count, null, ts, read)
}
