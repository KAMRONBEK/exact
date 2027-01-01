package exact.android

import android.app.Activity
import android.view.View.MeasureSpec
import exact.android.images.ImageStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.util.ReflectionHelpers

/** Whole frames show two pages of which one goes and the other comes (LLP 1172.023.007 D17). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class PagesInFramesTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val back = PredictiveBackController().also { canvas.predictiveBack = it }

    /** These pages of one outlet, the last one on top. Back leaves it, also if the one before it is not among them. */
    private fun show(vararg pages: Int, goesBack: Boolean = pages.size > 1) {
        for (id in listOf(1, *pages.toTypedArray())) scene.nodes[id] = SceneNode(id).apply {
            parentId = if (id == 1) 0 else 1
            kind = KIND_BOX
            width = 300f
            height = 200f
            children = if (id == 1) pages else IntArray(0)
        }
        scene.nodes.keys.removeAll { it != 1 && it !in pages }
        scene.roots = intArrayOf(1)
        scene.entries.clear()
        scene.entryByNode.clear()
        for ((order, id) in pages.withIndex()) {
            val top = order == pages.lastIndex
            scene.nodes[id]!!.flags = if (top) 0 else FLAG_COVERED
            val entry = SceneEntry(
                visit = id.toLong(), nodeId = id, outlet = 1, colX = 0f, colW = 0f, order = order, modalGroup = 0, column = 0,
                presentation = 0, selected = true, backGuarded = false, isPlaceholder = false,
                isBackTop = top && goesBack, isBackIncoming = !top,
            )
            scene.entries.add(entry)
            scene.entryByNode[id] = entry
        }
        back.onSceneUpdated(scene, false, 1000L)
        back.onPagesChanged(scene, still = false, density = 1f, widthPx = 300f, heightPx = 200f, nowMs = 1000L)
    }

    /** For each page its node, how far right it is moved and how opaque it is. */
    private fun pages(isWhole: Boolean = true) =
        scene.uniform.moves(canvas, isWhole).toList().chunked(5).associate { (id, x, _, _, shown) -> id to (x to shown) }

    private fun open() {
        activity.setContentView(canvas)
        canvas.measure(MeasureSpec.makeMeasureSpec(300, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(200, MeasureSpec.EXACTLY))
        canvas.layout(0, 0, 300, 200)
        show(2)
        show(2, 3)
    }

    @Test fun aPageThatOpensComesWhenTheOldOneHasGone() {
        open()
        assertEquals(mapOf(3 to (30 to 0), 2 to (0 to 255)), pages())
        assertEquals("The host moves tiles itself", mapOf(3 to (0 to 255), 2 to (0 to 255)), pages(isWhole = false))
        back.stepAnimation(1050L)
        val (_, old) = pages().getValue(2)
        assertEquals("Only the old one shows", 0, pages().getValue(3).second)
        assertEquals(true, old in 1..254)
        back.stepAnimation(1200L)
        assertEquals("Only the new one shows", 0, pages().getValue(2).second)
        assertEquals(true, pages().getValue(3).second in 1..254)
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        assertEquals(mapOf(3 to (0 to 255)), pages())
    }

    @Test fun aPageThatClosesIsShownAfterItHasLeftTheScene() {
        open()
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        back.leavingPage(scene, intArrayOf(3), 1f)
        ReflectionHelpers.setField(scene.uniform, "left", 3)
        show(2)
        assertEquals(mapOf(2 to (-30 to 0), 3 to (0 to 255)), pages())
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        assertEquals(mapOf(2 to (0 to 255)), pages())
        assertEquals("It is let go of", 0, ReflectionHelpers.getField<Int>(scene.uniform, "left"))
    }

    /** To Android 14 a Back key is a swipe that does not move. */
    @Test fun aBackThatHasNotMovedLeavesThePagesWhereTheyAre() {
        open()
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        back.onStarted(scene, ExactPredictiveBack.EDGE_LEFT, 0f, false, false)
        assertEquals(mapOf(3 to (0 to 255), 2 to (0 to 0)), pages())
        back.onInvoked()
        assertEquals(mapOf(3 to (0 to 255), 2 to (0 to 0)), pages())
    }

    /** The page beneath and the one under the finger: the node, how large it is, how far right and how opaque. */
    private fun cards(held: IntArray? = null) = canvas.backCards(held)?.toList()?.chunked(13)?.map { card ->
        listOf(card[0], Float.fromBits(card[2]), Float.fromBits(card[5]), Float.fromBits(card[7]))
    }

    private fun swipe() {
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        back.onStarted(scene, ExactPredictiveBack.EDGE_LEFT, 0f, false, false)
        back.onProgressed(0.5f, ExactPredictiveBack.EDGE_LEFT, 0f)
    }

    @Test fun aFingerMovesAPageOverTheOneBeneath() {
        open()
        swipe()
        assertNull("It does not only slide", scene.uniform.slide(canvas))
        val frame = canvas.currentPredictiveBackFrame()!!
        assertEquals(
            listOf(
                listOf<Number>(2, frame.incomingScale, frame.incomingTxPx, 1f),
                listOf<Number>(3, frame.outgoingScale, frame.outgoingTxPx, 1f),
            ),
            cards(),
        )
        assertEquals("The renderer moves them itself", mapOf(3 to (0 to 255), 2 to (0 to 255)), pages())
        back.onInvoked()
        val held = canvas.backCards(null)
        show(2)
        assertNull("The host has a page that whole frames did not show", cards())
        assertEquals(1f, cards(held)!![1][3])
        back.stepAnimation(1000L + 60L)
        val (beneath, gone) = cards(held)!!
        assertEquals(listOf<Number>(2, 3), listOf(beneath[0], gone[0]))
        assertEquals("It goes on and fades", true, (gone[2] as Float) > frame.outgoingTxPx && (gone[3] as Float) in 0.01f..0.99f)
    }

    @Test fun aFingerMovesAPageThatHasNoneBeneath() {
        open()
        show(3, goesBack = true)
        swipe()
        val frame = canvas.currentPredictiveBackFrame()!!
        assertEquals(listOf<Number>(3, frame.outgoingScale, frame.outgoingTxPx, 1f), cards()!![1])
        assertEquals("No page", 0, cards()!![0][0])
    }

    @Test fun theHostShowsASwipeOfAPageThatIsPartlyOffTheScreen() {
        open()
        swipe()
        assertEquals(2, cards()?.size)
        scene.nodes.getValue(3).height = 260f
        assertNull("The picture of it would end too early", cards())
        scene.nodes.getValue(3).height = 200f
        scene.nodes.getValue(2).y = -40f
        assertNull(cards())
    }

    @Test fun theHostShowsASwipeThatHasATextField() {
        open()
        scene.nodes[4] = SceneNode(4).apply { parentId = 2 }
        scene.editableIds.add(4)
        swipe()
        assertNull(cards())
    }

    @Test fun aPageThatTheHostRecordedLeavesWithTheHostsTiles() {
        open()
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        back.leavingPage(scene, intArrayOf(3), 1f)
        show(2)
        assertEquals(true, back.sliding)
        assertNull("Whole frames did not keep it", scene.uniform.slide(canvas))
    }

    @Test fun aPageThatHasLeftDoesNotComeWithTheNextOne() {
        open()
        back.stepAnimation(1000L + PAGE_SLIDE_MS)
        back.leavingPage(scene, intArrayOf(3), 1f)
        ReflectionHelpers.setField(scene.uniform, "left", 3)
        show(2)
        show(2, 4)
        assertEquals(mapOf(4 to (30 to 0), 2 to (0 to 255)), pages())
    }
}
