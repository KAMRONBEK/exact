package exact.android

import android.content.ContextWrapper
import exact.android.images.ImageDemandSpec
import exact.android.images.ImageStore
import exact.android.images.SourcePictures
import java.awt.image.BufferedImage
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.imageio.ImageIO

/** The pictures that sources answer, from the reply to the last cached size (LLP 1162.003). */
internal object SourcePicturesTest {
    private class Backend : HttpBackend {
        val waiting = LinkedBlockingQueue<Pair<Int, (HttpReply) -> Unit>>()

        override fun execute(
            method: String,
            url: String,
            headers: List<Pair<String, String>>,
            body: ByteArray,
            maxBytes: Int,
            priority: Int,
            onDone: (HttpReply) -> Unit,
        ): HttpCallHandle {
            check(headers == listOf("Authorization" to "Bearer ana")) { headers }
            waiting.add(maxBytes to onDone)
            return object : HttpCallHandle {
                override fun cancel() {}
            }
        }
    }

    private val root: File = Files.createTempDirectory("source-pictures").toFile()
    private val backend = Backend()
    private val transport = HttpTransport(backend, false)
    private val owner = LinkedBlockingQueue<() -> Unit>()
    private val ui = LinkedBlockingQueue<() -> Unit>()
    private val pictures = SourcePictures()
    private val answers = HashMap<Long, HttpReply>()
    private val failures = HashMap<Long, Int>()
    private val coordinator = OwnerHttpCoordinator(
        transport,
        {},
        { id, reply -> answers.put(id, reply) == null },
        { id, kind, _ -> failures[id] = kind },
    )

    private val png = ByteArrayOutputStream().also {
        ImageIO.write(BufferedImage(40, 30, BufferedImage.TYPE_INT_RGB), "png", it)
    }.toByteArray()

    private fun ask(id: Long, kept: PictureCache.Entry? = null) = coordinator.dispatch(
        id = id,
        method = "GET",
        url = "https://photos.example/$id",
        headers = listOf("Authorization" to "Bearer ana"),
        body = ByteArray(0),
        maxBytes = IMAGE_BODY_CEILING_BYTES,
        scheduleOwner = { owner.add(it) },
        onAfterReply = {},
        read = kept?.receive({ it.run() }, pictures.expect(id)) ?: pictures.expect(id),
    )

    private fun reply(reply: HttpReply) {
        val (most, done) = backend.waiting.poll(5, TimeUnit.SECONDS)!!
        check(most == 16 shl 20) { most }
        done(reply)
    }

    private fun LinkedBlockingQueue<() -> Unit>.next() = checkNotNull(poll(5, TimeUnit.SECONDS)) { "nothing arrived" }()

    private fun held(store: ImageStore): Int {
        val cache = ImageStore::class.java.getDeclaredField("cache").apply { isAccessible = true }.get(store)
        return (cache as android.util.LruCache<*, *>).snapshot().size
    }

    private fun files(): Int {
        val files = SourcePictures::class.java.getDeclaredField("files").apply { isAccessible = true }.get(pictures)
        return (files as Map<*, *>).size
    }

    /** What the activity does with the released requests of the engine, once their scene has gone. */
    private fun release(store: ImageStore, ids: LongRange) {
        for (id in ids) {
            coordinator.abortOnOwner(id)
            pictures.release(id)
        }
        pictures.takeReleased().forEach(store::forget)
    }

    private fun testTwoHundredThumbnails(store: ImageStore) {
        for (page in 0L until 20L) {
            val ids = page * 10 + 1..page * 10 + 10
            ids.forEach(::ask)
            repeat(10) { reply(HttpReply(200, emptyList(), png)) }
            repeat(10) { owner.next() }
            val urls = ids.map { id ->
                val image = String(answers.getValue(id).body!!)
                check(image == """{"src":"picture:$id","width":40,"height":30}""") { image }
                "picture:$id"
            }
            store.syncSceneNodes(urls.map { ImageDemandSpec(it, 10, 10, 0, HTTP_PRIORITY_HIGH) }, page)
            while (urls.any { store.getOrFetch(it, 10, 10) == null }) ui.next()
            check(held(store) == 10 && files() == 10) { "page $page: ${held(store)} sizes of ${files()} pictures" }
            store.syncSceneNodes(emptyList(), page)
            release(store, ids)
        }
        check(held(store) == 0 && files() == 0) { "${held(store)} sizes of ${files()} pictures are left" }
    }

    private fun testReplies() {
        val svg = """<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"/>""".toByteArray()
        for ((id, body) in listOf(301L to svg, 302L to "<p>Sign in".toByteArray(), 303L to png.copyOf(60))) {
            ask(id)
            reply(HttpReply(200, emptyList(), body))
            owner.next()
            check(failures[id] == HTTP_FAIL_DECODE) { "$id: ${failures[id]}" }
        }
        ask(304)
        reply(HttpReply(0, emptyList(), null, HTTP_FAIL_REFUSED, "body-ceiling"))
        owner.next()
        check(failures[304] == HTTP_FAIL_REFUSED)
        // The engine reads another status as it does for JSON.
        ask(305)
        reply(HttpReply(401, emptyList(), "{}".toByteArray()))
        owner.next()
        check(answers.getValue(305).status == 401)
        check(files() == 0) { "a failed request keeps ${files()} entries" }
    }

    /** Its row left the list before the bytes came. */
    private fun testLateReply(store: ImageStore) {
        ask(400)
        val (_, done) = backend.waiting.poll(5, TimeUnit.SECONDS)!!
        release(store, 400L..400L)
        val late = pictures.expect(401)
        pictures.release(401)
        late(HttpReply(200, emptyList(), png)) { reply -> owner.add { failures[401] = reply.failureKind } }
        owner.next()
        done(HttpReply(200, emptyList(), png))
        check(400L !in answers && files() == 0)
    }

    private fun testKeptPictures() {
        val folder = File(root, "pictures")
        fun open() = PictureCache(folder, root).apply { observe("one") }
        var cache = open()
        fun entry(source: String = "thumb", url: String = "url", refresh: Boolean = false) =
            checkNotNull(cache.entry(source, url, refresh))
        val ok = HttpReply(200, listOf("Vary" to "Accept-Encoding"), png)
        entry().save(ok)
        cache = open()
        check(entry().read()!!.contentEquals(png))
        check(entry(source = "large").read() == null && entry(url = "other").read() == null)
        ask(501, entry(url = "pending"))
        val (_, held) = checkNotNull(backend.waiting.poll(5, TimeUnit.SECONDS))
        cache.observe("two")
        check(entry().read() == null)
        cache.observe("one")
        held(ok)
        owner.next()
        pictures.release(501)
        check(entry(url = "pending").read() == null)
        ask(502, open().entry("thumb", "late", false))
        val (_, late) = checkNotNull(backend.waiting.poll(5, TimeUnit.SECONDS))
        cache.observe("")
        cache.observe("one")
        late(ok)
        owner.next()
        pictures.release(502)
        pictures.takeReleased()
        check(entry(url = "late").read() == null && entry().read() == null)
        for (header in listOf("Cache-Control" to "private, No-Store", "cache-control" to "no-cache",
            "Cache-Control" to "max-age = 0", "Vary" to "Authorization")) {
            entry().save(ok)
            entry(refresh = true).save(HttpReply(200, listOf(header), png))
            check(entry().read() == null)
        }
        entry().save(HttpReply(503, emptyList(), png))
        check(entry().read() == null)
        entry().save(ok)
        folder.walk().single { it.isFile && !it.name.startsWith('.') }.writeBytes(png.copyOf(30))
        val damaged = entry().read()!!
        ask(503, entry(refresh = true))
        reply(HttpReply(200, emptyList(), damaged))
        owner.next()
        check(failures[503] == HTTP_FAIL_DECODE && entry().read() == null)

        val directory = folder.listFiles()!!.single()
        val oldest = File(directory, "old")
        java.io.RandomAccessFile(oldest, "rw").use { it.setLength(128L shl 20) }
        cache = open()
        entry().save(ok)
        check(!oldest.exists() && entry().read()!!.contentEquals(png))
        repeat(4096) { entry(url = "url$it").save(ok) }
        check(entry().read() == null && entry(url = "url0").read() != null)
    }

    @JvmStatic
    fun main(args: Array<String>) {
        val context = object : ContextWrapper(null) {
            override fun getCacheDir(): File = root
            override fun getFilesDir(): File = File(root, "files")
        }
        lateinit var store: ImageStore
        store = ImageStore(context, context.assets, transport, { it }) { ui.add { store.drainReadyUrls(ArrayList()) } }
        store.pictures = pictures
        try {
            testKeptPictures()
            testTwoHundredThumbnails(store)
            testReplies()
            testLateReply(store)
        } finally {
            store.shutdown()
            transport.shutdown()
            pictures.shutdown()
            root.deleteRecursively()
        }
    }
}
