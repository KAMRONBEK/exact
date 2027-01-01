// Native platform handle accessor for Kotlin/Native on Linux (LLP 1279 step 5c, D6).
@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package exact.app

import kotlinx.cinterop.COpaquePointer

/** Borrowed Linux GTK window pointer (`GtkWindow*`) valid only while [Platform.mainThread] executes. */
val PlatformHandles.gtkWindow: COpaquePointer?
    get() = rawLinuxGtkWindow
