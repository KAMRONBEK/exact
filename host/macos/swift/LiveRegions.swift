import AppKit

@MainActor struct MacLiveRegions {
  /// A hidden region has no texts yet.
  private typealias Heard = (generation: UInt32, texts: [UInt32: String]?)
  private var previous: [UInt32: Heard]?

  /// Compares the texts after a revision, or after a dialog opened or closed without one.
  mutating func applied(_ host: SessionView, _ revision: Revision? = nil) {
    guard let scene = host.snapshot else { return }
    let changes = announcements(
      host, scene, revision, listening: NSWorkspace.shared.isVoiceOverEnabled)
    for (text, priority) in changes {
      NSAccessibility.post(
        element: host.window ?? host, notification: .announcementRequested,
        userInfo: [.announcement: text, .priority: priority.rawValue])
    }
  }

  mutating func announcements(
    _ host: SessionView, _ scene: Snapshot, _ revision: Revision?, listening: Bool
  ) -> [(String, NSAccessibilityPriorityLevel)] {
    guard listening else {
      previous = nil
      return []
    }

    // A text-only revision need not repeat the role of the containing region.
    var candidates: Set<UInt32>
    if let previous, (revision?.header.whole ?? 0) == 0 {
      candidates = Set(previous.keys)
      if let revision {
        for row in revision.roles { candidates.insert(row.node) }
      }
    } else {
      candidates = Set(scene.all)
    }
    let modal = macModalDialog(host)
    var current: [UInt32: Heard] = [:]
    var changes: [(UInt32, String, NSAccessibilityPriorityLevel)] = []
    for id in candidates {
      guard let node = scene.node(id), let priority = scene.livePriority(id) else { continue }
      // The scene keeps closed dialogs and covered routes. Their regions are new once they show.
      let path = scene.path(id)
      if scene.isAccessibilityHidden(id)
        || path.contains(where: { scene.displayNone($0) || isClosedAppDialog(host, $0, scene) })
      {
        current[id] = (node.generation, nil)
        continue
      }
      let texts = scene.liveTexts(id, host)
      current[id] = (node.generation, Dictionary(uniqueKeysWithValues: texts))
      guard let previous else { continue }
      // What changes behind a modal dialog speaks once the dialog closes.
      if let modal, !path.contains(modal) {
        current[id] = previous[id] ?? (node.generation, nil)
        continue
      }
      var added = texts
      if let old = previous[id], old.generation == node.generation, let heard = old.texts {
        added = texts.filter { heard[$0.0] != $0.1 }
      } else if scene.role(id) != .alert {
        continue
      }
      guard !added.isEmpty else { continue }
      // ARIA makes an alert and a status atomic. Any other region speaks only its new texts.
      if [.alert, .status].contains(scene.role(id)) { added = texts }
      changes.append((id, added.map(\.1).joined(separator: " "), priority))
    }
    previous = current
    changes.sort { (scene.place($0.0) ?? .max) < (scene.place($1.0) ?? .max) }
    return changes.map { ($0.1, $0.2) }
  }
}

extension Snapshot {
  fileprivate func livePriority(_ id: UInt32) -> NSAccessibilityPriorityLevel? {
    guard let authored: ExactSceneAuthored = row(id, .authored) else { return nil }
    if authored.state & macLiveOffMask != 0 { return nil }
    if authored.state & macLiveAssertiveMask != 0 { return .high }
    if authored.state & macLivePoliteMask != 0 { return .medium }
    switch role(id) {
    case .alert: return .high
    case .status: return .medium
    default: return nil
    }
  }

  fileprivate func path(_ id: UInt32) -> [UInt32] {
    var path = [id]
    while let next = UInt32(exactly: parent(path[path.count - 1])) { path.append(next) }
    return path
  }

  fileprivate func liveTexts(_ id: UInt32, _ host: SessionView) -> [(UInt32, String)] {
    var pending = [id]
    var parts: [(UInt32, String)] = []
    while let child = pending.popLast() {
      guard !isAccessibilityHidden(child), !displayNone(child),
        !isClosedAppDialog(host, child, self)
      else { continue }
      guard node(child)?.kind != SceneKind.field.rawValue else { continue }
      if child != id {
        let authored: ExactSceneAuthored? = row(child, .authored)
        guard livePriority(child) == nil, (authored?.state ?? 0) & macLiveOffMask == 0 else {
          continue
        }
      }
      let part = text(child)
      if part.isEmpty {
        pending.append(contentsOf: children(child).reversed())
      } else {
        parts.append((child, part))
      }
    }
    return parts
  }
}
