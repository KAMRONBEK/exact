import UIKit

extension SessionView {
  func controlFocusChanged(_ context: UIFocusUpdateContext, in environment: UIView, pairs: Bool) {
    guard let scene = snapshot else { return }
    func control(_ item: (any UIFocusItem)?) -> UIControl? {
      guard let view = item as? UIControl, let id = UInt32(exactly: view.tag),
        views[id] === view, scene.controlStop(id) != nil
      else { return nil }
      return view
    }
    let previous = control(context.previouslyFocusedItem)
    let next = control(context.nextFocusedItem)
    // UIKit calls every enclosing focus environment. Let the nearest one on the
    // destination side report both ends, including a move between presentations.
    guard previous !== next, let owner = next ?? previous,
      sequence(first: owner as UIView, next: \.superview)
        .first(where: { $0 is any ControlEnvironment }) === environment
    else { return }

    let from = previous.flatMap { scene.nativeTarget(UInt32($0.tag)) }
    let to = next.flatMap { scene.nativeTarget(UInt32($0.tag)) }
    func send(_ target: NativeTarget, _ event: SceneNativeEvent, _ other: NativeTarget?) {
      let id = target.target.node
      let flag = event == .focus ? SceneFlag.fieldFocus : SceneFlag.fieldBlur
      let heard = (scene.node(id)?.flags ?? 0) & flag != 0
      if pairFocus(self, id, heard ? target : nil, event) { return }
      guard heard else { return }
      if pairs, let other = other?.target {
        nativeInput(target, event, value: "\(other.node) \(other.generation)")
      } else {
        nativeInput(target, event)
      }
    }
    if let from { send(from, .blur, to) }
    if let to { send(to, .focus, from) }
  }
}

@inline(__always)
private func pairFocus<T>(_: T, _: UInt32, _: NativeTarget?, _: SceneNativeEvent) -> Bool { false }
