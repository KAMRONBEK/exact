package exact.android

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.os.Bundle
import android.util.DisplayMetrics
import android.util.Log
import android.util.SizeF
import android.widget.RemoteViews
import java.io.File

/** Stands in for the platform's text, which the JVM has not. */
internal class WidgetText(metrics: DisplayMetrics) {
    class Ink {
        fun measureText(text: String) = text.length * 20f
        fun getFontMetricsInt(out: Any?) = 40
    }
    val body = 16f
    fun paint(size: Float, weight: Int, family: Int, flags: Int, spacing: Float) = Ink()
}

internal fun widgetFace(id: Int, weight: Int) = "sans_serif_$weight"
internal class Painting(val item: WidgetItem, val width: Int, val height: Int) {
    val light = Bitmap()
    val dark = if (item.changes) Bitmap() else light
}

/** Keeps what it has to paint, which `tests/material/WidgetPaintTest.kt` compares with the app. */
internal class WidgetPainter(context: Context) {
    fun paint(paintings: List<Painting>) { painted = paintings }

    companion object {
        var painted = listOf<Painting>()
    }
}

internal const val AX_VALUE_MAX = 1_000_000

private const val WHITE = -1
private const val BLACK = -16777216

private fun box(link: String = "", light: Int = 0, dark: Int = 0, radius: String = "0", hidden: Int = 0) =
    listOf("0", "0", "100", "50", "$light", "$dark", "$hidden", "0", "A train", link, "", "0", List(8) { radius }.joinToString(" ")) +
        List(12) { "" } + listOf("0 0 0 0", "0 0 0 0 0 0 0 0", "0", "", "", "", "1", "1", "")

private fun text(text: String, kind: String = "text", instant: Double = 0.0) = box().take(13) +
    listOf(kind, text, "$instant", "20", "600", "0", "2", "$BLACK $WHITE", "2", "30", "0", "2") + box().drop(25)

/** This item with other fields, by their places in `WidgetItem`. */
private fun List<String>.with(vararg changed: Pair<Int, Any>) =
    toMutableList().also { for ((at, value) in changed) it[at] = "$value" }

private class Home(vararg sizes: SizeF) {
    val files: File = kotlin.io.path.createTempDirectory("exact-widgets").toFile()
    val context = Context(files)
    val laid = ArrayList<Pair<String?, SizeF>>()
    var chosen: String? = null
    var items = listOf<List<String>>()
    var lays = true
    private val manager = AppWidgetManager(Bundle(ArrayList(sizes.toList())))

    fun show(id: Int = 1): Map<SizeF, RemoteViews> {
        views("a", "61", ComponentName(context, "exact.android.ExactWidget_61")).show(manager, intArrayOf(id))
        return manager.shown.sizes
    }

    fun views(kind: String, slug: String, provider: ComponentName): WidgetViews {
        laid.clear()
        return WidgetViews(context, kind, slug, provider, { _, props, choices, size, _, _ ->
            laid.add(props to size)
            chosen = choices
            check(lays) { "the saved props have another shape" }
            items.flatten().toTypedArray()
        })
    }

    fun write(values: String?) = saveWidgetValues(context, 1) { _, names -> values.takeIf { names == "next\u0000trains" } }

    fun offer(countries: String, cities: String) =
        saveWidgetValues(context, 1) { _, names -> mapOf("countries" to countries, "cities" to cities)[names] }

    fun choose(id: Int, vararg choices: Pair<String, String>) = check(saveChoices(context, "a", id, mapOf(*choices)))
}

private val SMALL = SizeF(150f, 150f)
private val WIDE = SizeF(320f, 150f)

private fun values() {
    val home = Home(SMALL, WIDE)
    home.items = listOf(box(light = WHITE, dark = BLACK), text("Oslo"))
    val before = home.show().getValue(SMALL)
    check(home.laid.isEmpty() && before.children.single().set["text"] == listOf("Trains"))

    home.write(null)
    check(home.context.sent.isEmpty())
    val later = System.currentTimeMillis() + 3_600_000L
    home.write("0 [\"first\"]\n$later [\"later\"]\n")
    check(home.context.sent == listOf("exact.android.ExactWidget_61"))
    val shown = home.show()
    check(home.laid == listOf("[\"first\"]" to SizeF(118f, 118f), "[\"first\"]" to SizeF(288f, 118f)))
    check(home.context.alarms.at == later)
    val view = shown.getValue(WIDE)
    check(view.set["setBackgroundColor"] == listOf(WHITE, BLACK))
    val label = view.children.single()
    check(label.layout == "exact_widget_text" && label.set["text"] == listOf("Oslo"))
    check(label.set["setTextColor"] == listOf(BLACK, WHITE) && label.set["setLineHeight"] == listOf(60))
    // Half of the leading is above the text, which Android adds below it.
    check(label.set["margin1"] == listOf(5f))

    home.write("0 [\"first\"]\n$later [\"later\"]\n")
    check(home.context.sent.size == 1)
    home.write("0 [\"second\"]\n")
    check(home.context.sent.size == 2)
    home.show()
    check(home.laid.all { it.first == "[\"second\"]" } && home.context.alarms.at == null)
    // The app's last answer stays when the next is too long.
    home.write("long")
    home.show()
    check(home.laid.size == 2 && home.laid.all { it.first == "[\"second\"]" })
    // An empty list clears the widget.
    home.write("")
    home.show()
    check(home.laid.isEmpty())
}

private fun taps() {
    val home = Home(SMALL, WIDE)
    home.items = listOf(box(), box("/trains/7"), text("Seven"), box("/trains/8"))
    home.write("0 []\n")
    val shown = home.show()
    val small = shown.getValue(SMALL)
    check(small.opens!!.intent.route == "https://localhost/trains/7")
    check(small.opens!!.intent.activity == "exact.android.ExactActivity") { "a tap needs a launcher entry" }
    check(small.children.none { it.opens != null })
    val wide = shown.getValue(WIDE)
    check(wide.opens!!.intent.route == null)
    val targets = wide.children.filter { it.opens != null }
    check(targets.map { it.opens!!.intent.route } == listOf("https://localhost/trains/7", "https://localhost/trains/8"))
    check(targets[0].set["name"] == listOf("A train"))
}

private fun times() {
    val home = Home(WIDE)
    val end = System.currentTimeMillis() + 90_000.0
    home.items = listOf(box(), text("1:30", "countdown", end), text("0:00", "countdown", 1.0), box(light = WHITE, radius = "8", hidden = 1))
    home.write("0 []\n")
    val (clock, ended, hidden) = home.show().getValue(WIDE).children
    check(clock.layout == "exact_widget_clock_sans_serif_600" && clock.set["down"] == listOf(true))
    check(clock.set["base"]!![0] as Long in 93_000L..95_000L)
    check(home.context.alarms.at in end.toLong()..end.toLong() + 1)
    check(ended.set["text"] == listOf("0:00"))
    check(hidden.layout == "exact_widget_hidden" && hidden.children.single().set["radius"] == listOf(8f))
}

/** A file that cannot be read leaves the app's name, and no exception ends the app's process. */
private fun unreadable() {
    val home = Home(SMALL)
    home.items = listOf(box(), text("Oslo"))
    fun name() = home.show().getValue(SMALL).children.single().set["text"]
    home.write("0 []\n")
    check(name() == listOf("Oslo"))
    home.context.assets.broken = true
    check(name() == listOf("Trains") && home.laid.isEmpty())
    home.context.assets.broken = false
    check(name() == listOf("Oslo"))
    val saved = widgetFile(home.context, "a.values")
    check(saved.delete() && saved.mkdir())
    check(name() == listOf("Trains") && home.laid.isEmpty())
}

/** A job of a module gives a widget its values without a session. The app opens with values of its own. */
private fun fromModules() {
    val home = Home(SMALL)
    home.items = listOf(box(), text("Oslo"))
    fun save(kind: String, entries: String) = saveWidgetValues(home.context, kind, entries) { plan, json ->
        check(plan.size == 1)
        require(json != "wrong") { "field `props` is missing" }
        "0 [$json]\n"
    }
    check(save("a", "7") && home.context.sent == listOf("exact.android.ExactWidget_61"))
    home.show()
    check(home.laid.single().first == "[7]")
    check(runCatching { save("a", "wrong") }.isFailure && runCatching { save("b", "8") }.isFailure)
    home.show()
    check(home.laid.single().first == "[7]" && home.context.sent.size == 1)
    home.write("0 [\"app\"]\n")
    home.show()
    check(home.laid.single().first == "[\"app\"]")
}

/** What another program wrote is named once, without its text. */
private fun foreign() {
    val home = Home(SMALL, WIDE)
    home.items = listOf(box(), text("Oslo"))
    fun logged(text: String): List<String> {
        widgetFile(home.context, "a.values").also { it.parentFile!!.mkdirs() }.writeText(text)
        val before = Log.lines.size
        home.show()
        return Log.lines.drop(before)
    }
    check(logged("").isEmpty() && logged("0 [1]\n").isEmpty())
    check(logged("[{\"secret\": 1}]") == listOf("widget a: a.values holds text that Exact did not write"))
    home.lays = false
    check(logged("0 [\"secret\"]\n") == listOf("widget a: the saved props have another shape"))
}

private class Provider : ExactWidget("a", "61")

private fun removed() {
    val home = Home(SMALL)
    home.write("0 []\n${System.currentTimeMillis() + 3_600_000L} []\n")
    home.show()
    check(home.context.alarms.at != null)
    // `getInstance` gives a launcher without this widget.
    Provider().onReceive(home.context, Intent())
    check(home.context.alarms.at == null)
}

private const val NORWAY = """{"id":"no","title":"Norway"}"""
private const val OSLO = """{"id":"oslo","title":"Oslo","within":"no"}"""
private const val PARIS = """{"id":"paris","title":"Paris","within":"fr"}"""

/** The names and values that the component reads. */
private fun read(vararg parts: String) = parts.joinToString("\u0000")

private fun choices() {
    val home = Home(SMALL)
    home.items = listOf(box(), text("Oslo"))
    home.write("0 [\"first\"]\n")
    home.offer("[$NORWAY]", "[$OSLO,$PARIS]")
    check(home.context.sent.size == 2)
    home.show()
    check(home.chosen == "" && home.laid.single().first == "[\"first\"]")
    home.choose(1, "land" to "no", "city" to "oslo", "unit" to "f")
    home.choose(2, "city" to "paris", "unit" to "kelvin")
    repeat(2) {
        home.show(1)
        check(home.chosen == read("land", "no", "city", "oslo", "unit", "f"))
        home.show(2)
        // This version of the app has no such unit.
        check(home.chosen == read("city", "paris"))
        home.write("0 [\"second\"]\n")
    }

    // Without its row the widget shows `preview`, and the next sign-in brings the choice back.
    home.offer("[$NORWAY]", "[$PARIS]")
    home.show(1)
    check(home.chosen == read("land", "no", "unit", "f") && home.laid.single().first == null)
    home.show(2)
    check(home.laid.single().first == "[\"second\"]")
    // A city that moved to another country is not in the chosen one.
    home.offer("[$NORWAY]", "[$PARIS,${OSLO.replace("no", "fr")}]")
    home.show(1)
    check(home.chosen == read("land", "no", "unit", "f") && home.laid.single().first != null)
    home.offer("[$NORWAY]", "[$OSLO,$PARIS]")
    home.show(1)
    check(home.chosen == read("land", "no", "city", "oslo", "unit", "f"))
}

/** The choices are gone with their widget, and follow one that a restored device numbers again. */
private fun follows() {
    val home = Home(SMALL)
    home.choose(1, "unit" to "c")
    home.choose(2, "unit" to "f")
    val folder = widgetFile(home.context, "a.choices")
    Provider().onReceive(home.context, Intent(AppWidgetManager.ACTION_APPWIDGET_RESTORED)
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_OLD_IDS, 1, 2).putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, 2, 3))
    fun unit(id: Int) = savedChoices(home.context, "a", id)["unit"]
    check(listOf(unit(1), unit(2), unit(3)) == listOf(null, "c", "f"))
    Provider().onReceive(home.context, Intent(AppWidgetManager.ACTION_APPWIDGET_DELETED).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 2))
    check(folder.list()!!.toList() == listOf("3") && unit(3) == "f")
}

/** A widget that the app offered has the choices of the offer, and no others. */
private fun offered() {
    val home = Home(SMALL)
    val added = Intent("exact.android.WIDGET_ADDED").putExtra("choices", read("land", "no", "city", "oslo"))
    Provider().onReceive(home.context, added)
    check(widgetFile(home.context, "a.choices").list().isNullOrEmpty())
    Provider().onReceive(home.context, added.putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 5))
    check(savedChoices(home.context, "a", 5) == mapOf("land" to "no", "city" to "oslo"))
    check(savedChoices(home.context, "a", 1).isEmpty())
    // The app can be in front, and read the new widget, before the launcher's answer arrives.
    home.context.home = AppWidgetManager(Bundle(null), intArrayOf(6))
    val cities = ArrayList<String>()
    fun read() {
        readPlacedWidgets(home.context, 1, 7) { _, _, _, _, _, values -> cities.add(values.split('\u0000')[2]) }
    }
    val front = WidgetFront(home.context, ::read)
    front.listenForOffers()
    read()
    Provider().onReceive(home.context, added.putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 6))
    check(cities == listOf("", "oslo"))
    front.retireWidgets()
    Provider().onReceive(home.context, added)
    check(cities.size == 2)
}

/** The launcher's list shows the widget with the values of `preview`, drawn again only when they can look different. */
private fun previews() {
    val home = Home(SMALL)
    home.items = listOf(box(), text("Oslo"))
    home.write("0 [\"first\"]\n")
    val launcher = AppWidgetManager(Bundle(null))
    home.context.home = launcher
    launcher.providers = listOf("exact.android.ExactWidget_61", "exact.android.Other").map { name ->
        AppWidgetProviderInfo().also { it.provider = ComponentName(home.context, name) }
    }
    fun drawn(meanwhile: () -> Unit = {}): Int {
        val before = launcher.previews.size
        drawPreviews(home.context) { kind, slug, provider, sizes ->
            meanwhile()
            home.views(kind, slug, provider).preview(sizes)
        }
        return launcher.previews.size - before
    }
    // Android refuses an app that asks too often, and the next time is not too late.
    launcher.takes = false
    check(drawn() == 0)
    launcher.takes = true
    check(drawn() == 1)
    val (provider, views) = launcher.previews.single()
    check(provider.className == "exact.android.ExactWidget_61" && views.sizes.size in 2..16)
    for (size in views.sizes.values) {
        val label = size.children.single()
        check(label.set["text"] == listOf("Oslo"))
        check(label.set["setLetterSpacing"] == listOf("dimen", 0))
    }
    check(home.laid.all { it.first == null } && home.chosen == null)
    check(drawn() == 0)
    home.context.packageManager.installed++
    // The preview of the version before stays only until Android takes the new one.
    launcher.takes = false
    check(drawn() == 0)
    launcher.takes = true
    check(drawn() == 1 && drawn() == 0)
    // The device started, and the launcher has the title again.
    launcher.providers.first().generatedPreviewCategories = 0
    check(drawn() == 1)
    home.context.resources.configuration.fontScale = 1.3f
    check(drawn() == 1 && drawn() == 0)
    // The app can come to the front again before the drawing is ready.
    home.context.packageManager.installed++
    val again = Thread { drawn() }
    check(drawn { again.start(); while (again.isAlive && again.state != Thread.State.BLOCKED) Thread.onSpinWait() } == 1)
    again.join()
    check(drawn() == 0)
    // What cannot be read is drawn again, and ends no process.
    val look = widgetFile(home.context, "a.preview")
    check(look.delete() && look.mkdir())
    check(drawn() == 1 && look.delete())
    // A widget that cannot be drawn keeps its title.
    home.items = emptyList()
    home.context.packageManager.installed++
    check(drawn() == 0)
}

/** Android refuses a widget with an exception. The others get their preview, and the app goes on. */
private fun refusedPreviews() {
    val home = Home(SMALL)
    home.items = listOf(box(), text("Oslo"))
    val launcher = AppWidgetManager(Bundle(null))
    home.context.home = launcher
    launcher.providers = List(2) { AppWidgetProviderInfo().also { it.provider = ComponentName(home.context, "exact.android.ExactWidget_61") } }
    launcher.refuses = 1
    check(drawPreviews(home.context) { kind, slug, provider, sizes -> home.views(kind, slug, provider).preview(sizes) })
    check(launcher.previews.single().first === launcher.providers[1].provider)
    check(launcher.providers[0].generatedPreviewCategories == 0)
}

/** One activity asks for a look once, and again only for another look or after the limit of Android. */
private fun returns() {
    val home = Home(SMALL)
    val launcher = AppWidgetManager(Bundle(null))
    home.context.home = launcher
    launcher.providers = listOf(AppWidgetProviderInfo().also { it.provider = ComponentName(home.context, "exact.android.ExactWidget_61") })
    home.items = listOf(box(), text("Oslo"))
    var reads = 0
    var threads = 0
    val front = WidgetFront(home.context, { reads++ }) { app, again ->
        threads++
        if (!drawPreviews(app) { kind, slug, provider, sizes -> home.views(kind, slug, provider).preview(sizes) }) again()
    }
    /** How often one return to the app starts to draw. */
    fun back(): Int {
        val before = threads
        front.refreshWidgets()
        return threads - before
    }
    check(back() == 0)
    android.os.Build.VERSION.SDK_INT = 35
    launcher.takes = false
    check(back() == 1 && back() == 1)
    launcher.takes = true
    check(back() == 1 && launcher.previews.size == 1)
    check(back() == 0 && back() == 0)
    home.context.resources.configuration.fontScale = 1.3f
    check(back() == 1 && back() == 0 && launcher.previews.size == 2)
    check(reads == 8)
    android.os.Build.VERSION.SDK_INT = 31
}

private fun placed() {
    val home = Home(SMALL)
    val answers = ArrayList<List<String>>()
    fun read() = readPlacedWidgets(home.context, 1, 7) { _, now, kind, _, names, values ->
        check(now == 7L && kind == "a" && names == read("family", "land", "city", "unit"))
        answers.add(if (values.isEmpty()) emptyList() else values.split('\u0000').chunked(4).map { it.joinToString() })
        true
    }
    home.choose(1, "city" to "oslo")
    home.choose(2, "city" to "paris", "unit" to "f")
    home.context.home = AppWidgetManager(Bundle(null, mapOf("appWidgetMinWidth" to 300, "appWidgetMaxHeight" to 200)), intArrayOf(1, 2, 3, 4))
    check(read())
    // Two widgets without a choice are one placement.
    check(answers.single() == listOf("systemMedium, , oslo, c", "systemMedium, , paris, f", "systemMedium, , , c"))
    home.offer("[]", "[$PARIS]")
    home.context.home = AppWidgetManager(Bundle(null), intArrayOf(1))
    check(read() && answers.last() == listOf("systemSmall, , , c"))
    home.context.home = AppWidgetManager(Bundle(null))
    check(read() && answers.last().isEmpty())
}

/** The parts of a target of [link], as left, top, width and height. */
private fun RemoteViews.parts(link: String) = children.map { if (it.layout == "exact_widget_hidden") it.children.single() to true else it to false }
    .filter { (view, _) -> view.opens?.intent?.route == "https://localhost$link" }
    .map { (view, silent) -> listOf("margin0", "margin1", "width", "height").map { view.set.getValue(it).single() as Float } to silent }

/** A tap in the cut-away corner of a link is no tap on the link, and a screen reader finds one link. */
private fun corners() {
    val home = Home(WIDE)
    home.items = listOf(
        box(), box("/round", radius = "20"), box("/square"),
        box("/left").with(12 to "20 20 0 0 0 0 20 20"),
        box("/diagonal").with(12 to "160 80 0 0 80 40 0 0"),
    )
    home.write("0 []\n")
    val wide = home.show().getValue(WIDE)
    fun target(link: String): (Float, Float) -> Boolean {
        val parts = wide.parts(link)
        check(parts.count { (_, silent) -> !silent } == 1)
        return { x, y -> parts.any { (at, _) -> x >= at[0] && y >= at[1] && x < at[0] + at[2] && y < at[1] + at[3] } }
    }
    val hit = target("/round")
    for (x in 0 until 100) for (y in 0 until 50) {
        val (left, top) = maxOf(20f - x, x + 1 - 80f, 0f) to maxOf(20f - y, y + 1 - 30f, 0f)
        // The pixel of the target can reach half a pixel past the curve.
        if (left > 0 && top > 0 && left * left + top * top > 21.5f * 21.5f) check(!hit(x + 0.5f, y + 0.5f)) { "$x $y" }
    }
    check(hit(50f, 1f) && hit(1f, 25f) && hit(99f, 25f) && hit(50f, 49f) && hit(8f, 8f))
    check(wide.parts("/square").size == 1)
    val left = target("/left")
    check(left(99f, 1f) && left(99f, 49f) && !left(1f, 1f) && !left(1f, 49f))
    // The top left spans the whole height after fitting. The opposite corner is half as large.
    val diagonal = target("/diagonal")
    check(!diagonal(30f, 2f) && !diagonal(88f, 48f))
    check(diagonal(99f, 1f) && diagonal(1f, 49f) && diagonal(52f, 25f))
}

/** What a faded box holds fades once with it, and a time in it still ticks. */
private fun fades() {
    val home = Home(WIDE)
    val end = System.currentTimeMillis() + 90_000.0
    home.items = listOf(
        box().with(32 to 5),
        box(light = WHITE, dark = WHITE).with(31 to 0.5, 32 to 3), text("1:30", "countdown", end), text("a").with(31 to 0.25),
        text("b"),
    )
    home.write("0 []\n")
    val (group, after) = home.show().getValue(WIDE).children
    check(after.set["text"] == listOf("b"))
    check(group.set["setAlpha"] == listOf(0.5f) && group.set["width"] == listOf(288f))
    val (ground, clock, inner) = group.children
    check(ground.set["setBackgroundColor"] == listOf(WHITE, WHITE))
    check(clock.layout.startsWith("exact_widget_clock") && clock.set["base"]!![1] == true)
    check(listOf(ground, clock).none { "setAlpha" in it.set })
    check(inner.set["setAlpha"] == listOf(0.25f) && inner.children.single().set["text"] == listOf("a"))
    home.items = listOf(box().with(31 to 0), text("a").with(31 to 0, 23 to 1))
    val clear = home.views("a", "61", ComponentName(home.context, "exact.android.ExactWidget_61"))
        .preview(listOf(WIDE))!!.sizes.getValue(WIDE)
    check(clear.set["setAlpha"] == listOf("dimen", 0))
    val child = clear.children.single()
    check(child.set["setAlpha"] == listOf("dimen", 0))
    check(child.children.single().set["setLetterSpacing"] == listOf(0.05f))
}

/** A picture over a time is a view of its own, so that the time under it still ticks. */
private fun paintings() {
    val home = Home(SMALL, WIDE)
    val gradient = "00"
    home.items = listOf(
        box(light = WHITE, dark = BLACK).with(25 to "1 1 1 1", 26 to List(8) { BLACK }.joinToString(" "), 28 to gradient, 29 to gradient, 32 to 4),
        text("1:30", "countdown", System.currentTimeMillis() + 90_000.0),
        box().with(10 to "assets/fog.png"),
        box().with(33 to 250_000, 30 to "$BLACK $WHITE"),
    )
    home.write("0 []\n")
    val wide = home.show().getValue(WIDE)
    val (border, clock, fog, progress) = wide.children
    check(clock.layout.startsWith("exact_widget_clock") && clock.set["base"]!![1] == true)
    check(fog.layout == "exact_widget_picture" && fog.set["picture"]!!.size == 1 && border.layout == "exact_widget_picture")
    check(progress.set["picture"]!!.size == 2 && progress.set["setStateDescription"]!!.single().toString().startsWith("25"))
    // The gradient of the outer box reaches the edge of the widget, and its border does not.
    val grounds = WidgetPainter.painted.filter { it.item.lightGradient.isNotEmpty() }
    check(grounds.map { it.width to it.height } == listOf(300 to 300, 640 to 300))
    check(grounds.all { it.item.borders.all { side -> side == 0f } && it.item.light == WHITE })
    // One update has the pictures of both sizes.
    check(WidgetPainter.painted.size == 8)
}

fun main() {
    values()
    choices()
    follows()
    offered()
    previews()
    refusedPreviews()
    returns()
    placed()
    corners()
    fades()
    paintings()
    unreadable()
    fromModules()
    foreign()
    removed()
    taps()
    times()
    println("WidgetsTest passed")
}
