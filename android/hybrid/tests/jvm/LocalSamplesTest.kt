package exact.android.app

import android.app.Activity
import exact.android.ExactCommand
import exact.android.ExactModuleContext
import exact.android.ExactOperationEntry
import exact.android.LocalCalls
import exact.android.OwnerGate
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

class GeneratedLocalCalls : ExactOperationEntry {
    override fun presentation(packageId: String, operation: String): Set<String>? = null

    override suspend fun invoke(
        context: ExactModuleContext,
        packageId: String,
        operation: String,
        arguments: ByteArray,
        command: ExactCommand,
    ) = ByteArray(4) {
        if (runCatching { emitSample(context, byteArrayOf(1), false) }.isSuccess) 1 else 0
    }
}

fun main() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    val sequences = mutableListOf<Long>()
    val drains = mutableListOf<Int>()
    var answer: ByteArray? = null
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray = ByteBuffer.allocate(36)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(32).putLong(42).putLong(0)
            .putInt(5).put("scale".toByteArray()).putInt(3).put("now".toByteArray()).array()

        override fun sample(handle: Long, id: Long, sequence: Long, bytes: ByteArray, now: Long): Int {
            sequences.add(sequence)
            return when (sequences.size) {
                2 -> 0
                3 -> -1
                else -> 1
            }
        }

        override fun complete(handle: Long, id: Long, reply: ByteArray?, now: Long): Boolean {
            answer = reply
            return true
        }
    }
    try {
        calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {
            if (answer == null) drains.add(sequences.size)
        }
        // Each sample crosses the owner queue before the provider can send the next.
        repeat(5) { checkNotNull(posts.poll(20, TimeUnit.SECONDS)).invoke() }
        check(answer.contentEquals(byteArrayOf(1, 0, 0, 1)))
        check(sequences == listOf(1L, 2L, 2L, 2L)) { "Sample sequences $sequences" }
        check(drains == listOf(1, 3, 4)) { "Drained after attempts $drains" }
    } finally {
        calls.closeCalls()
    }
}
