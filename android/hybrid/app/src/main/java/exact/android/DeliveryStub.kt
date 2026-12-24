@file:Suppress("NOTHING_TO_INLINE")

package exact.android

import android.content.Context
import android.content.res.AssetManager

/**
 * The files a launch runs from. Without `delivery.json` they are the APK's assets, and a build
 * with it compiles `delivery/ExactDelivery.kt` in place of this file.
 */
internal typealias ReleaseFiles = AssetManager

internal inline fun Context.releaseFiles(): ReleaseFiles = assets

internal inline fun ExactActivity.openRelease(open: (ByteArray, String?) -> Long): Long =
    open(assets.open("app.plan").use { it.readBytes() }, null)

internal inline fun ExactActivity.releaseShown() {}
