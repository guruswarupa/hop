package social.hop.ui.components

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.hop.data.model.PostImage
import social.hop.media.ViewerRequest
import social.hop.ui.common.LocalAppContainer
import social.hop.ui.theme.HopTheme
import kotlin.math.abs

/**
 * Full-screen images: swipe between them, pinch or double-tap to zoom, drag
 * down (or up) to put them away.
 */
@Composable
fun ImageViewer(request: ViewerRequest, onDismiss: () -> Unit) {
    val pager = rememberPagerState(initialPage = request.index) { request.images.size }
    val dismiss = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val threshold = with(density) { 120.dp.toPx() }
    val reduced = HopTheme.reducedMotion
    BackHandler(onBack = onDismiss)
    val fade = (1f - abs(dismiss.value) / (threshold * 3f)).coerceIn(0f, 1f)
    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.96f * fade))
            .testTag("image-viewer"),
    ) {
        HorizontalPager(pager, Modifier.fillMaxSize(), key = { request.images[it].hash }) { page ->
            ZoomableImage(
                request.images[page],
                onDrag = { dy -> scope.launch { dismiss.snapTo(dismiss.value + dy) } },
                onDragEnd = {
                    scope.launch {
                        if (abs(dismiss.value) > threshold) {
                            onDismiss()
                        } else {
                            dismiss.animateTo(0f, if (reduced) androidx.compose.animation.core.snap() else spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow))
                        }
                    }
                },
                translationY = dismiss.value,
            )
        }
        Row(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.statusBars)
                .padding(horizontal = 4.dp, vertical = 4.dp)
                .graphicsLayer { alpha = fade },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HopIconButton(HopIcons.Close, "Close", onDismiss, tint = Color.White, modifier = Modifier.testTag("viewer-close"))
            Spacer(Modifier.weight(1f))
            if (request.images.size > 1) {
                Text(
                    "${pager.currentPage + 1} of ${request.images.size}",
                    style = HopTheme.type.label,
                    color = Color.White.copy(alpha = 0.8f),
                    modifier = Modifier.padding(end = 16.dp),
                )
            }
        }
    }
}

@Composable
private fun ZoomableImage(image: PostImage, onDrag: (Float) -> Unit, onDragEnd: () -> Unit, translationY: Float) {
    val store = LocalAppContainer.current.images
    var bitmap by remember(image.hash) { mutableStateOf<ImageBitmap?>(store.cachedFull(image.hash) ?: store.preview(image)) }
    var isFull by remember(image.hash) { mutableStateOf(store.cachedFull(image.hash) != null) }
    LaunchedEffect(image.hash) { store.full(image.hash, 2048)?.let { bitmap = it; isFull = true } }
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    val scope = rememberCoroutineScope()
    val zoomAnim = remember { Animatable(1f) }
    Box(
        Modifier
            .fillMaxSize()
            .pointerInput(image.hash) {
                detectTapGestures(onDoubleTap = { tap ->
                    scope.launch {
                        val target = if (scale > 1.1f) 1f else 2.5f
                        val start = scale
                        val startOffset = offset
                        val center = Offset(size.width / 2f, size.height / 2f)
                        val endOffset = if (target == 1f) Offset.Zero else (center - tap) * (target - 1f)
                        zoomAnim.snapTo(0f)
                        zoomAnim.animateTo(1f, spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)) {
                            scale = start + (target - start) * value
                            offset = startOffset + (endOffset - startOffset) * value
                        }
                    }
                })
            }
            .pointerInput(image.hash) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    var dismissing = false
                    var decided = false
                    do {
                        val event = awaitPointerEvent()
                        val pointers = event.changes.count { it.pressed }
                        val zoom = event.calculateZoom()
                        val pan = event.calculatePan()
                        if (pointers >= 2 || scale > 1.01f) {
                            // Zooming and panning a zoomed image: ours.
                            val centroid = event.calculateCentroid()
                            val newScale = (scale * zoom).coerceIn(1f, 5f)
                            val center = Offset(size.width / 2f, size.height / 2f)
                            offset = (offset + pan + (centroid - center - offset) * (1 - newScale / scale)).let { o ->
                                val maxX = size.width * (newScale - 1) / 2f
                                val maxY = size.height * (newScale - 1) / 2f
                                Offset(o.x.coerceIn(-maxX, maxX), o.y.coerceIn(-maxY, maxY))
                            }
                            scale = newScale
                            event.changes.forEach { if (it.positionChange() != Offset.Zero) it.consume() }
                        } else if (!decided) {
                            val d = event.changes.firstOrNull()?.positionChange() ?: Offset.Zero
                            if (abs(d.y) > 6f || abs(d.x) > 6f) {
                                decided = true
                                dismissing = abs(d.y) > abs(d.x) * 1.3f
                            }
                        }
                        if (dismissing) {
                            event.changes.forEach { onDrag(it.positionChange().y); it.consume() }
                        }
                    } while (event.changes.any { it.pressed })
                    if (dismissing) onDragEnd()
                    if (scale < 1.02f) {
                        scale = 1f
                        offset = Offset.Zero
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        bitmap?.let {
            Image(
                it,
                null,
                contentScale = ContentScale.Fit,
                filterQuality = FilterQuality.High,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        scaleX = scale
                        scaleY = scale
                        translationX = offset.x
                        this.translationY = offset.y + translationY
                        // Until the full image is here, the tiny preview is shown soft, never blocky.
                        if (!isFull && android.os.Build.VERSION.SDK_INT >= 31) {
                            renderEffect = android.graphics.RenderEffect.createBlurEffect(60f, 60f, android.graphics.Shader.TileMode.CLAMP).asComposeRenderEffect()
                            clip = true
                        } else {
                            renderEffect = null
                        }
                    }
                    .testTag(if (isFull) "viewer-full" else "viewer-image"),
            )
        }
    }
}
