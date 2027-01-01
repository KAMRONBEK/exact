package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.MotionEvent
import android.view.View
import android.view.View.MeasureSpec
import android.widget.FrameLayout
import exact.android.images.ImageStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.util.ReflectionHelpers

/** `opacity` fades a field and what it holds. The field keeps the keyboard, as in CSS. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class FieldOpacityTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )

    private fun node(id: Int, parent: Int, what: Int) = SceneNode(id).apply {
        parentId = parent
        kind = what
        width = 200f
        height = 40f
        scene.nodes[id] = this
    }

    private fun SceneNode.edge(colour: Int) {
        borderTop = 4f; borderRight = 4f; borderBottom = 4f; borderLeft = 4f
        borderColorTop = colour; borderColorRight = colour; borderColorBottom = colour; borderColorLeft = colour
    }

    private fun picture(width: Int, height: Int): Bitmap {
        val (across, down) = listOf(width, height).map { MeasureSpec.makeMeasureSpec(it, MeasureSpec.EXACTLY) }
        page.measure(across, down)
        page.layout(0, 0, width, height)
        return Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { page.draw(Canvas(it)) }
    }

    /** Fields are over the canvas, and so over an old page that goes away over the new one. */
    @Test fun aFieldComesIntoViewAsTheOldPageGoes() {
        val here = node(1, 0, KIND_BOX)
        val beside = node(3, 0, KIND_BOX).apply { y = 100f }
        val name = node(2, here.id, KIND_FIELD).apply { opacity = 0.5f }
        val search = node(4, beside.id, KIND_FIELD)
        here.children = intArrayOf(name.id)
        beside.children = intArrayOf(search.id)
        scene.roots = intArrayOf(here.id, beside.id)
        scene.editableIds.addAll(listOf(name.id, search.id))
        page.addView(canvas)
        activity.setContentView(page)
        fun shown() = listOf(name, search).map { fields.bindings.getValue(it.id).view.alpha }
        fun goes(part: Float) = fields.applyPredictiveBackTransform(
            ExactPredictiveBack.StackFrame(
                outgoingTxPx = 20f * part, outgoingTyPx = 0f, outgoingScale = 1f, pivotXPx = 0f, pivotYPx = 0f,
                cornerRadiusPx = 0f, scrimAlpha = 0f, borderAlpha = 0f, incomingTxPx = 0f, incomingScale = 1f,
                outgoingAlpha = 1f - part, incomingAlpha = part, slides = true, over = true,
            ),
            here.id, 0f, 0f,
        )
        fields.sync(darkMode = false)
        assertEquals(listOf(0.5f, 1f), shown())
        goes(0f)
        assertEquals(listOf(0f, 1f), shown())
        goes(0.5f)
        fields.sync(darkMode = false)
        assertEquals("A change on the way", listOf(0.25f, 1f), shown())
        assertEquals("The field is in its place", 0f, fields.bindings.getValue(name.id).view.translationX, 0f)
        // A page that keeps its opacity as it goes down by its own keyframes. It is as large as the one beneath.
        fun sinks(byPx: Float) = fields.applyPredictiveBackTransform(
            ExactPredictiveBack.StackFrame(
                outgoingTxPx = 0f, outgoingTyPx = byPx, outgoingScale = 1f, pivotXPx = 100f, pivotYPx = 20f,
                cornerRadiusPx = 0f, scrimAlpha = 0f, borderAlpha = 0f, incomingTxPx = 0f, incomingScale = 1f,
                outgoingAlpha = 1f, incomingAlpha = 0f, slides = true, over = true,
            ).also { it.scaleY = 1f },
            here.id, 0f, 0f,
        )
        name.height = 20f
        sinks(19f)
        assertEquals("The page still covers a part of the field", listOf(0f, 1f), shown())
        sinks(20f)
        assertEquals("The page has left the field", listOf(0.5f, 1f), shown())
        fields.clearPredictiveBackTransform()
        assertEquals(listOf(0.5f, 1f), shown())
    }

    /** A field that shows loses its editor to what covers it. One that is scrolled out of view keeps it. */
    @Test fun aScrollTakesTheEditorOfAFieldThatABoxCovers() {
        val port = node(1, 0, KIND_BOX).apply { height = 100f; flags = FLAG_SCROLLS; contentHeight = 2_000f }
        val name = node(2, port.id, KIND_FIELD).apply { y = 120f }
        val rows = List(40) { row -> node(10 + row, port.id, KIND_BOX).apply { y = 40f * (row + 4); bgColor = Color.WHITE } }
        val header = node(60, port.id, KIND_BOX).apply { bgColor = Color.WHITE }
        val footer = node(3, 0, KIND_BOX).apply { y = 100f; height = 100f; bgColor = Color.WHITE }
        port.children = intArrayOf(name.id) + rows.map { it.id } + header.id
        scene.roots = intArrayOf(port.id, footer.id)
        scene.editableIds.add(name.id)
        page.addView(canvas)
        activity.setContentView(page)
        picture(200, 200)
        fun editor(scroll: Float): View? {
            port.scrollY = scroll
            // The header stays at the top of the scroller, over what scrolls under it.
            header.y = scroll
            fields.sync(darkMode = false)
            return fields.bindings[name.id]?.view
        }
        val first = editor(70f)!!
        assertSame("It is out of view, where the footer is", first, editor(0f))
        assertSame("It is back", first, editor(70f))
        assertNull("The header covers it, the last of many siblings", editor(120f))
        val second = editor(60f)!!
        assertSame("It is out of view, above the header", second, editor(400f))
        assertNull("It is back where the header is", editor(120f))
    }

    /** The canvas paints the colours of a field once, and the view above it adds only the text. */
    @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun aFieldLooksLikeABoxWithTheSameColours() {
        val red = 0x33FF0000
        val styled = FLAG_EDITABLE or FLAG_FIELD_BARE
        val looks = listOf<SceneNode.() -> Unit>(
            { flags = styled; bgColor = red },
            { flags = styled; bgColor = red; radiusTL = 8f; radiusTR = 8f; radiusBR = 8f; radiusBL = 8f; edge(0x330000FF) },
            { flags = styled; edge(red) },
            { flags = styled; bgColor = Color.RED; opacity = 0.5f },
            // A field without colours has this surface.
            { flags = FLAG_EDITABLE; bgColor = 0xFFF1F5F9.toInt(); opacity = 0.5f },
            { flags = styled; bgColor = Color.WHITE; borderBottom = 4f; borderColorBottom = Color.RED },
            { flags = styled; bgColor = Color.WHITE; radiusBR = 12f; radiusBL = 12f },
        )
        val fills = listOf(red, red, null, 0x80FF0000.toInt(), null, Color.WHITE, Color.WHITE)
        page.addView(canvas)
        activity.setContentView(page)
        // Rasterise both shapes at the same origin so curved edges round the same way.
        fun render(what: Int): Bitmap {
            scene.roots = looks.mapIndexed { row, look ->
                node(row + 1, 0, what).apply {
                    y = 40f * row
                    look()
                    if (what == KIND_FIELD) scene.editableIds.add(id) else flags = 0
                }.id
            }.toIntArray()
            fields.sync(darkMode = false)
            return picture(200, 40 * looks.size)
        }
        val boxes = render(KIND_BOX)
        val image = render(KIND_FIELD)
        for ((row, colour) in fills.withIndex()) {
            if (colour != null) assertEquals("Row $row", colour, image.getPixel(100, 40 * row + 20))
            for (y in 40 * row until 40 * row + 40) for (x in 0 until 200) {
                assertEquals("Row $row at $x, $y", boxes.getPixel(x, y), image.getPixel(x, y))
            }
        }
    }

    /** Every editor is over the canvas, and so over the box of a later field. */
    @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun aFieldHidesTheTextOfTheOneBeneath() {
        val styled = FLAG_EDITABLE or FLAG_FIELD_BARE
        val below = node(1, 0, KIND_FIELD).apply { flags = styled; bgColor = Color.WHITE; text = "MMMMMMMMMMMMMMMM" }
        val above = node(2, 0, KIND_FIELD).apply { flags = styled; bgColor = Color.RED; x = 200f }
        scene.roots = intArrayOf(below.id, above.id)
        scene.editableIds.addAll(listOf(below.id, above.id))
        page.addView(canvas)
        activity.setContentView(page)
        fields.sync(darkMode = false)
        above.x = 100f
        fields.syncTransforms()
        val image = picture(300, 40)
        fun colours(across: IntRange) = across.flatMap { x -> (0 until 40).map { y -> image.getPixel(x, y) } }.toSet()
        assertTrue("The text", colours(0 until 100).size > 1)
        assertEquals("The field over it", setOf(Color.RED), colours(100 until 300))

        above.bgColor = Color.TRANSPARENT
        above.edge(Color.RED)
        fields.sync(darkMode = false)
        val bordered = picture(300, 40)
        for (x in 100 until 104) for (y in 0 until 40) {
            assertEquals("The border at $x, $y hides the text", Color.RED, bordered.getPixel(x, y))
        }
        above.borderLeft = 0f
        fields.sync(darkMode = false)
        val ground = { fields.bindings.getValue(above.id).view.background.alpha }
        assertEquals("The editor must not add a missing edge", 0, ground())
        above.borderLeft = 4f
        // The node has the colours of a hover look only while the style is read.
        for ((look, resting, shown) in listOf(Triple(Color.RED, Color.BLUE, 255), Triple(Color.BLUE, Color.RED, 0))) {
            above.borderColorLeft = look
            fields.sync(darkMode = false)
            above.borderColorLeft = resting
            fields.syncTransforms()
            assertEquals("The border that shows decides", shown, ground())
        }

        // The field beneath shows through a translucent one, and each paints its colour once.
        below.text = ""
        val reference = node(3, 0, KIND_BOX).apply { x = above.x }
        for ((fill, faded) in listOf(0x33FF0000 to 1f, Color.RED to 0.2f)) {
            above.bgColor = fill
            above.opacity = faded
            reference.bgColor = fill
            reference.opacity = faded
            scene.roots = intArrayOf(below.id, reference.id)
            val expected = Bitmap.createBitmap(300, 40, Bitmap.Config.ARGB_8888)
            canvas.draw(Canvas(expected))
            scene.roots = intArrayOf(below.id, above.id)
            fields.sync(darkMode = false)
            assertEquals(expected.getPixel(150, 20), picture(300, 40).getPixel(150, 20))
        }
    }

    private fun whiteField(id: Int, left: Float = 0f): ExactFieldHost.ExactEditText {
        node(id, 0, KIND_FIELD).apply { flags = FLAG_EDITABLE or FLAG_FIELD_BARE; bgColor = Color.WHITE; x = left }
        scene.roots += id
        scene.editableIds.add(id)
        fields.sync(darkMode = false)
        return fields.bindings.getValue(id).view
    }

    @Test fun theUniformRendererLeavesTheFieldSurfaceToTheEditor() {
        page.addView(canvas)
        activity.setContentView(page)
        val field = node(1, 0, KIND_FIELD).apply { flags = FLAG_EDITABLE }
        scene.roots = intArrayOf(field.id)
        scene.editableIds.add(field.id)
        fields.sync(darkMode = false)
        val ground = fields.bindings.getValue(field.id).view.background as GradientDrawable
        // The renderer draws the page only while choosing which view paints the field.
        ReflectionHelpers.setField(scene.uniform, "draws", true)
        fields.showBoxes()
        assertEquals(0xFFF1F5F9.toInt() to 255, ground.color!!.defaultColor to ground.alpha)
        ReflectionHelpers.setField(scene.uniform, "draws", false)
        fields.showBoxes()
        assertEquals(0, ground.alpha)
    }

    /** The box of an editor covers what only the canvas paints, such as a border on one side. */
    @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun anEditorShowsItsBoxOnlyOverAnother() {
        page.addView(canvas)
        activity.setContentView(page)
        // The newer view is the upper one, whatever its id.
        val first = whiteField(3)
        val second = whiteField(1, left = 50f)
        fun check(what: String, vararg shown: Int, change: () -> Unit) {
            change()
            fields.showBoxes()
            assertEquals(what, shown.toList(), listOf(first, second).map { it.background.alpha })
        }
        fun mirror(field: ExactFieldHost.ExactEditText) {
            field.fieldScale = -1f
            field.fieldScaleY = -1f
            field.applyFieldScale()
        }
        check("Over the first", 0, 255) {}
        val place = second.layoutParams as FrameLayout.LayoutParams
        check("It touches the first, and rounding makes them share a line", 0, 0) { place.topMargin = 39 }
        check("Two lines over the first", 0, 255) { place.topMargin = 38 }
        check("Beside the first, which is mirrored", 0, 0) { place.topMargin = 0; mirror(first) }
        check("Both mirrored", 0, 255) { mirror(second) }
        check("The canvas draws the first in its scroller", 0, 0) { page.assignPort(first, 7) }
        shadowOf(canvas).clearWasInvalidated()
        check("Both in the scroller", 0, 255) { page.assignPort(second, 7) }
        assertTrue("The canvas draws the new background", shadowOf(canvas).wasInvalidated())
        shadowOf(canvas).clearWasInvalidated()
        fields.showBoxes()
        assertFalse("The background stayed the same", shadowOf(canvas).wasInvalidated())
        check("The scroller draws the first last", 255, 0) {
            page.assignPort(first, 0)
            page.assignPort(first, 7)
        }
        check("The second is in a closed section", 0, 0) { second.visibility = View.GONE }
    }

    /** The editors of a page that goes back leave their scroller and move with the page. */
    @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun anEditorHidesTheTextThatItsPageMovesItOver() {
        page.addView(canvas)
        activity.setContentView(page)
        whiteField(1)
        val goes = whiteField(2, left = 300f)
        page.assignPort(goes, 7)
        val half = ExactPredictiveBack.StackFrame(
            outgoingTxPx = 0f, outgoingTyPx = 0f, outgoingScale = 0.5f, pivotXPx = 0f, pivotYPx = 0f,
            cornerRadiusPx = 0f, scrimAlpha = 0f, borderAlpha = 0f, incomingTxPx = 0f, incomingScale = 1f,
        )
        for ((frame, shown) in listOf(null to 0, half to 255, null to 0)) {
            fields.applyPredictiveBackTransform(frame, goes.binding!!.id, 0f, 0f)
            assertEquals("$frame", shown, goes.background.alpha)
        }
    }

    /** A prompt shows the fields of a dialog alone, without the canvas. */
    @Test fun aFieldWithoutACanvasPaintsItself() {
        val dialog = node(1, 0, KIND_BOX)
        val name = node(2, dialog.id, KIND_FIELD).apply { flags = FLAG_EDITABLE or FLAG_FIELD_BARE; bgColor = 0x33FF0000 }
        dialog.children = intArrayOf(name.id)
        scene.roots = intArrayOf(dialog.id)
        scene.editableIds.add(name.id)
        val prompt = ExactFieldHost(
            activity, activity.packageName, page, scene, null, onDispatchText = { _, _, _, _, _, _ -> },
            onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
        )
        prompt.syncPromptDialogFields(dialog.id, darkMode = false)
        val ground = prompt.bindings.getValue(name.id).view.background as GradientDrawable
        assertEquals(name.bgColor to 255, ground.color!!.defaultColor to ground.alpha)
    }

    @Test fun aFieldThatOpacityHidesKeepsTheKeyboard() {
        val box = node(1, 0, KIND_BOX)
        val name = node(2, box.id, KIND_FIELD)
        box.children = intArrayOf(name.id)
        scene.roots = intArrayOf(box.id)
        scene.editableIds.add(name.id)
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        fun sync() = fields.sync(darkMode = false).let { fields.bindings.getValue(name.id) }

        name.opacity = 0f
        val binding = sync()
        assertEquals(0f, binding.view.alpha, 0f)
        assertTrue(binding.view.requestFocus())
        val tap = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 20f, 20f, 0)
        assertFalse("A tap reaches a field nobody can see", binding.acceptDown(tap))

        // The boxes around a field fade it too.
        name.opacity = 0.5f
        box.opacity = 0.5f
        assertSame(binding, sync())
        assertEquals(0.25f, binding.view.alpha, 0f)
        assertTrue(binding.view.isFocused)
        assertTrue(binding.acceptDown(tap))

        box.opacity = 0f
        assertEquals(0f, sync().view.alpha, 0f)
        assertTrue(binding.view.isFocused)
        images.shutdown()
        controller.pause().stop().destroy()
    }
}
