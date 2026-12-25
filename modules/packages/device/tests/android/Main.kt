package android.os

object Build {
    @JvmField val SUPPORTED_ABIS = arrayOf("arm64-v8a")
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
        check(delay == 500L)
        return timers.add(this to task)
    }
    fun removeCallbacks(task: Runnable) = Unit
    fun removeCallbacksAndMessages(token: Any?) { timers.removeAll { it.first === this } }
}
