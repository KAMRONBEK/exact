package exact.android

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.text.SpannableString
import android.text.Spanned
import android.text.format.DateUtils
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TextAppearanceSpan
import android.text.style.UnderlineSpan
import android.util.Log
import android.util.SizeF
import android.util.TypedValue.COMPLEX_UNIT_DIP
import android.view.Gravity
import android.widget.RemoteViews
import java.io.IOException
import java.text.NumberFormat
import java.util.TimeZone
import kotlin.math.ceil
import kotlin.math.sqrt

/** The room between a widget's edge and what it draws, which `res/layout/exact_widget.xml` leaves. */
private const val INSET = 16f
/** A narrower widget is one target, as a small widget of an iPhone is. */
internal const val NARROW = 200f
/** The most sizes that one [RemoteViews] takes. */
private const val SIZES = 16

/**
 * Shows one entry of `widgets` in app.json (LLP 1126.000 D16). The build writes a class for each,
 * whose name comes from the kind: Android knows a placed widget by the class of its provider.
 * No code of the app runs here.
 */
abstract class ExactWidget(private val kind: String, private val slug: String) : AppWidgetProvider() {
    override fun onReceive(context: Context, intent: Intent) {
        if (WIDGET_CHOICES) followWidgets(context, kind, intent)
        val manager = AppWidgetManager.getInstance(context)
        val provider = ComponentName(context, javaClass)
        val ids = manager.getAppWidgetIds(provider)
        if (ids.isEmpty()) return again(context, provider, Double.POSITIVE_INFINITY)
        val pending = goAsync()
        Thread({
            try {
                WidgetViews(context, kind, slug, provider).show(manager, ids)
            } finally {
                pending.finish()
            }
        }, "ExactWidget").start()
    }
}

/** Shows the widgets again at `next`, or no more by an alarm if that is never. */
private fun again(context: Context, provider: ComponentName, next: Double) {
    val show = PendingIntent.getBroadcast(
        context, 0, Intent().setComponent(provider), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    val alarms = context.getSystemService(AlarmManager::class.java)
    if (next.isFinite()) alarms.set(AlarmManager.RTC, ceil(next).toLong(), show) else alarms.cancel(show)
}

internal object WidgetNative {
    init {
        System.loadLibrary("exact_widget")
    }

    @JvmStatic external fun frame(
        plan: ByteArray, props: String?, choices: String?, width: Float, height: Float, font: Float,
        unixMs: Double, offset: Double, paper: WidgetText,
    ): Array<String>

    /** The text to save for `entries`. Throws when they do not fit the widget. */
    @JvmStatic external fun save(plan: ByteArray, entries: String): String
}

/** One box of the settled frame, as `android/widget/src/lib.rs` writes it. */
internal class WidgetItem(private val fields: List<String>) {
    private fun number(at: Int) = fields[at].toFloat()
    private fun numbers(at: Int) = fields[at].split(' ').map(String::toFloat)
    private fun colours(at: Int) = if (fields[at].isEmpty()) emptyList() else fields[at].split(' ').map(String::toInt)
    val x get() = number(0)
    val y get() = number(1)
    val width get() = number(2)
    val height get() = number(3)
    val light get() = fields[4].toInt()
    val dark get() = fields[5].toInt()
    val hidden get() = fields[6] == "1"
    val heading get() = fields[7] == "1"
    val name get() = fields[8]
    val link get() = fields[9]
    val picture get() = fields[10]
    val fit get() = fields[11].toInt()
    /** The width and the height of each corner, clockwise from the top left. */
    val radii = numbers(12)
    val kind get() = fields[13]
    val text get() = fields[14]
    val instant get() = fields[15].toDouble()
    val size get() = number(16)
    val weight get() = fields[17].toInt()
    val family get() = fields[18].toInt()
    val flags get() = fields[19].toInt()
    val ink get() = colours(20)
    val align get() = fields[21].toInt()
    val lineHeight get() = number(22)
    val spacing get() = number(23)
    val lines get() = fields[24].toInt()
    /** The top, right, bottom and left side. Their inks are for the light appearance and then for the dark one. */
    val borders = numbers(25)
    val borderInks = colours(26)
    /** One pattern a byte, as `paint/BorderPattern.kt` reads them. */
    val patterns get() = fields[27].toInt()
    val lightGradient get() = fields[28]
    val darkGradient get() = fields[29]
    /** The light and the dark colour of a symbol, a progress or a tinted picture, or nothing. */
    val tint = colours(30)
    val opacity get() = number(31)
    /** The items in this box, which follow it, and the box itself. */
    val count get() = fields[32].toInt()
    /** Of 1,000,000, or empty. */
    val progress get() = fields[33]

    val symbol get() = picture.startsWith("exact-vec:")
    private val round get() = radii.any { it > 0 }
    private val bordered get() = (0..3).any { borders[it] > 0 && borderInks[it] ushr 24 or (borderInks[it + 4] ushr 24) != 0 }
    val filled get() = light ushr 24 or (dark ushr 24) != 0

    /** Whether the box is more than one colour with four equal corners, which a view shows by itself. */
    val painted get() = lightGradient.isNotEmpty() || bordered || picture.isNotEmpty() || progress.isNotEmpty() ||
        filled && round && radii.any { it != radii[0] }

    /** Whether the dark appearance has a painting of its own. */
    val changes get() = light != dark || lightGradient != darkGradient ||
        tint.isNotEmpty() && tint[0] != tint[1] || borderInks.take(4) != borderInks.takeLast(4)

    private fun with(vararg changed: Pair<Int, String>) =
        WidgetItem(fields.toMutableList().also { for ((at, value) in changed) it[at] = value })

    /** The background of the outer box, which fills the widget to its edge, and that box without it. */
    fun ground(width: Float, height: Float) = with(
        2 to "$width", 3 to "$height", 10 to "", 12 to List(8) { "0" }.joinToString(" "),
        25 to "0 0 0 0", 30 to "", 33 to "",
    )
    fun withoutGround() = with(4 to "0", 5 to "0", 28 to "", 29 to "", 31 to "1")

    companion object {
        const val FIELDS = 34
    }
}

internal class WidgetEntry(val date: Double, val props: String)

/** The entries that the app saved, in the order of their dates. */
internal fun widgetEntries(text: String): List<WidgetEntry> = text.lines().mapNotNull { line ->
    val date = line.substringBefore(' ').toDoubleOrNull() ?: return@mapNotNull null
    WidgetEntry(date, line.substringAfter(' '))
}

/** A frame that is laid out for [size], with what a painter has to add. `items` is null without a value to show. */
private class WidgetFrame(val size: SizeF, items: List<WidgetItem>?, private val density: Float) {
    val outer = items?.first()
    val items = items?.let { listOf(it.first().withoutGround()) + it.subList(1, it.size) }
    val ground = outer?.takeIf { it.lightGradient.isNotEmpty() }
        ?.let { painting(it.ground(size.width, size.height)) }
    val paintings = this.items.orEmpty().filter { it.painted && it.width > 0 && it.height > 0 }.associateWith(::painting)

    private fun painting(item: WidgetItem) =
        Painting(item, across(item.x, item.width, density), across(item.y, item.height, density))
}

/** The whole pixels of a box between the pixels nearest to its edges, as the app's canvas draws it. */
private fun across(start: Float, length: Float, density: Float) =
    maxOf(1, Math.round((start + length) * density) - Math.round(start * density))

internal class WidgetViews(
    private val context: Context, private val kind: String, private val slug: String,
    private val provider: ComponentName,
    private val lay: (ByteArray, String?, String?, SizeF, Double, WidgetText) -> Array<String> = { plan, props, choices, size, now, paper ->
        val offset = TimeZone.getDefault().getOffset(now.toLong()) / 60_000.0
        WidgetNative.frame(plan, props, choices, size.width, size.height, paper.body, now, offset, paper)
    },
) {
    private val metrics = context.resources.displayMetrics
    private val paper = WidgetText(metrics)
    private val now = System.currentTimeMillis().toDouble()
    /** When what the widget shows changes next without the app. */
    private var next = Double.POSITIVE_INFINITY

    private fun id(name: String, type: String) =
        context.resources.getIdentifier("exact_widget$name", type, context.packageName)

    private val ground = id("_ground", "id")
    private val content = id("_content", "id")
    private val view = id("_view", "id")

    private fun views(layout: String) = RemoteViews(context.packageName, id(layout, "layout"))

    // Android 16 reads a saved setFloat zero as an Int and drops the preview.
    // The dimension resource ID 0 resolves to exactly 0f at any density.
    private fun RemoteViews.widgetFloat(id: Int, method: String, value: Float) {
        if (value == 0f) setFloatDimen(id, method, 0) else setFloat(id, method, value)
    }

    fun show(manager: AppWidgetManager, ids: IntArray) {
        val saved = read { widgetFile(context, "$kind.values").run { if (exists()) readText() else "" } }
        val entries = widgetEntries(saved.orEmpty())
        if (saved.orEmpty().lines().count(String::isNotEmpty) != entries.size)
            warn(IOException("$kind.values holds text that Exact did not write"))
        val plan = plan()
        val due = entries.lastOrNull { it.date <= now }
        next = entries.firstOrNull { it.date > now }?.date ?: next
        for (id in ids) {
            val sizes = sizes(manager.getAppWidgetOptions(id))
            val chosen = if (WIDGET_CHOICES) widgetConfigurations[provider.className]?.selection(context, id) else null
            // The app has nothing for a row that is gone, so the widget shows `preview` without that choice.
            val gone = chosen?.gone == true
            val ready = plan.takeIf { gone || due != null }
            val props = if (gone) null else due?.props
            manager.updateAppWidget(id, views(sizes) { items(ready, props, chosen?.text, it) })
        }
        again(context, provider, next)
    }

    /** The widget with the values of `preview`, or null when it cannot be drawn. */
    fun preview(sizes: List<SizeF>): RemoteViews? {
        val plan = plan() ?: return null
        val items = sizes.associateWith { items(plan, null, null, it) ?: return null }
        return views(sizes, items::get)
    }

    private fun plan() = read { context.assets.open("widgets/$slug.plan").use { it.readBytes() } }

    private fun views(sizes: List<SizeF>, items: (SizeF) -> List<WidgetItem>?): RemoteViews {
        val frames = sizes.map { WidgetFrame(it, items(it), metrics.density) }
        WidgetPainter(context).paint(frames.flatMap { it.paintings.values + listOfNotNull(it.ground) })
        return RemoteViews(frames.associate { it.size to draw(it) })
    }

    private fun <T> read(file: () -> T): T? = try {
        file()
    } catch (error: IOException) {
        warn(error)
        null
    }

    /** Every size of every placed widget can have the same fault. */
    private fun warn(error: Exception) { if (said.add(error.message)) Log.w("Exact", "widget $kind: ${error.message}") }
    private val said = HashSet<String?>()

    @Suppress("DEPRECATION") // The typed getter needs API 33.
    private fun sizes(options: Bundle): List<SizeF> {
        val sizes = options.getParcelableArrayList<SizeF>(AppWidgetManager.OPTION_APPWIDGET_SIZES)
        if (!sizes.isNullOrEmpty()) return sizes.distinct().take(SIZES)
        // A launcher can leave them out. These two are the box in portrait.
        val width = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0)
        val height = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0)
        return listOf(SizeF(if (width > 0) width.toFloat() else 110f, if (height > 0) height.toFloat() else 110f))
    }

    /** Nothing without a `plan`. Without `props` the plan shows the values of `preview`. */
    private fun items(plan: ByteArray?, props: String?, choices: String?, size: SizeF): List<WidgetItem>? {
        if (plan == null) return null
        val room = SizeF(maxOf(1f, size.width - 2 * INSET), maxOf(1f, size.height - 2 * INSET))
        return try {
            lay(plan, props, choices, room, now, paper).asList().chunked(WidgetItem.FIELDS).map(::WidgetItem).ifEmpty { null }
        } catch (error: RuntimeException) {
            warn(error)
            null
        }
    }

    /** Without items a placed widget shows the app's name. */
    private fun draw(frame: WidgetFrame): RemoteViews {
        val (size, items, outer) = Triple(frame.size, frame.items, frame.outer)
        val views = views("")
        // The launcher applies an update to the views that it has, where `addView` appends.
        views.removeAllViews(content)
        views.setImageViewResource(ground, 0)
        frame.ground?.let { show(views, ground, it) }
        // The outer view owns both the edge-to-edge background and the inset content.
        views.widgetFloat(android.R.id.background, "setAlpha", outer?.opacity ?: 1f)
        if (outer == null || !outer.filled || frame.ground != null) {
            views.setColorAttr(android.R.id.background, "setBackgroundColor", android.R.attr.colorBackground)
        } else {
            views.setColorInt(android.R.id.background, "setBackgroundColor", outer.light, outer.dark)
        }
        val links = items.orEmpty().filter { it.link.isNotEmpty() }
        val small = size.width < NARROW
        views.setOnClickPendingIntent(android.R.id.background, open(if (small) links.firstOrNull()?.link else null))
        if (items == null) {
            val name = views("_name")
            name.setTextViewText(view, context.applicationInfo.loadLabel(context.packageManager))
            views.addView(content, name)
            return views
        }
        items(views, content, items, frame)
        if (!small) for (item in links) target(views, item)
        return views
    }

    /**
     * Adds [items] to the view [into] of [views]. A box with an opacity gets a view around it and all that it
     * holds, so that they fade once and together, also a time that ticks.
     */
    private fun items(views: RemoteViews, into: Int, items: List<WidgetItem>, frame: WidgetFrame, inFade: Boolean = false) {
        var at = 0
        while (at < items.size) {
            val item = items[at]
            if (item.opacity < 1 && !(inFade && at == 0)) {
                val group = views("_box")
                // A view with an alpha cuts at its edges, and what the box holds can reach past the box.
                group.setViewLayoutWidth(view, frame.size.width - 2 * INSET, COMPLEX_UNIT_DIP)
                group.setViewLayoutHeight(view, frame.size.height - 2 * INSET, COMPLEX_UNIT_DIP)
                group.widgetFloat(view, "setAlpha", item.opacity)
                items(group, view, items.subList(at, at + item.count), frame, inFade = true)
                views.addView(into, group)
                at += item.count
                continue
            }
            val painting = frame.paintings[item]
            if (painting != null) {
                add(views, into, painting(painting), item)
            } else if (item.filled) {
                val box = views("_box")
                box.setColorInt(view, "setBackgroundColor", item.light, item.dark)
                if (item.radii[0] > 0) {
                    box.setViewOutlinePreferredRadius(view, item.radii[0], COMPLEX_UNIT_DIP)
                    box.setBoolean(view, "setClipToOutline", true)
                }
                add(views, into, box, item)
            }
            if (item.text.isNotEmpty()) text(views, into, item)
            at++
        }
    }

    private fun add(
        views: RemoteViews, into: Int, child: RemoteViews, item: WidgetItem,
        x: Float = item.x, y: Float = item.y, width: Float = item.width, height: Float? = item.height,
        hidden: Boolean = item.hidden,
    ) {
        // The edges of a box lie on whole pixels. Those of a text follow its measure.
        fun start(length: Float) = if (height == null) length else dip(Math.round(length * metrics.density))
        fun length(start: Float, length: Float) = if (height == null) length else dip(across(start, length, metrics.density))
        child.setViewLayoutMargin(view, RemoteViews.MARGIN_LEFT, start(x), COMPLEX_UNIT_DIP)
        child.setViewLayoutMargin(view, RemoteViews.MARGIN_TOP, start(y), COMPLEX_UNIT_DIP)
        child.setViewLayoutWidth(view, length(x, width), COMPLEX_UNIT_DIP)
        if (height != null) child.setViewLayoutHeight(view, length(y, height), COMPLEX_UNIT_DIP)
        if (!hidden) return views.addView(into, child)
        val silent = views("_hidden")
        silent.addView(view, child)
        views.addView(into, silent)
    }

    /** The launcher cuts a margin to whole pixels, so the length is a quarter of a pixel longer. */
    private fun dip(pixels: Int) = (pixels + 0.25f * Integer.signum(pixels)) / metrics.density

    private fun show(views: RemoteViews, id: Int, painting: Painting) {
        if (painting.dark === painting.light) return views.setImageViewBitmap(id, painting.light)
        views.setIcon(id, "setImageIcon", Icon.createWithBitmap(painting.light), Icon.createWithBitmap(painting.dark))
    }

    private fun painting(painting: Painting): RemoteViews {
        val item = painting.item
        val views = views("_picture")
        show(views, view, painting)
        if (item.picture.isNotEmpty() || item.progress.isNotEmpty()) views.setContentDescription(view, item.name)
        if (item.progress.isNotEmpty()) {
            val share = NumberFormat.getPercentInstance().format(item.progress.toDouble() / AX_VALUE_MAX)
            views.setCharSequence(view, "setStateDescription", share)
        }
        return views
    }

    /** Each strip must fit between the two curves at both its top and its bottom. */
    private fun target(views: RemoteViews, item: WidgetItem) {
        if (item.width <= 0 || item.height <= 0) return
        val density = metrics.density
        val w = across(item.x, item.width, density)
        val h = across(item.y, item.height, density)
        val radii = FloatArray(8) { item.radii[it] * density }
        insetRadii(radii, w.toFloat(), h.toFloat(), 0f, 0f, 0f, 0f)
        // The horizontal inset at a given depth into a quarter ellipse, in pixels.
        fun cut(rx: Float, ry: Float, depth: Float): Int {
            if (depth >= ry) return 0
            val y = 1 - depth / ry
            return Math.round(rx * (1 - sqrt(1 - y * y)))
        }
        // Split at the diagonal and where the curve first includes the outermost pixel.
        val edges = sortedSetOf(0, h)
        for (corner in radii.indices step 2) {
            val rx = radii[corner]
            val ry = radii[corner + 1]
            if (rx == 0f || ry == 0f) continue
            fun edge(depth: Int) = edges.add(if (corner < 4) depth else h - depth)
            edge(Math.round(ry * (1 - sqrt(0.5f))))
            edge(cut(ry, rx, 0.5f))
        }
        fun inset(corner: Int, depth: Int) = cut(radii[corner], radii[corner + 1], depth + 0.5f)
        for ((top, bottom) in edges.zipWithNext()) {
            val left = maxOf(inset(0, top), inset(6, h - bottom))
            val right = maxOf(inset(2, top), inset(4, h - bottom))
            if (left + right >= w) continue
            val named = h / 2 in top until bottom
            val target = views("_box")
            if (named) target.setContentDescription(view, item.name)
            target.setOnClickPendingIntent(view, open(item.link))
            add(
                views, content, target, item, item.x + left / density, item.y + top / density,
                (w - left - right) / density, (bottom - top) / density, item.hidden || !named,
            )
        }
    }

    private fun text(views: RemoteViews, into: Int, item: WidgetItem) {
        val paint = paper.paint(item.size, item.weight, item.family, item.flags, item.spacing)
        val face = widgetFace(item.family, item.weight)
        var (x, width) = item.x to item.width
        val left = item.instant - now
        val ticks = item.kind == "timer" || item.kind == "countdown" && left > 0
        val child = if (ticks) {
            val clock = views("_clock_$face")
            val countdown = item.kind == "countdown"
            clock.setChronometerCountDown(view, countdown)
            clock.setChronometer(view, SystemClock.elapsedRealtime() + left.toLong(), null, true)
            if (countdown) next = minOf(next, item.instant)
            // The system writes one digit more than the text that the layout measured.
            val shown = DateUtils.formatElapsedTime(kotlin.math.abs(left / 1000).toLong())
            val more = maxOf(0f, ceil(paint.measureText(shown)) / metrics.density - width)
            x -= more * item.align / 2
            width += more
            clock
        } else {
            val label = views(if (item.heading) "_heading" else "_text")
            // A countdown that has ended stays at zero.
            val text = SpannableString(if (item.kind == "countdown") "0:00" else item.text)
            val spans = listOfNotNull(
                TextAppearanceSpan(context, id("_$face", "style")),
                StyleSpan(android.graphics.Typeface.ITALIC).takeIf { item.flags and 1 != 0 },
                UnderlineSpan().takeIf { item.flags and 4 != 0 },
                StrikethroughSpan().takeIf { item.flags and 8 != 0 },
            )
            for (span in spans) text.setSpan(span, 0, text.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
            label.setTextViewText(view, text)
            label.setInt(view, "setMaxLines", if (item.lines == 0) Int.MAX_VALUE else item.lines)
            label
        }
        if (item.name.isNotEmpty() && item.name != item.text) child.setContentDescription(view, item.name)
        child.setTextViewTextSize(view, COMPLEX_UNIT_DIP, item.size)
        child.setColorInt(view, "setTextColor", item.ink[0], item.ink[1])
        val side = intArrayOf(Gravity.LEFT, Gravity.CENTER_HORIZONTAL, Gravity.RIGHT)[item.align]
        child.setInt(view, "setGravity", side or Gravity.TOP)
        child.widgetFloat(view, "setLetterSpacing", item.spacing / item.size)
        letterFeatures(item.flags and 2 != 0, item.spacing != 0f)?.let { child.setString(view, "setFontFeatureSettings", it) }
        var y = item.y
        if (item.lineHeight > 0) {
            child.setInt(view, "setLineHeight", Math.round(item.lineHeight * metrics.density))
            // Android adds all the leading below a line, and CSS half of it above.
            y += (item.lineHeight - paint.getFontMetricsInt(null) / metrics.density) / 2
        }
        add(views, into, child, item, x, y, width, null)
    }

    /** A route arrives in the app as a link does. */
    private fun open(route: String?): PendingIntent {
        // The launcher entry can be an alias that a later choice of icon disables.
        val open = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            .setClassName(context, "exact.android.ExactActivity").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (!route.isNullOrEmpty()) open.setAction(Intent.ACTION_VIEW).setData(Uri.parse("https://localhost$route"))
        // Reach the open activity instead of starting a second one above it.
        open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }
}
