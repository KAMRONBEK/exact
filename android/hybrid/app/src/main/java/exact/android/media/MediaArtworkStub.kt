package exact.android

import android.content.Context
import android.graphics.Bitmap

@Suppress("UNUSED_PARAMETER")
internal class MediaArtwork {
    fun at(context: Context, next: String, loaded: () -> Unit): Bitmap? = null
    fun clear() {}
}
