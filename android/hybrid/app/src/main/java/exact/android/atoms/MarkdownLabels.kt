@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")

package exact.android

import android.graphics.Canvas
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.EditText

// A Markdown text in an app without inline atoms: styled runs, and no pills among them.

internal const val PILL_TRANSFER = false
internal inline fun atomClip(label: String, source: String): android.content.ClipData = error("No atoms")
internal inline fun android.view.View.shareLabels(label: String) {}
internal inline fun android.view.View.dragLabels(label: String, source: String) = false

internal const val ATOM_PRESS = 0

internal typealias AtomHit = ToggleHit
internal typealias Atom = IntRange
internal typealias PillEditText = EditText

internal class AtomText(wire: String, dark: Boolean) {
    private val runs = textRuns(wire)

    /** The only style of a text, which needs no spans. */
    fun paint(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint? =
        runs.singleOrNull()?.paintAlone(node, measurer, ink)

    fun append(styled: SpannableStringBuilder, text: String, ground: Int, paintOf: (TextRun) -> LabelPaint) {
        val base = styled.length
        for (run in runs) {
            val start = styled.length - base
            styled.appendRun(text.substring(start, minOf(start + run.length, text.length)), run, paintOf(run), ground)
        }
    }
}

open class AtomNode : ContextNode() {
    internal var atoms: AtomText? = null
}

internal fun SceneState.setAtoms(node: SceneNode, wire: String, dark: Boolean) =
    setAtoms(node, AtomText(wire, dark))

internal fun SceneState.setAtoms(node: SceneNode, atoms: AtomText?) {
    node.atoms = atoms
    var text: SceneNode? = node
    while (text?.kind == KIND_TEXT) {
        text.cachedLayout = null
        text = nodes[text.parentId]
    }
    node.singleLineState = 0
    markEnclosingRowDirty(node.id)
}

internal fun SceneState.removeAtoms(node: SceneNode) {
    node.atoms = null
}

internal fun ExactCanvasView.layAtoms(node: SceneNode, width: Float) {
    if (node.atoms == null) return
    layRuns(node, width) { ink, _ ->
        SpannableStringBuilder().also { primitives.appendAtoms(it, node, node, ink, 0, width) }
    }
}

internal fun SpannableStringBuilder.appendMeasured(piece: String, style: LabelPaint, limit: Int, density: Float) =
    appendPiece(piece, style)

internal fun SceneState.atomSource(node: SceneNode, start: Int, end: Int): String =
    paragraphText(node, accessible = false).substring(start, end)

internal fun CanvasPrimitives.appendAtoms(
    styled: SpannableStringBuilder, node: SceneNode, run: SceneNode, ink: Int, ground: Int, width: Float,
): Boolean {
    val atoms = run.atoms ?: return false
    atoms.append(styled, node.layoutText(run.text), ground) { it.paint(run, measurer, ink) }
    return true
}

internal inline val SceneNode.hearsAtoms get() = false
internal inline val CanvasHitResult.atom: Atom? get() = null
internal inline fun SceneNode.atomPicture(url: String, density: Float) = 0
internal inline val SceneNode.hasPills get() = false
internal inline fun SceneState.atomAround(node: SceneNode, offset: Int): IntRange? = null
internal inline fun Spanned.showPills(fills: Boolean, labels: Boolean) {}
internal inline fun Spanned.hidePills(hidden: Boolean) {}
internal inline fun ExactCanvasView.drawSelectedPills(canvas: Canvas, node: SceneNode) = false
internal inline fun ExactCanvasView.readyPills(layout: StaticLayout) {}
internal inline fun ExactCanvasView.pressAtom(id: Int, atom: Atom, metaState: Int) {}
internal inline fun CanvasHitResult.pressAtom(node: SceneNode, sx: Float, sy: Float, x: Float, y: Float, height: Float) = false
internal inline fun SceneState.describeAtoms(info: AccessibilityNodeInfo, node: SceneNode) {}
internal inline fun SceneState.spokenPills(node: SceneNode): CharSequence? = null
internal inline fun SceneState.atomNamed(node: SceneNode, action: Int): Pair<SceneNode, Atom>? = null
internal inline fun Spanned.pillEditRange(start: Int, end: Int): Pair<Int, Int>? = null
internal inline fun PillEditText.pressNamedPill(action: Int) = false
internal inline val SceneNode.atomTables: Pair<String, String>? get() = null
internal inline fun ExactFieldHost.syncPills(binding: ExactFieldHost.FieldBinding) {}
internal inline fun ExactFieldHost.redrawPills(urls: List<String>) {}
