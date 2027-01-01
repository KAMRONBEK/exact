package exact.android

import android.content.ContextWrapper
import android.graphics.Bitmap
import exact.android.images.IMAGE_LOAD
import exact.android.images.ImageDiskCache
import exact.android.images.ImageResults
import exact.android.images.ImageStore
import exact.android.images.shrunk
import exact.android.images.shrunkSide
import java.awt.image.BufferedImage
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.imageio.ImageIO

/** After random scrolls, the boxes that were kept say the same of each picture as a whole look at the scene. */
private fun aScrollChangesOnlyTheDistances() {
    val random = java.util.Random(7)
    val scene = SceneState()
    fun add(id: Int, parent: Int, make: SceneNode.() -> Unit) {
        val node = SceneNode(id).apply(make)
        node.parentId = parent
        scene.nodes[id] = node
        if (node.isScrollable) scene.scrollableIds.add(id)
        if (node.kind == KIND_IMAGE) scene.imageNodesByUrl.getOrPut(node.imageUrl) { linkedSetOf() }.add(id)
    }
    fun SceneNode.at(left: Float, top: Float, wide: Float, high: Float) {
        x = left
        y = top
        width = wide
        height = high
    }
    add(1, 0) {
        flags = FLAG_SCROLLS
        at(0f, 0f, 400f, 800f)
    }
    for (shelf in 0 until 30) {
        add(100 + shelf, 1) {
            if (shelf % 3 != 0) flags = FLAG_SCROLLS
            at(20f, shelf * 300f, 360f, 280f)
            if (shelf % 7 == 6) gestureSpec = "pan"
        }
        // Some show one picture in several places.
        for (nth in 0 until 12) add(1000 + shelf * 12 + nth, 100 + shelf) {
            kind = KIND_IMAGE
            at(nth * 170f, 10f, 160f, 200f)
            imageUrl = "https://images.example.test/${if (nth % 4 == 0) nth else shelf * 12 + nth}.png"
        }
    }
    scene.revision = 1
    fun boxes() = PictureBoxes(1, 1f, 400f, 800f).also { it.collect(scene, { false }, { false }) }
    val kept = boxes()
    repeat(200) {
        for (id in scene.scrollableIds) if (random.nextInt(3) == 0) scene.nodes.getValue(id).run {
            if (id == 1) scrollY = random.nextFloat() * 8200f else scrollX = random.nextFloat() * 1700f
        }
        kept.look(scene)
        val whole = boxes()
        whole.look(scene)
        fun PictureBoxes.said() = specs.map { listOf(it.url, it.away, it.isNear, it.priority) }
        check(kept.said() == whole.said()) { "after scroll $it" }
        check(kept.specs.any { it.isNear } && kept.specs.any { !it.isNear })
    }
}

/** A page of many screens, with more pictures than the cache has room for. */
internal object ImageRoomTest {
    private const val SIDE = 1024
    /** The uniform renderer has room for twice the pixels, and at this size has each picture as its file has it. */
    private const val FILE_SIDE = 1440
    private const val PICTURES = 20

    fun run() {
        aScrollChangesOnlyTheDistances()
        // The cache has to know the size of a picture before it is decoded.
        for (side in listOf(96, 191, 192, 777, 1500)) for (target in listOf(96, 333)) {
            if (side < target) continue
            val shrunk = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888).shrunk(target, target, exact = false)
            check(shrunk.width == shrunkSide("image/png", side, target)) { "$side for $target became ${shrunk.width}" }
        }
        val root = Files.createTempDirectory("image-room").toFile()
        val context = object : ContextWrapper(null) {
            override fun getCacheDir(): File = root
            override fun getFilesDir(): File = File(root, "files")
        }
        val photo = ByteArrayOutputStream().also {
            ImageIO.write(BufferedImage(FILE_SIDE, FILE_SIDE, BufferedImage.TYPE_INT_RGB), "png", it)
        }.toByteArray()
        val asked = ConcurrentHashMap<String, Int>()
        val transport = HttpTransport(object : HttpBackend {
            override fun execute(
                method: String, url: String, headers: List<Pair<String, String>>, body: ByteArray,
                maxBytes: Int, priority: Int, onDone: (HttpReply) -> Unit,
            ): HttpCallHandle {
                asked.merge(url, 1, Int::plus)
                onDone(HttpReply(200, listOf("Cache-Control" to "max-age=600"), photo))
                return object : HttpCallHandle {
                    override fun cancel() {}
                }
            }
        }, false)
        val ready = LinkedBlockingQueue<Unit>()
        val store = ImageStore(context, context.assets, transport, { it }) { ready.add(Unit) }
        try {
            fun field(name: String) = ImageStore::class.java.getDeclaredField(name).apply { isAccessible = true }.get(store)
            val flights = field("flights") as Map<*, *>
            val disk = field("diskCache") as ImageDiskCache
            val scene = SceneState()
            val loads = HashSet<Int>()
            store.results = ImageResults(scene) { _, request, settle ->
                check(request.kind.get() == IMAGE_LOAD && loads.add(request.mount.id))
                settle(false)
            }
            val page = SceneNode(100).apply {
                flags = FLAG_SCROLLS
                width = SIDE.toFloat()
            }
            scene.nodes[page.id] = page
            scene.scrollableIds.add(page.id)
            fun url(id: Int) = "https://images.example.test/$id.png"
            for (id in 1..PICTURES) {
                scene.nodes[id] = SceneNode(id).apply {
                    kind = KIND_IMAGE
                    parentId = page.id
                    y = (id - 1f) * SIDE
                    width = SIDE.toFloat()
                    height = SIDE.toFloat()
                    imageUrl = url(id)
                }
                scene.imageNodesByUrl[url(id)] = linkedSetOf(id)
            }
            scene.revision = 1
            /** How many pictures the screen has room for. */
            var screen = 1
            /** Shows the page as its pictures arrive, and returns those whose pixels did. */
            fun show(): List<Int> {
                page.height = screen.toFloat() * SIDE
                val arrived = ArrayList<String>()
                val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
                while (true) {
                    syncSceneImageDemands(scene, store, 1f, page.width, page.height)
                    store.drainReadyUrls(arrived)
                    // A worker posts its last batch before it removes the flight. Removal itself has no callback.
                    if (flights.isEmpty() && ready.isEmpty()) break
                    check(System.nanoTime() < deadline) { "still loading ${flights.keys}, received $arrived" }
                    ready.poll(50, TimeUnit.MILLISECONDS)
                }
                return arrived.map { it.substringAfterLast('/').removeSuffix(".png").toInt() }
            }
            fun here() = (1..PICTURES).filter { id ->
                var here = false
                store.looking { here = store.getUnlessGiven(url(id), SIDE, SIDE, FIT_FILL, asks = false) != null }
                here
            }
            check(show().sorted() == listOf(1, 2, 3, 4)) { "within two screens ${here()}" }
            check(loads == (1..PICTURES).toSet()) { "a picture that was not decoded had no load: $loads" }
            check(asked.size == PICTURES && asked.values.all { it == 1 }) { "$asked" }
            check(disk.awaitIdle()) { "pictures have not reached the disk cache" }
            check(show().isEmpty()) { "the page at rest decoded a picture again" }
            page.scrollY = SIDE.toFloat()
            check(show() == listOf(5)) { "after a scroll by a screen ${here()}" }
            // A drag can show the last one without a scroll.
            scene.nodes.getValue(PICTURES).gestureSpec = "pan"
            scene.revision++
            check(show() == listOf(PICTURES)) { "one that can move ${here()}" }
            scene.nodes.getValue(PICTURES).gestureSpec = ""

            // The cache has room for eight of the twelve that are within two screens of this one.
            screen = 4
            page.scrollY = 0f
            scene.revision++
            val first = (1..8).toList()
            check(show().sorted() == listOf(6, 7, 8) && here() == first) { "at the start ${here()}" }
            store.evicted { false }

            page.scrollY = 0.2f * SIDE
            check(show().isEmpty()) { "a short scroll chose other pictures" }
            page.scrollY = (PICTURES - 1f) * SIDE
            val last = (PICTURES - 7..PICTURES).toList()
            check(show().sorted() == last && here() == last) { "at the end ${here()}" }
            check(asked.values.all { it == 1 }) { "a decode asked the server again: $asked" }
            val gone = HashSet<String>()
            store.evicted(gone::add)
            check(!UNIFORM || gone == first.map(::url).toSet()) { "the renderer keeps what the cache dropped: $gone" }

            // Twelve on the screen at once need more room than the cache has otherwise.
            page.scrollY = 0f
            for (id in 1..12) scene.nodes.getValue(id).y = 0f
            scene.revision++
            check(show().sorted() == (1..12).toList() && here() == (1..12).toList()) { "all on the screen ${here()}" }
            check(show().isEmpty())
        } finally {
            store.shutdown()
            transport.shutdown()
            root.deleteRecursively()
        }
    }
}
