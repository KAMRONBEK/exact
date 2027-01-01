import AppKit
import Foundation
import ScreenCaptureKit

/// A development listener accepts either session records or window exercises. An attached
/// session cannot run exercise commands such as opening a URL or closing the app.
final class MacControlServer {
  private weak var host: SessionView?
  private let socketPath: String
  private let ioQueue = DispatchQueue(label: "exact.macos.control.io", qos: .userInitiated)
  private var acceptSource: DispatchSourceRead?
  private(set) var trace: MacControlTrace?

  private let attached: Bool
  private weak var inspected: SessionView?

  init(socketPath: String, host: SessionView, attached: Bool = false) {
    self.attached = attached
    self.socketPath = socketPath
    self.host = host
  }

  deinit {
    unlisten()
  }

  private func setOption<T>(_ fd: Int32, _ key: Int32, _ value: T) {
    withUnsafeBytes(of: value) { bytes in
      _ = setsockopt(fd, SOL_SOCKET, key, bytes.baseAddress, socklen_t(bytes.count))
    }
  }

  func start() {
    unlink(socketPath)
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { return }
    func fail(_ message: String) {
      fputs("exact-macos control server: \(message)\n", stderr)
      close(fd)
    }
    setOption(fd, SO_NOSIGPIPE, Int32(1))
    let flags = fcntl(fd, F_GETFL, 0)
    if flags >= 0 { _ = fcntl(fd, F_SETFL, flags | O_NONBLOCK) }
    var addr = sockaddr_un()
    addr.sun_family = sa_family_t(AF_UNIX)
    let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
    let length = socketPath.utf8.count
    guard length < maxLen else {
      return fail(
        "socket path length \(length) exceeds sun_path limit \(maxLen - 1): \(socketPath)")
    }
    withUnsafeMutableBytes(of: &addr.sun_path) { $0.copyBytes(from: socketPath.utf8) }
    let len = socklen_t(MemoryLayout<sockaddr_un>.size)
    let bound = withUnsafePointer(to: &addr) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.bind(fd, $0, len) }
    }
    guard bound == 0, listen(fd, 8) == 0 else {
      return fail("bind/listen failed for \(socketPath): errno=\(errno)")
    }
    let src = DispatchSource.makeReadSource(fileDescriptor: fd, queue: ioQueue)
    src.setEventHandler { [weak self] in self?.acceptClient(fd) }
    src.setCancelHandler { close(fd) }
    acceptSource = src
    src.resume()
  }

  @MainActor func stop() {
    _ = try? trace?.finish()
    trace = nil
    unlisten()
  }

  private func unlisten() {
    acceptSource?.cancel()
    acceptSource = nil
    unlink(socketPath)
  }

  private func acceptClient(_ fd: Int32) {
    while case let clientFd = accept(fd, nil, nil), clientFd >= 0 {
      // On macOS/BSD, `accept()` inherits `O_NONBLOCK` from the listening socket. Clear it so off-main
      // blocking reads honor `SO_RCVTIMEO` instead of failing immediately with `EAGAIN` (`Wave 5d Bug #1`).
      let cflags = fcntl(clientFd, F_GETFL, 0)
      if cflags >= 0 && (cflags & O_NONBLOCK) != 0 {
        _ = fcntl(clientFd, F_SETFL, cflags & ~O_NONBLOCK)
      }
      setOption(clientFd, SO_NOSIGPIPE, Int32(1))
      let timeout = timeval(tv_sec: 5, tv_usec: 0)
      setOption(clientFd, SO_RCVTIMEO, timeout)
      setOption(clientFd, SO_SNDTIMEO, timeout)
      handleClientOffMain(clientFd)
    }
  }

  private static func retryInterrupted(_ operation: () -> Int) -> Int {
    var count: Int
    repeat {
      count = operation()
    } while count < 0 && errno == EINTR
    return count
  }

  private func handleClientOffMain(_ clientFd: Int32) {
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      // Perform blocking socket reads off `.main` and off the accept queue so a slow client never
      // stalls the AppKit run loop or other clients.
      var requestBytes = Data()
      var buf = [UInt8](repeating: 0, count: 8_192)
      while requestBytes.count < 65_536 {
        let limit = min(buf.count, 65_536 - requestBytes.count)
        let n = Self.retryInterrupted { read(clientFd, &buf, limit) }
        guard n > 0 else { break }
        requestBytes.append(contentsOf: buf[..<n])
        if buf[..<n].contains(0x0A) { break }
      }
      // Frame NDJSON at the first newline so pipelined clients parse cleanly.
      let end = requestBytes.firstIndex(of: 0x0A) ?? requestBytes.endIndex
      let raw = try? JSONSerialization.jsonObject(
        with: requestBytes[..<end], options: .fragmentsAllowed)
      let parsed = raw as? Message ?? (raw as? String).map { [$0: true] }
      guard let self else {
        return Self.writeReplyAndClose(clientFd, reply: Self.failure("host closed"))
      }
      DispatchQueue.main.async {
        self.enqueue {
          let reply = await self.handleRequest(parsed)
          await withCheckedContinuation { done in
            DispatchQueue.global(qos: .userInitiated).async {
              Self.writeReplyAndClose(clientFd, reply: reply)
              done.resume()
            }
          }
        }
      }
    }
  }

  private static func writeReplyAndClose(_ clientFd: Int32, reply: Message) {
    defer { close(clientFd) }
    guard var out = try? JSONSerialization.data(withJSONObject: reply, options: [.sortedKeys])
    else { return }
    out.append(0x0A)
    out.withUnsafeBytes { ptr in
      guard let base = ptr.baseAddress else { return }
      var written = 0
      while written < ptr.count {
        let n = retryInterrupted { write(clientFd, base + written, ptr.count - written) }
        guard n > 0 else { break }
        written += n
      }
    }
  }

  private typealias Message = [String: Any]

  private static func failure(_ reason: String) -> Message {
    ["ok": false, "error": reason]
  }

  /// The rectangle in the window or sheet that shows the element, from its top left corner. A
  /// scroll view adds its position and extent.
  @MainActor
  private static func layout(
    of id: UInt32, named name: String, in host: SessionView, _ scene: Snapshot
  ) -> Message {
    // The toolbar shows a header's search field in a view of its own.
    let own = host.views[id] ?? appSearchField(host, id)
    var (view, frame) = (own ?? host, own?.bounds ?? .zero)
    if own == nil {
      // A box that draws nothing has no view.
      let place = host.placement(id, in: scene)
      (view, frame) = (
        place.parent, place.grid.snapRect(place.frame, origin: place.origin, in: place.parent)
      )
    }
    let root = view.window === host.window ? host : view.window?.contentView ?? host
    root.layoutSubtreeIfNeeded()
    frame = view.convert(frame, to: root)
    if !root.isFlipped { frame.origin.y = root.bounds.height - frame.maxY }
    var node: Message = [
      "testId": name, "x": frame.minX, "y": frame.minY, "width": frame.width,
      "height": frame.height,
      "hidden": view.isHiddenOrHasHiddenAncestor
        || own == nil && (scene.displayNone(id) || macScaleCollapsed(scene, id)),
    ]
    guard let clip = (own as? NSScrollView)?.contentView else { return node }
    node["offsetX"] = clip.bounds.minX + clip.contentInsets.left
    node["offsetY"] = clip.bounds.minY + clip.contentInsets.top - clip.documentRect.minY
    node["contentWidth"] = clip.documentRect.width
    node["contentHeight"] = clip.documentRect.height
    node["viewportWidth"] = clip.bounds.width
    node["viewportHeight"] = clip.bounds.height
    return node
  }

  @MainActor
  private func trace(
    _ action: String?, _ directory: String?, _ width: Double?, _ host: SessionView
  ) -> Message {
    switch action {
    case "start":
      guard trace == nil else { return Self.failure("a trace is running") }
      guard let directory, directory.hasPrefix("/")
      else { return Self.failure("dir must be absolute") }
      guard let width = width.flatMap(Int.init(exactly:)), (16...3_840).contains(width)
      else { return Self.failure("width must be a whole number from 16 to 3840") }
      do {
        let trace = try MacControlTrace(
          host, directory: URL(fileURLWithPath: directory), width: width)
        self.trace = trace
        return ["ok": true, "width": trace.width, "height": trace.height]
      } catch {
        return Self.failure("cannot write a trace to \(directory)")
      }
    case "stop":
      guard let trace else { return Self.failure("no trace is running") }
      self.trace = nil
      do {
        let (frames, dropped) = try trace.finish()
        return ["ok": true, "frames": frames, "dropped": dropped]
      } catch {
        return Self.failure("cannot finish the trace")
      }
    default:
      return Self.failure("action must be start or stop")
    }
  }

  @MainActor private var lastRequest: Task<Void, Never>?

  @MainActor
  private func enqueue(_ request: @escaping @MainActor () async -> Void) {
    lastRequest = Task { [lastRequest] in
      await lastRequest?.value
      await request()
    }
  }

  @MainActor
  private func windowSnapshot(_ host: SessionView, to url: URL) async -> Message {
    guard let window = host.window, window.isVisible, !window.isMiniaturized,
      let id = CGWindowID(exactly: window.windowNumber), id != 0
    else { return Self.failure("show the window before taking a window snapshot") }

    window.layoutIfNeeded()
    window.displayIfNeeded()
    CATransaction.flush()
    let frame = window.frame
    let image: CGImage
    do {
      let content: SCShareableContent
      if #available(macOS 14.4, *) {
        content = try await SCShareableContent.currentProcess
      } else {
        content = try await SCShareableContent.excludingDesktopWindows(
          true, onScreenWindowsOnly: true)
      }
      guard let target = content.windows.first(where: { $0.windowID == id }) else {
        return Self.failure("bring the window onscreen and retry the window snapshot")
      }
      let filter = SCContentFilter(desktopIndependentWindow: target)
      let config = SCStreamConfiguration()
      let scale = CGFloat(filter.pointPixelScale)
      config.width = max(1, Int((filter.contentRect.width * scale).rounded()))
      config.height = max(1, Int((filter.contentRect.height * scale).rounded()))
      config.showsCursor = false
      config.ignoreShadowsSingleWindow = true
      if #available(macOS 14.2, *) { config.includeChildWindows = false }
      image = try await SCScreenshotManager.captureImage(
        contentFilter: filter, configuration: config)
    } catch {
      return Self.failure(
        "cannot capture the window: \(error.localizedDescription). Show the window on an unlocked display and retry."
      )
    }
    guard host.window === window, window.windowNumber == id, window.isVisible,
      !window.isMiniaturized, window.frame == frame
    else {
      return Self.failure("the window changed during capture, retry the window snapshot")
    }
    do {
      guard let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
      else { return Self.failure("cannot encode the window as PNG") }
      try data.write(to: url, options: .atomic)
    } catch {
      return Self.failure("cannot write a picture to \(url.path)")
    }
    return ["ok": true, "path": url.path, "images_pending": macImagesPending(host)]
  }

  @MainActor
  private func handleRequest(_ request: Message?) async -> Message {
    guard let cmd = request else { return Self.failure("invalid request") }
    if let host, let answer = previewRequest(host, cmd) {
      inspected = nil
      return answer
    }
    if attached { return sessionRecord(cmd) }
    guard let host else { return Self.failure("host closed") }
    func currentURL() -> String { host.session.map { queryAppSessionURL($0) } ?? "/" }
    func show(_ ok: Bool) -> Message {
      let url = currentURL()
      let texts =
        host.snapshot.map { scene in
          scene.all.compactMap { id in
            let text = scene.text(id)
            return text.isEmpty || host.inClosedDialog(id) ? nil : text
          }
        } ?? []
      return [
        "ok": ok,
        "url": url,
        "revision": host.snapshot?.header.revision ?? 0,
        "view_count": host.views.count,
        "texts": texts,
      ]
    }

    func open(_ url: String) -> Message {
      guard let session = host.session else { return Self.failure("session not ready") }
      let ok = Array(url.utf8).withUnsafeBufferPointer {
        exact_session_open(session, $0.baseAddress, $0.count)
      }
      if ok { host.take() }
      return show(ok)
    }
    /// JSONSerialization also bridges a Boolean to NSNumber.
    func number(_ key: String) -> Double? {
      guard let value = cmd[key] as? NSNumber, CFGetTypeID(value) != CFBooleanGetTypeID(),
        value.doubleValue.isFinite
      else { return nil }
      return value.doubleValue
    }
    let testId = cmd["testId"] as? String
    func target() -> UInt32? { testId.flatMap { host.stepTarget($0).id } }
    func control() -> NSView? { target().flatMap { host.views[$0] } }
    func missing(_ kind: String) -> Message {
      let refusal = testId.map { host.stepTarget($0).refusal } ?? ""
      return Self.failure(refusal.isEmpty ? "unknown \(kind) testId" : refusal)
    }
    let op = cmd["op"] as? String ?? ""
    switch op {
    case "ping":
      return ["ok": true, "host": "macos"]
    case "open":
      return open(cmd["url"] as? String ?? "/")
    case "show":
      return show(true)
    case "press":
      guard let id = target() else { return missing("element") }
      return show(host.performAccessiblePress(id))
    case "type":
      guard let value = cmd["text"] as? String, let id = target()
      else { return missing("field") }
      return show(host.postScriptText(id, value))
    case "scroll":
      guard let id = target() else { return missing("scroll") }
      // `offset` and `y` name a position. `deltaY` is a distance from the current one, as in a
      // wheel event.
      let keys = ["deltaY", "offset", "y"].filter { cmd[$0] != nil }
      guard keys.count < 2 else { return Self.failure("give only one of deltaY, offset and y") }
      let key = keys.first ?? "offset"
      guard let value = cmd[key] == nil ? 0 : number(key)
      else { return Self.failure("\(key) must be a number") }
      guard cmd["settle"] == nil || cmd["settle"] is Bool
      else { return Self.failure("settle must be true or false") }
      let commits = trace?.commits
      let ok = scriptAppScroll(host, id, value, relative: key == "deltaY")
      if ok, cmd["settle"] as? Bool != false { _ = scriptAppScrollSettle(host, id) }
      // A scroll that mounts no rows commits nothing, but the window shows another picture.
      if ok, trace?.commits == commits { trace?.record(host) }
      return show(ok)
    case "resize":
      guard let width = number("width"), let height = number("height"),
        (1...16_384).contains(width), (1...16_384).contains(height)
      else { return Self.failure("width and height must be numbers from 1 to 16384") }
      guard let window = host.window else { return Self.failure("host closed") }
      let zoom = host.pageZoom.factor
      let size = NSSize(width: width * zoom, height: height * zoom)
      window.setContentSize(size.atLeast(window.contentMinSize))
      host.layoutSubtreeIfNeeded()
      return ["ok": true, "width": host.bounds.width, "height": host.bounds.height]
    case "layout":
      guard cmd["testId"] == nil || testId != nil
      else { return Self.failure("testId must be a string") }
      guard let scene = host.snapshot else { return Self.failure("session not ready") }
      host.layoutSubtreeIfNeeded()
      let nodes = scene.all.compactMap { id -> Message? in
        guard let name = host.testIds[id], testId == nil || testId == name else { return nil }
        return Self.layout(of: id, named: name, in: host, scene)
      }
      guard testId == nil || !nodes.isEmpty else { return Self.failure("unknown testId") }
      return ["ok": true, "width": host.bounds.width, "height": host.bounds.height, "nodes": nodes]
    case "metrics":
      return host.probeMetrics().merging(["ok": true]) { $1 }
    case "snapshot":
      guard let path = cmd["path"] as? String, path.hasPrefix("/")
      else { return Self.failure("path must be absolute") }
      if let scope = cmd["scope"] {
        switch scope as? String {
        case "window": return await windowSnapshot(host, to: URL(fileURLWithPath: path))
        case "page": break
        default: return Self.failure("scope must be page or window")
        }
      }
      do {
        try await host.captureControlPage(to: URL(fileURLWithPath: path))
      } catch is SessionView.MissingWorldFrame {
        return Self.failure("a Metal world has not drawn a frame at this size yet")
      } catch {
        return Self.failure("cannot write a picture to \(path)")
      }
      return ["ok": true, "path": path, "images_pending": macImagesPending(host)]
    case "trace":
      return trace(
        cmd["action"] as? String, cmd["dir"] as? String,
        cmd["width"] == nil ? 720 : number("width"), host)
    case "url":
      if let url = cmd["url"] as? String, !url.isEmpty, host.session != nil { return open(url) }
      return ["ok": true, "url": currentURL()]
    case "key":
      let chars = (cmd["key"] as? String) ?? (cmd["chars"] as? String) ?? ""
      let code = UInt16((cmd["keyCode"] as? NSNumber)?.intValue ?? 0)
      guard !chars.isEmpty || code != 0 else { return Self.failure("invalid key") }
      return show(host.pressScriptKey(chars, code))
    case "submit":
      guard let id = target() else { return missing("field") }
      return show(deliverAppFieldSubmit(host, id))
    case "contextmenu":
      guard let id = target(), let v = mountedMacView(host, id) else { return missing("element") }
      let pt = v.convert(NSPoint(x: v.bounds.midX, y: v.bounds.midY), to: host)
      var res = show(host.triggerContextMenu(for: id, at: pt))
      res["items"] = host.lastContextMenuItems.map(\.title)
      return res
    case "select":
      guard let value = cmd["value"] as? String, let v = control()
      else { return missing("select") }
      return show(scriptMacSelectControl(v, value))
    case "toggle":
      guard let v = control() else { return missing("control") }
      return show(scriptMacToggleControl(v))
    case "range":
      let value =
        (cmd["value"] as? String) ?? (cmd["value"] as? NSNumber).map { String($0.doubleValue) }
      guard let value, let v = control() else { return missing("range") }
      return show(scriptMacRangeControl(v, value))
    case "back":
      return show(host.performNavigationBack())
    case "close":
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { NSApp.terminate(nil) }
      return ["ok": true]
    default:
      return Self.failure("unknown op \(op)")
    }
  }
}

@inline(__always) private func previewSites(_: some NSView) -> URL? { nil }
@MainActor @discardableResult
func loadMacSites(_ view: SessionView, _ session: UnsafeMutableRawPointer) -> Bool {
  guard let url = previewSites(view) ?? Bundle.main.url(forResource: "app", withExtension: "sites"),
    let data = try? Data(contentsOf: url)
  else { return false }
  return installMacSites(session, data)
}

@inline(__always) private func previewRequest(_: some NSView, _: [String: Any]) -> [String: Any]? {
  nil
}

extension MacControlServer {
  @MainActor private func sessionRecord(_ record: Message) -> Message {
    guard let window = host?.commandWindow,
      let view = window.sessionView, let scene = view.snapshot, let session = view.session
    else { return Self.failure("No app window is ready. Open a window and try again.") }
    func answer(_ result: Any) -> Message {
      let revision = view.snapshot?.header.revision ?? scene.header.revision
      return [
        "active": NSApp.isActive, "at": ["applied": revision, "presented": revision],
        "result": ["Ok": result],
      ]
    }
    func read(_ query: Message) -> Message? {
      guard let data = try? JSONSerialization.data(withJSONObject: query) else { return nil }
      let result = readMacSession(session, Array(data))
      return try? JSONSerialization.jsonObject(with: Data(result.utf8)) as? Message
    }
    if let name = record["texts"] as? String {
      let target = name.isEmpty ? nil : view.stepTarget(name).id
      var texts = [String]()
      if name.isEmpty { texts.append("Window \(window.windowNumber) · \(window.title)") }
      if name.isEmpty || target != nil {
        for id in target.map({ scene.subtree([$0]) }) ?? scene.all {
          guard view.reach(id) < 2, view.views[id]?.isHiddenOrHasHiddenAncestor != true
          else { continue }
          let control = view.views[id]
          let text: String
          if control is NSSecureTextField {
            text = "•••"
          } else if let field = control as? NSTextField {
            text = field.currentEditor()?.string ?? field.stringValue
          } else if let area = (control as? NSScrollView)?.documentView as? NSTextView {
            text = area.string
          } else {
            text = scene.text(id)
          }
          if !text.isEmpty || id == target { texts.append(text) }
        }
      }
      var reply = answer(["texts": texts])
      reply["platformTexts"] = texts
      return reply
    }
    if let name = record["inspect"] as? String {
      guard let id = view.stepTarget(name).id else {
        return Self.failure("No mounted node named \(name)")
      }
      if inspected !== view {
        guard loadMacSites(view, session) else {
          return Self.failure("This build has no development source table.")
        }
        inspected = view
      }
      guard let site = read(["site": id, "full": true]), site["site"] != nil
      else { return Self.failure("No source for \(name) in this build.") }
      return answer(["inspected": site])
    }
    if let style = record["style"] as? Message, let name = style["test_id"] as? String,
      let id = view.stepTarget(name).id
    {
      var value: Any = NSNull()
      if style["property"] as? String == "text_color", let (light, dark) = scene.textInk(id) {
        let appearance = view.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua])
        value = String(format: "#%08x", appearance == .darkAqua ? dark : light)
      }
      var reply = answer(["style": value])
      reply["platformStyle"] = value
      return reply
    }
    if record["requests"] != nil {
      guard let work = read(["outstanding": true])?["requests"] else {
        return Self.failure("This build cannot read pending requests.")
      }
      return answer(["requests": work])
    }
    if record["cancelled"] != nil { return answer(["cancelled": []]) }
    if record["url"] != nil { return answer(["url": queryAppSessionURL(session)]) }
    if record["revisions"] != nil { return answer("revisions") }
    let typing = record["type"] as? Message
    guard let name = record["press"] as? String ?? typing?["test_id"] as? String,
      let id = view.stepTarget(name).id, view.reach(id) == 0,
      let control = view.views[id], !control.isHiddenOrHasHiddenAncestor,
      window.attachedSheet == nil
    else { return Self.failure("Give the test id of an available control in this window.") }
    if let text = typing?["text"] as? String {
      guard let node = scene.node(id), view.acceptsMacEditor(node, scene),
        macFieldAllowsEditing(node.flags), macFieldHasReader(node.flags)
      else { return Self.failure("Give the id of an editable field that handles text.") }
      let editor: NSTextView?
      if let field = control as? NSTextField, field.isEnabled && field.isEditable {
        if field.currentEditor() == nil { _ = window.makeFirstResponder(field) }
        editor = field.currentEditor() as? NSTextView
      } else {
        editor = (control as? NSScrollView)?.documentView as? NSTextView
      }
      guard let editor, editor.isEditable, !editor.hasMarkedText() else {
        return Self.failure(
          "AppKit needs the key window and an editable field with no marked text.")
      }
      editor.insertText(
        text, replacementRange: NSRange(location: 0, length: editor.string.utf16.count))
      let field = control as? NSTextField
      let retained = field?.currentEditor()?.string ?? field?.stringValue ?? editor.string
      guard retained == text else {
        let count = retained.count
        return Self.failure("The field holds \(count) character\(count == 1 ? "" : "s").")
      }
    } else if !view.performAccessiblePress(id) {
      return Self.failure("AppKit could not press \(name).")
    }
    return answer(["input": ["verdict": "Accepted", "through": "platform"]])
  }
}
