@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import java.net.InetSocketAddress

internal const val ACTOR_SOCKETS = false

internal inline fun installActorSockets(handle: Long) {}

internal inline fun actorAddresses(
    poolCtx: Long,
    url: String,
    hold: () -> Boolean,
    release: () -> Unit,
): List<InetSocketAddress> = emptyList()
