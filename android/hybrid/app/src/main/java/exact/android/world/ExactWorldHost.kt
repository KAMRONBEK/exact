package exact.android

import android.app.Activity
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import dev.exact.shell.ExactWorldSurface
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.roundToInt

private object WorldMotionNative {
    @JvmStatic external fun shown(session: Long): ByteArray?
    @JvmStatic external fun target(session: Long): Long
    @JvmStatic external fun answer(session: Long, ready: Boolean, available: Boolean)
}

/**
 * Opt-in world host compiled only when an app declares embedded worlds
 * (LLP 1221.000 D4.3, LLP 1225.004 D1/D4). Mounts ExactWorldSurface
 * (libexact_surface.so) behind ExactCanvasView (libexact_android.so).
 */
internal class ExactWorldHost {
    companion object {
        const val POST_ACCEPTED: Int = ExactWorldSurface.POST_ACCEPTED
        const val POST_FULL: Int = ExactWorldSurface.POST_FULL
        const val POST_OVERSIZED: Int = ExactWorldSurface.POST_OVERSIZED
        const val POST_CLOSED: Int = ExactWorldSurface.POST_CLOSED

        private const val STATE_AWAITING_SCENE = 0
        private const val STATE_ATTACHED = 1
        private const val STATE_CLOSED = 2
    }

    private data class Canvas(val node: Int, val generation: Int, val name: String)
    private class Mount(val canvas: Canvas, val game: ExactWorldSurface, val view: android.view.SurfaceView) : ModelMount() {
        val placement = FieldPlacement()
        private var clip: android.graphics.Rect? = null

        fun place(page: ExactCanvasView) {
            val node = page.scene.nodes[canvas.node]
            val d = page.density
            if (node == null || node.generation != canvas.generation ||
                !placement.resolve(page.scene, node, 0, d, page::gestureTransform) || placement.alpha <= 0f) {
                view.visibility = android.view.View.INVISIBLE
                return
            }
            val w = (node.shownWidth * placement.scale * d).roundToInt().coerceAtLeast(0)
            val h = (node.shownHeight * placement.scaleY * d).roundToInt().coerceAtLeast(0)
            val params = view.layoutParams
            val resized = params.width != w || params.height != h
            if (resized) {
                params.width = w
                params.height = h
                view.layoutParams = params
            }
            view.x = page.x + placement.x * d
            view.y = page.y + placement.y * d
            val left = (placement.left * placement.scale * d).roundToInt()
            val top = (placement.top * placement.scaleY * d).roundToInt()
            val right = (placement.right * placement.scale * d).roundToInt().coerceAtMost(w)
            val bottom = (placement.bottom * placement.scaleY * d).roundToInt().coerceAtMost(h)
            val old = clip
            if (old == null || old.left != left || old.top != top || old.right != right || old.bottom != bottom) {
                clip = android.graphics.Rect(left, top, right, bottom)
                view.clipBounds = clip
            }
            view.visibility = if (right > left && bottom > top) android.view.View.VISIBLE else android.view.View.INVISIBLE
        }
    }

    @Volatile private var state = STATE_AWAITING_SCENE
    @Volatile private var surface: ExactWorldSurface? = null
    @Volatile private var wanted = emptyList<Canvas>()
    @Volatile private var mounted = emptyList<Mount>()
    @Volatile private var root: FrameLayout? = null
    private lateinit var page: ExactCanvasView
    private lateinit var game: String
    private lateinit var record: (String, String) -> Unit
    private lateinit var wake: () -> Unit
    private var started = false
    private var resumed = false
    private var focused = false
    private var active: Mount? = null

    private var preDraw: ViewTreeObserver.OnPreDrawListener? = null

    @Synchronized
    fun attach(
        activity: Activity,
        rootLayout: FrameLayout,
        canvasView: ExactCanvasView,
        onRecord: (String, String) -> Unit,
        onWake: () -> Unit = {},
    ) {
        if (state == STATE_CLOSED) return
        game = try {
            activity.assets.open("world.name").bufferedReader().use { it.readText().trim() }
        } catch (_: Throwable) {
            ""
        }
        if (game.isEmpty()) {
            onDestroy()
            onWake()
            return
        }
        page = canvasView
        page.passThroughUnclaimedTouches = true
        record = onRecord
        wake = onWake
        root = rootLayout
        preDraw = ViewTreeObserver.OnPreDrawListener {
            for (mount in mounted) mount.place(page)
            true
        }.also { rootLayout.viewTreeObserver.addOnPreDrawListener(it) }
        reconcile()
    }

    /** On the owner thread, before posts from the same turn. */
    fun turned(session: Long, rows: ByteArray?) {
        if (rows != null) show(rows)
        else if (state == STATE_AWAITING_SCENE) show(ByteArray(0))
        if (WORLD_MODELS) drainModels(session, root) { node, generation ->
            val mount = mounted.find { it.canvas.node == node && it.canvas.generation == generation }
            if (mount == null || mount.canvas !in wanted) return@drainModels null
            mount.place(page)
            if (mount.view.visibility == android.view.View.VISIBLE) mount.controller(mount.game) else null
        }
    }

    internal fun show(bytes: ByteArray) {
        val rows = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val shown = buildList {
            while (rows.hasRemaining()) {
                val node = rows.int
                val generation = rows.int
                val name = String(ByteArray(rows.int).also(rows::get), Charsets.UTF_8)
                add(Canvas(node, generation, name))
                val args = rows.int
                rows.position(rows.position() + args + 4)
            }
        }
        synchronized(this) {
            if (state == STATE_CLOSED) return
            wanted = shown
            state = STATE_ATTACHED
        }
        root?.post { reconcile() }
    }

    @Synchronized
    private fun reconcile() {
        if (state == STATE_CLOSED) return
        val parent = root ?: return
        val shown = wanted
        for (old in mounted) if (old.canvas !in shown) remove(old)
        for (row in shown) {
            if (mounted.any { it.canvas == row }) continue
            val host = ExactWorldSurface(parent.context as Activity, game, row.name, object : ExactWorldSurface.Listener {
                override fun onTouch(event: MotionEvent) {
                    if (event.actionMasked == MotionEvent.ACTION_DOWN) active = mounted.find { it.canvas == row }
                }

                override fun onReady() {
                    Log.i("ExactWorldHost", "world ready: ${row.name}")
                    wake()
                }

                override fun onFailure(message: String) {
                    Log.e("ExactWorldHost", "world failure (${row.name}): $message")
                    wake()
                }

                override fun onRecord(json: String) {
                    if (row !in wanted) return
                    record(row.name, json)
                }
            })
            val view = host.attachTo(parent, 0, 0)
            // The first window insets may have arrived before this canvas joined the page.
            view.requestApplyInsets()
            if (EXACT_NATIVE_VIEWS_ENABLED) view.z = -1_000_000f
            val mount = Mount(row, host, view)
            mount.place(page)
            mounted = mounted + mount
            if (row.name == "world") surface = host
            if (started) host.onStart()
            if (resumed) host.onResume()
            host.onWindowFocusChanged(focused)
        }
        wake()
    }

    private fun remove(old: Mount) {
        mounted = mounted - old
        if (active === old) active = null
        if (old.game === surface) {
            surface = null
        }
        if (WORLD_MODELS) old.closeModels()
        old.game.onDestroy()
        root?.removeView(old.view)
    }

    fun answerMotion(session: Long): Boolean {
        val node = WorldMotionNative.target(session)
        if (node == -1L) return false
        val row = wanted.find { it.node.toLong() == node }
        val available = if (row == null) null else {
            val game = mounted.find { it.canvas == row }?.game ?: return false
            game.accelerometerAvailable() ?: if (game.failed()) null else return false
        }
        WorldMotionNative.answer(session, available != null, available == true)
        return true
    }

    fun postMessage(target: String, text: String): Int {
        if (state == STATE_CLOSED) return POST_CLOSED
        val row = wanted.find { it.name == target }
            ?: return if (state == STATE_AWAITING_SCENE) POST_FULL else POST_CLOSED
        return deliver(row, text)
    }

    // Bind each retry before the next turn can reuse the name for another canvas.
    fun retry(target: String, text: String): () -> Int {
        var row = wanted.find { it.name == target }
        return {
            val canvas = row ?: wanted.find { it.name == target }?.also { row = it }
            if (canvas == null) postMessage(target, text) else deliver(canvas, text)
        }
    }

    private fun deliver(row: Canvas, text: String): Int {
        if (state == STATE_CLOSED || row !in wanted) return POST_CLOSED
        return mounted.find { it.canvas == row }?.game?.postMessage(text)
            ?: if (state == STATE_CLOSED) POST_CLOSED else POST_FULL
    }

    fun onStart() {
        started = true
        for (mount in mounted) mount.game.onStart()
    }

    fun onStop() {
        started = false
        for (mount in mounted) mount.game.onStop()
    }

    fun onPause() {
        resumed = false
        for (mount in mounted) mount.game.onPause()
    }

    fun onResume() {
        resumed = true
        for (mount in mounted) mount.game.onResume()
    }

    @Synchronized
    fun onDestroy() {
        state = STATE_CLOSED
        wanted = emptyList()
        preDraw?.let { root?.viewTreeObserver?.removeOnPreDrawListener(it) }
        preDraw = null
        for (mount in mounted) remove(mount)
        root = null
    }

    fun onWindowFocusChanged(hasFocus: Boolean) {
        focused = hasFocus
        for (mount in mounted) mount.game.onWindowFocusChanged(hasFocus)
    }

    fun onTrimMemory(level: Int) {
        for (mount in mounted) mount.game.onTrimMemory(level)
    }

    fun dispatchKeyEvent(event: KeyEvent): Boolean =
        (active?.game ?: surface ?: mounted.firstOrNull()?.game)?.dispatchKeyEvent(event) ?: false

    fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
        (active?.game ?: surface ?: mounted.firstOrNull()?.game)?.dispatchGenericMotionEvent(event) ?: false
}

/**
 * Owner-thread backpressure queue and animation-frame retry coordinator for Contract
 * `postMessage` calls targeting an embedded native world surface (`LLP 1221.000` D4.3).
 */
internal class ExactWorldPostQueue {
    private val pending = mutableMapOf<String, ArrayDeque<() -> Int>>()
    private var retryScheduled: Boolean = false

    fun isNotEmpty(): Boolean = pending.isNotEmpty()

    fun clearRetryScheduled() {
        retryScheduled = false
    }

    fun drainOnOwner(
        sessionHandle: Long,
        worldHost: ExactWorldHost,
        scheduleRetry: () -> Unit,
    ) {
        worldHost.turned(sessionHandle, WorldMotionNative.shown(sessionHandle))
        drain(sessionHandle, worldHost, scheduleRetry)
    }

    internal fun drain(sessionHandle: Long, worldHost: ExactWorldHost, scheduleRetry: () -> Unit) {
        val entries = pending.iterator()
        while (entries.hasNext()) {
            val (target, posts) = entries.next()
            while (posts.isNotEmpty()) {
                when (posts.first().invoke()) {
                    ExactWorldHost.POST_FULL -> break
                    ExactWorldHost.POST_OVERSIZED -> Log.w("Exact", "oversized world post: $target")
                    ExactWorldHost.POST_CLOSED -> Log.e("Exact", "closed world: $target")
                }
                posts.removeFirst()
            }
            if (posts.isEmpty()) entries.remove()
        }
        while (true) {
            val msg = takeWorldPost(sessionHandle) ?: break
            if (msg.size >= 2) {
                val (target, text) = msg
                val status = if (target in pending) ExactWorldHost.POST_FULL else worldHost.postMessage(target, text)
                when (status) {
                    ExactWorldHost.POST_ACCEPTED -> {}
                    ExactWorldHost.POST_FULL -> {
                        val posts = pending.getOrPut(target) { ArrayDeque() }
                        if (posts.size < MAX_PENDING) {
                            posts.addLast(worldHost.retry(target, text))
                        } else {
                            Log.w("Exact", "world postMessage retry slot full: target=$target")
                        }
                    }
                    ExactWorldHost.POST_OVERSIZED -> {
                        Log.w("Exact", "world postMessage refused (oversized): target=$target bytes=${text.length}")
                    }
                    else -> {
                        Log.e("Exact", "world postMessage refused (world closed): target=$target")
                    }
                }
            }
        }
        if (pending.isNotEmpty() && !retryScheduled) {
            retryScheduled = true
            scheduleRetry()
        }
    }

    private companion object {
        const val MAX_PENDING = 16
    }
}

internal const val APP_SURFACES = false
internal const val SURFACE_KEYBOARD = false
internal fun SurfaceCanvas.blurSurface(id: Int) {}
internal typealias CanvasOwner = MotionOwner
internal fun SceneState.isSurface(node: SceneNode) = false
typealias SurfaceCanvas = KeyCanvas
internal fun SurfaceCanvas.cancelSurfaces() {}
internal fun SurfaceCanvas.recheckSurfaces() {}
internal fun SurfaceCanvas.hasSurface(node: SceneNode) = false
internal fun SurfaceCanvas.hasCanvas() = false
internal fun SurfaceCanvas.describeSurface(node: SceneNode, info: android.view.accessibility.AccessibilityNodeInfo) {}
internal fun SurfaceCanvas.hasSurfaceDescendant(id: Int) = false
internal fun SurfaceCanvas.drawSurface(node: SceneNode, canvas: android.graphics.Canvas, width: Float, height: Float, corners: android.graphics.Path?) {}
