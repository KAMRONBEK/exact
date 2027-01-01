package exact.android

import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.Executor
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

internal const val PICTURE_CACHE = true

/** Only workers enter the store. Windows of one app serialize directory changes.
 * A sign-out retires the directory, including the destinations of pending writes. */
internal class PictureCache(private val root: File, private val lock: Any) {
    private var account: String? = null
    private var login = Any()
    private val writer = UUID.randomUUID().toString()
    private val sizes = LinkedHashMap<File, Long>()
    private var total = 0L

    // Recount only on launch or after another window took over writing.
    private fun claim(folder: File): Boolean {
        val marker = File(folder, ".writer")
        if (marker.length() == writer.length.toLong() && marker.readText() == writer) return true
        val files = folder.listFiles() ?: return false
        sizes.clear()
        total = 0L
        for (file in files.filter { !it.name.startsWith('.') }.sortedBy { it.lastModified() }) {
            val size = file.length()
            sizes[file] = size
            total += size
        }
        marker.writeText(writer)
        return true
    }

    private fun forget(file: File): Boolean {
        if (!file.delete() && file.exists()) return false
        total -= sizes.remove(file) ?: 0L
        return true
    }

    fun observe(id: String) = synchronized(lock) {
        if (id == account) return@synchronized
        account = id
        login = Any()
        if (id.isEmpty()) {
            sizes.clear()
            total = 0L
            // Retire all accounts before deleting the first picture.
            val retired = File(root.parentFile, ".retired-${UUID.randomUUID()}")
            if (root.renameTo(retired)) retired.deleteRecursively() else root.deleteRecursively()
        }
    }

    private fun directory(): File {
        root.listFiles()?.firstOrNull { it.isDirectory }?.let { return it }
        return File(root, UUID.randomUUID().toString()).also { it.mkdirs() }
    }

    private fun discard(file: File) {
        File(file.parentFile, ".writer").delete()
        file.delete()
    }

    fun entry(source: String, url: String, refresh: Boolean): Entry? = synchronized(lock) {
        val id = account?.takeIf { it.isNotEmpty() } ?: return null
        val hash = MessageDigest.getInstance("SHA-256")
        for (part in listOf(id, source, url)) {
            val bytes = part.toByteArray()
            hash.update(ByteBuffer.allocate(4).putInt(bytes.size).array())
            hash.update(bytes)
        }
        val name = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(hash.digest())
        val file = File(directory(), name)
        if (refresh) {
            // Discard before sending, even if the replacement cannot be stored.
            discard(file)
        }
        Entry(file, login)
    }

    inner class Entry(private val file: File, private val owner: Any) {
        fun read(): ByteArray? = synchronized(lock) {
            if (owner !== login || file.length() !in 1L..IMAGE_BODY_CEILING_BYTES.toLong()) return null
            try {
                file.readBytes()
            } catch (_: IOException) {
                null
            }
        }

        fun retry(
            tracker: PendingHttpTracker,
            id: Long,
            disk: Executor,
            bytes: ByteArray,
            download: () -> Unit,
        ) {
            // A released request also fails decoding. Its file may still be good.
            if (!tracker.complete(id)) return
            disk.execute {
                // Another window may have replaced the file during decode.
                synchronized(lock) {
                    if (read()?.contentEquals(bytes) == true) discard(file)
                }
            }
            download()
        }

        fun receive(
            disk: Executor,
            read: (HttpReply, (HttpReply) -> Unit) -> Unit,
        ): (HttpReply, (HttpReply) -> Unit) -> Unit = { reply, give ->
            read(reply) { answer ->
                if (answer.ok && reply.status == 200) disk.execute { save(reply) }
                give(answer)
            }
        }

        fun save(reply: HttpReply) {
            val bytes = reply.body ?: return
            if (!reply.ok || reply.status != 200 || bytes.size !in 1..IMAGE_BODY_CEILING_BYTES) return
            for ((key, value) in reply.headers) {
                for (field in value.split(',')) {
                    if (key.equals("Vary", true) && !field.trim().equals("Accept-Encoding", true)) return
                    if (key.equals("Cache-Control", true)) {
                        when (field.substringBefore('=').trim().lowercase()) {
                            "no-store", "no-cache" -> return
                            "max-age" -> {
                                val age = field.substringAfter('=').trim().trim('"').toLongOrNull()
                                if (age != null && age <= 0L) return
                            }
                        }
                    }
                }
            }
            synchronized(lock) {
                if (owner !== login) return
                val folder = file.parentFile ?: return
                val temp = File(folder, ".partial")
                try {
                    if (!claim(folder)) return
                    if (file in sizes && !forget(file)) return
                    while (sizes.size >= 4096 || total + bytes.size > 128L * 1024 * 1024) {
                        if (!forget(sizes.keys.first())) return
                    }
                    temp.writeBytes(bytes)
                    if (temp.renameTo(file)) {
                        sizes[file] = bytes.size.toLong()
                        total += bytes.size
                    }
                } catch (_: IOException) {
                    // Cache storage can disappear between any two operations.
                } finally {
                    temp.delete()
                }
            }
        }
    }
}

open class PictureCacheActivity : FileInputActivity() {
    internal val disk = ThreadPoolExecutor(
        1, 1, 15L, TimeUnit.SECONDS, LinkedBlockingQueue(), ThreadPoolExecutor.DiscardPolicy()
    ).apply { allowCoreThreadTimeOut(true) }
    internal val pictureFiles by lazy { PictureCache(File(cacheDir, "source-pictures"), application) }

    override fun onDestroy() {
        disk.shutdown()
        super.onDestroy()
    }
}

internal fun ExactActivity.dispatchPictureFrame(frame: ByteArray) =
    dispatchPictureFrame(frame, httpCoordinator.tracker, { account ->
        disk.execute { pictureFiles.observe(account) }
    }) { request, source, refresh ->
        if (source.isEmpty()) dispatchHttp(request) else dispatchKept(request, source, refresh)
    }

internal inline fun dispatchPictureFrame(
    frame: ByteArray,
    tracker: PendingHttpTracker,
    observe: (String) -> Unit,
    dispatch: (DecodedHttpRequest, String, Boolean) -> Unit,
): Boolean {
    val buffer = ByteBuffer.wrap(frame).order(ByteOrder.LITTLE_ENDIAN)
    val text = { ByteArray(buffer.int).also { buffer.get(it) }.toString(Charsets.UTF_8) }
    val account = text()
    val names = List(buffer.int) { text() to (buffer.get().toInt() != 0) }
    val requests = HttpTransport.decodeRequestsFrame(frame.copyOfRange(buffer.position(), frame.size))
    check(names.size == requests.size)
    observe(account)
    if (requests.isNotEmpty()) tracker.noteInitialHttp()
    requests.forEachIndexed { i, request ->
        val (source, refresh) = names[i]
        dispatch(request, if (account.isEmpty()) "" else source, refresh)
    }
    return requests.isNotEmpty()
}

private fun ExactActivity.dispatchKept(r: DecodedHttpRequest, source: String, refresh: Boolean) {
    val tracker = httpCoordinator.tracker
    tracker.register(r.id)
    val url = preloadCache.rewriteOrigin(r.url)
    val schedule: (() -> Unit) -> Unit = { task ->
        owner.execute { if (sessionHandle != 0L) task() }
    }
    disk.execute {
        val entry = pictureFiles.entry(source, url, refresh)
        val bytes = if (refresh) null else entry?.read()
        schedule {
            if (!tracker.complete(r.id)) return@schedule
            fun download() {
                val read = sourcePictures.expect(r.id)
                sendHttp(r, url, schedule, r.headers, entry?.receive(disk, read) ?: read, false)
            }
            if (entry == null || bytes == null) {
                download()
            } else {
                tracker.register(r.id)
                sourcePictures.expect(r.id)(HttpReply(200, emptyList(), bytes)) { answer ->
                    schedule {
                        if (!answer.ok) {
                            entry.retry(tracker, r.id, disk, bytes, ::download)
                        } else if (httpCoordinator.deliverOnOwner(r.id, answer)) drainOwner()
                    }
                }
            }
        }
    }
}
