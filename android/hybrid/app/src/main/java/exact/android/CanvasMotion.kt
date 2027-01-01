package exact.android

import java.nio.ByteBuffer

// NativeEvent tags from scene/tables/scene.json, carried by the Rust projection.
internal const val HEIGHT_HANDLE = 12
internal const val TRANSFORM_RELEASE = 13
internal const val PHOTO_HANDLE = 24

/**
 * `touch-action="manipulation"` in the policy, and `pinch-zoom` beside bit 0: a scroller that zooms has no
 * double tap, but its pinch.
 */
internal const val MANIPULATION = 32

/** The ways a scroller can go. A finger that moves left scrolls to the right. */
internal const val PAN_LEFT = 1
internal const val PAN_RIGHT = 2
internal const val PAN_UP = 4
internal const val PAN_DOWN = 8
internal const val PAN_X = PAN_LEFT or PAN_RIGHT
internal const val PAN_Y = PAN_UP or PAN_DOWN
internal const val PAN_ALL = PAN_X or PAN_Y

/** The bits of the policy that hold directions of `touch-action` beside its low two. */
private const val DIRECTIONS = 3 shl 8

/** The policy without the place where a pan can start. */
internal const val POLICY_KIND = 63 or DIRECTIONS

/** `-exact-pan-start="none"`: a side without a length. */
internal const val PAN_STOP = 64

internal fun stopsPan(policy: Int) = policy and PAN_STOP != 0 && policy ushr 10 == 0

/** The way that a drag asks the scrollers to go. */
internal fun panWay(dx: Float, dy: Float) =
    if (horizontalDrag(dx, dy)) { if (dx < 0f) PAN_RIGHT else PAN_LEFT } else if (dy < 0f) PAN_DOWN else PAN_UP

internal data class CanvasMotion(
    val kind: Int, val depth: Int, val policy: Int,
    val tx: Float, val ty: Float, val scale: Float,
    val timing: CanvasTiming?,
    val opacityTiming: CanvasTiming? = null,
    val translateTiming: CanvasTiming? = null, val txPct: Float = 0f, val tyPct: Float = 0f,
    val immediate: Int = 0, val rotateTiming: CanvasTiming? = null, val rotate: Float = 0f,
    val scaleY: Float = scale, val program: MotionProgram? = null,
) {
    /**
     * The ways that `touch-action` closes to a scroll. `pan_policy` in `presentation.rs` writes the bits.
     * Layout pan listeners occupy bits 2–4.
     */
    val closed: Int get() {
        val right = policy and 1
        val down = right xor (policy shr 1 and 1)
        val left = right xor (policy shr 8 and 1)
        val up = down xor (policy shr 9 and 1)
        return left or (right shl 1) or (up shl 2) or (down shl 3)
    }
    val hasScale get() = scale != 1f || scaleY != 1f || timing != null
    /** Whether the drawn opacity can differ from the box's own. */
    val fades get() = opacityTiming != null || KEYFRAMES && keyframes != null
    val observesOpacity get() = opacityTiming != null || immediate and 16 != 0
    val observesTranslate get() = translateTiming != null || immediate and 32 != 0
    val observesRotate get() = rotateTiming != null || immediate and 256 != 0
    val hasTransform get() = LIST_TRANSITIONS && list != null || hasScale || tx != 0f || ty != 0f || observesOpacity || observesTranslate || observesRotate
    val empty get() = kind == 0 && policy == 0 && !hasTransform
}

/** The app chose `none` for the whole list. */
internal const val NONE = 512

/**
 * How translation, scale and rotation reach the values that the app writes on an element with a gesture. The columns
 * of each row are the curve, duration, delay and four parameters. -1 is `none`, -2 the gesture's own spring.
 */
internal fun CanvasMotion?.clocks(): DoubleArray {
    val rows = DoubleArray(21)
    val untimed = if (this != null && immediate and NONE != 0) -1.0 else -2.0
    fun put(at: Int, timing: CanvasTiming?) {
        rows[at] = untimed
        with(timing ?: return) {
            rows[at] = curve.toDouble()
            floatArrayOf(duration, delay, p1, p2, p3, p4).forEachIndexed { i, value -> rows[at + 1 + i] = value.toDouble() }
        }
    }
    put(0, this?.translateTiming)
    put(7, this?.timing)
    put(14, this?.rotateTiming)
    return rows
}

internal data class CanvasTiming(val curve: Int, val duration: Float, val delay: Float,
    val p1: Float, val p2: Float, val p3: Float, val p4: Float)

internal fun ByteBuffer.readTiming(): CanvasTiming {
    val curve = int
    check(curve in 0..6 && remaining() >= if (curve == 6) 24 else 20) { "Invalid motion timing" }
    val timing = CanvasTiming(curve, float, float, float, float, float, if (curve == 6) float else 0f)
    with(timing) {
        check(duration.isFinite() && duration >= 0 && delay.isFinite())
        check(p1.isFinite() && p2.isFinite() && p3.isFinite() && p4.isFinite())
        check(curve != 5 || (p1 > 0 && p2 >= 0 && p3 > 0 && delay >= 0))
        check(curve != 6 || (p1 in 0f..1f && p3 in 0f..1f))
    }
    return timing
}

private fun ByteBuffer.skipTiming() {
    val curve = int
    check(curve in 0..6 && remaining() >= if (curve == 6) 24 else 20) { "Invalid motion timing" }
    val duration = float
    val delay = float
    val p1 = float
    val p2 = float
    val p3 = float
    val p4 = if (curve == 6) float else 0f
    check(duration.isFinite() && duration >= 0 && delay.isFinite())
    check(p1.isFinite() && p2.isFinite() && p3.isFinite() && p4.isFinite())
    check(curve != 5 || (p1 > 0 && p2 >= 0 && p3 > 0 && delay >= 0))
    check(curve != 6 || (p1 in 0f..1f && p3 in 0f..1f))
}

/** A box at zero opacity takes no press, unless its keyframes can show it. */
internal val SceneNode.unseen get() = opacity <= 0f && !hasKeyframes

internal val SceneNode.hasKeyframes get() = KEYFRAMES && motion?.keyframes != null

/** The opacity by which touch and TalkBack find a box: the one that keyframes draw, but the end of a transition. */
internal fun SceneNode.foundOpacity(sample: GestureController.TransformState?): Float =
    if (hasKeyframes) sample.drawnOpacity(opacity) else opacity * (sample?.opacity ?: 1f)

internal val SceneNode.hasGesture get() = gestureSpec.isNotEmpty() || motion?.kind == HEIGHT_HANDLE

// LLP 1215.005.000 D1. A missing key retains its value. An identity record clears it.
internal fun SceneState.readMotion(buf: ByteBuffer) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != 0x4e544f4d) return
    buf.int
    check(buf.remaining() >= 4) { "Missing motion count" }
    val count = buf.int
    check(count in 1..buf.remaining() / 60) { "Invalid motion count" }
    var lastDirtyParent = 0
    repeat(count) {
        val id = buf.int
        val node = checkNotNull(nodeById(id)) { "Missing motion node" }
        val kind = buf.int
        val depth = buf.int
        val policy = buf.int
        check((kind == 0 && depth == 0) ||
            ((kind == HEIGHT_HANDLE || kind == PHOTO_HANDLE) && depth in 1..MAX_SCENE_DEPTH))
        val stop = LAYOUT_PANS && kind == 0 && policy and 4 == 0 && stopsPan(policy)
        val pans = (if (node.zooms || policy and 3 == 1) policy and MANIPULATION.inv() else policy) and
            (if (stop) DIRECTIONS or PAN_STOP else DIRECTIONS).inv()
        val band = pans ushr 6 == 0 || (LAYOUT_PANS && (pans ushr 10) in 1..(Float.MAX_VALUE.toBits() ushr 9))
        check(pans in 0..3 || (kind == 0 && band && pans and 32 == 0 && pans and 4 != 0)) {
            "Invalid touch policy $policy for motion kind $kind"
        }
        val tx = buf.float
        val ty = buf.float
        val scale = buf.float
        val scaleY = buf.float
        val flags = buf.int
        // An exit alone carries a row for matching, even in a build without an entrance player.
        val exitOnly = EXIT_MOTION && flags and 2048 != 0
        val timed = if (exitOnly) flags xor 2048 else flags
        val allowed = 895 or (if (KEYFRAMES) 128 else 0) or (if (LIST_TRANSITIONS) 1024 else 0)
        check(tx.isFinite() && ty.isFinite() && scale.isFinite() && scaleY.isFinite() && timed and allowed.inv() == 0)
        // Only layout timing is valid without the gesture controller.
        if (!GESTURE_TRANSFORMS) check(timed == 0 || timed == 2) { "Rebuild with the gesture controller for transitions" }
        val style = if (GESTURE_TRANSFORMS) timed else 0
        val immediate = style and (16 or 32 or 256 or NONE)
        check(style and ((immediate and NONE.inv()) shr 2) == 0 && (immediate and NONE == 0 || style and 1 == 0))
        val timing = if (style and 1 != 0) buf.readTiming() else {
            buf.skipTiming()
            null
        }
        layoutMotion.read(node, buf, timed and 2 != 0)
        val opacity = if (style and 4 != 0) buf.readTiming() else null
        val translate = if (style and 8 != 0) buf.readTiming() else null
        val percentages = style and (8 or 32) != 0
        check(!percentages || buf.remaining() >= 8) { "Missing translation percentages" }
        val txPct = if (percentages) buf.float else 0f
        val tyPct = if (percentages) buf.float else 0f
        check(txPct.isFinite() && tyPct.isFinite())
        val rotateTiming = if (style and 64 != 0) buf.readTiming() else null
        val turns = style and (64 or 256) != 0
        check(!turns || buf.remaining() >= 4) { "Missing rotation" }
        val rotate = if (turns) buf.float else 0f
        check(rotate.isFinite())
        val keyframes = if (KEYFRAMES && style and 128 != 0) readUtf8(buf) else null
        if (EXIT_MOTION && (exitOnly || keyframes != null)) exits.arrive(this, node, keyframes, buf)
        val program = readProgram(buf, style, keyframes)
        val empty = (!LIST_TRANSITIONS || style and 1024 == 0) && kind == 0 && policy == 0 && scale == 1f && scaleY == 1f && timing == null && tx == 0f && ty == 0f &&
            opacity == null && translate == null && rotateTiming == null && immediate == 0
        val prev = node.motion
        val sameBinding = prev != null && prev.kind == kind && prev.depth == depth &&
            (prev.policy xor policy) and POLICY_KIND == 0 && prev.scale == scale && prev.scaleY == scaleY && prev.timing == timing &&
            prev.opacityTiming == opacity && prev.translateTiming == translate && prev.immediate == immediate &&
            prev.rotateTiming == rotateTiming && prev.rotate == rotate && prev.program == program
        if (empty && prev == null) return@repeat
        if (sameBinding && prev.tx == tx && prev.ty == ty && prev.txPct == txPct && prev.tyPct == tyPct) {
            if (prev.policy != policy) node.motion = prev.copy(policy = policy)
            return@repeat
        }

        val next = if (empty) null else CanvasMotion(
            kind, depth, policy, tx, ty, scale, timing, opacity, translate, txPct, tyPct, immediate, rotateTiming, rotate, scaleY, program,
        )
        node.motion = next
        if (next == null) motionIds.remove(id) else motionIds.add(id)
        val pureTranslate = sameBinding && next != null
        // EXTF updates the displayed bounds. Adding or removing a transform still changes ownership.
        val movingPan = LAYOUT_PANS && !percentages && pureTranslate && policy and 4 != 0 &&
            prev.hasTransform && (tx != 0f || ty != 0f)
        if (!movingPan) {
            gesturesChanged = true
            axTopologyChanged = true
        }
        if (pureTranslate) {
            val pid = node.parentId
            if (pid != 0 && pid != lastDirtyParent) {
                lastDirtyParent = pid
                val parent = nodeById(pid)
                if (parent != null && !parent.isScrollable) markEnclosingRowDirty(pid)
            }
        } else {
            node.renderDirty = true
            markEnclosingRowDirty(id)
        }
    }
}

internal data class MotionBinding(
    val generation: Int, var spec: String, val kind: Int, val target: Int,
    val path: List<Pair<Int, Int>>, val clip: Int,
) {
    // A new touch supersedes an outstanding release without changing the registration.
    var contactSequence = 0L
    // A swipe can take a percentage knee after a resize during this contact.
    var contactWidth = 0f

    /** The timings that the engine has. */
    var clocks: DoubleArray? = null
}

internal inline fun SceneNode.observeTransform(observe: (Int, Float, Float) -> Boolean): Boolean {
    val translated = gestureStyleMask and 1 != 0 && observe(0, gestureAuthoredTx, gestureAuthoredTy)
    val scaled = gestureStyleMask and 2 != 0 && observe(1, gestureAuthoredScale, 0f)
    val rotated = gestureStyleMask and 4 != 0 && observe(2, gestureAuthoredRot, 0f)
    return translated || scaled || rotated
}

internal inline fun SceneState.photoSettlement(
    id: Int,
    registrations: Map<Int, MotionBinding>,
    crossinline sync: (SceneNode) -> Unit,
): (() -> Unit)? {
    val binding = registrations[id] ?: return null
    val mask = nodes[id]?.gestureStyleMask ?: return null
    if (binding.kind != 0 || mask and 7 == 0) return null
    val contact = binding.contactSequence
    return {
        val node = nodes[id]
        if (registrations[id] === binding && binding.contactSequence == contact && node?.generation == binding.generation) {
            sync(node)
        }
    }
}

internal fun SceneState.motionBinding(handle: SceneNode, root: Int): MotionBinding? {
    val spec = handle.gestureSpec
    val m = handle.motion
    val kind = m?.kind ?: 0
    if (kind == 0) return MotionBinding(handle.generation, spec, 0, handle.id, emptyList(), 0)
    if (handle.inert || handle.isDisabled || handle.isCovered) return null
    val path = ArrayList<Pair<Int, Int>>()
    var node = handle
    repeat(m!!.depth) {
        if (node.id == root || node.isDialogRoot) return null
        node = nodes[node.parentId] ?: return null
        if (node.inert || node.isCovered || node.id == handle.id) return null
        path.add(node.id to node.generation)
    }
    val target = node.id
    var clip = 0
    if (kind == PHOTO_HANDLE) {
        if (node.id == root || node.isDialogRoot) return null
        node = nodes[node.parentId] ?: return null
        clip = node.id
        path.add(node.id to node.generation)
    }
    // A dialog has its own canvas, even though it shares the scene.
    repeat(MAX_SCENE_DEPTH) {
        if (node.id == root || (root == 0 && node.parentId == 0 && !node.isDialogRoot)) {
            return MotionBinding(handle.generation, spec, kind, target, path, clip)
        }
        if (node.isDialogRoot || node.isCovered) return null
        node = nodes[node.parentId] ?: return null
    }
    return null
}

internal data class PhotoSize(val cw: Float, val ch: Float, val width: Float, val height: Float) {
    fun payload() = "$cw,$ch,$width,$height"
}

internal fun SceneState.geometry(binding: MotionBinding): PhotoSize? {
    val clip = nodes[binding.clip] ?: return null
    val photo = nodes[binding.target] ?: return null
    return PhotoSize(clip.width, clip.height, photo.width, photo.height)
}

internal fun SceneState.readGestureStyles(buf: ByteBuffer) {
    check(buf.remaining() >= 4) { "truncated gesture style count" }
    val styleCount = buf.int
    check(styleCount >= 0 && styleCount <= buf.remaining() / 29) {
        "invalid gesture style count $styleCount (remaining=${buf.remaining()})"
    }
    for (i in 0 until styleCount) {
        val gid = buf.int
        val smask = buf.get().toInt() and 0xFF
        val tx = buf.float
        val ty = buf.float
        val sc = buf.float
        val rot = buf.float
        buf.float // The paint already carries the authored opacity.
        val h = buf.float
        val node = nodes[gid]
        if (node != null) {
            node.gestureStyleMask = smask
            node.gestureAuthoredTx = tx
            node.gestureAuthoredTy = ty
            node.gestureAuthoredScale = sc
            node.gestureAuthoredRot = rot
            node.gestureAuthoredHeight = h
            gesturesChanged = true
        }
    }
}

internal fun SceneNode.canCull(scene: SceneState, sample: GestureController.TransformState?) =
    (sample == null || (sample.scale in -1f..1f && sample.scaleY in -1f..1f && sample.rotateDeg == 0f)) &&
        (scene.gestureAncestors.isEmpty() || id !in scene.gestureAncestors) &&
        !scene.isOverflowAncestor(id)
