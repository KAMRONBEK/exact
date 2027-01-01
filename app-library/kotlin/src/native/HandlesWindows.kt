// Native platform handle accessor for Kotlin/Native on Windows (LLP 1279 step 5c, D6).
@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package exact.app

import kotlinx.cinterop.COpaquePointer

/** Borrowed Windows top-level window handle (`HWND`) valid only while [Platform.mainThread] executes. */
val PlatformHandles.hwnd: COpaquePointer?
    get() = rawWindowsHWND
