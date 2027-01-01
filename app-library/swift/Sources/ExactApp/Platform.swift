// Native host main-thread handles for Swift app code (LLP 1279 step 5c).
//
// `PlatformHandles` is `~Copyable` so borrowed host handles cannot be copied out of the
// `Platform.mainThread` closure.

import CExactLibrary

#if os(watchOS)
  import WatchKit
#endif
#if canImport(UIKit)
  import UIKit
#endif
#if canImport(AppKit)
  import AppKit
#endif

public enum PlatformKind: Sendable, Equatable {
  case hostless
  case ios
  case macos
  case android
  case windows
  case linux
  case web
  case watchos

  internal init(raw: UInt32) {
    switch Int32(raw) {
    case Int32(EXACT_PLATFORM_IOS): self = .ios
    case Int32(EXACT_PLATFORM_MACOS): self = .macos
    case Int32(EXACT_PLATFORM_ANDROID): self = .android
    case Int32(EXACT_PLATFORM_WINDOWS): self = .windows
    case Int32(EXACT_PLATFORM_LINUX): self = .linux
    case Int32(EXACT_PLATFORM_WEB): self = .web
    case Int32(EXACT_PLATFORM_WATCHOS): self = .watchos
    default: self = .hostless
    }
  }
}

/// Borrowed host handles valid strictly while the `Platform.mainThread` closure runs.
public struct PlatformHandles: ~Copyable {
  private let raw: exact_platform_handles

  internal init(raw: exact_platform_handles) {
    self.raw = raw
  }

  public var kind: PlatformKind {
    PlatformKind(raw: raw.platform_kind)
  }

  public var rawIOSWindowScene: UnsafeMutableRawPointer? { raw.ios_window_scene }
  public var rawIOSWindow: UnsafeMutableRawPointer? { raw.ios_window }
  public var rawIOSViewController: UnsafeMutableRawPointer? { raw.ios_view_controller }
  public var rawMacOSWindow: UnsafeMutableRawPointer? { raw.macos_window }
  public var rawWindowsHWND: UnsafeMutableRawPointer? { raw.windows_hwnd }
  public var rawLinuxGtkWindow: UnsafeMutableRawPointer? { raw.linux_gtk_window }
  public var rawWatchOSApplication: UnsafeMutableRawPointer? { raw.watchos_application }
  public var rawWatchOSDevice: UnsafeMutableRawPointer? { raw.watchos_device }

  #if os(watchOS)
    public var application: WKApplication? {
      raw.watchos_application.map { Unmanaged<WKApplication>.fromOpaque($0).takeUnretainedValue() }
    }

    public var device: WKInterfaceDevice? {
      raw.watchos_device.map { Unmanaged<WKInterfaceDevice>.fromOpaque($0).takeUnretainedValue() }
    }
  #endif
  public var rawAndroidApplication: UnsafeMutableRawPointer? { raw.android_application }
  public var rawAndroidActivity: UnsafeMutableRawPointer? { raw.android_activity }
  public var rawJavaVM: UnsafeMutableRawPointer? { raw.java_vm }
  public var rawClassLoader: UnsafeMutableRawPointer? { raw.class_loader }

  #if canImport(UIKit) && !os(watchOS)
    public var windowScene: UIWindowScene? {
      raw.ios_window_scene.map { Unmanaged<UIWindowScene>.fromOpaque($0).takeUnretainedValue() }
    }

    public var window: UIWindow? {
      raw.ios_window.map { Unmanaged<UIWindow>.fromOpaque($0).takeUnretainedValue() }
    }

    public var viewController: UIViewController? {
      raw.ios_view_controller.map {
        Unmanaged<UIViewController>.fromOpaque($0).takeUnretainedValue()
      }
    }
  #endif

  #if canImport(AppKit) && !targetEnvironment(macCatalyst)
    public var window: NSWindow? {
      raw.macos_window.map { Unmanaged<NSWindow>.fromOpaque($0).takeUnretainedValue() }
    }
  #endif
}

/// Owns an `exact_main_closure` until `buildOutput` transfers ownership into a work batch.
internal final class PendingMainClosure: @unchecked Sendable {
  private var raw: exact_main_closure?

  init(_ raw: exact_main_closure) {
    self.raw = raw
  }

  func takeBytes() -> [UInt8] {
    guard let closure = raw else { return [] }
    raw = nil
    return withUnsafeBytes(of: closure) { Array($0) }
  }

  deinit {
    if let closure = raw, let dropFn = closure.drop_ctx {
      dropFn(closure.user_data)
    }
  }
}

private typealias NonisolatedMainBody = (borrowing PlatformHandles) -> Void

private struct UnsafeHandlesBox: @unchecked Sendable {
  let raw: exact_platform_handles
}

private final class SwiftMainJob: @unchecked Sendable {
  private let body: @MainActor @Sendable (borrowing PlatformHandles) -> Void
  private let cancelled: ExactLockedBox<Bool>

  init(
    cancelled: ExactLockedBox<Bool>,
    _ body: @escaping @MainActor @Sendable (borrowing PlatformHandles) -> Void
  ) {
    self.cancelled = cancelled
    self.body = body
  }

  func run(_ handles: exact_platform_handles) {
    let alreadyCancelled = cancelled.withLock { state -> Bool in
      if state { return true }
      state = true
      return false
    }
    if alreadyCancelled {
      return
    }
    if exactIsMainThread() {
      let box = UnsafeHandlesBox(raw: handles)
      let fn = body
      MainActor.assumeIsolated {
        let borrowed = PlatformHandles(raw: box.raw)
        fn(borrowed)
      }
      return
    }
    let nonisolatedBody = unsafeBitCast(body, to: NonisolatedMainBody.self)
    let borrowed = PlatformHandles(raw: handles)
    nonisolatedBody(borrowed)
  }
}

private let swiftMainRunTrampoline: exact_main_fn = { userData, handlesPtr in
  guard let userData else { return }
  let job = Unmanaged<SwiftMainJob>.fromOpaque(userData).takeRetainedValue()
  if let handlesPtr {
    job.run(handlesPtr.pointee)
  }
}

private let swiftMainDropTrampoline: exact_main_drop_fn = { userData in
  guard let userData else { return }
  Unmanaged<SwiftMainJob>.fromOpaque(userData).release()
}

/// Access to the native host's own UI/main-thread handles.
public enum Platform {
  /// Runs `@MainActor` `body` on the host's main thread, lending `PlatformHandles` for the
  /// duration of the closure, and returns its result. Cancelling the awaiting task before the
  /// main thread starts `body` prevents it from running.
  public static func mainThread<R: Sendable>(
    _ body: @escaping @MainActor @Sendable (borrowing PlatformHandles) throws -> R
  ) async throws -> R {
    if exactIsWasm {
      throw ExactError.code(
        "E_UNSUPPORTED",
        "A web page has no native window, activity, or view controller handles; use browser APIs or device packages instead."
      )
    }
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Platform.mainThread must run on the library's turn thread")
    }
    let resultBox = ExactLockedBox<Result<R, any Error>?>(nil)
    let cancelled = ExactLockedBox<Bool>(false)
    let job = SwiftMainJob(cancelled: cancelled) { handles in
      let outcome: Result<R, any Error>
      do {
        outcome = .success(try body(handles))
      } catch {
        outcome = .failure(error)
      }
      resultBox.withLock { $0 = outcome }
    }
    let raw = exact_main_closure(
      run: swiftMainRunTrampoline,
      drop_ctx: swiftMainDropTrampoline,
      user_data: Unmanaged.passRetained(job).toOpaque()
    )
    defer {
      cancelled.withLock { $0 = true }
    }
    try await runtime.platformMain(PendingMainClosure(raw)) {
      cancelled.withLock { $0 = true }
    }
    guard let outcome = resultBox.withLock({ $0 }) else {
      throw ExactError.code("E_CANCELLED", "mainThread closure did not complete")
    }
    return try outcome.get()
  }
}
