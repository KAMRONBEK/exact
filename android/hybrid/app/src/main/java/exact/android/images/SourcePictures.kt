package exact.android.images

import android.graphics.ImageDecoder
import android.util.Size
import exact.android.ExactActivity
import exact.android.PictureCacheActivity
import exact.android.HTTP_FAIL_CATEGORY_PROTOCOL
import exact.android.HTTP_FAIL_DECODE
import exact.android.HttpReply
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

internal const val SOURCE_PICTURES = true

private const val SCHEME = "picture:"

/** The pictures that declared sources answered, each kept while a resource holds it (LLP 1162.003 D3). */
internal class SourcePictures {
    /** By request. A request that waits for its reply has an empty file, and a released one has none. */
    private val files = ConcurrentHashMap<Long, ByteArray>()
    private var released = ArrayList<String>()
    private val waiting = ByteArray(0)

    /** For the main thread. The owner can drain a session before the activity has made its store. */
    lateinit var images: ImageStore
    private val readers = ThreadPoolExecutor(2, 2, 15L, TimeUnit.SECONDS, LinkedBlockingQueue()) { task ->
        Thread(task, "ExactPicture").apply { isDaemon = true }
    }.apply { allowCoreThreadTimeOut(true) }

    /** Reads the reply to request [id] on a thread that can decode: its bytes stay here, and the engine gets an `Image`. */
    fun expect(id: Long): (HttpReply, (HttpReply) -> Unit) -> Unit {
        files[id] = waiting
        return { reply, give ->
            try {
                readers.execute { give(read(id, reply)) }
            } catch (_: RejectedExecutionException) {
                files.remove(id)
            }
        }
    }

    private fun read(id: Long, reply: HttpReply): HttpReply {
        val bytes = reply.body
        if (!reply.ok || bytes == null || reply.status !in 200..299) {
            files.remove(id)
            return reply
        }
        // A released request left meanwhile, so nobody needs its size.
        val size = if (files.containsKey(id)) sizeOf(bytes) else null
        if (size == null || !files.replace(id, waiting, bytes)) {
            files.remove(id)
            val message = "the reply is no picture"
            return HttpReply(0, emptyList(), null, HTTP_FAIL_DECODE, message, HTTP_FAIL_CATEGORY_PROTOCOL)
        }
        val image = """{"src":"$SCHEME$id","width":${size.width},"height":${size.height}}"""
        return HttpReply(reply.status, emptyList(), image.toByteArray())
    }

    /** The upright size of a picture that the system can decode to its end. */
    private fun sizeOf(bytes: ByteArray): Size? = try {
        var size: Size? = null
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
            size = info.size
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            decoder.setTargetSampleSize((maxOf(info.size.width, info.size.height) / 64).coerceAtLeast(1))
        }.recycle()
        size
    } catch (_: Exception) {
        null
    } catch (_: OutOfMemoryError) {
        null
    }

    fun bytes(url: String): ByteArray? {
        if (!url.startsWith(SCHEME)) return null
        return files[url.substring(SCHEME.length).toLongOrNull() ?: return null]?.takeIf { it.isNotEmpty() }
    }

    /** Frees the picture of request [id], if it has one. The owner calls this and [takeReleased]. */
    fun release(id: Long) {
        if (files.remove(id)?.isNotEmpty() == true) released.add("$SCHEME$id")
    }

    /** The addresses released since the last call. A scene that is still on screen can show their pixels. */
    fun takeReleased(): List<String> {
        if (released.isEmpty()) return emptyList()
        return released.also { released = ArrayList() }
    }

    fun shutdown() {
        readers.shutdownNow()
        files.clear()
    }
}

/** Holds the pictures of the window's session. */
open class SourcePictureActivity : PictureCacheActivity() {
    internal val sourcePictures = SourcePictures()

    override fun onDestroy() {
        sourcePictures.shutdown()
        super.onDestroy()
    }
}

internal fun ExactActivity.showSourcePictures(images: ImageStore) {
    images.pictures = sourcePictures
    sourcePictures.images = images
}

internal fun ExactActivity.readPicture(id: Long) = sourcePictures.expect(id)

internal fun ExactActivity.releasePicture(id: Long) = sourcePictures.release(id)

/** Drops the pixels of released pictures. The scene that no longer shows them must have arrived. */
internal fun ExactActivity.forgetPictures() {
    val released = sourcePictures.takeReleased()
    if (released.isNotEmpty()) postOwnerResult { if (!activityDestroyed) released.forEach(sourcePictures.images::forget) }
}
