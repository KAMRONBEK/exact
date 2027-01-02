import Foundation

/// The column owns the caption direction even when its button lays out a row.
func menuCaptionColumn(_ scene: Snapshot, _ button: UInt32, hidden: (UInt32) -> Bool) -> UInt32? {
  var column: UInt32?
  var image = false
  for id in scene.children(button) where !hidden(id) {
    switch scene.node(id)?.kind {
    case let kind? where !image && isImageSceneKind(kind):
      image = true
    case SceneKind.box.rawValue where column == nil:
      guard scene.role(id) == .none,
        let authored: ExactSceneAuthored = scene.row(id, .authored),
        authored.state & ExactSceneAuthored.vertical != 0
      else { return nil }
      column = id
    default:
      return nil
    }
  }
  guard let column else { return nil }
  let lines = scene.children(column).filter { !hidden($0) }
  guard (1...2).contains(lines.count),
    lines.allSatisfy({ scene.node($0)?.kind == SceneKind.text.rawValue })
  else { return nil }
  return column
}

/// A block stacks the two captions. An explicit row puts them in one title.
func menuLabels(_ snapshot: Snapshot, _ child: UInt32, fallback: String, hidden: (UInt32) -> Bool)
  -> (title: String, subtitle: String?)
{
  let column = menuCaptionColumn(snapshot, child, hidden: hidden)
  var texts: [String] = []
  for id in snapshot.children(column ?? child) {
    guard snapshot.node(id)?.kind == SceneKind.text.rawValue, !hidden(id) else { continue }
    let value = snapshot.text(id).trimmingCharacters(in: .whitespacesAndNewlines)
    if !value.isEmpty { texts.append(value) }
  }
  let face: ExactSceneButtonFace? = snapshot.row(child, .buttonface)
  if texts.count == 2, column != nil || (face?.flags ?? 0) & 256 == 0 {
    return (texts[0], texts[1])
  }
  return (texts.isEmpty ? fallback : texts.joined(separator: " "), nil)
}

/// The accessible name of a row without a label of its own.
func menuName(_ parts: String?...) -> String {
  parts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " ")
}
