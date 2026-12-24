package android.os

import java.util.concurrent.ConcurrentLinkedQueue

class Looper {
    companion object {
        private val main = Looper()
        private val owner = Thread.currentThread()
        fun getMainLooper() = main
        fun myLooper() = if (Thread.currentThread() === owner) main else null
    }
}

class Handler(looper: Looper) {
    fun postDelayed(event: Runnable, delay: Long): Boolean = error("Unexpected timer")
    fun removeCallbacks(event: Runnable) = Unit
    fun post(event: Runnable) = queue.add(event)
    companion object {
        private val queue = ConcurrentLinkedQueue<Runnable>()
        fun drain() {
            while (true) (queue.poll() ?: return).run()
        }
    }
}
