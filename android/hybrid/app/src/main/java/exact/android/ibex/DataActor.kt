package exact.android

import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.nio.ByteBuffer

internal const val ACTOR_SOCKETS = true

/** The WebSockets of the worker that keeps one app.ts module for a session (LLP 1192 D1). */
internal object DataActorNative {
    @JvmStatic external fun install(handle: Long, sockets: LibrarySocketsFactory)

    /** What the grants let a WebSocket to [url] dial, as [decodeAddresses] reads it. */
    @JvmStatic external fun addresses(poolCtx: Long, url: String): ByteArray
}

internal fun installActorSockets(handle: Long) = DataActorNative.install(handle, ActorSockets())

/** A proxy would look the name up again, so these connections use none. */
private class ActorSockets : LibrarySocketsFactory() {
    override fun open(poolCtx: Long): LibrarySocketsPool = NioLibrarySocketsPool(
        poolCtx,
        LibrarySocketsNative::onEvent,
        LibrarySocketsNative::release,
        messageLimit = 1 shl 20,
        actor = true,
        proxySelectorProvider = { null },
    )
}

/** [hold] keeps the memory behind [poolCtx] until [release], also when the pool closes meanwhile. */
internal fun actorAddresses(
    poolCtx: Long,
    url: String,
    hold: () -> Boolean,
    release: () -> Unit,
): List<InetSocketAddress> {
    if (!hold()) throw IOException("The session has ended")
    val found = try {
        DataActorNative.addresses(poolCtx, url)
    } finally {
        release()
    }
    return decodeAddresses(found)
}

/** Each address has its length before it and the port that the grants admitted after it. */
internal fun decodeAddresses(found: ByteArray): List<InetSocketAddress> {
    val bytes = ByteBuffer.wrap(found)
    val addresses = ArrayList<InetSocketAddress>()
    while (bytes.hasRemaining()) {
        val address = InetAddress.getByAddress(ByteArray(bytes.get().toInt()).also(bytes::get))
        addresses.add(InetSocketAddress(address, bytes.short.toInt() and 0xFFFF))
    }
    return addresses
}
