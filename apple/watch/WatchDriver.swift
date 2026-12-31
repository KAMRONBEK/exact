// LLP 1172.016 E7. Only value snapshots cross from the live session to SwiftUI.
import CoreText
import Foundation

func watchFont(_ size: CGFloat, _ weight: UInt32) -> CTFont {
  let base = CTFontCreateUIFontForLanguage(.system, size, nil)!
  guard weight != 0 && weight != 400 else { return base }
  let weights = [-0.8, -0.6, -0.4, 0, 0.23, 0.3, 0.4, 0.56, 0.62]
  let index = min(8, max(0, (Int(weight) + 50) / 100 - 1))
  let traits = [kCTFontWeightTrait: weights[index]]
  let descriptor = CTFontDescriptorCreateWithAttributes(
    [kCTFontTraitsAttribute: traits] as CFDictionary)
  return CTFontCreateCopyWithAttributes(base, size, nil, descriptor)
}

func measureText(
  _ runs: UnsafePointer<ExactSceneMeasureRun>?, _ count: Int,
  _ paragraph: UnsafePointer<ExactSceneMeasureParagraph>?, _ bytes: UnsafePointer<UInt8>?,
  _ length: Int, _ width: Float, _ out: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  let text = NSMutableAttributedString(string: "")
  let arena = UnsafeBufferPointer(start: bytes, count: length)
  let narrow = width == 0 && width.sign == .minus
  var ascent: CGFloat = 0
  for run in UnsafeBufferPointer(start: runs, count: count) {
    let range = Int(run.text_offset)..<Int(run.text_offset + run.text_count)
    let font = watchFont(CGFloat(run.style.size), run.style.weight)
    ascent = max(ascent, CTFontGetAscent(font))
    // The session appends the language tag after U+FDD1.
    let parts = String(decoding: arena[range], as: UTF8.self).split(
      separator: Character(UnicodeScalar(0xfdd1)!), maxSplits: 1, omittingEmptySubsequences: false)
    var attributes: [NSAttributedString.Key: Any] = [.init(kCTFontAttributeName as String): font]
    if parts.count == 2 { attributes[.init(kCTLanguageAttributeName as String)] = String(parts[1]) }
    var words = String(parts[0])
    if narrow {
      words = String(words.map { $0.isWhitespace ? "\n" : $0 })
    }
    text.append(NSAttributedString(string: words, attributes: attributes))
  }
  let fit = narrow || !width.isFinite ? CGFloat.greatestFiniteMagnitude : CGFloat(width)
  let measured = CTFramesetterSuggestFrameSizeWithConstraints(
    CTFramesetterCreateWithAttributedString(text), CFRange(), nil,
    CGSize(width: fit, height: .greatestFiniteMagnitude), nil)
  let height = ceil(measured.height)
  out?.pointee = ExactSceneMetrics(
    width: Float(ceil(measured.width)), height: Float(height),
    baseline: Float(min(height, ascent)))
}

func watchProgress(_ value: UInt32) -> Double {
  min(1, Double(value) / 1_000_000)
}

struct WatchSize: Equatable, Sendable {
  let width, height, font: Float
}

enum WatchEvent: Sendable {
  case size(WatchSize)
  case press(ExactSceneTarget)
  case shown(ExactSceneAcknowledgement)
  #if WATCH_SYNC
    /// Each state that the phone sent, by name, as the phone saved it.
    case state([String: String])
  #endif
  #if WATCH_APP_CODE
    /// Compiled app code answered a call on its own thread.
    case library
  #endif
  /// A timer may be due, or the app came to the front.
  case wake
}

/// What the session asks of the watch after a turn.
struct WatchDue: Sendable {
  /// Indices into the plan's haptic kinds.
  var haptics: [UInt8] = []
  /// Milliseconds until the next timer. Infinite when none is set.
  var wait = Double.infinity
  #if WATCH_MODULES
    var requests: [WatchRequest] = []
  #endif
}

/// What the watch plays. It has no impact strengths: each kind but an outcome is a click.
enum WatchCue: Sendable {
  case click, success, notification, failure

  /// `kind` is an index into the plan's haptic kinds.
  init(kind: UInt8) {
    switch kind {
    case 7: self = .success
    case 8: self = .notification
    case 9: self = .failure
    default: self = .click
    }
  }
}

/// watchOS plays nothing while the app is inactive or in the background, so a cue waits.
@MainActor
struct WatchCues {
  private let play: @MainActor (WatchCue) -> Void
  private var waiting: [UInt8] = []
  var active = false { didSet { playWaiting() } }

  init(play: @escaping @MainActor (WatchCue) -> Void) { self.play = play }

  mutating func add(_ kinds: [UInt8]) {
    waiting += kinds
    playWaiting()
  }

  private mutating func playWaiting() {
    guard active else { return }
    for kind in waiting { play(WatchCue(kind: kind)) }
    waiting = []
  }
}

/// The Swift clock that counts the time asleep, in milliseconds.
private let start = ContinuousClock.now
func watchClock() -> Double { start.duration(to: .now) / .milliseconds(1) }

struct WatchItem: Identifiable, Sendable {
  let id: UInt32
  let frame: CGRect
  let rank: Int64
  let title, name: String
  let font: CGFloat
  let weight: UInt32
  let colour: UInt32?
  let symbol: String?
  let progress: Double?
  let target: ExactSceneTarget?
  let enabled: Bool
  let hidden: Bool
}

struct WatchFrame: Sendable {
  let items: [WatchItem]
  let ack: ExactSceneAcknowledgement
}

struct WatchRefusal: Error, CustomStringConvertible {
  let description: String
  init(_ message: String) { description = message }
}

private func string(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var length = 0
  let bytes = read(&length)
  return String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
}

#if WATCH_APP_CODE
  /// Bridges a wake from the compiled library's thread to the watch model without losing a wake
  /// that arrives during `WatchDriver.init`.
  private final class WatchWake: @unchecked Sendable {
    private let lock = NSLock()
    private var handler: (@Sendable () -> Void)?
    private var pending = false
    private var refused = false
    #if WATCH_APP_SERVICES
      var servicesDelegate: AnyObject?
    #endif

    func check() throws {
      lock.lock()
      defer { lock.unlock() }
      if refused { throw WatchRefusal("Cannot load watch.ibc. Rebuild the watch app.") }
    }

    func fire(refused: Bool) {
      lock.lock()
      self.refused = self.refused || refused
      let handler = self.handler
      if handler == nil { pending = true }
      lock.unlock()
      handler?()
    }

    func attach(_ handler: @escaping @Sendable () -> Void) {
      lock.lock()
      self.handler = handler
      let fireNow = pending
      pending = false
      lock.unlock()
      if fireNow { handler() }
    }
  }
#endif

actor WatchDriver {
  private let plan: URL
  private let measure: ExactStyledMeasure
  private let clock: @convention(c) () -> Double
  private let date: @Sendable () -> Date
  #if WATCH_APP_CODE
    private let wake = WatchWake()
  #endif
  private var session: Session?
  /// The first frame, when `size` let the driver open its session at creation.
  nonisolated let initial: WatchFrame?

  /// `date` is the device's clock. It can be corrected at any time, so the session takes it
  /// before it opens and before each turn that can run a timer.
  ///
  /// With a `size`, the session opens now, so the first frame is ready before the first layout.
  /// If that fails, the session opens on the first `.size` event and reports the error there.
  #if WATCH_APP_SERVICES
    init(
      plan: URL, measure: @escaping ExactStyledMeasure,
      clock: @escaping @convention(c) () -> Double = { watchClock() },
      date: @escaping @Sendable () -> Date = { Date() },
      size: WatchSize? = nil,
      servicesDelegate: AnyObject? = nil
    ) {
      self.plan = plan
      self.measure = measure
      self.clock = clock
      self.date = date
      self.wake.servicesDelegate = servicesDelegate
      let wake: WatchWake? = self.wake
      let opened = size.flatMap { size in
        try? Self.open(
          plan: plan, size: size, measure: measure, clock: clock, date: date, wake: wake)
      }
      session = opened?.session
      initial = opened?.frame
    }
  #else
    init(
      plan: URL, measure: @escaping ExactStyledMeasure,
      clock: @escaping @convention(c) () -> Double = { watchClock() },
      date: @escaping @Sendable () -> Date = { Date() },
      size: WatchSize? = nil
    ) {
      self.plan = plan
      self.measure = measure
      self.clock = clock
      self.date = date
      #if WATCH_APP_CODE
        let wake: WatchWake? = self.wake
      #else
        let wake: AnyObject? = nil
      #endif
      let opened = size.flatMap { size in
        try? Self.open(
          plan: plan, size: size, measure: measure, clock: clock, date: date, wake: wake)
      }
      session = opened?.session
      initial = opened?.frame
    }
  #endif

  #if WATCH_APP_CODE
    nonisolated func onWake(_ handler: @escaping @Sendable () -> Void) {
      wake.attach(handler)
    }
  #endif

  func due() -> WatchDue { session?.due() ?? WatchDue() }

  #if WATCH_MODULES
    func reply(_ reply: WatchReply) throws -> (WatchFrame?, Bool) {
      guard let session else { return (nil, false) }
      return try session.reply(reply)
    }
  #endif

  func send(_ event: WatchEvent) throws -> WatchFrame? {
    #if WATCH_APP_CODE && WATCH_IBEX
      if case .library = event { try wake.check() }
    #endif
    if let session { return try session.send(event) }
    guard case .size(let size) = event else {
      throw WatchRefusal("Supply the watch viewport before input.")
    }
    #if WATCH_APP_CODE
      let wake: WatchWake? = self.wake
    #else
      let wake: AnyObject? = nil
    #endif
    let opened = try Self.open(
      plan: plan, size: size, measure: measure, clock: clock, date: date, wake: wake)
    session = opened.session
    return opened.frame
  }

  private static func open(
    plan: URL, size: WatchSize, measure: @escaping ExactStyledMeasure,
    clock: @escaping @convention(c) () -> Double, date: @escaping @Sendable () -> Date,
    wake: AnyObject?
  ) throws -> (session: Session, frame: WatchFrame) {
    let session = try Session(
      data: Data(contentsOf: plan), size: size, measure: measure, clock: clock, date: date,
      wake: wake)
    guard let frame = try session.take() else {
      throw WatchRefusal("Missing initial scene. Supply a compiled entry with a root view.")
    }
    return (session, frame)
  }
}

private final class Session {
  #if WATCH_APP_CODE
    private var worker: UnsafeMutableRawPointer?
    #if WATCH_APP_SERVICES
      private var servicesHost: AnyObject?
    #endif
  #elseif WATCH_IBEX
    private var carrier: UnsafeMutableRawPointer?
  #endif
  #if WATCH_MODULES
    private var requests: [WatchRequest] = []
  #endif
  private let raw: UnsafeMutableRawPointer
  private let snapshot: UnsafeMutableRawPointer
  private let date: () -> Date
  private var size: WatchSize

  init(
    data: Data, size: WatchSize, measure: ExactStyledMeasure,
    clock: @escaping @convention(c) () -> Double, date: @escaping () -> Date,
    wake: AnyObject?
  ) throws {
    guard
      let handle = data.withUnsafeBytes({
        exact_session_create_styled(
          $0.bindMemory(to: UInt8.self).baseAddress, $0.count, 1,
          size.width, size.height, size.font, measure, exact_links_create_deferred())
      })
    else { throw WatchRefusal("Cannot open watch session. Check the compiled entry.") }
    raw = handle
    snapshot = exact_snapshot_create()
    self.date = date
    self.size = size
    let error = string { exact_session_error(handle, $0) }
    if !error.isEmpty { throw WatchRefusal(error) }
    #if WATCH_IBEX
      let code = try Data(contentsOf: Bundle.main.bundleURL.appendingPathComponent("watch.ibc"))
    #endif
    #if WATCH_APP_CODE
      guard let watchWake = wake as? WatchWake else {
        throw WatchRefusal("Missing watch wake target.")
      }
      let context = Unmanaged.passRetained(watchWake).toOpaque()
      func start(_ plan: UnsafeRawBufferPointer, _ input: UnsafeRawBufferPointer)
        -> UnsafeMutableRawPointer?
      {
        exact_mac_calls_start(
          plan.bindMemory(to: UInt8.self).baseAddress, plan.count,
          input.bindMemory(to: UInt8.self).baseAddress, input.count, nil, context,
          { raw, refused in
            guard let raw else { return }
            Unmanaged<WatchWake>.fromOpaque(raw).takeUnretainedValue().fire(refused: refused)
          },
          { raw in
            guard let raw else { return }
            Unmanaged<WatchWake>.fromOpaque(raw).release()
          })
      }
      #if WATCH_IBEX
        let calls = data.withUnsafeBytes { plan in code.withUnsafeBytes { start(plan, $0) } }
      #else
        let empty = UnsafeRawBufferPointer(start: nil, count: 0)
        let calls = data.withUnsafeBytes { plan in start(plan, empty) }
      #endif
      guard let calls
      else {
        throw WatchRefusal("Cannot start watch app code worker.")
      }
      #if WATCH_APP_HTTP && WATCH_IBEX
        guard installIbexHTTP(calls) != nil else {
          throw WatchRefusal("Cannot install watch HTTP sender.")
        }
      #endif
      worker = calls
      #if WATCH_APP_HTTP && !WATCH_IBEX
        guard installLibraryHTTP(calls) else {
          throw WatchRefusal("Cannot install watch HTTP pool.")
        }
      #endif
      #if WATCH_APP_SERVICES
        guard let installedServices = installLibraryServices(calls, watchWake.servicesDelegate)
        else {
          throw WatchRefusal("Cannot install watch services.")
        }
        servicesHost = installedServices
      #endif
      #if !WATCH_IBEX
        guard exact_app_libraries_install(calls, exact_app_libraries()) else {
          throw WatchRefusal("Cannot open watch app code.")
        }
      #endif
    #elseif WATCH_IBEX
      carrier = data.withUnsafeBytes { plan in
        code.withUnsafeBytes { input in
          exact_ibex_carrier_create(
            plan.bindMemory(to: UInt8.self).baseAddress, plan.count,
            input.bindMemory(to: UInt8.self).baseAddress, input.count)
        }
      }
      guard let carrier else { throw WatchRefusal("Cannot load watch.ibc.") }
      let reason = string { exact_ibex_carrier_error(carrier, $0) }
      if !reason.isEmpty { throw WatchRefusal(reason) }
    #else
      _ = wake
    #endif
    guard exact_watch_clock(raw, clock), setTime(), exact_session_open(raw, "/", 1) else {
      throw WatchRefusal(string { exact_session_error(raw, $0) })
    }
  }

  deinit {
    #if WATCH_APP_CODE
      #if WATCH_APP_SERVICES
        closeLibraryServices(servicesHost)
        servicesHost = nil
      #endif
      if let worker { exact_mac_calls_close(worker) }
    #elseif WATCH_IBEX
      exact_ibex_carrier_free(carrier)
    #endif
    exact_snapshot_free(snapshot)
    exact_session_free(raw)
  }

  private func setTime() -> Bool {
    // The first use of a time zone is slow, so the time is read last.
    let offset = Double(TimeZone.autoupdatingCurrent.secondsFromGMT(for: date())) / 60
    return exact_watch_time(raw, date().timeIntervalSince1970 * 1000, offset)
  }

  func due() -> WatchDue {
    var haptics: [UInt8] = []
    withUnsafeMutablePointer(to: &haptics) { pointer in
      exact_session_take_haptics(raw, pointer) { context, kind in
        context?.assumingMemoryBound(to: [UInt8].self).pointee.append(kind)
      }
    }
    #if WATCH_MODULES
      defer { requests.removeAll() }
      return WatchDue(haptics: haptics, wait: exact_watch_wait(raw), requests: requests)
    #else
      return WatchDue(haptics: haptics, wait: exact_watch_wait(raw))
    #endif
  }

  func send(_ event: WatchEvent) throws -> WatchFrame? {
    let accepted: Bool
    switch event {
    case .size(let next):
      guard next != size else { return nil }
      accepted = exact_session_resize(raw, next.width, next.height, next.font)
      size = next
    case .press(var target):
      guard exact_snapshot_accepts_target(snapshot, target.node, target.generation) else {
        return nil
      }
      accepted = setTime() && exact_session_press(raw, &target) && exact_session_run(raw)
    case .shown(var ack):
      accepted = exact_session_acknowledge(raw, &ack)
    #if WATCH_SYNC
      case .state(let states):
        let message = Array(states.flatMap { [$0.key, $0.value] }.joined(separator: "\0").utf8)
        // A timer that is overdue runs before the new state can stop it.
        accepted = setTime() && exact_watch_wake(raw)
        if accepted && !exact_session_receive_state(raw, message, message.count) {
          // The watch keeps its own state when it cannot read the phone's.
          NSLog("%@", string { exact_session_error(raw, $0) })
        }
    #endif
    #if WATCH_APP_CODE
      case .library:
        accepted = true
    #endif
    case .wake:
      accepted = setTime() && exact_watch_wake(raw)
    }
    guard accepted else {
      let error = string { exact_session_error(raw, $0) }
      throw WatchRefusal(error.isEmpty ? "Watch turn refused. Reopen the app." : error)
    }
    if case .press = event { return try take(activated: true) }
    return try take()
  }

  #if WATCH_MODULES
    func reply(_ reply: WatchReply) throws -> (WatchFrame?, Bool) {
      guard setTime() else { throw WatchRefusal(string { exact_session_error(raw, $0) }) }
      let (accepted, needsTake) = reply.deliver(raw)
      return (needsTake ? try take() : nil, accepted)
    }
  #endif

  #if WATCH_APP_CODE
    private func pump() throws {
      guard let worker, exact_mac_calls_pump(worker, raw) else {
        let error = string { exact_session_error(raw, $0) }
        throw WatchRefusal(error.isEmpty ? "Watch app code pump failed." : error)
      }
    }
  #endif

  func take(activated: Bool = false) throws -> WatchFrame? {
    #if WATCH_MODULES
      requests += watchRequests(raw, activated: activated)
    #endif
    #if WATCH_APP_CODE
      try pump()
      #if WATCH_MODULES
        // A reply can issue another call, which the next pump sends only after it is collected.
        requests += watchRequests(raw, activated: false)
        try pump()
      #endif
    #elseif WATCH_IBEX
      #if WATCH_MODULES
        // A reply can issue another call, which the next pump answers only after it is collected.
        var turns = 0
        while turns < 64, exact_ibex_carrier_pump_session(raw, carrier) {
          requests += watchRequests(raw, activated: false)
          turns += 1
        }
      #else
        _ = exact_ibex_carrier_pump_session(raw, carrier)
      #endif
    #endif
    guard let revision = exact_session_take(raw) else { return nil }
    defer { exact_revision_release(revision) }
    guard exact_snapshot_apply(snapshot, revision) else {
      throw WatchRefusal(string { exact_snapshot_error(snapshot, $0) })
    }
    let header = exact_snapshot_header(snapshot).pointee
    let ack = ExactSceneAcknowledgement(
      session: header.session, revision: header.revision,
      generation: header.generation)
    var count = 0
    let all = exact_snapshot_all(snapshot, &count)
    func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
      exact_snapshot_row(snapshot, table.rawValue, UInt64(id))?.assumingMemoryBound(to: T.self)
        .pointee
    }
    let common = [
      SceneTable.text, .font, .label, .authored, .textstyle, .textcolour,
      .scrollextent, .cliprect, .paintorder,
    ].reduce(UInt64(0)) { $0 | (1 << $1.rawValue) }
    #if WATCH_IMAGES
      let supported =
        common | (1 << SceneTable.imagesource.rawValue)
        | (1 << SceneTable.imagestyle.rawValue)
    #else
      let supported = common
    #endif
    var origins: [UInt32: CGPoint] = [:]
    var buttons = Set<UInt32>()
    var items = [WatchItem]()
    for id in UnsafeBufferPointer(start: all, count: count) {
      let node = exact_snapshot_node(snapshot, id).pointee
      guard exact_snapshot_node_table_mask(snapshot, id, ~supported) == 0 else {
        throw WatchRefusal(
          "Unsupported watch styling at node \(id). Check the entry with exact check ios.")
      }
      let parent = UInt32(exactly: exact_snapshot_parent(snapshot, id))
      let origin = parent.flatMap { origins[$0] } ?? .zero
      let frame = node.frame.offsetBy(dx: origin.x, dy: origin.y)
      origins[id] = frame.origin
      let title: String
      let target: ExactSceneTarget?
      var symbol: String?
      var tint: UInt32?
      var progress: Double?
      var label = id
      switch SceneKind(rawValue: node.kind) {
      case .scroll where node.flags & SceneFlag.pressable == 0:
        // A plain list shares the outer scroll view. Its children keep their layout origins.
        continue
      case .progress:
        let authored: ExactSceneAuthored? = row(id, .authored)
        progress = watchProgress(authored?.value ?? 0)
        title = ""
        target = nil
      #if WATCH_IMAGES
        case .image:
          guard let image: ExactSceneImageSource = row(id, .imagesource), image.kind == 2 else {
            throw WatchRefusal("Use a symbol: image on the watch.")
          }
          title = string {
            exact_snapshot_side_text(snapshot, SceneTable.imagesource.rawValue, UInt64(id), $0)
          }
          symbol = title
          if let style: ExactSceneImageStyle = row(id, .imagestyle), style.tint == 1 {
            tint = style.dark
          }
          target = nil
      #endif
      case .box where node.flags & SceneFlag.pressable == 0:
        continue
      case .text where node.flags & SceneFlag.pressable == 0:
        if let parent, buttons.contains(parent) { continue }
        title = string { exact_snapshot_text(snapshot, id, $0) }
        target = nil
      case .button where node.flags & SceneFlag.pressable != 0:
        // Native buttons consume their text child even when its layout box is empty.
        buttons.insert(id)
        var length = 0
        let children = exact_snapshot_children(snapshot, id, &length)
        guard length == 1, let child = children?.pointee,
          exact_snapshot_node(snapshot, child).pointee.kind == SceneKind.text.rawValue
        else { throw WatchRefusal("Use one text child for watch button \(id).") }
        label = child
        title = string { exact_snapshot_text(snapshot, child, $0) }
        target = ExactSceneTarget(revision: header.revision, node: id, generation: node.generation)
      default:
        throw WatchRefusal(
          "Unsupported watch node \(id). Check the watch entry with exact check ios.")
      }
      let name = string { exact_snapshot_name(snapshot, id, $0) }
      let font = exact_snapshot_font(snapshot, label)?.pointee.size ?? size.font
      let order: ExactScenePaintOrder? = row(id, .paintorder)
      let style: ExactSceneTextStyle? = row(label, .textstyle)
      let colour: ExactSceneTextColour? = row(label, .textcolour)
      items.append(
        WatchItem(
          id: id, frame: frame, rank: order?.rank ?? 0, title: title, name: name,
          font: CGFloat(font), weight: style?.weight ?? 0, colour: tint ?? colour?.dark,
          symbol: symbol,
          progress: progress, target: target,
          enabled: exact_snapshot_accepts_target(snapshot, id, node.generation),
          hidden: exact_snapshot_inert(snapshot, id)))
    }
    return WatchFrame(items: items, ack: ack)
  }
}

#if WATCH_APP_SERVICES
  func exactLibraryAppGroupId() -> String? {
    Bundle.main.object(forInfoDictionaryKey: "ExactAppGroup") as? String
  }

  func exactLibraryBackgroundOp(
    _ host: AnyObject?, _ action: UInt8, _ taskId: String, _ kind: String, _ source: String,
    _ earliestMs: Int64, _ reqNet: Bool, _ reqPower: Bool
  ) -> String? {
    _ = (kind, reqNet, reqPower)
    #if WATCH_APP_BACKGROUND
      guard let services = host as? ExactLibraryServicesHost else {
        return "watch services host is unavailable"
      }
      return services.watchBackgroundOp(
        action: action, taskId: taskId, source: source, earliestMs: earliestMs)
    #else
      _ = (host, action, taskId, source, earliestMs)
      return "Add `background.sync` to grants in app.json to schedule watch background work"
    #endif
  }

  #if WATCH_APP_BACKGROUND
    func exactWatchRunBackground(source: String, cancel: ExactBgCancel) -> Bool {
      let planUrl = Bundle.main.bundleURL.appendingPathComponent("watch.plan")
      let planData = (try? Data(contentsOf: planUrl)) ?? Data()
      let sourceBytes = Array(source.utf8)
      let args = Data([6, 0, 0, 0, 0])
      let libs = exact_app_libraries()
      let appGroup = exactLibraryAppGroupId()
      return exactWithAppleFolders(appGroupId: appGroup) { folders in
        planData.withUnsafeBytes { planBuf in
          sourceBytes.withUnsafeBufferPointer { srcBuf in
            args.withUnsafeBytes { argBuf in
              #if WATCH_APP_HTTP
                var hooks = ExactAppleHttpHooks(
                  open: openLibraryHTTP,
                  start: startLibraryHTTP,
                  read_next: readNextLibraryHTTP,
                  push_body: pushBodyLibraryHTTP,
                  cancel: cancelLibraryHTTP,
                  close: closeLibraryHTTP
                )
                return withUnsafePointer(to: &hooks) { httpPtr in
                  exact_library_background_run(
                    planBuf.bindMemory(to: UInt8.self).baseAddress, planBuf.count,
                    libs,
                    srcBuf.baseAddress, srcBuf.count,
                    argBuf.bindMemory(to: UInt8.self).baseAddress, argBuf.count,
                    15_000,
                    cancel.pointer,
                    folders,
                    nil, 0,
                    httpPtr,
                    nil, nil
                  ) == 0
                }
              #else
                return exact_library_background_run(
                  planBuf.bindMemory(to: UInt8.self).baseAddress, planBuf.count,
                  libs,
                  srcBuf.baseAddress, srcBuf.count,
                  argBuf.bindMemory(to: UInt8.self).baseAddress, argBuf.count,
                  15_000,
                  cancel.pointer,
                  folders,
                  nil, 0,
                  nil,
                  nil, nil
                ) == 0
              #endif
            }
          }
        }
      }
    }
  #endif
#endif

#if WATCH_MODULES
  import ExactModules

  extension WatchReply {
    fileprivate func deliver(_ raw: UnsafeMutableRawPointer) -> (accepted: Bool, needsTake: Bool) {
      switch self {
      case .sample(let ticket, let data):
        var changed = false
        let accepted = data.withUnsafeBytes {
          exact_app_modules_publish(
            raw, ticket, $0.bindMemory(to: UInt8.self).baseAddress, $0.count, &changed)
        }
        return (accepted, changed)
      case .finish(let ticket, let success, let data):
        let changed = data.withUnsafeBytes {
          exact_app_modules_reply(
            raw, ticket, success, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
        }
        return (changed, changed)
      }
    }
  }

  // The driver owns the session pointer. Only copies leave the synchronous callbacks.
  func watchRequests(_ session: UnsafeMutableRawPointer, activated: Bool) -> [WatchRequest] {
    var requests = [WatchRequest]()
    withUnsafeMutablePointer(to: &requests) { out in
      exact_app_modules_take(
        session, out, activated,
        {
          raw, ticket, sessionID, generation, owner, gesture, _, _, name, size, bytes, length in
          guard let raw, let name, let bytes else { return }
          let target = String(
            decoding: UnsafeBufferPointer(start: name, count: size), as: UTF8.self)
          let context = CallContext(
            sessionId: sessionID, generation: generation, owner: owner, requestId: ticket,
            origin: gesture ? .userGesture : .app, userActivation: gesture, foreground: gesture)
          raw.assumingMemoryBound(to: [WatchRequest].self).pointee.append(
            .start(context, target, Data(bytes: bytes, count: length)))
        },
        { raw, ticket in
          raw?.assumingMemoryBound(to: [WatchRequest].self).pointee.append(.cancel(ticket))
        })
    }
    return requests
  }
#endif
