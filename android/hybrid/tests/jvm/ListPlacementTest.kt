package exact.android

import android.view.MotionEvent
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Replay whole and incremental publications through the production decoder. */
object ListPlacementTest {
    /** Each list runs from top to bottom, and with [across] from left to right. */
    private var across = false

    private class Trace(autoDrain: Boolean = true) {
        val scene = SceneState()
        val reports = mutableListOf<ListReport>()
        val writes = mutableListOf<Float>()
        val node get() = scene.nodes.getValue(7)
        val shown get() = if (across) scene.shownScrollX(node) else scene.shownScrollY(node)
        var at
            get() = if (across) node.scrollX else node.scrollY
            set(value) = if (across) node.scrollX = value else node.scrollY = value
        var generation = 3
        var rtl = false
        var extent = 800f
        var viewport = 200f
        var wrappers = emptyList<List<String>>()
        var inside: Float? = null
        var spacer = 0
        var snap: String? = null

        init {
            scene.placements.attach({ report ->
                reports.add(report)
                if (autoDrain && report.resting) scene.placements.delivered(scene, report)
            }) { writes.add(at) }
        }

        /** Two values that run along the list and beside it. */
        private fun ByteBuffer.putPair(along: Float, beside: Float) =
            if (across) putFloat(along).putFloat(beside) else putFloat(beside).putFloat(along)

        fun publish(
            sequence: Int = 0, run: Int = 0, total: Float = 0f, epoch: Int = 0,
            mounted: Boolean = true, renewed: Boolean = false, requestsOnly: Boolean = false,
            top: Float? = null, quietHi: Float = Float.POSITIVE_INFINITY, placed: Boolean = mounted,
            revision: Long = scene.revision + 1, incremental: Boolean = false,
            kind: Int = if (run == 0) 0 else 1, beforeCommit: () -> Unit = {},
        ) {
            val buf = ByteBuffer.allocate(256 + (if (inside == null) 100 else 256) * wrappers.size).order(ByteOrder.LITTLE_ENDIAN)
            buf.putLong(revision).putInt(1).put((if (requestsOnly || incremental) 0 else 1).toByte())
            if (mounted) buf.putInt(1).putInt(7) else buf.putInt(0)
            buf.putInt(0)
            if (renewed) buf.putInt(1).putInt(7) else buf.putInt(0)
            if (mounted && !requestsOnly) {
                val rows = wrappers.count { it[0].toInt() != spacer }
                buf.putInt(1 + wrappers.size + rows * if (inside == null) 1 else 4)
                buf.putInt(7).put((MASK_GEOM or MASK_SCROLL or MASK_CHILDREN).toByte())
                buf.putInt(generation).put(KIND_SCROLL.toByte()).put(0.toByte())
                buf.putInt(if (rtl) FLAG_SCROLLS or FLAG_LAYOUT_RTL else FLAG_SCROLLS).putInt(0)
                buf.putFloat(0f).putFloat(0f).putPair(viewport, if (viewport == 0f) 0f else 320f)
                val request = if (snap != null) 32 else if (top == null) 0 else if (across) 4 else 8
                buf.put((if (across) request or 2 else request).toByte())
                snap?.let {
                    buf.put(if (across) 1 else 2).put(3)
                    repeat(4) { buf.putFloat(0f) }
                    buf.putInt(it.length).put(it.encodeToByteArray())
                }
                if (top != null) buf.putFloat(top)
                buf.putPair(extent, 320f)
                buf.putFloat(Float.NEGATIVE_INFINITY).putFloat(quietHi)
                buf.putInt(wrappers.size)
                for (w in wrappers) buf.putInt(w[0].toInt())
                for ((id, gen, y, height) in wrappers) {
                    buf.putInt(id.toInt()).put((MASK_GEOM or MASK_CHILDREN).toByte()).putInt(gen.toInt())
                    buf.put(KIND_BOX.toByte()).put(0).putInt(0).putInt(7)
                    buf.putPair(y.toFloat(), 0f).putPair(height.toFloat(), 320f).put(0)
                    if (id.toInt() == spacer) {
                        buf.putInt(0)
                    } else {
                        val child = id.toInt() + 100000
                        buf.putInt(1).putInt(child)
                        val row = inside
                        if (row != null) {
                            for (i in 0..3) {
                                val mask = if (i == 3) MASK_GEOM else MASK_GEOM or MASK_CHILDREN
                                buf.putInt(child + i).put(mask.toByte()).putInt(gen.toInt())
                                buf.put(KIND_BOX.toByte()).put(0).putInt(0).putInt(if (i == 0) id.toInt() else child + i - 1)
                                buf.putPair(if (i == 2) row else 0f, 0f)
                                buf.putPair(if (i == 2) 40f else height.toFloat(), 320f).put(0)
                                if (i != 3) buf.putInt(1).putInt(child + i + 1)
                            }
                            continue
                        }
                        buf.putInt(child).put(MASK_GEOM.toByte()).putInt(gen.toInt())
                        buf.put(KIND_BOX.toByte()).put(0).putInt(0).putInt(id.toInt())
                        buf.putFloat(0f).putFloat(0f).putPair(height.toFloat(), 320f)
                        if (snap == null) buf.put(0) else {
                            buf.put(64).putInt(7).put(if (across) 1 else 0).put(if (across) 0 else 1).put(0)
                            buf.putPair(y.toFloat(), 0f).putPair(height.toFloat(), 320f)
                        }
                    }
                }
            } else {
                buf.putInt(0)
            }
            repeat(4) { buf.putInt(0) }
            buf.put("EXLP".toByteArray())
            if (placed) {
                buf.putInt(1).putInt(7).putInt(generation).putInt(sequence)
                if (sequence != 0) {
                    buf.putInt(epoch).putInt(kind).putInt(run).putFloat(total)
                }
            } else {
                buf.putInt(0)
            }
            scene.applyDelta(buf.array().copyOf(buf.position()))
            beforeCommit()
            scene.placements.commit(scene)
        }

        fun begin(token: Any) = scene.placements.begin(scene, 7, token)
        fun rest(token: Any) = scene.placements.rest(scene, 7, token)
        fun answers() = reports.filter { it.sequence != null && it.sequence != 0 }
    }

    private val android.widget.OverScroller.end get() = if (across) finalX else finalY

    private fun checkDelivery() {
        fun sample(
            spacerId: Int, shifts: List<Float>, repeat: Boolean = false, moved: Boolean = false, kind: Int = 1,
        ): Float {
            val t = Trace()
            with(t) {
                extent = 8000f
                viewport = 40f * shifts.size
                spacer = spacerId
                fun rows(delta: List<Float>) = delta.mapIndexed { i, d ->
                    listOf((10 + i).toString(), "1", (400f + i * 40 + d).toString(), "40")
                }
                wrappers = rows(shifts.map { 0f })
                publish(top = if (moved) 200f else 400f)
                at = 400f
                begin(Any())
                wrappers = rows(shifts)
                publish(1, 1, 100f, incremental = true, kind = kind)
                if (repeat) publish(2, 1, 100f, requestsOnly = true)
                return shown
            }
        }
        with(Trace()) {
            wrappers = listOf(listOf("10", "1", "0", "800"))
            inside = 80f
            publish(top = 0f)
            begin(Any())
            at = 100f
            inside = 160f
            publish(1, 1, 0f, incremental = true, kind = 2)
            check(shown == 180f) { "the row in the card lost its offset" }
        }
        val samples = listOf(
            sample(10, listOf(0f, 80f)),
            sample(0, listOf(80f, 80f), repeat = true),
            sample(0, listOf(80f, 80f), moved = true),
            sample(0, listOf(4000f, 1600f, 1600.0002f)),
            sample(0, listOf(0f, 0f, 0f, 0f, 0f, 0f, 20f)),
            // The second row unfolds, and most of the visible rows are below it.
            sample(0, listOf(0f, 0f, 120f, 120f, 120f)),
            // The top row leaves for the end.
            sample(0, listOf(4000f, -40f, -40f, -40f)),
            // Rows moved inside a section, whose wrapper stands.
            sample(0, listOf(0f), kind = 2),
        )
        check(samples == listOf(480f, 480f, 480f, 2000f, 400f, 400f, 360f, 500f)) { "delivery samples $samples" }
    }

    // The Java fixture supplies Android's framework boundary and sends MotionEvents.
    @JvmStatic
    fun replay(canvas: (SceneState) -> (Int, Float, Float) -> Unit) {
        var t = Trace(false)
        var touch = canvas(t.scene)
        var finger = 0f
        var live: ListReport? = null
        var rest: ListReport? = null
        for (line in System.`in`.bufferedReader().lineSequence()) {
            val w = line.substringBefore(" |").split(' ')
            val rows = line.substringAfter("| ", "").split(' ').filter { it.isNotEmpty() }.chunked(4)
            if (w[0] == "open") {
                t = Trace(false)
                t.viewport = w[1].toFloat()
                t.extent = w[2].toFloat()
                t.wrappers = rows
                // Let the driver flush movement explicitly. An unbounded
                // interval disables even forced reports.
                t.publish(top = w[3].toFloat(), quietHi = t.extent)
                touch = canvas(t.scene)
                t.reports.clear()
                println("scroll ${t.node.scrollY} ${t.node.maxScrollY} 1 0")
                live = null
                rest = null
            }
            with(t) {
                when (w[0]) {
                    "scene" -> {
                        wrappers = rows
                        viewport = w[1].toFloat()
                        extent = w[2].toFloat()
                        if (w.size == 3) publish(quietHi = extent)
                        else publish(
                            w[3].toInt(), w[6].toInt(), w[7].toFloat(), w[5].toInt(),
                            quietHi = extent, kind = w[4].toInt(),
                        )
                    }
                    "begin" -> {
                        finger = 84f
                        touch(MotionEvent.ACTION_DOWN, 80f, 100f)
                        // Cross the radial slop while vertical travel is still exactly 16 px.
                        touch(MotionEvent.ACTION_MOVE, 84f, finger)
                    }
                    "move" -> {
                        finger -= w[1].toFloat()
                        touch(MotionEvent.ACTION_MOVE, 84f, finger)
                    }
                    "flush" -> {
                        live?.let { scene.placements.delivered(scene, it) }
                        scene.placements.move(scene, node, true)
                        check(reports.any { it.live }) { "flush emitted no movement report" }
                    }
                    "range" -> println("scroll ${node.scrollY} ${node.maxScrollY} 0 0")
                    "lift" -> touch(MotionEvent.ACTION_UP, 84f, finger)
                    "empty" -> rest?.let {
                        rest = null
                        scene.placements.delivered(scene, it)
                    }
                }
                for (r in reports) {
                    if (r.live) live = r
                    if (r.resting) rest = r
                    if (r.sequence != null) {
                        println("ack ${r.sequence} ${r.epoch} ${r.run} ${r.applied} ${r.offset} ${if (r.cancelled) 1 else 0}")
                    } else {
                        println("scroll ${r.offset} ${r.maximum} ${if (r.live) 1 else 0} ${if (r.completed) 1 else 0}")
                    }
                }
                reports.clear()
                println("frame ${node.scrollY} ${scene.shownScrollY(node)}")
            }
        }
    }

    /** Under `display: none` the layout gives a scroller and its content no box. */
    private fun checkHidden() {
        for (placed in listOf(false, true)) with(Trace()) {
            fun show(port: Float, content: Float) {
                viewport = port
                extent = content
                publish(placed = placed)
            }
            show(200f, 2000f)
            at = 700f
            show(0f, 0f)
            show(200f, 2000f)
            check(at == 700f) { "a hidden scroller came back at ${at}" }
            show(0f, 0f)
            show(200f, 500f)
            check(at == 300f) { "a scroller with fewer rows came back at ${at}" }
        }
    }

    @JvmStatic
    fun main(args: Array<String>) {
        for (axis in listOf(false, true)) {
            across = axis
            checkPlacements()
            if (axis) {
                checkRightToLeft()
                checkHeldStrip()
            }
        }
    }

    // Chromium scrollWidth - clientWidth + scrollLeft for 1,000 cards, gap 14.
    private fun checkRightToLeft() = with(Trace()) {
        rtl = true
        viewport = 390f
        extent = 113986f
        wrappers = listOf(listOf("8", "1", "113886", "100"))
        publish()
        check(at == 113596f)
        val forward = computeCanvasAccessibilityScrollStep(node, true)
        check(forward?.nextX == at - 312f) { "TalkBack forward at the right edge: $forward" }
        check(computeCanvasAccessibilityScrollStep(node, true, ExactCanvasView.SCROLL_AXIS_X) == null)

        // Key 700 arrives in a new window before the reveal command.
        wrappers = listOf(listOf("8", "2", "34086", "100"))
        publish(incremental = true)
        fun reveal(kind: Int, block: Int, inline: Int) {
            val command = ByteBuffer.allocate(24).apply {
                putInt(8).putInt(kind).putInt(block).putInt(inline).putInt(0).putInt(0)
                flip()
            }
            scene.revealRows(command, false, 0, {}, 0, {}) { owner, x, y, _ ->
                owner.moveScroll(x, y)
            }
        }
        reveal(2, 17f.toBits(), 0)
        check(at == 33779f) { "offset from the right at $at" }
        // The engine sends the physical edge for inline start.
        reveal(1, 0, 2)
        check(at == 33796f) { "inline start at $at" }
        scene.placements.move(scene, node, true)
        val finger = Any()
        begin(finger)
        extent += 114f
        publish(1, 1, -114f, incremental = true)
        check(shown == 33796f) { "prepend while dragging at $shown" }
        rest(finger)
        check(at == 33796f) { "prepend at $at" }
        extent = 164150f
        wrappers = listOf(listOf("8", "2", "49036", "150"))
        publish(2, 2, -35050f, incremental = true)
        check(at == 48796f) { "resize at $at" }
        snap = "2 0 0 -14 1001 164"
        publish()
        val fling = android.widget.OverScroller(null)
        scene.beginSnap(node, true, fling, 1f)
        check(fling.releaseScroll(scene, node, true, -4000f, 50, 1f))
        check(fling.end == 47812) { "fling stopped at ${fling.end}" }
        publish(3, kind = 0, epoch = 2)
        check(at == 0f) { "end at $at" }
    }

    private fun checkHeldStrip() {
        fun Trace.cards(vararg starts: Int) = starts.mapIndexed { i, x ->
            listOf((8 + i).toString(), "1", x.toString(), "40")
        }
        with(Trace()) {
            rtl = true
            viewport = 390f
            extent = 113986f
            wrappers = cards(840, 780, 720)
            publish(top = -113096f)
            begin(node)
            viewport += 50f
            extent += 114f
            publish(1, 1, -114f, incremental = true)
            check(shown + viewport == 890f) { "right edge during resize at ${shown + viewport}" }
            rest(node)
            check(at == 450f) { "released after resize at $at" }
        }
        for (change in listOf(114f, -1140f)) with(Trace()) {
            rtl = true
            extent = 113986f
            viewport = 390f
            wrappers = cards(840, 780, 720)
            publish(top = -113096f)
            check(at == 500f)
            val finger = Any()
            begin(finger)
            extent += change
            publish(1, 1, -change, quietHi = extent, incremental = true)
            check(shown == 500f)
            val position = at
            at = scene.placements.gestureMin(node)
            check(shown == 0f)
            at = scene.placements.gestureMax(node)
            check(shown == node.maxScrollX)
            at = position - 1f
            scene.placements.move(scene, node, true)
            val live = reports.last()
            check(live.live && live.offset == 499f && live.maximum - live.offset == 113097f) { "distance after $change: $live" }
            repeat(2) { i ->
                extent += 114f
                publish(i + 2, 1, -change - (i + 1) * 114f, incremental = true)
                check(shown == 499f) { "edit $i after $change at $shown" }
            }
            rest(finger)
            check(reports.last { it.completed }.offset == 499f && at == 499f)
        }
        with(Trace()) {
            rtl = true
            wrappers = cards(740, 680, 620, 560)
            publish(top = -40f)
            begin(node)
            extent += 60f
            publish(1, 1, -60f, incremental = true)
            at = node.maxScrollX
            scene.placements.move(scene, node, true)
            check(shown == 600f)
            // A change beyond the reader moves the right edge by more than the visible cards.
            extent += 200f
            wrappers = cards(880, 820, 760, 700)
            publish(2, 1, -60f, incremental = true)
            check(shown == 740f) { "held row at $shown" }
        }
        with(Trace()) {
            rtl = true
            wrappers = cards(540, 480, 420, 360, 300, 240)
            publish(top = -300f)
            begin(node)
            at -= 5f
            scene.placements.move(scene, node, false)
            val start = reports.last()
            scene.placements.report(scene, listOf(100013))
            check(reports.last() === start)
            scene.placements.report(scene, listOf(100008))
            check(reports.last().live && reports.last().offset == 295f)
            // The first two visible cards swap. The next card grows at its right edge.
            wrappers = cards(550, 420, 470, 360, 280, 220).toMutableList().apply {
                this[3] = listOf("11", "1", "360", "50")
            }
            publish(1, 1, 0f, incremental = true)
            check(shown == 305f) { "reordered strip at $shown" }
        }
    }

    private fun checkPlacements() {
        checkDelivery()
        checkHidden()
        for (shift in listOf(0f, 20f)) with(Trace()) {
            extent = 20000f
            wrappers = listOf(listOf("8", "1", "0", "100"))
            snap = "1 0 0 0 200 100"
            publish()
            val gesture = Any()
            begin(gesture)
            val fling = android.widget.OverScroller(null)
            scene.beginSnap(node, across, fling, 1f)
            check(fling.releaseScroll(scene, node, across, 68960f, 50, 1f))
            check(fling.end == 17200 && scene.placements.owns(node))
            scene.beginGlide(fling, 1f)
            at = if (shift == 0f) 9900f else 10200f
            // Row 100 grew by 20 and another row arrived at the end.
            extent += 120f
            snap = "1 0 0 0 100 100 1 120 100 100"
            wrappers = listOf(listOf("8", "2", "10000", "120"))
            publish(sequence = 1, run = 1, total = shift, incremental = true)
            val start = scene.scrollStart(node, across)
            at = fling.end + if (across) node.glideX + scene.placedStart(node, start) else scene.glideShift(node, start)
            scene.endGlide()
            rest(gesture)
            check(at == 17220f) { "placed list stopped at ${at} with shift $shift" }
        }
        // Native sheets queue authored writes after decode but before placement commits.
        with(Trace()) {
            fun publishSheet(top: Float, placed: Boolean) {
                reports.clear()
                var pending: LinkedHashMap<Int, ScrollOwner>? = null
                publish(top = top, quietHi = 100f, placed = placed) {
                    node.flags = node.flags or FLAG_DIALOG_ROOT
                    pending = scene.queueScrollWrites(null, node.id)
                }
                if (placed) {
                    check(pending == null) { "sheet sent a placed offset to ordinary scroll" }
                    check(reports.singleOrNull()?.offset == top) { "missing placement offset $reports" }
                } else {
                    check(reports.isEmpty()) { "retired placement sent an offset" }
                    val queued = checkNotNull(pending) { "retired placement swallowed the sheet write" }
                    check(scene.takePendingScroll(queued, node.id)?.reportOffset == top && queued.isEmpty())
                }
            }
            publishSheet(110f, true)
            generation++
            publishSheet(220f, true)
            publishSheet(330f, false)
        }

        // The owner can revoke a run after its scene reached the UI.
        // Keep the clip still until that report and its publication have drained.
        for (returning in listOf(false, true)) with(Trace(autoDrain = false)) {
            extent = 8000f
            publish()
            val drag = Any()
            at = 1800f
            begin(drag)
            if (!returning) at = 1950f
            publish(1, 1, 3040f)
            at = if (returning) 2001f else 2050f
            scene.placements.move(scene, node, force = true)
            if (returning) {
                at = 1800f
                scene.placements.move(scene, node, force = true)
            }
            val held = at
            scene.placements.rest(scene, 7, drag)
            val finish = reports.last()
            check(at == held && answers().isEmpty()) { "stale displacement applied before owner drain" }
            publish(requestsOnly = true)
            scene.placements.delivered(scene, finish)
            check(at == held && answers().isEmpty() && writes.isEmpty())
        }

        // No publication is necessary when the run survives. A callback
        // from a previous lift cannot apply it under the next finger.
        with(Trace(autoDrain = false)) {
            publish()
            val first = Any()
            begin(first)
            publish(1, 1, 100f)
            at = 80f
            scene.placements.rest(scene, 7, first)
            val retired = reports.last()
            val next = Any()
            begin(next)
            scene.placements.delivered(scene, retired)
            check(at == 80f && answers().isEmpty())
            scene.placements.rest(scene, 7, next)
            val finish = reports.last()
            check(at == 80f && answers().isEmpty())
            scene.placements.delivered(scene, finish)
            scene.placements.delivered(scene, finish)
            check(at == 180f && writes == listOf(180f))
            check(answers().single().applied == 100f)
        }

        with(Trace()) {
            publish(1)
            reports.clear()
            val drag = Any()
            begin(drag)
            rest(drag)
            check(reports.none { it.completed }) { "pulling against the end fired scrollend" }
            check(reports.single { it.sequence == null }.offset == 600f)
            begin(drag)
            for (y in listOf(590f, 600f)) {
                at = y
                check(scene.placements.move(scene, node, false))
            }
            rest(drag)
            check(reports.single { it.completed }.offset == 600f)
        }

        for ((row, above) in listOf(10 to true, 30 to false)) with(Trace()) {
            wrappers = listOf("10 1 0 40", "20 1 40 40", "30 1 80 40").map { it.split(' ') }
            publish(quietHi = 100f)
            begin(Any())
            reports.clear()
            at = 60f
            check(scene.placements.move(scene, node, false) && reports.isEmpty())
            scene.placements.report(scene, above = listOf(row + 100000))
            check(reports.map { it.offset } == if (above) listOf(60f) else emptyList()) {
                "a picture in row $row loaded for a reader at 60: $reports"
            }
            reports.toList().forEach { scene.placements.delivered(scene, it) }
            scene.placements.report(scene, above = listOf(row + 100000))
            check(reports.size == if (above) 1 else 0) { "sent a known position again: $reports" }
        }

        with(Trace()) {
            publish()
            val wheel = CanvasHitResult()
            reports.clear()
            scene.holdForWheel(node, if (across) ExactCanvasView.SCROLL_AXIS_Y else ExactCanvasView.SCROLL_AXIS_X, CanvasHitResult())
            check(reports.isEmpty()) { "a wheel across the list held its rows" }
            scene.holdForWheel(node, if (across) ExactCanvasView.SCROLL_AXIS_X else ExactCanvasView.SCROLL_AXIS_Y, wheel)
            for (y in listOf(10f, 20f)) {
                at = y
                check(scene.placements.move(scene, node, false))
            }
            check(reports.none { it.completed }) { "a wheel step fired scrollend" }
            rest(wheel)
            check(reports.single { it.completed }.offset == 20f)
        }

        for (renewed in listOf(false, true)) with(Trace()) {
            publish()
            val drag = Any()
            begin(drag)
            at = 15f
            check(scene.placements.move(scene, node, false))
            scene.resetOnDecodeFailure()
            rest(drag)
            publish(1, 1, 40f, renewed = renewed)
            check(at == if (renewed) 40f else 55f) {
                "recovery left the finished drag holding a correction"
            }
            check(answers().single().epoch == if (renewed) 0 else 1)
            check(reports.count { it.completed } == if (renewed) 0 else 1)
        }

        with(Trace()) {
            publish(top = 800f)
            reports.clear()
            publish(top = 900f)
            check(reports.singleOrNull()?.offset == 600f) {
                "a changed top clamped to the same end lost its report"
            }
            reports.clear()
            publish(top = 900f)
            check(reports.isEmpty())
        }

        with(Trace()) {
            publish(top = 0f)
            val drag = Any()
            begin(drag)
            reports.clear()
            publish(top = 500f, quietHi = 100f)
            check(reports.singleOrNull()?.let { it.live && it.offset == 500f } == true) {
                "the held finger hid a window change: $reports"
            }
            rest(drag)
            publish(requestsOnly = true, revision = scene.revision)
            check(!scene.wroteScroll(7, across)) { "a tail loan repeated the write" }
        }

        with(Trace()) {
            publish(top = 0f)
            reports.clear()
            publish(top = 500f, quietHi = 100f)
            check(scene.queueScrollWrites(null, 0) == null) { "a placed list queued a second scroll report" }
            check(reports.singleOrNull()?.offset == 500f) { "the app moved without a window report: $reports" }
            reports.clear()
            publish(top = 500f)
            check(reports.isEmpty()) { "an unchanged request sent another report" }
            val drag = Any()
            begin(drag)
            at = 350f
            rest(drag)
            scene.resetOnDecodeFailure()
            publish(top = 500f) {
                check(at == 350f) { "a native view saw the old request before commit" }
            }
            check(at == 350f && !scene.wroteScroll(7, across)) { "recovery replayed an unchanged request" }
        }

        with(Trace()) {
            publish(top = 120f)
            val drag = Any()
            begin(drag)
            at = 350f
            extent = 250f
            publish(top = 120f)
            check(at == 350f) { "an unchanged request clamped a live drag" }
            publish(top = 600f)
            check(at == 50f) { "a new request escaped the measured range" }
            rest(drag)
            scene.resetOnDecodeFailure()
            publish(top = 25f)
            check(at == 25f) { "recovery replaced the new request with the previous offset" }
        }

        with(Trace()) {
            extent = 0f
            publish()
            extent = 160f
            publish(1)
            check(writes.isEmpty() && answers().single().offset == 0f)
            extent = 800f
            publish(2)
            viewport = 175f
            publish(3)
            publish(3)
            publish(2)
            check(writes == listOf(600f, 625f))
            check(answers().map { it.sequence } == listOf(1, 2, 3))
            val count = reports.size
            publish()
            publish()
            check(reports.size == count)
        }

        with(Trace()) {
            publish(Int.MAX_VALUE, 1, 15f)
            publish(Int.MIN_VALUE, 1, 20f, requestsOnly = true)
            publish(requestsOnly = true)
            publish(Int.MAX_VALUE, 1, 15f, requestsOnly = true)
            check(writes == listOf(15f, 20f) && answers().size == 2)
        }

        for (start in listOf(7700f, 7750f)) for (delta in listOf(10f, 0f)) with(Trace(autoDrain = false)) {
            extent = 8000f
            publish(top = start)
            val drag = Any()
            begin(drag)
            fun move(distance: Float) {
                val next = (at - distance).coerceIn(0f, scene.placements.gestureMax(node))
                if (if (across) node.moveScroll(next, node.scrollY) else node.moveScroll(node.scrollX, next)) check(scene.placements.move(scene, node, false))
            }
            move(50f)
            extent -= 320f
            publish(1, 1, -320f)
            val held = start - 50f
            check(at == held && shown == held - 320f)
            move(delta)
            val raw = held - delta
            val before = shown
            rest(drag)
            check(scene.placements.gestureMax(node) == 7800f && shown == before) {
                "the gesture range changed before the owner answered"
            }
            scene.placements.delivered(scene, reports.last())
            val answer = answers().single()
            check(shown == raw - 320f && at == shown) {
                "drag from $start by 50 then $delta showed $shown and settled at ${at}"
            }
            check(!answer.cancelled && answer.applied == -320f && answer.offset == shown)
            check(reports.single { it.completed }.let { it.offset == raw && it.maximum == 7800f })
            check(reports.last().maximum == 7480f)
        }

        with(Trace()) {
            extent = 8000f
            publish(top = 7700f)
            extent -= 40f
            publish(1, 1, -40f)
            val drag = Any()
            begin(drag)
            extent -= 280f
            publish(2, 1, -320f)
            val fling = android.widget.OverScroller(null)
            check(fling.releaseScroll(scene, node, across, 800f, 50, 1f))
            check(fling.end == 7760) { "the fling must reserve only the remaining 280 points" }
            at = fling.end.toFloat()
            check(scene.placements.move(scene, node, false))
            rest(drag)
            check(at == 7480f && answers().last().applied == -320f)
        }

        with(Trace()) {
            viewport = 380f
            extent = 8000f
            publish(top = 1200f)
            val drag = Any()
            begin(drag)
            at = 712f
            scene.placements.move(scene, node, false)
            val row = SceneNode(49).apply {
                parentId = 7
                flags = FLAG_PRESSABLE
                role = ROLE_BUTTON
                width = if (across) 80f else 320f
                height = if (across) 320f else 80f
                if (across) x = 720f else y = 720f
            }
            scene.nodes[row.id] = row
            node.children = intArrayOf(row.id)
            fun checkRow(top: Float) {
                val x = if (across) top + 1f else 10f
                val y = if (across) 10f else top + 1f
                val hit = hitTestScene(scene, 0, { null }, x, y)
                check(hit.pressableId == row.id && (if (across) hit.pressableX else hit.pressableY) == top) { "r49 missing at $top" }
                check(CanvasAccessibility.hitVirtualAt(scene, x, y, node.width, node.height) == row.id)
            }
            checkRow(8f)
            if (across) row.x += 1600f else row.y += 1600f
            publish(1, 1, 1600f, requestsOnly = true) { checkRow(8f) }
            checkRow(8f)
            node.quietLo = 2300f
            node.quietHi = 2400f
            at = 710f
            scene.placements.move(scene, node, false)
            checkRow(10f)
            check(reports.none { it.live })
            at = 690f
            scene.placements.move(scene, node, false)
            check(reports.single { it.live }.offset == 690f)
            check(writes.isEmpty() && answers().isEmpty())
            rest(drag)
            check(writes == listOf(2290f))
            checkRow(30f)
        }

        with(Trace()) {
            publish()
            val drag = Any()
            begin(drag)
            node.quietLo = 0f
            node.quietHi = 100f
            at = 120f
            check(scene.placements.move(scene, node, false))
            val first = reports.last()
            check(first.live && first.offset == 120f)
            at = 300f
            check(scene.placements.move(scene, node, false))
            check(reports.last() === first)
            scene.placements.delivered(scene, first)
            val latest = reports.last()
            check(latest.live && latest.offset == 300f)
            rest(drag)
            val settled = reports.size
            scene.placements.delivered(scene, latest)
            check(reports.size == settled)
        }

        // A turn without a new scene can move the interval between two reports.
        with(Trace()) {
            publish()
            begin(Any())
            node.quietLo = 0f
            node.quietHi = 100f
            at = 120f
            check(scene.placements.move(scene, node, false))
            val first = reports.last()
            scene.placements.delivered(scene, first, floatArrayOf(110f, 200f))
            at = 150f
            scene.placements.move(scene, node, false)
            check(reports.last() === first) { "a move inside the new interval reports" }
            scene.placements.delivered(scene, first.copy(generation = generation - 1), floatArrayOf(0f, 900f))
            at = 210f
            scene.placements.move(scene, node, false)
            check(reports.last().offset == 210f) { "the interval of a former list holds" }
        }

        for (delivered in listOf(false, true)) with(Trace()) {
            publish()
            at = 100f
            if (delivered) {
                publish(1, 5, 20f)
                publish(1, 5, 20f)
            }
            publish(2, 5, 35f, requestsOnly = true)
            publish(1, 5, 20f)
            check(at == 135f && answers().last().applied == 35f)
            publish(3, 5, 31.25f)
            check(at == 131.25f)
            publish()
            publish(4, 6, 10f)
            check(at == 141.25f)
            publish(5, 7, -200f)
            val clamped = answers().last()
            check(clamped.applied == -200f && clamped.offset == 0f && !clamped.cancelled)
            check(reports.last().sequence == null && reports.last().offset == 0f)
        }

        with(Trace()) {
            publish(1)
            val first = Any()
            begin(first)
            at = 598f
            check(scene.placements.move(scene, node, false))
            check(reports.last().sequence == 0)
            publish(2)
            check(answers().last().cancelled && at == 598f)
            publish(3, 1, 20f)
            val second = Any()
            begin(second)
            publish(4, 1, 35f)
            publish(3, 1, 20f)
            rest(first)
            check(writes == listOf(600f))
            at = 500f
            check(scene.placements.move(scene, node, false))
            rest(second)
            check(writes == listOf(600f, 535f))
            val last = reports.takeLast(4)
            check(last[0].completed && last[0].offset == 500f)
            check(last[1].sequence == 0 && last[1].epoch == 2)
            check(last[2].sequence == 4 && last[2].applied == 35f)
            check(last[3].sequence == null && last[3].offset == 535f)
            rest(second)
            check(reports.takeLast(4) == last)
        }

        with(Trace(autoDrain = false)) {
            extent = 8000f
            publish()
            val drag = Any()
            at = 1800f
            begin(drag)
            at = 1950f
            check(scene.placements.move(scene, node, true))
            extent += 3040f
            publish(1, 1, 3040f)
            at = 1700f
            rest(drag)
            check(writes.isEmpty())
            check(shown == 4740f) {
                "the displayed correction vanished while the rest report was pending"
            }
            scene.placements.delivered(scene, reports.last())
            check(writes == listOf(4740f)) { "reversal at ${at} lost the displacement" }
            check(!answers().single().cancelled)
        }

        with(Trace()) {
            publish()
            val drag = Any()
            begin(drag)
            publish(1, 1, 20f)
            at = 201f
            // The owner has seen the last sample and withdrawn the departed run.
            publish()
            rest(drag)
            check(answers().isEmpty() && writes.isEmpty())
            begin(drag)
            publish(2, 2, 35f)
            publish()
            rest(drag)
            check(writes.isEmpty() && answers().isEmpty())
            begin(drag)
            extent = 250f
            publish(3, 3, 20f)
            check(at == 201f && writes.isEmpty())
            rest(drag)
            check(answers().last().offset == 50f && writes == listOf(50f))
            begin(drag)
            publish(4, 4, -10f)
            publish(mounted = false)
            generation++
            publish(1)
            rest(drag)
            val fresh = answers().last()
            check(fresh.sequence == 1 && fresh.generation == generation && fresh.epoch == 0)
            check(!fresh.cancelled && at == 50f)
            begin(drag)
            publish(2, 1, -30f)
            generation++
            publish(1, 1, 12f)
            rest(drag)
            check(at == 12f && answers().last().epoch == 0)
        }

        with(Trace()) {
            publish(1)
            val drag = Any()
            begin(drag)
            extent = 250f
            publish(2)
            check(at == 600f && writes == listOf(600f))
            check(answers().last().cancelled && answers().last().offset == 50f)
            rest(drag)
            check(at == 50f && writes == listOf(600f, 50f))
            check(reports.last().offset == 50f && reports.last().maximum == 50f)
        }

        with(Trace()) {
            publish(1, 1, 20f)
            scene.resetOnDecodeFailure()
            publish(1, 1, 20f)
            check(at == 20f && answers().size == 1 && writes == listOf(20f))
            val drag = Any()
            begin(drag)
            publish(2, 1, 35f)
            check(shown == 35f)
            publish(1, 1, 20f, requestsOnly = true) { check(shown == 35f) }
            publish(1, 1, 12f, renewed = true) { check(shown == 0f) }
            rest(drag)
            check(at == 12f && answers().last().epoch == 0)
            check(writes == listOf(20f, 12f))
        }

        // A placement can synchronously reveal a focused field during recovery.
        with(Trace()) {
            publish()
            scene.resetOnDecodeFailure()
            scene.placements.attach({ reports.add(it) }) {
                writes.add(at)
                at = 60f
                scene.placements.move(scene, it, true)
            }
            publish(1, 1, 20f)
            check(reports.count { it.completed } == 1) { "the field reveal never reported rest" }
            check(answers().size == 1 && answers().single().offset == 20f)
            check(reports.last().offset == 60f)
        }

        // A sheet can stop a fling before commit. The new top revokes the correction.
        with(Trace()) {
            publish(top = 0f)
            val fling = Any()
            begin(fling)
            publish(1, 1, 20f, top = 0f)
            check(at == 0f && writes.isEmpty())
            publish(top = 100f) {
                check(shown == 100f)
                rest(fling)
            }
            check(at == 100f && writes.isEmpty()) {
                "a fling stopped before commit applied a revoked correction: ${at} $writes"
            }
            check(answers().none { !it.cancelled }) { "a revoked correction was answered as applied" }
        }

        with(Trace()) {
            publish()
            val malformed = ByteBuffer.allocate(20).order(ByteOrder.LITTLE_ENDIAN)
                .put("EXLP".toByteArray()).putInt(1).putInt(7).putInt(generation).putInt(1)
            malformed.rewind()
            check(runCatching { scene.placements.read(scene, malformed) }.isFailure)
            check(answers().isEmpty() && writes.isEmpty())
        }
    }
}
