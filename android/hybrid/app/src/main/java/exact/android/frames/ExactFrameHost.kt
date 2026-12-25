package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Path
import android.graphics.Rect
import android.net.Uri
import android.util.Log
import android.view.MotionEvent
import android.view.View
import android.webkit.*
import android.widget.FrameLayout
import java.nio.ByteBuffer
import java.util.UUID
import kotlin.math.roundToInt

internal const val WEB_FRAMES = true

internal val SceneState.frames get() = videoTailHook as? ExactFrameHost

private const val EXWF = 0x46575845
private const val EXWR = 0x52575845

internal class FrameCommand(val id: Int, val kind: Int, val delta: Int, val url: String)

internal fun SceneState.readFrameTail(
    buf: ByteBuffer,
    pages: MutableMap<Int, FrameDocument>,
    asked: MutableList<FrameCommand>,
) {
    fun tag() = if (buf.remaining() >= 4) buf.getInt(buf.position()) else 0
    if (tag() != EXWF && tag() != EXWR) return
    val updates = mutableMapOf<Int, FrameDocument>()
    val commands = mutableListOf<FrameCommand>()
    while (true) {
        val kind = tag()
        if (kind != EXWF && kind != EXWR) break
        check(buf.remaining() >= if (kind == EXWF) 13 else 17) { "truncated iframe record" }
        buf.int
        val id = buf.int
        check(id > 0) { "invalid iframe id" }
        if (kind == EXWR) {
            val command = buf.get().toInt()
            check(command in 0..3) { "invalid iframe command" }
            commands.add(FrameCommand(id, command, buf.int, readUtf8(buf)))
        } else {
            val flags = buf.get().toInt()
            check(flags in 0..63) { "invalid iframe flags" }
            updates[id] = FrameDocument(readUtf8(buf), flags)
        }
    }
    pages.putAll(updates)
    asked.addAll(commands)
}

internal inline fun SceneState.projectFrame(
    node: SceneNode,
    hidden: Int,
    height: Float,
    noinline transform: (Int) -> GestureController.TransformState?,
    size: (Float, Float) -> Unit,
): VideoProjection? {
    val p = projectMediaGeometry(this, node, hidden, transform)
    // WebView computes the initial page scale even behind a cover.
    size(p?.widthDp ?: node.shownWidth, p?.heightDp ?: node.shownHeight)
    return p?.takeUnless {
        coveredByLaterSibling(
            node.id, it.visLeft, it.visTop, it.visRight, it.visBottom, transform, height,
            strictOpaqueUnrounded = true, requirePointerOpaque = true, hiddenReorderRowId = hidden,
        )
    }
}

internal class ExactFrameHost(
    private val root: FrameLayout,
    private val scene: SceneState,
    private val canvas: ExactCanvasView,
    private val report: (Long, Int, Int, Int, String) -> Unit,
) : (ByteBuffer) -> Unit {
    private val applyVideo = scene.videoTailHook
    private val pages = mutableMapOf<Int, FrameDocument>()
    private val mounts = mutableMapOf<Int, Mount>()
    private val commands = mutableListOf<FrameCommand>()

    init {
        val videos = canvas.videoAncestorCheck
        canvas.videoAncestorCheck = { id -> videos?.invoke(id) == true || hasFrameIn(id) }
        canvas.edges.behind += ::hasFrameIn
        canvas.videoPreLayerPunch = { target, box, w, h, d, height, hidden, transform, punch ->
            punchMediaDescendants(target, scene, box, w, h, d, height, hidden, transform,
                { canvas.videoAncestorCheck?.invoke(it) == true }, punch)
        }
    }

    override fun invoke(buf: ByteBuffer) {
        applyVideo?.invoke(buf)
        scene.readFrameTail(buf, pages, commands)
    }

    fun hasFrameIn(id: Int) = pages.keys.any { it == id || scene.isWithin(it, id) }

    fun visible(id: Int) = mounts[id]?.visibility == View.VISIBLE

    fun clear(hard: Boolean) {
        pages.clear()
        commands.clear()
        if (hard) {
            mounts.values.forEach { if (!it.page.gone) it.dispose() }
            mounts.clear()
        }
    }

    fun pause(paused: Boolean) {
        for (mount in mounts.values) if (!mount.page.gone) {
            if (paused) mount.web.onPause() else mount.web.onResume()
        }
    }

    fun sync() {
        pages.keys.removeAll { scene.nodes[it]?.kind != KIND_FRAME }
        mounts.entries.removeAll { (id, mount) ->
            val keep = mount.current() && pages[id] == mount.page
            if (!keep && !mount.page.gone) mount.dispose()
            !keep
        }
        for ((id, page) in pages) {
            val node = scene.nodes[id] ?: continue
            val mount = mounts.getOrPut(id) { Mount(node, page) }
            if (mount.page.gone) continue
            val p = scene.projectFrame(
                node, canvas.hiddenReorderRowId(), canvas.height / canvas.density, canvas::gestureTransform,
            ) { w, h -> mount.resize(node, w, h) }
            mount.visibility = if (p == null) View.INVISIBLE else View.VISIBLE
            if (p != null) mount.place(node, p)
        }
        for (command in commands) mounts[command.id]?.let { if (!it.page.gone) it.run(command) }
        commands.clear()
    }

    private inner class Mount(node: SceneNode, val page: FrameDocument) : FrameLayout(root.context) {
        private val idAtMount = node.id
        private val token = node.inputIdentity()
        private val corners = Path()
        private val clip = Rect()
        private val radii = FloatArray(8) { Float.NaN }
        private val next = FloatArray(8)
        val web = WebView(context)
        private val client = FrameClient(page, ::dispose, ::send)
        private var shown = ""

        init {
            addView(web)
            root.addView(this, root.indexOfChild(canvas), LayoutParams(1, 1))
            canvas.acquireHardwareLayer()
            web.settings.apply {
                allowFileAccess = false
                allowContentAccess = false
                setGeolocationEnabled(false)
                setSupportMultipleWindows(true)
                javaScriptEnabled = page.scripts
            }
            web.webViewClient = client
            web.webChromeClient = object : WebChromeClient() {
                override fun onReceivedTitle(view: WebView, title: String?) {
                    if (state() != shown) send(FrameDocument.CHANGED)
                }

                override fun onConsoleMessage(message: ConsoleMessage): Boolean {
                    if (message.message() == BLOCKED) Log.w(TAG, BLOCKED)
                    return true
                }
            }
            if (page.canLoad) {
                page.ask()
                web.loadUrl(client.url)
            } else Log.w(TAG, "Blocked iframe source")
        }

        fun run(command: FrameCommand) {
            when (command.kind) {
                1 -> {
                    val url = command.url.trim { it <= ' ' }
                    // WebView ignores an address without a host, and finds one after any number of slashes.
                    val host = Uri.parse("http://" + url.substringAfter(':').trimStart('/', '\\')).host
                    val opens = FrameDocument.link(Uri.parse(url).scheme) && host != ""
                    if (!opens && !url.equals("about:blank", true)) {
                        Log.w(TAG, BLOCKED)
                        return send(FrameDocument.FAILED, "NotSupportedError", "navigate takes an http or https address")
                    }
                    page.ask()
                    web.loadUrl(url)
                }
                3 -> {
                    web.stopLoading()
                    if (page.stop()) send(FrameDocument.FAILED, "AbortError", "stopLoading")
                }
                else -> {
                    if (command.delta != 0 && !web.canGoBackOrForward(command.delta)) {
                        return send(FrameDocument.FAILED, "InvalidStateError", "no history entry at ${command.delta}")
                    }
                    page.ask()
                    if (command.delta == 0) web.reload() else web.goBackOrForward(command.delta)
                }
            }
        }

        // The two history bits, the address and the title.
        private fun state(): String {
            val url = web.url.orEmpty()
            val history = (if (web.canGoBack()) 1 else 0) or (if (web.canGoForward()) 2 else 0)
            // The private address of inline HTML is no address of the app's.
            val address = if (page.inline && url.startsWith(client.url)) url.replaceFirst(client.url, "about:blank") else url
            return "$history\n$address\n${page.title(web.title, url)}"
        }

        // Eight lines that the engine reads in `input/frames.rs`.
        private fun send(event: Int, error: String = "", message: String = "", destination: String = "") {
            if (!page.listens(event)) return
            val target = scene.nodes[idAtMount]
            if (target == null || !current() || mounts[idAtMount] !== this) return
            val rev = scene.revision
            if (event == FrameDocument.LOAD) return report(rev, idAtMount, target.generation, 21, page.source)
            val state = state()
            if (event == FrameDocument.CHANGED) shown = state
            val (history, url, title) = state.split('\n')
            val bits = history.toInt() or (if (page.loading) 4 else 0)
            val lines = listOf(event, bits, url, destination, title, error, message, page.source)
            report(rev, idAtMount, target.generation, 3, lines.joinToString("\n"))
        }

        fun current() = scene.nodes[idAtMount]?.inputToken === token

        fun dispose() {
            visibility = View.INVISIBLE
            root.removeView(this)
            canvas.releaseHardwareLayer()
            canvas.invalidate()
            removeView(web)
            web.destroy()
        }

        fun resize(n: SceneNode, width: Float, height: Float) {
            val d = canvas.density
            val w = ((width - n.borderLeft - n.borderRight) * d).roundToInt().coerceAtLeast(1)
            val h = ((height - n.borderTop - n.borderBottom) * d).roundToInt().coerceAtLeast(1)
            if (layoutParams.width == w && layoutParams.height == h) return
            layoutParams = LayoutParams(w, h)
            radii[0] = Float.NaN
        }

        fun place(n: SceneNode, p: VideoProjection) {
            val d = canvas.density
            val w = layoutParams.width
            val h = layoutParams.height
            alpha = p.alpha
            pivotX = (p.widthDp * 0.5f - n.borderLeft) * d
            pivotY = (p.heightDp * 0.5f - n.borderTop) * d
            translationX = (p.leftDp + n.borderLeft) * d
            translationY = (p.topDp + n.borderTop) * d
            scaleX = p.scale
            scaleY = p.scale
            rotation = p.rotationDeg
            clip.set(
                ((p.localClipLeftDp - n.borderLeft) * d).roundToInt().coerceIn(0, w),
                ((p.localClipTopDp - n.borderTop) * d).roundToInt().coerceIn(0, h),
                ((p.localClipRightDp - n.borderLeft) * d).roundToInt().coerceIn(0, w),
                ((p.localClipBottomDp - n.borderTop) * d).roundToInt().coerceIn(0, h),
            )
            clipBounds = clip
            fun corner(i: Int, r: Float, x: Float, y: Float) {
                next[i] = (r - x).coerceAtLeast(0f) * d
                next[i + 1] = (r - y).coerceAtLeast(0f) * d
            }
            corner(0, n.radiusTL, n.borderLeft, n.borderTop)
            corner(2, n.radiusTR, n.borderRight, n.borderTop)
            corner(4, n.radiusBR, n.borderRight, n.borderBottom)
            corner(6, n.radiusBL, n.borderLeft, n.borderBottom)
            if (radii.contentEquals(next)) return
            next.copyInto(radii)
            corners.rewind()
            corners.addRoundRect(0f, 0f, w.toFloat(), h.toFloat(), radii, Path.Direction.CW)
            invalidate()
        }

        override fun dispatchDraw(canvas: Canvas) {
            val save = canvas.save()
            canvas.clipPath(corners)
            super.dispatchDraw(canvas)
            canvas.restoreToCount(save)
        }

        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            if (event.actionMasked == MotionEvent.ACTION_DOWN &&
                !clip.contains(event.x.toInt(), event.y.toInt())) return false
            return super.dispatchTouchEvent(event)
        }
    }
}

private const val TAG = "ExactFrame"

private class FrameClient(
    private val page: FrameDocument,
    private val dispose: () -> Unit,
    private val send: (Int, String, String, String) -> Unit,
) : WebViewClient() {
    val url = if (page.inline) "https://${UUID.randomUUID()}.exact.invalid/" else page.address

    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
        if (!page.inline || !request.isForMainFrame || request.url.toString() != url) return null
        return try {
            WebResourceResponse("text/html", "UTF-8", page.inlineHtml().inputStream())
        } catch (_: IllegalArgumentException) {
            WebResourceResponse("text/html", "UTF-8", 400, "Bad data", emptyMap(), null)
        }
    }

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        if (FrameDocument.link(request.url.scheme)) {
            if (!request.isForMainFrame) return false
            if (request.hasGesture() && !request.isRedirect) {
                send(FrameDocument.NAVIGATE, "", "", request.url.toString())
            }
            page.ask()
            return false
        }
        Log.w(TAG, BLOCKED)
        return true
    }

    override fun onPageStarted(view: WebView, url: String, icon: Bitmap?) = page.start()

    override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
        val failure = page.commit()
        send(FrameDocument.CHANGED, "", "", "")
        if (failure != null) failed(failure)
    }

    override fun onPageCommitVisible(view: WebView, url: String) {
        if (page.scripts && (!page.inline || url != this.url)) view.evaluateJavascript(LINK_POLICY, null)
    }

    override fun onPageFinished(view: WebView, url: String) {
        val failure = page.finish(url, view.url) ?: return
        if (failure.isNotEmpty()) return failed(failure)
        send(FrameDocument.LOAD, "", "", "")
        send(FrameDocument.SUCCEEDED, "", "", "")
    }

    private fun failed(reason: String) {
        Log.w(TAG, "iframe load failed ($reason)")
        send(FrameDocument.FAILED, "NetworkError", reason, "")
    }

    private fun failed(request: WebResourceRequest, reason: String, answered: Boolean) {
        if (request.isForMainFrame) page.fail(request.url.toString(), reason, answered)
    }

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
        failed(request, error.description.toString(), answered = false)

    override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, response: WebResourceResponse) =
        failed(request, "HTTP ${response.statusCode}", answered = true)

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        Log.w(TAG, "iframe renderer exited")
        page.stop()
        send(FrameDocument.FAILED, "crashed", "the page's renderer ended", "")
        return page.rendererGone(dispose)
    }
}
