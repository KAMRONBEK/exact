package dev.exact.canvas

import android.app.Activity
import android.view.Choreographer
import android.view.MotionEvent
import android.view.View
import android.widget.OverScroller
import java.nio.IntBuffer
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** Layers that follow scrollers (op 31 mode 2) as the reader's scrolling, a driver's scrolls and exact2's streams move
 * them (LLP 1057.003 D5). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ScrollBoundLayersTest {
    @Implements(Owner::class, isInAndroidSdk = false)
    class ScrollOwner {
        @org.robolectric.annotation.RealObject private lateinit var real: Owner
        @Implementation fun __constructor__(hwbuf: Boolean, fast: Boolean, priority: Int, intent: (String) -> String?) {
            // The shadow skips Owner's initializers; [ExactView.takeOwned] drains its queue.
            Owner::class.java.getDeclaredField("queue").apply { isAccessible = true }
                .set(real, java.util.concurrent.ConcurrentLinkedQueue<Owner.Pub>())
        }
        /** The [Owner] step that takes the scrolls sent now: one for them all, unless a test moves it on. */
        var step = 1
        val moves = ArrayList<Triple<Int, Float, Float>>()
        @Implementation fun scrolled(id: Int, dx: Float, dy: Float, rev: Int, seq: Int): Int {
            moves.add(Triple(id, dx, dy))
            return step
        }
        @Implementation fun scroll(dy: Float, seq: Int): Int = step
        @Implementation fun call(f: () -> Unit) = f()
        @Implementation fun answer(waitMs: Long, f: () -> Unit): Boolean = false
        @Implementation fun timerReader(view: Any) {}
        @Implementation fun timerReport(view: Any, scrolling: Boolean, sampling: Boolean, applied: Long, began: Long, ended: Long) {}
    }

    private fun scrollLayerOp(layerId: Int): IntArray {
        val drawing = intArrayOf(2, 0xff0000ff.toInt(), 0, 0, 100f.toRawBits(), 100f.toRawBits()) + IntArray(8)
        val header = intArrayOf(
            1f.toRawBits(), 0, 0, 0, 1f.toRawBits(), 0, 0, 0,
            0, 0, 1f.toRawBits(), 0, 1f.toRawBits(), 0, 0, 1f.toRawBits(), -1,
        )
        return intArrayOf(30, layerId, header.size + drawing.size) + header + drawing
    }

    /** Op 30 for a layer whose drawing's word 2 is a dash phase (0). */
    private fun dashLayerOp(layerId: Int): IntArray {
        val drawing = intArrayOf(2, 0xff0000ff.toInt(), 0f.toRawBits(), 0, 100f.toRawBits(), 100f.toRawBits()) + IntArray(8)
        val header = intArrayOf(
            1f.toRawBits(), 0, 0, 0, 1f.toRawBits(), 0, 0, 0,
            0, 0, 1f.toRawBits(), 0, 1f.toRawBits(), 0, 1f.toRawBits(), 1f.toRawBits(), 2,
        )
        return intArrayOf(30, layerId, header.size + drawing.size) + header + drawing
    }

    private fun scrollTrackWords(
        prop: Int, scroller: Int, rangeA: Float, rangeB: Float, initialOffset: Float, from: Float, to: Float, axis: Int = 0,
    ) = intArrayOf(
        prop, 0, Layers.MODE_SCROLL, 0, 0, 1f.toRawBits(), 1f.toRawBits(), 0, 3,
        scroller, axis, *doubleWords(rangeA.toDouble()), *doubleWords(rangeB.toDouble()), initialOffset.toRawBits(),
        0, 2, 0, from.toRawBits(), 0, 1f.toRawBits(), to.toRawBits(), 0,
    )

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun scrollingMoveFlingAndToldUpdateScrollBoundLayersWithoutChoreographerSpin() {
        val activity = Robolectric.buildActivity(Activity::class.java).get()
        activity.intent.putExtra("async", "0")
        val view = ExactView(activity, false) {}
        view.deviceScale = 2f
        view.streamScale = 2f
        view.owner = Owner(false, false, 0) { null }
        view.started = true
        view.ticker = View(activity)

        val tracks = scrollTrackWords(0, 1, 0f, 200f, 0f, 0f, 1f) +
            scrollTrackWords(1, 1, 0f, 200f, 0f, 0f, 100f)
        val stream = scrollLayerOp(7) + intArrayOf(31, 7, tracks.size) + tracks
        val applyStream = ExactView::class.java.getDeclaredMethod("applyStream", IntBuffer::class.java, IntArray::class.java).apply { isAccessible = true }
        val samplerPosted = ExactView::class.java.getDeclaredField("samplerPosted").apply { isAccessible = true }
        applyStream.invoke(view, IntBuffer.wrap(stream), null)

        val node = view.layers.node(7)
        assertEquals(0f, node.alpha, 1e-4f)
        assertEquals(0f, node.translationX, 1e-3f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // Before told(), a finger's move is pending for its scroller: the layer follows it from where the stream has it.
        val sField = Scrolling::class.java.getDeclaredField("scrollers").apply { isAccessible = true }
        val activeField = Scrolling::class.java.getDeclaredField("active").apply { isAccessible = true }
        val sidewaysField = Scrolling::class.java.getDeclaredField("sideways").apply { isAccessible = true }
        val modeField = Scrolling::class.java.getDeclaredField("mode").apply { isAccessible = true }
        val move = Scrolling::class.java.getDeclaredMethod("move", Float::class.java).apply { isAccessible = true }
        val down = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 10f, 10f, 0)
        view.scrolling.touch(down); down.recycle()
        view.scrolling.under(view.scrolling.serial, intArrayOf(
            0, 1, 0, 1, 2 or 4, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0, 200f.toBits(), 200f.toBits()))
        val s = (sField.get(view.scrolling) as Map<*, *>)[1] as Scrolling.Scroller
        activeField.set(view.scrolling, listOf(s))
        sidewaysField.setBoolean(view.scrolling, false)
        modeField.setInt(view.scrolling, Scrolling.DRAGGING)

        move.invoke(view.scrolling, 100f) // 100 px at 2x = 50 pts -> 25% of [0, 200]
        val pts = Layers.ScrollAt()
        assertFalse(view.scrolling.pointsOf(1, pts))
        assertEquals(0.25f, node.alpha, 1e-4f)
        assertEquals(25f, node.translationX, 1e-3f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A statement that takes the move: the next one goes on from where it says.
        val statement = intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 50f.toBits(), 0, 0, 200f.toBits(), 200f.toBits(), 0, 0)
        view.owner!!.queue.add(Owner.Pub(1L, null, false, 1, 1, 2f, statement, null, null, null))
        assertTrue(ExactView::class.java.getDeclaredMethod("takeOwned").apply { isAccessible = true }.invoke(view) as Boolean)
        assertTrue(view.scrolling.pointsOf(1, pts))
        assertEquals(50f, pts.shown[0], 1e-3f)
        move.invoke(view.scrolling, 100f) // +50 pts -> 100 pts (50%)
        assertEquals(0.5f, node.alpha, 1e-4f)
        assertEquals(50f, node.translationX, 1e-3f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // Fling frame drives move() through flinger and updates the RenderNode without posting sampler.
        val flingField = Scrolling::class.java.getDeclaredField("fling").apply { isAccessible = true }
        val flingAtField = Scrolling::class.java.getDeclaredField("flingAt").apply { isAccessible = true }
        val flingerField = Scrolling::class.java.getDeclaredField("flinger").apply { isAccessible = true }
        val fling = flingField.get(view.scrolling) as OverScroller
        val flinger = flingerField.get(view.scrolling) as Choreographer.FrameCallback
        modeField.setInt(view.scrolling, Scrolling.FLINGING)
        flingAtField.setInt(view.scrolling, 0)
        fling.startScroll(0, 0, 0, 100, 100) // +100 px (+50 pts) -> 150 pts (75%)
        ShadowSystemClock.advanceBy(Duration.ofMillis(100))
        flinger.doFrame(0L)
        assertEquals(0.75f, node.alpha, 1e-4f)
        assertEquals(75f, node.translationX, 1e-3f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // App-driven revision in told() updates offset directly on placeScrolled().
        view.scrolling.told(intArrayOf(2f.toBits(), 1, 2 or 4, 1, 0, 180f.toBits(), 0, 0, 200f.toBits(), 200f.toBits(), 0, 0))
        view.placeScrolled()
        assertEquals(0.9f, node.alpha, 1e-4f)
        assertEquals(90f, node.translationX, 1e-3f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // Gone scroller is forgotten cleanly on told().
        view.scrolling.told(intArrayOf(2f.toBits()))
        assertFalse(view.scrolling.pointsOf(1, pts))
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun programmaticShiftScrollByAndApplyStreamResetUpdateScrollBoundLayers() {
        val activity = Robolectric.buildActivity(Activity::class.java).get()
        activity.intent.putExtra("async", "0")
        val view = ExactView(activity, false) {}
        view.deviceScale = 2f
        view.streamScale = 2f
        view.owner = Owner(false, false, 0) { null }
        view.started = true
        view.ticker = View(activity)

        val applyStream = ExactView::class.java.getDeclaredMethod("applyStream", IntBuffer::class.java, IntArray::class.java).apply { isAccessible = true }
        val applyMove = ExactView::class.java.getDeclaredMethod("applyMove", IntBuffer::class.java).apply { isAccessible = true }
        val moveBases = ExactView::class.java.getDeclaredMethod("moveBases", IntBuffer::class.java).apply { isAccessible = true }
        val applyMoveTracks = ExactView::class.java.getDeclaredMethod("applyMoveTracks", IntBuffer::class.java).apply { isAccessible = true }
        val samplerPosted = ExactView::class.java.getDeclaredField("samplerPosted").apply { isAccessible = true }
        val groupsField = ExactView::class.java.getDeclaredField("groups").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val groups = groupsField.get(view) as HashMap<Int, android.graphics.RenderNode>
        groups[1] = android.graphics.RenderNode("group 1")

        val tracks = scrollTrackWords(0, 1, 0f, 200f, 0f, 0f, 1f)
        val fullStream = scrollLayerOp(7) + intArrayOf(31, 7, tracks.size) + tracks
        applyStream.invoke(view, IntBuffer.wrap(fullStream), null)
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // Programmatic SHIFT moves group 1 without Scrolling tracking it: layer 7 follows the group.
        val shift = intArrayOf(22, 1, 1, 0, (-200f).toRawBits()) // -200 px at 2x = +100 pts (50%)
        applyMove.invoke(view, IntBuffer.wrap(shift))
        moveBases.invoke(view, IntBuffer.wrap(shift))
        view.placeScrolled()
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A move's tracks bring a scroll-only layer, encoded at 100 where the move put the scroller: it shows there,
        // and no frame loop starts.
        val track8 = scrollTrackWords(0, 1, 0f, 200f, 100f, 0f, 1f)
        val moveWithTracks = shift + scrollLayerOp(8) + intArrayOf(31, 8, track8.size) + track8
        applyMoveTracks.invoke(view, IntBuffer.wrap(moveWithTracks))
        view.sampleScrollLayers()
        assertEquals(0.5f, view.layers.node(8).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A driver's scrollBy() of the feed exact2 names: its layers follow the feed's group and the pending scroll.
        view.scrolling.told(intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 100f.toBits(), 0, 0, 200f.toBits(), 200f.toBits(), 0, 0))
        view.owner!!.queue.add(Owner.Pub(1L, null, false, 0, 1, 2f, null, null, null, null))
        assertTrue(ExactView::class.java.getDeclaredMethod("takeOwned").apply { isAccessible = true }.invoke(view) as Boolean)
        view.scrollBy(100f) // -200 - 100 = -300 px at 2x = +150 pts (75%)
        assertEquals(-300f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.75f, view.layers.node(7).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // makeSoon() mounts a deferred row carrying a scroll-bound layer at the live offset without posting sampler.
        val makeSoon = ExactView::class.java.getDeclaredMethod("makeSoon").apply { isAccessible = true }
        val laterRowsField = ExactView::class.java.getDeclaredField("laterRows").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val laterRows = laterRowsField.get(view) as HashMap<Int, Structure.Later>
        view.layout(0, 0, 200, 400)
        val rowBody = intArrayOf(29, 9, 16)
        val rowHeader = intArrayOf(15, 42, 0, 100f.toRawBits(), 50f.toRawBits(), rowBody.size)
        val track9 = scrollTrackWords(0, 1, 0f, 200f, 0f, 0f, 1f)
        val deferredWords = rowHeader + rowBody + scrollLayerOp(9) + intArrayOf(31, 9, track9.size) + track9
        val wait = Structure.Later(IntBuffer.wrap(deferredWords), 0, rowHeader.size + rowBody.size).apply {
            end = deferredWords.size
            top = 300f // top + feedY(-300) = 0 -> inside viewport [0, 400]
        }
        laterRows[42] = wait
        makeSoon.invoke(view)
        assertEquals(0.75f, view.layers.node(9).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A paint that sends layer 7's track again at 0 drew the feed at 0, before the driver's 100 px it has yet to
        // apply: 50 points. Its statement no longer has the feed, as a driver's scroll takes it from the reader.
        view.scrolling.told(intArrayOf(2f.toBits()))
        applyStream.invoke(view, IntBuffer.wrap(fullStream), null)
        view.sampleScrollLayers()
        assertEquals(0.25f, view.layers.node(7).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A move takes layer 8 off its scroller: it shows its base with that move, and no frame loop starts.
        applyMoveTracks.invoke(view, IntBuffer.wrap(shift + intArrayOf(31, 8, 0)))
        view.sampleScrollLayers()
        assertEquals(1f, view.layers.node(8).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))
    }

    /** An ExactView whose exact2 runs on an owner, at 2x, with scroller 1's group drawn, and that group map. */
    private fun ownedView(async: Boolean = false): Triple<ExactView, Owner, HashMap<Int, android.graphics.RenderNode>> {
        val activity = Robolectric.buildActivity(Activity::class.java).get()
        activity.intent.putExtra("async", if (async) "1" else "0")
        val view = ExactView(activity, false) {}
        view.deviceScale = 2f
        val owner = Owner(false, false, 0) { null }
        view.owner = owner
        view.started = true
        view.ticker = View(activity)
        view.layout(0, 0, 200, 600)
        @Suppress("UNCHECKED_CAST")
        val groups = ExactView::class.java.getDeclaredField("groups").apply { isAccessible = true }
            .get(view) as HashMap<Int, android.graphics.RenderNode>
        groups[1] = android.graphics.RenderNode("group 1")
        return Triple(view, owner, groups)
    }

    private fun takeOwned(view: ExactView) =
        ExactView::class.java.getDeclaredMethod("takeOwned").apply { isAccessible = true }.invoke(view) as Boolean

    private fun owned(
        ops: IntArray, move: Boolean = false, seq: Int = 0, feed: Int = 1, scrollers: IntArray? = null, scale: Float = 2f,
        driven: IntArray? = null, painted: IntArray? = null,
    ) = Owner.Pub(1L, IntBuffer.wrap(ops), move, seq, feed, scale, scrollers, null, null, null, driven = driven, painted = painted)

    /** [Native.painted]'s words: each scroller's rows drawn at its offset down, in points. */
    private fun paintedAt(vararg down: Pair<Int, Float>) =
        down.flatMap { (id, y) -> listOf(id, 0f.toRawBits(), y.toRawBits()) }.toIntArray()

    /** Scrolls sent from now are in [Owner] step [step]. */
    private fun step(owner: Owner, step: Int) { org.robolectric.shadow.api.Shadow.extract<ScrollOwner>(owner).step = step }

    /** [Native.driven]'s words: scroller [id], which a driver moves, at [at] points, its rows painted at [drawn] device
     * pixels, scrolling from [min] to [max] points, with vertical claim displacement [claimY] points. */
    private fun feedAt(at: Float, drawn: Float, id: Int = 1, max: Float = 400f, min: Float = 0f, claimY: Float = 0f) =
        intArrayOf(id, at.toBits(), drawn.toBits(), min.toBits(), max.toBits(), claimY.toBits())

    /** A finger on scroller [id] moves it [px] down (or across when [sideways]), as [Scrolling] does. */
    private fun fingerMoves(view: ExactView, id: Int, px: Float, mode: Int = Scrolling.DRAGGING, sideways: Boolean = false) {
        fun field(name: String) = Scrolling::class.java.getDeclaredField(name).apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val s = (field("scrollers").get(view.scrolling) as Map<Int, Scrolling.Scroller>)[id]!!
        field("active").set(view.scrolling, listOf(s))
        field("sideways").setBoolean(view.scrolling, sideways)
        field("mode").setInt(view.scrolling, mode)
        Scrolling::class.java.getDeclaredMethod("move", Float::class.java).apply { isAccessible = true }.invoke(view.scrolling, px)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun ownedStreamsPutScrollBoundLayersWhereTheirScrollersShow() {
        val (view, owner, groups) = ownedView()
        val samplerPosted = ExactView::class.java.getDeclaredField("samplerPosted").apply { isAccessible = true }

        // A scroller the reader does not have, painted at 0. A move of 200 px at 2x (100 points) carries a new layer's
        // track, encoded at 100, which the drain takes before it applies the move.
        val t7 = scrollTrackWords(0, 1, 0f, 200f, 0f, 0f, 1f)
        owner.queue.add(owned(scrollLayerOp(7) + intArrayOf(31, 7, t7.size) + t7))
        assertTrue(takeOwned(view))
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)

        val t8 = scrollTrackWords(0, 1, 0f, 200f, 100f, 0f, 1f)
        val moveWithT8 = intArrayOf(22, 1, 1, 0, (-200f).toRawBits()) + scrollLayerOp(8) + intArrayOf(31, 8, t8.size) + t8
        owner.queue.add(owned(moveWithT8, move = true))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.5f, view.layers.node(8).alpha, 1e-4f)

        // Painted at 100: layer 7's track, encoded at 0, comes again, and layer 8's, encoded there, is kept. Then moved
        // 100 px more: 150 points.
        val t7at100 = scrollTrackWords(0, 1, 0f, 200f, 100f, 0f, 1f)
        owner.queue.add(owned(intArrayOf(20, 1, 21, 31, 7, t7at100.size) + t7at100))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.5f, view.layers.node(8).alpha, 1e-4f)

        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-100f).toRawBits()), move = true))
        assertTrue(takeOwned(view))
        assertEquals(0.75f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.75f, view.layers.node(8).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A tap links the scroller with no statement and no finger's move: the reader does not have it, so through a
        // driver's scroll its group shows where it is. A paint made before the scroll keeps the tracks, so it drew the
        // feed at 0, and the scroll counts on it once; then the move that takes the scroll.
        val down = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 10f, 10f, 0)
        view.scrolling.touch(down); down.recycle()
        view.scrolling.under(view.scrolling.serial, intArrayOf(
            0, 1, 0, 1, 2 or 4, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0, 200f.toBits(), 200f.toBits()))
        assertFalse(view.scrolling.pointsOf(1, Layers.ScrollAt()))
        owner.queue.add(owned(scrollLayerOp(7) + intArrayOf(31, 7, t7.size) + t7 + intArrayOf(31, 8, t7.size) + t7))
        assertTrue(takeOwned(view))
        view.scrollBy(200f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(20, 1, 21)))
        assertTrue(takeOwned(view))
        assertEquals(-200f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()), move = true, seq = 1))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        // A finger's move before any statement, then a driver's scroll: each pending, and the group and its layers go
        // on from where the move put them. The move that takes both says where exact2 stopped.
        fingerMoves(view, 1, 50f)
        assertFalse(view.scrolling.pointsOf(1, Layers.ScrollAt()))
        assertEquals(-250f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.625f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(100f)
        assertEquals(-350f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.875f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-300f).toRawBits()), move = true, seq = 3))
        assertTrue(takeOwned(view))
        assertEquals(0.75f, view.layers.node(7).alpha, 1e-4f)

        // One drain: a move of scroller 2 by 200 px with layer 10's track, encoded at 100, then a paint that keeps it.
        // The move's translation never shows: the paint drew scroller 2 at 100, where the track was encoded. It drew
        // scroller 3's rows too, at 0.
        groups[2] = android.graphics.RenderNode("group 2")
        groups[3] = android.graphics.RenderNode("group 3")
        val t10 = scrollTrackWords(0, 2, 0f, 200f, 100f, 0f, 1f)
        val move2 = intArrayOf(22, 2, 1, 0, (-300f).toRawBits(), 2, 0, (-200f).toRawBits())
        owner.queue.add(owned(move2 + scrollLayerOp(10) + intArrayOf(31, 10, t10.size) + t10, move = true, seq = 3))
        owner.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21, 20, 3, 21), seq = 3,
            painted = paintedAt(1 to 150f, 2 to 100f, 3 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, groups[2]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(10).alpha, 1e-4f)

        // Row 42 waits to be made, with its layer 11. A move of scroller 3 by 200 px brings that layer's track, encoded
        // at 100: the move does not make the row. A second move takes the scroller 100 px on before the row is made, and
        // the layer, once made, is where that one put it.
        val rowBody = intArrayOf(29, 11, 16)
        val rowHeader = intArrayOf(15, 42, 0, 100f.toRawBits(), 50f.toRawBits(), rowBody.size)
        val rowWords = rowHeader + rowBody + scrollLayerOp(11)
        val wait = Structure.Later(IntBuffer.wrap(rowWords), 0, rowHeader.size + rowBody.size).apply { end = rowWords.size }
        @Suppress("UNCHECKED_CAST")
        fun later(name: String) = ExactView::class.java.getDeclaredField(name).apply { isAccessible = true }
            .get(view) as HashMap<Int, Structure.Later>
        later("laterRows")[42] = wait
        later("laterLayers")[11] = wait
        val t11 = scrollTrackWords(0, 3, 0f, 200f, 100f, 0f, 1f)
        owner.queue.add(owned(intArrayOf(22, 1, 3, 0, (-200f).toRawBits(), 31, 11, t11.size) + t11, move = true, seq = 3))
        assertTrue(takeOwned(view))
        assertFalse(wait.made)
        owner.queue.add(owned(intArrayOf(22, 1, 3, 0, (-300f).toRawBits()), move = true, seq = 3))
        assertTrue(takeOwned(view))
        ExactView::class.java.getDeclaredMethod("makeOne", Structure.Later::class.java, Boolean::class.javaPrimitiveType)
            .apply { isAccessible = true }.invoke(view, wait, true)
        view.sampleScrollLayers()
        assertTrue(wait.made)
        assertEquals(-300f, groups[3]!!.translationY, 1e-3f)
        assertEquals(0.75f, view.layers.node(11).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // A paint brings scroller 4's group, which no frame has drawn yet, and a move of it by 200 px in the same drain:
        // the move makes the group's node, so its rows and its layer show where the move put them.
        val t12 = scrollTrackWords(0, 4, 0f, 200f, 0f, 0f, 1f)
        owner.queue.add(owned(intArrayOf(20, 4) + scrollLayerOp(12) + intArrayOf(31, 12, t12.size) + t12 + intArrayOf(21), seq = 3))
        owner.queue.add(owned(intArrayOf(22, 1, 4, 0, (-200f).toRawBits()), move = true, seq = 3))
        assertNull(groups[4])
        assertTrue(takeOwned(view))
        assertEquals(-200f, groups[4]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(12).alpha, 1e-4f)

        // The first stream names the feed, after a driver's scroll it does not include: the scroll moved the feed's
        // group, which shows where it is, not where the statement last put it.
        val (view2, owner2, groups2) = ownedView()
        view2.scrolling.told(intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0))
        view2.scrollBy(200f)
        owner2.queue.add(owned(scrollLayerOp(7) + intArrayOf(31, 7, t7.size) + t7))
        assertTrue(takeOwned(view2))
        assertEquals(-200f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view2.layers.node(7).alpha, 1e-4f)

        // Mid-fling at 600 points, a paint at 300 mounts row 5 900 px down, out of view, with a scroll-bound dash. The
        // fling's place for the group brings the row into view with the scroller where it was: its phase records.
        val (view3, owner3, groups3) = ownedView()
        view3.scrolling.told(intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 300f.toBits(), 0, 600f.toBits(), 2000f.toBits(), 2000f.toBits(), 0, 0))
        fingerMoves(view3, 1, 600f, Scrolling.FLINGING)
        val dashTrack = scrollTrackWords(6, 1, 0f, 1000f, 300f, 0f, 100f)
        val row5Body = intArrayOf(29, 9, 16)
        val row5Op = intArrayOf(15, 5, 0, 100f.toRawBits(), 100f.toRawBits(), row5Body.size) + row5Body
        val midFlingStream = intArrayOf(20, 1) + row5Op + dashLayerOp(9) + intArrayOf(31, 9, dashTrack.size) + dashTrack +
            intArrayOf(17, 5, 0, 900f.toRawBits(), 21)
        val scrollersAt300 = intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 300f.toBits(), 0, 600f.toBits(), 2000f.toBits(), 2000f.toBits(), 0, 0)
        owner3.queue.add(owned(midFlingStream, scrollers = scrollersAt300))
        assertTrue(takeOwned(view3))
        assertEquals(-600f, groups3[1]!!.translationY, 1e-3f)
        val layersMapField = Layers::class.java.getDeclaredField("layers").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val layer9 = (layersMapField.get(view3.layers) as Map<Int, Any>)[9]!!
        val phaseField = layer9.javaClass.getDeclaredField("phase").apply { isAccessible = true }
        assertEquals(60f, phaseField.getFloat(layer9), 1e-3f)
        assertFalse(view3.layers.playing())
        assertFalse(samplerPosted.getBoolean(view3))
    }

    /** Op 30 for layer [id] and op 31 with one opacity track on [scroller] ([axis]: 0 Y, 1 X) from [rangeA] to [rangeB]. */
    private fun scrollLayer(id: Int, scroller: Int, rangeA: Float, rangeB: Float, at: Float, axis: Int = 0): IntArray {
        val t = scrollTrackWords(0, scroller, rangeA, rangeB, at, 0f, 1f, axis = axis)
        return scrollLayerOp(id) + intArrayOf(31, id, t.size) + t
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun driversScrollsMovesAndPaintsKeepTheOffsetScrollBoundLayersFollow() {
        // A driver's scroll goes on from where a finger's fling put the feed, before any stream has the fling; then the
        // move that takes both, with the statement of where they put it.
        val (view, owner, groups) = ownedView()
        fun at(points: Float) = intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, points.toBits(), 0, 0, 200f.toBits(), 200f.toBits(), 0, 0)
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = at(0f)))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 200f, Scrolling.FLINGING)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(20f)
        assertEquals(-220f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-220f).toRawBits()), move = true, seq = 2, scrollers = at(110f)))
        assertTrue(takeOwned(view))
        assertEquals(0.55f, view.layers.node(7).alpha, 1e-4f)

        // A step at 100 points, painted at 99.875. A driver's quarter pixel crosses it, and the move that takes the
        // scroll translates nothing at 2x: the layer stays past the step, as does one whose track the move brings.
        val (view2, owner2) = ownedView()
        owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 99.875f) + scrollLayerOp(8)))
        assertTrue(takeOwned(view2))
        assertEquals(0f, view2.layers.node(7).alpha, 1e-4f)
        view2.scrollBy(0.25f)
        assertEquals(1f, view2.layers.node(7).alpha, 1e-4f)
        val t8 = scrollTrackWords(0, 1, 100f, 100f, 100f, 0f, 1f)
        owner2.queue.add(owned(intArrayOf(22, 1, 1, 0, 0, 31, 8, t8.size) + t8, move = true, seq = 1))
        assertTrue(takeOwned(view2))
        assertEquals(1f, view2.layers.node(7).alpha, 1e-4f)
        assertEquals(1f, view2.layers.node(8).alpha, 1e-4f)

        // Without a driver's scroll, the same move's track for layer 8 moves layer 7 across the step with it.
        val (view3, owner3) = ownedView()
        owner3.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 99.875f) + scrollLayerOp(8)))
        assertTrue(takeOwned(view3))
        owner3.queue.add(owned(intArrayOf(22, 1, 1, 0, 0, 31, 8, t8.size) + t8, move = true))
        assertTrue(takeOwned(view3))
        assertEquals(1f, view3.layers.node(7).alpha, 1e-4f)
        assertEquals(1f, view3.layers.node(8).alpha, 1e-4f)

        // Moved to 100 points, then painted there with a new layer's track encoded at 100: the layer the paint keeps,
        // whose track was encoded at 0, shows 100 with it.
        val (view4, owner4) = ownedView()
        owner4.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view4))
        owner4.queue.add(owned(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()), move = true))
        assertTrue(takeOwned(view4))
        owner4.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(8, 1, 0f, 200f, 100f)))
        assertTrue(takeOwned(view4))
        assertEquals(0.5f, view4.layers.node(8).alpha, 1e-4f)
        assertEquals(0.5f, view4.layers.node(7).alpha, 1e-4f)

        // A driver's scroll of a feed no frame has drawn makes its group's node, and its layers follow it.
        val (view5, owner5, groups5) = ownedView()
        owner5.queue.add(owned(intArrayOf(20, 44, 21) + scrollLayer(7, 44, 0f, 200f, 0f), feed = 44))
        assertTrue(takeOwned(view5))
        assertNull(groups5[44])
        view5.scrollBy(200f)
        assertEquals(-200f, groups5[44]!!.translationY, 1e-3f)
        assertEquals(0.5f, view5.layers.node(7).alpha, 1e-4f)
    }

    /** Native for exact2 on the view's thread (owner=0), with no drawing and a statement of [scrollers]. */
    @Implements(Native::class, isInAndroidSdk = false)
    class Statement {
        companion object {
            var scrollers: IntArray? = null
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun frame(vsync: Boolean): IntArray? = null
            @JvmStatic @Implementation fun fields(): IntArray? = null
            @JvmStatic @Implementation fun bars(): IntArray? = null
            @JvmStatic @Implementation fun chrome(): IntArray? = null
            @JvmStatic @Implementation fun scrollers(): IntArray? = scrollers
            @JvmStatic @Implementation fun streamScale(): Float = 2f
        }
    }

    @Test
    @Config(shadows = [Statement::class, ScrollOwner::class])
    fun aStatementWithoutDrawingMovesTheLayersFollowingItsScrollers() {
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view))
        var invalidated = 0
        view.ticker = object : View(view.context) {
            override fun invalidate() { invalidated++; super.invalidate() }
        }
        view.owner = null
        Statement.scrollers = intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 100f.toBits(), 0, 0, 200f.toBits(), 200f.toBits(), 0, 0)
        try {
            ExactView::class.java.getDeclaredMethod("take", Boolean::class.javaPrimitiveType).apply { isAccessible = true }
                .invoke(view, false)
        } finally {
            Statement.scrollers = null
        }
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertTrue(invalidated > 0)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun followingScrollersThroughTheViewAllocatesNothing() {
        // Ids over 127, which a HashMap boxes at each lookup: Scrolling has scroller 200 (a statement, and a finger's
        // move in no stream yet), 201 is where moves translate its group, and 202 is the feed a driver's scroll moved.
        // Row 5, in 201's group far out of view, has a dash that follows 201: each scroll asks whether the row shows.
        val (view, owner, groups) = ownedView()
        for (id in 200..202) groups[id] = android.graphics.RenderNode("group $id")
        val rowBody = intArrayOf(29, 10, 16)
        val row5 = intArrayOf(15, 5, 0, 100f.toRawBits(), 100f.toRawBits(), rowBody.size) + rowBody + intArrayOf(17, 5, 0, 2000f.toRawBits())
        var ops = intArrayOf(20, 200, 21, 20, 201) + row5 + intArrayOf(21, 20, 202, 21)
        for (k in 0 until 3) {
            val t = scrollTrackWords(0, 200 + k, 0f, 400f, 0f, 0f, 1f)
            ops += scrollLayerOp(7 + k) + intArrayOf(31, 7 + k, t.size) + t
        }
        val dash = scrollTrackWords(6, 201, 0f, 1000f, 0f, 0f, 100f)
        ops += dashLayerOp(10) + intArrayOf(31, 10, dash.size) + dash
        owner.queue.add(owned(ops, feed = 202))
        assertTrue(takeOwned(view))
        view.scrollBy(100f)
        step(owner, 2)
        view.scrolling.told(intArrayOf(2f.toBits(), 200, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0))
        val down = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 10f, 10f, 0)
        view.scrolling.touch(down); down.recycle()
        view.scrolling.under(view.scrolling.serial, intArrayOf(
            0, 1, 0, 200, 2 or 4, 0, 0, 0, 800f.toBits(), 800f.toBits(), 0, 0, 200f.toBits(), 200f.toBits()))
        fingerMoves(view, 200, 80f)
        assertEquals(0.1f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.125f, view.layers.node(9).alpha, 1e-4f)
        val group = groups[201]!!
        // Past the interpreter's first runs, which allocate for themselves.
        fun move(y: Float) { group.translationY = y; view.pendingScrolls.setBase(201, 0f, y); view.sampleScrollLayers() }
        for (k in 0 until 2000) move(-(k % 400).toFloat())
        val bean = java.lang.management.ManagementFactory.getThreadMXBean() as com.sun.management.ThreadMXBean
        bean.isThreadAllocatedMemoryEnabled = true
        // A path that allocates does so in every pass. A JIT transition can allocate once (a frame leaving compiled code
        // allocates the objects that code kept in registers), so one clean pass of five proves it.
        var allocated = -1L
        for (pass in 0 until 5) {
            val before = bean.currentThreadAllocatedBytes
            for (k in 0 until 100) move(-2f * k)
            allocated = bean.currentThreadAllocatedBytes - before
            if (allocated == 0L) break
        }
        assertEquals(0L, allocated)
        assertEquals(0.2475f, view.layers.node(8).alpha, 1e-4f)
        val layer10 = (Layers::class.java.getDeclaredField("layers").apply { isAccessible = true }.get(view.layers) as Map<*, *>)[10]!!
        assertEquals("out of view, its dash is not recorded again", 0f, layer10.javaClass.getDeclaredField("phase")
            .apply { isAccessible = true }.getFloat(layer10), 1e-4f)
    }

    /** A statement of scroller [id] at [points], painted at [drawn] device pixels (2x), its range 0 to 400 points. */
    private fun statement(points: Float, drawn: Float, id: Int = 1, rev: Int = 0) =
        intArrayOf(2f.toBits(), id, 2 or 4, rev, 0, points.toBits(), 0, drawn.toBits(), 400f.toBits(), 400f.toBits(), 0, 0)

    /** A two-axis statement of scroller [id] at ([x], [y]) points, painted at ([drawnX], [drawnY]) px (2x), range 0..400. */
    private fun statement2D(x: Float, y: Float, drawnX: Float, drawnY: Float, id: Int = 1) =
        intArrayOf(2f.toBits(), id, 1 or 2 or 4, 0, x.toBits(), y.toBits(), drawnX.toBits(), drawnY.toBits(), 400f.toBits(), 400f.toBits(), 0, 0)

    /** A publication without drawing: the reader's moves up to [seq] taken, and what exact2 says of its scrollers. */
    private fun told(seq: Int, scrollers: IntArray?, feed: Int = 1, driven: IntArray? = null) =
        Owner.Pub(1L, null, false, seq, feed, 2f, scrollers, null, null, null, driven = driven)

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aPaintThatCarriesNoTrackAgainDrawsTheScrollerWhereTheReaderHasIt() {
        // Moved to 100 points, then painted there with a new layer, and with no track again for the kept one (exact2
        // sends a layer's tracks again only when they change), then painted once more: both stay, and move on together.
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()), move = true))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(8, 1, 0f, 200f, 100f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(20, 1, 21)))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.5f, view.layers.node(8).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-100f).toRawBits()), move = true))
        assertTrue(takeOwned(view))
        assertEquals(0.75f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.75f, view.layers.node(8).alpha, 1e-4f)

        // A paint that takes a driver's scroll draws the feed where exact2 says the scroll put it.
        val (view2, owner2) = ownedView()
        owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view2))
        view2.scrollBy(200f)
        owner2.queue.add(owned(intArrayOf(20, 1, 21), seq = 1, driven = feedAt(100f, 200f)))
        assertTrue(takeOwned(view2))
        assertEquals(0.5f, view2.layers.node(7).alpha, 1e-4f)
        owner2.queue.add(owned(intArrayOf(22, 1, 1, 0, (-100f).toRawBits()), move = true, seq = 1, driven = feedAt(150f, 200f)))
        assertTrue(takeOwned(view2))
        assertEquals(0.75f, view2.layers.node(7).alpha, 1e-4f)

        // Mid-fling, a paint draws the scroller where the fling has it, 100 points, with no track again. A driver's
        // scroll goes on from there, and the move that takes it, whose statement no longer has the scroller, keeps it.
        val (view3, owner3, groups3) = ownedView()
        owner3.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view3))
        fingerMoves(view3, 1, 200f, Scrolling.FLINGING)
        owner3.queue.add(owned(intArrayOf(20, 1, 21), seq = 1, scrollers = statement(100f, 200f)))
        assertTrue(takeOwned(view3))
        assertEquals(0.5f, view3.layers.node(7).alpha, 1e-4f)
        view3.scrollBy(20f)
        assertEquals(-20f, groups3[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, view3.layers.node(7).alpha, 1e-4f)
        owner3.queue.add(owned(intArrayOf(22, 1, 1, 0, (-20f).toRawBits()), move = true, seq = 2, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(110f, 200f)))
        assertTrue(takeOwned(view3))
        assertEquals(0.55f, view3.layers.node(7).alpha, 1e-4f)
        assertFalse(view3.layers.playing())
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDriversScrollGoesOnFromAFingersCountingEachOnce() {
        // A finger moves the feed 200 px at 2x, and a statement with no drawing takes the move: 100 points. A driver's
        // 20 px goes on from there.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 200f)
        owner.queue.add(told(1, statement(100f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-200f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(20f)
        assertEquals(-220f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, view.layers.node(7).alpha, 1e-4f)

        // A finger's 200 px, a driver's 20, a finger's 40 more and a driver's 10, none in a stream yet: each finger's
        // move is the driver's to count once.
        val (view2, owner2, groups2) = ownedView()
        owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 400f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view2))
        fingerMoves(view2, 1, 200f)
        view2.scrollBy(20f)
        fingerMoves(view2, 1, 40f)
        assertEquals(-260f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(130f / 400f, view2.layers.node(7).alpha, 1e-4f)
        view2.scrollBy(10f)
        assertEquals(-270f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(135f / 400f, view2.layers.node(7).alpha, 1e-4f)

        // A finger moves scroller 2, not the feed: exact2 makes it the feed, and a driver's scroll goes on from it.
        val (view3, owner3, groups3) = ownedView()
        groups3[2] = android.graphics.RenderNode("group 2")
        owner3.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21) + scrollLayer(7, 2, 0f, 200f, 0f), scrollers = statement(0f, 0f, id = 2)))
        assertTrue(takeOwned(view3))
        fingerMoves(view3, 2, 100f)
        view3.scrollBy(100f)
        assertEquals(0f, groups3[1]!!.translationY, 1e-3f)
        assertEquals(-200f, groups3[2]!!.translationY, 1e-3f)
        assertEquals(0.5f, view3.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDriversScrollCountsWhatTheFeedsRangeTakesOfIt() {
        // At 0, a driver's quarter pixel up: the range keeps the feed at 0, where a zero-length range at 0 shows its end.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(-0.25f)
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(told(1, intArrayOf(2f.toBits()), driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)

        // A step at 100, painted at 99.875 (199.75 px at 2x, drawn at 200). A driver's quarter pixel crosses it; the move
        // that takes the scroll translates no pixel, brings a track at 100, and comes with a statement that no longer
        // has the feed.
        val (view2, owner2) = ownedView()
        owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 99.875f) + scrollLayerOp(8),
            scrollers = statement(99.875f, 200f)))
        assertTrue(takeOwned(view2))
        assertEquals(0f, view2.layers.node(7).alpha, 1e-4f)
        view2.scrollBy(0.25f)
        assertEquals(1f, view2.layers.node(7).alpha, 1e-4f)
        val t8 = scrollTrackWords(0, 1, 100f, 100f, 100f, 0f, 1f)
        owner2.queue.add(owned(intArrayOf(22, 1, 1, 0, 0, 31, 8, t8.size) + t8, move = true, seq = 1, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(100f, 200f)))
        assertTrue(takeOwned(view2))
        assertEquals(1f, view2.layers.node(7).alpha, 1e-4f)
        assertEquals(1f, view2.layers.node(8).alpha, 1e-4f)

        // Before any stream names the feed, a driver's scroll finds it, and the stream that takes the scroll names it.
        val (view3, owner3) = ownedView()
        owner3.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 99.875f), feed = 0))
        assertTrue(takeOwned(view3))
        view3.scrollBy(0.25f)
        owner3.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 1, driven = feedAt(100f, 200f)))
        assertTrue(takeOwned(view3))
        assertEquals(1f, view3.layers.node(7).alpha, 1e-4f)
    }

    /** Native for exact2 on the view's thread (owner=0): its [frames] in turn, with no statement; a driver's scroll moves
     * scroller 1, which is where [driven] says. */
    @Implements(Native::class, isInAndroidSdk = false)
    class Inline {
        companion object {
            val frames = ArrayDeque<IntArray>()
            var driven: IntArray? = null
            @JvmStatic @Implementation fun driven(): IntArray? = driven
            var painted: IntArray? = null
            @JvmStatic @Implementation fun painted(): IntArray? = painted
            /** The scale [frames] were recorded at. */
            var streamScale = 2f
            @JvmStatic @Implementation fun streamScale(): Float = streamScale
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun frame(vsync: Boolean): IntArray? = frames.removeFirstOrNull()
            @JvmStatic @Implementation fun presentToken(): Long = 0L
            @JvmStatic @Implementation fun fields(): IntArray? = null
            @JvmStatic @Implementation fun bars(): IntArray? = null
            @JvmStatic @Implementation fun chrome(): IntArray? = null
            var scrollers: IntArray? = null
            @JvmStatic @Implementation fun scrollers(): IntArray? = scrollers
            @JvmStatic @Implementation fun requests(): IntArray? = null
            @JvmStatic @Implementation fun scroll(dy: Float) {}
            @JvmStatic @Implementation fun feed(): Int = 1
            @JvmStatic @Implementation fun timerHeld(): Int = 0
            @JvmStatic @Implementation fun animating(): Boolean = false
            @JvmStatic @Implementation fun nextDue(): Double = -1.0
            @JvmStatic @Implementation fun owed(): Boolean = false
        }
    }

    @Test
    @Config(shadows = [Inline::class, ScrollOwner::class])
    fun onExactsOwnThreadTheLayersAreWhereExact2SaysADriversScrollStopped() {
        // A step at 100, painted at 99.875: a driver's quarter pixel crosses it, though the move it makes translates
        // the feed no pixel at 2x.
        val (view, _, groups) = ownedView()
        view.owner = null
        val take = ExactView::class.java.getDeclaredMethod("take", Boolean::class.javaPrimitiveType).apply { isAccessible = true }
        Inline.frames.addLast(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 99.875f))
        Inline.frames.addLast(intArrayOf(22, 1, 1, 0, 0))
        try {
            take.invoke(view, false)
            assertEquals(0f, view.layers.node(7).alpha, 1e-4f)
            Inline.driven = feedAt(100f, 200f)
            view.scrollBy(0.25f)
            assertTrue(Inline.frames.isEmpty())
            assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
            // A quarter pixel back up past its top, at 0 with no statement of its travel: exact2 stops it there, and
            // draws nothing.
            Inline.frames.addLast(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0f))
            Inline.driven = feedAt(0f, 0f)
            take.invoke(view, false)
            assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
            view.scrollBy(-0.25f)
            assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
            // A statement without drawing puts the told feed's rows where exact2 moved it, 100 points; a driver's scroll
            // past its end then takes it from the reader, and exact2 says it stopped there.
            Inline.frames.addLast(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f))
            Inline.driven = null
            take.invoke(view, false)
            Inline.scrollers = statement(100f, 0f)
            take.invoke(view, false)
            assertEquals(-200f, groups[1]!!.translationY, 1e-3f)
            assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
            Inline.scrollers = intArrayOf(2f.toBits())
            Inline.driven = feedAt(100f, 0f, max = 100f)
            view.scrollBy(40f)
            assertEquals(-200f, groups[1]!!.translationY, 1e-3f)
            assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        } finally {
            Inline.frames.clear()
            Inline.driven = null
            Inline.scrollers = null
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun coalescedShiftAndStatementsBeforePaintKeepTheScrollerOffset() {
        // Coalesced SHIFT + PAINT without op 31 on an untracked scroller at 2x: the paint rebases from the shifted offset.
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()), move = true))
        owner.queue.add(owned(intArrayOf(20, 1, 21)))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-100f).toRawBits()), move = true))
        assertTrue(takeOwned(view))
        assertEquals(0.75f, view.layers.node(7).alpha, 1e-4f)

        // Coalesced PAINT with a statement before reader_forgets (and rev bump while a driver scroll is pending).
        val (view2, owner2) = ownedView()
        owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view2))
        view2.scrollBy(20f)
        owner2.queue.add(owned(intArrayOf(20, 1, 21), seq = 0, scrollers = statement(100f, 200f, rev = 1)))
        owner2.queue.add(owned(intArrayOf(22, 1, 1, 0, (-20f).toRawBits()), move = true, seq = 1, scrollers = intArrayOf(2f.toBits())))
        assertTrue(takeOwned(view2))
        assertEquals(0.55f, view2.layers.node(7).alpha, 1e-4f)

        val (view3, owner3) = ownedView()
        owner3.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view3))
        view3.scrollBy(20f)
        owner3.queue.add(owned(intArrayOf(20, 1, 21), seq = 0, scrollers = statement(100f, 200f, rev = 1)))
        assertTrue(takeOwned(view3))
        assertEquals(0.55f, view3.layers.node(7).alpha, 1e-4f)

        // App rev bump after a fling-to-driver handoff drops the rejected finger move and keeps the driver delta.
        val (viewRev, ownerRev, groupsRev) = ownedView()
        ownerRev.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(viewRev))
        fingerMoves(viewRev, 1, 200f, Scrolling.FLINGING)
        viewRev.scrollBy(20f)
        ownerRev.queue.add(owned(intArrayOf(20, 1, 21), seq = 0, scrollers = statement(50f, 100f, rev = 1)))
        assertTrue(takeOwned(viewRev))
        assertEquals(-20f, groupsRev[1]!!.translationY, 1e-3f)
        assertEquals(0.3f, viewRev.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun makeLaterSamplesDeferredScrollBoundRowsWithoutPostingSampler() {
        val (view, owner) = ownedView(async = true)
        val samplerPosted = ExactView::class.java.getDeclaredField("samplerPosted").apply { isAccessible = true }
        val laterFrame = ExactView::class.java.getDeclaredField("laterFrame").apply { isAccessible = true }
            .get(view) as android.view.Choreographer.FrameCallback
        @Suppress("UNCHECKED_CAST")
        val laterRows = ExactView::class.java.getDeclaredField("laterRows").apply { isAccessible = true }
            .get(view) as HashMap<Int, Structure.Later>
        val rowBody = intArrayOf(29, 9, 16)
        val rowOp = intArrayOf(15, 42, 0, 100f.toRawBits(), 50f.toRawBits(), rowBody.size) + rowBody
        val t9 = scrollTrackWords(0, 1, 0f, 200f, 0f, 0f, 1f)
        val paint = intArrayOf(20, 1) + rowOp + scrollLayerOp(9) + intArrayOf(31, 9, t9.size) + t9 +
            intArrayOf(17, 42, 0, 2000f.toRawBits(), 21)
        owner.queue.add(owned(paint))
        assertTrue(takeOwned(view))
        val wait = laterRows[42]!!
        assertFalse(wait.made)
        laterFrame.doFrame(0L) // streamFrame pass
        laterFrame.doFrame(0L) // makeLater pass
        assertTrue(wait.made)
        assertEquals(0f, view.layers.node(9).alpha, 1e-4f)
        assertFalse(view.layers.playing())
        assertFalse(samplerPosted.getBoolean(view))

        // Deferred row materialized after scroller shifted to 50 pts samples at 50 pts without posting sampler.
        val (view2, owner2) = ownedView(async = true)
        val laterFrame2 = ExactView::class.java.getDeclaredField("laterFrame").apply { isAccessible = true }
            .get(view2) as android.view.Choreographer.FrameCallback
        owner2.queue.add(owned(paint))
        assertTrue(takeOwned(view2))
        owner2.queue.add(owned(intArrayOf(22, 1, 1, 0, (-100f).toRawBits()), move = true))
        assertTrue(takeOwned(view2))
        laterFrame2.doFrame(0L)
        laterFrame2.doFrame(0L)
        assertEquals(0.25f, view2.layers.node(9).alpha, 1e-4f)
        assertFalse(view2.layers.playing())
        assertFalse(samplerPosted.getBoolean(view2))
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun driverScrollsFollowFeedSwitchesPartialAcksAndBatchedBounds() {
        // 1. Page navigation: old feed 1 retired, new page mounts scroller 2 while p0 still names feed 1.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21), feed = 1))
        assertTrue(takeOwned(view))
        groups[2] = android.graphics.RenderNode("group 2")
        owner.queue.add(owned(intArrayOf(20, 2, 21) + scrollLayer(7, 2, 0f, 200f, 0f), feed = 1))
        assertTrue(takeOwned(view))
        view.scrollBy(200f)
        owner.queue.add(owned(intArrayOf(20, 2, 21), seq = 1, feed = 2, driven = feedAt(100f, 200f, id = 2)))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)

        // Batched Native.scrolled(2, 100) ahead of Native.scroll(20) in one Owner.step credits both to scroller 2.
        val (viewMix, ownerMix, groupsMix) = ownedView()
        groupsMix[2] = android.graphics.RenderNode("group 2")
        ownerMix.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21) + scrollLayer(7, 2, 0f, 200f, 0f), feed = 1, scrollers = statement(0f, 0f, id = 2)))
        assertTrue(takeOwned(viewMix))
        viewMix.scrollBy(20f)
        fingerMoves(viewMix, 2, 100f)
        ownerMix.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21), seq = 2, feed = 2, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(60f, 120f, id = 2)))
        assertTrue(takeOwned(viewMix))
        assertEquals(0.3f, viewMix.layers.node(7).alpha, 1e-4f)

        val (viewStep, ownerStep, groupsStep) = ownedView()
        ownerStep.queue.add(owned(intArrayOf(20, 1, 21), feed = 1))
        assertTrue(takeOwned(viewStep))
        groupsStep[2] = android.graphics.RenderNode("group 2")
        ownerStep.queue.add(owned(intArrayOf(20, 2, 21) + scrollLayer(8, 2, 100f, 100f, 99.875f), feed = 1))
        assertTrue(takeOwned(viewStep))
        viewStep.scrollBy(0.25f)
        ownerStep.queue.add(owned(intArrayOf(22, 1, 2, 0, 0), move = true, seq = 1, feed = 2, driven = feedAt(100f, 200f, id = 2)))
        assertTrue(takeOwned(viewStep))
        assertEquals(1f, viewStep.layers.node(8).alpha, 1e-4f)

        // 2. A driver's scroll of feed A in one step; a drag of B and a driver's scroll in the next: that one moves B.
        val (viewAB, ownerAB, groupsAB) = ownedView()
        groupsAB[2] = android.graphics.RenderNode("group 2")
        ownerAB.queue.add(owned(
            intArrayOf(20, 1, 21, 20, 2, 21) + scrollLayer(7, 1, 0f, 200f, 0f) + scrollLayer(8, 2, 0f, 200f, 0f),
            feed = 1,
            scrollers = intArrayOf(
                2f.toBits(),
                1, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0,
                2, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0,
            ),
        ))
        assertTrue(takeOwned(viewAB))
        viewAB.scrollBy(20f)
        step(ownerAB, 2)
        fingerMoves(viewAB, 2, 100f)
        viewAB.scrollBy(20f)
        assertEquals(-20f, groupsAB[1]!!.translationY, 1e-3f)
        assertEquals(-120f, groupsAB[2]!!.translationY, 1e-3f)
        assertEquals(0.05f, viewAB.layers.node(7).alpha, 1e-4f)
        assertEquals(0.3f, viewAB.layers.node(8).alpha, 1e-4f)
        ownerAB.queue.add(owned(intArrayOf(22, 1, 1, 0, (-20f).toRawBits()), move = true, seq = 1, feed = 1, driven = feedAt(10f, 0f)))
        assertTrue(takeOwned(viewAB))
        assertEquals(-20f, groupsAB[1]!!.translationY, 1e-3f)
        assertEquals(-120f, groupsAB[2]!!.translationY, 1e-3f)
        assertEquals(0.05f, viewAB.layers.node(7).alpha, 1e-4f)
        assertEquals(0.3f, viewAB.layers.node(8).alpha, 1e-4f)
        ownerAB.queue.add(owned(intArrayOf(22, 2, 1, 0, (-20f).toRawBits(), 2, 0, (-120f).toRawBits()), move = true, seq = 3, feed = 2,
            driven = feedAt(60f, 0f, id = 2)))
        assertTrue(takeOwned(viewAB))
        assertEquals(-20f, groupsAB[1]!!.translationY, 1e-3f)
        assertEquals(-120f, groupsAB[2]!!.translationY, 1e-3f)
        assertEquals(0.05f, viewAB.layers.node(7).alpha, 1e-4f)
        assertEquals(0.3f, viewAB.layers.node(8).alpha, 1e-4f)

        // 3. Partial acknowledgement of only the fling after a fling-to-driver handoff keeps group and layer ahead.
        val (viewPart, ownerPart, groupsPart) = ownedView()
        ownerPart.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(viewPart))
        fingerMoves(viewPart, 1, 200f, Scrolling.FLINGING)
        step(ownerPart, 2)
        viewPart.scrollBy(20f)
        assertEquals(-220f, groupsPart[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, viewPart.layers.node(7).alpha, 1e-4f)
        ownerPart.queue.add(told(1, statement(100f, 0f)))
        assertTrue(takeOwned(viewPart))
        assertEquals(-220f, groupsPart[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, viewPart.layers.node(7).alpha, 1e-4f)
        ownerPart.queue.add(owned(intArrayOf(22, 1, 1, 0, (-220f).toRawBits()), move = true, seq = 2, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(110f, 0f)))
        assertTrue(takeOwned(viewPart))
        assertEquals(-220f, groupsPart[1]!!.translationY, 1e-3f)
        assertEquals(0.55f, viewPart.layers.node(7).alpha, 1e-4f)

        // 4. Batched -0.25 px then +0.25 px at lower bound moves Rust by 0; second outward scroll after forget stays at 0.
        val (viewBatch, ownerBatch, groupsBatch) = ownedView()
        ownerBatch.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0.1f, 0.1f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(viewBatch))
        assertEquals(0f, viewBatch.layers.node(7).alpha, 1e-4f)
        viewBatch.scrollBy(-0.25f)
        viewBatch.scrollBy(0.25f)
        assertEquals(0f, groupsBatch[1]!!.translationY, 1e-3f)
        assertEquals(0f, viewBatch.layers.node(7).alpha, 1e-4f)
        ownerBatch.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 2, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(viewBatch))
        assertEquals(0f, viewBatch.layers.node(7).alpha, 1e-4f)

        val (viewOut, ownerOut, groupsOut) = ownedView()
        ownerOut.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(viewOut))
        viewOut.scrollBy(-0.25f)
        ownerOut.queue.add(told(1, intArrayOf(2f.toBits()), driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(viewOut))
        assertEquals(1f, viewOut.layers.node(7).alpha, 1e-4f)
        viewOut.scrollBy(-0.25f)
        assertEquals(0f, groupsOut[1]!!.translationY, 1e-3f)
        assertEquals(1f, viewOut.layers.node(7).alpha, 1e-4f)
        ownerOut.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 2, driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(viewOut))
        assertEquals(1f, viewOut.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun twoAxisHandoffPreservesHorizontalDragAndPlacementAcrossVerticalScrollBy() {
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(
            intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f, axis = 1) + scrollLayer(8, 1, 0f, 200f, 0f, axis = 0),
            scrollers = statement2D(0f, 0f, 0f, 0f),
        ))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 200f, sideways = true)
        assertEquals(-200f, groups[1]!!.translationX, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(20f)
        assertEquals(-200f, groups[1]!!.translationX, 1e-3f)
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.05f, view.layers.node(8).alpha, 1e-4f)
        owner.queue.add(told(1, statement2D(100f, 0f, 0f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-200f, groups[1]!!.translationX, 1e-3f)
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.05f, view.layers.node(8).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, (-200f).toRawBits(), (-20f).toRawBits()), move = true, seq = 2, scrollers = intArrayOf(2f.toBits())))
        assertTrue(takeOwned(view))
        assertEquals(-200f, groups[1]!!.translationX, 1e-3f)
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(0.05f, view.layers.node(8).alpha, 1e-4f)

        // Acknowledged horizontal offset also carries through a subsequent vertical scrollBy.
        val (view2, owner2, groups2) = ownedView()
        owner2.queue.add(owned(
            intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f, axis = 1) + scrollLayer(8, 1, 0f, 200f, 0f, axis = 0),
            scrollers = statement2D(0f, 0f, 0f, 0f),
        ))
        assertTrue(takeOwned(view2))
        fingerMoves(view2, 1, 200f, sideways = true)
        owner2.queue.add(told(1, statement2D(100f, 0f, 0f, 0f)))
        assertTrue(takeOwned(view2))
        view2.scrollBy(20f)
        assertEquals(-200f, groups2[1]!!.translationX, 1e-3f)
        assertEquals(-20f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view2.layers.node(7).alpha, 1e-4f)
        assertEquals(0.05f, view2.layers.node(8).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aGroupAndItsLayersGoOnFromOneOffsetCountingEveryPendingMove() {
        // At 2x, a finger's 200 px, a driver's 20 and the finger's 40 more, none in a stream yet: the group and its
        // layers are both at 130 points, the driver's scroll counted once.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 200f)
        view.scrollBy(20f)
        fingerMoves(view, 1, 40f)
        assertEquals(-260f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.65f, view.layers.node(7).alpha, 1e-4f)

        // A driver's 20 px, then a finger's 200 across: the finger places the group on both axes, and its layers
        // follow it there.
        val (view2, owner2, groups2) = ownedView()
        owner2.queue.add(owned(
            intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f, axis = 1) + scrollLayer(8, 1, 0f, 200f, 0f),
            scrollers = statement2D(0f, 0f, 0f, 0f),
        ))
        assertTrue(takeOwned(view2))
        view2.scrollBy(20f)
        fingerMoves(view2, 1, 200f, sideways = true)
        assertEquals(-200f, groups2[1]!!.translationX, 1e-3f)
        assertEquals(-20f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view2.layers.node(7).alpha, 1e-4f)
        assertEquals(0.05f, view2.layers.node(8).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aPublicationTakesTheFingersMovesInOrderThenTheDriversScroll() {
        // At 2x, a finger's 200 px, a driver's 20 and the finger's 100 back, then a paint that takes all three and
        // carries no track: exact2 went to 100 points, back to 50, then on to 60. Before the paint, the group and its
        // layers are where those moves take them in that order.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 200f)
        view.scrollBy(20f)
        fingerMoves(view, 1, -100f)
        assertEquals(-120f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.3f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(20, 1, 21), seq = 3, scrollers = intArrayOf(2f.toBits()), driven = feedAt(60f, 120f)))
        assertTrue(takeOwned(view))
        assertEquals(0.3f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDriversScrollMovesTheFeedExact2Names() {
        // The page's feed, 1, is gone and scroller 2 shows, with a layer over 0 to 400 points. A driver scrolls 200 px,
        // then 100 more; the stream that takes the first names 2 as exact2's feed, so the second moves 2 too: 150 points.
        for (paint in listOf(false, true)) {
            val (view, owner, groups) = ownedView()
            owner.queue.add(owned(intArrayOf(20, 1, 21)))
            assertTrue(takeOwned(view))
            groups[2] = android.graphics.RenderNode("group 2")
            owner.queue.add(owned(intArrayOf(20, 2, 21) + scrollLayer(7, 2, 0f, 400f, 0f)))
            assertTrue(takeOwned(view))
            view.scrollBy(200f)
            view.scrollBy(100f)
            owner.queue.add(
                if (paint) owned(intArrayOf(20, 2, 21), seq = 1, feed = 2, driven = feedAt(100f, 200f, id = 2))
                else owned(intArrayOf(22, 1, 2, 0, (-200f).toRawBits()), move = true, seq = 1, feed = 2,
                    driven = feedAt(100f, 0f, id = 2)),
            )
            assertTrue(takeOwned(view))
            assertEquals("paint: $paint", if (paint) -100f else -300f, groups[2]!!.translationY, 1e-3f)
            assertEquals("paint: $paint", 0.375f, view.layers.node(7).alpha, 1e-4f)
        }

        // With 1 the feed, a finger drags 2 under a revision exact2 has moved on from: exact2 refuses the move, 1 stays
        // its feed, and a driver's scroll moves 1 and puts 2 back, whether sent before the refusal is heard or after.
        fun both(rev2: Int) = intArrayOf(2f.toBits(),
            1, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0,
            2, 2 or 4, rev2, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0)
        for (before in listOf(false, true)) {
            val (view, owner, groups) = ownedView()
            groups[2] = android.graphics.RenderNode("group 2")
            owner.queue.add(owned(
                intArrayOf(20, 1, 21, 20, 2, 21) + scrollLayer(7, 1, 0f, 200f, 0f) + scrollLayer(8, 2, 0f, 200f, 0f),
                scrollers = both(0),
            ))
            assertTrue(takeOwned(view))
            fingerMoves(view, 2, 100f)
            if (before) view.scrollBy(40f)
            owner.queue.add(told(1, both(1)))
            assertTrue(takeOwned(view))
            if (!before) view.scrollBy(40f)
            assertEquals("before: $before", -40f, groups[1]!!.translationY, 1e-3f)
            assertEquals("before: $before", 0f, groups[2]!!.translationY, 1e-3f)
            assertEquals("before: $before", 0.1f, view.layers.node(7).alpha, 1e-4f)
            assertEquals("before: $before", 0f, view.layers.node(8).alpha, 1e-4f)
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun exact2SaysWhereADriversScrollStoppedThoughTheReaderWasNotToldTheTravel() {
        // At 2x, no statement of the feed's travel. At 0.125 points, a zero-length range at 0 shows its end; a driver's
        // half pixel up stops at 0, and the move that takes it translates no pixel.
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0.125f)))
        assertTrue(takeOwned(view))
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(-0.5f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 1, driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)

        // At 0, a driver's 40 px up moves nothing, which a paint or a publication without drawing says.
        for (paint in listOf(false, true)) {
            val (view2, owner2, groups2) = ownedView()
            owner2.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0f)))
            assertTrue(takeOwned(view2))
            view2.scrollBy(-40f)
            owner2.queue.add(if (paint) owned(intArrayOf(20, 1, 21), seq = 1, driven = feedAt(0f, 0f)) else told(1, null, driven = feedAt(0f, 0f)))
            assertTrue(takeOwned(view2))
            assertEquals("paint: $paint", 0f, groups2[1]!!.translationY, 1e-3f)
            assertEquals("paint: $paint", 1f, view2.layers.node(7).alpha, 1e-4f)
        }

        // From 100 points, a quarter pixel on over a step at 100.125, and back over a step at 100: an eighth of a point
        // each way, across the step, which the move that takes it translates no pixel.
        for ((from, px, step, stopped) in listOf(listOf(100f, 0.25f, 100.125f, 1f), listOf(100f, -0.25f, 100f, 0f))) {
            val (view3, owner3) = ownedView()
            owner3.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, step, step, from)))
            assertTrue(takeOwned(view3))
            assertEquals("from $from", 1f - stopped, view3.layers.node(7).alpha, 1e-4f)
            view3.scrollBy(px)
            assertEquals("from $from", stopped, view3.layers.node(7).alpha, 1e-4f)
            owner3.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 1, driven = feedAt(from + px / 2f, 200f)))
            assertTrue(takeOwned(view3))
            assertEquals("from $from", stopped, view3.layers.node(7).alpha, 1e-4f)
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun eachStepOfADriversScrollStopsWhereExact2ClampedIt() {
        // At 2x, the feed at the end of its 400 points, layer 7 over 0 to 400. A driver scrolls 40 px on, which the end
        // stops, then 20 px back in the next step: 390 points, before any publication says so, and whether one said
        // where the first stopped or the paint of the second says where both did. In one step, exact2 takes their sum,
        // 20 px on, which the end stops.
        for ((apart, steps) in listOf(true to 2, false to 2, false to 1)) {
            val (view, owner, groups) = ownedView()
            owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 400f, 400f), scrollers = statement(400f, 800f)))
            assertTrue(takeOwned(view))
            view.scrollBy(40f)
            if (apart) {
                owner.queue.add(told(1, intArrayOf(2f.toBits()), driven = feedAt(400f, 800f)))
                assertTrue(takeOwned(view))
                assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
            }
            step(owner, steps)
            view.scrollBy(-20f)
            val at = if (steps == 2) 390f else 400f
            assertEquals("apart: $apart, steps: $steps", at / 400f, view.layers.node(7).alpha, 1e-4f)
            owner.queue.add(owned(intArrayOf(20, 1, 21), seq = 2, scrollers = intArrayOf(2f.toBits()), driven = feedAt(at, 2f * at)))
            assertTrue(takeOwned(view))
            assertEquals("apart: $apart, steps: $steps", 0f, groups[1]!!.translationY, 1e-3f)
            assertEquals("apart: $apart, steps: $steps", at / 400f, view.layers.node(7).alpha, 1e-4f)
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aPaintSaysHowFarTheFeedADriverMovesGoesNow() {
        // At 2x, the feed at the end of its 400 points, layer 7 over 0 to 800, and a driver's scroll has taken it from
        // the reader. A paint lengthens it to 450 points: a driver's 200 px goes 50 points, to its new end. A paint
        // that does not say how far it goes leaves its travel unknown, and the scroll unclamped: 100 points.
        for (stated in listOf(true, false)) {
            val (view, owner) = ownedView()
            owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 800f, 400f), scrollers = statement(400f, 800f)))
            assertTrue(takeOwned(view))
            view.scrollBy(40f)
            owner.queue.add(told(1, intArrayOf(2f.toBits()), driven = feedAt(400f, 800f)))
            assertTrue(takeOwned(view))
            owner.queue.add(owned(intArrayOf(20, 1, 21), seq = 1, driven = if (stated) feedAt(400f, 800f, max = 450f) else null))
            assertTrue(takeOwned(view))
            assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
            view.scrollBy(200f)
            assertEquals("stated: $stated", if (stated) 450f / 800f else 0.625f, view.layers.node(7).alpha, 1e-4f)
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aFingersMoveExact2RefusedOnceADriverTookTheScrollerMovesNothing() {
        // At 2x, scroller 1 told at 0, layer 7 over 0 to 200. A driver scrolls 20 px, and a finger drags it 100 px
        // before the move that takes the driver's scroll comes: with that scroll exact2 took the scroller from the
        // reader, and it refuses the finger's move. The group and layer stay where the driver's scroll put them.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        view.scrollBy(20f)
        fingerMoves(view, 1, 100f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-20f).toRawBits()), move = true, seq = 1, scrollers = intArrayOf(2f.toBits()),
            driven = feedAt(10f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.05f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(told(2, intArrayOf(2f.toBits()), driven = feedAt(10f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.05f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aPaintSaysWhereItDrewAScrollerItMovedWithoutATrack() {
        // At 2x, layer 7 follows scroller 1 at 0. exact2 then paints it at 90 points, sending no track again: the paint
        // says where it drew the rows. A move 20 px on with a new track at 100 goes on from there.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(20, 1, 21), painted = paintedAt(1 to 90f)))
        assertTrue(takeOwned(view))
        assertEquals(0.45f, view.layers.node(7).alpha, 1e-4f)
        val t = scrollTrackWords(0, 1, 0f, 200f, 100f, 0f, 1f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-20f).toRawBits(), 31, 7, t.size) + t, move = true))
        assertTrue(takeOwned(view))
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-40f).toRawBits()), move = true))
        assertTrue(takeOwned(view))
        assertEquals(0.55f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aStreamsTranslationsAreInTheScaleItWasRecordedAt() {
        // A move of 200 px recorded at 2x is 100 points, though the view went to 3x before taking it.
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()), move = true))
        view.deviceScale = 3f
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aStepsDriverScrollsMoveTheFeedItsFingersMovesLeave() {
        // At 2x, scrollers 1 and 2 told at 0, layers 7 and 8 over 0 to 200, and 1 the feed. In one step a driver
        // scrolls 20 px, a finger drags scroller 2 100 px, and a driver scrolls 20 px back: exact2 takes the finger's
        // move, which makes scroller 2 the feed, then the drivers' sum, nothing, on it. Scroller 1 stays.
        val (view, owner, groups) = ownedView()
        groups[2] = android.graphics.RenderNode("group 2")
        val both = statement(0f, 0f) + statement(0f, 0f, id = 2).copyOfRange(1, 12)
        owner.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21) + scrollLayer(7, 1, 0f, 200f, 0f) + scrollLayer(8, 2, 0f, 200f, 0f),
            scrollers = both))
        assertTrue(takeOwned(view))
        view.scrollBy(20f)
        fingerMoves(view, 2, 100f)
        view.scrollBy(-20f)
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(-100f, groups[2]!!.translationY, 1e-3f)
        assertEquals(0.25f, view.layers.node(8).alpha, 1e-4f)
        owner.queue.add(owned(intArrayOf(22, 1, 2, 0, (-100f).toRawBits()), move = true, seq = 3, feed = 2,
            scrollers = statement(0f, 0f), driven = feedAt(50f, 0f, id = 2)))
        assertTrue(takeOwned(view))
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(-100f, groups[2]!!.translationY, 1e-3f)
        assertEquals(0.25f, view.layers.node(8).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDriversStatementPutsTheFeedsRowsOnThePaintersPixel() {
        // At 2x, scroller 1 told at 0.125 points (drawn at 0), a zero-length range at 0. A finger's quarter pixel up, to
        // 0, makes no publication. Then exact2 stops telling of the scroller: a driver's scroll up stopped there, or it
        // just no longer tells. Its rows are on the painter's pixel for 0, where they were drawn.
        for (driver in listOf(true, false)) {
            val (view, owner, groups) = ownedView()
            owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 0f, 0.125f), scrollers = statement(0.125f, 0f)))
            assertTrue(takeOwned(view))
            fingerMoves(view, 1, -0.25f)
            if (driver) view.scrollBy(-40f)
            owner.queue.add(told(if (driver) 2 else 1, intArrayOf(2f.toBits()), driven = if (driver) feedAt(0f, 0f) else null))
            assertTrue(takeOwned(view))
            assertEquals("driver: $driver", 0f, groups[1]!!.translationY, 1e-3f)
            assertEquals("driver: $driver", 1f, view.layers.node(7).alpha, 1e-4f)
        }

        // A driver's scroll, then before it is taken a finger drags scroller 1 and scroller 2, which becomes the feed.
        // exact2 took the scroller from the reader with the driver's scroll and refuses the drag: its rows go back.
        val (view2, owner2, groups2) = ownedView()
        groups2[2] = android.graphics.RenderNode("group 2")
        val both = statement(0f, 0f) + statement(0f, 0f, id = 2).copyOfRange(1, 12)
        owner2.queue.add(owned(intArrayOf(20, 1, 21, 20, 2, 21), scrollers = both))
        assertTrue(takeOwned(view2))
        view2.scrollBy(-40f)
        step(owner2, 2)
        fingerMoves(view2, 1, 100f)
        assertEquals(-100f, groups2[1]!!.translationY, 1e-3f)
        fingerMoves(view2, 2, 50f)
        owner2.queue.add(told(1, statement(0f, 0f, id = 2), driven = feedAt(0f, 0f)))
        assertTrue(takeOwned(view2))
        assertEquals(0f, groups2[1]!!.translationY, 1e-3f)
        assertEquals(-50f, groups2[2]!!.translationY, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDragGoesOnWithoutAScrollerExact2NoLongerTellsOf() {
        // At 2x, a finger drags scroller 1, told at 0, when a driver scrolls it 20 px: exact2 takes it from the reader
        // and says so. The finger's next 40 px moves it no more.
        val (view, owner, groups) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f), scrollers = statement(0f, 0f)))
        assertTrue(takeOwned(view))
        fingerMoves(view, 1, 0f)
        view.scrollBy(20f)
        owner.queue.add(told(1, intArrayOf(2f.toBits()), driven = feedAt(10f, 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        Scrolling::class.java.getDeclaredMethod("move", Float::class.java).apply { isAccessible = true }.invoke(view.scrolling, 40f)
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.05f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aPaintThatNoLongerTellsOfAScrollerForgetsItsTravel() {
        // At 2x, scroller 1 told at the end of its 400 points, layer 7 over 0 to 800. A paint whose statement no longer
        // has it, and that names no feed a driver moves, leaves its travel unknown: a driver's 200 px goes 100 points.
        val (view, owner) = ownedView()
        owner.queue.add(owned(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 800f, 400f), scrollers = statement(400f, 800f)))
        assertTrue(takeOwned(view))
        owner.queue.add(owned(intArrayOf(20, 1, 21), scrollers = intArrayOf(2f.toBits())))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        view.scrollBy(200f)
        assertEquals(0.625f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollOwner::class])
    fun aDeferredRowMaterializedAfterASubPixelDrivenScrollStartsAtTheDrivenOffset() {
        // At 2x with async deferred rows: Paint 1 draws scroller 1 at 99.875 pts (pixel 200) and defers row 42 holding
        // layer 9 with a zero-length step at [100, 100]. A driver advances 0.25 px to 100.0 pts (still pixel 200)
        // before row 42 materializes; makeLater must seed layer 9 from the retained driven offset (100.0), not 99.875.
        val activity = Robolectric.buildActivity(Activity::class.java).get()
        activity.intent.putExtra("async", "1")
        val view = ExactView(activity, false) {}
        view.deviceScale = 2f
        val owner = Owner(false, false, 0) { null }
        view.owner = owner; view.started = true; view.ticker = View(activity)
        view.layout(0, 0, 200, 600)
        val rowBody = intArrayOf(29, 9, 16)
        val rowHeader = intArrayOf(15, 42, 0, 100f.toRawBits(), 50f.toRawBits(), rowBody.size)
        val t9 = scrollTrackWords(0, 1, 100f, 100f, 99.875f, 0f, 1f)
        val paint = intArrayOf(20, 1, 21) + rowHeader + rowBody + scrollLayerOp(9) + intArrayOf(31, 9, t9.size) + t9 +
            intArrayOf(17, 42, 0, 2000f.toRawBits())
        owner.queue.add(owned(paint, painted = paintedAt(1 to 99.875f)))
        assertTrue(takeOwned(view))
        assertFalse(view.layers.hasScrollTracks())
        view.scrollBy(0.25f)
        owner.queue.add(owned(intArrayOf(22, 1, 1, 0, 0), move = true, seq = 1, driven = feedAt(100f, 200f)))
        assertTrue(takeOwned(view))
        ExactView::class.java.getDeclaredMethod("makeLater", Long::class.java).apply { isAccessible = true }
            .invoke(view, 60_000_000_000L)
        assertEquals(1f, view.layers.node(9).alpha, 1e-4f)
    }
}
