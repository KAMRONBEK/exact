package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The uniform renderer shows pictures of what the host draws in the boxes of controls (LLP 1172.023.007 D16). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], manifest = Config.NONE, qualifiers = "xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ControlPicturesTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val pictures = ControlPictures()
    private val bar = node(1, KIND_PROGRESS).apply { flags = FLAG_AX_VALUED; axValue = AX_VALUE_MAX / 3 }
    private val switch = node(2, KIND_SWITCH).apply { flags = FLAG_AX_CHECKED }
    private val box = node(3, KIND_CHECKBOX).apply { flags = FLAG_AX_CHECKED }
    private val slider = node(4, KIND_RANGE)
    private val menu = node(5, KIND_BUTTON)
    private val all = listOf(bar, switch, box, slider, menu)

    private fun node(id: Int, what: Int) = SceneNode(id).apply {
        kind = what
        width = 120f
        height = 40f
        textColor = Color.rgb(0, 90, 200)
        textFlags = 16
        scene.nodes[id] = this
    }

    @Before fun open() {
        scene.trackToggle(switch)
        scene.trackToggle(box)
        scene.readSlider(slider, ByteBuffer.allocate(17).putFloat(3f).putFloat(0f).putFloat(10f).putFloat(1f).put(0).flip() as ByteBuffer)
        // What a button shows has no box of its own.
        val face = node(6, KIND_TEXT).apply { parentId = menu.id; text = "Tea"; fontSize = 16f; width = 0f; height = 0f }
        menu.children = intArrayOf(face.id)
    }

    @Test fun aPictureIsWhatTheHostDraws() {
        for (node in all) {
            val shown = Bitmap.createBitmap(240, 80, Bitmap.Config.ARGB_8888)
            canvas.drawNodeBody(Canvas(shown), node, 240f, 80f, childrenCanCache = false)
            val empty = Bitmap.createBitmap(240, 80, Bitmap.Config.ARGB_8888)
            assertFalse("Nothing is drawn for ${node.id}", shown.sameAs(empty))
            assertTrue("Node ${node.id}", shown.sameAs(pictures.picture(canvas, node)))
        }
    }

    @Test fun onlyAControlThatLooksDifferentIsDrawnAgain() {
        fun changed(moves: Set<Int> = emptySet(), whole: Boolean = false) = pictures.changed(canvas, moves, whole).map { it.id }
        assertEquals("The renderer has none", emptyList<Int>(), changed())
        for (node in all) pictures.picture(canvas, node)
        assertEquals(emptyList<Int>(), changed())

        scene.markEnclosingRowDirty(6)
        assertEquals("Its label is another", listOf(menu.id), changed())
        pictures.picture(canvas, menu)
        bar.textColor = Color.RED
        assertEquals("As under a pointer", listOf(bar.id), changed())
        assertEquals("The host draws it where it moves", emptyList<Int>(), changed(setOf(bar.id)))
        assertEquals("A whole frame has its picture", listOf(bar.id), changed(setOf(bar.id), whole = true))
        pictures.picture(canvas, bar)
        assertEquals("It is moved as it is", emptyList<Int>(), changed(setOf(bar.id), whole = true))
        pictures.moving.add(bar.id)
        for (frame in 1..2) assertEquals("Each whole frame has its own", listOf(bar.id), changed(setOf(bar.id), whole = true))
        pictures.moving.clear()
        assertEquals(emptyList<Int>(), changed())
        scene.nodes.remove(bar.id)
        assertEquals("It is gone", emptyList<Int>(), changed())
    }

    @Test fun theRingOfAPictureTurns() {
        val ring = node(7, KIND_PROGRESS)
        val first = pictures.picture(canvas, ring).copy(Bitmap.Config.ARGB_8888, false)
        SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 300)
        assertFalse(first.sameAs(pictures.picture(canvas, ring)))
    }

    @Test fun aControlThatMovesByItselfIsDrawnByTheHost() {
        val ring = node(7, KIND_PROGRESS)
        scene.roots = intArrayOf(ring.id)
        scene.trackRing(ring, true)
        fun moving() = buildList {
            scene.forEachRing(120f, 40f, 0) { add(it.id) }
            scene.forEachTurn { add(it.id) }
        }
        assertEquals(listOf(ring.id), moving())
        switch.flags = 0
        scene.trackToggle(switch)
        assertEquals(listOf(ring.id, switch.id), moving())
        pictures.picture(canvas, switch)
        scene.turnToggles(0, animated = false)
        assertEquals(listOf(ring.id), moving())
        assertEquals("Its picture is of how it turned", listOf(switch.id), pictures.changed(canvas, emptySet(), whole = true).map { it.id })
    }
}
