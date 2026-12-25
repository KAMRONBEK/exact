import AppKit

/// Each window suggests where VoiceOver starts once, from the first scene it shows as the key
/// window (LLP 1172.015 E3).
@MainActor struct MacDefaultFocus {
  private var offered = false

  mutating func offer(_ host: SessionView) {
    guard !offered, host.isWindowKey, let scene = host.snapshot, scene.header.revision != 0
    else { return }
    offered = true
    // AppKit reports the new key window and its first responder in this turn. The suggestion
    // has to follow them.
    DispatchQueue.main.async { [weak host] in
      guard let host, let window = host.window, let element = Self.element(host, window)
      else { return }
      NSAccessibility.post(
        element: window, notification: .layoutChanged, userInfo: [.uiElements: [element]])
    }
  }

  static func element(_ host: SessionView, _ window: NSWindow) -> Any? {
    guard let scene = host.snapshot else { return nil }
    let marked = scene.all.filter { id in
      let authored: ExactSceneAuthored? = scene.row(id, .authored)
      return authored.map { $0.state & macDefaultFocusMask != 0 } == true
    }
    var pending = marked.sorted { (scene.place($0) ?? .max) > (scene.place($1) ?? .max) }
    while let id = pending.popLast() {
      guard !scene.isAccessibilityHidden(id) else { continue }
      guard let view = host.views[id] else {
        // A box that draws nothing has no view. Its content can still take the suggestion.
        pending.append(contentsOf: scene.children(id).reversed())
        continue
      }
      guard view.window === window, !view.isHiddenOrHasHiddenAncestor else { continue }
      if let element = NSAccessibility.unignoredChildren(from: [view]).first { return element }
    }
    return nil
  }
}
