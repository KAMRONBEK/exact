package exact.android

import java.nio.ByteBuffer

/** For `LibrarySockets.kt` in an app without `LibraryHttp.kt`, which has this too. */
internal fun copyByteBuffer(buf: ByteBuffer): ByteArray {
    val from = buf.duplicate()
    return ByteArray(from.remaining()).also(from::get)
}
