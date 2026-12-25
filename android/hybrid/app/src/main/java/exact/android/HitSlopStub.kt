@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

internal const val HIT_SLOP = false
typealias HitSlopHost = ShadowHost

internal fun SceneState.removeHitSlop(node: SceneNode) {}
internal fun SceneState.readHitSlop(node: SceneNode, buf: ByteBuffer) {}
internal fun SceneState.inHitSlop(node: SceneNode, x: Float, y: Float, height: Float) = false
internal fun SceneState.holdsHitSlop(node: SceneNode) = false
internal fun SceneState.indexHitSlop() {}
