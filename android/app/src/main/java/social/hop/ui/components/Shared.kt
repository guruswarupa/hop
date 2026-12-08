package social.hop.ui.components

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import social.hop.ui.theme.HopTheme

val LocalSharedScope = compositionLocalOf<SharedTransitionScope?> { null }
val LocalNavAnimatedScope = compositionLocalOf<AnimatedVisibilityScope?> { null }

/** Wall-clock "now" for relative timestamps; ticks every half minute at the root. */
val LocalNow = compositionLocalOf { System.currentTimeMillis() }

/**
 * Shared-element link between screens (avatar to profile, post to thread). A
 * no-op outside navigation, in previews, and with reduced motion.
 */
@Composable
fun Modifier.shared(key: String?): Modifier {
    val shared = LocalSharedScope.current
    val anim = LocalNavAnimatedScope.current
    if (key == null || shared == null || anim == null || HopTheme.reducedMotion) return this
    return with(shared) {
        this@shared.sharedElement(rememberSharedContentState(key), anim)
    }
}

/** Like [shared] but for containers whose content differs between the two screens. */
@Composable
fun Modifier.sharedBounds(key: String?): Modifier {
    val shared = LocalSharedScope.current
    val anim = LocalNavAnimatedScope.current
    if (key == null || shared == null || anim == null || HopTheme.reducedMotion) return this
    return with(shared) {
        this@sharedBounds.sharedBounds(rememberSharedContentState(key), anim)
    }
}
