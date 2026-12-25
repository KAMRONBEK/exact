package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.RenderNode
import android.view.ViewGroup
import android.widget.FrameLayout
import exact.android.NativeViewHostTest.addNode
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** A native view keeps showing while its scroller stretches past the end of its content. */
internal object NativeStretchTest {
    private const val VIEW = 0xFF123456.toInt()
    private const val BORDER = 0xFF654321.toInt()
    private const val W = 300f
    private const val H = 200f

    private class HardwareCanvas : Canvas() {
        val layers = ArrayList<Canvas>()
        override fun isHardwareAccelerated() = true
        override fun drawRenderNode(node: RenderNode) {
            layers.add(node.recorded)
        }
    }

    private class Tile(context: Context) : ViewGroup(context) {
        override fun onDraw(canvas: Canvas) =
            canvas.drawRect(0f, 0f, 100f, 40f, Paint().apply { color = VIEW })
    }

    private class Tiles(context: ExactModuleContext, app: Context) : ExactModule(context) {
        private fun tile(app: Context, events: ExactNativeEvents) = object : ExactNativeInstance(events) {
            override val view = Tile(app)
            override fun setProps(props: Map<String, String>) {}
        }

        override val views = mapOf(
            "tile" to ExactNativeFactory.of<Tiles> { _, _, events -> tile(app, events) },
            "surface-tile" to ExactNativeFactory.of<Tiles>(separateSurface = true) { _, _, events -> tile(app, events) },
        )
    }

    /** A list 2 that shows the native view 3, a list 4 without one, and maybe a view 5 that is drawn later, at [over]. */
    private class Page(tag: String, opacity: Float = 1f, over: Float? = null, height: Float = H) {
        val context = Context().apply { resources.displayMetrics.density = 1f }
        private val root = FrameLayout(context)
        val canvasView = ExactCanvasView(context).apply { setSizeForTest(W.toInt(), H.toInt()) }
        private val scene = SceneState()
        private val host: ExactNativeViewHost

        init {
            root.addView(canvasView)
            val views = if (over == null) intArrayOf(3) else intArrayOf(5, 3)
            addNode(scene, 1, w = W, h = H, children = if (over == null) intArrayOf(2, 4) else intArrayOf(2, 4, 5))
            addNode(scene, 2, parentId = 1, w = W, h = height, opacity = opacity, flags = FLAG_SCROLLS, children = intArrayOf(3))
            addNode(scene, 3, parentId = 2, kind = KIND_NATIVE_VIEW, w = 100f, h = 40f, opacity = opacity).apply {
                if (over == null) {
                    radiusTL = 8f
                    radiusTR = 8f
                    radiusBL = 8f
                    radiusBR = 8f
                }
                borderTop = 2f
                borderColorTop = BORDER
            }
            addNode(scene, 4, parentId = 1, w = W, h = H, flags = FLAG_SCROLLS)
            if (over != null) addNode(scene, 5, parentId = 1, kind = KIND_NATIVE_VIEW, x = 50f, y = over, w = 100f, h = 40f)
            scene.roots = intArrayOf(1)
            scene.nativeViewIds = views.toHashSet()
            scene.nativeViewLayoutSeq++
            scene.nativeViewTopologySeq++
            host = ExactNativeViewHost(
                context = context, packageName = "dev.exact.test", rootLayout = root, scene = scene,
                canvasView = canvasView, onNativeEvent = { _, _, _, _, _ -> },
                moduleFactory = { Tiles(it, context) },
                moduleContext = ExactModuleContext(
                    androidContext = context, postDelayedHook = { _, _ -> }, removeCallbacksHook = {},
                    scheduleFrameHook = {}, cancelFrameHook = {}, postMainHook = { it() },
                ),
            )
            host.applyTail(mount(views, tag), deltaWhole = true)
            host.sync(failClosed = true)
        }

        private fun mount(ids: IntArray, tag: String): ByteBuffer =
            ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN).apply {
                putInt(NATIVE_VIEW_TAIL_MAGIC).put(1.toByte()).putInt(0).putInt(ids.size)
                for (id in ids) putInt(id).putInt(tag.length).put(tag.toByteArray()).putInt(2).put("{}".toByteArray())
                flip()
            }

        /** Whether the view draws behind the canvas, where a hole shows it. */
        fun showsBehind(): Boolean {
            val viewports = (0 until root.childCount).map(root::getChildAt).filterIsInstance<NativeViewport>()
            val viewport = viewports.minBy { it.z }
            if (!viewport.clipToOutline) return true
            val outline = Outline().also { viewport.outlineProvider.getOutline(viewport, it) }
            return outline.right > 0 && outline.bottom > 0
        }

        /** Whether the widget stays, at rest, while its list is pressed and fades. */
        fun staysAtRest(): Boolean {
            canvasView.pressed = mapOf(2 to GestureController.TransformState().apply { scale = 0.9f })
            canvasView.samples = mapOf(2 to GestureController.TransformState().apply { opacityOverride = 0.5f })
            scene.nativeViewLayoutSeq++
            host.sync(failClosed = true)
            val viewport = root.getChildAt(0) as NativeViewport
            return viewport.scaleX == 1f && viewport.container.alpha == 1f && viewport.container.getChildAt(0) is Tile
        }

        /** Whether the last frame asked for another. */
        var more = false
            private set

        /** Draw the list as the canvas does. Whether the view asked for a hole, and in which canvas. */
        fun draw(canvas: Canvas): Pair<Boolean, Canvas> {
            lateinit var drawn: Pair<Boolean, Canvas>
            more = canvasView.edges.draw(canvas, 2, W, H) { target ->
                val hole = canvasView.nativeViewPunchClipOut!!(target, 3, 1f, 100f, 40f)
                drawn = (hole != ExactCanvasView.PUNCH_SKIP_HIDDEN) to target
            }
            return drawn
        }

        /** The views that get a hole before the layer of the translucent box [id] opens. */
        fun holes(id: Int): List<Int> = buildList {
            val punch = canvasView.edges.holes(scene, 2) { _, node, _, _ -> add(node.id) }
            host.punchNativeViewDescendants(Canvas(), scene.nodes.getValue(id), W, H, 1f, H, 0, { null }, punch)
        }
    }

    fun runAll() = SdkLevel.at(31) {
        val page = Page("tile", opacity = 0.5f)
        val rest = HardwareCanvas()
        check(page.draw(rest) == (true to rest) && page.showsBehind()) { "a view at rest shows through a hole" }
        check(page.holes(1) == listOf(3) && page.holes(2) == listOf(3)) { "a translucent box at rest" }

        page.context.edgeStretched = true
        check(page.holes(1).isEmpty() && page.holes(2).isEmpty()) { "a stretched view needs no hole in a translucent box" }
        val screen = HardwareCanvas()
        val (hole, layer) = page.draw(screen)
        check(!hole && screen.layers == listOf(layer)) { "a hole in the stretched content would show the page" }
        val alpha = layer.ops.indexOfFirst { it.op == "saveLayerAlpha" && it.alpha == 128 && it.r == 100f && it.b == 40f }
        val clip = layer.ops.indexOfFirst { it.op == "clipPath" && it.r == 100f && it.b == 40f }
        val view = layer.ops.indexOfFirst { it.op == "drawRect" && it.color == VIEW }
        val border = layer.ops.indexOfFirst { it.color == BORDER }
        check(alpha in 0 until clip && clip < view && view < border) {
            "the stretched content draws the view as it is shown: ${layer.ops}"
        }
        check(!page.showsBehind()) { "a view drawn in the stretched content does not show behind the canvas too" }

        page.context.edgeSettles = true
        check(!page.draw(HardwareCanvas()).first && page.more) { "the last frame of the stretch asks for one more" }
        check(page.draw(rest).first && page.showsBehind()) { "the view shows through its hole again after the stretch" }

        val square = Page("tile", over = 32f, height = 30f).apply { context.edgeStretched = true }
        check(square.draw(HardwareCanvas()).second.ops.any { it.op == "clipRect" && it.r == 100f && it.b == 40f }) {
            "a view does not draw outside its box, and one below the list does not keep it still"
        }

        check(Page("surface-tile").staysAtRest()) { "a press or a fade replaced a view with a surface of its own" }
        check(!Page("tile").staysAtRest()) { "a view that the canvas shows follows the press" }
        staysStill(Page("surface-tile"), "a view with a surface of its own")
        staysStill(Page("tile", over = 0f), "a view that shows through another above the list")
    }

    /** [page] pulls the list of a view that must stay behind the canvas. Its other list still stretches. */
    private fun staysStill(page: Page, what: String) {
        page.context.edgeStretched = true
        val other = HardwareCanvas()
        page.canvasView.edges.draw(other, 4, W, H) {}
        check(other.layers.size == 1) { "$what keeps only its own list still" }
        val still = HardwareCanvas()
        check(page.draw(still) == (true to still) && still.layers.isEmpty()) { "$what shows through a hole" }
        check(page.showsBehind()) { "$what stays behind the canvas" }
        check(!page.canvasView.edges.active) { "$what: the pull has nothing left to draw" }
    }
}
