package exact.android

import android.content.Context
import android.graphics.Canvas
import exact.android.images.ImageStore
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.OverScroller
import exact.android.GestureController.TouchDecision
import kotlin.math.abs
import kotlin.math.roundToInt

/** HWUI scene canvas with native scrolling, adaptive refresh hints and virtual accessibility nodes. */
class ExactCanvasView(
    context: Context,
    internal val scene: SceneState,
    private val measurer: TextMeasurer,
    @JvmField internal val images: ImageStore,
    internal val vectors: ExactVectorRenderer,
    internal val themeState: ExactThemeState,
    private val onPress: (Long, Int, Int) -> Unit,
    onScrollReport: (Int, Float) -> Unit,
    @JvmField internal val onGestureCommit: (Long, Int, Int, Int, String) -> Unit,
    // Sync native overlays after local scrolling or a change in glass coverage.
    internal val onLocalScroll: () -> Unit,
) : InterestCanvas(context) {
    internal val density = resources.displayMetrics.density
    @JvmField internal val symbols = ExactSymbolRenderer()
    internal fun releaseSettlement(id: Int, wireKind: Int): (() -> Unit)? {
        if (PULL_REFRESH) scene.refreshSettlement(this, id, wireKind)?.let { return it }
        return (if (SLIDERS) scene.sliderSettlement(this, id, wireKind) else null) ?: gestures.releaseSettlement(id, wireKind)
    }
    /** Where the node takes touches. A pressed or hovered control is drawn with [gestureTransform]. */
    internal fun restingTransform(id: Int) = (if (EXIT_MOTION) scene.exits.visual(id) else null) ?: gestures.transformFor(id)
    internal fun gestureTransform(id: Int): GestureController.TransformState? {
        var transform = if (EXIT_MOTION) restingTransform(id) else gestures.transformFor(id)
        // A lifted row is recorded once for its whole drag, so nothing looks pressed until it drops.
        if (gestures.hiddenReorderRowId != 0) return transform
        if (HOVER_LOOK && hover != null) transform = hover.visual(id, transform)
        return if (PRESS_FEEDBACK && press != null) press.visual(id, transform) else transform
    }

    private var showsLooks = false

    /** Only the outer draw applies keyframes, hover and press, in that order, and restores them. */
    private fun beginLooks(): Boolean {
        if (showsLooks) return false
        showsLooks = true
        if (KEYFRAMES) gestures.swapFills()
        if (gestures.hiddenReorderRowId != 0) return true
        if (HOVER_LOOK) hover?.beginDraw()
        if (PRESS_FEEDBACK) press?.beginDraw()
        return true
    }

    private fun endLooks() {
        if (PRESS_FEEDBACK) press?.endDraw()
        if (HOVER_LOOK) hover?.endDraw()
        if (KEYFRAMES) gestures.swapFills()
        showsLooks = false
    }

    /** Place views over the canvas by the paint that shows. */
    internal fun withLooks(place: () -> Unit) {
        val looks = beginLooks()
        try {
            place()
        } finally {
            if (looks) endLooks()
        }
    }
    internal fun hasActiveGestureTransforms(): Boolean =
        gestures.hasActiveTransforms() || SCROLL_ZOOM && scene.anyZoomed() || EXIT_MOTION && scene.exits.resuming
    internal fun hiddenReorderRowId(): Int = gestures.hiddenReorderRowId
    private var nativeTransformListener: (() -> Unit)? = null
    private var videoTransformListener: (() -> Unit)? = null
    internal var fieldHost: ExactFieldHost? = null

    internal fun setNativeViewTransformListener(listener: (() -> Unit)?) {
        nativeTransformListener = listener
    }

    internal fun setVideoTransformListener(listener: (() -> Unit)?) {
        videoTransformListener = listener
    }
    private var hardwareLayerRefs: Int = 0
    internal fun acquireHardwareLayer() {
        if (hardwareLayerRefs++ == 0) setLayerType(LAYER_TYPE_HARDWARE, null)
    }
    internal fun releaseHardwareLayer() {
        if (hardwareLayerRefs > 0 && --hardwareLayerRefs == 0) setLayerType(LAYER_TYPE_NONE, null)
    }
    internal var videoVisibleCheck: ((Int) -> Boolean)? = null
    internal var videoPaint: VideoPaint? = null

    /** Whether a video has a frame to show in place of its poster. */
    internal var filmShows: ((Int) -> Boolean)? = null


    internal var videoLiveSpecCheck: ((Int) -> Boolean)? = null
    internal var videoSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewPreLayerPunch: NativeViewPreLayerPunch? = null
    internal var nativeViewPunchClipOut: ((Canvas, Int, Float, Float, Float) -> Int)? = null
    internal var hasVisibleNativeViewAt: ((Float, Float) -> Boolean)? = null
    internal inline val nativeViewsEnabled: Boolean
        get() = EXACT_NATIVE_VIEWS_ENABLED && (nativeViewAncestorCheck != null || scene.trackNativeViews)
    // Scene retirement can recycle the velocity tracker before the last finger lifts.
    internal var touchOwner = -1

    internal fun dispatchNativeViewHandoffTouch(origin: Int, event: MotionEvent): Boolean =
        if (event.actionMasked == MotionEvent.ACTION_SCROLL) scrollByWheel(event, nativeFirst = false)
        else handleTouch(event, null, origin)

    internal fun handleTouch(event: MotionEvent, fieldHit: CanvasHitResult?, origin: Int = 0): Boolean =
        routeCanvasTouch(touchOwner, origin, event.actionMasked, { touchOwner = it }) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN && touchOwner == origin) {
                event.dispatchCancel { processTouch(it, null) }
            }
            // A moving pane can put an unrelated control at the original screen position.
            val hit = if ((EXACT_NATIVE_VIEWS_ENABLED || WEB_FRAMES) && origin != 0 && event.actionMasked == MotionEvent.ACTION_DOWN) {
                hitTest(event.x / density, event.y / density).also {
                    if (it.nativeViewId != origin) return@routeCanvasTouch false
                }.let { fieldHit ?: it }
            } else fieldHit
            processTouch(event, hit)
        }

    internal val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val minFlingVel = ViewConfiguration.get(context).scaledMinimumFlingVelocity
    private val maxFlingVel = ViewConfiguration.get(context).scaledMaximumFlingVelocity
    private val snaps = if (SNAP_CHANGES) snapChanges(scene, ::commitGesture) else null
    internal val reports = CanvasScrollReports(scene, { node, range ->
        onGestureCommit(scene.revision, node.id, node.generation, SCROLL_ENDED, range)
    }, snaps, onScrollReport)
    internal val gestures: GestureController = GestureController(
        this,
        scene,
        density,
        touchSlop / density,
        onCommit = ::commitGesture,
        onAutoScroll = { node, force ->
            scrolledLocally(node)
            if (!node.reportsScrollX) reports.offer(node, force = force)
        },
        onTransformsChanged = { ax.onVisibilityGeometryChanged() },
    )
    internal val primitives = CanvasPrimitives(density, measurer, vectors, themeState)

    internal var scroller = OverScroller(context)
    internal val settles = if (SCROLL_SNAP) snapSettles(this, scene) else null
    private val drags = if (SCROLL_DRAGS) scrollDrags(this, scene) else null
    internal val swipes = if (SWIPE_ROWS) swipeRows(this, scene) else null
    internal val edges = ScrollEdges(context)
    private var velocityTracker: VelocityTracker? = null

    internal var activeScrollId: Int = 0
    internal var activeScrollAxis: Int = SCROLL_AXIS_NONE
    internal var downHit: CanvasHitResult? = null
    private var downTargetId: Int = 0
    internal val pressedId get() = downTargetId
    private var downTargetGen: Int = 0
    private var downTargetRev: Long = 0L
    private var downX: Float = 0f
    private var downY: Float = 0f
    private var lastX: Float = 0f
    private var lastY: Float = 0f
    internal var dragging: Boolean = false
    internal var flinging: Boolean = false
    internal var onMotion: (() -> Unit)? = null
    internal val inMotion: Boolean
        get() = flinging || SCROLL_SNAP && scene.unrested.isNotEmpty() || gestures.isAnimating() || scene.layoutMotion.running ||
            (ExactPredictiveBack.ENABLED && predictiveBack?.isActive == true) || EXIT_MOTION && scene.exits.running ||
            BOUND_DASHES && vectors.moves || SWIPE_ROWS && swipes?.rowCloses == true
    private var lastGesturesVersion: Int = -1
    internal inline val wheeling get() = CANVAS_SCROLL && wheelEnd != null
    internal val isScrolling get() = dragging || flinging || wheeling || gestures.isReorderAutoScrolling() ||
        TEXT_SELECTION && scene.selectionScrolls

    // Give the ripple its own display list so its frames can reuse the recorded scene.
    private val rippleLayer = object : View(context) {
        override fun onDraw(canvas: Canvas) { ripple.drawForTarget(canvas, scene, renderRootOverride, primitives) }
    }
    internal val ripple: PressRipple = PressRipple(rippleLayer, density)
    internal val press = if (PRESS_FEEDBACK) {
        pressFeedback(this, scene) {
            if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
            gestures.onTransformUpdated?.invoke()
        }
    } else null
    internal val hover = if (HOVER_LOOK) {
        hoverFeedback(this, scene) { fields ->
            if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
            gestures.onTransformUpdated?.invoke()
            if (fields) fieldHost?.sync(isDarkMode)
        }
    } else null
    internal val ax: CanvasAccessibility = CanvasAccessibility(
        this,
        scene,
        gestures,
        if (PRESS_DETAIL) rippleLayer.accessiblePress(onPress) else onPress,
        onScrollAction = ::applyScrollStep,
    )

    init {
        if (FILE_DROPS) installDrops()
        if (FIELD_MOTION || EXACT_NATIVE_VIEWS_ENABLED || EXACT_VIDEO_ENABLED || WEB_FRAMES) {
            gestures.onTransformUpdated = {
                withLooks {
                    nativeTransformListener?.invoke()
                    videoTransformListener?.invoke()
                    if (FIELD_MOTION && scene.editableIds.isNotEmpty()) fieldHost?.syncTransforms()
                }
            }
        }
        if (MATERIAL_BACKDROPS) primitives.observeMaterialBackdrop(this, scene)
        if (CANVAS_SCROLL || EXACT_NATIVE_VIEWS_ENABLED) setOnGenericMotionListener { _, event -> handleGenericMotion(event) }
        if (NATIVE_CONTROLS) mountButtons(scene)
        setWillNotDraw(false)
        rippleLayer.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        addView(rippleLayer)
        isFocusable = true
        isFocusableInTouchMode = true
        // The canvas takes the focus when a field goes. The platform would darken the whole page.
        defaultFocusHighlightEnabled = false
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    internal fun exposedAccessibilityIds(): Set<Int> = ax.exposedVirtualIds()

    private inline fun inSlots(act: (ExactCanvasView) -> Unit) = scene.eachSlot { if (it.within === this) act(it.canvas) }

    /** Keeps the card and the page around a slotted child from taking a drag that starts in it. */
    private fun keepDrag() {
        if (scene.isSlotted(renderRootOverride)) parent?.requestDisallowInterceptTouchEvent(true)
    }

    internal fun layoutFrame() {
        if (NATIVE_SLOTS) inSlots { it.layoutFrame() }
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        gestures.onTransformUpdated?.invoke()
        invalidate()
        ax.onVisibilityGeometryChanged()
    }

    internal fun syncGesturesFromScene() {
        if (NATIVE_SLOTS) inSlots { it.syncGesturesFromScene() }
        // A sheet can detach and settle a drag before onSceneUpdated runs. Authored writes win.
        reports.discardAuthored(renderRootOverride, capturedScroll)
        if (LAYOUT_PANS) gestures.refreshLayoutPans(downHit)
        if (POINTER_EVENTS) pointers.recheck()
        if (APP_SURFACES) recheckSurfaces()
        if (lastGesturesVersion != scene.gesturesVersion) {
            lastGesturesVersion = scene.gesturesVersion
            val hadHandoff = gestures.handoffPointerId >= 0
            gestures.syncFromScene()
            if (hadHandoff && gestures.handoffPointerId < 0) finishHandoff { cancelScroll() }
        }
    }

    fun onSceneUpdated() {
        if (TEXT_SELECTION) scene.keepSelection(this)
        if (SCROLL_ZOOM) scene.placeZooms(this)
        syncGesturesFromScene()
        // A removed destination can leave a live owner with a final offset to report.
        if (flinging && LIST_REVEALS && downHit?.landing?.let { it() == null } == true) stopFling()
        val lostHit = !flinging && activeScrollAxis == SCROLL_AXIS_NONE && downHit?.refreshScrollers(scene) == false
        val lostOwner = activeScrollId != 0 &&
            downHit?.live(scene, activeScrollId, renderRootOverride, captured = draggingScroll) == false
        if (lostHit || lostOwner) {
            // Sync already pruned stale mounts. A replacement may have queued its own write.
            if (lostOwner && downHit?.owns(scene.nodes[activeScrollId]) == true) reports.discard(activeScrollId)
            // Stop before clearing the owner. Placement needs the hit that began the drag.
            if (wheeling) stopScroll(report = false) else stopFling(report = false)
            if (draggingScroll) cancelScroll()
            if (gestures.retireScrollHandoff(activeScrollId) || lostHit || dragging) finishHandoff {}
            activeScrollId = 0
            activeScrollAxis = SCROLL_AXIS_NONE
        }
        // A finished press can go along with its page. The next draw knows whether that slides.
        if (!ExactPredictiveBack.ENABLED || !ripple.released) ripple.dropDeadTarget(scene, renderRootOverride)
        if (PRESS_FEEDBACK) press?.sceneUpdated()
        if (HOVER_LOOK) hover?.sceneUpdated()
        if (INTEREST) followHint()
        if (SNAP_CHANGES) snaps?.noteStarts()
        if (PULL_REFRESH) scene.showRefreshing()
        if (FOCUS_GROUPS) recoverGroup()
        if (KEY_SURFACES) syncKeys()
        invalidate()
        ax.onSceneUpdated()
        reports.sendPending(renderRootOverride, capturedScroll, movingScroll)
        if (NATIVE_SLOTS) inSlots { it.onSceneUpdated() }
    }

    internal fun scrolledLocally(node: SceneNode, syncOverlays: Boolean = true) {
        if (POINTER_EVENTS) pointers.recheck()
        if (SCROLL_ZOOM) node.rememberZoomOffset()
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        if (ripple.targetId != 0) ripple.cancel()
        if (INTEREST) followHint()
        if (syncOverlays) onLocalScroll()
        // Also a move along the axis that `scroll` does not report.
        if (SNAP_CHANGES) snaps?.moved(node)
        if (FOCUS_GROUPS && node.canScrollX) groupScrolled(node)
        ax.scrolled(node)
    }

    /** The ripple draws on a layer of its own over the page. */
    private fun followRipple() {
        if (ExactPredictiveBack.ENABLED && ripple.leaves) return ripple.moveLeaving(oldPage())
        if (!ripple.dropDeadTarget(scene, renderRootOverride)) ripple.follow(scene, renderRootOverride, height / density, gestures::transformFor)
    }

    internal fun commitGesture(id: Int, kind: Int, payload: String) {
        // A long press can remove its recognizer before the matching Up.
        if (kind == LONG_PRESS && downTargetId != 0) cancelActivePress()
        val node = scene.nodes[id]
        if (node != null) onGestureCommit(scene.revision, id, node.generation, kind, payload)
        else if (kind == 17) rejectReorderHold()
    }

    internal fun cancelActivePress() {
        if (INTEREST) endHint()
        downTargetId = 0
        downTargetGen = 0
        if (ripple.targetId != 0) ripple.cancel()
        if (PRESS_FEEDBACK) press?.cancel()
        if (CONTEXT_MENUS) scene.dropContext(this)
    }

    /** Neither an element nor a GPU surface hears more of the touch. */
    internal fun takeAwayPointers() {
        if (POINTER_EVENTS) {
            pointers.clearHover()
            pointers.takeAway()
        }
        if (APP_SURFACES) cancelSurfaces()
    }

    internal fun cancelActiveInteractionForPredictiveBack() {
        if (KEYBOARD_DISMISSAL) scene.keyboardDismissal.dragEnded(0f)
        if (SCROLL_DRAGS) drags?.ended()
        if (SLIDERS) scene.cancelSlide(this)
        if (PULL_REFRESH) scene.cancelPull(this)
        if (SCROLL_ZOOM) scene.cancelZoomTouch(this)
        if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
        takeAwayPointers()
        cancelActivePress()
        releaseVelocityTracker()
        if (dragging) reportVelocity(0f)
        if (SCROLL_SNAP && draggingScroll) holdStop()
        letGo()
        dragging = false
        activeScrollAxis = SCROLL_AXIS_NONE
        downHit = null
        edges.release()
        if (SCROLL_SNAP) settles?.letSettle()
        // The rest of the drag never reaches the canvas.
        reports.end()
    }

    internal var commitSafetyRunnable: Runnable? = null
    internal var commitSafetyToken: Long = 0L

    /** A placed list sends its last offset and its `scrollend` together, so a snap change goes first. */
    internal fun restPlaced(held: Boolean = false) {
        if (SCROLL_SNAP && activeScrollId in scene.unrested) return
        if (SNAP_CHANGES && !held) scene.nodes[activeScrollId]?.let {
            if (!it.reportsScrollX || LIST_STRIP && scene.placements.owns(it)) snaps?.rested()
        }
        scene.placements.rest(scene, activeScrollId, downHit)
    }

    internal fun stopForGesture() {
        if (SCROLL_SNAP && (!flinging || LIST_REVEALS && downHit?.landing != null)) scene.cancelSnapSettle()
        stopScroll(held = true)
    }

    private fun holdStop() {
        val gesture = downHit?.takeUnless { LIST_REVEALS && it.landing != null }
        settles?.hold(scene.nodes[activeScrollId], activeScrollAxis == SCROLL_AXIS_X, gesture)
    }

    /** Ends the scroll because something else takes the canvas. A scroller that has to rest at a stop goes on to one. */
    internal fun letGo() {
        val moving = flinging || wheeling
        if (SCROLL_SNAP && flinging && !(LIST_REVEALS && downHit?.landing != null) &&
            settles?.carry(scene.nodes[activeScrollId], activeScrollAxis == SCROLL_AXIS_X, scroller, downHit) == true
        ) {
            flinging = false
            removeCallbacks(flingRunnable)
            scene.endGlide()
            scroller = OverScroller(context)
            reportVelocity(0f)
            downHit = null
        } else {
            if (SCROLL_SNAP && moving) holdStop()
            stopForGesture()
            if (SCROLL_SNAP) settles?.letSettle()
        }
        if (moving) reports.end()
    }

    /** A finger, a wheel or a written offset that stops the scroll holds its `scrollend` until that ends. */
    internal fun stopScroll(report: Boolean = true, held: Boolean = false) {
        if (flinging) return stopFling(report, held)
        if (LIST_PLACEMENT) restPlaced(held)
        if (wheeling) {
            removeCallbacks(wheelEnd)
            wheelEnd = null
            if (report) reports.finishWheel(renderRootOverride)
            if (!held) reports.end()
        }
    }

    private fun stopFling(report: Boolean = true, held: Boolean = false) {
        if (!flinging) return
        flinging = false
        // A fling can end without changing the offset or drawing another frame.
        onMotion?.invoke()
        if (LIST_REVEALS && downHit?.landing != null) {
            val owner = scene.glideOwner(downHit, activeScrollId, renderRootOverride)
            if (report && owner != null) reports.offer(owner, true)
            else if (downHit?.owns(scene.nodes[activeScrollId]) == true) reports.discardDeferred(activeScrollId)
        }
        if (SCROLL_SNAP) {
            scroller.forceFinished(true)
            scene.endGlide()
        } else {
            scroller.abortAnimation()
        }
        removeCallbacks(flingRunnable)
        reportVelocity(0f)
        if (LIST_PLACEMENT) restPlaced(held)
        downHit = null
        if (SCROLL_ZOOM && report && !held) reportPan(scene.nodes[activeScrollId])
        reports.flush(renderRootOverride)
        if (!held) reports.end()
    }

    // An app-written axis supersedes feedback and motion that came before it.
    internal fun applyAuthoredScroll() {
        reports.discardAuthored(renderRootOverride, capturedScroll)
        reports.resetAuthored()
        if (SCROLL_SNAP) settles?.takeWritten()
        if (flinging || wheeling) scene.interruptScroll(
            activeScrollId, activeScrollAxis == SCROLL_AXIS_X, LIST_REVEALS && downHit?.landing != null,
        ) { stopScroll(it, held = true) }
        if (SWIPE_ROWS) swipes?.rowsWritten()
        reports.queueWrites(renderRootOverride)
        if (reports.owesEnd) post { if (!isScrolling) reports.end() }
        if (NATIVE_SLOTS) inSlots { it.applyAuthoredScroll() }
    }

    /** Whether a person moves this scroller. Null while it rests. */
    internal fun personScrolls(id: Int): Boolean? = when {
        SCROLL_SNAP && id in scene.unrested -> settles?.isHeld(id) == true
        activeScrollId != id || !isScrolling -> null
        else -> !flinging || dragging
    }

    internal fun applyScrollStep(node: SceneNode, step: ScrollStepResult, syncOverlays: Boolean = true) {
        if (node.id == activeScrollId && wheeling) stopScroll()
        else if (node.id == activeScrollId) stopFling()
        else if (!LIST_PLACEMENT && flinging) letGo()
        if (SCROLL_SNAP) {
            settles?.take(node)
            scene.cancelSnapSettle(node, step.nextX != node.scrollX, step.nextY != node.scrollY)
        }
        if (SWIPE_ROWS && step.nextX != node.scrollX) swipes?.rowMoves(node)
        val report = node.moveScroll(step.nextX, step.nextY)
        scrolledLocally(node, syncOverlays)
        if (SCROLL_ZOOM) reportPan(node)
        if (report) reports.offer(node, force = true)
        // Several jumps of one action end together, where the last one left the scroller.
        if (report && reports.moved(node) || SNAP_CHANGES && reports.owesEnd) post { if (!isScrolling) reports.end() }
        invalidate()
    }

    fun destroyGestures() {
        if (EXIT_MOTION) scene.exits.detach(this)
        if (MOTION_RESULTS) scene.motionResults?.detach(this)
        gestures.destroy()
    }

    fun rejectReorderHold() = gestures.rejectReorderHold()

    fun onScrollReportComplete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float) {
        reports.complete(nodeId, hasDelta, quietLo, quietHi)
        reports.sendPending(renderRootOverride, capturedScroll, movingScroll)
        reports.flush(renderRootOverride, !isScrolling, capturedScroll)
    }

    internal fun scrollRows(node: SceneNode, y: Float) {
        moveAlong(node, false, y.coerceAtMost(scene.scrollLimit(node, false)))
        reports.flush(renderRootOverride, captured = capturedScroll)
    }

    internal val flingRunnable: Runnable = object : Runnable {
        override fun run() {
            if (!flinging) return
            val node = scene.nodes[activeScrollId]
            if (node == null || !scroller.computeScrollOffset()) {
                stopFling()
                invalidate()
                return
            }
            val landing = if (LIST_REVEALS) downHit?.landing else null
            val end = if (landing != null && scroller.isFinished) landing() ?: return stopFling() else null
            val across = activeScrollAxis == SCROLL_AXIS_X
            // A reveal animates toward an offset in the new document.
            val newX = end?.first ?: if (across || landing != null) {
                val start = if (!LIST_STRIP || landing != null) 0f else scene.scrollStart(node, true)
                val shift = if (LIST_STRIP && SCROLL_SNAP) scene.placedStart(node, start) else 0f
                (scroller.currX / density + node.glideX + shift)
                    .coerceIn(start, if (LIST_STRIP && landing == null) scene.scrollLimit(node, true) else node.maxScrollX)
            } else node.scrollX
            val newY = end?.second ?: if (!across || landing != null) {
                val start = if (landing != null) 0f else scene.scrollStart(node, false)
                val shift = if (SCROLL_SNAP && landing == null) scene.glideShift(node, start) else 0f
                (scroller.currY / density + shift).coerceIn(start, scene.scrollLimit(node, false))
            } else node.scrollY
            val moved = newX != node.scrollX || newY != node.scrollY
            if (moved) {
                val report = node.moveScroll(newX, newY)
                scrolledLocally(node)
                reportVelocity(scroller.currVelocity)
                if (report) reports.moved(node)
                if (report && landing == null) reports.offer(node, force = false)
            }
            if (scroller.isFinished) stopFling() else postOnAnimation(this)
            if (moved || edges.active) {
                invalidate()
            }
        }
    }

    internal var predictiveBack: PredictiveBackController? = null
    internal var pbRender: ExactPredictiveBackRenderer? = null
    internal var onPredictiveBackTransformChanged: ((ExactPredictiveBack.StackFrame?, Int, Float, Float) -> Unit)? = null
    private var drawPbFrame: ExactPredictiveBack.StackFrame? = null
    internal var swallowingTouchForPredictiveBack: Boolean = false

    var isDarkMode: Boolean = false
        set(dark) {
            field = dark
            if (NATIVE_SLOTS) inSlots { it.isDarkMode = dark }
        }
    var passThroughUnclaimedTouches: Boolean = false
    var renderRootOverride: Int = 0
    internal var pressViewport: View? = null
    var isAnnouncementSurfaceActive: () -> Boolean = { true }
    var videoAncestorCheck: ((Int) -> Boolean)? = null
    var videoPreLayerPunch: ((Canvas, SceneNode, Float, Float, Float, Float, Int, (Int) -> GestureController.TransformState?, (Canvas, SceneNode, Float, Float) -> Unit) -> Unit)? = null

    private var isGround = false

    /** The window gave up its background, so this canvas paints wherever no page does. */
    fun becomeGround() {
        // A world behind this canvas is the ground.
        if (passThroughUnclaimedTouches) return
        isGround = true
        if (!primitives.pageFillsWindow) invalidate()
    }

    override fun invalidate() {
        if (!UNIFORM || !scene.uniform.redraws(this)) super.invalidate()
    }

    /** Has the window draw this view, though the page is shown without it. */
    internal fun redraw() = super.invalidate()

    internal fun draws(canvas: Canvas) = onDraw(canvas)

    override fun onDraw(canvas: Canvas) {
        // Before `onMotion`, which reads whether a dash still moves: no frame follows the last one.
        if (BOUND_DASHES && vectors.step(scene, SystemClock.uptimeMillis(), android.animation.ValueAnimator.areAnimatorsEnabled())) {
            postInvalidateOnAnimation()
        }
        onMotion?.invoke()
        if (gestures.isAnimating()) ax.markGeometryStale()
        val onlyRoot = renderRootOverride
        if (PROGRESS && isShown && windowVisibility == VISIBLE &&
            scene.prepareRings(width / density, height / density, onlyRoot, android.animation.ValueAnimator.areAnimatorsEnabled())
        ) postInvalidateOnAnimation()
        if (TOGGLES && scene.turnToggles(SystemClock.uptimeMillis(), android.animation.ValueAnimator.areAnimatorsEnabled())) postInvalidateOnAnimation()
        if (EXIT_MOTION && scene.exits.step(scene, this)) postInvalidateOnAnimation()
        if (IMAGE_FADES) scene.stepFades()
        if (SLIDERS) scene.keepThumbs(this)
        val pb = if (ExactPredictiveBack.ENABLED && onlyRoot == 0) predictiveBack else null
        if (STATUS_BAR_STYLE && pb?.inProgress != true) scene.applyStatus(this, primitives)
        drawPbFrame = when {
            pb == null || !pb.isActive || pb.slidesOver -> null
            pb.outgoingNodeId != 0 && outgoingHasRenderConflict(pb) -> {
                pb.suppressVisualPreviewKeepSwipe()
                pbRender?.discardExitSnapshot()
                post { notifyPredictiveBackTransform() }
                null
            }
            else -> currentPredictiveBackFrame()
        }
        if (HOVER_LOOK) hover?.follow()
        followRipple()
        val looks = (HOVER_LOOK || PRESS_FEEDBACK || KEYFRAMES) && beginLooks()
        try {
            if (onlyRoot != 0) {
                val root = scene.nodeById(onlyRoot)
                if (root != null) {
                    if (EXACT_BACKDROP_BLUR_ENABLED) {
                        scene.backdrops.prepare(scene, onlyRoot, this, density, true, themeState.surfaceArgb(isDarkMode)) { drawDialog(it, root) }
                    }
                    drawDialog(canvas, root)
                }
            } else {
                if (EXACT_BACKDROP_BLUR_ENABLED) {
                    scene.backdrops.prepare(scene, 0, this, density, drawPbFrame == null, themeState.surfaceArgb(isDarkMode)) { drawPage(it) }
                }
                drawPage(canvas)
                if (pb != null && pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
                    drawOldPage(canvas, pb)
                }
                if (SHARED_ELEMENTS) scene.shared.paint(scene, canvas, this)
            }
            if (EXIT_MOTION && canvas.isHardwareAccelerated) scene.exits.paint(this)
            gestures.drawReorderOverlay(canvas) { rec, row ->
                drawNodeBody(rec, row, row.width * density, row.height * density, childrenCanCache = false, childCacheDepth = 1)
            }
        } finally {
            if (EXACT_VIDEO_ENABLED) videoPaint?.endFrame?.invoke()
            if (looks) endLooks()
            drawPbFrame = null
        }
        if (TEXT_SELECTION) scene.drawHandles(this, canvas)
        if (MATERIAL_BACKDROPS && primitives.takeCoverageChange()) {
            ax.markGeometryStale()
            if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
            post {
                if (!isAttachedToWindow) return@post
                ax.onSceneUpdated()
                if (scene.editableIds.isNotEmpty() || nativeViewsEnabled || videoAncestorCheck != null) onLocalScroll()
            }
        }
    }

    private fun drawPage(canvas: Canvas) {
        // A blur's recording starts from the ground.
        val ground = if (isGround && !scene.backdrops.recording) themeState.surfaceArgb(isDarkMode) else 0
        if (UNIFORM && scene.uniform.draw(this, canvas, ground)) return
        if (drawPbFrame != null) {
            primitives.drawGround(canvas, 0, width, height, ground)
        } else {
            val page = if (scene.roots.isEmpty()) null else scene.nodeById(scene.roots[0])
            val moving = page != null && gestureTransform(page.id) != null
            primitives.drawBelowPage(canvas, scene, page, width, height, moving, ground)
        }
        for (rootId in scene.roots) {
            drawNode(canvas, scene.nodeById(rootId) ?: continue, canCache = true)
        }
        if (EXIT_MOTION) scene.exits.draw(scene, canvas, 0, primitives)
    }

    private fun drawDialog(canvas: Canvas, root: SceneNode) {
        if (UNIFORM && scene.uniform.draw(this, canvas, 0)) return
        val save = canvas.save()
        val colX = scene.columnOf(root.id)?.colX ?: 0f
        val x = -((root.shownX + scene.transforms.dx(root)) * density + colX * density)
        val y = -(root.shownY + scene.transforms.dy(root)) * density
        canvas.translate(x, y)
        primitives.grid.within(pastPixel(x), pastPixel(y), whole = false) {
            drawNode(canvas, root, canCache = false, cacheDepth = 0, allowDialogRoot = true)
        }
        canvas.restoreToCount(save)
    }

    /** The scheme's colour for text that names none. */
    internal fun ink(dark: Boolean = isDarkMode): Int = themeState.onSurfaceArgb(dark)

    internal fun isOccludedByOpaqueChild(node: SceneNode, parentHasRadius: Boolean): Boolean {
        val pbOutId = if (ExactPredictiveBack.ENABLED && drawPbFrame != null) predictiveBack?.movingNodeId ?: 0 else 0
        return isNodeOccludedByOpaqueChild(
            scene, node, parentHasRadius, pbOutId, nativeViewsEnabled,
        ) { id -> gestureTransform(id) }
    }

    internal fun drawNode(
        canvas: Canvas,
        node: SceneNode,
        canCache: Boolean,
        cacheDepth: Int = 0,
        clipLeftDp: Float = Float.NEGATIVE_INFINITY,
        clipRightDp: Float = Float.POSITIVE_INFINITY,
        clipTopDp: Float = Float.NEGATIVE_INFINITY,
        clipBottomDp: Float = Float.POSITIVE_INFINITY,
        allowDialogRoot: Boolean = false,
        suppressVideoPunch: Boolean = false,
    ) {
        if (EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.stopped) return
        val pbFrame = if (ExactPredictiveBack.ENABLED) drawPbFrame else null
        val pb = if (ExactPredictiveBack.ENABLED && pbFrame != null) predictiveBack else null
        val isIncomingPreview = ExactPredictiveBack.ENABLED && pb != null && pb.isIncomingNode(node.id)
        val allowCovered = ExactPredictiveBack.ENABLED && isIncomingPreview && pb.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT
        val isOutgoingPreview = ExactPredictiveBack.ENABLED && pb != null && node.id == pb.outgoingNodeId
        val gt = gestureTransform(node.id).let { if (SHARED_ELEMENTS) scene.shared.faded(node.id, it) else it }
        val opacity = gt.opacityOr(node.opacity)
        val holdsExit = EXIT_MOTION && scene.exits.holds(node.id)
        if (canvas.isSharePicture && gt.drawnOpacity(node.opacity) <= 0f) return
        // A mounted overlay needs its hole even during a fade-in delay.
        if (opacity <= 0f && (node.opacity <= 0f || !nodeHasRenderOverlay(node.id)) || gt != null && gt.collapsed) return
        if ((node.isCovered && !allowCovered) || (node.isDialogRoot && !allowDialogRoot) ||
            node.id == gestures.hiddenReorderRowId ||
            (SHARED_ELEMENTS && scene.shared.hides(node))) return
        if (NATIVE_CONTROLS && node.nativeControl) {
            if (!canvas.isSharePicture) return
        } else if (!holdsExit && primitives.isInvisibleLeaf(node, scene) && !(APP_SURFACES && hasSurface(node))) return
        val colEntry = scene.columnOf(node.id)
        val colOffsetXPx = (colEntry?.colX ?: 0f) * density
        val dx = scene.transforms.dx(node)
        val dy = scene.transforms.dy(node, density, this)
        val layoutX = (node.shownX + dx) * density + colOffsetXPx
        val layoutY = (node.shownY + dy) * density
        var wPx = node.shownWidth * density
        val effHeightDp = gt.heightOr(node.shownHeight)
        var hPx = effHeightDp * density
        val hasVideoDescendant = videoAncestorCheck?.invoke(node.id) == true
        val hasNativeViewDescendant = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true
        val hasOverlayDescendant = hasVideoDescendant || hasNativeViewDescendant
        val isOverlayLeaf = isOverlayLeaf(node, wPx, hPx)
        // The view behind a hole is placed from the layout, and the platform rounds the baseline of a text itself.
        val list = if (BOX_LISTS) scene.transforms.list(node.id) else null
        if (BOX_LISTS && list != null && !list.visible) return
        val snaps = list == null && !isOverlayLeaf && !hasOverlayDescendant && node.kind != KIND_TEXT
        val grid = primitives.grid
        // Its place at rest: a group that an animation moves keeps its recording.
        val gridX = pastPixel(grid.x + if (snaps) (node.x + dx) * density + colOffsetXPx else layoutX)
        val gridY = pastPixel(grid.y + if (snaps) (node.y + dy) * density else layoutY)
        var xPx = if (grid.whole) grid.x + layoutX else layoutX
        var yPx = if (grid.whole) grid.y + layoutY else layoutY
        var colClipWPx = if (colEntry != null) colEntry.colW * density else 0f
        if (snaps) {
            xPx -= if (node.animatingLayout) gridX else pastPixel(grid.x + layoutX)
            yPx -= if (node.animatingLayout) gridY else pastPixel(grid.y + layoutY)
            if (!node.animatingLayout) {
                wPx = pixelsAcross(gridX, wPx)
                if (effHeightDp == node.shownHeight) hPx = pixelsAcross(gridY, hPx)
            }
            if (colClipWPx > 0f) colClipWPx = pixelsAcross(gridX, colClipWPx)
        }
        if (EXACT_HOLES_ENABLED && isOverlayLeaf) mediaPlace(node)?.let {
            xPx += it.dx
            yPx += it.dy
            wPx = it.boxWidth.toFloat()
            hPx = it.boxHeight.toFloat()
        }
        if (NATIVE_CONTROLS && buttons?.drawSwitch(canvas, node, xPx, yPx) == true) return
        if (wPx <= 0f && hPx <= 0f && node.children.isEmpty() && !holdsExit) return
        if (!UNIFORM && !(NATIVE_CONTROLS && (node.isPressable || node.nativeControl)) && !holdsExit && !(APP_SURFACES && hasSurface(node)) &&
            list == null && tryDrawSimpleNode(canvas, scene, node, xPx, yPx, wPx, hPx, colClipWPx, gt, isIncomingPreview, isOutgoingPreview, primitives)) return
        if (nativeViewsEnabled && gt != null && gt.opacity <= 0f && (isOverlayLeaf || hasNativeViewDescendant)) return

        if (MATERIAL_BACKDROPS) node.updateBackdropLayer(scene, minOf(opacity, gt?.opacity ?: 1f))
        val shouldCache = canCache &&
            canvas.isHardwareAccelerated &&
            opacity == node.opacity &&
            !node.isScrollable &&
            (scene.scrollAncestors.isEmpty() || !scene.scrollAncestors.contains(node.id)) &&
            (scene.gestureAncestors.isEmpty() || !scene.gestureAncestors.contains(node.id)) &&
            !scene.isOverflowAncestor(node.id) &&
            !(EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.blocksCache(node.id)) &&
            (!BOX_SHADOWS || !scene.shadowBranch(node)) &&
            (!PRESS_FEEDBACK || press?.repaints(node) != true) &&
            (!HOVER_LOOK || hover?.repaints(node) != true) &&
            (pb == null || !pb.isBypassCacheNode(node.id)) &&
            !isOverlayLeaf &&
            (!VIDEO_ALPHA || node.kind != KIND_VIDEO) &&
            node.kind != KIND_SVG &&
            !hasOverlayDescendant &&
            !(APP_SURFACES && hasSurfaceDescendant(node.id)) &&
            node.children.isNotEmpty() &&
            wPx >= 1f && hPx >= 1f && wPx <= MAX_RENDER_NODE_PX && hPx <= MAX_RENDER_NODE_PX

        if (shouldCache) {
            val rn = node.recorded(wPx, hPx, gridX, gridY) { rec ->
                // One nested RenderNode limits re-recording to the group containing the changed leaf.
                val nestChildren = cacheDepth == 0 && node.children.size >= 4 && effHeightDp >= 180f
                grid.within(gridX, gridY, snaps) {
                    drawNodeBody(rec, node, wPx, hPx, childrenCanCache = nestChildren, childCacheDepth = cacheDepth + 1)
                }
            }
            val save = canvas.save()
            if (gt != null && gt.hasNonIdentity()) {
                canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
                applyBox(canvas, gt, node, wPx, hPx)
                if (gt.opacity < 0.999f) {
                    primitives.saveLayer(canvas, scene, node, wPx, hPx, gt.opacity)
                }
            } else {
                canvas.translate(xPx, yPx)
                if (list != null) applyBox(canvas, null, node, wPx, hPx)
            }
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            canvas.drawRenderNode(rn)
            canvas.restoreToCount(save)
            return
        }

        if (ExactPredictiveBack.ENABLED && isIncomingPreview && pbFrame != null) {
            ensurePbRender().drawIncomingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                colClipWPx, height.toFloat(), density, gt, pbFrame,
            ) { targetCanvas ->
                grid.within(gridX, gridY, snaps) {
                    drawNodeBody(
                        targetCanvas, node, wPx, hPx,
                        childrenCanCache = canCache, childCacheDepth = cacheDepth,
                        clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                        clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                        hasVideoDescendant = false, suppressVideoPunch = true,
                    )
                }
            }
            return
        }

        if (ExactPredictiveBack.ENABLED && isOutgoingPreview && pbFrame != null) {
            // The page draws into a snapshot node, which a recording must not hold: it draws the blur.
            if (scene.backdrops.recording) return
            ensurePbRender().drawOutgoingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                // A page that slides in must not cover what is beside its outlet.
                if (pb?.sliding == true) wPx else colClipWPx, height.toFloat(), pbFrame, hasVideoDescendant,
            ) { targetCanvas ->
                grid.within(gridX, gridY, snaps) {
                    drawNodeBody(
                        targetCanvas, node, wPx, hPx,
                        childrenCanCache = canCache, childCacheDepth = cacheDepth,
                        clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                        clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                        hasVideoDescendant = hasVideoDescendant, suppressVideoPunch = suppressVideoPunch,
                    )
                }
            }
            return
        }

        val save = canvas.save()
        if (gt != null && gt.hasNonIdentity()) {
            canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
            applyBox(canvas, gt, node, wPx, hPx)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            if (gt.opacity < 0.999f && !isOverlayLeaf && !scene.backdrops.holds(scene, node.id)) {
                if (!suppressVideoPunch) punchBeforeLayer(canvas, node, wPx, hPx, hasVideoDescendant, hasNativeViewDescendant)
                primitives.saveLayer(canvas, scene, node, wPx, hPx, gt.opacity)
            }
        } else {
            canvas.translate(xPx, yPx)
            if (list != null) applyBox(canvas, null, node, wPx, hPx)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
        }
        grid.within(gridX, gridY, snaps) {
            drawNodeBody(
                canvas, node, wPx, hPx,
                childrenCanCache = canCache, childCacheDepth = cacheDepth,
                clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                hasVideoDescendant = hasVideoDescendant, suppressVideoPunch = suppressVideoPunch,
            )
        }
        canvas.restoreToCount(save)
    }

    private fun applyBox(canvas: Canvas, gt: GestureTransform?, node: SceneNode, w: Float, h: Float) {
        if (BOX_LISTS) {
            val matrix = scene.transforms.list(node.id)?.matrix(gt, node.shownWidth, h / density)
            if (matrix != null) {
                canvas.scale(density, density)
                canvas.concat(matrix)
                canvas.scale(1f / density, 1f / density)
                return
            }
        }
        if (gt == null) return
        if (gt.rotateDeg != 0f) canvas.rotate(gt.rotateDeg, w * 0.5f, h * 0.5f)
        if (gt.scaled) canvas.scale(gt.scale, gt.scaleY, w * 0.5f, h * 0.5f)
    }

    internal fun drawChildren(
        canvas: Canvas,
        children: IntArray,
        canCache: Boolean,
        cacheDepth: Int,
        clipLeftDp: Float,
        clipRightDp: Float,
        clipTopDp: Float,
        clipBottomDp: Float,
        suppressVideoPunch: Boolean,
        skipCovered: Boolean,
    ) {
        val cullX = clipLeftDp.isFinite() && clipRightDp.isFinite()
        val cullY = clipTopDp.isFinite() && clipBottomDp.isFinite()
        for (cid in children) {
            val child = scene.nodeById(cid)
            if (child == null) {
                check(!canvas.isSharePicture)
                continue
            }
            if (skipCovered && child.isCovered && !(ExactPredictiveBack.ENABLED && drawPbFrame != null &&
                    predictiveBack?.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT &&
                    predictiveBack?.isIncomingNode(child.id) == true)
            ) continue
            val cgt = gestureTransform(child.id)
            val cdx = scene.transforms.dx(child) + (cgt?.tx ?: 0f)
            val cdy = scene.transforms.dy(child) + (cgt?.ty ?: 0f)
            val ch = cgt.heightOr(child.shownHeight)
            val nvBranch = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(child.id) == true
            val listed = BOX_LISTS && scene.transforms.list(child.id) != null
            if (!listed && !nvBranch && !isRotatedOverlayChild(child, cgt) && child.canCull(scene, cgt) &&
                ((cullX && (child.shownX + cdx + child.shownWidth < clipLeftDp || child.shownX + cdx > clipRightDp)) ||
                    (cullY && (child.shownY + cdy + ch < clipTopDp || child.shownY + cdy > clipBottomDp)))
            ) continue
            val invCull = listed || cgt != null && (cgt.rotateDeg != 0f || cgt.scaled)
            drawNode(
                canvas, child, canCache = canCache, cacheDepth = cacheDepth,
                clipLeftDp = if (cullX && !invCull) clipLeftDp - (child.shownX + cdx) else Float.NEGATIVE_INFINITY,
                clipRightDp = if (cullX && !invCull) clipRightDp - (child.shownX + cdx) else Float.POSITIVE_INFINITY,
                clipTopDp = if (cullY && !invCull) clipTopDp - (child.shownY + cdy) else Float.NEGATIVE_INFINITY,
                clipBottomDp = if (cullY && !invCull) clipBottomDp - (child.shownY + cdy) else Float.POSITIVE_INFINITY,
                suppressVideoPunch = suppressVideoPunch,
            )
        }
    }

    override fun dispatchHoverEvent(event: MotionEvent): Boolean {
        if (EXACT_VIDEO_CONTROLS_ENABLED && ax.isTouchExplorationActive() &&
            event.actionMasked != MotionEvent.ACTION_HOVER_EXIT
        ) {
            val hit = hitTest(event.x / density, event.y / density)
            if (hit.videoTap != null || hit.nativeViewId != 0 && scene.videoControls?.invoke(hit.nativeViewId) != null) return false
        }
        if (ax.dispatchHoverEvent(event)) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.lastHoverWasNativePassthrough) return false
        val crossing = POINTER_EVENTS && pointers.hover(event)
        if (INTEREST) hoverHint(event)
        if (super.dispatchHoverEvent(event) || crossing || INTEREST && hintAnchor != null) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.isTouchExplorationActive() && event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN)) return false
        return EXACT_NATIVE_VIEWS_ENABLED && isPointOverContractOverlay(event)
    }

    private fun releaseVelocityTracker() {
        velocityTracker?.recycle()
        velocityTracker = null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = handleTouch(event, null)

    private fun processTouch(event: MotionEvent, handoffHit: CanvasHitResult?): Boolean {
        if (PRESS_DETAIL) rippleLayer.observeTouch(event)
        val action = event.actionMasked
        if (POINTER_EVENTS) pointers.follow(event)
        if (LAYOUT_PANS && action != MotionEvent.ACTION_MOVE) downHit?.discardPans()
        if (action == MotionEvent.ACTION_DOWN) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan()
            gestures.rememberTouchOrigin(event)
            gestures.pressWaits = false
            if (INTEREST) endHint()
        }
        if (ExactPredictiveBack.ENABLED && predictiveBackTakes(event)) return true
        if (SWIPE_ROWS && action == MotionEvent.ACTION_UP && !dragging) swipes?.rowLift(event.x - downX, event.y - downY)
        if (SLIDERS && action != MotionEvent.ACTION_DOWN && scene.slide(this, event)) return true
        if (SCROLL_ZOOM && action != MotionEvent.ACTION_DOWN && scene.touchZoom(this, event)) return true
        if (TEXT_SELECTION && action != MotionEvent.ACTION_DOWN && scene.touchSelection(this, event)) return true
        if (CONTEXT_MENUS && action != MotionEvent.ACTION_DOWN && scene.touchContext(this, event)) return true
        if (PULL_REFRESH && action == MotionEvent.ACTION_POINTER_DOWN) scene.cancelPull(this)
        // The controller retires its owner on lift. Keep the id for the canvas release.
        val pan = LAYOUT_PANS && gestures.hasActivePan
        val route = action != MotionEvent.ACTION_DOWN && !pan && gestures.hasGestures()
        val owner = if (route) gestures.handoffPointerId else -1
        // The swipe moved the control with the finger and can put it back during the lift.
        val lifted = if (action == MotionEvent.ACTION_UP && gestures.pressWaits) {
            hitTest(gestures.touchX(event) / density, gestures.touchY(event) / density).pressableId
        } else 0
        val decision = if (route) {
            gestures.onTouchEvent(event, SceneNode.EMPTY_INTS, activeScrollId)
        } else TouchDecision.PASS_THROUGH
        if (decision == TouchDecision.IGNORE_POINTER) {
            cancelActivePress()
            return true
        }
        if (decision == TouchDecision.CANCEL_HANDOFF) {
            finishHandoff { cancelScroll() }
            return true
        }
        val index = if (owner < 0) 0 else event.findPointerIndex(owner)
        val tracker = velocityTracker ?: VelocityTracker.obtain().also { velocityTracker = it }
        val x = if (index < 0) 0f else gestures.touchX(event, index)
        val y = if (index < 0) 0f else gestures.touchY(event, index)
        // setLocation shifts every pointer relative to index zero. Never move it to the owner.
        if (index == 0) gestures.addTouchSample(tracker, event, x, y)
        if (index > 0) gestures.addTouchSample(tracker, event, gestures.touchX(event), gestures.touchY(event))
        if (decision == TouchDecision.RELEASE_HANDOFF) {
            finishHandoff { releaseScroll(owner, index) }
            return true
        }
        val claimed = decision == TouchDecision.CLAIMED ||
            (LAYOUT_PANS && pan && gestures.continueLayoutPan(event, tracker))
        if (claimed && (action != MotionEvent.ACTION_CANCEL || owner >= 0)) {
            if (LAYOUT_PANS) downHit?.discardPans()
            if (draggingScroll) cancelScroll()
            dragging = false
            if (INTEREST) endHint()
            if (!gestures.pressWaits) cancelActivePress()
            else if (action == MotionEvent.ACTION_UP) {
                // The place of the moved control decides instead of the slop.
                if (lifted != downTargetId) cancelActivePress()
                releasePress(event, index, x, y, Float.MAX_VALUE)
            }
            lastX = x
            lastY = y
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) finishTouch()
            return true
        }
        when (action) {
            MotionEvent.ACTION_DOWN -> {
                val hits = handoffHit ?: hitTest(event.x / density, event.y / density)
                // The finger holds the scroller that it touches. Any other one is done.
                if (activeScrollId in hits.scrollables) {
                    if (SCROLL_SNAP && (flinging || wheeling)) holdStop()
                    stopForGesture()
                } else letGo()
                if (SCROLL_SNAP) settles?.hold(hits)
                if (TEXT_SELECTION && scene.touchSelection(this, event)) {
                    finishTouch()
                    return true
                }
                downX = event.x
                downY = event.y
                lastX = x
                lastY = y
                dragging = false
                activeScrollAxis = SCROLL_AXIS_NONE
                if ((WEB_FRAMES || nativeViewsEnabled || EXACT_VIDEO_CONTROLS_ENABLED) && handoffHit == null && hits.nativeViewId != 0) {
                    // The canvas does not see the end of this touch.
                    if (SWIPE_ROWS) swipes?.closeRows()
                    downTargetId = 0
                    downTargetGen = 0
                    activeScrollId = 0
                    downHit = null
                    releaseVelocityTracker()
                    if (SCROLL_SNAP) settles?.letSettle()
                    reports.end()
                    return false
                }
                if (CONTEXT_MENUS && scene.holdContext(this, hits, event)) {
                    finishTouch()
                    return true
                }
                downTargetId = hits.pressableId
                downTargetGen = hits.pressableGen
                downTargetRev = scene.revision
                activeScrollId = hits.scrollId
                downHit = hits
                if (LAYOUT_PANS && hits.hasPan) hits.rememberPanDown(event)
                if (passThroughUnclaimedTouches && downTargetId == 0 && activeScrollId == 0 &&
                    !(LAYOUT_PANS && hits.hasPan) && hits.gestures.isEmpty() && !(TEXT_SELECTION && hits.textId != 0) &&
                    !(CONTEXT_MENUS && hits.contextId != 0) && !(POINTER_EVENTS && hits.pointerId != 0) &&
                    !(nativeViewsEnabled && hits.hitAny && hasVisibleNativeViewAt?.invoke(event.x, event.y) == true)
                ) {
                    // The game behind the page gets the touch, so its canvas takes the keys now.
                    if (KEY_SURFACES) focusKeys(hits.keysId)
                    releaseVelocityTracker()
                    return false
                }
                if (gestures.hasGestures()) {
                    gestures.onTouchEvent(event, hits.gestureChain(), hits.scrollId)
                }
                if (SLIDERS) scene.holdSlider(this, hits, event)
                if (SCROLL_ZOOM) scene.holdZoom(this, hits, event)
                if (TEXT_SELECTION) scene.holdText(this, hits, event)
                if (INTEREST) holdHint(hits, event)
                val pressed = scene.nodes[downTargetId]
                if (downTargetId != 0 && pressed != null && hits.pressableW > 0f && hits.pressableH > 0f &&
                    (!EXACT_VIDEO_CONTROLS_ENABLED || hits.videoTap == null) &&
                    !(PRESS_FEEDBACK && press?.press(pressed, hits) == true)
                ) {
                    ripple.pressNode(
                        scene,
                        pressed,
                        hits,
                        primitives.contentColour(scene, pressed, ink()),
                        gestures.transformFor(downTargetId),
                    )
                    followRipple()
                }
                // A text field or a native view that hands over a touch already has its start.
                if (POINTER_EVENTS && handoffHit == null) pointers.began(hits.pointerId, event)
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> {
                if (INTEREST) endHint()
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                // The finger can leave the tap radius and return within one batch.
                for (i in 0 until event.historySize) {
                    if (downTargetId == 0 && !(CONTEXT_MENUS && downHit?.contextId != 0) && !INTEREST) break
                    val dx = event.getHistoricalX(i) - event.x + x - downX
                    val dy = event.getHistoricalY(i) - event.y + y - downY
                    if (exceededTouchSlop(dx, dy, touchSlop.toFloat())) cancelActivePress()
                }
                val starting = !dragging
                val totalDx = abs(x - downX)
                val totalDy = abs(y - downY)
                if (starting && exceededTouchSlop(totalDx, totalDy, touchSlop.toFloat())) {
                    var lock = downHit?.choose(scene, x - downX, y - downY) ?: ScrollAxisLock(0, SCROLL_AXIS_NONE)
                    if (gestures.claimDrag(downHit, event, downX, downY, lock.nodeId != 0)) {
                        if (NATIVE_SLOTS) keepDrag()
                        if (LAYOUT_PANS && gestures.hasActivePan) {
                            gestures.startPanVelocity(tracker, event, downHit)
                            downHit = null
                        }
                        cancelActivePress()
                        return true
                    }
                    if (PULL_REFRESH) lock = scene.beginPull(downHit, lock, x - downX, y - downY, event.pointerCount)
                    if (lock.nodeId != 0) {
                        if (NATIVE_SLOTS) keepDrag()
                        activeScrollId = lock.nodeId
                        activeScrollAxis = lock.axis
                        if (KEYBOARD_DISMISSAL) scene.nodes[lock.nodeId]?.let {
                            scene.keyboardDismissal.dragBegan(this, it, lock.axis == SCROLL_AXIS_X)
                        }
                        if (SCROLL_DRAGS) scene.nodes[lock.nodeId]?.let { drags?.began(it) }
                        if (SWIPE_ROWS && lock.axis == SCROLL_AXIS_X) scene.nodes[lock.nodeId]?.let { swipes?.rowMoves(it) }
                        if (LIST_PLACEMENT && lock.axis == scene.placementAxis(lock.nodeId)) {
                            downHit?.let { scene.placements.begin(scene, activeScrollId, it) }
                        }
                    }
                    if (LAYOUT_PANS) downHit?.discardPans()
                    dragging = true
                    if (POINTER_EVENTS && lock.nodeId != 0) pointers.takeAway()
                    cancelActivePress()
                }
                if (draggingScroll) {
                    val node = scene.nodes[activeScrollId]
                    if (node != null) {
                        val across = activeScrollAxis == SCROLL_AXIS_X
                        if (SCROLL_SNAP && starting) {
                            settles?.take(node)
                            settles?.letSettle()
                            scene.beginSnap(node, across, scroller, density)
                        }
                        val delta = if (across) canvasScrollDelta(x, lastX, downX, touchSlop, starting)
                            else canvasScrollDelta(y, lastY, downY, touchSlop, starting).let {
                                if (KEYBOARD_DISMISSAL) scene.keyboardDismissal.dragMoved(node, y, it / density) * density else it
                            }.let { if (PULL_REFRESH) scene.pull(node, it / density) * density else it }
                        val prev = if (across) node.scrollX else node.scrollY
                        val start = scene.scrollStart(node, across)
                        val limit = scene.scrollLimit(node, across)
                        val next = (prev - delta / density).coerceIn(start, limit)
                        if (next != prev) {
                            moveAlong(node, across, next)
                            reportVelocity(abs(delta) * 60f)
                        } else {
                            val edge = when {
                                delta > 0 && prev <= start -> if (across) edges.left else edges.top
                                delta < 0 && prev >= limit -> if (across) edges.right else edges.bottom
                                else -> null
                            }
                            val span = if (across) width else height
                            edge?.onPull(abs(delta) / span.coerceAtLeast(1))
                        }
                        invalidate()
                    }
                }
                lastX = x
                lastY = y
                return true
            }
            MotionEvent.ACTION_UP -> {
                if (KEY_SURFACES && !dragging &&
                    !exceededTouchSlop(abs(x - downX), abs(y - downY), touchSlop.toFloat())
                ) downHit?.let { focusKeys(it.keysId) }
                if (INTEREST) liftHint(event)
                if (draggingScroll) releaseScroll(owner, index) else releasePress(event, index, x, y, touchSlop.toFloat())
                finishTouch()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                cancelActivePress()
                cancelScroll()
                finishTouch()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private fun releasePress(event: MotionEvent, index: Int, x: Float, y: Float, slop: Float) {
        val video = if (EXACT_VIDEO_CONTROLS_ENABLED) downHit?.videoTap else null
        if (!shouldFirePressOnUp(dragging, downTargetId, downTargetGen, scene, downX, downY, x, y, slop, video)) {
            if (downTargetId != 0) cancelActivePress()
            return
        }
        if (video != null) return video.tap()
        ripple.release()
        if (PRESS_FEEDBACK) press?.release()
        val atom = if (INLINE_ATOMS) downHit?.atom else null
        if (INLINE_ATOMS && atom != null) {
            pressAtom(downTargetId, atom, event.metaState)
        } else if (PRESS_DETAIL && event.isFromSource(InputDevice.SOURCE_CLASS_POINTER) && scene.recordsPress(downTargetId)) {
            val detail = rippleLayer.releaseCount(event, downTargetId, downTargetGen)
            val sample = gestures.pressSample(this, event, index, downTargetId, detail)
            onGestureCommit(downTargetRev, downTargetId, downTargetGen, ACTIVATE, sample)
        } else {
            onPress(downTargetRev, downTargetId, downTargetGen)
        }
    }

    internal val draggingScroll get() = dragging && activeScrollId != 0 && activeScrollAxis != SCROLL_AXIS_NONE
    private val capturedScroll get() = if (draggingScroll) activeScrollId else 0
    internal val movingScroll get() = if (flinging || wheeling) activeScrollId else gestures.autoScrollListId

    /**
     * A control takes the rest of this touch from the page and its gestures. As in a browser, the
     * elements around a slider still hear the pointer that moves it.
     */
    internal fun yieldTouch(event: MotionEvent, keepsPointer: Boolean = false) {
        parent?.requestDisallowInterceptTouchEvent(true)
        if (POINTER_EVENTS && !keepsPointer) pointers.takeAway()
        if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
        if (gestures.hasGestures()) {
            event.dispatchCancel { gestures.onTouchEvent(it, SceneNode.EMPTY_INTS, activeScrollId) }
        }
        finishHandoff {}
    }

    private inline fun finishHandoff(endScroll: () -> Unit) {
        if (LAYOUT_PANS) downHit?.discardPans()
        cancelActivePress()
        if (draggingScroll) endScroll()
        finishTouch()
    }

    internal fun releaseScroll(owner: Int, index: Int) {
        edges.release()
        val node = scene.nodes[activeScrollId]
        val across = activeScrollAxis == SCROLL_AXIS_X
        val velocity = if (PULL_REFRESH && scene.releasePull(this)) 0f
            else velocityTracker.scrollVelocity(owner, index, across, maxFlingVel)
        if (KEYBOARD_DISMISSAL) scene.keyboardDismissal.dragEnded(-velocity)
        if (node != null && scene.canReplayScroll(node, renderRootOverride) &&
            scroller.releaseScroll(scene, node, across, velocity, minFlingVel, density)
        ) {
            flinging = true
            if (SCROLL_SNAP) scene.beginGlide(scroller, density)
            reportVelocity(velocity)
            postOnAnimation(flingRunnable)
        } else {
            reportVelocity(0f)
            reports.flush(renderRootOverride, captured = capturedScroll)
        }
        if (SCROLL_DRAGS) drags?.ended(across, velocity, scroller.takeIf { flinging })
    }

    private fun cancelScroll() {
        if (KEYBOARD_DISMISSAL) scene.keyboardDismissal.dragEnded(0f)
        if (SCROLL_DRAGS) drags?.ended()
        if (PULL_REFRESH) scene.cancelPull(this)
        if (SCROLL_SNAP) holdStop()
        if (LIST_PLACEMENT && activeScrollAxis == scene.placementAxis(activeScrollId)) restPlaced()
        val captured = capturedScroll
        activeScrollAxis = SCROLL_AXIS_NONE
        edges.release()
        reportVelocity(0f)
        reports.flush(renderRootOverride, captured = captured)
    }

    private fun finishTouch() {
        if (LIST_PLACEMENT && !flinging && activeScrollAxis == scene.placementAxis(activeScrollId)) {
            restPlaced()
        }
        dragging = false
        if (SCROLL_SNAP) settles?.letSettle()
        // Keep the original mount identity through the last fling frame.
        if (!flinging) {
            activeScrollAxis = SCROLL_AXIS_NONE
            downHit = null
            reports.end()
        }
        downTargetId = 0
        downTargetGen = 0
        releaseVelocityTracker()
    }

    internal fun onKeyframesShown() = ax.onKeyframesShown()

    /** Images under a box that a fade no longer shows need no load. */
    internal fun onFadeEnded() = onLocalScroll()

    fun enableImmediateLiveAnnouncements() = ax.enableImmediateLiveAnnouncements()

    fun syncAccessibilityTrackingBeforeDelta() {
        ax.syncTrackingBeforeDelta()
        if (NATIVE_SLOTS) inSlots { it.syncAccessibilityTrackingBeforeDelta() }
    }

    /** `active` is false under any dialog. A popover leaves the surface under it to accessibility services. */
    fun onSurfaceActivityChanged(active: Boolean) {
        if (LAYOUT_PANS && !active) gestures.cancelLayoutPan(downHit, drain = true)
        if (!active) takeAwayPointers()
        if (INTEREST && !active) endHint()
        ax.onSurfaceActivityChanged(isAnnouncementSurfaceActive())
        if (NATIVE_SLOTS) inSlots { it.onSurfaceActivityChanged(active) }
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (MOTION_RESULTS) scene.motionResults?.schedule(this)
        // Go on, before the next draw, with the keyframes that nobody could see.
        if (KEYFRAMES && visibility == VISIBLE) {
            // Uptime stopped during sleep. Rejoin the session clock before drawing.
            if (ANIMATION_START) gestures.rejoinSession()
            gestures.syncFromScene()
        }
        if (LAYOUT_PANS && visibility != VISIBLE) gestures.cancelLayoutPan(downHit, drain = true)
        if (visibility != VISIBLE) takeAwayPointers()
        if (INTEREST && visibility != VISIBLE) endHint()
        ax.onSurfaceVisibilityChanged(visibility == VISIBLE)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (ExactPredictiveBack.ENABLED && (w != oldw || h != oldh)) {
            pbRender?.discardExitSnapshot(resized = true)
            if (predictiveBack?.isActive == true) notifyPredictiveBackTransform()
        }
        if ((w != oldw || h != oldh) && w > 0 && h > 0) {
            ax.onVisibilityGeometryChanged()
            if ((EXACT_NATIVE_VIEWS_ENABLED && nativeViewsEnabled) || videoTransformListener != null) {
                post { gestures.onTransformUpdated?.invoke() }
            }
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        ripple.layout()
        if (changed) ax.markGeometryStale()
        if (right > left && bottom > top) {
            ax.onLaidOut()
        }
    }

    override fun onDetachedFromWindow() {
        if (INTEREST) endHint()
        touchOwner = -1
        if (TEXT_SELECTION) scene.endSelection(this)
        if (SWIPE_ROWS) swipes?.finishRows()
        cancelActiveInteractionForPredictiveBack()
        if (SCROLL_SNAP) settles?.land()
        if (ExactPredictiveBack.ENABLED) cancelPredictiveBackImmediate(clearGestureFence = true)
        if (PRESS_FEEDBACK) press?.clear()
        if (HOVER_LOOK) hover?.clear()
        if (PRESS_DETAIL) rippleLayer.tag = null
        ax.detach()
        super.onDetachedFromWindow()
        symbols.clear()
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = ax

    internal fun focusSheetStart() = ax.focusSheetStart()

    internal fun focusedAccessibilityTarget(): Long = ax.focusedTarget()

    internal fun restoreAccessibilityTarget(packed: Long): Boolean = ax.restoreFocusTarget(packed)

    internal fun exportAccessibilityLiveState(): CanvasAccessibility.SavedLiveTrackingState = ax.exportLiveState()

    internal fun importAccessibilityLiveState(state: CanvasAccessibility.SavedLiveTrackingState?) = ax.importLiveState(state)

    internal data class ScrollAxisLock(val nodeId: Int, val axis: Int)
    internal data class ScrollStepResult(val nextX: Float, val nextY: Float)

    internal companion object {
        private const val LONG_PRESS = 15
        private const val MAX_RENDER_NODE_PX = 4096f
        internal const val PUNCH_SKIP_HIDDEN = -2
        const val SCROLL_AXIS_NONE = 0
        const val SCROLL_AXIS_Y = 1
        const val SCROLL_AXIS_X = 2
    }
}

/** A point of this canvas in the page. A popover can own a smaller window. Both canvases share screen coordinates. */
internal fun ExactCanvasView.pagePoint(x: Float, y: Float): Pair<Float, Float> {
    val viewport = pressViewport ?: return x to y
    val origin = IntArray(2).also(::getLocationOnScreen)
    val base = IntArray(2).also(viewport::getLocationOnScreen)
    return x + (origin[0] - base[0]) / density to y + (origin[1] - base[1]) / density
}
