package exact.android

import android.content.Context
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL

/** The most bytes of signed metadata the native side reads (`METADATA_JSON_LIMIT`). */
private const val METADATA_BYTES = 256L * 1024

/** Runs one [step] of taking an update. No failure ends the app, not even too little memory. */
internal inline fun attempt(step: () -> Unit) {
    try {
        step()
    } catch (failure: Throwable) {
        Log.w(ExactDelivery.TAG, "No update: ${failure.message}")
    }
}

/**
 * One check of the origin in `delivery.json`. The native side verifies the metadata before any
 * file is requested, and each file before the release is selected for the next launch.
 */
internal class UpdateDownload(private val app: Context, private val session: Long) {
    fun run() {
        val bootstrap = app.assets.open("delivery.json").use { it.readBytes() }
        val origin = URL(JSONObject(String(bootstrap)).getString("origin"))
        val metadata = java.io.ByteArrayOutputStream()
        get(origin).use { copy(it, METADATA_BYTES, metadata) }
        val missing = String(DeliveryNative.stage(session, metadata.toByteArray())).lines()
        for (line in missing.filter { it.isNotEmpty() }) {
            val (digest, bytes) = line.split(' ')
            val embedded = line.split(' ', limit = 3).getOrNull(2)
            val file = File(app.cacheDir, "exact-update-$digest")
            try {
                val source = if (embedded != null) app.assets.open(embedded) else get(URL(origin, "blobs/$digest"))
                source.use { input -> file.outputStream().use { copy(input, bytes.toLong(), it) } }
                DeliveryNative.blob(session, digest, file.path)
            } finally {
                file.delete()
            }
        }
        DeliveryNative.activate(session)
        Log.i(ExactDelivery.TAG, "The newest update is ready. Running ${String(DeliveryNative.status(session))}")
    }

    private fun get(url: URL): InputStream {
        val request = url.openConnection() as HttpURLConnection
        request.instanceFollowRedirects = false
        request.useCaches = false
        request.connectTimeout = 30_000
        request.readTimeout = 30_000
        request.setRequestProperty("Accept-Encoding", "identity")
        if (request.responseCode != 200) {
            request.disconnect()
            throw IOException("$url returned HTTP ${request.responseCode}")
        }
        return request.inputStream
    }

    /** Copies a body that must not be longer than its signed length. */
    private fun copy(input: InputStream, limit: Long, output: OutputStream) {
        val buffer = ByteArray(16 * 1024)
        var left = limit
        while (true) {
            val count = input.read(buffer)
            if (count < 0) return
            left -= count
            if (left < 0) throw IOException("The body is longer than $limit bytes")
            output.write(buffer, 0, count)
        }
    }
}
