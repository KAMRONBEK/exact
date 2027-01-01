#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

/// Only a game in a product with model sends owns a download controller.
@MainActor final class ModelCanvas: ModelCanvasBase {
  var downloads: WorldModels?
  private var waiting: [(place: String, url: URL?, answer: WorldModels.Answer)] = []

  fileprivate func cancelModels() {
    downloads?.close()
    downloads = nil
    let pending = waiting
    waiting.removeAll()
    for request in pending { request.answer(false, [], "The canvas closed.") }
  }

  // Mount returns a handle before the frame thread installs the game's places.
  // The input readiness wake also announces that installation.
  private func ready(_ handle: OpaquePointer) -> Bool {
    var enabled = false
    return exact_world_gamepad_ready(handle, &enabled)
  }

  override func drainWorldOutputs() {
    super.drainWorldOutputs()
    guard let handle else { return cancelModels() }
    guard let downloads, !waiting.isEmpty, ready(handle) else { return }
    let pending = waiting
    waiting.removeAll()
    for request in pending {
      downloads.sendWithClips(
        handle, place: request.place, url: request.url, answer: request.answer)
    }
  }

  #if os(macOS)
    override func viewDidMoveToWindow() {
      if window == nil { cancelModels() }
      super.viewDidMoveToWindow()
    }

    override func closeHandle() {
      cancelModels()
      super.closeHandle()
    }

    override func fail(_ message: String, _ reasons: [String] = []) {
      cancelModels()
      super.fail(message, reasons)
    }
  #else
    override func didMoveToWindow() {
      if window == nil { cancelModels() }
      super.didMoveToWindow()
    }
  #endif

  fileprivate func sendModel(
    _ place: String, _ address: String?, _ answer: @escaping WorldModels.Answer
  ) {
    guard let handle, window != nil, !bounds.isEmpty else {
      return answer(false, [], "Show the game before changing a model.")
    }
    var view = superview
    while let parent = view {
      if parent.isHidden { return answer(false, [], "Show the game before changing a model.") }
      view = parent.superview
    }
    let url = address.flatMap { URL(string: $0) }
    guard address == nil || url.map(WorldModels.accepts) == true else {
      return answer(false, [], "Use an HTTPS address for the model.")
    }
    let controller = downloads ?? WorldModels()
    downloads = controller
    if waiting.isEmpty && ready(handle) {
      return controller.sendWithClips(handle, place: place, url: url, answer: answer)
    }
    if let index = waiting.firstIndex(where: { $0.place == place }) {
      waiting.remove(at: index).answer(false, [], "Another request replaced this model.")
    }
    guard waiting.count < WorldModels.placeLimit else {
      return answer(false, [], "Wait for a model request to finish before starting another place.")
    }
    waiting.append((place, url, answer))
  }
}

// UIKit can retain a departing view in the window until a pop finishes.
@MainActor func retireModelCanvas(_ view: AnyObject) {
  (view as? ModelCanvas)?.cancelModels()
}

extension SessionView {
  func drainModelCalls() {
    guard let session else { return }
    var node: UInt32 = 0
    var generation: UInt32 = 0
    var place: UnsafePointer<UInt8>?
    var url: UnsafePointer<UInt8>?
    var count = 0
    var length = 0
    while let request = takeWorldModel(session, &node, &generation, &place, &count, &url, &length) {
      // Removal or replacement can answer synchronously during a scene apply.
      let finish: WorldModels.Answer = { [weak self] shown, clips, error in
        DispatchQueue.main.async { [weak self] in
          let live = self?.session == session ? session : nil
          for clip in clips {
            Array(clip.name.utf8).withUnsafeBufferPointer {
              addWorldModelClip(request, $0.baseAddress, $0.count, clip.duration)
            }
          }
          let bytes = Array((error ?? "").utf8)
          let changed = bytes.withUnsafeBufferPointer {
            answerWorldModel(live, request, shown, error == nil ? nil : $0.baseAddress, $0.count)
          }
          if changed { self?.take() }
        }
      }
      guard let place, let world = views[node] as? ModelCanvas, !world.isHidden,
        snapshot?.node(node)?.generation == generation
      else {
        finish(false, [], "Show the game before changing a model.")
        continue
      }
      let name = String(decoding: UnsafeBufferPointer(start: place, count: count), as: UTF8.self)
      let address = url.map {
        String(decoding: UnsafeBufferPointer(start: $0, count: length), as: UTF8.self)
      }
      world.sendModel(name, address, finish)
    }
  }
}
