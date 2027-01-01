import AppKit

@MainActor class ModelCanvasBase: NSView {
  var handle: OpaquePointer?
  func closeHandle() { handle = nil }
  func fail(_ message: String, _ reasons: [String]) {}
  func drainWorldOutputs() {}
}

func exact_world_gamepad_ready(_ handle: OpaquePointer, _ enabled: inout Bool) -> Bool {
  Canvas.borrow(handle).ready
}

// The session lends a place name until the canvas returns the request.
@MainActor final class SessionView: NSObject {
  var session: SessionView? { self }
  var snapshot: SessionView? { self }
  var views: [UInt32: NSView] = [:]
  var clips: [WorldModelClip] = []
  var address: StaticString?
  var generation: UInt32 = 7
  var reply: ((String?) -> Void)?
  func node(_ id: UInt32) -> SessionView? { id == 3 ? self : nil }
  func take() {}

  func send(then change: () -> Void = {}) async -> String? {
    await withCheckedContinuation { done in
      reply = { done.resume(returning: $0) }
      drainModelCalls()
      change()
    }
  }
}

@MainActor func takeWorldModel(
  _ host: SessionView, _ node: inout UInt32, _ generation: inout UInt32,
  _ place: inout UnsafePointer<UInt8>?, _ count: inout Int,
  _ url: inout UnsafePointer<UInt8>?, _ length: inout Int
) -> (SessionView, (String?) -> Void)? {
  defer { host.reply = nil }
  let name: StaticString = "stage"
  node = 3
  generation = 7
  place = name.utf8Start
  count = name.utf8CodeUnitCount
  url = host.address?.utf8Start
  length = host.address?.utf8CodeUnitCount ?? 0
  return host.reply.map { (host, $0) }
}

@MainActor func addWorldModelClip(
  _ request: (SessionView, (String?) -> Void), _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ seconds: Double
) {
  let name = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
  request.0.clips.append(WorldModelClip(name: name, duration: seconds))
}

@MainActor func answerWorldModel(
  _ host: SessionView?, _ request: (SessionView, (String?) -> Void), _ shown: Bool,
  _ error: UnsafePointer<UInt8>?, _ count: Int
) -> Bool {
  precondition(host === request.0 && shown == !request.0.clips.isEmpty)
  request.1(
    error.map {
      String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self)
    })
  return false
}

@MainActor func checkModelCanvas(_ configuration: URLSessionConfiguration) async {
  _ = NSApplication.shared
  let frame = NSRect(x: 0, y: 0, width: 32, height: 32)
  let window = NSWindow(contentRect: frame, styleMask: [], backing: .buffered, defer: false)
  let parent = NSView(frame: frame)
  window.contentView = parent
  let world = Canvas()
  let view = ModelCanvas(frame: frame)
  let host = SessionView()
  func refused(_ reason: String) async {
    let error = await host.send()
    precondition(error?.contains("Show the game") == true, reason)
  }

  await refused("missing node")
  host.views[3] = view
  parent.addSubview(view)
  await refused("no handle")
  view.handle = world.handle
  host.generation += 1
  await refused("stale generation")
  host.generation -= 1
  view.frame = .zero
  await refused("empty bounds")
  view.frame = frame
  for hidden in [parent, view] {
    hidden.isHidden = true
    await refused("hidden canvas")
    hidden.isHidden = false
  }

  let closed = await host.send { view.removeFromSuperview() }
  precondition(closed?.contains("closed") == true, "removal must cancel the request")
  await refused("detached view")
  parent.addSubview(view)
  world.ready = false
  let cancelled = await host.send {
    retireModelCanvas(view)
    world.ready = true
    view.drainWorldOutputs()
  }
  precondition(cancelled?.contains("closed") == true && view.window === window)
  world.ready = false
  for address: StaticString in ["http://example.org/fox.model", "https:///fox.model"] {
    host.address = address
    let error = await host.send { view.removeFromSuperview() }
    precondition(error?.contains("HTTPS") == true, error ?? "accepted an invalid URL")
    parent.addSubview(view)
  }
  host.address = nil
  let result = await withCheckedContinuation { (done: CheckedContinuation<String?, Never>) in
    var replaced = false
    host.reply = { error in replaced = error?.contains("replaced") == true }
    host.drainModelCalls()
    host.reply = { error in
      precondition(replaced)
      done.resume(returning: error)
    }
    host.drainModelCalls()
    world.ready = true
    view.drainWorldOutputs()
  }
  precondition(result == nil, result ?? "")
  view.downloads = WorldModels(configuration: configuration)
  host.address = "https://example.org/moving.model"
  let loaded = await host.send()
  precondition(
    loaded == nil
      && host.clips == [
        WorldModelClip(name: "Left", duration: 0.5),
        WorldModelClip(name: "Look up ↑", duration: 1.25),
        WorldModelClip(name: "Right", duration: 2),
      ])
  view.closeHandle()
  withExtendedLifetime((window, world)) {}
}
