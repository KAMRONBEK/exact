import Foundation
import QuartzCore

#if os(macOS)
  import AppKit
  public typealias ExactNativeView = NSView

  /// Ask the enclosing host whether Tab visits buttons in this window.
  @MainActor public protocol ExactButtonNavigation: AnyObject {
    var visitsButtons: Bool { get }
  }

  @MainActor public protocol ExactRouteHost: AnyObject {
    func mountRoute(_ path: String?, in container: NSView, for context: ExactModuleContext) throws
    func unmountRoutes(for context: ExactModuleContext)
  }

  /// Read the encoded bytes of a displayed app file or data URL on an export gesture.
  /// Returns nil for a replaced file, a bundled asset, a symbol or a remote image.
  @MainActor
  public protocol ExactImageSource: AnyObject {
    func originalImageData() -> Data?
  }

  /// A module can highlight selectable text without changing the user's selection or Copy.
  @MainActor
  public protocol ExactTextMark: AnyObject {
    /// Count UTF-16 offsets in the visible text, which the view reports as its accessibility value.
    /// An empty range removes the mark, also the one that a search without a match returns.
    /// A range outside the text leaves the mark unchanged.
    func markText(_ range: NSRange)
  }

  /// Offer a context menu, a page button's menu or a selection popup to a loaded module in this window.
  /// Return false to leave tracking to AppKit. On acceptance, finish once
  /// with an original leaf item or nil on dismissal. Leave the menu intact.
  @MainActor
  public protocol ExactMenuPresenter: AnyObject {
    func presentMenu(
      _ menu: NSMenu, in view: NSView, at point: NSPoint, selected: NSMenuItem?,
      style: (NSMenuItem) -> (destructive: Bool, checkable: Bool),
      finish: @escaping (NSMenuItem?) -> Void
    ) -> Bool
  }
#else
  import UIKit
  public typealias ExactNativeView = UIView

  /// Give a pushed route's Back button and leading edge to this widget while it has history.
  /// Supply the same view for the lifetime of the mount. Leave its own edge gesture off.
  @MainActor
  public protocol ExactNavigationHistory: AnyObject {
    var navigationBack: ExactNavigationBack { get }
  }

  /// Bind Back to a key-value observable flag that changes on the main thread.
  @MainActor
  public struct ExactNavigationBack {
    public let view: UIView
    public let canGoBack: () -> Bool
    public let goBack: () -> Void
    public let observe: (@escaping @MainActor () -> Void) -> NSKeyValueObservation

    public init<View: UIView>(
      _ view: View, canGoBack key: KeyPath<View, Bool>, goBack: @escaping (View) -> Void
    ) {
      self.view = view
      self.canGoBack = { view[keyPath: key] }
      self.goBack = { goBack(view) }
      self.observe = { changed in
        view.observe(key) { _, _ in MainActor.assumeIsolated { changed() } }
      }
    }
  }

  /// Claim a touch at its start to keep ancestor layout pans out of recognition.
  /// UIKit keeps the decision when the contact crosses the view's edge.
  @MainActor
  public protocol ExactTouchOwner: AnyObject {
    func claims(_ touch: UITouch) -> Bool
  }

  /// Loaded modules can decorate any projected route in the session. A full projection,
  /// subtitle refresh or Dynamic Type refresh of a styled title can repeat the callback.
  /// Dismissing search can repeat the callback when it restores a styled page.
  /// Changes to buttons or search text alone do not notify modules.
  /// Inactive tabs wait for projection. Observer order is unspecified.
  /// UIKit calls loaded modules before an animated push with a visible bar. A module
  /// loaded later does not receive earlier projections.
  ///
  /// A native instance can install a bar item before the push if its factory requests
  /// `firstFrame` and its node is a new zero-size direct child of the route. Its view
  /// is still detached. Hidden and covered nodes are skipped. Mounted instances
  /// receive projections for their own page, including button list rewrites.
  /// Filter controllers and apply changes idempotently. Do not retain a controller or replace its actions.
  @MainActor
  public protocol ExactNavigationItemObserver: AnyObject {
    func updateNavigationItem(for controller: UIViewController)
  }
#endif

public enum ExactNativeAction {
  case activate, controlchange, hoverenter, hoverleave, focus, blur, key, submit, load, message
}

/// Cancellation handle for frame and timer subscriptions owned by a native module session.
public final class ExactTicket: @unchecked Sendable {
  private let lock = NSLock()
  private var onStop: (@Sendable () -> Void)?

  // Invalidate synchronously. Device cleanup can wait for the main actor.
  fileprivate var active: Bool {
    lock.withLock { onStop != nil }
  }

  init(_ onStop: @escaping @Sendable () -> Void) {
    self.onStop = onStop
  }

  public func stop() {
    let cancel = lock.withLock {
      defer { onStop = nil }
      return onStop
    }
    cancel?()
  }

  deinit {
    stop()
  }
}

/// Frame tick delivered to `ExactModuleContext.frames(_:)`.
public struct ExactFrameTick {
  public let now: Double
  public let dt: Double
}

/// Session-scoped timing and scheduling surface passed to `ExactModule` (`P12`: zero process globals).
@MainActor
public final class ExactModuleContext {
  weak var services: AnyObject?

  /// The preview's private folder or the directory chosen with `exact dev macos --data-dir`.
  public var developmentDataDirectory: URL? {
    #if EXACT_MAC_DEVELOPMENT
      ProcessInfo.processInfo.environment["EXACT_MAC_DEVELOPMENT_DATA"].map {
        URL(fileURLWithPath: $0, isDirectory: true)
      }
    #elseif EXACT_SIMULATOR_DEVELOPMENT
      guard let index = CommandLine.arguments.firstIndex(of: "--preview-data"),
        index + 1 < CommandLine.arguments.count
      else { return nil }
      return URL(fileURLWithPath: CommandLine.arguments[index + 1], isDirectory: true)
    #else
      nil
    #endif
  }

  #if os(macOS)
    public weak var displayView: NSView?

    /// Mount one rooted route in an empty provider view. Passing nil releases it.
    public func setRoute(_ path: String?, in container: ExactNativeView) throws {
      guard active, let host = displayView as? ExactRouteHost else {
        throw CocoaError(.featureUnsupported)
      }
      try host.mountRoute(path, in: container, for: self)
    }
  #endif
  private final class DisplayTarget: NSObject {
    weak var owner: ExactModuleContext?
    @MainActor @objc func step(_ link: CADisplayLink) {
      owner?.fireFrames(timestamp: link.timestamp)
    }
  }

  private var nextId: UInt64 = 1
  private var frameCallbacks: [UInt64: (ExactFrameTick) -> Void] = [:]
  private var timers: [UInt64: Timer] = [:]
  private var displayLink: CADisplayLink?
  private var displayTarget: DisplayTarget?
  private var lastTimestamp: Double = 0
  private var closed = false
  public var isLive: (@Sendable () -> Bool)?
  private var active: Bool { !closed && (isLive?() ?? true) }
  /// The iOS host's side of `runBackgroundTask`, for a module that ran at launch.
  public var backgroundTask: (@MainActor (String) async -> Bool)?

  public init() {}

  public func frames(_ body: @escaping (ExactFrameTick) -> Void) -> ExactTicket {
    guard active else { return ExactTicket {} }
    let id = nextId
    nextId &+= 1
    let ticket = ExactTicket { [weak self] in
      Task { @MainActor [weak self] in self?.removeFrame(id) }
    }
    frameCallbacks[id] = { [weak ticket] tick in
      if ticket?.active == true { body(tick) }
    }
    ensureDisplayLink()
    return ticket
  }

  public func after(_ ms: Double, _ body: @escaping @MainActor @Sendable () -> Void) -> ExactTicket
  {
    guard active else { return ExactTicket {} }
    let id = nextId
    nextId &+= 1
    let delay = max(0, ms) / 1000.0
    let ticket = ExactTicket { [weak self] in
      Task { @MainActor [weak self] in self?.timers.removeValue(forKey: id)?.invalidate() }
    }
    timers[id] = Timer.scheduledTimer(withTimeInterval: delay, repeats: false) {
      [weak self, weak ticket] _ in
      Task { @MainActor [weak self, weak ticket] in
        guard let self, self.active,
          self.timers.removeValue(forKey: id) != nil,
          ticket?.active == true
        else { return }
        body()
      }
    }
    return ticket
  }

  /// Run the `app.ts` handler of a `background_tasks` entry with `"kind": "module"`, also while no
  /// window is open. Return whether the handler finished in time. It is false in a module that
  /// did not run at launch.
  public func runBackgroundTask(_ id: String) async -> Bool {
    await backgroundTask?(id) ?? false
  }

  public func close() {
    closed = true
    #if os(macOS)
      (displayView as? ExactRouteHost)?.unmountRoutes(for: self)
    #endif
    isLive = nil
    frameCallbacks.removeAll()
    displayLink?.invalidate()
    displayLink = nil
    displayTarget = nil
    for timer in timers.values { timer.invalidate() }
    timers.removeAll()
  }

  private func ensureDisplayLink() {
    guard displayLink == nil, !frameCallbacks.isEmpty else { return }
    let target = DisplayTarget()
    target.owner = self
    #if os(macOS)
      let selector = #selector(DisplayTarget.step(_:))
      guard
        let link = displayView?.displayLink(target: target, selector: selector)
          ?? NSScreen.main?.displayLink(target: target, selector: selector)
      else { return }
    #else
      let link = CADisplayLink(target: target, selector: #selector(DisplayTarget.step(_:)))
    #endif
    link.add(to: .main, forMode: .common)
    displayTarget = target
    displayLink = link
    lastTimestamp = 0
  }

  private func removeFrame(_ id: UInt64) {
    frameCallbacks.removeValue(forKey: id)
    if frameCallbacks.isEmpty {
      displayLink?.invalidate()
      displayLink = nil
      displayTarget = nil
      lastTimestamp = 0
    }
  }

  private func fireFrames(timestamp: Double) {
    guard active else { return }
    let nowMs = timestamp * 1000.0
    let dtMs = lastTimestamp == 0 ? 0.0 : max(0.0, (timestamp - lastTimestamp) * 1000.0)
    lastTimestamp = timestamp
    let tick = ExactFrameTick(now: nowMs, dt: dtMs)
    for id in frameCallbacks.keys {
      guard active else { return }
      frameCallbacks[id]?(tick)
    }
  }
}

/// Asynchronous reply channel for `ExactModule.later(_:reply:)`.
public final class ExactReply {
  private let lock = NSLock()
  private var completion: ((Result<[String: Any], Error>) -> Void)?

  public init(_ completion: @escaping (Result<[String: Any], Error>) -> Void) {
    self.completion = completion
  }

  public func send(_ value: [String: Any]) {
    let finish: ((Result<[String: Any], Error>) -> Void)?
    lock.lock()
    finish = completion
    completion = nil
    lock.unlock()
    finish?(.success(value))
  }

  public func fail(_ message: String) {
    let finish: ((Result<[String: Any], Error>) -> Void)?
    lock.lock()
    finish = completion
    completion = nil
    lock.unlock()
    finish?(
      .failure(
        NSError(
          domain: "ExactModule", code: 1,
          userInfo: [NSLocalizedDescriptionKey: message]
        )))
  }
}

/// Event emitter passed to each `ExactNativeInstance` (`contract/reference/docs/recipes/native-views.md`).
@MainActor
public final class ExactNativeEvents {
  private let emit: (ExactNativeAction, String) -> Void
  private let onIntrinsicSize: (CGSize, CGFloat?) -> Void
  private var clock: (context: ExactModuleContext, shown: () -> Bool)?
  private var nextFrame: UInt64 = 1
  private var frameBodies: [UInt64: (ExactFrameTick) -> Void] = [:]
  private var running: ExactTicket?

  public init(
    emit: @escaping (ExactNativeAction, String) -> Void,
    onIntrinsicSize: @escaping (_ size: CGSize, _ firstBaseline: CGFloat?) -> Void
  ) {
    self.emit = emit
    self.onIntrinsicSize = onIntrinsicSize
  }

  /// Receives the size of each report and leaves out its first baseline.
  public convenience init(
    emit: @escaping (ExactNativeAction, String) -> Void,
    onIntrinsicSize: @escaping (CGSize) -> Void
  ) {
    self.init(emit: emit, onIntrinsicSize: { size, _ in onIntrinsicSize(size) })
  }

  /// Call `body` on each display frame while the host shows the page or pane that holds this view.
  /// A Back swipe resumes calls as the page appears. An overlay that leaves the page behind a
  /// backdrop lets it keep drawing. Keep the ticket while drawing. Releasing or stopping it ends
  /// the calls, as does destroying the view.
  public func frames(_ body: @escaping (ExactFrameTick) -> Void) -> ExactTicket {
    guard clock != nil else { return ExactTicket {} }
    let id = nextFrame
    nextFrame &+= 1
    let ticket = ExactTicket { [weak self] in
      Task { @MainActor [weak self] in
        self?.frameBodies[id] = nil
        self?.updateFrames()
      }
    }
    frameBodies[id] = { [weak ticket] tick in
      if ticket?.active == true { body(tick) }
    }
    updateFrames()
    return ticket
  }

  /// The host's side of `frames(_:)`. `shown` tells whether the view's page or pane is on screen,
  /// and the host calls `updateFrames()` when its answer can have changed.
  public func startFrames(on context: ExactModuleContext, while shown: @escaping () -> Bool) {
    clock = (context, shown)
  }

  public func updateFrames() {
    guard !frameBodies.isEmpty, let clock, clock.shown() else {
      running = nil
      return
    }
    guard running == nil else { return }
    running = clock.context.frames { [weak self] tick in
      guard let self else { return }
      for id in frameBodies.keys { frameBodies[id]?(tick) }
    }
  }

  /// End every subscription when the host retires the view.
  public func endFrames() {
    clock = nil
    frameBodies.removeAll()
    running = nil
  }

  public func press() { emit(.activate, "") }
  public func change(_ value: String) { emit(.controlchange, value) }
  public func hover(_ over: Bool) { emit(over ? .hoverenter : .hoverleave, "") }
  public func focus() { emit(.focus, "") }
  public func blur() { emit(.blur, "") }
  public func key(_ chord: String) { emit(.key, chord) }
  public func submit() { emit(.submit, "") }
  public func load() { emit(.load, "") }
  public func message(_ text: String) { emit(.message, text) }

  public func event(_ name: String, _ args: [Any] = []) throws {
    let bytes = try JSONSerialization.data(withJSONObject: ["exact:event": name, "args": args])
    message(String(decoding: bytes, as: UTF8.self))
  }
  public func event(_ name: String, encoded payload: Data) throws {
    try event(name, [JSONSerialization.jsonObject(with: payload, options: [.fragmentsAllowed])])
  }

  /// The natural size of the view in points. It clears a first baseline that an earlier call gave.
  public func intrinsicSize(_ size: CGSize) { onIntrinsicSize(size, nil) }

  /// The natural size of the view and the distance in points from its top to the baseline of its
  /// first line of text. A row with `align-items="baseline"` puts that baseline on the one of its
  /// other text. The host ignores a report whose baseline is outside the size.
  public func intrinsicSize(_ size: CGSize, firstBaseline: CGFloat?) {
    onIntrinsicSize(size, firstBaseline)
  }
}

/// Base class for an app-owned native view instance.
@MainActor
open class ExactNativeInstance {
  public let events: ExactNativeEvents

  public init(events: ExactNativeEvents) {
    self.events = events
  }

  #if os(iOS)
    open var view: ExactNativeView! { viewController?.view }

    /// Supply one child controller per instance instead of overriding `view`.
    /// Return a non-nil controller by the end of the first update and keep it
    /// until the host removes the child before calling `destroy()`.
    open var viewController: UIViewController? { nil }
  #else
    open var view: ExactNativeView {
      fatalError("ExactNativeInstance subclasses must supply a view")
    }
  #endif

  #if os(macOS)
    /// The mounted view or its descendant to visit on Tab. Return nil to skip this instance.
    /// The host reads this again on traversal, so a module can replace its document in place.
    open var keyView: NSView? { nil }

    /// Reply once with an image of the view's bounds for a page capture.
    /// Reply with nil to use AppKit drawing. The host ignores late replies.
    open func snapshot(_ reply: @escaping @MainActor (NSImage?) -> Void) {
      reply(nil)
    }
  #else
    /// The scroll view that drives the navigation bar when this widget fills a page.
    /// Return the root or a descendant, such as a web view’s scroll view.
    open var contentScrollView: UIScrollView? { view as? UIScrollView }

    /// UIKit can resize the container with its parent between scene layouts.
    /// The native view itself always fills the container.
    open var containerAutoresizingMask: UIView.AutoresizingMask { [] }
  #endif

  public static func encodeProps(_ props: [String: String], structured: Set<String>) throws -> Data
  {
    var values: [String: Any] = props
    for name in structured {
      if let text = props[name] {
        values[name] = try JSONSerialization.jsonObject(
          with: Data(text.utf8), options: [.fragmentsAllowed])
      }
    }
    return try JSONSerialization.data(withJSONObject: values)
  }

  open func setProps(_ props: [String: String]) throws {}
  /// Generated views override this for commands that declare a result.
  open func commandReply(_ name: String, args: [String: Any]) throws -> Data {
    try command(name, args: args)
    return Data("null".utf8)
  }

  open func command(_ name: String, args: [String: Any]) throws {
    throw NSError(
      domain: "ExactNativeInstance", code: 1,
      userInfo: [NSLocalizedDescriptionKey: "Unsupported command \(name)"])
  }
  open func destroy() {}
}

/// Factory registering one custom hyphenated tag on an `ExactModule`.
@MainActor
public final class ExactNativeFactory {
  public typealias Measurement = (height: CGFloat, firstBaseline: CGFloat?)
  #if os(macOS)
    public typealias MeasurementContext = NSAppearance
    public static var measurementContext: MeasurementContext { .currentDrawing() }
  #else
    public typealias MeasurementContext = UITraitCollection
    public static var measurementContext: MeasurementContext { .current }
  #endif
  public typealias Measure = @MainActor (CGFloat, [String: String]) throws -> Measurement?

  /// Layout can ask at several widths before it creates or updates the live view.
  public let measureAtWidth: Measure?
  public let firstFrame: Bool
  private let builder:
    (ExactModule, [String: String], ExactNativeEvents) throws -> ExactNativeInstance

  public init<M: ExactModule>(
    for _: M.Type,
    firstFrame: Bool = false,
    measureAtWidth: Measure? = nil,
    _ make: @escaping (M, [String: String], ExactNativeEvents) throws -> ExactNativeInstance
  ) {
    self.measureAtWidth = measureAtWidth
    self.firstFrame = firstFrame || measureAtWidth != nil
    self.builder = { module, props, events in
      guard let typed = module as? M else {
        throw NSError(domain: "ExactNativeFactory", code: 1)
      }
      return try make(typed, props, events)
    }
  }

  public convenience init<M: ExactModule>(
    for type: M.Type,
    firstFrame: Bool = false,
    measureAtWidth fit:
      @escaping @MainActor (CGFloat, [String: String], MeasurementContext) throws -> Measurement?,
    _ make: @escaping (M, [String: String], ExactNativeEvents) throws -> ExactNativeInstance
  ) {
    self.init(
      for: type, firstFrame: firstFrame,
      measureAtWidth: { width, props in
        try fit(width, props, Self.measurementContext)
      }, make)
  }

  public func create(
    module: ExactModule,
    props: [String: String],
    events: ExactNativeEvents
  ) throws -> ExactNativeInstance {
    try builder(module, props, events)
  }
}

/// One provider instance per package and session.
@MainActor
open class ExactModule {
  public let context: ExactModuleContext

  public required init(context: ExactModuleContext) {
    self.context = context
  }

  open class var views: [String: ExactNativeFactory] { [:] }

  open func call(_ request: [String: Any]) throws -> [String: Any] {
    [:]
  }

  open func later(_ request: [String: Any], reply: ExactReply) {
    do {
      reply.send(try call(request))
    } catch {
      reply.fail(error.localizedDescription)
    }
  }

  open func destroy() {}
}
