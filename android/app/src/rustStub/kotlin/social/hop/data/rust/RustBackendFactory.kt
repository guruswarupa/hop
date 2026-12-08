package social.hop.data.rust

import android.content.Context
import social.hop.data.HopBackend

/** Stub used when the native core isn't bundled (see app/build.gradle.kts). */
object RustBackendFactory {
    const val AVAILABLE = false
    fun create(context: Context): HopBackend? = null
}
