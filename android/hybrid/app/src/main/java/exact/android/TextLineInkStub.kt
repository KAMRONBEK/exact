@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import java.nio.ByteBuffer
import java.util.TreeMap

internal const val LINE_INKS = false
internal typealias LineInkNode = LanguageNode
internal typealias LineInks = IntRange

internal inline val SceneNode.lineInks: LineInks? get() = null
internal inline val LineInks?.plain get() = 3
internal inline fun SceneNode.readLineInks(buf: ByteBuffer) {}
internal inline fun LineInks?.underlineAt(font: Float, density: Float) = font
internal inline fun CanvasPrimitives.inked(
    text: CharSequence, scene: SceneState?, node: SceneNode, ink: Int,
): CharSequence = text
internal inline val CharSequence.styled get() = this is Spanned
internal inline fun SpannableStringBuilder.inkLines(inks: LineInks?, start: Int, background: Int, density: Float) {}
internal inline fun SceneState.lineInksOf(
    run: SceneNode, ink: Int, density: Float, font: (SceneNode, Boolean) -> Pair<Float, Float>,
): LineInks? = null
internal inline fun SceneState.runLineInks(
    text: SceneNode, ink: Int, density: Float, font: (SceneNode, Boolean) -> Pair<Float, Float>,
): TreeMap<Int, LineInks?>? = null
internal inline fun Paint.underlineThickness() = underlineThickness
internal inline fun Canvas.drawOuterLines(inks: LineInks?, left: Float, right: Float, baseline: Float, paint: Paint) {}
internal inline fun Layout.drawInked(canvas: Canvas) = draw(canvas)
internal inline fun Canvas.drawInkedLines(
    inks: LineInks?, left: Float, right: Float, baseline: Float, underline: Float, through: Float, thickness: Float, paint: Paint,
    draw: () -> Unit,
) = draw()
internal inline fun SceneState.invalidateUnderlines(box: SceneNode) {}
internal inline fun CanvasPrimitives.linesFor(scene: SceneState?, node: SceneNode, ink: Int): LineInks? = null
internal inline fun LineInks?.forCaption(button: SceneNode): LineInks? = null
internal inline fun Canvas.drawInkedLine(
    inks: LineInks?, x: Float, baseline: Float, width: Float, paint: Paint, density: Float, draw: () -> Unit,
) = draw()
