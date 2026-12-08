package social.hop

import social.hop.data.model.Profile

/** A peer two phones would call: one hop away, mutual follow. */
fun testPeer(name: String = "Willow Skylark") = Profile(
    feed = "@" + "a".repeat(52),
    handle = name.lowercase().replace(' ', '.') + ".aaaa",
    generatedName = name,
    displayName = null,
    bio = null,
    avatarSeed = ByteArray(32) { it.toByte() },
    hop = 1,
    followingCount = 1,
    followersCount = 1,
    postsCount = 0,
    isMe = false,
    iFollow = true,
    followsMe = true,
    blocked = false,
)
