package exact.android

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val ACCENT = 0xff0b57d0.toInt()
private const val QUIET = 0xff49454f.toInt()
private const val WHITE = 0xffffffff.toInt()

private class ToggleBox(
    val id: Int,
    val parent: Int,
    val frame: List<Float>,
    val kind: Int = KIND_BOX,
    val flags: Int = 0,
    val children: List<Int> = emptyList(),
    val ink: Int = if (flags and FLAG_AX_CHECKED != 0) ACCENT else QUIET,
    val ground: Int = 0,
)

private fun SceneState.publish(revision: Long, whole: Boolean, boxes: List<ToggleBox>) {
    val buf = ByteBuffer.allocate(4096).order(ByteOrder.LITTLE_ENDIAN)
    fun zeros(bytes: Int) = repeat(bytes) { buf.put(0) }
    buf.putLong(revision).putInt(1).put(if (whole) 1 else 0).putInt(1).putInt(1).putInt(0).putInt(0)
    buf.putInt(boxes.size)
    for (box in boxes) {
        buf.putInt(box.id).put(0xFF.toByte()).putInt(1)
        buf.put(box.kind.toByte()).put(ROLE_NONE.toByte()).putInt(box.flags).putInt(box.parent)
        for (edge in box.frame) buf.putFloat(edge)
        zeros(1)
        buf.putInt(box.ground)
        zeros(48)
        buf.putInt(box.ink)
        zeros(11)
        buf.put(0x10) // The colour above counts.
        buf.putFloat(1f) // opacity
        zeros(3 + 17 + 16)
        buf.putInt(box.children.size)
        for (child in box.children) buf.putInt(child)
        zeros(5 * 4 + 1)
    }
    zeros(16)
    applyDelta(buf.array().copyOf(buf.position()))
}

private const val ON = FLAG_PRESSABLE or FLAG_AX_CHECKED

internal fun testToggles() {
    pictures()
    motion()
    touches()
    words()
}

private fun toggle(kind: Int, flags: Int, ink: Int = if (flags and FLAG_AX_CHECKED != 0) ACCENT else QUIET) =
    SceneState().apply { publish(1, true, listOf(ToggleBox(1, 0, listOf(0f, 0f, 52f, 32f), kind, flags, ink = ink))) }

private fun SceneState.picture(width: Int, height: Int): Bitmap {
    val pixels = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val paint = Paint()
    Canvas(pixels).drawToggle(this, nodes.getValue(1), width.toFloat(), height.toFloat(), paint)
    check(paint.style == Paint.Style.FILL) { "the shared paint fills again" }
    return pixels
}

private fun Bitmap.expect(name: String, vararg points: Pair<Pair<Int, Int>, Int>) {
    for ((at, colour) in points) requireHybridEquals(
        Integer.toHexString(colour), Integer.toHexString(getPixel(at.first, at.second)), "$name at $at",
    )
}

private fun pictures() {
    val wash = QUIET and 0xffffff or (0x1f shl 24)
    for (rtl in listOf(false, true)) {
        val side = if (rtl) FLAG_LAYOUT_RTL else 0
        fun x(at: Int) = if (rtl) 51 - at else at
        toggle(KIND_SWITCH, FLAG_PRESSABLE or side).picture(52, 32).expect(
            "off, rtl $rtl", (0 to 0) to 0, (x(26) to 0) to QUIET, (x(16) to 16) to QUIET, (x(36) to 16) to wash,
        )
        toggle(KIND_SWITCH, ON or side).picture(52, 32).expect(
            "on, rtl $rtl", (0 to 0) to 0, (x(26) to 0) to ACCENT, (x(16) to 16) to ACCENT, (x(36) to 16) to WHITE,
            (x(47) to 16) to WHITE, (x(49) to 16) to ACCENT,
        )
    }
    // In the dark theme the accent is light, and what is drawn on it is black.
    toggle(KIND_SWITCH, ON, ink = 0xffa8c7fa.toInt()).picture(52, 32).expect("dark", (36 to 16) to 0xff000000.toInt())
    toggle(KIND_CHECKBOX, FLAG_PRESSABLE).picture(18, 18).expect(
        "empty box", (9 to 0) to QUIET, (0 to 9) to QUIET, (9 to 9) to 0, (6 to 11) to 0,
    )
    toggle(KIND_CHECKBOX, ON).picture(18, 18).expect(
        "ticked box", (9 to 0) to ACCENT, (3 to 3) to ACCENT, (7 to 12) to WHITE, (12 to 7) to WHITE,
    )
    // A stretched box keeps the shape in its middle, and an authored size scales it.
    toggle(KIND_CHECKBOX, ON).picture(100, 18).expect("wide", (30 to 9) to 0, (42 to 9) to ACCENT, (59 to 9) to 0)
    toggle(KIND_CHECKBOX, ON).picture(36, 36).expect("large", (1 to 18) to ACCENT, (15 to 24) to WHITE)
    val grey = 0x611d1b20
    toggle(KIND_CHECKBOX, FLAG_DISABLED or FLAG_AX_CHECKED, ink = grey).picture(18, 18).expect("disabled", (9 to 1) to grey)
}

private fun motion() {
    val scene = toggle(KIND_SWITCH, FLAG_PRESSABLE)
    val node = scene.nodes.getValue(1)
    fun turn(revision: Long, flags: Int, ink: Int) =
        scene.publish(revision, false, listOf(ToggleBox(1, 0, listOf(0f, 0f, 52f, 32f), KIND_SWITCH, flags, ink = ink)))
    fun at() = scene.toggles.getValue(node).at
    check(!scene.turnToggles(0, true) && at() == 0f) { "a mounted toggle is at rest" }
    turn(2, ON, ACCENT)
    scene.picture(52, 32).expect("the turn starts off", (16 to 16) to QUIET)
    check(scene.turnToggles(1000, true) && at() == 0f)
    check(scene.turnToggles(1100, true) && at() == 0.5f) { "halfway: ${at()}" }
    val half = scene.picture(52, 32)
    val thumb = half.getPixel(26, 16)
    check(half.getPixel(18, 16) == thumb && half.getPixel(34, 16) == thumb) { "halfway the thumb is in the middle" }
    check(half.getPixel(12, 16) != thumb && half.getPixel(40, 16) != thumb) { "the track shows on both sides" }
    turn(3, FLAG_PRESSABLE, QUIET)
    check(scene.turnToggles(1200, true) && at() == 0.5f) { "a turn back starts where the thumb is" }
    node.renderDirty = false
    check(!scene.turnToggles(1400, true) && at() == 0f && node.renderDirty) { "the last frame is drawn" }
    node.renderDirty = false
    check(!scene.turnToggles(1500, true) && !node.renderDirty) { "a toggle at rest draws no frames" }
    turn(4, ON, ACCENT)
    check(!scene.turnToggles(1600, false) && at() == 1f) { "without animations the state shows at once" }
    turn(5, FLAG_DISABLED, ACCENT)
    check(node.renderDirty && scene.turnToggles(1700, true)) { "a change without a new colour redraws" }
    scene.publish(6, true, listOf(ToggleBox(2, 0, listOf(0f, 0f, 9f, 9f))))
    check(scene.toggles.isEmpty()) { "a removed toggle is forgotten" }
}

private fun touches() {
    val page = listOf(0f, 0f, 300f, 400f)
    val label = FLAG_TOGGLE_LABEL
    val scene = SceneState()
    fun boxes(cover: Int = 0, first: Int = ON) = listOf(
        ToggleBox(1, 0, page, children = listOf(2, 5, 6, 7, 8, 11, 13, 10), ground = WHITE),
        // A row with a title, a checkbox, a button of its own and a painted icon.
        ToggleBox(2, 1, listOf(0f, 0f, 300f, 60f), flags = label, children = listOf(3, 4, 15)),
        ToggleBox(3, 2, listOf(270f, 21f, 18f, 18f), KIND_CHECKBOX, FLAG_PRESSABLE),
        ToggleBox(4, 2, listOf(100f, 10f, 40f, 40f), KIND_PRESSABLE, FLAG_PRESSABLE),
        ToggleBox(15, 2, listOf(160f, 10f, 40f, 40f), ground = QUIET),
        // Two rows of switches, each lower than a touch target.
        ToggleBox(5, 1, listOf(0f, 100f, 52f, 32f), KIND_SWITCH, first),
        ToggleBox(6, 1, listOf(0f, 136f, 52f, 32f), KIND_SWITCH, ON),
        ToggleBox(7, 1, listOf(0f, 220f, 18f, 18f), KIND_CHECKBOX, FLAG_PRESSABLE or FLAG_DISABLED),
        ToggleBox(8, 1, listOf(100f, 200f, 100f, 100f), KIND_SCROLL, FLAG_SCROLLS, children = listOf(9)),
        ToggleBox(9, 8, listOf(40f, 90f, 18f, 18f), KIND_CHECKBOX, FLAG_PRESSABLE),
        ToggleBox(10, 1, listOf(0f, 0f, 300f, 60f), ground = cover),
        // Two low labels, one above the other.
        ToggleBox(11, 1, listOf(0f, 320f, 300f, 20f), flags = label, children = listOf(12)),
        ToggleBox(12, 11, listOf(0f, 1f, 18f, 18f), KIND_CHECKBOX, FLAG_PRESSABLE),
        ToggleBox(13, 1, listOf(0f, 340f, 300f, 20f), flags = label, children = listOf(14)),
        ToggleBox(14, 13, listOf(60f, 1f, 18f, 18f), KIND_CHECKBOX, FLAG_PRESSABLE),
    )
    scene.publish(1, true, boxes())
    fun expect(id: Int, x: Float, y: Float, name: String) =
        requireHybridEquals(id, hitTestScene(scene, 0, { null }, x, y).pressableId, name)
    expect(3, 10f, 30f, "the title of a label")
    expect(3, 279f, 30f, "the checkbox itself")
    expect(4, 120f, 30f, "a button in a label")
    expect(3, 170f, 30f, "the icon of a label")
    expect(0, 10f, 64f, "below the label")
    expect(5, 50f, 95f, "above the first switch")
    expect(0, 50f, 91f, "outside of the target")
    expect(5, 50f, 131f, "the first switch, in the target of the second")
    expect(6, 50f, 135f, "nearer to the second switch")
    expect(0, 9f, 229f, "a disabled checkbox")
    expect(0, 9f, 245f, "beside a disabled checkbox")
    expect(9, 162f, 298f, "beside a checkbox in a scroller")
    expect(0, 149f, 305f, "below the edge that cuts it off")
    expect(12, 55f, 338f, "in a label, nearer to the checkbox of the next one")
    val turn = GestureController.TransformState().apply { rotateDeg = 90f }
    val turned = hitTestScene(scene, 0, { id -> turn.takeIf { id == 5 } }, 50f, 95f)
    requireHybridEquals(0, turned.pressableId, "beside a switch that is turned")
    val hit = hitTestScene(scene, 0, { null }, 10f, 30f)
    requireHybridEquals(
        listOf(270f, 21f, 18f, 18f), hit.run { listOf(pressableX, pressableY, pressableW, pressableH) }, "the box",
    )
    requireHybridEquals(listOf(4), listOf(3, 4, 5).filter(scene::recordsPress), "presses with a record")
    val corners = FloatArray(4)
    hit.rippleToggle(scene, scene.nodes.getValue(3), 2f, corners)
    requireHybridEquals(
        listOf(259f, 10f, 40f, 40f), hit.run { listOf(pressableX, pressableY, pressableW, pressableH) }, "the ripple",
    )
    requireHybridEquals(List(4) { 40f }, corners.toList(), "a round ripple")
    val on = hitTestScene(scene, 0, { null }, 26f, 116f)
    on.rippleToggle(scene, scene.nodes.getValue(5), 1f, corners)
    requireHybridEquals(36f to 116f, on.pressableTouchX to on.pressableTouchY, "the ripple around the thumb")
    scene.publish(2, true, boxes(cover = WHITE))
    expect(0, 10f, 30f, "a label under another box")
    expect(0, 279f, 30f, "a checkbox under another box")
    scene.publish(3, true, boxes(first = ON or FLAG_COVERED))
    expect(0, 50f, 95f, "beside a covered switch")
}

/** A screen reader needs the word for "off" as well, which the checked bit alone does not give it. */
private fun words() {
    val field = sun.misc.Unsafe::class.java.getDeclaredField("theUnsafe").apply { isAccessible = true }
    val context = (field.get(null) as sun.misc.Unsafe).allocateInstance(Application::class.java) as Application
    val said = listOf(KIND_CHECKBOX, KIND_SWITCH).flatMap { kind ->
        listOf(FLAG_PRESSABLE, ON).map { toggle(kind, it).nodes.getValue(1).stateWords(context) }
    }
    requireHybridEquals(listOf<CharSequence?>("not checked", "checked", "OFF", "ON"), said, "the words for the state")
}
