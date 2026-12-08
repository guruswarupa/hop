package social.hop.ui.common

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.hop.media.ImageCodec

/**
 * Where pictures come from. The app uses the system Photo Picker and camera; UI
 * tests provide their own source so they never leave the app.
 */
fun interface TestImageSource {
    fun images(count: Int): List<Bitmap>
}

val LocalTestImageSource = staticCompositionLocalOf<TestImageSource?> { null }

/** Launchers for picking from the gallery (up to [max]) and taking a photo. */
class ImagePickers(val pick: (max: Int) -> Unit, val takePhoto: () -> Unit)

/**
 * Remembers the Photo Picker and camera launchers. Results arrive decoded, long
 * edge near [maxEdge], on the main thread via [onImages].
 */
@Composable
fun rememberImagePickers(maxEdge: Int, onImages: (List<Bitmap>) -> Unit, onError: (String) -> Unit = {}): ImagePickers {
    val test = LocalTestImageSource.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    fun decode(uris: List<Uri>) {
        if (uris.isEmpty()) return
        scope.launch {
            val decoded = withContext(Dispatchers.IO) {
                uris.mapNotNull { runCatching { ImageCodec.decode(context, it, maxEdge) }.getOrNull() }
            }
            if (decoded.isEmpty()) onError("Couldn't open that image") else onImages(decoded)
        }
    }
    val single = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> decode(listOfNotNull(uri)) }
    val multi = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(4)) { uris -> decode(uris) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicturePreview()) { bmp -> if (bmp != null) onImages(listOf(bmp)) }
    // The manifest declares CAMERA (for QR scanning), so the camera intent needs the permission granted.
    val cameraPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) camera.launch(null) else onError("Hop needs the camera to take a photo")
    }
    return remember(test) {
        if (test != null) {
            ImagePickers(pick = { n -> onImages(test.images(n)) }, takePhoto = { onImages(test.images(1)) })
        } else {
            ImagePickers(
                pick = { max ->
                    val request = PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
                    if (max <= 1) single.launch(request) else multi.launch(request)
                },
                takePhoto = {
                    if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                        camera.launch(null)
                    } else {
                        cameraPermission.launch(Manifest.permission.CAMERA)
                    }
                },
            )
        }
    }
}
