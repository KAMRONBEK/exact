package exact.android

import kotlin.math.cos
import kotlin.math.sin

internal typealias ListLanding = () -> Pair<Float, Float>?

/** Where a reveal puts one of the scrollers around its target. */
internal class ListStep(val owner: SceneNode, val left: Float, val top: Float)

internal class CanvasHitResult(
    private val rootOverride: Int = 0,
    private val wheel: Boolean = false,
    /** Takes every element at the point, for a look that a pointer shows. Each box counts, painted or not. */
    val over: HashSet<Int>? = null,
) : AtomHit() {
    var pressableId = 0
    var pressableGen = 0
    var pressableX = 0f
    var pressableY = 0f
    var pressableTouchX = 0f
    var pressableTouchY = 0f
    var pressableW = 0f
    var pressableH = 0f
    /** The corner of the pressed box in its node. A link or a pill is a part of its text. */
    var pressableBoxX = 0f
    var pressableBoxY = 0f
    var scrollId = 0
    /** The innermost element at the point, also when it is disabled. */
    var topId = 0
    val scrollables = ArrayList<Int>(4)
    val gestures = ArrayList<Int>(4)
    var fieldId: Int = 0
    var textId = 0
    var contextId = 0
    var nativeViewId: Int = 0
    var videoTap: VideoTouch? = null
    var hitAny: Boolean = false

    fun press(node: SceneNode, sx: Float, sy: Float, nx: Float, ny: Float, height: Float) {
        pressableId = node.id
        pressableGen = node.generation
        pressableX = sx
        pressableY = sy
        pressableTouchX = sx + nx
        pressableTouchY = sy + ny
        pressableW = node.shownWidth
        pressableH = height
    }

    /** The ways that `touch-action` leaves to the scrollers around the point, and those that it can still close. */
    private var open = PAN_ALL
    private var closable = PAN_ALL
    private var pinches = true
    private class Candidate(node: SceneNode, var open: Int) {
        val id = node.id
        private val generation = node.generation
        private val token = node.inputIdentity()
        private fun mounted(node: SceneNode) = node.generation == generation && node.inputToken === token
        fun matches(other: Candidate) = id == other.id && generation == other.generation &&
            token === other.token && open == other.open
        fun live(node: SceneNode) = mounted(node) && node.isScrollable && !node.inert
        fun target(scene: SceneState, root: Int) = scene.nodes[id]?.takeIf {
            mounted(it) && it.width > 0f && it.height > 0f && isCanvasTargetLive(scene, id, generation, root)
        }
    }
    private val candidates = ArrayList<Candidate>(2)

    internal fun sameScrollers(down: CanvasHitResult) = candidates.size == down.candidates.size &&
        candidates.indices.all { candidates[it].matches(down.candidates[it]) }

    /** The scroller at [index] if a drag may take it one of the [ways]. */
    internal fun scrollerAt(index: Int, scene: SceneState, ways: Int): SceneNode? {
        val candidate = candidates[index]
        if (candidate.open and ways == 0) return null
        return candidate.target(scene, rootOverride)?.takeIf { it.isScrollable }
    }

    // The hit unwinds from child to parent. An outer policy cannot revoke an inner pan.
    fun include(node: SceneNode, x: Float, y: Float, height: Float) {
        if (FILE_DROPS && over != null && over.isDropPath()) over.includeDrop(node, x, y)
        else if (HOVER_LOOK || POINTER_EVENTS) over?.add(node.id)
        if ((SWIPE_ROWS || INTEREST || APP_SURFACES) && topId == 0) topId = node.id
        if (TOGGLES) meet(node)
        if (KEY_SURFACES) meetKeys(node)
        if (CONTEXT_MENUS && contextId == 0 && node.asksContext) contextId = node.id
        if (POINTER_EVENTS) meetPointer(node)
        if (!(CANVAS_SCROLL && wheel)) {
            val closes = (node.motion?.closed ?: 0) and closable
            open = open and closes.inv()
            if (SCROLL_ZOOM && closes != 0 && node.motion!!.policy and MANIPULATION == 0) pinches = false
        }
        if (node.hasGesture || node.isReorderHandle) gestures.add(node.id)
        includeScroll(node)
        if (LAYOUT_PANS) includePan(this, node, candidates.size, x, y, height)
    }

    private fun includeScroll(node: SceneNode) {
        if (!node.isScrollable) return
        // A list too short to scroll can still be pulled to refresh.
        val pulls = PULL_REFRESH && node.flags and FLAG_REFRESH != 0
        // As in Pointer Events, `touch-action` counts up to the nearest scroller of each axis.
        if (node.canScrollX) closable = closable and PAN_X.inv()
        if (node.canScrollY || pulls) closable = closable and PAN_Y.inv()
        val shut = open == 0 || open and PAN_Y == 0 && !node.canScrollX ||
            open and PAN_X == 0 && !node.canScrollY && !pulls
        // `pinch-zoom` leaves the pinch to a scroller that zooms.
        if (shut && !(SCROLL_ZOOM && pinches && node.zooms)) return
        candidates.add(Candidate(node, open))
        scrollables.add(node.id)
        if (scrollId == 0) scrollId = node.id
    }

    var landing: ListLanding? = null
    fun trackScroll(node: SceneNode, end: ListLanding) {
        landing = end
        candidates.add(Candidate(node, PAN_ALL))
    }

    fun owns(node: SceneNode?) = node != null && candidates.any { it.id == node.id && it.live(node) }

    /** Leave the drag to the scrollers around this one. */
    fun pass(id: Int) {
        for (candidate in candidates) if (candidate.id == id) candidate.open = 0
    }

    fun live(scene: SceneState, id: Int, root: Int, captured: Boolean = false): Boolean {
        val node = scene.nodes[id] ?: return false
        return root == rootOverride && owns(node) && scene.canReplayScroll(node, root, captured)
    }

    // Losing only scrollability keeps taps and pans eligible. Pan and refresh indices stay fixed.
    fun refreshScrollers(scene: SceneState): Boolean {
        for (index in candidates.indices) {
            val candidate = candidates[index]
            val node = candidate.target(scene, rootOverride) ?: return false
            if (!node.isScrollable) candidate.open = 0
        }
        return true
    }

    fun canScrollAny(scene: SceneState): Boolean = candidates.any { c ->
        val n = scene.nodes[c.id]
        n != null && c.live(n) &&
            ((c.open and PAN_X != 0 && n.canScrollX) ||
                (c.open and PAN_Y != 0 && n.canScrollY))
    }

    fun choose(scene: SceneState, dx: Float, dy: Float): ExactCanvasView.ScrollAxisLock {
        val way = panWay(dx, dy)
        // Without this, a closed drag to the side would take a list inside the element that closed it.
        if (open and way == 0) return ExactCanvasView.ScrollAxisLock(0, ExactCanvasView.SCROLL_AXIS_NONE)
        val valid = candidates.filterIndexed { i, _ -> scrollerAt(i, scene, way) != null }
        if (valid.isEmpty()) return ExactCanvasView.ScrollAxisLock(0, ExactCanvasView.SCROLL_AXIS_NONE)
        val ids = IntArray(valid.size) { valid[it].id }
        return pickCanvasScrollAxisLock(scene, ids, ids[0], dx, dy)
    }

    /** The same point for its scrollers alone. */
    fun scrolling() = CanvasHitResult(rootOverride).also {
        it.open = open
        it.candidates.addAll(candidates)
        it.scrollables.addAll(scrollables)
        it.scrollId = scrollId
    }

    fun gestureChain(): IntArray =
        if (gestures.isEmpty()) SceneNode.EMPTY_INTS else IntArray(gestures.size) { gestures[it] }

    fun scrollChain(): IntArray =
        if (scrollables.isEmpty()) SceneNode.EMPTY_INTS else IntArray(scrollables.size) { scrollables[it] }
}

internal fun hitTestScene(
    scene: SceneState,
    renderRootOverride: Int,
    transformFor: (Int) -> GestureController.TransformState?,
    xDp: Float,
    yDp: Float,
    nativeViewsEnabled: Boolean = EXACT_NATIVE_VIEWS_ENABLED && scene.trackNativeViews,
    hiddenReorderRowId: Int = 0,
    editorId: Int = 0,
    wheel: Boolean = false,
    over: HashSet<Int>? = null,
): CanvasHitResult {
    // Android already tested the editor and its viewport clip in pixels.
    // Rounding or a layout transition can put that point outside the scene boxes.
    val fieldPath = if (editorId == 0) null else hashSetOf(editorId).also { scene.markAncestors(editorId, it) }
    if (HIT_SLOP) scene.run { indexHitSlop() }
    val result = CanvasHitResult(rootOverride = renderRootOverride, wheel = wheel, over = over)
    val hasActiveModal = scene.hasActiveModalEntry()
    if (renderRootOverride != 0) {
        val root = scene.nodes[renderRootOverride]
        if (root != null) {
            val colX = scene.columnOf(renderRootOverride)?.colX ?: 0f
            val offX = root.shownX + colX + scene.transforms.dx(root)
            val offY = root.shownY + scene.transforms.dy(root)
            hitTestNode(
                scene,
                transformFor,
                root,
                xDp + offX,
                yDp + offY,
                -offX,
                -offY,
                result,
                hasActiveModal = hasActiveModal,
                allowDialogRoot = true,
                nativeViewsEnabled = nativeViewsEnabled,
                hiddenReorderRowId = hiddenReorderRowId,
                fieldPath = fieldPath,
            )
        }
        if (TOGGLES && !wheel) result.pressToggle(scene, renderRootOverride, xDp, yDp, transformFor)
        return result
    }
    for (i in scene.roots.size - 1 downTo 0) {
        val root = scene.nodes[scene.roots[i]] ?: continue
        if (LAYOUT_PANS) result.panAxes = null
        if (hitTestNode(
                scene,
                transformFor,
                root,
                xDp,
                yDp,
                0f,
                0f,
                result,
                hasActiveModal = hasActiveModal,
                nativeViewsEnabled = nativeViewsEnabled,
                hiddenReorderRowId = hiddenReorderRowId,
                fieldPath = fieldPath,
            )
        ) {
            break
        }
    }
    if (TOGGLES && !wheel) result.pressToggle(scene, 0, xDp, yDp, transformFor)
    return result
}

internal inline fun GestureTransform.localPoint(
    x: Float, y: Float, width: Float, height: Float, receive: (Float, Float) -> Unit,
) {
    val cx = width * 0.5f
    val cy = height * 0.5f
    val dx = x - tx - cx
    val dy = y - ty - cy
    val rad = -rotateDeg * (Math.PI / 180.0)
    val c = cos(rad).toFloat()
    val s = sin(rad).toFloat()
    receive((dx * c - dy * s) / scale + cx, (dx * s + dy * c) / scaleY + cy)
}

internal inline fun ExactTransforms.unmap(
    node: SceneNode, gt: GestureTransform?, u: Float, v: Float, height: Float,
    receive: (Float, Float) -> Unit,
): Boolean {
    if (gt != null && gt.collapsed) return false
    if (BOX_LISTS) {
        val list = list(node.id)
        if (list != null) {
            val point = list.localPoint(gt, node.shownWidth, height, u, v) ?: return false
            receive(point[0], point[1])
            return true
        }
    }
    if (gt != null && gt.hasNonIdentity()) gt.localPoint(u, v, node.shownWidth, height, receive)
    else receive(u, v)
    return true
}

private inline val SceneNode.hitPolicy: Int
    get() = if (LAYOUT_PANS && (!isDisabled || stopsPan(motion?.policy ?: 0))) motion?.policy ?: 0 else motion?.closed ?: 0

private fun hitTestNode(
    scene: SceneState,
    transformFor: (Int) -> GestureController.TransformState?,
    node: SceneNode,
    localX: Float,
    localY: Float,
    screenOffsetX: Float,
    screenOffsetY: Float,
    out: CanvasHitResult,
    hasActiveModal: Boolean,
    allowDialogRoot: Boolean = false,
    nativeViewsEnabled: Boolean = false,
    hiddenReorderRowId: Int = 0,
    fieldPath: Set<Int>? = null,
    observed: Boolean = false,
): Boolean {
    val drops = FILE_DROPS && out.over.isDropPath()
    val hovers = (HOVER_LOOK || POINTER_EVENTS) && out.over != null && !drops
    if ((NATIVE_CONTROLS && node.nativeControl) || node.isCovered || (node.isDialogRoot && !allowDialogRoot) ||
        node.unseen && !hovers ||
        (EXACT_NATIVE_VIEWS_ENABLED && hiddenReorderRowId != 0 && node.id == hiddenReorderRowId)
    ) {
        return false
    }
    if (node.inert && !hasActiveModal) return false
    val gt = transformFor(node.id)
    if ((EXACT_NATIVE_VIEWS_ENABLED || node.hasKeyframes) && node.foundOpacity(gt) <= 0f && !hovers) return false
    val effH = gt.heightOr(node.shownHeight)
    val column = scene.columnOf(node.id)
    val colX = column?.colX ?: 0f
    var nx = 0f
    var ny = 0f
    val dxNode = node.shownX + scene.transforms.dx(node) + colX
    val dyNode = node.shownY + scene.transforms.dy(node)
    val sx = screenOffsetX + dxNode + (gt?.tx ?: 0f)
    val sy = screenOffsetY + dyNode + (gt?.ty ?: 0f)
    if (!scene.transforms.unmap(node, gt, localX - dxNode, localY - dyNode, effH) { x, y ->
        nx = x
        ny = y
    }) return false
    val allowOverflow = !node.isScrollable && !node.clipEnabled && node.children.isNotEmpty() &&
        (scene.isOverflowAncestor(node.id) || HIT_SLOP && scene.holdsHitSlop(node))
    val inBounds = effH > 0f && nx >= 0f && ny >= 0f && nx <= node.shownWidth && ny <= effH ||
        HIT_SLOP && scene.inHitSlop(node, nx, ny, effH)
    val onFieldPath = fieldPath?.contains(node.id) == true
    val inside = inBounds || onFieldPath
    val outsideColumn = column != null &&
        (nx > column.colW || (EXACT_NATIVE_VIEWS_ENABLED && (nx < 0f || ny < 0f)))
    val outside = outsideColumn || !inBounds && !allowOverflow &&
        (effH <= 0f || node.isScrollable || node.clipEnabled || node.id !in scene.gestureAncestors)
    if (outside && !onFieldPath) return false
    val cutByCorner = ROUNDED_CLIPS && scene.outsideRoundedClip(node, nx, ny, effH)
    val clipped = outside || cutByCorner ||
        node.kind == KIND_SVG || !node.isScrollable && node.clipEnabled &&
        (nx < node.clipX || ny < node.clipY || nx > node.clipX + node.shownClipW || ny > node.clipY + node.shownClipH)
    if (LAYOUT_PANS && gt != null && (gt.scaled || gt.rotateDeg != 0f)) out.transformPan(gt)
    if (INLINE_ATOMS && !hovers && inside && !clipped && !node.inert && out.pressAtom(node, sx, sy, nx, ny, effH)) {
        if (TEXT_SELECTION && scene.selectable(node)) out.textId = node.id
        return true
    }
    if (INLINE_CONTROLS && inside && !clipped && out.pressInline(scene, node, sx, sy, nx, ny, effH)) return true
    val scrollX = if (node.isScrollable) scene.shownScrollX(node) else 0f
    val childX = nx + scrollX
    val scrollY = if (node.isScrollable) scene.shownScrollY(node) else 0f
    val childY = ny + scrollY
    val childSx = sx - scrollX
    val childSy = sy - scrollY
    for (i in node.children.size - 1 downTo 0) {
        if (clipped && !onFieldPath || INLINE_CONTROLS && node.kind == KIND_TEXT) break
        // Where this node clips its children, only the editor can claim the extra pixel.
        val childId = node.children[i]
        if (clipped && childId !in fieldPath!!) continue
        val child = scene.nodes[childId] ?: continue
        val parentAxes = if (LAYOUT_PANS) out.panAxes else null
        val found = hitTestNode(
            scene,
            transformFor,
            child,
            childX,
            childY,
            childSx,
            childSy,
            out,
            hasActiveModal = hasActiveModal,
            nativeViewsEnabled = nativeViewsEnabled,
            hiddenReorderRowId = hiddenReorderRowId,
            fieldPath = fieldPath,
            // Even an unpainted, disabled child can opt back into pointer events.
            observed = POINTER_EVENTS && (observed || node.isPointerNone && node.takesPointer),
        )
        if (LAYOUT_PANS) out.panAxes = parentAxes
        if (found) {
            if (!node.inert) {
                out.include(node, nx, ny, effH)
                if (inside && out.fieldId == 0 && out.pressableId == 0 &&
                    node.isPressable && !node.isDisabled && !node.isPointerNone
                ) {
                    out.press(node, sx, sy, nx, ny, effH)
                }
            }
            return true
        }
    }
    if (node.inert || !inside || node.isPointerNone) return false
    if (APP_SURFACES && scene.isSurface(node)) {
        if (clipped || node.isDisabled || !pointInsideRoundedNativeNode(node, nx, ny, effH)) return false
        out.include(node, nx, ny, effH)
        return true
    }
    // An editor owns its content box even when its background is transparent.
    if (node.isEditable) {
        out.fieldId = node.id
        out.hitAny = true
        out.include(node, nx, ny, effH)
        return true
    }
    if (EXACT_VIDEO_CONTROLS_ENABLED && node.kind == KIND_VIDEO && !node.isDisabled) {
        val controls = scene.videoControls?.invoke(node.id)
        if (controls != null && pointInsideRoundedNativeNode(node, nx, ny, effH)) {
            // Only the visible bar takes the native stream. Keep body drags on
            // the canvas even if scrolling retires the player before release.
            if (controls.hitsBar(effH - ny)) {
                out.nativeViewId = node.id
            } else {
                out.videoTap = controls
                out.press(node, sx, sy, nx, ny, effH)
            }
            out.hitAny = true
            out.include(node, nx, ny, effH)
            return true
        }
    }
    if (((WEB_FRAMES && node.kind == KIND_FRAME) ||
            (EXACT_NATIVE_VIEWS_ENABLED && nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW)) &&
        node.shownWidth > 0f && effH > 0f
    ) {
        if (!pointInsideRoundedNativeNode(node, nx, ny, effH)) return false
        if (!node.isDisabled) out.nativeViewId = node.id
        out.hitAny = true
        out.include(node, nx, ny, effH)
        return true
    }
    if (TEXT_SELECTION && scene.selectable(node)) {
        out.textId = node.id
        out.hitAny = true
        out.include(node, nx, ny, effH)
        return true
    }
    val pressable = (node.isPressable || SLIDERS && node.kind == KIND_RANGE) && !node.isDisabled
    if (!hovers && !(drops && node.id in scene.dropFilters) && !(INTEREST && node.hasHint) && !node.hasGesture && !node.isReorderHandle && !node.isScrollable &&
        node.bgColor == 0 && (!EXACT_GRADIENTS_ENABLED || !scene.gradients.isPainted(node.id)) &&
        !pressable && node.hitPolicy == 0 && !(TOGGLES && node.isToggleLabel) && !(CONTEXT_MENUS && node.asksContext) &&
        !(KEY_SURFACES && node.takesKeys) && !(POINTER_EVENTS && (observed || node.takesPointer))) return false
    if ((WEB_FRAMES || (EXACT_NATIVE_VIEWS_ENABLED && nativeViewsEnabled)) &&
        !node.hasGesture && !node.isReorderHandle && !node.isScrollable &&
        !pressable && node.hitPolicy == 0 &&
        node.shownWidth > 0f && effH > 0f && !pointInsideRoundedNativeNode(node, nx, ny, effH)
    ) return false
    if (EXACT_NATIVE_VIEWS_ENABLED) out.hitAny = true
    out.include(node, nx, ny, effH)
    if (pressable && !node.isPointerNone && out.pressableId == 0) {
        out.press(node, sx, sy, nx, ny, effH)
        return true
    }
    return true
}
