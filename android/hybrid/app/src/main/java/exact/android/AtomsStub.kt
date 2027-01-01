@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")

package exact.android

import android.graphics.Canvas
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.EditText
import java.nio.ByteBuffer

internal const val INLINE_ATOMS = false
internal const val PILL_TRANSFER = false
internal inline fun atomClip(label: String, source: String): android.content.ClipData = error("No atoms")
internal inline fun android.view.View.shareLabels(label: String) {}
internal inline fun android.view.View.dragLabels(label: String, source: String) = false

internal const val ATOM_PRESS = 0

typealias AtomNode = ContextNode
internal typealias AtomHit = ToggleHit
internal typealias Atom = IntRange
internal typealias PillEditText = EditText

internal inline val SceneNode.atoms: Any? get() = null
internal inline val SceneNode.hearsAtoms get() = false
internal inline val CanvasHitResult.atom: Atom? get() = null
internal inline fun SceneState.readAtoms(buf: ByteBuffer) {}
internal inline fun SceneState.removeAtoms(node: SceneNode) {}
internal inline fun SceneNode.atomPicture(url: String, density: Float) = 0
internal inline val SceneNode.hasPills get() = false
internal inline fun SceneState.atomAround(node: SceneNode, offset: Int): IntRange? = null
internal inline fun SceneState.atomSource(node: SceneNode, start: Int, end: Int) = ""
internal inline fun Spanned.pillEditRange(start: Int, end: Int): Pair<Int, Int>? = null
internal inline fun Spanned.showPills(fills: Boolean, labels: Boolean) {}
internal inline fun Spanned.hidePills(hidden: Boolean) {}
internal inline fun ExactCanvasView.drawSelectedPills(canvas: Canvas, node: SceneNode) = false
internal inline fun ExactCanvasView.readyPills(layout: StaticLayout) {}
internal inline fun CanvasPrimitives.appendAtoms(
    styled: SpannableStringBuilder, node: SceneNode, run: SceneNode, ink: Int, ground: Int, width: Float,
) = false
internal inline fun ExactCanvasView.layAtoms(node: SceneNode, width: Float) {}
internal inline fun ExactCanvasView.pressAtom(id: Int, atom: Atom, metaState: Int) {}
internal inline fun CanvasHitResult.pressAtom(node: SceneNode, sx: Float, sy: Float, x: Float, y: Float, height: Float) = false
internal inline fun SceneState.describeAtoms(info: AccessibilityNodeInfo, node: SceneNode) {}
internal inline fun SceneState.spokenPills(node: SceneNode): CharSequence? = null
internal inline fun SceneNode.atomPaint(measurer: TextMeasurer, ink: Int): LabelPaint? = null
internal inline fun CanvasPrimitives.textLeading(node: SceneNode, layout: StaticLayout) =
    if (FONT_LINES && lineOf(node.lineHeight) == 0f && layout.text.styled) 0f else leading(node, layout.paint as LabelPaint)
internal inline fun SceneState.atomNamed(node: SceneNode, action: Int): Pair<SceneNode, Atom>? = null
internal inline fun SpannableStringBuilder.appendMeasured(piece: String, style: LabelPaint, limit: Int, density: Float) {}
internal inline fun PillEditText.pressNamedPill(action: Int) = false
internal inline val SceneNode.atomTables: Pair<String, String>? get() = null
internal inline fun ExactFieldHost.syncPills(binding: ExactFieldHost.FieldBinding) {}
internal inline fun ExactFieldHost.redrawPills(urls: List<String>) {}
