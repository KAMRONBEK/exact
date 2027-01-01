package android.widget

import android.app.PendingIntent
import android.content.Resources
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.util.SizeF

/** Records what the launcher would do. */
class RemoteViews private constructor(val layout: String, val sizes: Map<SizeF, RemoteViews>) {
    constructor(name: String, layout: Int) : this(Resources.name(layout), emptyMap())
    constructor(sizes: Map<SizeF, RemoteViews>) : this("", sizes)

    val children = ArrayList<RemoteViews>()
    val set = HashMap<String, List<Any?>>()
    var opens: PendingIntent? = null

    fun removeAllViews(id: Int) = children.clear()
    fun addView(id: Int, child: RemoteViews) { children.add(child) }
    fun setOnClickPendingIntent(id: Int, intent: PendingIntent) { opens = intent }
    fun setColorInt(id: Int, method: String, light: Int, dark: Int) { set[method] = listOf(light, dark) }
    fun setColorAttr(id: Int, method: String, attr: Int) { set[method] = listOf("attr") }
    fun setInt(id: Int, method: String, value: Int) { set[method] = listOf(value) }
    fun setFloat(id: Int, method: String, value: Float) { set[method] = listOf(value) }
    fun setFloatDimen(id: Int, method: String, resource: Int) { set[method] = listOf("dimen", resource) }
    fun setString(id: Int, method: String, value: String) { set[method] = listOf(value) }
    fun setBoolean(id: Int, method: String, value: Boolean) { set[method] = listOf(value) }
    fun setTextViewText(id: Int, text: CharSequence) { set["text"] = listOf(text.toString()) }
    fun setTextViewTextSize(id: Int, unit: Int, size: Float) { set["size"] = listOf(size) }
    fun setContentDescription(id: Int, text: CharSequence) { set["name"] = listOf(text.toString()) }
    fun setImageViewResource(id: Int, resource: Int) {}
    fun setIcon(id: Int, method: String, light: Icon, dark: Icon) { set["picture"] = listOf(light.bitmap, dark.bitmap) }
    fun setCharSequence(id: Int, method: String, value: CharSequence) { set[method] = listOf(value.toString()) }
    fun setImageViewBitmap(id: Int, bitmap: Bitmap) { set["picture"] = listOf(bitmap) }
    fun setChronometer(id: Int, base: Long, format: String?, started: Boolean) { set["base"] = listOf(base, started) }
    fun setChronometerCountDown(id: Int, down: Boolean) { set["down"] = listOf(down) }
    fun setViewLayoutMargin(id: Int, side: Int, value: Float, unit: Int) { set["margin$side"] = listOf(value) }
    fun setViewLayoutWidth(id: Int, value: Float, unit: Int) { set["width"] = listOf(value) }
    fun setViewLayoutHeight(id: Int, value: Float, unit: Int) { set["height"] = listOf(value) }
    fun setViewOutlinePreferredRadius(id: Int, value: Float, unit: Int) { set["radius"] = listOf(value) }

    companion object {
        const val MARGIN_LEFT = 0
        const val MARGIN_TOP = 1
    }
}
