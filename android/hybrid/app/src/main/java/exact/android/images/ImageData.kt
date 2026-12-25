package exact.android.images

import java.util.Base64

internal const val IMAGE_DATA = true

// Checked against Contract by android_raster_headers_match_contract.
private val imageDataHeaders = listOf(
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "data:image/webp;base64,",
    "data:image/gif;base64,",
)

internal fun imageDataHeader(url: String): String? {
    val start = url.indexOfFirst { it != ' ' }
    if (start < 0 || url[start] !in "dD") return null
    val header = imageDataHeaders.firstOrNull { url.startsWith(it, start, ignoreCase = true) } ?: return null
    // Kotlin's ignoreCase folds non-ASCII letters too.
    return header.takeIf { (start until start + it.length).all { i -> url[i].code < 128 } }
}

// The last group may encode one, two or three bytes. Check both sides of the conversion.
internal fun imageDataBytes(url: String, limit: Int): ByteArray? {
    val start = url.indexOf(',') + 1
    val end = url.indexOfLast { it != ' ' } + 1
    val size = end - start
    if (start == 0 || size !in 4..((limit + 2) / 3 * 4) || size % 4 != 0) return null
    return try {
        Base64.getDecoder().decode(url.substring(start, end)).takeIf { it.size <= limit }
    } catch (_: IllegalArgumentException) {
        null
    }
}
