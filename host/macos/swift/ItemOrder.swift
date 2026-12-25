import AppKit

/// AppKit sorts navigation order by frame. `order` moves only the frame, so read the scene's order.
@MainActor func macReadingOrder(
  _ host: SessionView?, _ sorted: [NSAccessibilityElementProtocol]?
) -> [NSAccessibilityElementProtocol]? {
  guard let sorted, sorted.count > 1, let host, let scene = host.snapshot else { return sorted }
  var places: [ObjectIdentifier: Int] = [:]
  for (place, id) in scene.all.enumerated() {
    if let view = host.views[id] { places[ObjectIdentifier(view)] = place }
  }
  // Window controls and other objects outside the scene keep their place before it.
  func place(_ element: NSAccessibilityElementProtocol) -> Int {
    guard let view = element as? NSView ?? (element as? NSCell)?.controlView else { return -1 }
    return sequence(first: view, next: \.superview).lazy
      .compactMap { places[ObjectIdentifier($0)] }.first ?? -1
  }
  return sorted.enumerated().map { (place($1), $0, $1) }
    .sorted { ($0.0, $0.1) < ($1.0, $1.1) }.map(\.2)
}
