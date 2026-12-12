package dev.exact.canvas

import android.graphics.RenderNode
import java.nio.IntBuffer

/** cover=1: trace counters for how well the feed's drawn rows cover the view as it scrolls. A row's node is in
 * [rows]; a row still recording on the worker is in [pending], with the row whose node draws in its place, if any. */
internal class Cover(
    private val structure: Structure,
    private val rows: Map<Int, RenderNode>,
    private val pending: Map<Int, Int?>,
) {
    /** When each row was sent to the worker to record. */
    private val definedAt = HashMap<Int, Long>()
    private val traced = HashSet<Int>()
    /** The feed's rows, by top: top, bottom, drawn (1 or 0), recording (1 or 0), id. */
    private val spans = ArrayList<FloatArray>()
    private var reachDown = 0f
    private var reachUp = 0f

    fun defined(id: Int) { definedAt[id] = System.nanoTime() }

    /** The feed, group [feed] of [b], drawn [y] px down a view [height] px tall: how far the view reaches past its drawn
     * rows (px, either side), and how many of the rows in view are missing and for how long. */
    fun placed(b: IntBuffer?, feed: Int, y: Float, height: Int) {
        if (!reach(b, feed, y, height)) return
        val gap = Math.max(0f, Math.max((-y + height) - reachDown, reachUp - (-y)))
        android.os.Trace.setCounter("exact uncovered", gap.toLong())
        var missing = 0; var inView = 0; var orphan = 0
        var oldest = 0L
        val now = System.nanoTime()
        for (r in spans) if (r[1] > -y && r[0] < -y + height) {
            inView++
            if (r[2] == 0f) { missing++; if (r[3] == 0f) orphan++; oldest = Math.max(oldest, (now - (definedAt[r[4].toInt()] ?: now)) / 1000) }
        }
        android.os.Trace.setCounter("exact missing age us", oldest)
        android.os.Trace.setCounter("exact rows in view", inView.toLong())
        android.os.Trace.setCounter("exact rows missing", missing.toLong())
        android.os.Trace.setCounter("exact rows missing unknown", orphan.toLong())
    }

    /** Where the feed's rows first defined by the streams just taken lie from the view (px past its edge in the
     * direction they are: 0 in view), the nearest, and how many are in view. */
    fun newRows(b: IntBuffer?, feed: Int, y: Float, height: Int) {
        if (b == null) return
        val range = structure.groupRange(b, feed) ?: return
        var nearest = Long.MAX_VALUE; var inView = 0; var n = 0
        var drawn = 0; var above = 0f; var below = 0f
        structure.forEachDirectRow(b, range) { i ->
            val id = b.get(i + 1)
            drawn++
            val t = f(b, i + 3) + y
            above = Math.max(above, -t); below = Math.max(below, t + (rows[id]?.height ?: 1) - height)
            if (definedAt.containsKey(id) && traced.add(id)) {
                n++
                val top = f(b, i + 3) + y
                val bottom = top + (rows[id]?.height ?: 1)
                val d = when { bottom < 0 -> -bottom; top > height -> top - height; else -> 0f }.toLong()
                if (d == 0L) inView++
                nearest = Math.min(nearest, d)
            }
        }
        android.os.Trace.setCounter("exact group rows", drawn.toLong())
        android.os.Trace.setCounter("exact group above px", above.toLong())
        android.os.Trace.setCounter("exact group below px", below.toLong())
        if (n > 0) {
            android.os.Trace.setCounter("exact new rows", n.toLong())
            android.os.Trace.setCounter("exact new rows in view", inView.toLong())
            android.os.Trace.setCounter("exact new row nearest px", nearest)
        }
    }

    /** How far the feed's drawn rows reach from the view, down ([reachDown]) and up ([reachUp]), in the group's own
     * coordinates (device px); false when that is unknown. */
    private fun reach(b: IntBuffer?, feed: Int, y: Float, height: Int): Boolean {
        if (b == null) return false
        val range = structure.groupRange(b, feed) ?: return false
        val top = -y; val bottom = -y + height
        // The drawn rows, by top: a row still recording on the worker (nothing drawn in its place) ends the reach.
        spans.clear()
        structure.forEachDirectRow(b, range) { i ->
            val id = b.get(i + 1)
            val node = rows[id] ?: pending[id]?.let { rows[it] }
            val ry = f(b, i + 3)
            spans.add(floatArrayOf(ry, ry + (node?.height ?: 1).toFloat(), if (node != null) 1f else 0f,
                if (pending.containsKey(id)) 1f else 0f, id.toFloat()))
        }
        spans.sortBy { it[0] }
        var down = top
        for (r in spans) {
            if (r[1] <= down) continue
            if (r[0] > down + Structure.REACH_GAP || r[2] == 0f) break
            down = r[1]
        }
        var up = bottom
        for (r in spans.asReversed()) {
            if (r[0] >= up) continue
            if (r[1] < up - Structure.REACH_GAP || r[2] == 0f) break
            up = r[0]
        }
        reachDown = down; reachUp = up
        return true
    }

    private fun f(b: IntBuffer, i: Int) = java.lang.Float.intBitsToFloat(b.get(i))
}
