package exact.android

import android.content.Context
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Any?>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

/** One session of the app. The host gives each call a lease of its own. */
private class Session(name: String) {
    private val files = File(name).absoluteFile
    private val calls = GeneratedLocalCalls()
    private val context = ExactModuleContext(androidContext = Context(files))
    private val leases = mutableListOf<ExactModuleContext>()

    fun call(
        operation: String,
        beside: Boolean = false,
        arguments: Answer.() -> Unit = { list(emptyList<Unit>(), 0) {} },
    ): ByteArray {
        val lease = ExactModuleContext(
            androidContext = Context(files),
            session = context,
        ).also(leases::add)
        val answer = CompletableFuture<ByteArray>()
        val bytes = Answer(beside).apply(arguments).finish()
        val invoke = suspend {
            calls.invoke(lease, "local/clock", operation, bytes) { _, _, _, _ -> error("view") }
        }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) {
            it.fold(answer::complete, answer::completeExceptionally)
        })
        return answer.get(20, TimeUnit.SECONDS)
    }

    /** The host closes the session's services before its calls. */
    fun close() {
        context.close()
        leases.forEach { it.close() }
    }
}

/** A record's bytes hold its fields by name, and its constructor takes them as declared. */
private fun aRecordKeepsItsDeclaredOrder() {
    val session = Session("order")
    val later = Arguments(session.call("after") {
        list(listOf("UTC"), 1) { zone ->
            record(1) {
                record(3) {
                    number(21.0)
                    boolean(true)
                    text(zone)
                }
            }
        }
    })
    later.record(3) { check(later.number() == 22.0 && !later.boolean() && later.text() == "UTC") }
    later.end()
    session.close()
}

/** The provider has a type for each kind of ID. The wire has the string. */
private fun anIdCrossesAsItsString() {
    val session = Session("ids")
    val moved = Arguments(session.call("move") {
        list(listOf("01"), 1) { card ->
            record(2) {
                text(card)
                text("d1")
            }
        }
    })
    moved.record(4) {
        check(moved.text() == "01" && moved.text() == "d1" && moved.option { moved.text() } == null)
        check(moved.list(9) { moved.text() } == listOf("01", "010"))
    }
    moved.end()
    session.close()
}

/** The app's text can look like the place of an array. */
private fun bytesCrossBesideTheValue() {
    val session = Session("beside")
    val large = ByteArray(3 shl 20) { (it * 31 + (it shr 8)).toByte() }
    for ((photo, mask) in listOf(large to null, byteArrayOf() to byteArrayOf(7), large to byteArrayOf())) {
        for (beside in listOf(true, false)) {
            val reply = session.call("copy", beside = beside) {
                list(listOf(photo), 1) {
                    record(3) {
                        option(mask) { bytes(it) }
                        bytes(it)
                        text("@0")
                    }
                }
            }
            check((reply[0] == 0xfe.toByte()) == beside) { "clock answers in the other encoding" }
            Arguments(reply).run {
                record(3) {
                    check(option { bytes() }.contentEquals(mask))
                    check(bytes().contentEquals(photo) && text() == "@0") { "clock changed the bytes" }
                }
                end()
            }
        }
    }
    session.close()
}

fun main() {
    aRecordKeepsItsDeclaredOrder()
    anIdCrossesAsItsString()
    bytesCrossBesideTheValue()
}
