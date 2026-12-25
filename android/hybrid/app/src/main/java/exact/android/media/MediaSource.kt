package exact.android

import android.content.Context
import android.media.MediaPlayer
import android.net.Uri
import exact.android.images.AppFiles
import java.io.FileInputStream

/**
 * Gives a new player the `src` of a `video` or an `audio`: a bundled asset, a file in the app's
 * storage or a web address. False means that no player may open it.
 * `types` are the extensions of a bundled asset, as in `.mp4 .m4v`. `address` maps a web address to the server that answers for it.
 */
internal fun MediaPlayer.open(
    context: Context,
    src: String,
    bundled: Boolean,
    types: String,
    address: (String) -> String,
): Boolean {
    if (bundled) {
        val asset = normalizeBundledAssetPath(src, types) ?: return false
        context.assets.openFd(asset).use { setDataSource(it.fileDescriptor, it.startOffset, it.length) }
    } else if (src.startsWith("app:/")) {
        val file = AppFiles.forApp(context.filesDir, context.cacheDir).path(src) ?: return false
        FileInputStream(file.toFile()).use { setDataSource(it.fd) }
    } else {
        val uri = Uri.parse(address(src).trim())
        val scheme = uri.scheme?.lowercase()
        if (scheme != "https" && scheme != "http" || uri.host.isNullOrEmpty()) return false
        setDataSource(context, uri)
    }
    return true
}

internal fun normalizeBundledAssetPath(raw: String, types: String): String? {
    var rel = raw.trim()
    while (rel.startsWith("./")) rel = rel.substring(2)
    while (rel.startsWith("/")) rel = rel.substring(1)
    if (rel.startsWith("assets/")) rel = rel.substring("assets/".length)
    if (rel.isEmpty() || rel.contains('\\')) return null
    if (rel.split('/').any { it.isEmpty() || it.startsWith('.') }) return null
    return if (types.split(' ').any { rel.endsWith(it, ignoreCase = true) }) "app_assets/$rel" else null
}
