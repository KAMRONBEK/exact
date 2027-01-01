@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas
import android.view.ViewGroup

// UNIFORM guards each call.
internal const val UNIFORM = false
internal typealias UniformPage = Unit

// The scene asks for its page in every app, and a build leaves this class out.
@Suppress("NOTHING_TO_INLINE")
internal inline fun uniformPage() {}
internal val UniformPage.draws: Boolean get() = false
internal fun bundledFont(face: Int, size: Float): android.graphics.fonts.Font? = null
internal fun lettersOf(
    text: String, start: Int, weight: Int, language: String, rtl: Boolean, advances: FloatArray, ids: IntArray, units: IntArray,
) {}
internal fun UniformPage.prepare(cache: java.io.File) {}
internal fun UniformPage.join(
    session: Long,
    cache: java.io.File,
    density: Float,
    dark: Boolean,
    palette: IntArray?,
) {}
internal fun UniformPage.close() {}
internal fun UniformPage.pictureArrived() {}
internal fun UniformPage.trim() {}
internal typealias PictureDecoder = Unit
internal val GIVEN: android.graphics.Bitmap get() = throw IllegalStateException()
@Suppress("NOTHING_TO_INLINE")
internal inline fun pictureDecoder() {}
internal fun PictureDecoder.decode(
    bytes: ByteArray?, file: java.io.FileDescriptor?, boxW: Int, boxH: Int, fit: Int, most: Int,
): exact.android.images.Decoded? = null
internal fun PictureDecoder.draws(bitmap: android.graphics.Bitmap) {}
internal fun PictureDecoder.takeBack(bitmap: android.graphics.Bitmap) {}
internal fun PictureDecoder.rest() {}
internal fun UniformPage.draw(view: ExactCanvasView, canvas: Canvas, ground: Int) = false
internal fun UniformPage.beneath(view: ExactCanvasView, parent: ViewGroup) {}
internal fun UniformPage.redraws(view: ExactCanvasView) = false
internal fun UniformPage.shows(view: ExactCanvasView?) = false
internal fun UniformPage.keeps(view: ExactCanvasView, page: Int) = false
internal fun UniformPage.body(view: ExactCanvasView, canvas: Canvas, node: SceneNode, width: Float, height: Float) = false
internal fun UniformPage.inside(view: ExactCanvasView, canvas: Canvas, node: SceneNode) = false
