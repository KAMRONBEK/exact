import Foundation

struct Panel {
  struct Key: Hashable {
    let node: UInt32
    let generation: UInt32
  }
  struct Item {
    let key: Key
    let frame: CGRect
    let title: String
    let name: String
    let size: CGFloat
    let button: Bool
    let target: ExactSceneTarget?
  }
  let items: [Item]
  let receipt: ExactSceneAcknowledgement
}

struct Refusal: Error, CustomStringConvertible {
  let description: String
}

/// One worker owns the session, its snapshot and every pointer borrowed from either.
final class Remote {
  private let session: UnsafeMutableRawPointer
  private let scene = Snapshot()
  private let font: Float

  init(plan: Data, size: CGSize, font: Float, measure: ExactMeasure) throws {
    self.font = font
    session = plan.withUnsafeBytes {
      exact_session_create(
        $0.bindMemory(to: UInt8.self).baseAddress, $0.count, 1, Float(size.width),
        Float(size.height), font, measure, nil)
    }
    try check()
  }

  deinit { exact_session_free(session) }

  private func check(_ accepted: Bool = true) throws {
    let error = stringBytes { exact_session_error(session, $0) }
    if !error.isEmpty { throw Refusal(description: error) }
    if !accepted { throw Refusal(description: "Session refused the turn") }
  }

  func press(_ target: ExactSceneTarget) throws {
    var input = target
    try check(exact_session_press(session, &input) && exact_session_run(session))
  }

  #if GAME
    func record(_ json: String) throws {
      let accepted = Array(gameSurface.utf8).withUnsafeBufferPointer { name in
        Array(json.utf8).withUnsafeBufferPointer { bytes in
          exact_session_set_surface_record(
            session, name.baseAddress, name.count, bytes.baseAddress, bytes.count)
        }
      }
      try check(accepted)
    }

    func commands() throws -> [String] {
      var result: [String] = []
      var target: UnsafePointer<UInt8>?
      var text: UnsafePointer<UInt8>?
      var targetSize = 0
      var textSize = 0
      while exact_session_take_surface_message(session, &target, &targetSize, &text, &textSize) {
        // The next read invalidates both slices.
        let name = String(
          decoding: UnsafeBufferPointer(start: target, count: targetSize), as: UTF8.self)
        guard name == gameSurface else { throw Refusal(description: "Unknown surface \(name)") }
        result.append(
          String(decoding: UnsafeBufferPointer(start: text, count: textSize), as: UTF8.self))
      }
      return result
    }
  #endif

  func presented(_ receipt: ExactSceneAcknowledgement) throws {
    var ack = receipt
    try check(exact_session_acknowledge(session, &ack))
  }

  func take() throws -> Panel? {
    guard let raw = exact_session_take(session) else {
      try check()
      return nil
    }
    let revision = Revision(raw)
    try scene.apply(revision)
    let header = scene.header
    var items: [Panel.Item] = []
    visible: for id in scene.order {
      guard let node = scene.node(id) else { throw Refusal(description: "Missing scene node") }
      let kind = SceneKind(rawValue: node.kind)
      #if GAME
        if kind == .canvas { continue }
      #endif
      if kind == .box { continue }
      let button = kind == .button || kind == .pressable
      guard kind == .text || button else {
        throw Refusal(
          description:
            "Unsupported \(kind.map { String(describing: $0) } ?? "node"). Use text and buttons in the HUD."
        )
      }
      var frame = node.frame
      var parent = scene.parent(id)
      while parent >= 0 {
        guard let ancestor = scene.node(parent) else {
          throw Refusal(description: "Missing parent in snapshot")
        }
        if ancestor.kind == SceneKind.button.rawValue
          || ancestor.kind == SceneKind.pressable.rawValue
        {
          continue visible
        }
        frame = frame.offsetBy(dx: CGFloat(ancestor.x), dy: CGFloat(ancestor.y))
        parent = scene.parent(ancestor.node)
      }
      let text = scene.subtree([id]).map { scene.text($0) }.filter { !$0.isEmpty }
      let enabled = button && scene.acceptsTarget(id, generation: node.generation)
      items.append(
        Panel.Item(
          key: Panel.Key(node: id, generation: node.generation), frame: frame,
          title: text.joined(separator: " "), name: scene.name(id),
          size: CGFloat(scene.font(id) ?? font), button: button,
          target: enabled
            ? ExactSceneTarget(revision: header.revision, node: id, generation: node.generation)
            : nil))
    }
    return Panel(
      items: items,
      receipt: ExactSceneAcknowledgement(
        session: header.session, revision: header.revision, generation: header.generation))
  }
}
