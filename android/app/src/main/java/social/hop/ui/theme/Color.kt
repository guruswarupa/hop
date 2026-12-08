package social.hop.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

@Immutable
data class HopColors(
    val background: Color,
    val surface: Color,
    /** Slightly raised fill: inputs, chat bubbles from others, chips. */
    val raised: Color,
    val text: Color,
    val secondary: Color,
    /** Placeholder text and disabled glyphs. */
    val tertiary: Color,
    val hairline: Color,
    val accent: Color,
    val onAccent: Color,
    /** The accent when it has to carry text: persimmon itself is too light on paper. */
    val accentText: Color,
    /** Background of the accent when used as a soft tint (selected rows, own-post marker). */
    val accentSoft: Color,
    val danger: Color,
    val avatarRim: Color,
    val scrim: Color,
    val isDark: Boolean,
    /** Notification type colours: muted, distinct, ≥ 4.5:1 on the background. Icons only, never fills. */
    val kind: KindColors,
)

@Immutable
data class KindColors(
    val reply: Color,
    val mention: Color,
    val quote: Color,
    val like: Color,
    val repost: Color,
    val follow: Color,
)

val LightKindColors = KindColors(
    reply = Color(0xFF3F6A9C),
    mention = Color(0xFF6E58A8),
    quote = Color(0xFF2F7A72),
    like = Color(0xFFB2465E),
    repost = Color(0xFF3D7F4A),
    follow = Color(0xFF8A6416),
)

val DarkKindColors = KindColors(
    reply = Color(0xFF8EAEDB),
    mention = Color(0xFFB5A3E0),
    quote = Color(0xFF7FC2B8),
    like = Color(0xFFE38FA2),
    repost = Color(0xFF8CC79A),
    follow = Color(0xFFD9B36A),
)

val LightColors = HopColors(
    background = Color(0xFFFAF8F5),
    surface = Color(0xFFFFFFFF),
    raised = Color(0xFFF1EEE9),
    text = Color(0xFF111214),
    secondary = Color(0xFF6B6B70),
    tertiary = Color(0xFFA3A1A0),
    hairline = Color(0xFFE7E4DE),
    accent = Color(0xFFFF5B2E),
    onAccent = Color(0xFF111214),
    accentText = Color(0xFFC2410C),
    accentSoft = Color(0xFFFFEDE6),
    danger = Color(0xFFD7263D),
    avatarRim = Color(0x14111214),
    scrim = Color(0x66111214),
    isDark = false,
    kind = LightKindColors,
)

val DarkColors = HopColors(
    background = Color(0xFF0B0B0C),
    surface = Color(0xFF161618),
    raised = Color(0xFF1C1C1F),
    text = Color(0xFFF2F1EE),
    secondary = Color(0xFF8E8E93),
    tertiary = Color(0xFF5A5A5F),
    hairline = Color(0xFF232326),
    accent = Color(0xFFFF6A3D),
    onAccent = Color(0xFF0B0B0C),
    accentText = Color(0xFFFF6A3D),
    accentSoft = Color(0xFF2A1710),
    danger = Color(0xFFFF5A6E),
    avatarRim = Color(0x1FFFFFFF),
    scrim = Color(0x99000000),
    isDark = true,
    kind = DarkKindColors,
)
