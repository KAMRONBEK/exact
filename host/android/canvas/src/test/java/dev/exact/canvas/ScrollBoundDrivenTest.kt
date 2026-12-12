package dev.exact.canvas

import android.app.Activity
import android.view.View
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

/**
 * Regression tests for scroll-bound layer synchronization: claimed driven scrollers, exact logical offsets on SHIFT,
 * deferred rows materialized after driven or shifted scrolls, per-step driver replay, and O(1) ownership checks in
 * [PendingScrolls.place].
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ScrollBoundDrivenTest {
    private fun scrollLayerOp(layerId: Int): IntArray {
        val drawing = intArrayOf(2, 0xff0000ff.toInt(), 0, 0, 100f.toRawBits(), 100f.toRawBits()) + IntArray(8)
        val header = intArrayOf(
            1f.toRawBits(), 0, 0, 0, 1f.toRawBits(), 0, 0, 0,
            0, 0, 1f.toRawBits(), 0, 1f.toRawBits(), 0, 0, 1f.toRawBits(), -1,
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

    private fun scrollLayer(layerId: Int, scroller: Int, rangeA: Float, rangeB: Float, initialOffset: Float): IntArray {
        val t = scrollTrackWords(0, scroller, rangeA, rangeB, initialOffset, 0f, 1f)
        return scrollLayerOp(layerId) + intArrayOf(31, layerId, t.size) + t
    }

    private fun ownedView(
        scale: Float = 2f,
        async: Boolean = false,
    ): Triple<ExactView, Owner, HashMap<Int, android.graphics.RenderNode>> {
        val activity = Robolectric.buildActivity(Activity::class.java).get()
        activity.intent.putExtra("async", if (async) "1" else "0")
        val view = ExactView(activity, false) {}
        view.deviceScale = scale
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

    private fun paintedAt(vararg down: Pair<Int, Float>) =
        down.flatMap { (id, y) -> listOf(id, 0f.toRawBits(), y.toRawBits()) }.toIntArray()

    private fun drivenWords(
        at: Float, drawn: Float, id: Int = 1, min: Float = 0f, max: Float = 400f, claimY: Float = 0f,
    ) = intArrayOf(id, at.toBits(), drawn.toBits(), min.toBits(), max.toBits(), claimY.toBits())

    private fun step(owner: Owner, step: Int) {
        org.robolectric.shadow.api.Shadow.extract<ScrollBoundLayersTest.ScrollOwner>(owner).step = step
    }

    private fun deferredRowPaint(rowId: Int, layerId: Int, rangeA: Float, rangeB: Float, initialOffset: Float): IntArray {
        val rowBody = intArrayOf(29, layerId, 16)
        val rowHeader = intArrayOf(15, rowId, 0, 100f.toRawBits(), 50f.toRawBits(), rowBody.size)
        val t = scrollTrackWords(0, 1, rangeA, rangeB, initialOffset, 0f, 1f)
        return intArrayOf(20, 1, 21) + rowHeader + rowBody + scrollLayerOp(layerId) + intArrayOf(31, layerId, t.size) + t +
            intArrayOf(17, rowId, 0, 2000f.toRawBits())
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun claimedDrivenScrollerPlacesRowsByClaimAndSamplesLogically() {
        val (view, owner, groups) = ownedView(scale = 1f)
        // 20-pt top reach and 50-pt top inset put painted origin at -30 px for logical scrollTop = 0 at 1x.
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 100f, 0f)),
            false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 0f, drawn = -30f, claimY = -30f),
            painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)

        // Scrolling 5 pts forward from that same paint translates rows -5 px and samples the track at logical 5 pts.
        owner.queue.add(Owner.Pub(2L, null, false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 5f, drawn = -30f, claimY = -30f)))
        assertTrue(takeOwned(view))
        assertEquals(-5f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.05f, view.layers.node(7).alpha, 1e-4f)

        // Unacknowledged pending driver scroll on top of the claimed feed translates and samples smoothly.
        view.scrollBy(15f)
        assertEquals(-20f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.2f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun programmaticShiftOutsideFeedCarriesSubPixelLogicalOffset() {
        val (view, owner) = ownedView(scale = 2f)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100.125f, 100.125f, 0f)),
            false, 0, 0, 2f, null, null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)

        // Programmatic scroll to 100.125 pts at 2x produces a -200 px SHIFT without scroller statement or new op 31.
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(22, 1, 1, 0, (-200f).toRawBits())),
            true, 0, 0, 2f, null, null, null, null, painted = paintedAt(1 to 100.125f)))
        assertTrue(takeOwned(view))
        assertEquals(1f, view.layers.node(7).alpha, 1e-4f)

        // A second sub-pixel programmatic scroll back to 100.0 pts stays on pixel -200 and flips the step back to 0.
        owner.queue.add(Owner.Pub(3L, IntBuffer.wrap(intArrayOf(22, 1, 1, 0, (-200f).toRawBits())),
            true, 0, 0, 2f, null, null, null, null, painted = paintedAt(1 to 100f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun deferredRowMaterializedViaMakeLaterAndMakeSoonKeepsDrivenAndShiftedSubPixelOffset() {
        // Case 1: paint at 0, driver advances to 100.125 (base -200 at 2x), then makeSoon() materializes the row.
        val (view, owner) = ownedView(scale = 2f, async = true)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(deferredRowPaint(42, 9, 100.125f, 100.125f, 0f)),
            false, 0, 1, 2f, null, null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertFalse(view.layers.hasScrollTracks())

        view.scrollBy(200.25f)
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(22, 1, 1, 0, (-200f).toRawBits())),
            true, 1, 1, 2f, null, null, null, null,
            driven = drivenWords(at = 100.125f, drawn = 0f), painted = paintedAt(1 to 100.125f)))
        assertTrue(takeOwned(view))
        ExactView::class.java.getDeclaredMethod("makeSoon").apply { isAccessible = true }.invoke(view)
        assertEquals(1f, view.layers.node(9).alpha, 1e-4f)

        // Case 2: programmatic SHIFT outside the feed (no driven statement), then makeLater() materializes the row.
        val (view2, owner2) = ownedView(scale = 2f, async = true)
        owner2.queue.add(Owner.Pub(1L, IntBuffer.wrap(deferredRowPaint(42, 9, 100.125f, 100.125f, 0f)),
            false, 0, 0, 2f, null, null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view2))
        owner2.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(22, 1, 1, 0, (-200f).toRawBits())),
            true, 0, 0, 2f, null, null, null, null, painted = paintedAt(1 to 100.125f)))
        assertTrue(takeOwned(view2))
        ExactView::class.java.getDeclaredMethod("makeLater", Long::class.java).apply { isAccessible = true }
            .invoke(view2, 60_000_000_000L)
        assertEquals(1f, view2.layers.node(9).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun unclampedSeparateDriverStepsUsePerStepLogicalResultAndKeepPixelPlacement() {
        // At 3x from 10 pts, three separate 1-px steps leave Rust at ((10 + 1/3) + 1/3) + 1/3 = 10.999999 < 11,
        // while the group moves by the full -3 px.
        val (view, owner, groups) = ownedView(scale = 3f)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 11f, 11f, 10f)),
            false, 0, 1, 3f, null, null, null, null,
            driven = drivenWords(at = 10f, drawn = 30f), painted = paintedAt(1 to 10f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)

        for (k in 1..3) {
            step(owner, k)
            view.scrollBy(1f)
        }
        assertEquals(-3f, groups[1]!!.translationY, 1e-4f)
        assertEquals(0f, view.layers.node(7).alpha, 1e-4f)

        // Three 1-px scrolls in one owner step sum to 3f before dividing by 3f -> 11.0, crossing the step to 1.
        val (view2, owner2, groups2) = ownedView(scale = 3f)
        owner2.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 11f, 11f, 10f)),
            false, 0, 1, 3f, null, null, null, null,
            driven = drivenWords(at = 10f, drawn = 30f), painted = paintedAt(1 to 10f)))
        assertTrue(takeOwned(view2))
        step(owner2, 1)
        repeat(3) { view2.scrollBy(1f) }
        assertEquals(-3f, groups2[1]!!.translationY, 1e-4f)
        assertEquals(1f, view2.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun placeDeduplicatesGroupsAndSkipsWalkForReaderOwnedGroup() {
        val (view, owner, groups) = ownedView(scale = 2f)
        groups[2] = android.graphics.RenderNode("group 2")
        val stmt = intArrayOf(2f.toBits(), 1, 2 or 4, 0, 0, 0, 0, 0, 400f.toBits(), 400f.toBits(), 0, 0)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)),
            false, 0, 1, 2f, stmt, null, null, null))
        assertTrue(takeOwned(view))
        val scrollersField = Scrolling::class.java.getDeclaredField("scrollers").apply { isAccessible = true }
        val s1 = (scrollersField.get(view.scrolling) as Map<*, *>)[1] as Scrolling.Scroller
        s1.own = true

        // Queue 200 unpublished finger moves on reader-owned group 1.
        for (k in 1..200) view.pendingScrolls.finger(k, k, 1, 0f, 1f, 2f)
        val walked = PendingScrolls::class.java.getDeclaredField("walked").apply { isAccessible = true }
            .get(view.pendingScrolls) as FloatArray
        val seenCount = PendingScrolls::class.java.getDeclaredField("seenCount").apply { isAccessible = true }
        val placingCount = PendingScrolls::class.java.getDeclaredField("placingCount").apply { isAccessible = true }
        walked[0] = -999f; walked[1] = -999f

        view.pendingScrolls.place(2f, view.scrolling, groups, PaintedOrigins(), FloatArray(2), FloatArray(2))

        // Group 1 was visited once, skipped via O(1) places(1) without ever invoking walk() / scrolling.shift(1).
        assertEquals(1, seenCount.getInt(view.pendingScrolls))
        assertEquals(0, placingCount.getInt(view.pendingScrolls))
        assertEquals(-999f, walked[0], 0f)
        assertEquals(-999f, walked[1], 0f)

        // Queue 200 unpublished moves on non-reader-owned group 2: deduplicated to one placement entry.
        for (k in 201..400) view.pendingScrolls.finger(k, k, 2, 0f, 1f, 2f)
        view.pendingScrolls.place(2f, view.scrolling, groups, PaintedOrigins(), FloatArray(2), FloatArray(2))
        assertEquals(2, seenCount.getInt(view.pendingScrolls))
        assertEquals(1, placingCount.getInt(view.pendingScrolls))
        assertEquals(-200f, groups[2]!!.translationY, 1e-3f)
    }

    /** Shadow of [Native] for synchronous `owner=0` drag callbacks that can drop scrollers mid-`move()`. */
    @Implements(Native::class, isInAndroidSdk = false)
    class SyncDropHost {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
            var dropOnDragStart: Boolean = false
            var dropOnScrolled: Boolean = false
            var nextScrollers: IntArray? = null
            val scrolledIds = ArrayList<Int>()
            val dragStarts = ArrayList<Int>()
            fun reset() {
                dropOnDragStart = false
                dropOnScrolled = false
                nextScrollers = null
                scrolledIds.clear()
                dragStarts.clear()
            }
            @JvmStatic @Implementation fun scrollDrag(
                id: Int, ended: Boolean, vx: Float, vy: Float, rest: Boolean, restX: Float, restY: Float, flings: Boolean,
            ) {
                if (!ended) {
                    dragStarts.add(id)
                    if (dropOnDragStart) nextScrollers = intArrayOf(1f.toBits())
                }
            }
            @JvmStatic @Implementation fun scrolled(id: Int, dx: Float, dy: Float, rev: Int) {
                scrolledIds.add(id)
                if (dropOnScrolled) nextScrollers = intArrayOf(1f.toBits())
            }
            @JvmStatic @Implementation fun scrollers(): IntArray? = nextScrollers.also { nextScrollers = null }
            @JvmStatic @Implementation fun streamScale(): Float = 1f
            @JvmStatic @Implementation fun frame(vsync: Boolean): IntArray? = null
            @JvmStatic @Implementation fun fields(): IntArray? = null
            @JvmStatic @Implementation fun bars(): IntArray? = null
            @JvmStatic @Implementation fun chrome(): IntArray? = null
            @JvmStatic @Implementation fun driven(): IntArray? = null
            @JvmStatic @Implementation fun requests(): IntArray? = null
            @JvmStatic @Implementation fun timerHeld(): Int = 0
            @JvmStatic @Implementation fun animating(vsyncOnly: Boolean): Boolean = false
            @JvmStatic @Implementation fun nextDue(): Double = -1.0
            @JvmStatic @Implementation fun owed(): Boolean = false
        }
    }

    @Test
    @Config(shadows = [SyncDropHost::class])
    fun nestedDragSyncDropInOwnerZeroDoesNotCrashOrMoveDroppedScrollers() {
        fun setupNested(): Triple<ExactView, Scrolling.Scroller, Scrolling.Scroller> {
            SyncDropHost.reset()
            val activity = Robolectric.buildActivity(Activity::class.java).get()
            val view = ExactView(activity, false) {}
            view.owner = null
            view.deviceScale = 1f
            view.started = true
            view.ticker = View(activity)
            ExactView::class.java.getDeclaredField("running").apply { isAccessible = true }.setBoolean(view, true)
            // Inner scroller (1) is at its end (100/100); outer scroller (2) can scroll down (0/500).
            val stmt = intArrayOf(
                1f.toBits(),
                1, 2 or 4, 0, 0, 100f.toBits(), 0, 100f.toBits(), 0, 100f.toBits(), 0, 0,
                2, 2 or 4, 0, 0, 0, 0, 0, 0, 500f.toBits(), 0, 0,
            )
            view.scrolling.told(stmt)
            @Suppress("UNCHECKED_CAST")
            val scrollers = Scrolling::class.java.getDeclaredField("scrollers").apply { isAccessible = true }
                .get(view.scrolling) as Map<Int, Scrolling.Scroller>
            val inner = scrollers[1]!!
            val outer = scrollers[2]!!
            inner.port.set(0f, 0f, 200f, 200f)
            outer.port.set(0f, 0f, 200f, 600f)
            Scrolling::class.java.getDeclaredField("active").apply { isAccessible = true }
                .set(view.scrolling, listOf(inner, outer))
            Scrolling::class.java.getDeclaredField("mode").apply { isAccessible = true }
                .setInt(view.scrolling, Scrolling.DRAGGING)
            Scrolling::class.java.getDeclaredField("sideways").apply { isAccessible = true }
                .setBoolean(view.scrolling, false)
            return Triple(view, inner, outer)
        }
        val moveMethod = Scrolling::class.java.getDeclaredMethod("move", Float::class.java).apply { isAccessible = true }

        // Case 1: outer's scrolldragstart synchronously removes both inner and outer under owner=0.
        val (view1, inner1, outer1) = setupNested()
        SyncDropHost.dropOnDragStart = true
        val rest1 = moveMethod.invoke(view1.scrolling, 40f) as Float
        assertEquals(listOf(2), SyncDropHost.dragStarts)
        assertTrue("dropped outer must not be scrolled", SyncDropHost.scrolledIds.isEmpty())
        assertEquals(40f, rest1, 1e-4f)
        assertEquals(0f, inner1.port.top, 1e-4f)
        assertNull(outer1.bar)

        // Case 2: outer's scrolled() callback synchronously removes both inner and outer under owner=0.
        val (view2, inner2, outer2) = setupNested()
        SyncDropHost.dropOnScrolled = true
        val rest2 = moveMethod.invoke(view2.scrolling, 40f) as Float
        assertEquals(listOf(2), SyncDropHost.scrolledIds)
        assertEquals(0f, rest2, 1e-4f)
        assertEquals("dropped inner port must not be shifted", 0f, inner2.port.top, 1e-4f)
        assertNull("dropped outer must not attach scrollbar", outer2.bar)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun placeUsesIndexedMembershipAndRetiresReturnedToBaseGroups() {
        val (view, _, groups) = ownedView(scale = 1f)
        val pending = view.pendingScrolls
        val origins = PaintedOrigins()
        val eff = FloatArray(2)
        val at = FloatArray(2)
        for (id in 1..1000) groups[id] = android.graphics.RenderNode("group $id")

        // A SHIFT names all 1,000 painted groups, with only group 1 moved.
        for (id in 1..1000) pending.setBase(id, 0f, if (id == 1) -10f else 0f)
        val seenCount = PendingScrolls::class.java.getDeclaredField("seenCount").apply { isAccessible = true }
        val placingCount = PendingScrolls::class.java.getDeclaredField("placingCount").apply { isAccessible = true }
        val placedCount = PendingScrolls::class.java.getDeclaredField("placedCount").apply { isAccessible = true }

        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(1, seenCount.getInt(pending))
        assertEquals(1, placedCount.getInt(pending))
        assertEquals(-10f, groups[1]!!.translationY, 1e-4f)

        // Returning group 1 to base (0, 0) resets its RenderNode once and retires it from placed.
        pending.setBase(1, 0f, 0f)
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(0f, groups[1]!!.translationY, 1e-4f)
        assertEquals(1, seenCount.getInt(pending))
        assertEquals(0, placedCount.getInt(pending))

        // Next pass visits nothing once all groups are back at base.
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(0, seenCount.getInt(pending))
        assertEquals(0, placingCount.getInt(pending))

        // Displacing all 1,000 groups and returning them retires all 1,000 cleanly.
        for (id in 1..1000) pending.setBase(id, 0f, -id.toFloat())
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(1000, seenCount.getInt(pending))
        assertEquals(1000, placedCount.getInt(pending))
        assertEquals(-1000f, groups[1000]!!.translationY, 1e-4f)
        for (id in 1..1000) pending.setBase(id, 0f, 0f)
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(0f, groups[1000]!!.translationY, 1e-4f)
        assertEquals(0, placedCount.getInt(pending))
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(0, seenCount.getInt(pending))

        // Same-drain zeroing (displaced then returned to 0 before place) still resets an applyMove translation.
        groups[5]!!.translationY = -25f
        pending.setBase(5, 0f, -25f)
        pending.setBase(5, 0f, 0f)
        pending.place(1f, view.scrolling, groups, origins, eff, at)
        assertEquals(0f, groups[5]!!.translationY, 1e-4f)
        assertEquals(0, placedCount.getInt(pending))
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun queuedPaintUsesItsOwnBasisAndScaleAndClaimedPaintAt3xStaysZeroTranslated() {
        // Queued 1x paint at 0 delivered when the driven feed is already at 100: rows translate -100 while sampling 100.
        val (view, owner, groups) = ownedView(scale = 1f)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)),
            false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 100f, drawn = 0f), painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-100f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)

        // Delivering the queued 100-pt paint resets row translation to 0 while keeping the layer at 100.
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(20, 1, 21)),
            false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 100f, drawn = 100f), painted = paintedAt(1 to 100f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)

        // Queued 2x paint (rows painted at 10 pts -> 20 px), published at its own 2x though the window moved on.
        owner.queue.add(Owner.Pub(3L, IntBuffer.wrap(intArrayOf(20, 1, 21)),
            false, 0, 1, 2f, null, null, null, null,
            driven = drivenWords(at = 100f, drawn = 20f), painted = paintedAt(1 to 10f)))
        assertTrue(takeOwned(view))
        assertEquals(-180f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)

        // Fresh 3x claimed paint at 1004.164 pts with claimY = -30 paints at pixel 2922 (matching Rust's offset + (20 - 50)).
        val (view3, owner3, groups3) = ownedView(scale = 3f)
        owner3.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 2000f, 1004.164f)),
            false, 0, 1, 3f, null, null, null, null,
            driven = drivenWords(at = 1004.164f, drawn = 2922f, max = 2000f, claimY = -30f),
            painted = paintedAt(1 to 1004.164f)))
        assertTrue(takeOwned(view3))
        assertEquals(0f, groups3[1]!!.translationY, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aGroupFirstDrawnAfterADriversStatementIsWhereItsLayersAre() {
        // A queued 1x paint at 0, taken with a driver's statement that the feed is at 100: no node holds the feed's rows
        // until the frame draws the paint, after the statement moved them.
        val (view, owner, groups) = ownedView(scale = 1f)
        groups.remove(1)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 200f, 0f)),
            false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 100f, drawn = 0f), painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertNull(groups[1])
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        val main = ExactView::class.java.getDeclaredField("main").apply { isAccessible = true }.get(view) as Player
        val page = android.graphics.RenderNode("page").apply { setPosition(0, 0, 200, 600) }
        main.replay(page.beginRecording(), IntBuffer.wrap(intArrayOf(20, 1, 21)), 0, 3)
        page.endRecording()
        assertEquals(-100f, groups[1]!!.translationY, 1e-3f)

        // A paint where the statement has the feed draws its rows in place.
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(20, 1, 21)), false, 0, 1, 1f, null, null, null, null,
            driven = drivenWords(at = 100f, drawn = 100f), painted = paintedAt(1 to 100f)))
        assertTrue(takeOwned(view))
        assertEquals(0f, groups[1]!!.translationY, 1e-3f)
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollBoundLayersTest.Inline::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun onExactsOwnThreadAQueuedMoveIsReadInThePixelsItWasRecordedIn() {
        // A move to 100.125 points recorded at 2x (-200 px) and delivered after the window went to 3x, with no
        // statement: read at 3x, its -200 px would be 66.67 points, short of the step at 100.
        val (view) = ownedView(scale = 3f)
        view.owner = null
        val take = ExactView::class.java.getDeclaredMethod("take", Boolean::class.javaPrimitiveType)
            .apply { isAccessible = true }
        val inline = ScrollBoundLayersTest.Inline
        inline.frames.addLast(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 100f, 100f, 0f))
        inline.frames.addLast(intArrayOf(22, 1, 1, 0, (-200f).toRawBits()))
        try {
            inline.streamScale = 2f
            inline.painted = paintedAt(1 to 0f)
            take.invoke(view, false)
            assertEquals(0f, view.layers.node(7).alpha, 1e-4f)
            inline.painted = paintedAt(1 to 100.125f)
            take.invoke(view, false)
            assertEquals(1f, view.layers.node(7).alpha, 1e-4f)
        } finally {
            inline.frames.clear()
            inline.painted = null
            inline.streamScale = 2f
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aDeferredRowKeepsItsScrollersDrivenOffsetAfterADriverMovesAnotherFeed() {
        // Feed 1 painted at 99.875 and driven to 100.125, both pixel 200 at 2x; then a driver moves feed 2. The row
        // made later follows feed 1, whose step at 100 exact2 has crossed.
        val (view, owner) = ownedView(scale = 2f, async = true)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(deferredRowPaint(42, 9, 100f, 100f, 0f)),
            false, 0, 1, 2f, null, null, null, null,
            driven = drivenWords(at = 100.125f, drawn = 200f), painted = paintedAt(1 to 99.875f, 2 to 0f)))
        assertTrue(takeOwned(view))
        assertFalse(view.layers.hasScrollTracks())
        owner.queue.add(Owner.Pub(2L, null, true, 0, 2, 2f, null, null, null, null,
            driven = drivenWords(at = 50f, drawn = 0f, id = 2)))
        assertTrue(takeOwned(view))
        ExactView::class.java.getDeclaredMethod("makeLater", Long::class.java).apply { isAccessible = true }
            .invoke(view, 60_000_000_000L)
        assertTrue(view.layers.hasScrollTracks())
        assertEquals(1f, view.layers.node(9).alpha, 1e-4f)
    }

    /** [Native.scrollers]' statement at [scale]: each scroller (id, offset down in points, rows' pixel) a node that
     * scrolls down. */
    private fun statement(scale: Float, vararg down: Triple<Int, Float, Float>) =
        intArrayOf(scale.toBits()) + down.flatMap { (id, at, drawn) ->
            listOf(id, 2 or 4, 0, 0, at.toBits(), 0, drawn.toBits(), 0, 400f.toBits(), 0, 0)
        }

    private fun scroller(view: ExactView, id: Int): Scrolling.Scroller {
        val scrollers = Scrolling::class.java.getDeclaredField("scrollers").apply { isAccessible = true }
        return (scrollers.get(view.scrolling) as Map<*, *>)[id] as Scrolling.Scroller
    }

    /** Draw [ops] as the view's frame does, making the group nodes it names. */
    private fun replay(view: ExactView, ops: IntArray) {
        val main = ExactView::class.java.getDeclaredField("main").apply { isAccessible = true }.get(view) as Player
        val page = android.graphics.RenderNode("page").apply { setPosition(0, 0, 200, 600) }
        main.replay(page.beginRecording(), IntBuffer.wrap(ops), 0, ops.size)
        page.endRecording()
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aPaintPlacesTheRowsOfAScrollerTheReaderDoesNotMoveWhereItsStatementHasThem() {
        // A queued 2x paint drew scroller 1's rows at 0, and its statement has the scroller at 50 points.
        val (view, owner, groups) = ownedView(scale = 2f)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 100f, 0f)),
            false, 0, 1, 2f, statement(2f, Triple(1, 50f, 0f)), null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(-100f, groups[1]!!.translationY, 1e-3f)

        // Another paint at 0 comes with no statement, as exact2's would say the same.
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(20, 1, 21)), false, 0, 1, 2f, null, null, null, null,
            painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(0.5f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(-100f, groups[1]!!.translationY, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aScrollerTheReaderMovedStaysWhereItsStatementHasItWhenADriverTakesOver() {
        // The reader moved scroller 2, which a queued paint drew at 0 and its statement has at 50 points.
        val (view, owner, groups) = ownedView(scale = 2f)
        groups[2] = android.graphics.RenderNode("group 2")
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)), false, 0, 1, 2f,
            statement(2f, Triple(1, 0f, 0f), Triple(2, 0f, 0f)), null, null, null, painted = paintedAt(1 to 0f, 2 to 0f)))
        assertTrue(takeOwned(view))
        scroller(view, 2).own = true
        owner.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)), false, 0, 1, 2f,
            statement(2f, Triple(1, 0f, 0f), Triple(2, 50f, 0f)), null, null, null, painted = paintedAt(1 to 0f, 2 to 0f)))
        assertTrue(takeOwned(view))
        assertEquals(-100f, groups[2]!!.translationY, 1e-3f)

        // A driver's scroll of feed 1 makes every scroller exact2's to place again.
        view.scrollBy(10f)
        assertFalse(view.scrolling.places(2))
        assertEquals(-100f, groups[2]!!.translationY, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aPendingMoveOfAToldScrollerIsDrawnOnThePaintersPixelWhenADriverTakesOver() {
        // At 1x a statement has scroller 2 at 0.4 points across; the reader moves it 0.2 px, to 0.6, which the painter
        // draws a pixel on.
        val (view, owner, groups) = ownedView(scale = 1f)
        groups[2] = android.graphics.RenderNode("group 2")
        val across = intArrayOf(2, 1 or 4, 0, 0.4f.toBits(), 0, 0, 0, 400f.toBits(), 0, 0, 0)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)), false, 0, 1, 1f,
            statement(1f, Triple(1, 0f, 0f)) + across, null, null, null,
            painted = intArrayOf(1, 0, 0, 2, 0.4f.toBits(), 0)))
        assertTrue(takeOwned(view))
        scroller(view, 2).own = true
        view.scrolled(2, 0.2f, 0f, 0)
        view.placeScrolled()
        assertEquals(-1f, groups[2]!!.translationX, 1e-3f)

        // A driver's scroll of feed 1, the move still pending: scroller 2's rows stay where exact2 will draw them.
        view.scrollBy(10f)
        assertFalse(view.scrolling.places(2))
        assertEquals(-1f, groups[2]!!.translationX, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aGroupFirstDrawnWhileTheReaderMovesItsScrollerIsWhereTheReaderHasIt() {
        val (view, owner, groups) = ownedView(scale = 2f)
        groups.remove(1)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 100f, 0f)),
            false, 0, 1, 2f, statement(2f, Triple(1, 0f, 0f)), null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        // A finger moves scroller 1 by 60 px (30 points) before any frame drew its rows.
        scroller(view, 1).own = true
        view.scrolled(1, 0f, 60f, 0)
        view.placeScrolled()
        assertNull(groups[1])
        assertEquals(0.3f, view.layers.node(7).alpha, 1e-4f)
        replay(view, intArrayOf(20, 1, 21))
        assertEquals(-60f, groups[1]!!.translationY, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aPendingMoveIsInPointsAtTheScaleItWasSentAtAndPlacedInTheStreamsPixels() {
        // A 2x paint delivered after the window went to 3x: exact2 takes a 60 px move as 20 points, which the 2x
        // recording draws 40 px on.
        val (view, owner, groups) = ownedView(scale = 3f)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21) + scrollLayer(7, 1, 0f, 100f, 0f)),
            false, 0, 1, 2f, statement(2f, Triple(1, 0f, 0f)), null, null, null, painted = paintedAt(1 to 0f)))
        assertTrue(takeOwned(view))
        // A drag's travel is in the window's pixels, which exact2 divides the reader's moves by.
        assertEquals(1200f, scroller(view, 1).maxY, 1e-3f)
        view.scrolled(1, 0f, 60f, 0)
        view.placeScrolled()
        assertEquals(0.2f, view.layers.node(7).alpha, 1e-4f)
        assertEquals(-40f, groups[1]!!.translationY, 1e-3f)
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aMoveOfAnotherFeedKeepsADriversStatementOfAFeedNoLayerFollowsYet() {
        // Feed 1 claimed 30 points at 2.625x (rows painted at -79 px) and driven 0.1 points, one pixel; a deferred
        // row's layer steps at 0.2 points.
        val (view, owner) = ownedView(scale = 2.625f, async = true)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(deferredRowPaint(42, 9, 0.2f, 0.2f, 0f)),
            false, 0, 1, 2.625f, null, null, null, null,
            driven = drivenWords(at = 0f, drawn = -79f, claimY = -30f), painted = paintedAt(1 to 0f, 2 to 0f)))
        assertTrue(takeOwned(view))
        assertFalse(view.layers.hasScrollTracks())
        owner.queue.add(Owner.Pub(2L, null, true, 0, 1, 2.625f, null, null, null, null,
            driven = drivenWords(at = 0.1f, drawn = -79f, claimY = -30f)))
        assertTrue(takeOwned(view))
        // Feed 2 scrolls to 50 points: the move translates every painted group, feed 1's where it was.
        owner.queue.add(Owner.Pub(3L, IntBuffer.wrap(intArrayOf(22, 2, 1, 0, (-1f).toRawBits(), 2, 0, (-131f).toRawBits())),
            true, 0, 2, 2.625f, null, null, null, null, painted = paintedAt(1 to 0.1f, 2 to 50f)))
        assertTrue(takeOwned(view))
        ExactView::class.java.getDeclaredMethod("makeLater", Long::class.java).apply { isAccessible = true }
            .invoke(view, 60_000_000_000L)
        assertTrue(view.layers.hasScrollTracks())
        assertEquals(0f, view.layers.node(9).alpha, 1e-4f)

        // A move without logical offsets that leaves feed 1's rows on their pixel keeps its driven sub-pixel.
        val (view2, owner2) = ownedView(scale = 2f, async = true)
        owner2.queue.add(Owner.Pub(1L, IntBuffer.wrap(deferredRowPaint(42, 9, 100f, 100f, 0f)),
            false, 0, 1, 2f, null, null, null, null,
            driven = drivenWords(at = 100.125f, drawn = 200f), painted = paintedAt(1 to 99.875f, 2 to 0f)))
        assertTrue(takeOwned(view2))
        owner2.queue.add(Owner.Pub(2L, IntBuffer.wrap(intArrayOf(22, 2, 1, 0, 0, 2, 0, (-100f).toRawBits())),
            true, 0, 2, 2f, null, null, null, null))
        assertTrue(takeOwned(view2))
        ExactView::class.java.getDeclaredMethod("makeLater", Long::class.java).apply { isAccessible = true }
            .invoke(view2, 60_000_000_000L)
        assertEquals(1f, view2.layers.node(9).alpha, 1e-4f)
    }

    @Test
    @Config(shadows = [ScrollBoundLayersTest.Inline::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun onExactsOwnThreadADriversStatementWithNoStreamIsReadAtTheDeliveredStreamsScale() {
        // The window went from 2x to 3x before any stream was taken; a driver's scroll then makes no stream.
        val (view, _, groups) = ownedView(scale = 3f)
        view.owner = null
        view.streamScale = 2f
        ExactView::class.java.getDeclaredField("drove").apply { isAccessible = true }.setBoolean(view, true)
        val inline = ScrollBoundLayersTest.Inline
        try {
            inline.streamScale = 3f
            inline.driven = drivenWords(at = 100f, drawn = 300f)
            ExactView::class.java.getDeclaredMethod("take", Boolean::class.javaPrimitiveType).apply { isAccessible = true }
                .invoke(view, false)
            assertEquals(0f, groups[1]!!.translationY, 1e-3f)
            assertEquals(3f, view.streamScale, 0f)
        } finally {
            inline.driven = null
            inline.streamScale = 2f
        }
    }

    @Test
    @Config(shadows = [ScrollTouchTest.Host::class, ScrollBoundLayersTest.ScrollOwner::class])
    fun aDensityChangeWithPendingMovesHandsOffWithoutScrollingBackward() {
        fun nestedStatement(scale: Float, innerAt: Float, innerMax: Float, outerAt: Float, outerMax: Float) = intArrayOf(
            scale.toBits(),
            1, 2 or 4, 0, 0, innerAt.toBits(), 0, (innerAt * scale).toBits(), 0, innerMax.toBits(), 0, 0,
            2, 2 or 4, 0, 0, outerAt.toBits(), 0, (outerAt * scale).toBits(), 0, outerMax.toBits(), 0, 0,
        )
        val move = Scrolling::class.java.getDeclaredMethod("move", Float::class.java).apply { isAccessible = true }
        val activeField = Scrolling::class.java.getDeclaredField("active").apply { isAccessible = true }
        val modeField = Scrolling::class.java.getDeclaredField("mode").apply { isAccessible = true }
        val sidewaysField = Scrolling::class.java.getDeclaredField("sideways").apply { isAccessible = true }

        // 1. At 2x, inner has 10 points of travel and a pending +20 px move; window drops to 1x and a statement
        // acknowledging none of that move arrives. The next +1 px drag must hand off +1 px to parent, never scroll
        // inner backward by -10 px.
        val (view, owner, groups) = ownedView(scale = 2f)
        groups[2] = android.graphics.RenderNode("group 2")
        val shadowOwner = org.robolectric.shadow.api.Shadow.extract<ScrollBoundLayersTest.ScrollOwner>(owner)
        owner.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)), false, 0, 1, 2f,
            nestedStatement(2f, 0f, 10f, 0f, 500f), null, null, null, painted = paintedAt(1 to 0f, 2 to 0f)))
        assertTrue(takeOwned(view))
        activeField.set(view.scrolling, listOf(scroller(view, 1), scroller(view, 2)))
        modeField.setInt(view.scrolling, Scrolling.DRAGGING)
        sidewaysField.setBoolean(view.scrolling, false)
        assertEquals(0f, move.invoke(view.scrolling, 20f) as Float, 1e-4f)
        assertEquals(listOf(Triple(1, 0f, 20f)), shadowOwner.moves)
        shadowOwner.moves.clear()

        view.deviceScale = 1f
        step(owner, 2)
        owner.queue.add(Owner.Pub(2L, null, true, 0, 1, 2f,
            nestedStatement(2f, 0f, 10f, 0f, 500f), null, null, null))
        assertTrue(takeOwned(view))
        assertEquals(0f, move.invoke(view.scrolling, 1f) as Float, 1e-4f)
        assertEquals(listOf(Triple(2, 0f, 1f)), shadowOwner.moves)

        // 2. Density drops 2x -> 1x with a pending +10 px (5 pt) move before any statement arrives: an +8 px drag at
        // 1x takes +5 px from inner (to its 10 pt end) and hands +3 px to outer; acking the 2x move leaves inner at
        // its end for the next +1 px drag.
        val (view2, owner2, groups2) = ownedView(scale = 2f)
        groups2[2] = android.graphics.RenderNode("group 2")
        val shadowOwner2 = org.robolectric.shadow.api.Shadow.extract<ScrollBoundLayersTest.ScrollOwner>(owner2)
        owner2.queue.add(Owner.Pub(1L, IntBuffer.wrap(intArrayOf(20, 1, 21, 20, 2, 21)), false, 0, 1, 2f,
            nestedStatement(2f, 0f, 10f, 0f, 500f), null, null, null, painted = paintedAt(1 to 0f, 2 to 0f)))
        assertTrue(takeOwned(view2))
        activeField.set(view2.scrolling, listOf(scroller(view2, 1), scroller(view2, 2)))
        modeField.setInt(view2.scrolling, Scrolling.DRAGGING)
        sidewaysField.setBoolean(view2.scrolling, false)
        assertEquals(0f, move.invoke(view2.scrolling, 10f) as Float, 1e-4f)
        shadowOwner2.moves.clear()

        view2.deviceScale = 1f
        step(owner2, 2)
        assertEquals(0f, move.invoke(view2.scrolling, 8f) as Float, 1e-4f)
        assertEquals(listOf(Triple(1, 0f, 5f), Triple(2, 0f, 3f)), shadowOwner2.moves)
        shadowOwner2.moves.clear()

        owner2.queue.add(Owner.Pub(2L, null, true, 1, 1, 2f,
            nestedStatement(2f, 5f, 10f, 0f, 500f), null, null, null))
        assertTrue(takeOwned(view2))
        assertEquals(0f, move.invoke(view2.scrolling, 1f) as Float, 1e-4f)
        assertEquals(listOf(Triple(2, 0f, 1f)), shadowOwner2.moves)
    }
}
