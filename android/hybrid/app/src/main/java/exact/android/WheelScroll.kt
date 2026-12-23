package exact.android

import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import kotlin.math.abs
import kotlin.math.roundToInt

// A wheel has no release. This long without another step ends its scroll.
internal const val WHEEL_END_MS = 120L

internal class WheelHold(private val view: View, private val end: () -> Unit) : Runnable {
    var active = false
        private set

    fun extend() {
        view.removeCallbacks(this)
        view.postDelayed(this, WHEEL_END_MS)
        active = true
    }

    fun stop() {
        view.removeCallbacks(this)
        active = false
    }

    override fun run() {
        active = false
        end()
    }
}

/** One wheel event in pixels, positive toward the end of the content. */
internal data class WheelStep(val across: Boolean, val px: Int) {
    val axis: Int get() = if (across) ExactCanvasView.SCROLL_AXIS_X else ExactCanvasView.SCROLL_AXIS_Y
}

internal fun ViewConfiguration.wheelStep(event: MotionEvent): WheelStep? {
    if (event.actionMasked != MotionEvent.ACTION_SCROLL || !event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
        return null
    }
    return wheelStep(
        right = event.getAxisValue(MotionEvent.AXIS_HSCROLL) * scaledHorizontalScrollFactor,
        up = event.getAxisValue(MotionEvent.AXIS_VSCROLL) * scaledVerticalScrollFactor,
        shift = event.metaState and KeyEvent.META_SHIFT_ON != 0,
    )
}

// Shift turns a vertical wheel sideways. Down becomes right.
internal fun wheelStep(right: Float, up: Float, shift: Boolean): WheelStep? {
    val turned = shift && up != 0f
    val x = if (turned) -up else right
    val y = if (turned) 0f else -up
    val across = abs(x) > abs(y)
    val px = (if (across) x else y).roundToInt()
    return if (px == 0) null else WheelStep(across, px)
}

/** Give the step to the innermost scroller that can still move that way. */
internal inline fun SceneState.scrollByWheel(
    hit: CanvasHitResult, step: WheelStep, density: Float, move: (SceneNode, Float) -> Unit,
): Boolean {
    for (id in hit.scrollers) {
        val node = nodes[id] ?: continue
        if (if (step.across) !node.canScrollX else !node.canScrollY) continue
        val from = if (step.across) node.scrollX else node.scrollY
        val to = (from + step.px / density).coerceIn(0f, scrollLimit(node, step.across))
        if (to == from) continue
        move(node, to)
        return true
    }
    return false
}

/** Hold a list from the first step until the wheel rests, so its rows settle and `scrollend` fires once. */
internal fun SceneState.holdForWheel(node: SceneNode, step: WheelStep) = CanvasHitResult().also {
    it.trackScroll(node)
    if (LIST_PLACEMENT && !step.across) placements.begin(this, node.id, it)
}
