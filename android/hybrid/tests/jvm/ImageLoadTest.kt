package exact.android

import android.content.ContextWrapper
import exact.android.images.ImageStore
import java.awt.image.BufferedImage
import java.io.File
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.imageio.ImageIO

/** Runs with `images/Native.java`, which prints each event. */
internal object ImageLoadTest {
    @JvmStatic
    fun main(args: Array<String>) {
        load("assets/photo.png", "app_assets/photo.png")
        load("./assets/badge.SVG", "ExactImages/badge.SVG.png")
    }

    private fun load(url: String, asset: String) {
        val root = Files.createTempDirectory("image-load").toFile()
        val context = object : ContextWrapper(null) {
            override fun getCacheDir(): File = root
            override fun getFilesDir(): File = File(root, "files")
        }
        val picture = BufferedImage(40, 30, BufferedImage.TYPE_INT_RGB)
        ImageIO.write(picture, "png", File(root, asset).apply { parentFile.mkdirs() })
        val backend = object : HttpBackend {
            override fun execute(
                method: String,
                url: String,
                headers: List<Pair<String, String>>,
                body: ByteArray,
                maxBytes: Int,
                priority: Int,
                onDone: (HttpReply) -> Unit,
            ): HttpCallHandle = error("no network: $url")
        }
        val transport = HttpTransport(backend, false)
        val owner = OwnerGate("image-load")
        val ui = LinkedBlockingQueue<() -> Unit>()
        lateinit var store: ImageStore
        store = ImageStore(context, context.assets, transport, { it }) { ui.add { store.drainReadyUrls(ArrayList()) } }
        try {
            val scene = SceneState()
            var settled = false
            store.observeSizes(scene) { _, _, settle -> settle(false) }
            store.bindImageEvents(scene, owner, { 7L }, { 9L }) { settle ->
                ui.add {
                    settle()
                    settled = true
                }
            }
            scene.revision = 3
            scene.nodes[1] = SceneNode(1).apply {
                generation = 2
                kind = KIND_IMAGE
                imageUrl = url
                width = 10f
                height = 10f
            }
            scene.imageNodesByUrl[url] = hashSetOf(1)
            syncSceneImageDemands(scene, store, 1f, 100f, 100f)
            while (!settled) checkNotNull(ui.poll(5, TimeUnit.SECONDS)) { "no load event" }()
        } finally {
            store.shutdown()
            transport.shutdown()
            owner.close {}
            root.deleteRecursively()
        }
    }
}
