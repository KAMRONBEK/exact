// Typed AppKit platform handle accessor for Kotlin/Native on macOS (LLP 1279 step 5c, D6).
@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package exact.app

import kotlinx.cinterop.interpretObjCPointer
import platform.AppKit.NSWindow

/** Borrowed macOS `NSWindow` valid only while [Platform.mainThread] executes. */
val PlatformHandles.window: NSWindow?
    get() = rawMacOSWindow?.let { interpretObjCPointer(it.rawValue) }
