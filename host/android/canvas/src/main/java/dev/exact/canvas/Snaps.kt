package dev.exact.canvas

import kotlin.math.abs

/**
 * Where a scroll released at [release] and projected to rest at [projected] comes to rest among one axis's snap areas
 * ([snaps]: each one's least and greatest offset, which differ for one longer than the snapport; [stops]:
 * `scroll-snap-stop: always`), or null to rest where it would. LLP 1008 §9's rule, as
 * `host/painted/src/presenter/snap.rs`'s `rest`: the position nearest the projection (the smaller of two as near); for a
 * fling [way] (1 as the offset grows, -1 back, 0 for a release too slow to fling), at least the first position past
 * [start], where the drag began, that way; then short of the first `always` position past the release in the way it
 * goes (CSS Scroll Snap 1 §6.2); and for `proximity` ([mandatory] false), only within a third of the snapport ([port])
 * of the projection.
 */
internal fun snapRest(
    snaps: FloatArray, stops: BooleanArray, projected: Float, release: Float, start: Float, way: Int, mandatory: Boolean, port: Float,
): Float? {
    val n = stops.size
    if (n == 0) return null
    var rest = 0f
    var best = Float.MAX_VALUE
    for (k in 0 until n) {
        val p = projected.coerceIn(snaps[2 * k], snaps[2 * k + 1])
        val d = abs(p - projected)
        if (d < best || (d == best && p < rest)) { best = d; rest = p }
    }
    // A move under half a pixel is none: positions from layout are fractional.
    val e = 0.5f
    // A fling that would rest back where its drag began, or behind, goes on to the next position its way.
    if (way != 0 && way * (rest - start) <= e) {
        var next = Float.NaN
        for (k in 0 until n) {
            val p = (start + way * 2 * e).coerceIn(snaps[2 * k], snaps[2 * k + 1])
            if (way * (p - start) > e && (next.isNaN() || way * p < way * next)) next = p
        }
        if (!next.isNaN()) rest = next
    }
    if (rest > release + e) {
        for (k in 0 until n) if (stops[k]) {
            val from = snaps[2 * k]; val to = snaps[2 * k + 1]
            val stop = if (from > release + e) from else if (to > release + e) to else continue
            rest = minOf(rest, stop)
        }
    } else if (rest < release - e) {
        for (k in 0 until n) if (stops[k]) {
            val from = snaps[2 * k]; val to = snaps[2 * k + 1]
            val stop = if (to < release - e) to else if (from < release - e) from else continue
            rest = maxOf(rest, stop)
        }
    }
    return if (mandatory || abs(rest - projected) <= port / 3f) rest else null
}

/** Add [w]'s snap areas ([Native.snapsAround]: a count, then each one's least and greatest offsets as float bits and 1
 * for `always`) to [s]'s along [axis]. */
internal fun mergeSnaps(s: Scrolling.Scroller, axis: Int, w: IntArray) {
    val n = w.getOrElse(0) { 0 }.coerceAtMost((w.size - 1) / 3)
    if (n <= 0) return
    s.snaps[axis] = s.snaps[axis] + FloatArray(2 * n) { java.lang.Float.intBitsToFloat(w[1 + 3 * (it / 2) + it % 2]) }
    s.stops[axis] = s.stops[axis] + BooleanArray(n) { w[3 + 3 * it] != 0 }
}
