package exact.android

import android.os.Build

/** How long the host has drawn nothing when the renderer takes its page, and how long the host draws that at most. */
private const val STILL_MS = 100L
private const val FIRST_MS = 1000L

/** The bits of [SceneNode.textFlags] for a line under a text and one through it. */
private const val LINES = 4 or 8

/**
 * When the renderer takes the page from the host, which draws the first one after an install if it [looksTheSame]. The
 * renderer has no compiled shaders then, and HWUI shows the page while it makes them.
 */
internal class FirstPage {
    private var latest = 0L

    /** How long that has to wait at [now], after the host has [drawn] the page. A page that scrolls stays with the host. */
    fun wait(now: Long, drawn: Long, scrolls: Boolean): Long {
        if (latest == 0L) latest = now + FIRST_MS
        return if (scrolls) STILL_MS else (minOf(drawn + STILL_MS, latest) - now).coerceAtLeast(0)
    }
}

/** Whether the host draws the page as the renderer does, except for the edges of letters. */
internal fun SceneState.looksTheSame(): Boolean = Build.VERSION.SDK_INT >= 31 && nodes.values.all { node ->
    val framed = node.borderTop != 0f || node.borderRight != 0f || node.borderBottom != 0f || node.borderLeft != 0f
    when {
        // The host's lines run through the letters that reach below them.
        node.textFlags and LINES != 0 -> false
        // The host gives a run the height of its line, no border and no round corners.
        nodes[node.parentId]?.kind == KIND_TEXT -> node.kind == KIND_TEXT && node.bgColor ushr 24 == 0 && !framed
        // It fits a picture to the outside of the border, and rounds one that is smaller than its box.
        node.kind == KIND_IMAGE ->
            !framed && (node.objectFit == FIT_FILL || node.objectFit == FIT_COVER || !node.isRound)
        // It squares the corners of a border whose sides differ.
        else -> !framed || node.framedEvenly
    }
}

private val SceneNode.framedEvenly: Boolean
    get() = borderTop == borderRight && borderTop == borderBottom && borderTop == borderLeft &&
        borderColorTop == borderColorRight && borderColorTop == borderColorBottom && borderColorTop == borderColorLeft
