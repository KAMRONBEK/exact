package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.widget.CheckBox
import android.widget.CompoundButton
import android.widget.Switch
import kotlin.math.hypot
import kotlin.math.roundToInt

internal const val TOGGLES = true

private const val TURN_MS = 200f
/** The side of the smallest touch target, in dp (developer.android.com/guide/topics/ui/accessibility/apps#touch-targets). */
private const val TARGET = 48f
/** The radius of the ripple, in dp. */
private const val HALO = 20f

/** The way of a toggle to its state, from 0 for off to 1 for on. */
internal class Turn(val generation: Int, var goal: Float, ink: Int) {
    var at = goal
    var from = goal
    var startedMs = -1L
    var offInk = ink
    var onInk = ink
}

open class ToggleOwner : ProgressOwner() {
    internal val toggles = HashMap<SceneNode, Turn>()
    internal var turning = false
}

internal val SceneNode.isToggle get() = kind == KIND_CHECKBOX || kind == KIND_SWITCH

/**
 * "On" or "not checked" in the phone's language, from the platform's own control. Without it a screen
 * reader says nothing about an empty checkbox.
 */
internal fun SceneNode.stateWords(context: Context): CharSequence? {
    val control: CompoundButton = if (kind == KIND_SWITCH) Switch(context) else CheckBox(context)
    control.isChecked = isAxChecked
    return control.stateDescription
}

/** A toggle that mounts shows its state at once. A later change of the state moves it. */
internal fun SceneState.trackToggle(node: SceneNode) {
    if (!node.isToggle) return forgetToggle(node)
    val goal = if (node.isAxChecked) 1f else 0f
    val turn = toggles[node]?.takeIf { it.generation == node.generation }
        ?: Turn(node.generation, goal, node.textColor).also { toggles[node] = it }
    if (turn.goal != goal) {
        turn.from = turn.at
        turn.goal = goal
        turn.startedMs = -1L
        turning = true
    }
    if (goal == 1f) turn.onInk = node.textColor else turn.offInk = node.textColor
}

internal fun SceneState.forgetToggle(node: SceneNode) {
    toggles.remove(node)
}

/** Moves each toggle on its way and redraws its cached row. True while one has further to go. */
internal fun SceneState.turnToggles(nowMs: Long, animated: Boolean): Boolean {
    if (!turning) return false
    turning = false
    for ((node, turn) in toggles) {
        if (turn.at == turn.goal) continue
        if (turn.startedMs < 0) turn.startedMs = nowMs
        val t = if (animated) (nowMs - turn.startedMs) / TURN_MS else 1f
        turn.at = if (t < 1f) turn.from + (turn.goal - turn.from) * t * t * (3f - 2f * t) else turn.goal
        if (t < 1f) turning = true
        markEnclosingRowDirty(node.id)
    }
    return turning
}

private fun mix(a: Int, b: Int, t: Float): Int {
    var colour = 0
    for (shift in 0..24 step 8) {
        val from = (a ushr shift) and 255
        colour = colour or ((from + (((b ushr shift) and 255) - from) * t).roundToInt() shl shift)
    }
    return colour
}

private fun faded(colour: Int, by: Float) = (colour and 0xffffff) or (((colour ushr 24) * by).roundToInt() shl 24)

/**
 * A switch or checkbox as Material 3 draws it, in the middle of its box and as large as fits
 * (m3.material.io/components/switch/specs, m3.material.io/components/checkbox/specs).
 */
internal fun Canvas.drawToggle(scene: SceneState, node: SceneNode, w: Float, h: Float, paint: Paint) {
    val turn = scene.toggles[node] ?: return
    val on = turn.at
    val ink = mix(turn.offInk, turn.onInk, on)
    // The accent decides whether the mark on it is black or white, as for the caption of a filled button.
    val mark = if (Color.luminance(turn.onInk or (255 shl 24)) > 0.179f) Color.BLACK else Color.WHITE
    val switch = node.kind == KIND_SWITCH
    val wide = if (switch) 52f else 18f
    val high = if (switch) 32f else 18f
    val dp = minOf(w / wide, h / high)
    val left = (w - wide * dp) / 2f
    val top = (h - high * dp) / 2f
    val round = if (switch) 16f else 2f
    fun box(inset: Float) = drawRoundRect(
        left + inset * dp, top + inset * dp, left + (wide - inset) * dp, top + (high - inset) * dp,
        (round - inset) * dp, (round - inset) * dp, paint,
    )
    paint.color = faded(ink, if (switch) 0.12f + 0.88f * on else on)
    box(0f)
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = 2f * dp
    paint.color = faded(ink, 1f - on)
    if (on < 1f) box(1f)
    if (switch) {
        paint.style = Paint.Style.FILL
        paint.color = mix(ink, mark, on)
        val x = 16f + 20f * on
        val y = top + 16f * dp
        drawCircle(left + (if (node.flags and FLAG_LAYOUT_RTL != 0) wide - x else x) * dp, y, (8f + 4f * on) * dp, paint)
    } else if (on > 0f) {
        // The tick grows out of the middle.
        fun x(at: Float) = left + (9f + (at - 9f) * on) * dp
        fun y(at: Float) = top + (9f + (at - 9f) * on) * dp
        paint.color = faded(mark, on)
        paint.strokeCap = Paint.Cap.ROUND
        drawLine(x(4.5f), y(9.5f), x(7.5f), y(12.5f), paint)
        drawLine(x(7.5f), y(12.5f), x(13.5f), y(6f), paint)
        paint.strokeCap = Paint.Cap.BUTT
        paint.style = Paint.Style.FILL
    }
    paint.style = Paint.Style.FILL
}

internal val SceneNode.isToggleLabel get() = kind == KIND_BOX && flags and FLAG_TOGGLE_LABEL != 0

internal open class ToggleHit : CanvasHitState() {
    /** The first node that the touch met. */
    var first = 0

    /** The label around it. */
    var label = 0

    fun meet(node: SceneNode) {
        if (first == 0) first = node.id
        if (label == 0 && node.isToggleLabel) label = node.id
    }
}

/** Whether a touch is on a side of a toggle or beside it. No target passes the edge that cuts its toggle off. */
private fun reaches(at: Float, from: Float, to: Float, size: Float): Boolean {
    val beside = maxOf(TARGET - size, 0f) / 2f
    return at >= (if (from > 0f) from else -beside) && at <= (if (to < size) to else size + beside)
}

/** Whether the node or something around it is rotated. */
private fun SceneState.isTurned(node: SceneNode, transformFor: (Int) -> GestureController.TransformState?): Boolean {
    var at: SceneNode? = node
    while (at != null) {
        if ((transformFor(at.id)?.rotateDeg ?: 0f) != 0f) return true
        at = nodes[at.parentId]
    }
    return false
}

/**
 * Gives a touch that no control took to the toggle whose label it is on, or else to the nearest toggle
 * whose touch target it is on.
 */
internal fun CanvasHitResult.pressToggle(
    scene: SceneState,
    root: Int,
    x: Float,
    y: Float,
    transformFor: (Int) -> GestureController.TransformState?,
) {
    if (pressableId != 0 || fieldId != 0 || nativeViewId != 0 || videoTap != null) return
    val holder = if (label != 0) label else first
    var nearest = Float.MAX_VALUE
    val place = FieldPlacement()
    for (toggle in scene.toggles.keys) {
        if (!toggle.isPressable || toggle.isDisabled || toggle.isPointerNone || toggle.isCovered || toggle.inert) continue
        if (holder != 0 && !scene.isWithin(toggle.id, holder)) continue
        if (!place.resolve(scene, toggle, root, 1f, transformFor) || place.alpha <= 0f) continue
        if (label == 0) {
            val atX = (x - place.x) / place.scale
            val atY = (y - place.y) / place.scale
            val away = hypot(maxOf(-atX, atX - toggle.shownWidth, 0f), maxOf(-atY, atY - toggle.shownHeight, 0f))
            if (away >= nearest || scene.isTurned(toggle, transformFor) || place.right <= place.left || place.bottom <= place.top ||
                !reaches(atX, place.left, place.right, toggle.shownWidth) ||
                !reaches(atY, place.top, place.bottom, toggle.shownHeight)
            ) continue
            nearest = away
        }
        press(toggle, place.x, place.y, x - place.x, y - place.y, toggle.shownHeight)
    }
}

/** The ripple of a toggle fills a circle around its box or thumb. */
internal fun CanvasHitResult.rippleToggle(scene: SceneState, node: SceneNode, density: Float, corners: FloatArray) {
    val dp = minOf(pressableW / 52f, pressableH / 32f)
    val thumb = if (node.kind == KIND_SWITCH) (20f * (scene.toggles[node]?.at ?: 0f) - 10f) * dp else 0f
    pressableTouchX = pressableX + pressableW / 2f + if (node.flags and FLAG_LAYOUT_RTL != 0) -thumb else thumb
    pressableTouchY = pressableY + pressableH / 2f
    pressableX = pressableTouchX - HALO
    pressableY = pressableTouchY - HALO
    pressableW = 2f * HALO
    pressableH = 2f * HALO
    corners.fill(HALO * density)
}
