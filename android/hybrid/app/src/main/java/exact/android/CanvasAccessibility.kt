package exact.android

import android.graphics.Matrix
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import exact.android.ExactCanvasView.Companion.SCROLL_AXIS_NONE
import exact.android.ExactCanvasView.Companion.SCROLL_AXIS_X
import exact.android.ExactCanvasView.Companion.SCROLL_AXIS_Y
import kotlin.math.roundToInt

internal interface VideoControlsOverlay

/**
 * The canvas's virtual accessibility tree: one node per element on screen now, outside every
 * inert route and every later opaque sibling, at the bounds the canvas draws it (a clip, a
 * split column and a gesture's translation applied). Accessibility focus, clicks and moves
 * reach only such a node, and each sends its event from that virtual node.
 */
internal class CanvasAccessibility(
    internal val view: ExactCanvasView,
    internal val scene: SceneState,
    internal val gestures: GestureController,
    private val onPress: (Long, Int, Int) -> Unit,
    private val onScrollAction: (SceneNode, ExactCanvasView.ScrollStepResult) -> Unit,
) : NodeViewProvider() {
    internal class VisibleRect(val parent: Int, val bounds: Rect)

    private val density = view.resources.displayMetrics.density
    private val axManager = view.context.getSystemService(AccessibilityManager::class.java)
    internal val screenLoc = IntArray(2)
    private val tmpScreenLoc = IntArray(2)
    internal val absRects = HashMap<Int, VisibleRect>(256)
    internal var exposedLiveIds: ArrayList<Int>? = null
    internal var liveReadingRank: HashMap<Int, Int>? = null
    internal val childIds = HashMap<Int, ArrayList<Int>>(256)
    private val reorderTargets = HashMap<Int, ArrayList<Pair<Long, String>>>(16)
    internal class ScopedLiveSnapshot(val generation: Int, val text: String)
    internal var scopedLiveSnapshots: HashMap<Int, ScopedLiveSnapshot>? = null
    internal var liveTracker: LiveRegionTracker? = null
    internal var liveBaselineInitialized = false
    internal var immediateInitialAnnouncements = false
    internal var lastSurfaceActive = false
    private var hasVisibleIndex = false
    internal var liveFlushPosted = false
    private var lastAxRevision = -1L
    private var lastStateEventSeq = -1L
    private var axFocusedId: Int = HOST_VIEW_ID
    private var axFocusedGeneration: Int = 0
    private var pendingRestoreAxTarget: Long = 0L
    private var hoveredVirtualId: Int = HOST_VIEW_ID
    private val savedAxFocusByVisit = HashMap<Long, Long>(4)

    internal val liveFlushRunnable = Runnable { flushPendingLiveRegions() }

    // Set whenever geometry, scroll, gesture, or accessibility topology changes:
    // the next accessibility query rebuilds the tree from what is on screen.
    var stale = true

    internal val enabled: Boolean get() = axManager?.isEnabled == true

    internal fun isSurfaceExposed(): Boolean = view.isAnnouncementSurfaceActive()

    private fun isDeliverableSurface(): Boolean =
        enabled && view.isAttachedToWindow && view.windowVisibility == View.VISIBLE && isSurfaceExposed()

    // A revision or a local scroll tells a service to read the tree again, at most once per
    // interval: the first at once, the rest of a burst in one trailing event.
    private inner class Coalesced(private val send: () -> Unit) : Runnable {
        private var lastMs = -EVENT_INTERVAL_MS
        private var posted = false

        fun request() {
            if (!isDeliverableSurface() || posted) return
            val wait = lastMs + EVENT_INTERVAL_MS - SystemClock.uptimeMillis()
            if (wait <= 0L) {
                run()
            } else {
                posted = true
                view.postDelayed(this, wait)
            }
        }

        override fun run() {
            posted = false
            lastMs = SystemClock.uptimeMillis()
            if (isDeliverableSurface()) send()
        }

        fun cancel() {
            if (posted) {
                posted = false
                view.removeCallbacks(this)
            }
        }
    }

    private val contentChange = Coalesced {
        if (!view.isAttachedToWindow) return@Coalesced
        val event = newAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        event.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
        view.sendAccessibilityEventUnchecked(event)
    }
    private var scrolledId = 0
    private val scrollChange = Coalesced {
        val node = scene.nodes[scrolledId]
        if (node != null) {
            sendVirtual(node.id, AccessibilityEvent.TYPE_VIEW_SCROLLED) { event ->
                event.scrollX = (scene.shownScrollX(node) * density).roundToInt()
                event.maxScrollX = (node.maxScrollX * density).roundToInt()
                event.scrollY = (node.scrollY * density).roundToInt()
                event.maxScrollY = (node.maxScrollY * density).roundToInt()
            }
        }
        if (scene.liveRegionIds.isNotEmpty() || liveTracker != null) {
            stale = true
            reconcileLiveRegions(force = true)
        }
        contentChange.request()
    }
    private val geometryReconcile = Coalesced {
        if (scene.liveRegionIds.isNotEmpty() || liveTracker != null) {
            stale = true
            reconcileLiveRegions(force = true)
        }
        contentChange.request()
    }

    fun enableImmediateLiveAnnouncements() {
        if (!enabled) return
        immediateInitialAnnouncements = true
        liveBaselineInitialized = true
        liveTracker?.enableImmediateAnnouncements()
    }

    internal class SavedLiveTrackingState(
        val tracker: LiveRegionTracker?,
        val baselineInitialized: Boolean,
        val immediateInitialAnnouncements: Boolean,
    )

    internal fun exportLiveState(): SavedLiveTrackingState {
        cancelLiveFlush()
        val tracker = liveTracker
        liveTracker = null
        return SavedLiveTrackingState(tracker, liveBaselineInitialized, immediateInitialAnnouncements)
    }

    internal fun importLiveState(state: SavedLiveTrackingState?) {
        if (state == null || !enabled) return
        liveTracker = state.tracker
        liveBaselineInitialized = state.tracker?.baselineInitialized ?: state.baselineInitialized
        immediateInitialAnnouncements = state.immediateInitialAnnouncements
    }

    private fun syncSceneTracking(): Boolean {
        val active = enabled
        if (active) {
            scene.enableAccessibilityTracking()
        } else {
            scene.disableAccessibilityTracking()
        }
        return active
    }

    internal fun resetLiveTracking() {
        cancelLiveFlush()
        liveTracker = null
        scopedLiveSnapshots?.clear()
        liveBaselineInitialized = immediateInitialAnnouncements
        lastSurfaceActive = false
    }

    private fun deactivateSurfaceAccessibility() {
        lastSurfaceActive = false
        cancelQueuedAnnouncements()
        scopedLiveSnapshots?.clear()
        hoveredVirtualId = HOST_VIEW_ID
        if (axFocusedId != HOST_VIEW_ID) {
            val lost = axFocusedId
            val target = focusedTarget()
            if (target != 0L) pendingRestoreAxTarget = target
            axFocusedId = HOST_VIEW_ID
            axFocusedGeneration = 0
            sendVirtual(lost, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
        }
        stale = true
    }

    internal fun cancelQueuedAnnouncements() {
        contentChange.cancel()
        scrollChange.cancel()
        geometryReconcile.cancel()
        cancelLiveFlush()
    }

    fun syncTrackingBeforeDelta() {
        val active = syncSceneTracking()
        if (!active) {
            if (liveTracker != null || liveFlushPosted || scopedLiveSnapshots?.isNotEmpty() == true ||
                liveBaselineInitialized != immediateInitialAnnouncements
            ) {
                resetLiveTracking()
            }
            return
        }
        if (!liveBaselineInitialized && canAnnounceSurface()) {
            stale = true
            reconcileLiveRegions(force = true)
        }
    }

    fun onVisibilityGeometryChanged() {
        stale = true
        if (isDeliverableSurface() && (scene.liveRegionIds.isNotEmpty() || liveTracker != null)) {
            geometryReconcile.request()
        }
    }

    /** Keyframes showed or hid a box between two revisions. */
    fun onKeyframesShown() {
        stale = true
        geometryReconcile.request()
    }

    fun markGeometryStale() {
        stale = true
    }

    fun onSceneUpdated() {
        val active = syncSceneTracking()
        if (!active) {
            stale = true
            if (liveTracker != null || liveFlushPosted || scopedLiveSnapshots?.isNotEmpty() == true ||
                liveBaselineInitialized != immediateInitialAnnouncements
            ) {
                resetLiveTracking()
            }
            return
        }
        val affected = if (stale || scene.axTopologyChanged || !hasVisibleIndex) {
            stale = true
            null
        } else {
            lastAxRevision = scene.revision
            val touchedLive = collectAffectedLiveRegions()
            pruneScopedLiveSnapshots(touchedLive)
            touchedLive
        }
        reconcileLiveRegions(force = false, precomputedAffected = affected)
        emitStateChangeEvents()
        maybeRestorePendingAxFocus()
        reconcileSavedVisitFocus()
        contentChange.request()
    }

    internal fun isRestoreSurfaceReady(): Boolean =
        view.isAttachedToWindow && view.windowVisibility == View.VISIBLE &&
            view.width > 0 && view.height > 0 && isSurfaceExposed()

    private fun maybeRestorePendingAxFocus() {
        val pending = pendingRestoreAxTarget
        if (pending == 0L) return
        if (!enabled) {
            pendingRestoreAxTarget = 0L
            return
        }
        if (isRestoreSurfaceReady()) {
            pendingRestoreAxTarget = 0L
            restoreFocusTarget(pending)
        }
    }

    private fun reconcileSavedVisitFocus() {
        // A section can close in a sheet too, which saves no visits.
        if (DISCLOSURES && enabled && stale && axFocusedId != HOST_VIEW_ID && isRestoreSurfaceReady()) {
            refresh()
            maybeRestorePendingAxFocus()
        }
        if (!enabled || view.renderRootOverride != 0 || !isRestoreSurfaceReady()) return
        if (stale && (axFocusedId != HOST_VIEW_ID || savedAxFocusByVisit.isNotEmpty())) {
            refresh()
        }
        if (axFocusedId != HOST_VIEW_ID || savedAxFocusByVisit.isEmpty()) return
        val iter = savedAxFocusByVisit.entries.iterator()
        while (iter.hasNext()) {
            val (_, packed) = iter.next()
            val nid = (packed ushr 32).toInt()
            val gen = packed.toInt()
            val n = scene.nodes[nid]
            if (n != null && n.generation == gen && absRects.containsKey(nid)) {
                axFocusedId = nid
                axFocusedGeneration = gen
                if (sendVirtual(nid, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)) {
                    iter.remove()
                    pendingRestoreAxTarget = 0L
                    view.invalidate()
                } else {
                    axFocusedId = HOST_VIEW_ID
                    axFocusedGeneration = 0
                }
                break
            }
        }
    }

    fun onSurfaceActivityChanged(active: Boolean) = syncSurfaceState(active)

    fun onSurfaceVisibilityChanged(visible: Boolean) = syncSurfaceState(visible)

    private fun syncSurfaceState(active: Boolean) {
        syncSceneTracking()
        if (!active) {
            deactivateSurfaceAccessibility()
        } else {
            val reactivated = !lastSurfaceActive
            if (reactivated) {
                stale = true
                reconcileLiveRegions(force = true)
            }
            maybeRestorePendingAxFocus()
            reconcileSavedVisitFocus()
            if (reactivated) contentChange.request()
        }
    }

    fun onLaidOut() {
        if (!syncSceneTracking()) return
        if (!lastSurfaceActive && (scene.liveRegionIds.isNotEmpty() || !liveBaselineInitialized || immediateInitialAnnouncements)) {
            stale = true
            reconcileLiveRegions(force = true)
        }
        maybeRestorePendingAxFocus()
        reconcileSavedVisitFocus()
    }

    fun detach() {
        cancelQueuedAnnouncements()
        resetLiveTracking()
        axFocusedId = HOST_VIEW_ID
        axFocusedGeneration = 0
        hoveredVirtualId = HOST_VIEW_ID
        pendingRestoreAxTarget = 0L
        hasVisibleIndex = false
        lastStateEventSeq = -1L
    }

    private fun emitStateChangeEvents() {
        if (scene.axStateChanged.isEmpty() || lastStateEventSeq == scene.axDeltaSeq || !canAnnounceSurface()) return
        lastStateEventSeq = scene.axDeltaSeq
        refresh()
        for ((id, changeBits) in scene.axStateChanged) {
            if (!absRects.containsKey(id)) continue
            var types = 0
            if ((changeBits and AX_CHANGE_EXPANDED) != 0) {
                types = types or if (Build.VERSION.SDK_INT >= 36) {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_EXPANDED
                } else {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_UNDEFINED
                }
            }
            if ((changeBits and AX_CHANGE_INVALID) != 0) {
                types = types or if (Build.VERSION.SDK_INT >= 34) {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_CONTENT_INVALID
                } else {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_UNDEFINED
                }
            }
            if ((changeBits and AX_CHANGE_CHECKED) != 0) {
                types = types or if (Build.VERSION.SDK_INT >= 36) {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_CHECKED
                } else {
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_UNDEFINED
                }
                if (STATE_WORDS && Build.VERSION.SDK_INT >= 30 && scene.nodes[id]?.isTwoState == true) {
                    types = types or AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION
                }
            }
            if ((changeBits and AX_CHANGE_VALUE) != 0) {
                // TalkBack hears this type on earlier versions of Android too.
                types = types or AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION
            }
            sendVirtual(id, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) { event ->
                event.contentChangeTypes = types
            }
        }
    }

    fun scrolled(node: SceneNode) {
        stale = true
        scrolledId = node.id
        scrollChange.request()
    }

    private fun rebuildVisibleIndex() {
        stale = false
        hasVisibleIndex = true
        lastAxRevision = scene.revision
        exposedLiveIds?.clear()
        liveReadingRank?.clear()
        absRects.clear()
        childIds.clear()
        if (NODE_VIEWS) nodeViews.clear()
        view.getLocationOnScreen(screenLoc)
        val hasActiveModal = scene.hasActiveModalEntry()
        val covers = AccessibilityOcclusion(
            view.height / density, if (EXIT_MOTION) view::restingTransform else gestures::transformFor,
        )
        val onlyRoot = view.renderRootOverride
        if (onlyRoot != 0) {
            val root = scene.nodes[onlyRoot]
            if (root != null && !scene.isEffectivelyAxHidden(onlyRoot)) {
                val colX = scene.columnOf(onlyRoot)?.colX ?: 0f
                val shifted = Matrix().apply { preTranslate(-root.shownX - colX - scene.transforms.dx(root), -root.shownY - scene.transforms.dy(root)) }
                collectAx(root, shifted, 1f, 0, 0, view.width, view.height, HOST_VIEW_ID, hasActiveModal, covers, allowDialogRoot = true)
            }
        } else {
            val identity = Matrix()
            for (rootId in scene.roots) {
                val root = scene.nodes[rootId] ?: continue
                collectAx(root, identity, 1f, 0, 0, view.width, view.height, HOST_VIEW_ID, hasActiveModal, covers)
            }
        }
        // A handle's move targets are read when its node is; they last while it is exposed.
        reorderTargets.keys.retainAll(absRects.keys)
        pruneScopedLiveSnapshots()
        if (axFocusedId != HOST_VIEW_ID &&
            (!absRects.containsKey(axFocusedId) || scene.nodes[axFocusedId]?.generation != axFocusedGeneration)
        ) {
            val lost = axFocusedId
            val lostGen = axFocusedGeneration
            if (view.renderRootOverride == 0) {
                val lostNode = scene.nodes[lost]
                if (lostNode != null && lostNode.generation == lostGen && scene.isHiddenByCoverOrInert(lost)) {
                    val visit = scene.enclosingEntryVisit(lost)
                    if (scene.hasEntryVisit(visit)) {
                        savedAxFocusByVisit[visit] = packTarget(lost, lostGen)
                    }
                }
            }
            axFocusedId = HOST_VIEW_ID
            axFocusedGeneration = 0
            sendVirtual(lost, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
            val opener = if (DISCLOSURES) scene.openerOf(lost) else null
            if (DISCLOSURES && opener != null) {
                savedAxFocusByVisit.remove(scene.enclosingEntryVisit(lost))
                pendingRestoreAxTarget = packTarget(opener.id, opener.generation)
            }
        }
        if (savedAxFocusByVisit.isNotEmpty()) {
            savedAxFocusByVisit.entries.removeIf { (visit, packed) ->
                val nid = (packed ushr 32).toInt()
                val gen = packed.toInt()
                !scene.hasEntryVisit(visit) || scene.nodes[nid]?.generation != gen
            }
        }
        if (!liveBaselineInitialized && canAnnounceSurface()) {
            scene.enableAccessibilityTracking()
            if (scene.liveRegionIds.isNotEmpty()) {
                val tracker = liveTracker ?: LiveRegionTracker(baselineInitialized = false).also {
                    liveTracker = it
                }
                tracker.reconcile(
                    scene = scene,
                    exposedOrder = exposedLiveIds ?: emptyList(),
                    exposedSet = absRects.keys,
                    nowMs = SystemClock.uptimeMillis(),
                    renderRootOverride = view.renderRootOverride,
                    readingRank = liveReadingRank,
                    transformFor = covers.transformFor,
                ) { _, _ -> false }
            }
            liveBaselineInitialized = true
            immediateInitialAnnouncements = false
            lastSurfaceActive = true
        }
    }

    fun focusSheetStart() {
        if (!isTouchExplorationActive() || !isRestoreSurfaceReady() || focusedTarget() != 0L) return
        refresh()
        fun first(parent: Int): SceneNode? {
            for (id in childIds[parent].orEmpty()) {
                val node = scene.nodes[id] ?: continue
                if (NODE_VIEWS && id !in absRects) {
                    if (node.isEditable && nodeViews[id] != null) return node
                    continue
                }
                if (node.isPressable || node.label.isNotEmpty() || node.kind == KIND_TEXT && node.text.isNotBlank()) {
                    return node
                }
                first(id)?.let { return it }
            }
            return null
        }
        first(HOST_VIEW_ID)?.let {
            if (NODE_VIEWS && it.id !in absRects) {
                nodeViews[it.id]?.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
            } else {
                restoreFocusTarget(packTarget(it.id, it.generation))
            }
        }
    }

    fun focusedTarget(): Long {
        val id = axFocusedId
        if (id != HOST_VIEW_ID) {
            val gen = scene.nodes[id]?.generation ?: return 0L
            return if (gen == axFocusedGeneration) packTarget(id, gen) else 0L
        }
        val pending = pendingRestoreAxTarget
        if (pending == 0L) return 0L
        val nid = (pending ushr 32).toInt()
        val gen = pending.toInt()
        return if (scene.nodes[nid]?.generation == gen) pending else 0L
    }

    fun restoreFocusTarget(packed: Long): Boolean {
        if (packed == 0L) return false
        if (!enabled) {
            pendingRestoreAxTarget = 0L
            return false
        }
        if (!isRestoreSurfaceReady()) {
            pendingRestoreAxTarget = packed
            return false
        }
        pendingRestoreAxTarget = 0L
        val nid = (packed ushr 32).toInt()
        val gen = packed.toInt()
        refresh()
        if (axFocusedId == nid && axFocusedGeneration == gen) return true
        // Never steal active TalkBack focus from another live virtual node.
        if (axFocusedId != HOST_VIEW_ID) return false
        val node = exposed(nid) ?: return false
        if (node.generation != gen) return false
        if (savedAxFocusByVisit.isNotEmpty()) {
            savedAxFocusByVisit.remove(scene.enclosingEntryVisit(nid))
        }
        axFocusedId = nid
        axFocusedGeneration = gen
        if (!sendVirtual(nid, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)) {
            axFocusedId = HOST_VIEW_ID
            axFocusedGeneration = 0
            pendingRestoreAxTarget = packed
            return false
        }
        view.invalidate()
        return true
    }

    private fun packTarget(nodeId: Int, generation: Int): Long =
        (nodeId.toLong() shl 32) or (generation.toLong() and 0xFFFFFFFFL)

    internal fun refresh() {
        if (!stale && lastAxRevision == scene.revision) {
            view.getLocationOnScreen(tmpScreenLoc)
            if (tmpScreenLoc[0] == screenLoc[0] && tmpScreenLoc[1] == screenLoc[1]) return
        }
        rebuildVisibleIndex()
    }

    private fun collectAx(
        node: SceneNode,
        parentMatrix: Matrix,
        parentAlpha: Float,
        clipL: Int,
        clipT: Int,
        clipR: Int,
        clipB: Int,
        axParent: Int,
        hasActiveModal: Boolean,
        covers: AccessibilityOcclusion,
        allowDialogRoot: Boolean = false,
    ) {
        if ((NATIVE_CONTROLS && node.nativeControl) || node.isCovered || (node.isDialogRoot && !allowDialogRoot) || node.isAxHidden || node.id == gestures.hiddenReorderRowId) return
        if (node.inert && !hasActiveModal) return
        val gt = if (EXIT_MOTION) view.restingTransform(node.id) else gestures.transformFor(node.id)
        if (gt != null && gt.collapsed) return
        val effAlpha = parentAlpha * node.foundOpacity(gt)
        if (effAlpha <= 0f) return
        val column = scene.columnOf(node.id)
        val h = gt.heightOr(node.shownHeight)
        val nodeMatrix = ClipMatrix(parentMatrix)
        nodeMatrix.preTranslate(node.shownX + (column?.colX ?: 0f) + scene.transforms.dx(node) + (gt?.tx ?: 0f), node.shownY + scene.transforms.dy(node) + (gt?.ty ?: 0f))
        if (!scene.transforms.preBox(nodeMatrix, node, gt, h)) return
        val box = RectF(0f, 0f, node.shownWidth, h)
        if (ROUNDED_CLIPS) nodeMatrix.mapVisible(box, density) else nodeMatrix.mapRect(box)
        val l = (box.left * density).roundToInt()
        val t = (box.top * density).roundToInt()
        val r = (box.right * density).roundToInt()
        val b = (box.bottom * density).roundToInt()
        // A split column's entry is drawn clipped to its column, as are its descendants.
        var ownL = clipL
        var ownT = clipT
        var ownR = clipR
        var ownB = clipB
        if (column != null) {
            val colBox = RectF(0f, 0f, column.colW, maxOf(h, view.height / density))
            nodeMatrix.mapRect(colBox)
            ownL = maxOf(ownL, (colBox.left * density).roundToInt())
            ownT = maxOf(ownT, (colBox.top * density).roundToInt())
            ownR = minOf(ownR, (colBox.right * density).roundToInt())
            ownB = minOf(ownB, (colBox.bottom * density).roundToInt())
        }
        val inOwnBounds = r > ownL && b > ownT && l < ownR && t < ownB
        if (!inOwnBounds && (node.isScrollable || node.clipEnabled || node.children.isEmpty() ||
                (node.id !in scene.gestureAncestors && !scene.isOverflowAncestor(node.id)))) return
        // What a clip leaves on screen is the node's bounds; a node with nothing on screen,
        // or covered by a later opaque sibling, is not exposed, though its children may be.
        val vl = maxOf(l, ownL)
        val vt = maxOf(t, ownT)
        val vr = minOf(r, ownR)
        val vb = minOf(b, ownB)
        if (ROUNDED_CLIPS) nodeMatrix.clipChildren(scene, node, h, density, ownL, ownT, ownR, ownB)
        // An editable node's element is its native EditText, listed below and never a second virtual one.
        // Likewise a mounted native view exposes its real Android View hierarchy.
        val controls = EXACT_VIDEO_CONTROLS_ENABLED && node.kind == KIND_VIDEO &&
            scene.videoControls?.invoke(node.id)?.accessibilityView != null
        val hasView = NODE_VIEWS && node.id in nodeViews
        val stops = exposes(scene, node)
        val expose = !node.inert && vr > vl && vb > vt && (controls || hasView || stops) && !scene.coveredByLaterSibling(
            node.id,
            vl / density,
            vt / density,
            vr / density,
            vb / density,
            covers.transformFor,
            view.height / density,
            rootOverride = view.renderRootOverride,
            hiddenReorderRowId = if (EXACT_NATIVE_VIEWS_ENABLED) gestures.hiddenReorderRowId else 0,
            forAccessibility = true,
            covers = covers,
        )

        val nextAxParent = if (expose && hasView && !stops) {
            nodeViews.place(node.id, axParent)
            childIds.getOrPut(axParent) { ArrayList() }.add(node.id)
            axParent
        } else if (expose) {
            if (hasView) nodeViews.place(node.id, node.id)
            val bounds = Rect(screenLoc[0] + vl, screenLoc[1] + vt, screenLoc[0] + vr, screenLoc[1] + vb)
            if (node.isAxLive) {
                val list = exposedLiveIds ?: ArrayList<Int>(4).also { exposedLiveIds = it }
                val ranks = liveReadingRank ?: HashMap<Int, Int>(4).also { liveReadingRank = it }
                ranks[node.id] = list.size
                list.add(node.id)
            }
            absRects[node.id] = VisibleRect(axParent, bounds)
            childIds.getOrPut(axParent) { ArrayList() }.add(node.id)
            node.id
        } else {
            axParent
        }
        if (SPINBUTTONS && node.hearsArrows) return
        if (INLINE_CONTROLS && expose && collectInline(view, scene, node, nodeMatrix, vl, vt, vr, vb)) return
        var nextClipL = ownL
        var nextClipT = ownT
        var nextClipR = ownR
        var nextClipB = ownB
        if (node.isScrollable) {
            nextClipL = maxOf(nextClipL, l)
            nextClipT = maxOf(nextClipT, t)
            nextClipR = minOf(nextClipR, r)
            nextClipB = minOf(nextClipB, b)
        } else if (node.clipEnabled) {
            val clipBox = RectF(node.clipX, node.clipY, node.clipX + node.shownClipW, node.clipY + node.shownClipH)
            nodeMatrix.mapRect(clipBox)
            nextClipL = maxOf(nextClipL, (clipBox.left * density).roundToInt())
            nextClipT = maxOf(nextClipT, (clipBox.top * density).roundToInt())
            nextClipR = minOf(nextClipR, (clipBox.right * density).roundToInt())
            nextClipB = minOf(nextClipB, (clipBox.bottom * density).roundToInt())
        }
        val scrollY = if (node.isScrollable) scene.shownScrollY(node) else 0f
        val scrollX = if (node.isScrollable) scene.shownScrollX(node) else 0f
        val childMatrix = if (scrollX != 0f || scrollY != 0f) {
            ClipMatrix(nodeMatrix).apply { preTranslate(-scrollX, -scrollY) }
        } else {
            nodeMatrix
        }
        for (cid in if (PAINT_ORDER) node.readingChildren else node.children) {
            val child = scene.nodeById(cid) ?: continue
            collectAx(child, childMatrix, effAlpha, nextClipL, nextClipT, nextClipR, nextClipB, nextAxParent, hasActiveModal, covers)
        }
    }

    /** What is drawn of a node, on the screen. */
    internal fun shownBounds(id: Int): Rect? {
        refresh()
        return absRects[id]?.bounds
    }

    private fun rawVirtualViewAt(xPx: Float, yPx: Float, includeSentinels: Boolean): Int {
        refresh()
        val hit = hitVirtualAt(
            scene = scene,
            xDp = xPx / density,
            yDp = yPx / density,
            viewW = view.width / density,
            viewH = view.height / density,
            transformFor = if (EXIT_MOTION) view::restingTransform else gestures::transformFor,
            hiddenReorderRowId = gestures.hiddenReorderRowId,
            renderRootOverride = view.renderRootOverride,
            nativeViewsEnabled = EXACT_NATIVE_VIEWS_ENABLED && (view.nativeViewAncestorCheck != null || scene.trackNativeViews),
            includeSentinels = includeSentinels,
        )
        val stop = if (SPINBUTTONS) scene.spinbuttonAround(hit) else hit
        return if (TOGGLES) labelledToggle(stop, xPx / density, yPx / density) else stop
    }

    fun exposedVirtualIds(): Set<Int> {
        refresh()
        return absRects.keys
    }

    fun getVirtualViewAt(xPx: Float, yPx: Float): Int {
        val hit = rawVirtualViewAt(xPx, yPx, includeSentinels = false)
        return if (hit != HOST_VIEW_ID && absRects.containsKey(hit)) hit else HOST_VIEW_ID
    }

    fun isTouchExplorationActive(): Boolean =
        enabled && axManager?.isTouchExplorationEnabled == true && isSurfaceExposed()

    var lastHoverWasNativePassthrough: Boolean = false
        private set

    fun dispatchHoverEvent(event: MotionEvent): Boolean {
        if (!isTouchExplorationActive() ||
            (EXACT_NATIVE_VIEWS_ENABLED && !event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN))
        ) {
            lastHoverWasNativePassthrough = false
            if (!isTouchExplorationActive()) hoveredVirtualId = HOST_VIEW_ID
            return false
        }
        return when (event.actionMasked) {
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> {
                val raw = rawVirtualViewAt(event.x, event.y, includeSentinels = EXACT_NATIVE_VIEWS_ENABLED)
                lastHoverWasNativePassthrough = EXACT_NATIVE_VIEWS_ENABLED && raw == NATIVE_VIEW_PASSTHROUGH_SENTINEL
                val target = if (raw != HOST_VIEW_ID && absRects.containsKey(raw)) raw else HOST_VIEW_ID
                updateHoveredVirtualView(target)
                target != HOST_VIEW_ID || (EXACT_NATIVE_VIEWS_ENABLED && raw == OPAQUE_BARRIER_SENTINEL)
            }
            MotionEvent.ACTION_HOVER_EXIT -> {
                lastHoverWasNativePassthrough = false
                val hadHover = hoveredVirtualId != HOST_VIEW_ID
                updateHoveredVirtualView(HOST_VIEW_ID)
                hadHover
            }
            else -> {
                lastHoverWasNativePassthrough = false
                false
            }
        }
    }

    private fun updateHoveredVirtualView(nextId: Int) {
        if (hoveredVirtualId == nextId) return
        val prev = hoveredVirtualId
        hoveredVirtualId = nextId
        if (nextId != HOST_VIEW_ID) {
            sendVirtual(nextId, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER)
        }
        if (prev != HOST_VIEW_ID) {
            sendVirtual(prev, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT)
        }
    }

    override fun findFocus(focus: Int): AccessibilityNodeInfo? {
        if (focus != AccessibilityNodeInfo.FOCUS_ACCESSIBILITY || !isSurfaceExposed()) return null
        refresh()
        val id = axFocusedId
        if (id == HOST_VIEW_ID) return null
        val node = scene.nodes[id] ?: return null
        if (node.generation != axFocusedGeneration) return null
        return createAccessibilityNodeInfo(id)
    }

    override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
        val exposed = isSurfaceExposed()
        if (virtualViewId == HOST_VIEW_ID) {
            if (exposed) rebuildVisibleIndex()
            @Suppress("DEPRECATION")
            val info = AccessibilityNodeInfo.obtain(view)
            view.onInitializeAccessibilityNodeInfo(info)
            // The canvas takes keyboard focus. TalkBack needs to reach its text children separately, also
            // while a field has the focus. The view offers to take it then.
            info.isFocusable = false
            info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS)
            info.packageName = view.context.packageName
            info.className = "android.widget.FrameLayout"
            if (exposed) {
                addChildren(info, HOST_VIEW_ID)
            }
            return info
        }
        if (!exposed) return null
        if (virtualViewId <= SCOPED_LIVE_ID_BASE) {
            refresh()
            val origId = SCOPED_LIVE_ID_BASE - virtualViewId
            val snaps = scopedLiveSnapshots ?: return null
            val snap = snaps[virtualViewId] ?: return null
            val origNode = scene.nodes[origId]
            val rect = absRects[origId]?.bounds
            if (origNode == null ||
                rect == null ||
                !validateScopedLiveSnapshot(scene, origId, snap.generation, snap.text, gestures::transformFor)
            ) {
                snaps.remove(virtualViewId)
                return null
            }
            @Suppress("DEPRECATION")
            val info = AccessibilityNodeInfo.obtain(view, virtualViewId)
            info.packageName = view.context.packageName
            info.setSource(view, virtualViewId)
            info.setParent(view)
            info.setBoundsInScreen(rect)
            info.isVisibleToUser = true
            info.isEnabled = !origNode.isDisabled
            info.className = "android.widget.TextView"
            info.liveRegion = liveRegionModeOf(origNode)
            info.text = if (TEXT_LANGUAGE) scene.spokenLiveText(origNode, snap.text, gestures::transformFor) else snap.text
            return info
        }
        refresh()
        val node = scene.nodes[virtualViewId] ?: return null
        val entry = absRects[virtualViewId] ?: return null
        @Suppress("DEPRECATION")
        val info = AccessibilityNodeInfo.obtain(view, virtualViewId)
        info.packageName = view.context.packageName
        info.setSource(view, virtualViewId)
        // Layout-only ancestors were skipped when we added this child.
        info.setParent(view, entry.parent)
        info.setBoundsInScreen(entry.bounds)
        info.isVisibleToUser = true
        info.isEnabled = !node.isDisabled
        info.isClickable = node.isPressable && !node.isDisabled && !node.isPointerNone
        if (KEY_SURFACES && node.takesKeys && !(SPINBUTTONS && node.hearsArrows)) info.isClickable = true
        if (DATE_PICKERS && node.kind == KIND_BUTTON && node.isFieldReadonly) info.isClickable = false
        info.isScrollable = node.canScrollX || node.canScrollY
        applyAccessibilityNodeRoleAndRange(info, node)
        if (STATE_WORDS && node.isTwoState && Build.VERSION.SDK_INT >= 30) info.stateDescription = node.stateWords(view.context)
        if (SLIDERS && node.kind == KIND_RANGE) scene.describeSlider(info, node)
        applyLinkRole(info, node, view)
        val focused = axFocusedId == virtualViewId && axFocusedGeneration == node.generation
        info.isAccessibilityFocused = focused
        info.addAction(
            if (focused) {
                AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
            } else {
                AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS
            },
        )
        if (node.testId.isNotEmpty()) {
            info.viewIdResourceName = "${view.context.packageName}:id/${node.testId}"
        }
        val virtualChildren = childIds[virtualViewId]
        val isLiveOrContainer = node.isAxLive || isContainerRole(node.role)
        if (node.kind == KIND_TEXT) {
            info.text = when {
                TEXT_LANGUAGE -> scene.spokenText(node)
                INLINE_PARAGRAPHS -> scene.paragraphText(node, accessible = true)
                else -> node.text
            }
        } else if (node.isPressable ||
            (isSemanticRole(node.role) && !isLiveOrContainer) ||
            ACCESS_SETS && node.isNamedByText ||
            ((node.isAxLive || isLiveContainerRole(node.role)) && virtualChildren.isNullOrEmpty())
        ) {
            val skipNestedLive = node.isAxLive || isLiveContainerRole(node.role)
            val name = if (TEXT_LANGUAGE) {
                scene.spokenName(node, skipNestedLive, gestures::transformFor)
            } else {
                val sb = StringBuilder()
                scene.descendantText(node, sb, skipNestedLive, name = true, transformFor = gestures::transformFor)
                sb.toString()
            }
            if (name.isNotEmpty()) {
                // TalkBack reads a text and then the texts in the element, but a description in place of both.
                if (virtualChildren.isNullOrEmpty()) info.text = name else info.contentDescription = name
            }
            // One stop, also for a disabled control inside another one.
            info.isScreenReaderFocusable = node.isPressable || name.isNotEmpty()
        }
        if (SPINBUTTONS) node.describeSpinbutton(info)
        if (BUTTON_VALUES) node.describeButtonValue(info)
        if (node.label.isNotEmpty()) {
            info.contentDescription = if (TEXT_LANGUAGE) node.spoken(node.label) else node.label
        }
        if (APP_SURFACES) view.describeSurface(node, info)
        if (DESCRIPTIONS) node.describe(info)
        if (INTEREST) scene.describeHint(info, node)
        if (ACCESS_SETS) scene.describeAccessSet(info, node)
        if (INLINE_ATOMS) {
            if (node.kind == KIND_TEXT && node.label.isEmpty()) scene.spokenPills(node)?.let { info.contentDescription = it }
            if (!node.isDisabled && !node.isPointerNone) scene.describeAtoms(info, node)
        }
        if (TEXT_SELECTION && scene.selectable(node)) scene.describeSelection(info, node)
        if (info.isClickable) {
            info.addAction(AccessibilityAction.ACTION_CLICK)
            when (expandCollapseActionOf(node)) {
                AccessibilityNodeInfo.ACTION_COLLAPSE ->
                    info.addAction(AccessibilityAction.ACTION_COLLAPSE)
                AccessibilityNodeInfo.ACTION_EXPAND ->
                    info.addAction(AccessibilityAction.ACTION_EXPAND)
            }
        }
        if (CONTEXT_MENUS && node.asksContext && !node.isPointerNone) {
            info.isLongClickable = true
            info.addAction(AccessibilityAction(AccessibilityNodeInfo.ACTION_LONG_CLICK, scene.contextName(node)))
        }
        if (info.isScrollable) {
            for (scroll in Scroll.entries) {
                if (scroll.available(node)) info.addAction(scroll.action)
            }
        }
        if (PULL_REFRESH) scene.offerRefresh(info, node)
        if (SCROLL_ZOOM) scene.offerZoom(info, node)
        if (ELEMENT_ACTIONS) scene.offerElementActions(info, node, view)
        if (node.isReorderHandle && !node.reorderHandleDisabled) addReorderActions(info, node)
        if (EXACT_VIDEO_CONTROLS_ENABLED && node.kind == KIND_VIDEO) {
            scene.videoControls?.invoke(node.id)?.accessibilityView?.let { info.addChild(it) }
        }
        if (NODE_VIEWS) nodeViews[virtualViewId]?.let { info.addChild(it) }
        addChildren(info, virtualViewId)
        return info
    }

    private fun addChildren(info: AccessibilityNodeInfo, parent: Int) {
        for (id in childIds[parent].orEmpty()) {
            if (!NODE_VIEWS || id in absRects) info.addChild(view, id) else nodeViews[id]?.let { info.addChild(it) }
        }
    }

    private fun addReorderActions(info: AccessibilityNodeInfo, node: SceneNode) {
        val raw = gestures.reorderAvailableActions(node.id)
        if (raw == null || raw.isEmpty()) return
        val bits = raw[0].toIntOrNull() ?: 0
        val tile = TILE_REORDER && scene.isTile(node)
        if ((bits and 1) != 0) {
            info.addAction(AccessibilityAction(AX_REORDER_UP, if (tile) "Move earlier" else "Move up"))
        }
        if ((bits and 2) != 0) {
            info.addAction(AccessibilityAction(AX_REORDER_DOWN, if (tile) "Move later" else "Move down"))
        }
        val targets = ArrayList<Pair<Long, String>>()
        var idx = 1
        while (idx + 1 < raw.size) {
            val lid = raw[idx].toLongOrNull()
            val lidName = raw[idx + 1]
            if (lid != null) {
                val action = AX_REORDER_LIST_BASE + targets.size
                info.addAction(AccessibilityAction(action, "Move to $lidName"))
                targets.add(lid to lidName)
            }
            idx += 2
        }
        if (targets.isNotEmpty()) reorderTargets[node.id] = targets
    }

    // Focus reaches a node exposed now: on screen, active surface, outside every inert route, uncovered.
    private fun exposed(virtualViewId: Int): SceneNode? {
        if (virtualViewId == HOST_VIEW_ID || !isSurfaceExposed()) return null
        refresh()
        if (!absRects.containsKey(virtualViewId)) return null
        val node = scene.nodes[virtualViewId] ?: return null
        return if (node.inert) null else node
    }

    // A click or a move also needs a live control (an enabled pressable, an enabled handle).
    private fun actionable(virtualViewId: Int): SceneNode? =
        exposed(virtualViewId)?.takeIf { !it.isDisabled && !it.isPointerNone }

    internal fun sendVirtual(id: Int, type: Int, fill: (AccessibilityEvent) -> Unit = {}): Boolean {
        if (!enabled) return false
        val parent = view.parent ?: return false
        val isScopedLive = id <= SCOPED_LIVE_ID_BASE
        val node = if (isScopedLive) null else scene.nodes[id]
        val scopedSnap = if (isScopedLive) scopedLiveSnapshots?.get(id) else null
        if (node == null && scopedSnap == null && type != AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED) {
            return false
        }
        val event = newAccessibilityEvent(type)
        event.packageName = view.context.packageName
        event.className = when {
            scopedSnap != null -> "android.widget.TextView"
            node != null -> (if (ACCESS_SETS) scene.accessSetClassOf(node) else null) ?: accessibilityClassNameOf(node)
            else -> "android.view.View"
        }
        event.setSource(view, id)
        fill(event)
        return parent.requestSendAccessibilityEvent(view, event)
    }

    /** Press [node], which can be out of sight when it has the keyboard's focus. */
    internal fun press(node: SceneNode) {
        onPress(scene.revision, node.id, node.generation)
        sendVirtual(node.id, AccessibilityEvent.TYPE_VIEW_CLICKED)
    }

    override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
        when (action) {
            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> {
                val targetNode = exposed(virtualViewId) ?: return false
                pendingRestoreAxTarget = 0L
                if (savedAxFocusByVisit.isNotEmpty()) {
                    savedAxFocusByVisit.remove(scene.enclosingEntryVisit(virtualViewId))
                }
                if (axFocusedId == virtualViewId && axFocusedGeneration == targetNode.generation) return true
                val previous = axFocusedId
                // Clear previous virtual focus before announcing the new target so ViewRootImpl's
                // FOCUS_CLEARED handling cannot synchronously clear the newly focused node.
                if (previous != HOST_VIEW_ID) {
                    axFocusedId = HOST_VIEW_ID
                    axFocusedGeneration = 0
                    sendVirtual(previous, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                }
                axFocusedId = virtualViewId
                axFocusedGeneration = targetNode.generation
                if (!sendVirtual(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)) {
                    axFocusedId = HOST_VIEW_ID
                    axFocusedGeneration = 0
                    return false
                }
                view.invalidate()
                return true
            }
            AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                if (virtualViewId == HOST_VIEW_ID || axFocusedId != virtualViewId) return false
                axFocusedId = HOST_VIEW_ID
                axFocusedGeneration = 0
                sendVirtual(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                view.invalidate()
                return true
            }
        }
        val node = exposed(virtualViewId) ?: return false
        if (node.isScrollable) {
            val scroll = Scroll.entries.firstOrNull { it.action.id == action }
            if (scroll != null) {
                val step = ExactCanvasView.computeAccessibilityScrollStep(node, scroll.forward, scroll.axis)
                    ?: return false
                onScrollAction(node, step)
                return true
            }
        }
        if (PULL_REFRESH && scene.refreshByAction(view, node, action)) return true
        if (TEXT_SELECTION && scene.selectable(node) && scene.selectByAction(view, node, action, arguments)) return true
        if (SCROLL_ZOOM && scene.zoomByAction(view, node, action)) return true
        if (ELEMENT_ACTIONS) {
            val button = scene.elementActionButton(node, action, view)
            if (button != null) {
                onPress(scene.revision, button.id, button.generation)
                return true
            }
        }
        if (actionable(virtualViewId) == null) return false
        if (CONTEXT_MENUS && action == AccessibilityNodeInfo.ACTION_LONG_CLICK) return view.askContext(node)
        if (SLIDERS && node.kind == KIND_RANGE) return scene.adjustSlider(view, node, action, arguments)
        if (SPINBUTTONS && view.adjustSpinbutton(node, action)) return true
        val expAction = expandCollapseActionOf(node)
        if (action == AccessibilityNodeInfo.ACTION_CLICK || (expAction != 0 && action == expAction)) {
            if (DATE_PICKERS && node.kind == KIND_BUTTON && node.isFieldReadonly) return false
            if (KEY_SURFACES && view.focusKeys(node.id) && !node.isPressable) return true
            if (!node.isPressable) return false
            press(node)
            return true
        }
        if (INLINE_ATOMS) scene.atomNamed(node, action)?.let { (text, atom) ->
            view.pressAtom(text.id, atom, 0)
            return true
        }
        if (!node.isReorderHandle || node.reorderHandleDisabled) return false
        val tile = TILE_REORDER && scene.isTile(node)
        if (action == AX_REORDER_UP && gestures.performReorderAction(virtualViewId, 0, 0L)) {
            view.announceForAccessibility(if (tile) "Moved earlier" else "Moved up")
            return true
        }
        if (action == AX_REORDER_DOWN && gestures.performReorderAction(virtualViewId, 1, 0L)) {
            view.announceForAccessibility(if (tile) "Moved later" else "Moved down")
            return true
        }
        if (action >= AX_REORDER_LIST_BASE) {
            val target = reorderTargets[virtualViewId]?.getOrNull(action - AX_REORDER_LIST_BASE)
            if (target != null && gestures.performReorderAction(virtualViewId, 2, target.first)) {
                view.announceForAccessibility("Moved to ${target.second}")
                return true
            }
        }
        return false
    }

    private enum class Scroll(val action: AccessibilityAction, val forward: Boolean, val axis: Int) {
        FORWARD(AccessibilityAction.ACTION_SCROLL_FORWARD, true, SCROLL_AXIS_NONE),
        BACKWARD(AccessibilityAction.ACTION_SCROLL_BACKWARD, false, SCROLL_AXIS_NONE),
        UP(AccessibilityAction.ACTION_SCROLL_UP, false, SCROLL_AXIS_Y),
        DOWN(AccessibilityAction.ACTION_SCROLL_DOWN, true, SCROLL_AXIS_Y),
        LEFT(AccessibilityAction.ACTION_SCROLL_LEFT, false, SCROLL_AXIS_X),
        RIGHT(AccessibilityAction.ACTION_SCROLL_RIGHT, true, SCROLL_AXIS_X);

        fun available(node: SceneNode): Boolean =
            ExactCanvasView.accessibilityScrollAxis(node, forward, axis) != SCROLL_AXIS_NONE
    }

    internal companion object {
        const val EVENT_INTERVAL_MS = 100L
        // Android 10 refuses an action of ours with a number below 0x01000000. The platform's are there.
        const val AX_REORDER_UP = 0x02010000
        const val AX_REORDER_DOWN = 0x02020000
        const val AX_REORDER_LIST_BASE = 0x02030000
        internal const val SCOPED_LIVE_ID_BASE = -1_000_000

        internal fun scopedLiveVirtualId(nodeId: Int): Int = SCOPED_LIVE_ID_BASE - nodeId

        internal fun newAccessibilityEvent(type: Int): AccessibilityEvent = if (Build.VERSION.SDK_INT >= 30) {
            AccessibilityEvent(type)
        } else {
            @Suppress("DEPRECATION")
            AccessibilityEvent.obtain(type)
        }

        /** Validates that a scoped live-region source still matches live filtered text and boundary state. */
        fun validateScopedLiveSnapshot(
            scene: SceneState,
            origId: Int,
            expectedGeneration: Int,
            snapshotText: String,
            transformFor: ((Int) -> GestureController.TransformState?)? = null,
        ): Boolean {
            if (snapshotText.isEmpty()) return false
            val origNode = scene.nodes[origId] ?: return false
            if (origNode.generation != expectedGeneration) return false
            if (liveRegionModeOf(origNode) == View.ACCESSIBILITY_LIVE_REGION_NONE) return false
            if (LiveRegionTracker.isExplicitlyHiddenFromAx(scene, origNode)) return false
            if (!LiveRegionTracker.hasNestedLiveBoundary(scene, origNode, transformFor)) return false
            return LiveRegionTracker.collectLiveRegionText(scene, origNode, transformFor) == snapshotText
        }

        fun liveRegionModeOf(node: SceneNode): Int = LiveRegionTracker.liveRegionModeOf(node)

        /** Convert fixed-point `0..1_000_000` `Authored::value` to Android `RANGE_TYPE_PERCENT` (`0f..100f`). */
        fun rangePercentOf(node: SceneNode): Float {
            val raw = node.axValue.toLong() and 0xFFFFFFFFL
            return raw.coerceAtMost(AX_VALUE_MAX.toLong()).toFloat() / 10_000f
        }

        fun expandedStateOf(node: SceneNode): Int = when {
            node.isAxExpanded -> AccessibilityNodeInfo.EXPANDED_STATE_FULL
            node.isAxCollapsed || node.role == ROLE_COMBOBOX -> AccessibilityNodeInfo.EXPANDED_STATE_COLLAPSED
            else -> AccessibilityNodeInfo.EXPANDED_STATE_UNDEFINED
        }

        fun expandCollapseActionOf(node: SceneNode): Int = when {
            !node.isPressable || node.isDisabled || node.isPointerNone -> 0
            node.isAxExpanded -> AccessibilityNodeInfo.ACTION_COLLAPSE
            node.isAxCollapsed || node.role == ROLE_COMBOBOX -> AccessibilityNodeInfo.ACTION_EXPAND
            else -> 0
        }

        fun isLiveContainerRole(role: Int): Boolean =
            role == ROLE_STATUS || role == ROLE_ALERT || role == ROLE_LOG

        fun isContainerRole(role: Int): Boolean =
            role == ROLE_MENU || role == ROLE_LISTBOX || role == ROLE_TABLIST || isLiveContainerRole(role)

        fun isSemanticRole(role: Int): Boolean = when (role) {
            ROLE_HEADING,
            ROLE_BUTTON,
            ROLE_TEXTBOX,
            ROLE_CHECKBOX,
            ROLE_COMBOBOX,
            ROLE_LINK,
            ROLE_MENUITEM,
            ROLE_MENUITEM_CHECKBOX,
            ROLE_MENUITEM_RADIO,
            ROLE_OPTION,
            ROLE_PROGRESSBAR,
            ROLE_RADIO,
            ROLE_SEARCHBOX,
            ROLE_SLIDER,
            ROLE_SPINBUTTON,
            ROLE_SWITCH,
            ROLE_TAB,
            -> true
            else -> false
        }

        fun isExposableNode(node: SceneNode): Boolean =
            !node.isEditable && (!EXACT_NATIVE_VIEWS_ENABLED || node.kind != KIND_NATIVE_VIEW) && (
            node.testId.isNotEmpty() ||
                node.isPressable ||
                node.isScrollable ||
                node.isReorderHandle ||
                CONTEXT_MENUS && node.asksContext ||
                node.kind == KIND_TEXT ||
                node.role == ROLE_IMAGE ||
                isSemanticRole(node.role) ||
                isContainerRole(node.role) ||
                ACCESS_SETS && node.inAccessSet ||
                node.isAxLive ||
                node.isAxExpanded ||
                node.isAxCollapsed ||
                node.isAxInvalid ||
                KEY_SURFACES && node.takesKeys ||
                node.isAxValued
            )

        /** Whether a node can be a stop, by its own record alone. */
        fun mayExpose(node: SceneNode): Boolean =
            isExposableNode(node) || isNamedGroup(node) || ACCESS_SETS && node.isListItem

        private fun isNamedGroup(node: SceneNode): Boolean =
            node.role == ROLE_GROUP && node.label.isNotEmpty()

        /**
         * Whether a node is a stop. A named group is one only while nothing inside it can be read,
         * because TalkBack reads a named row of a scroller in place of its contents.
         */
        fun exposes(scene: SceneState, node: SceneNode): Boolean =
            APP_SURFACES && scene.isSurface(node) ||
                isExposableNode(node) || isNamedGroup(node) && !speaksInside(scene, node, 0) ||
                ACCESS_SETS && scene.isInPlainList(node)

        private fun speaksInside(scene: SceneState, node: SceneNode, depth: Int): Boolean =
            depth < MAX_SCENE_DEPTH && node.children.any { id ->
                val child = scene.nodes[id]
                child != null && !child.isAxHidden && (
                    APP_SURFACES && scene.isSurface(child) || isExposableNode(child) || child.isEditable || child.kind == KIND_NATIVE_VIEW ||
                        child.kind == KIND_FRAME || child.kind == KIND_VIDEO ||
                        isNamedGroup(child) || speaksInside(scene, child, depth + 1)
                    )
            }

        /**
         * Explore-by-Touch hit test matching canvas paint order, scroll offsets (`scrollX`/`scrollY`),
         * clip rects, split columns, and later-sibling / modal occlusion.
         */
        fun hitVirtualAt(
            scene: SceneState,
            xDp: Float,
            yDp: Float,
            viewW: Float,
            viewH: Float,
            transformFor: (Int) -> GestureController.TransformState? = { null },
            hiddenReorderRowId: Int = 0,
            renderRootOverride: Int = 0,
            nativeViewsEnabled: Boolean = EXACT_NATIVE_VIEWS_ENABLED && scene.trackNativeViews,
            includeSentinels: Boolean = false,
        ): Int {
            if (TRANSFORM_HIT_TEST) {
                return hitVirtualAtWithTransforms(
                    scene,
                    xDp,
                    yDp,
                    viewW,
                    viewH,
                    transformFor,
                    hiddenReorderRowId,
                    renderRootOverride,
                    nativeViewsEnabled,
                    includeSentinels,
                )
            }
            if (xDp < 0f || yDp < 0f || xDp > viewW || yDp > viewH) return HOST_VIEW_ID
            val hasActiveModal = scene.hasActiveModalEntry()
            if (renderRootOverride != 0) {
                if (scene.isEffectivelyAxHidden(renderRootOverride)) return HOST_VIEW_ID
                val root = scene.nodes[renderRootOverride] ?: return HOST_VIEW_ID
                val colX = scene.columnOf(renderRootOverride)?.colX ?: 0f
                val hit = hitVirtualNode(
                    scene,
                    root,
                    xDp,
                    yDp,
                    -root.shownX - colX - scene.transforms.dx(root),
                    -root.shownY - scene.transforms.dy(root),
                    0f,
                    0f,
                    viewW,
                    viewH,
                    1f,
                    transformFor,
                    hiddenReorderRowId,
                    hasActiveModal = hasActiveModal,
                    allowDialogRoot = true,
                )
                return if (hit == OPAQUE_BARRIER_SENTINEL) HOST_VIEW_ID else hit
            }
            for (i in scene.roots.size - 1 downTo 0) {
                val root = scene.nodes[scene.roots[i]] ?: continue
                val hit = hitVirtualNode(
                    scene,
                    root,
                    xDp,
                    yDp,
                    0f,
                    0f,
                    0f,
                    0f,
                    viewW,
                    viewH,
                    1f,
                    transformFor,
                    hiddenReorderRowId,
                    hasActiveModal = hasActiveModal,
                )
                if (hit == OPAQUE_BARRIER_SENTINEL) return HOST_VIEW_ID
                if (hit != HOST_VIEW_ID) return hit
            }
            return HOST_VIEW_ID
        }

        private fun hitVirtualNode(
            scene: SceneState,
            node: SceneNode,
            xDp: Float,
            yDp: Float,
            originX: Float,
            originY: Float,
            clipL: Float,
            clipT: Float,
            clipR: Float,
            clipB: Float,
            parentAlpha: Float,
            transformFor: (Int) -> GestureController.TransformState?,
            hiddenReorderRowId: Int,
            hasActiveModal: Boolean,
            allowDialogRoot: Boolean = false,
        ): Int {
            if ((NATIVE_CONTROLS && node.nativeControl) || node.isCovered || (node.isDialogRoot && !allowDialogRoot) || node.isAxHidden || node.id == hiddenReorderRowId) return HOST_VIEW_ID
            if (node.inert && !hasActiveModal) return HOST_VIEW_ID
            val gt = transformFor(node.id)
            val effAlpha = parentAlpha * node.foundOpacity(gt)
            if (effAlpha <= 0f) return HOST_VIEW_ID
            val column = scene.columnOf(node.id)
            val h = gt.heightOr(node.shownHeight)
            val l = originX + node.shownX + (column?.colX ?: 0f) + scene.transforms.dx(node) + (gt?.tx ?: 0f)
            val t = originY + node.shownY + scene.transforms.dy(node) + (gt?.ty ?: 0f)
            val r = l + node.shownWidth
            val b = t + h
            var ownL = clipL
            var ownT = clipT
            var ownR = clipR
            var ownB = clipB
            if (column != null) {
                ownL = maxOf(ownL, l)
                ownT = maxOf(ownT, t)
                ownR = minOf(ownR, l + column.colW)
                ownB = minOf(ownB, t + maxOf(h, clipB - clipT))
            }
            val vl = maxOf(l, ownL)
            val vt = maxOf(t, ownT)
            val vr = minOf(r, ownR)
            val vb = minOf(b, ownB)
            val inOwnBounds = vr > vl && vb > vt && xDp >= vl && xDp <= vr && yDp >= vt && yDp <= vb
            if (!inOwnBounds && (node.isScrollable || node.clipEnabled ||
                    (node.id !in scene.gestureAncestors && !scene.isOverflowAncestor(node.id)))
            ) {
                return HOST_VIEW_ID
            }

            var nextL = ownL
            var nextT = ownT
            var nextR = ownR
            var nextB = ownB
            if (node.isScrollable) {
                nextL = maxOf(nextL, l)
                nextT = maxOf(nextT, t)
                nextR = minOf(nextR, r)
                nextB = minOf(nextB, b)
            } else if (node.clipEnabled) {
                nextL = maxOf(nextL, l + node.clipX)
                nextT = maxOf(nextT, t + node.clipY)
                nextR = minOf(nextR, l + node.clipX + node.shownClipW)
                nextB = minOf(nextB, t + node.clipY + node.shownClipH)
            }
            val childOriginX = if (node.isScrollable) l - scene.shownScrollX(node) else l
            val childOriginY = if (node.isScrollable) t - scene.shownScrollY(node) else t
            for (i in node.children.size - 1 downTo 0) {
                val child = scene.nodes[node.children[i]] ?: continue
                val childHit = hitVirtualNode(
                    scene,
                    child,
                    xDp,
                    yDp,
                    childOriginX,
                    childOriginY,
                    nextL,
                    nextT,
                    nextR,
                    nextB,
                    effAlpha,
                    transformFor,
                    hiddenReorderRowId,
                    hasActiveModal = hasActiveModal,
                )
                if (childHit != HOST_VIEW_ID) {
                    return if (childHit == OPAQUE_BARRIER_SENTINEL && inOwnBounds && !node.inert && !node.isPointerNone && exposes(scene, node)) {
                        node.id
                    } else {
                        childHit
                    }
                }
            }
            if (node.inert || !inOwnBounds || node.isPointerNone) return HOST_VIEW_ID
            if (exposes(scene, node)) {
                return node.id
            }
            val opaqueBarrier = scene.hasOpaqueBackground(node, OPAQUE_ALPHA_THRESHOLD) && effAlpha >= OPAQUE_OPACITY_THRESHOLD
            return if (opaqueBarrier) OPAQUE_BARRIER_SENTINEL else HOST_VIEW_ID
        }

        internal const val OPAQUE_BARRIER_SENTINEL = Int.MIN_VALUE
        internal const val NATIVE_VIEW_PASSTHROUGH_SENTINEL = Int.MIN_VALUE + 1
    }
}
