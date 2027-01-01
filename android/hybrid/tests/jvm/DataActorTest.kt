package exact.android

import java.io.IOException

interface AuthFenceWaker

internal const val ROOT_SETTINGS = false
internal inline fun android.content.Context.flushSettings() {}

object DataActorTest {
    @JvmStatic
    fun main(args: Array<String>) {
        val v4 = byteArrayOf(127, 0, 0, 1)
        val v6 = ByteArray(16).also { it[15] = 1 }
        val ports = listOf(byteArrayOf(0x22, 0x53), byteArrayOf(-1, -1))
        val found = decodeAddresses(byteArrayOf(4) + v4 + ports[0] + byteArrayOf(16) + v6 + ports[1])
        check(found.size == 2)
        check(found[0].address.address.contentEquals(v4) && found[0].port == 8787)
        check(found[1].address.address.contentEquals(v6) && found[1].port == 65535)

        var releases = 0
        fun lookup(held: Boolean) = runCatching {
            actorAddresses(1, "wss://feed.test/", { held }, { releases++ })
        }.exceptionOrNull()

        check(lookup(false) is IOException)
        check(releases == 0)
        // No JNI library is loaded. Even a failed lookup must give the pool back.
        check(lookup(true) is UnsatisfiedLinkError)
        check(releases == 1)
    }
}
