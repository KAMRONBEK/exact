package android.os

object Build {
    object VERSION { @JvmField var SDK_INT = 30 }
    object VERSION_CODES { const val S = 31 }
}

object SystemClock {
    var nanos = 100_000_000_000L
    fun elapsedRealtimeNanos() = nanos
}

class Looper {
    companion object {
        private val main = Looper()
        fun getMainLooper() = main
        fun myLooper() = main
    }
}

/** The test's thread is the main thread, so only delayed work waits. */
class Handler(looper: Looper) {
    companion object { val timers = mutableListOf<Pair<Handler, Runnable>>() }

    fun post(task: Runnable): Boolean { task.run(); return true }
    fun postDelayed(task: Runnable, delay: Long): Boolean {
        check(delay in 1..30_000)
        return timers.add(this to task)
    }
    fun removeCallbacks(task: Runnable) = Unit
    fun removeCallbacksAndMessages(token: Any?) { timers.removeAll { it.first === this } }
}
