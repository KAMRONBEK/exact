package exact.android

internal object FrameDocumentTest {
    @JvmStatic
    fun mount(canvas: ExactCanvasView) {
        val scene = canvas.scene
        val root = android.widget.FrameLayout(canvas.context)
        root.addView(canvas)
        val loads = mutableListOf<String>()
        val host = ExactFrameHost(root, scene, canvas) { _, _, _, src -> loads.add(src) }
        scene.videoTailHook = host
        val source = " https://example.com/".toByteArray()
        val frame = java.nio.ByteBuffer.allocate(13 + source.size).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        frame.putInt(0x46575845).putInt(3).put(2).putInt(source.size).put(source)
        val node = scene.nodes.getValue(3)
        node.kind = KIND_FRAME
        node.borderLeft = 20f
        node.borderTop = 10f
        frame.flip()
        host(frame)
        check(canvas.previewConflictCheck()?.invoke(1) == true)
        host.sync()
        check(root.indexOfChild(canvas) == 1)
        val mount = root.getChildAt(0) as android.widget.FrameLayout
        check(mount.pivotX == node.width / 2 - 20 && mount.pivotY == node.height / 2 - 10)
        val web = mount.getChildAt(0) as android.webkit.WebView
        check(!web.settings.javaScriptEnabled && web.url == "https://example.com/")
        val client = web.webViewClient
        for (url in listOf("https://example.com/", "https://example.com/next")) {
            web.loadUrl(url)
            client.onPageStarted(web, url, null)
            repeat(2) { client.onPageFinished(web, url) }
        }
        scene.nodes.remove(node.id)
        host.sync()
        check(root.childCount == 1 && web.url == null)
        check(loads == List(2) { source.decodeToString() })
        check(canvas.previewConflictCheck()?.invoke(1) != true)
    }

    @JvmStatic
    fun main(args: Array<String>) {
        val page = FrameDocument("data:text/html,Credits", flags = 2)
        check(!page.scripts && page.listens && page.inline && page.canLoad)
        check(!page.copy(source = "file:///private/index.html").canLoad)
        val active = FrameDocument("https://example.com/", flags = 1)
        check(active.canLoad && active.scripts && !active.listens)
        val padded = active.copy(source = " https://example.com/ ")
        check(padded.canLoad && padded.address == active.source)
        check(FrameDocument.link("https") && FrameDocument.link("http"))
        check(FrameDocument.link("hTTps") && FrameDocument.link("HTTP"))
        check(!FrameDocument.link("javascript") && !FrameDocument.link("file"))
        check(!FrameDocument.link("JavaScript") && !FrameDocument.link(null))
        val html = "<!doctype html><script>run()</script>"
        fun decode(body: String) = page.copy(source = "data:text/html$body").inlineHtml().decodeToString()
        check(decode(",width:100%; 50% off%20A+B%25") == "width:100%; 50% off A+B%")
        check(decode(";base64,SGVsbG8%3D") == "Hello")
        val guarded = page.copy(source = "data:text/html,$html", flags = 1).inlineHtml().decodeToString()
        check(guarded.startsWith("<!doctype html><script>") && guarded.endsWith("<script>run()</script>"))
        check(guarded.indexOf(LINK_POLICY) in 0 until guarded.indexOf("run()"))
        check(!page.finish())
        page.start()
        check(page.finish() && !page.finish())
        page.start()
        var disposed = false
        check(page.rendererGone { disposed = true })
        page.start()
        check(disposed && page.gone && !page.finish())
    }
}
