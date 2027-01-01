@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package exact.app

import kotlinx.cinterop.interpretObjCPointer
import platform.WatchKit.WKApplication
import platform.WatchKit.WKInterfaceDevice

/** Borrowed for the duration of [Platform.mainThread]. */
val PlatformHandles.application: WKApplication?
    get() = rawWatchOSApplication?.let { interpretObjCPointer(it.rawValue) }

/** Borrowed for the duration of [Platform.mainThread]. */
val PlatformHandles.device: WKInterfaceDevice?
    get() = rawWatchOSDevice?.let { interpretObjCPointer(it.rawValue) }
