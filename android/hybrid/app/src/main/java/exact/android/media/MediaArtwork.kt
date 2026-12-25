package exact.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.os.Handler
import android.os.Looper
import exact.android.images.AppFiles
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.roundToInt

private const val TYPES = ".png .jpg .jpeg .webp .gif .bmp .heic .heif"
private const val LIMIT = 16 * 1024 * 1024

/** Loads the picture that the system's controls show for a player. */
internal class MediaArtwork {
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var address = ""
    private var picture: Bitmap? = null

    /** The picture of this address, or null until `loaded` runs. */
    fun at(context: Context, next: String, loaded: () -> Unit): Bitmap? {
        if (next == address) return picture
        address = next
        picture = null
        if (next.isEmpty()) return null
        val app = context.applicationContext
        thread(name = "media-artwork") {
            val bitmap = runCatching { load(app, next) }.getOrNull() ?: return@thread
            main.post {
                if (address == next) {
                    picture = bitmap
                    loaded()
                }
            }
        }
        return null
    }

    fun clear() {
        address = ""
        picture = null
    }

    /** Decodes no more pixels than Android keeps, which are 320 dp on each side. */
    private fun load(context: Context, wanted: String): Bitmap? {
        val source = if (wanted.startsWith("app:/")) {
            val file = AppFiles.forApp(context.filesDir, context.cacheDir).path(wanted) ?: return null
            ImageDecoder.createSource(file.toFile())
        } else if (wanted.contains("://")) {
            ImageDecoder.createSource(ByteBuffer.wrap(fetch(wanted) ?: return null))
        } else {
            ImageDecoder.createSource(context.assets, normalizeBundledAssetPath(wanted, TYPES) ?: return null)
        }
        val side = 320f * context.resources.displayMetrics.density
        return ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
            val scale = side / maxOf(info.size.width, info.size.height)
            fun shown(size: Int) = (size * scale).roundToInt().coerceAtLeast(1)
            if (scale < 1f) decoder.setTargetSize(shown(info.size.width), shown(info.size.height))
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }
    }

    /** Gives up on a file over the limit, and on a picture that nobody wants any more. */
    private fun fetch(wanted: String): ByteArray? {
        val connection = URL(wanted).openConnection() as? HttpURLConnection ?: return null
        connection.connectTimeout = 15_000
        connection.readTimeout = 15_000
        try {
            val bytes = ByteArrayOutputStream()
            val part = ByteArray(16 * 1024)
            connection.inputStream.use { input ->
                while (bytes.size() <= LIMIT && wanted == address) {
                    val count = input.read(part)
                    if (count < 0) return bytes.toByteArray()
                    bytes.write(part, 0, count)
                }
            }
            return null
        } finally {
            connection.disconnect()
        }
    }
}
