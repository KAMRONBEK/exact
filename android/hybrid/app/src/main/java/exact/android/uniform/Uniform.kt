package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.fonts.Font
import android.hardware.HardwareBuffer
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Surface
import android.view.SurfaceHolder
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import exact.android.images.ImageStore
import java.io.File
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.roundToInt

internal const val UNIFORM = true
private const val REST_MS = 1000L
/** How long the host still draws a page that the renderer has begun to draw, if that makes pictures for it. */
private const val LACKS_MS = 500L

/** How often the pixels of pictures are let go while pages are drawn. A scroll brings many, and each is a megabyte. */
private const val PIXELS_MS = 250L
/** The most device pixels that the picture of a control that moves has, as that is drawn and copied for each refresh. */
private const val LARGE = 1 shl 18

internal object DecoderNative {
    /** Whether the renderer's library is here, which has these. */
    @Volatile var isHere = false

    /**
     * Opens a picture, and reads its width and height, its type and whether it is opaque. It is [bytes], or what [file] has,
     * a descriptor that this closes. 0 if only Java's decoder can read it.
     */
    @JvmStatic external fun open(bytes: ByteArray?, file: Int, read: IntArray): Long
    /** The width and the height with only each [sample]th row and column. */
    @JvmStatic external fun sampled(opened: Long, sample: Int): Long
    /** Writes the picture into [bitmap], if there is one, and closes the file. */
    @JvmStatic external fun decode(opened: Long, bitmap: Bitmap?): Boolean
}

internal object UniformNative {
    init {
        System.loadLibrary("exact_uniform")
    }

    @JvmStatic external fun apply(): Long
    @JvmStatic external fun prepare(cache: String)
    @JvmStatic external fun compiled(view: Long): Boolean
    @JvmStatic external fun open(cache: String, density: Float, dark: Boolean, palette: IntArray?): Long
    @JvmStatic external fun close(view: Long)
    @JvmStatic external fun end(view: Long, top: Int)
    @JvmStatic external fun colours(view: Long, palette: IntArray)
    @JvmStatic external fun drawings(view: Long, catalogue: ByteArray)
    @JvmStatic external fun picture(view: Long, source: String, bitmap: Bitmap)
    @JvmStatic external fun forget(view: Long, source: String)
    @JvmStatic external fun looks(view: Long, looks: IntArray)
    @JvmStatic external fun fields(view: Long, nodes: IntArray)
    @JvmStatic external fun lacks(view: Long, node: Int): Boolean
    @JvmStatic external fun field(view: Long, node: Int, bitmap: Bitmap, moves: Boolean)
    @JvmStatic external fun controls(view: Long): IntArray
    @JvmStatic external fun face(view: Long, revision: Long): String?
    @JvmStatic external fun font(view: Long, face: String, file: ByteBuffer?, index: Int, axes: String)
    /** Drops the pixels of a picture, and says if no thread reads them. [missing] names it when they are wanted again. */
    @JvmStatic external fun drop(view: Long, source: String): Boolean
    @JvmStatic external fun wanted(view: Long): String?
    @JvmStatic external fun letter(view: Long, bitmap: Bitmap, edges: FloatArray)
    @JvmStatic external fun edges(view: Long, edges: FloatArray)
    @JvmStatic external fun scroll(view: Long, node: Int, x: Float, y: Float)
    @JvmStatic external fun place(view: Long, revision: Long, boxes: IntArray)
    @JvmStatic external fun course(view: Long, now: Long, still: Boolean)
    @JvmStatic external fun refresh(
        view: Long, top: Int, revision: Long, width: Int, height: Int, scale: Float, dark: Boolean, ground: Int,
        moves: IntArray,
    ): Int
    @JvmStatic external fun window(view: Long, surface: Surface?)
    @JvmStatic external fun whole(
        view: Long, revision: Long, width: Int, height: Int, scale: Float, dark: Boolean, ground: Int, moves: IntArray,
        pulled: Int, x: Float, y: Float, due: Long, by: Long, refresh: Long, preview: IntArray,
    ): Int
    @JvmStatic external fun rest(view: Long): Boolean
    @JvmStatic external fun letGo(view: Long): String?
    @JvmStatic external fun missing(view: Long): String?
    @JvmStatic external fun still(view: Long, node: Int, width: Int, height: Int): Boolean
    @JvmStatic external fun keep(view: Long, node: Int): Boolean
    @JvmStatic external fun shown(view: Long, node: Int, into: IntArray): Int
    @JvmStatic external fun gone(view: Long): IntArray
    @JvmStatic external fun tile(view: Long, texture: Int): HardwareBuffer?
}

internal object UniformScenes {
    @JvmStatic external fun join(session: Long, view: Long, apply: Long)
    @JvmStatic external fun file(face: Int): ByteBuffer
}

/** The bundled font that layout measured with, for what Android draws itself. */
internal fun bundledFont(face: Int, size: Float): Font = Font.Builder(UniformScenes.file(face))
    .setFontVariationSettings("'wght' ${face and 0xffff}, 'opsz' $size").build()

internal fun uniformPage() = UniformPage()

/** Stands for the pixels that the renderer has and the store of pictures let go of. */
internal val GIVEN: Bitmap = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)

/** A layer of tiles that the scroller [node] moves, or that none does, for 0. Or a box that moves, which is [node]. */
private class Item(val at: Int, val node: Int, val moves: Boolean)

/** A scroller. The layers that show it move with [mover]. [left] and [top] are its own, and [cut] says what shows. */
private class Port(val node: Int, val mover: Int, val left: Float, val top: Float, val cut: Int)

/** What the library says that a surface shows: whole numbers, and floats by their bits. A scroll reads it each frame. */
private class Shown {
    private var from = IntArray(128)
    var at = 0
    var left = 0f
    var top = 0f
    val ports = ArrayList<Port>()
    /** The lowest first. */
    val items = ArrayList<Item>()
    private val moving = ArrayList<Item>()
    /** The number of the frame that this was read for last. */
    var frame = 0L

    fun read(view: Long, node: Int) {
        var size = UniformNative.shown(view, node, from)
        if (size > from.size) {
            from = IntArray(size * 2)
            size = UniformNative.shown(view, node, from)
        }
        at = 0
        left = float()
        top = float()
        ports.clear()
        repeat(int()) {
            ports.add(Port(int(), int(), float(), float(), at))
            skipCut()
        }
        items.clear()
        moving.clear()
        repeat(int()) {
            moving.add(Item(at, int(), true))
            at += 2
            skipCut()
        }
        var under = 0
        while (at < size) {
            val start = at
            val over = int()
            while (under < over) items.add(moving[under++])
            val mover = int()
            at += 2
            skipCut()
            val count = int()
            at += count * 6
            items.add(Item(start, mover, false))
        }
        while (under < moving.size) items.add(moving[under++])
    }

    fun int() = from[at++]
    fun float() = Float.fromBits(int())

    /** Cuts what is drawn next. */
    fun cut(canvas: Canvas, path: Path) {
        canvas.clipRect(int(), int(), int(), int())
        if (round(path)) canvas.clipPath(path)
    }

    /** Keeps what is drawn next out of what the cut leaves. */
    fun cutOut(canvas: Canvas, path: Path) {
        val whole = Rect(int(), int(), int(), int())
        if (round(path)) {
            path.op(Path().apply { addRect(RectF(whole), Path.Direction.CW) }, Path.Op.INTERSECT)
            canvas.clipOutPath(path)
        } else {
            canvas.clipOutRect(whole)
        }
    }

    private fun round(path: Path): Boolean {
        if (int() == 0) return false
        val (left, top, right) = Triple(float(), float(), float())
        val bottom = float()
        path.rewind()
        path.addRoundRect(left, top, right, bottom, FloatArray(8) { float() }, Path.Direction.CW)
        return true
    }

    fun skipCut() {
        at += 4
        if (int() == 1) at += 12
    }
}

/** A session's page, dialogs and sheets as the uniform renderer draws them (LLP 1172.023.007). */
internal class UniformPage {
    @Volatile private var view = 0L
    private var opened = false
    /** The palette that the renderer has. */
    private var coloured: IntArray? = null
    /** The tiles that are shown or can be shown again, by their textures. */
    private val tiles = HashMap<Int, Bitmap>()
    /** What the last refresh shows of the page for 0 and of each dialog or sheet, and of the boxes that move in it. */
    private val shows = HashMap<Int, HashMap<Int, Shown>>()
    /** The page and the dialogs whose views [begin] has taken. */
    private val begun = HashSet<Int>()
    private var page: ExactCanvasView? = null
    /** What shows whole frames of the page, its surface, and whether the renderer has that. */
    private var screen: UniformScreen? = null
    private var window: SurfaceHolder? = null
    private var windowed = false
    /** Those whose pixels go when no image fades to them any more. */
    private val fading = ArrayList<String>()
    private val known = KnownPictures { url ->
        UniformNative.forget(view, url)
        // The store may have dropped the pixels, which the renderer had. Now nothing has them.
        images?.takeBack(url)
    }
    /** The revision of the scene whose pictures were given, unless one has arrived since. */
    private var looked = -1L
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val whole = Rect()
    private val round = Path()
    private val matrix = Matrix()
    private val numbers = FloatArray(9)
    /** The boxes that [moves] gives. */
    private val ids = LinkedHashSet<Int>()
    /** Those of them that are where the scene has them, so that the host does nothing to them. */
    private val still = HashSet<Int>()
    /** Those of them that the host blurs the page behind. */
    private val blurred = HashSet<Int>()
    /** How many others of them a whole frame can show. */
    private var slid = 0
    /** What the renderer has of what a pointer changes in the page, for 0, and in each dialog or sheet. */
    private val looks = HashMap<Int, IntArray>()

    /** Whether words are black or white. */
    private var contrasts = false
    private val controls = ControlPictures()
    /** A page that whole frames show after it has left the scene, or 0. */
    private var left = 0
    /** How both pages of a Back show in this whole frame, and did while the finger had them. */
    private var cards: IntArray? = null
    private var held: IntArray? = null
    /** The boxes that the renderer has between two layouts. */
    private var placed = emptySet<Int>()
    /** Whether what is painted now can show aslant. */
    private var turned = false
    /** The canvas of the page or dialog that is drawn now. Any other is recorded, and shown elsewhere. */
    private var direct: Canvas? = null
    private val main = Handler(Looper.getMainLooper())
    private var images: ImageStore? = null
    /** When a page or dialog was drawn last. */
    private var drawn = 0L
    /** When [givePixels] ran last. */
    private var gave = 0L
    /** Whether [rest] is to run. */
    private var rests = false
    /** The number of the last frame that was drawn. */
    private var frame = 0L
    /**
     * Lets go of what is only for the next frames, once nothing is drawn for a while. So do the pictures that all is
     * made of, as one that moves takes many sizes.
     */
    private val rest = object : Runnable {
        override fun run() {
            val wait = drawn + REST_MS - SystemClock.uptimeMillis()
            rests = wait > 0 && view != 0L && main.postDelayed(this, wait)
            if (rests || view == 0L) return
            val covered = UniformNative.rest(view)
            letGo()
            givePixels(drawn)
            images?.rest()
            screen?.fields?.rest()
            controls.rest()
            page?.fieldHost?.settle()
            if (hosts) letHostGo() else if (covered) screen?.freeWindow()
        }
    }

    private var early: Thread? = null

    /** Whether the renderer draws the page. The host does where it cannot. */
    var draws = false
        private set
    /** Whether the renderer could take the page from the host, as it has its shaders. Null until that is known. */
    private var canDraw: Boolean? = null
    /** Until when the host draws a page that the renderer has no pictures for yet, or 0. */
    private var lacks = 0L
    /** Whether the host still holds the pictures that it drew before the renderer did. */
    private var hosts = false
    /** What the host draws until the renderer does: the page and what is open over it. */
    private val hosted = LinkedHashSet<ExactCanvasView>()
    /** The revision that the host was last asked about, and whether it draws that as the renderer does. */
    private var asked = -1L
    private var same = true

    /** Loads the library and opens the GPU while the session starts. The compiled shaders are kept in `cache`. */
    fun prepare(cache: File) {
        early = thread(name = "uniform start") {
            val shaders = shaders(cache)
            // Android loads one library at a time, and the host draws first then, which needs the engine's.
            if (!shaders.exists()) Native.ensureLoaded()
            UniformNative.prepare(shaders.path)
        }
    }

    private fun shaders(cache: File) = File(cache, "uniform.pipelines")

    /** Takes the scenes of a session, before it gives the first, which is most likely to show like this. */
    fun join(session: Long, cache: File, density: Float, dark: Boolean, palette: IntArray?) {
        early?.join()
        val shaders = shaders(cache)
        val compiles = !shaders.exists()
        val opened = UniformNative.open(shaders.path, density, dark, palette)
        if (opened != 0L) UniformScenes.join(session, opened, UniformNative.apply())
        coloured = palette
        view = opened
        DecoderNative.isHere = opened != 0L
        draws = opened != 0L && !compiles
        if (opened != 0L && compiles) thread(name = "uniform compiles") {
            val can = UniformNative.compiled(opened)
            main.post {
                canDraw = can
                if (can) begins.run() else {
                    // The host takes back a page that waited for this.
                    if (draws) page?.let(hosted::add)
                    shows.clear()
                    screen?.leave()
                    turn(false)
                }
            }
        }
    }

    private val first = FirstPage()

    /** Has the renderer draw the page once it can take it from the host. */
    private val begins = object : Runnable {
        override fun run() {
            // The first page runs this again.
            if (drawn == 0L || view == 0L || draws) return
            val now = SystemClock.uptimeMillis()
            val wait = first.wait(now, drawn, page?.isScrolling == true)
            if (wait > 0) {
                // So that the renderer's first frame has no more than the last of a long scroll to read.
                page?.scene?.let { giveFonts(it.tier2.renderer, it.revision) }
                main.postDelayed(this, wait)
                return
            }
            turn(true)
        }
    }

    /** Has the renderer draw what the host drew, or the host what the renderer could not. One of them can be drawn `now`. */
    private fun turn(renders: Boolean, now: ExactCanvasView? = null) {
        draws = renders
        if (renders && drawn != 0L) lacks = SystemClock.uptimeMillis() + LACKS_MS
        for (host in hosted) {
            host.fieldHost?.showBoxes()
            if (host !== now) host.invalidate()
        }
        hosted.clear()
    }

    /**
     * Whether the host draws a frame that the renderer does not draw yet. A first page that it draws differently waits for
     * the renderer. A later one waits no longer than the shaders take, as a page that has shown would be gone until then.
     */
    private fun hostDraws(host: ExactCanvasView): Boolean {
        if (view == 0L || canDraw == false || host.scene.revision == 0L) return true
        if (asked != host.scene.revision) {
            asked = host.scene.revision
            same = host.scene.looksTheSame()
        }
        hosted += host
        if (!same && (drawn == 0L || canDraw == true)) return false
        if (drawn == 0L && canDraw == true) main.post(begins)
        drawn = SystemClock.uptimeMillis()
        return true
    }

    /** Whether the host draws this frame, as the renderer has just begun and still makes pictures for it. */
    private fun lacks(host: ExactCanvasView, canvas: Canvas, news: Int): Boolean {
        if (lacks == 0L) return false
        if (news and 1 == 0 || SystemClock.uptimeMillis() > lacks) {
            lacks = 0
            hosts = true
            return false
        }
        host.postInvalidateOnAnimation()
        screen?.fill(canvas)
        return true
    }

    /**
     * Frees the pictures of the page that the host drew, and then what else a page at rest does without. Its shaders and
     * recordings hold the pictures until they are collected, and the garbage collector does not count that memory.
     */
    private fun letHostGo() {
        hosts = false
        for (node in page?.scene?.nodes?.values.orEmpty()) node.forgetPictures()
        thread(name = "uniform frees") {
            Runtime.getRuntime().gc()
            main.post(rest)
        }
    }

    /** The host has a picture that it did not have before. */
    fun pictureArrived() {
        looked = -1
    }

    /** The system is short of memory. */
    fun trim() {
        if (view != 0L) known.trim()
    }

    /** Ends all of it, once the session is gone. */
    fun close() {
        main.post {
            val open = view
            view = 0
            draws = false
            hosted.clear()
            if (open != 0L) UniformNative.close(open)
        }
    }

    /** Draws what the host shows over `ground`, or says that it cannot. */
    fun draw(host: ExactCanvasView, canvas: Canvas, ground: Int): Boolean {
        // Earlier versions do not say. Android draws each window again when the setting changes.
        if (Build.VERSION.SDK_INT >= 36 && view != 0L) {
            val now = host.context.getSystemService(AccessibilityManager::class.java)?.isHighContrastTextEnabled == true
            if (now != contrasts) {
                contrasts = now
                giveLooks()
                screen?.fields?.forget(view)
                redraws(host)
            }
        }
        val screen = screen?.takeIf { host === page }
        if (screen?.covers(canvas) == true) return true
        if (!draws && !hostDraws(host)) turn(true, host)
        if (!draws) {
            screen?.fill(canvas)
            return false
        }
        val scene = host.scene
        for (id in scene.scrollableIds) {
            val node = scene.nodeById(id) ?: continue
            UniformNative.scroll(view, id, scene.shownScrollX(node), scene.shownScrollY(node))
        }
        if (!opened) {
            opened = true
            // An app without vector drawings has no such file.
            val drawings = runCatching { host.context.releaseFiles().open("vectors.bin").use { it.readBytes() } }
            drawings.getOrNull()?.let { UniformNative.drawings(view, it) }
        }
        val palette: IntArray? = host.themeState.roles
        if (palette != null && palette !== coloured) UniformNative.colours(view, palette)
        coloured = palette
        val fonts = scene.tier2.renderer
        giveFonts(fonts, scene.revision)
        // A picture of what is zoomed is asked for as it is drawn.
        if (looked != scene.revision || SCROLL_ZOOM) givePictures(host)
        looked = scene.revision
        val density = host.resources.displayMetrics.density
        giveLetters(host, fonts, density)
        val top = host.renderRootOverride
        if (begun.add(top)) begin(host, top)
        if (KEYBOARD_MOTION) place(scene)
        val isWhole = screen?.takes(canvas) == true
        val moves = moves(host, isWhole)
        if (HOVER_LOOK) giveLooks(host, top)
        controls.renew(host, view, ids, isWhole && ids.size == still.size + slid)
        if (BOUND_DASHES) {
            val still = MOTION_TRANSACTION && scene.still || !ValueAnimator.areAnimatorsEnabled()
            UniformNative.course(view, SystemClock.uptimeMillis(), still)
        }
        if (isWhole) whole(host, canvas, ground, density, moves)?.let { return it }
        if (top == 0) held = null
        val news = withControls(host) {
            UniformNative.refresh(view, top, scene.revision, host.width, host.height, density, host.isDarkMode, ground, moves)
        }
        if (lacks(host, canvas, news)) return false
        after(host, news)
        val shown = shows.getOrPut(top) { HashMap() }
        frame++
        if (collect(top, shown) < shown.size) shown.values.removeAll { it.frame != frame }
        if (ground != 0) canvas.drawColor(ground) else screen?.fill(canvas)
        direct = canvas
        paint(host, canvas, shown.getValue(top))
        if (EXIT_MOTION) scene.exits.drawOver(host, canvas)
        direct = null
        return true
    }

    /**
     * Has whole frames show a page after it has left the scene. False if they do not show it now, or something that
     * goes on will end them.
     */
    fun keeps(host: ExactCanvasView, page: Int): Boolean {
        val keeps = shows(host) && screen?.isPlain() == true && UniformNative.keep(view, page)
        left = if (keeps) page else 0
        return keeps
    }

    /**
     * Where both pages are if each only slides and fades while the other does not show, and whole frames have both. A
     * page that has left the scene is in a recording of the host's unless they [keeps] it.
     */
    fun slide(host: ExactCanvasView): ExactPredictiveBack.StackFrame? {
        val back = host.predictiveBack
        return when {
            back == null || back.slidesOver -> null
            back.sliding -> if (back.outgoingNodeId == 0 && left == 0) null else host.currentPredictiveBackFrame()?.takeIf { !it.plays }
            back.holdsStill -> ExactPredictiveBack.STILL
            else -> null
        }
    }

    /** Whether whole frames can show what Back does now. */
    fun previews(host: ExactCanvasView) = slide(host) != null || host.backCards(held) != null

    /** Takes the canvas of the page, and puts the view that shows whole frames beneath it, unless a game is there. */
    fun beneath(host: ExactCanvasView, parent: ViewGroup) {
        page = host
        if (host.passThroughUnclaimedTouches) return
        val made = UniformScreen(host)
        made.take = { surface ->
            window = surface
            windowed = false
            if (view != 0L && surface == null) UniformNative.window(view, null)
        }
        made.open(parent)
        screen = made
    }

    /** Whether whole frames show the page, with the text fields in its scrollers. */
    fun shows(host: ExactCanvasView?) = host != null && host === page && screen?.shows == true

    /** Asks for a frame of the page, if whole frames show it. */
    fun redraws(host: ExactCanvasView): Boolean {
        val screen = screen?.takeIf { it.shows && host === page } ?: return false
        screen.request()
        return true
    }

    /** Shows the page as a whole frame. False if the host draws this one, and null if the page is to be in parts. */
    private fun whole(host: ExactCanvasView, canvas: Canvas, ground: Int, density: Float, moves: IntArray): Boolean? {
        val screen = screen ?: return null
        // While the splash screen goes, the window has a background of its own, which this is beneath.
        val colour = if (ground == 0) host.themeState.surfaceArgb(host.isDarkMode) else ground
        if (!windowed) UniformNative.window(view, window?.surface)
        windowed = true
        screen.fields.give(view)
        val pulled = if (host.edges.active) host.activeScrollId else 0
        if (pulled != 0) screen.pull(pulled)
        val isSlid = ids.size == still.size + slid
        val news = if (!isSlid) -1 else withControls(host) {
            UniformNative.whole(
                view, host.scene.revision, host.width, host.height, density, host.isDarkMode, colour, moves,
                pulled, screen.pulledX, screen.pulledY, if (screen.shows) screen.due else 0, screen.by, screen.refresh,
                cards ?: SceneNode.EMPTY_INTS,
            )
        }
        if (news < 0) {
            val drew = screen.shows
            if (isSlid) screen.refused() else screen.leave()
            // The window draws the page then.
            return if (drew) true else null
        }
        // It is beneath the window, which the host draws over it.
        if (lacks(host, canvas, news)) return false
        screen.show()
        if (cards == null || host.predictiveBack?.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT) held = cards
        after(host, news)
        return true
    }

    /** Draws a frame, and draws it once more if controls came into sight that the renderer had no picture of. */
    private inline fun withControls(host: ExactCanvasView, frame: () -> Int): Int {
        val news = frame()
        if (news < 0 || news and 8 == 0) return news
        controls.give(host, view)
        return frame()
    }

    /** Does what a frame asks for. */
    private fun after(host: ExactCanvasView, news: Int) {
        images = host.images
        drawn = SystemClock.uptimeMillis()
        if (!rests) rests = main.postDelayed(rest, REST_MS)
        if (news and (1 or 8) != 0) host.postInvalidateOnAnimation()
        if (news and 2 != 0) askAgain(host)
        if (news and 4 != 0) letGo()
        if (drawn - gave >= PIXELS_MS) givePixels(drawn)
    }

    /** Has the store let go of the pixels that the renderer has made its own pictures of. */
    private fun givePixels(now: Long) {
        gave = now
        val scene = page?.scene
        if (IMAGE_FADES && fading.isNotEmpty()) fading.removeAll { url -> (scene?.fades(url) != true).also { if (it) images?.give(url) } }
        while (true) {
            val url = UniformNative.letGo(view) ?: break
            if (IMAGE_FADES && scene?.fades(url) == true) fading.add(url) else images?.give(url)
        }
    }

    private fun letGo() {
        val gone = UniformNative.gone(view)
        // HWUI keeps the memory of those that it drew until the window's next frame.
        if (gone.isNotEmpty() && screen?.shows == true) page?.redraw()
        for (tile in gone) {
            // Not left to the garbage collector, which does not count the memory of a tile.
            tiles[tile]?.recycle()
            tiles.remove(tile)
        }
    }

    /** Reads what a surface and those of the boxes that move in it show, and returns how many that is. */
    private fun collect(node: Int, into: HashMap<Int, Shown>): Int {
        val shown = into.getOrPut(node) { Shown() }
        shown.read(view, node)
        shown.frame = frame
        var count = 1
        for (item in shown.items) if (item.moves) count += collect(item.node, into)
        return count
    }

    /**
     * Draws what is in a box that moves, that leaves or whose picture is shared, from its left top, in the place of the
     * host. The host has put the box in its place, turned and scaled it.
     */
    fun body(host: ExactCanvasView, canvas: Canvas, node: SceneNode, width: Float, height: Float): Boolean {
        if (IMAGE_FADES && host.scene.showsStandIn(node, known::shows)) return false
        // The host draws an app's canvas, and this what is [inside] it.
        if (APP_SURFACES && node.kind == KIND_SURFACE) return false
        // While whole frames show the page there are no tiles to record.
        if (node.isHosts || host.recordsPage && shows(host)) return false
        val leaves = EXIT_MOTION && host.scene.exits.records(node)
        val shares = canvas.isSharePicture
        // The host refuses such a picture.
        if (shares && holdsView(host.scene, node)) return false
        val alone = (leaves || shares) && draws && find(node.id) == null
        if (alone) {
            // A picture can be larger than the screen.
            val (across, down) = if (shares) canvas.width to canvas.height else host.width to host.height
            if (UniformNative.still(view, node.id, across, down)) {
                controls.give(host, view)
                UniformNative.still(view, node.id, across, down)
            }
            shows[node.id] = HashMap<Int, Shown>().also { collect(node.id, it) }
        }
        val shown = find(node.id) ?: return false
        if (alone) shows.remove(node.id)
        val opacity = if (leaves) 1f else host.gestureTransform(node.id).opacityOr(node.opacity)
        if (opacity <= 0f) return true
        val save = canvas.save()
        if (opacity < 0.999f) canvas.saveLayerAlpha(null, (opacity * 255f).roundToInt())
        if (MATERIAL_BACKDROPS && node.id in blurred) host.primitives.drawColour(canvas, node, width, height, node.isRound)
        content(host, canvas, node, shown)
        canvas.restoreToCount(save)
        return true
    }

    /** Draws what is in an app's canvas, over what the host has drawn of it. */
    fun inside(host: ExactCanvasView, canvas: Canvas, node: SceneNode): Boolean {
        if (node.kind != KIND_SURFACE) return false
        val save = canvas.save()
        content(host, canvas, node, find(node.id) ?: return false)
        canvas.restoreToCount(save)
        return true
    }

    private fun content(host: ExactCanvasView, canvas: Canvas, node: SceneNode, shown: Shown) {
        // The host puts a box on a whole pixel, but not a text.
        val whole = node.kind != KIND_TEXT
        val left = if (whole) shown.left - pastPixel(shown.left) else shown.left
        val top = if (whole) shown.top - pastPixel(shown.top) else shown.top
        // What is selected shows beneath the words. A background of the text would cover it there.
        val covered = TEXT_SELECTION &&
            (node.bgColor != 0 || INLINE_PARAGRAPHS && host.scene.runBackgrounds(node) != null)
        if (TEXT_SELECTION && !covered) host.scene.highlightBox(host, canvas, node)
        canvas.translate(-left, -top)
        paint(host, canvas, shown)
        canvas.translate(left, top)
        if (TEXT_SELECTION && covered) host.scene.highlightBox(host, canvas, node)
    }

    private fun holdsView(scene: SceneState, node: SceneNode): Boolean =
        node.isView || node.children.any { id -> scene.nodeById(id)?.let { holdsView(scene, it) } == true }

    private fun find(node: Int) = shows.values.firstNotNullOfOrNull { it[node] }

    private fun paint(host: ExactCanvasView, canvas: Canvas, shown: Shown) {
        val all = shown.items.indices
        // Each scroller that the host draws something over, by the last item of its content.
        val ends: Map<Int?, List<Port>> = when {
            host.drawsFields(canvas) || PULL_REFRESH && host.scene.refreshes ->
                shown.ports.groupBy { port -> all.lastOrNull { holds(host, shown.items[it], port.mover) } }
            else -> emptyMap()
        }
        val before = turned
        turned = isTurned(host, canvas)
        // The host stretches a scroller that is pulled past its end, until it has gone back.
        val pulled = if (host.edges.active) shown.ports.find { it.node == host.activeScrollId } else null
        val held = if (pulled == null) emptyList() else all.filter { holds(host, shown.items[it], pulled.mover) }
        if (pulled == null || held.isEmpty()) {
            items(host, canvas, shown, all, ends)
        } else {
            val span = held.first()..held.last()
            items(host, canvas, shown, 0 until span.first, ends)
            if (pulled.mover != pulled.node) {
                // Its content is in the tiles of what is around it, which does not stretch.
                val save = canvas.save()
                shown.at = pulled.cut
                shown.cutOut(canvas, round)
                items(host, canvas, shown, span, ends)
                canvas.restoreToCount(save)
            }
            stretch(host, canvas, shown, pulled) {
                turned = isTurned(host, it)
                items(host, it, shown, span, ends, pulled.node)
            }
            turned = isTurned(host, canvas)
            items(host, canvas, shown, span.last + 1..all.last, ends)
        }
        // A scroller can have nothing but fields.
        ends[null]?.forEach { over(host, canvas, shown, it) }
        turned = before
    }

    /** Whether [item] is in the layers that move with a scroller, or in those of what does not scroll, for 0. */
    private fun holds(host: ExactCanvasView, item: Item, mover: Int) =
        if (item.moves) host.scene.isWithin(item.node, mover) else item.node == mover

    /** Draws some of the items, each scroller with what the host has over its content. [pulled] is not cut here. */
    private fun items(
        host: ExactCanvasView, canvas: Canvas, shown: Shown, span: IntRange, ends: Map<Int?, List<Port>>, pulled: Int = -1,
    ) {
        for (index in span) {
            val item = shown.items[index]
            if (item.moves) part(host, canvas, shown, item.at) else layer(canvas, shown, item, item.node != pulled)
            ends[index]?.forEach { over(host, canvas, shown, it, it.node != pulled) }
        }
    }

    /** Draws a scroller as the host stretches it. Its corners stay where they are. */
    private inline fun stretch(
        host: ExactCanvasView, canvas: Canvas, shown: Shown, port: Port, content: (Canvas) -> Unit,
    ) {
        val node = host.scene.nodeById(port.node) ?: return
        val density = host.resources.displayMetrics.density
        val (x, y) = port.left.roundToInt().toFloat() to port.top.roundToInt().toFloat()
        val before = direct
        val save = canvas.save()
        shown.at = port.cut
        shown.cut(canvas, round)
        canvas.translate(x, y)
        val more = host.edges.draw(
            canvas, port.node, node.shownWidth * density, node.shownHeight * density,
            node.clipPastX * density, node.clipPastY * density,
        ) { target ->
            // A recording has the pixels of the screen, and is stretched as one picture.
            if (target !== canvas) direct = target
            val inner = target.save()
            target.translate(-x, -y)
            content(target)
            target.restoreToCount(inner)
        }
        direct = before
        canvas.restoreToCount(save)
        if (more) host.postInvalidateOnAnimation()
    }

    /** Has the host draw the text fields in a scroller, which are views, and what shows that it is refreshed. */
    private fun over(host: ExactCanvasView, canvas: Canvas, shown: Shown, port: Port, cuts: Boolean = true) {
        val scene = host.scene
        val node = scene.nodeById(port.node) ?: return
        val density = host.resources.displayMetrics.density
        val save = canvas.save()
        shown.at = port.cut
        if (cuts) shown.cut(canvas, round)
        canvas.translate(port.left.roundToInt().toFloat(), port.top.roundToInt().toFloat())
        if (host.drawsFields(canvas)) {
            val x = (scene.shownScrollX(node) * density).roundToInt().toFloat()
            val y = (scene.shownScrollY(node) * density).roundToInt().toFloat()
            canvas.translate(-x, -y)
            (host.parent as? FieldScrollLayout)?.drawFields(
                canvas, node.id, port.left - port.left.roundToInt(), port.top - port.top.roundToInt(),
            )
            canvas.translate(x, y)
        }
        if (PULL_REFRESH && scene.drawRefresh(host, canvas, node, node.shownWidth * density, node.shownHeight * density)) {
            host.postInvalidateOnAnimation()
        }
        canvas.restoreToCount(save)
    }

    private fun layer(canvas: Canvas, shown: Shown, item: Item, cuts: Boolean) {
        shown.at = item.at + 2
        val x = shown.int().toFloat()
        val y = shown.int().toFloat()
        val save = canvas.save()
        if (cuts) shown.cut(canvas, round) else shown.skipCut()
        canvas.translate(x, y)
        val count = shown.int()
        // Aslant, the edges of two tiles share pixels, and only their sum covers those. It takes a picture of the screen.
        val adds = count > 1 && turned
        if (adds) canvas.saveLayer(null, null)
        // Without this the edge of two tiles goes to one of them, wherever it is in a pixel.
        paint.isAntiAlias = count == 1 || turned
        paint.blendMode = if (adds) BlendMode.PLUS else null
        repeat(count) {
            val left = shown.int()
            val upper = shown.int()
            val right = shown.int()
            val bottom = shown.int()
            val shows = shown.int()
            val opaque = shown.int() == 1
            // A colour is opaque, so its number is below zero.
            if (shows < 0) {
                paint.color = shows
                canvas.drawRect(left.toFloat(), upper.toFloat(), right.toFloat(), bottom.toFloat(), paint)
            } else {
                val tile = tiles[shows] ?: tile(shows)?.also {
                    tiles[shows] = it
                    // The GPU blends a picture that can be translucent, which takes it longer.
                    it.setHasAlpha(!opaque)
                } ?: return@repeat
                // Only the system's GPU draws from this memory.
                val drawn = if (canvas.isHardwareAccelerated) tile else tile.copy(Bitmap.Config.ARGB_8888, false)
                paint.alpha = 255
                canvas.drawBitmap(drawn, left.toFloat(), upper.toFloat(), paint)
            }
        }
        paint.blendMode = null
        paint.isAntiAlias = true
        canvas.restoreToCount(save)
    }

    /**
     * Whether a canvas is turned, or is one that is recorded and can be shown so. That of a page that slides away is not
     * shown so, unless its author gave it keyframes.
     */
    private fun isTurned(host: ExactCanvasView, canvas: Canvas): Boolean {
        if (canvas !== direct && (PAGE_KEYFRAMES || !host.recordsPage)) return true
        @Suppress("DEPRECATION") canvas.getMatrix(matrix)
        matrix.getValues(numbers)
        return numbers[Matrix.MSKEW_X] != 0f || numbers[Matrix.MSKEW_Y] != 0f
    }

    /** Has the host draw the box that moves which `within` names at `at`. */
    private fun part(host: ExactCanvasView, canvas: Canvas, within: Shown, at: Int) {
        within.at = at
        val scene = host.scene
        val node = scene.nodeById(within.int())
        val shown = node?.let { find(it.id) }
        if (node != null && shown != null) {
            val save = canvas.save()
            val x = within.int().toFloat()
            val y = within.int().toFloat()
            within.cut(canvas, round)
            if (node.id in still) {
                canvas.translate(x, y)
                paint(host, canvas, shown)
                canvas.restoreToCount(save)
                return
            }
            val density = host.resources.displayMetrics.density
            // The host draws a box from the left top of the one around it.
            val left = shown.left - (node.x + (scene.columnOf(node.id)?.colX ?: 0f)) * density
            val top = shown.top - node.y * density
            canvas.translate(x + left - pastPixel(left), y + top - pastPixel(top))
            host.primitives.grid.within(pastPixel(left), pastPixel(top), whole = true) {
                host.drawNode(canvas, node, canCache = false)
            }
            canvas.restoreToCount(save)
        }
    }

    /**
     * The boxes that move now, whose place the host leaves empty because it draws them over the page, or whose picture
     * it may take at any time: for each its node, how far it is moved, its colour, which a press can change, and of 255
     * how opaque it is, which is less only for a page that slides in whole frames.
     */
    internal fun moves(host: ExactCanvasView, isWhole: Boolean = false): IntArray {
        val scene = host.scene
        ids.clear()
        still.clear()
        slid = 0
        if (HOVER_LOOK && host.hiddenReorderRowId() == 0) host.hover?.forEachMoved { ids.add(it) }
        if (host.gestures.hiddenReorderRowId != 0) ids.add(host.gestures.hiddenReorderRowId)
        if (SHARED_ELEMENTS) scene.shared.forEachHidden(scene) { ids.add(it) }
        if (PRESS_FEEDBACK) host.press?.forEachPressed { ids.add(it) }
        if (TEXT_SELECTION) scene.forEachSelected(host) { ids.add(it.id) }
        val slides = { id: Int -> if (ids.add(id) && slides(host, id)) slid++ }
        controls.moving.clear()
        val density = host.primitives.density
        val turns = { node: SceneNode ->
            controls.moving.add(node.id)
            if (node.shownWidth * node.shownHeight * density * density <= LARGE) slides(node.id) else ids.add(node.id)
        }
        // The host draws a control that moves by itself, or with a finger, for each refresh: all of it, or its picture.
        if (PROGRESS && ValueAnimator.areAnimatorsEnabled()) {
            scene.forEachRing(host.width / density, host.height / density, host.renderRootOverride) { turns(it) }
        }
        if (IMAGE_FADES) {
            scene.forEachStandIn(host.width / density, host.height / density, host.renderRootOverride, known::shows) { ids.add(it.id) }
        }
        if (TOGGLES) scene.forEachTurn { turns(it) }
        if (SLIDERS) scene.slides?.let { turns(it) }
        if (LAYOUT_MOTION) scene.layoutMotion.forEachNode { if (scene.nodes[it]?.animatingLayout == true) ids.add(it) }
        if (MATERIAL_BACKDROPS) {
            blurred.clear()
            host.primitives.addBlurred(host, blurred)
            ids.addAll(blurred)
        }
        scene.transforms.forEachSticky(slides)
        // The renderer gives a box with an animation a surface also while that rests.
        if (KEYFRAMES) for (id in scene.motionIds) if (scene.nodes[id]?.hasKeyframes == true) slides(id)
        if (EXIT_MOTION) scene.exits.forEachReturning(slides)
        host.gestures.forEachMoved(slides)
        val back = host.predictiveBack?.takeIf { ExactPredictiveBack.ENABLED && host.renderRootOverride == 0 && it.isActive }
        val slide = if (isWhole && back != null) slide(host) else null
        cards = if (isWhole && back != null && slide == null) host.backCards(held) else null
        // A page that opens now, or goes back with a finger, is over the one that was beneath the page that left.
        if (slide == null || back?.outgoingNodeId != 0) left = 0
        if (ExactPredictiveBack.ENABLED && host.renderRootOverride == 0) {
            val add = { page: SceneNode ->
                if (ids.add(page.id) && (back == null || slide != null || cards != null) && host.gestureTransform(page.id) == null && page.opacity >= 1f &&
                    !(SHARED_ELEMENTS && scene.shared.hides(page)) && !(EXIT_MOTION && scene.exits.holds(page.id))
                ) if (back?.moves(page.id) == true) slid++ else still.add(page.id)
            }
            for (entry in scene.entries) scene.nodes[entry.nodeId]?.takeIf { !it.isCovered }?.let(add)
            back?.incomingNodeIds?.forEach { scene.nodes[it]?.let(add) }
        }
        if (ids.any { scene.nodes[it] == null }) ids.removeAll { scene.nodes[it] == null }
        val moves = IntArray((ids.size + if (left == 0) 0 else 1) * 5)
        var at = 0
        for (id in ids) {
            val node = scene.nodes.getValue(id)
            val moved = host.gestureTransform(id)
            val page = slide?.takeIf { back?.moves(id) == true }
            val beneath = back?.isIncomingNode(id) == true
            val slid = if (page == null) 0f else if (beneath) page.incomingTxPx else page.outgoingTxPx
            val shown = if (page == null) 1f else if (beneath) page.incomingAlpha else page.outgoingAlpha
            moves[at++] = id
            moves[at++] = ((node.shownX - node.x + scene.transforms.dx(node) + (moved?.tx ?: 0f)) * density + slid).roundToInt()
            moves[at++] = ((node.shownY - node.y + scene.transforms.dy(node, density) + (moved?.ty ?: 0f)) * density).roundToInt()
            moves[at++] = if (MATERIAL_BACKDROPS && id in blurred) 0 else node.bgColor
            moves[at++] = (shown * 255f).roundToInt()
        }
        if (left != 0 && slide != null) {
            moves[at++] = left
            moves[at++] = slide.outgoingTxPx.roundToInt()
            moves[at + 2] = (slide.outgoingAlpha * 255f).roundToInt()
        }
        return moves
    }

    /** Whether a box is where the layout has it, or only as far from there as it sticks to an edge of its scroller. */
    private fun slides(host: ExactCanvasView, id: Int): Boolean {
        val node = host.scene.nodes[id] ?: return false
        val moved = host.gestureTransform(id)
        if (node.isHosts && !node.isDrawnControl || LAYOUT_MOTION && node.animatingLayout) return false
        return moved.drawnOpacity(node.opacity) >= 1f && !host.scene.transforms.hasAuthoredTransform(id) &&
            (moved == null || moved.heightOverride.isNaN() && !moved.unfaded().hasNonIdentity())
    }

    /** Tells the renderer what colours a pointer changes. A box that [moves] gives has its background from there. */
    private fun giveLooks(host: ExactCanvasView, top: Int) {
        val hover = host.hover?.takeIf { host.hiddenReorderRowId() == 0 }
        val now = hover?.colours(ids::contains)?.takeIf { it.isNotEmpty() }
        if (now.contentEquals(looks[top])) return
        if (now == null) looks.remove(top) else looks[top] = now
        giveLooks()
    }

    private fun giveLooks() {
        val contrast = if (contrasts) listOf(0, 64, 0, 0, 0, 0, 0, 0) else listOf()
        UniformNative.looks(view, (looks.values.flatMap { it.asList() } + contrast).toIntArray())
    }

    /** Tells the renderer, whose scene has only the layout, where the keyboard has boxes now. */
    private fun place(scene: SceneState) {
        val moving = scene.keyboardMotion.moving
        if (moving.isEmpty() && placed.isEmpty()) return
        // Those that arrived are where the layout has them again.
        val nodes = (placed + moving).mapNotNull { scene.nodes[it] }
        val boxes = IntArray(nodes.size * 10)
        var at = 0
        for (node in nodes) {
            boxes[at++] = node.id
            for (part in floatArrayOf(
                node.x, node.y, node.width, node.height, node.clipX, node.clipY, node.clipW, node.clipH, node.contentHeight,
            )) boxes[at++] = part.toBits()
        }
        UniformNative.place(view, scene.revision, boxes)
        placed = moving.toSet()
    }

    /** Takes a view that shows `top` until it is gone. The page leaves out what another view shows. */
    private fun begin(host: ExactCanvasView, top: Int) {
        if (top == 0) page = host else page?.postInvalidateOnAnimation()
        host.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(of: View) = Unit
            override fun onViewDetachedFromWindow(of: View) {
                host.removeOnAttachStateChangeListener(this)
                begun.remove(top)
                shows.remove(top)
                if (looks.remove(top) != null && view != 0L) giveLooks()
                if (view != 0L) UniformNative.end(view, top)
                if (page === host) page = null else page?.postInvalidateOnAnimation()
            }
        })
    }

    /** Has the store decode again what the renderer let go of and draws at another size or after others. */
    private fun askAgain(host: ExactCanvasView) {
        while (true) {
            val url = UniformNative.missing(view) ?: break
            host.images.takeBack(url)
            known.lose(url)
            for (id in host.scene.imageNodesByUrl[url].orEmpty()) host.scene.nodeById(id)?.let { host.imageBitmap(it) }
        }
        givePictures(host)
    }

    /** Gives the bitmaps that the store has for the scene and that the view does not have yet. */
    private fun givePictures(host: ExactCanvasView) {
        val scene = host.scene
        images = host.images
        known.sync(scene.imageNodesByUrl.keys, host.images::stays)
        host.images.evicted { url -> known.lose(url) && UniformNative.drop(view, url) }
        host.images.looking {
            for ((url, nodes) in scene.imageNodesByUrl) {
                // One that only stands in for another shows as long as the host draws it.
                val own = if (IMAGE_FADES) nodes.filter { id -> scene.nodeById(id)?.imageUrl == url } else nodes
                val picture = own.mapNotNull { id -> scene.nodeById(id)?.let { host.imageBitmap(it, draws = false) } }
                    .maxByOrNull { it.width } ?: continue
                if (known.has(url, picture.width)) continue
                val bytes = if (picture.config == Bitmap.Config.ARGB_8888) picture else picture.copy(Bitmap.Config.ARGB_8888, false)
                UniformNative.picture(view, url, bytes)
                known.add(url, picture.width)
            }
        }
    }

    /** Gives the fonts that are in the app, which have no file that the renderer could open. */
    private fun giveFonts(fonts: GlyphTextRenderer, revision: Long) {
        while (true) {
            val face = UniformNative.face(view, revision) ?: return
            if (Build.VERSION.SDK_INT < 31) {
                UniformNative.font(view, face, null, -1, "")
                continue
            }
            val font = fonts.resolveApi31Font(face)
            val axes = font?.axes.orEmpty().joinToString(",") { "'${it.tag}' ${it.styleValue}" }
            UniformNative.font(view, face, font?.buffer, font?.ttcIndex ?: 0, axes)
        }
    }

    /** Draws the glyphs that the renderer asks for: those in colours of their own, and before Android 12 all. */
    private fun giveLetters(host: ExactCanvasView, fonts: GlyphTextRenderer, density: Float) {
        while (true) {
            val (glyph, size, face) = UniformNative.wanted(view)?.split(' ', limit = 3) ?: return
            if (Build.VERSION.SDK_INT < 31) {
                val shaper = host.primitives.measurer.tier2Shaper as? Tier2Shaper ?: continue
                val letter = HostLetters.of(glyph.toInt())
                val paint = shaper.makePaint(face, size.toFloat() * density, letter.weight, letter.language)
                giveLetter(paint, letter.text, density)
                continue
            }
            // A font has such glyphs from Android 13 on, and this draws them from Android 12 on.
            val font = fonts.resolveApi31Font(face) ?: continue
            paint.textSize = size.toFloat() * density
            val edges = RectF()
            font.getGlyphBounds(glyph.toInt(), paint, edges)
            edges.roundOut(whole)
            if (whole.isEmpty) continue
            val picture = Bitmap.createBitmap(whole.width(), whole.height(), Bitmap.Config.ARGB_8888)
            val at = floatArrayOf(-whole.left.toFloat(), -whole.top.toFloat())
            Canvas(picture).drawGlyphs(intArrayOf(glyph.toInt()), 0, at, 0, 1, font, paint)
            UniformNative.letter(view, picture, around(whole, density))
        }
    }

    private fun giveLetter(paint: Paint, letter: String, density: Float) {
        val edges = HostLetters.edges(paint, letter, density)
        if (edges.isNotEmpty()) return UniformNative.edges(view, edges)
        paint.getTextBounds(letter, 0, letter.length, whole)
        if (whole.isEmpty) return
        val picture = Bitmap.createBitmap(whole.width(), whole.height(), Bitmap.Config.ARGB_8888)
        Canvas(picture).drawText(letter, -whole.left.toFloat(), -whole.top.toFloat(), paint)
        UniformNative.letter(view, picture, around(whole, density))
    }

    private fun around(box: Rect, density: Float) =
        floatArrayOf(box.left / density, box.top / density, box.right / density, box.bottom / density)

    /** A tile's picture, in the memory that the renderer drew it into. */
    private fun tile(texture: Int): Bitmap? =
        UniformNative.tile(view, texture)?.use { Bitmap.wrapHardwareBuffer(it, ColorSpace.get(ColorSpace.Named.SRGB)) }
}
