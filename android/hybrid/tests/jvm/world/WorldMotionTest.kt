package exact.android

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal const val EXACT_NATIVE_VIEWS_ENABLED = false
class ExactCanvasView {
    var passThroughUnclaimedTouches = false
    val scene = SceneState()
    val density = 1f
    val x = 0f
    val y = 0f
    fun gestureTransform(id: Int) = Unit
}
class SceneState { val nodes = mutableMapOf<Int, SceneNode>() }
class SceneNode(val generation: Int, var shownWidth: Float, val shownHeight: Float, var alpha: Float = 1f)
class FieldPlacement {
    val scale = 1f
    val scaleY = 1f
    val x = 0f
    val y = 0f
    val left = 2f
    val top = 0f
    val right = 80f
    val bottom = 48f
    var alpha = 1f
    fun resolve(scene: SceneState, node: SceneNode, root: Int, d: Float, transform: (Int) -> Unit): Boolean {
        alpha = node.alpha
        return true
    }
}
class KeyCanvas
interface MotionOwner

internal fun Native.runOnCores(mask: Long) {}
internal typealias FieldSettlement = (Int, Boolean, Boolean) -> Unit

class ExactActivity(val sessionHandle: Long) : android.app.Activity() {
    val owner = java.util.concurrent.Executor { it.run() }
    internal var ownerSettleWaiters: ArrayList<OwnerSettleWaiter>? = null
    var lastIssuedFlightSeq = 1L
    var replies = 0
    fun drainOwner() { replies++ }
}

object WorldMotionTest {
    @JvmStatic fun main(args: Array<String>) {
        System.load(args[0])
        val plan = File(args[1]).readBytes()
        for ((sensor, expected) in listOf(true to "granted", false to "unavailable", null to "failed")) {
            val app = Native.appCreate(plan)
            val waker = object : AuthFenceWaker { override fun onAuthFenceWake() {} }
            val session = Native.createInApp(
                app, 1, true, false, "/", null, null, 390f, 844f, 16f, 0f, 0f, 0f, 0f, true, Measurer, waker,
            )
            check(session != 0L)
            var revision = 0L
            fun drain() = buildString {
                while (true) {
                    val bytes = Native.takeDelta(session) ?: break
                    val delta = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
                    revision = delta.long
                    check(Native.acknowledgeDelta(session, Native.inFlightSeq(session), revision, delta.int))
                    append(String(bytes, Charsets.UTF_8))
                }
            }
            val host = ExactWorldHost()
            val rows = ByteBuffer.allocate(50).order(ByteOrder.LITTLE_ENDIAN)
            val page = ExactCanvasView()
            for ((name, node, gen) in listOf(Triple("world", args[5], args[6]), Triple("other", args[4], args[7]))) {
                val id = node.toInt()
                val generation = gen.toInt()
                page.scene.nodes[id] = SceneNode(generation, 80f, 48f)
                rows.putInt(id).putInt(generation).putInt(5).put(name.toByteArray()).putLong(0)
            }
            host.show(rows.array())
            check("waiting" in drain())
            check(Native.press(session, revision, args[2].toInt(), args[3].toInt(), 1))
            if (sensor == false) mounts(session)
            check(!host.answerMotion(session))
            val activity = ExactActivity(session)
            val root = android.widget.FrameLayout(activity)
            var answered = false
            host.attach(activity, root, page, { _, _ -> }) {
                answered = host.answerMotion(session)
            }
            check(!answered)
            val target = root.views.single { it.game.canvas == "other" }.game
            if (sensor == null) {
                target.refused = true
                target.listener.onFailure("refused")
            } else {
                target.sensor = sensor
                target.listener.onReady()
            }
            check(answered && expected in drain()) { "Expected $expected for sensor $sensor" }
            if (sensor == true) {
                val other = root.views.single { it.game === target }
                val node = page.scene.nodes.getValue(args[4].toInt())
                node.alpha = 0f
                check(root.viewTreeObserver.draw() && other.visibility == android.view.View.INVISIBLE)
                fun change() {
                    check(Native.press(session, revision, args[8].toInt(), args[9].toInt(), 2))
                    val delta = ByteBuffer.wrap(checkNotNull(Native.takeDelta(session))).order(ByteOrder.LITTLE_ENDIAN)
                    revision = delta.long
                    val seq = Native.inFlightSeq(session)
                    activity.lastIssuedFlightSeq = seq
                    host.turned(session, null)
                    node.alpha = 1f - node.alpha
                    check(Native.acknowledgeDelta(session, seq, revision, delta.int))
                    activity.ownerSettleWaiters?.takeReadyOnNoDelta(seq, false, false)
                        ?.forEach { it() }
                }
                change()
                check(target.reply != null) { "a send missed the canvas revealed in the same turn" }
                val first = root.views.single { it.game.canvas == "world" }.game
                check(first.request == "front null" && target.request == "stage https://example.org/test.model")
                check(activity.replies == 0)
                first.reply!!.finish(null, null)
                check("cleared" in drain())
                node.shownWidth = 1f
                check(root.viewTreeObserver.draw())
                check(activity.replies == 1 && target.reply != null) { "clipping cancelled an accepted load" }
                node.shownWidth = 80f
                node.alpha = 0f
                check(root.viewTreeObserver.draw())
                check(activity.replies == 1 && target.reply != null) { "opacity cancelled an accepted load" }
                node.alpha = 1f
                check(root.viewTreeObserver.draw())
                target.reply!!.finish("""[["Left",0.5],["Look up ↑",1.25],["Right",2.0]]""", null)
                check("Left 0.5,Look up ↑ 1.25,Right 2" in drain())
                fun replace() {
                    change()
                    check(target.reply == null) { "a send reached a canvas hidden in the same turn" }
                    check("Show the game canvas" in drain())
                    check(root.viewTreeObserver.draw() && other.visibility == android.view.View.INVISIBLE)
                    first.reply!!.finish(null, null)
                    drain()
                    change()
                    check(target.reply != null) { "a send missed the canvas revealed in the same turn" }
                }
                for ((clips, failure, text) in listOf(
                    Triple(null, "Too large", "Too large"),
                    Triple("""[["Down",3.0]]""", null, "clips: Down 3"),
                    // Seven ticks at 60 Hz round to a different double with a lossy JSON reader.
                    Triple("""[["Step",0.11666666666666667]]""", null, "clips: Step 0.11666666666666667"),
                    Triple("[]", null, "clips: "),
                )) {
                    replace()
                    first.reply!!.finish(null, null)
                    drain()
                    target.reply!!.finish(clips, failure)
                    val result = drain()
                    check(text in result && "Look up" !in result) { "Expected $text in $result" }
                }
                replace()
                val replies = activity.replies
                host.show(rows.array().copyOf(25))
                check("the canvas left the page" in drain() && activity.replies == replies + 1)
                first.reply!!.finish(null, null)
                drain()
                check(Native.press(session, revision, args[8].toInt(), args[9].toInt(), 3))
                drain()
                check(Native.press(session, revision, args[10].toInt(), args[11].toInt(), 4))
                drain()
                host.turned(session, null)
                activity.ownerSettleWaiters?.takeReadyOnNoDelta(0, false, false)?.forEach { it() }
                val message = drain()
                check("closed before the request finished." in message && "not ready" !in message)
            }
            host.onDestroy()
            Native.destroy(session)
            Native.appDestroy(app)
        }
    }
}

private fun mounts(session: Long) {
    val failures = mutableListOf<String>()
    fun expect(ok: Boolean, what: String) {
        if (!ok) failures.add(what)
    }
    val host = ExactWorldHost()
    val page = ExactCanvasView()
    val activity = android.app.Activity()
    val root = android.widget.FrameLayout(activity)
    val observer = root.viewTreeObserver
    val queue = ExactWorldPostQueue()
    fun show(gen: Int) {
        val rows = ByteBuffer.allocate(50).order(ByteOrder.LITTLE_ENDIAN)
        fun row(id: Int, generation: Int, name: String) {
            rows.putInt(id).putInt(generation).putInt(name.length).put(name.toByteArray()).putLong(0)
            page.scene.nodes[id] = SceneNode(generation, 80f, 48f)
        }
        row(1, 1, "world")
        row(2, gen, "other")
        host.show(rows.array())
    }
    host.onStart()
    host.onResume()
    host.attach(activity, root, page, { _, _ -> })
    expect(host.postMessage("other", "boot") == ExactWorldHost.POST_FULL, "post before first list")
    expect(observer.draw(), "empty")
    show(1)
    val (first, second) = root.views
    check(first.game.canvas == "world" && second.game.canvas == "other")
    check(second.game.events == listOf("Start", "Resume"))
    check(first.layoutParams.width == 80 && first.layoutParams.height == 48)
    expect(first.clipBounds?.left == 2, "clip")
    second.game.listener.onTouch(android.view.MotionEvent())
    check(host.dispatchKeyEvent(android.view.KeyEvent()))
    check(host.dispatchGenericMotionEvent(android.view.MotionEvent()))
    check(second.game.events.takeLast(2) == listOf("key", "motion"))
    second.game.full = true
    first.game.full = true
    queue.drain(session, host) {}
    first.game.full = false
    queue.drain(session, host) {}
    check(first.game.events.takeLast(2) == listOf("one", "two") && queue.isNotEmpty())
    show(2)
    queue.drain(session, host) {}
    check(second.game.events.last() == "Destroy" && second !in root.views)
    expect(root.views.last().game.events == listOf("Start", "Resume"), "stale post")
    check(first.game.events.last() == "two" && !queue.isNotEmpty())
    check(host.dispatchKeyEvent(android.view.KeyEvent()) && first.game.events.last() == "key")
    page.scene.nodes[1] = SceneNode(1, -2f, 48f)
    expect(observer.draw(), "resize cancelled draw")
    expect(observer.draw() && first.layouts == 2, "repeated layout")
    host.onPause()
    host.onStop()
    host.onDestroy()
    check(first.game.events.takeLast(3) == listOf("Pause", "Stop", "Destroy"))
    show(3)
    expect(host.postMessage("other", "late") == ExactWorldHost.POST_CLOSED, "late show")
    expect(observer.listeners.isEmpty() && root.views.isEmpty(), "listener")
    for (name in listOf(null, "  ")) {
        val bad = ExactWorldHost()
        var wakes = 0
        val broken = android.app.Activity(name)
        val attached = runCatching {
            bad.attach(broken, android.widget.FrameLayout(broken), page, { _, _ -> }) { wakes++ }
        }
        expect(attached.isSuccess && wakes == 1 &&
            bad.postMessage("world", "boot") == ExactWorldHost.POST_CLOSED &&
            bad.postMessage("other", "boot") == ExactWorldHost.POST_CLOSED, "asset '$name'")
    }
    expect(ExactWorldHost().postMessage("other", "boot") == ExactWorldHost.POST_FULL, "boot")
    check(failures.isEmpty()) { failures }
}
