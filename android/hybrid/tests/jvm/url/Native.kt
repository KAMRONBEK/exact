package exact.android

interface AuthFenceWaker {
    fun onAuthFenceWake()
}

object Native {
    @JvmStatic external fun takeSurfaceMessage(h: Long): Array<String>?
    @JvmStatic external fun takeDelta(h: Long): ByteArray?
    @JvmStatic external fun inFlightSeq(h: Long): Long
    @JvmStatic external fun acknowledgeDelta(h: Long, seq: Long, rev: Long, gen: Int): Boolean
    @JvmStatic external fun refuseDelta(h: Long, seq: Long, rev: Long, gen: Int): Boolean
    @JvmStatic external fun press(h: Long, rev: Long, node: Int, gen: Int, now: Long): Boolean
    @JvmStatic external fun destroy(h: Long)
    @JvmStatic external fun appCreate(plan: ByteArray): Long
    @JvmStatic external fun appDestroy(app: Long)
    @JvmStatic external fun syncAuthFence(h: Long, now: Long): Boolean
    @JvmStatic external fun appAuthEpoch(app: Long): Long
    @JvmStatic external fun exportNav(h: Long): ByteArray?
    @JvmStatic external fun createInApp(app: Long, session: Long, primary: Boolean, rooted: Boolean, url: String,
        nav: ByteArray?, kept: ByteArray?, width: Float, height: Float, font: Float,
        top: Float, right: Float, bottom: Float, left: Float, dark: Boolean, measurer: Any, waker: AuthFenceWaker): Long
}

object Measurer {
    @Suppress("UNUSED_PARAMETER")
    fun measure(text: String, size: Float, weight: Int, family: Int, italic: Boolean,
        line: Float, spacing: Float, tabular: Boolean, max: Float, maxLines: Int, out: FloatArray) {
        floatArrayOf(50f, 20f, 16f).copyInto(out)
    }

    // Inline-text products use this entry point even for the plain button label.
    fun measureRuns(text: String, size: Float, weight: Int, family: Int, italic: Boolean,
        line: Float, spacing: Float, tabular: Boolean, max: Float, maxLines: Int, out: FloatArray, runs: ByteArray?) {
        check(runs == null)
        measure(text, size, weight, family, italic, line, spacing, tabular, max, maxLines, out)
    }
}
