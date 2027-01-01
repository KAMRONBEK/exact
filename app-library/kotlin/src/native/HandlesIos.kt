// Typed UIKit platform handle accessors for Kotlin/Native on iOS (LLP 1279 step 5c, D6).
@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package exact.app

import kotlinx.cinterop.interpretObjCPointer
import platform.UIKit.UIViewController
import platform.UIKit.UIWindow
import platform.UIKit.UIWindowScene

/** Borrowed iOS `UIWindowScene` valid only while [Platform.mainThread] executes. */
val PlatformHandles.windowScene: UIWindowScene?
    get() = rawIOSWindowScene?.let { interpretObjCPointer(it.rawValue) }

/** Borrowed iOS `UIWindow` valid only while [Platform.mainThread] executes. */
val PlatformHandles.window: UIWindow?
    get() = rawIOSWindow?.let { interpretObjCPointer(it.rawValue) }

/** Borrowed iOS root `UIViewController` valid only while [Platform.mainThread] executes. */
val PlatformHandles.viewController: UIViewController?
    get() = rawIOSViewController?.let { interpretObjCPointer(it.rawValue) }
