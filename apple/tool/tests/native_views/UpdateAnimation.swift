import UIKit

let exactModule: ExactModule.Type = MotionModule.self

final class MotionModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      "motion-panel": ExactNativeFactory(for: MotionModule.self) { module, props, events in
        let panel = MotionPanel(module.context, events)
        try panel.setProps(props)
        return panel
      }
    ]
  }
}

/// Moves two squares when its prop changes, and records the animation setting it runs under.
final class MotionPanel: ExactNativeInstance {
  private final class Surface: UIView {
    var resized: [Bool] = []
    override var frame: CGRect { didSet { note(oldValue.size) } }
    override var bounds: CGRect { didSet { note(oldValue.size) } }
    private func note(_ old: CGSize) {
      if window != nil, old != bounds.size { resized.append(UIView.areAnimationsEnabled) }
    }
  }

  private let surface = Surface()
  private let squares = [UIView(), UIView()]
  private var updates: [Bool] = []
  private var ticket: ExactTicket?
  private var step = 0
  private var target: CGFloat = 0
  override var view: UIView { surface }

  init(_ context: ExactModuleContext, _ events: ExactNativeEvents) {
    super.init(events: events)
    for square in squares {
      square.frame.size = CGSize(width: 20, height: 20)
      surface.addSubview(square)
    }
    ticket = context.frames { [weak self] _ in self?.advance() }
  }

  override func setProps(_ props: [String: String]) throws {
    updates.append(UIView.areAnimationsEnabled)
    target = props["moved"] == "true" ? 240 : 0
    UIView.animate(withDuration: 10) { self.squares[0].frame.origin.x = self.target }
    UIViewPropertyAnimator(duration: 10, curve: .linear) {
      self.squares[1].frame.origin.x = self.target
    }.startAnimation()
  }

  private func advance() {
    var owner = surface.superview
    while let next = owner, !(next is SessionView) { owner = next.superview }
    guard let host = owner as? SessionView, host.acknowledgement == nil,
      updates.count == step + 1
    else { return }
    let shown = squares.map { $0.layer.presentation()?.frame.origin.x ?? -1 }
    let animates = [false, true, true, false, false][step]
    let start: CGFloat = step == 1 ? 0 : 240
    // The first frame can still show the start of a movement.
    if animates, updates[step], shown.contains(start) { return }
    let placed = shown.allSatisfy { animates ? $0 > 0 && $0 < 240 : $0 == target }
    guard placed, updates[step] == animates, UIView.areAnimationsEnabled,
      surface.resized == Array(repeating: false, count: step)
    else {
      return finish("step \(step): updates \(updates), shown \(shown), resized \(surface.resized)")
    }
    step += 1
    // An app with a canvas applies every scene with layer actions off.
    let move = {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      self.events.message("move")
      host.runPosted(immediately: true)
      CATransaction.commit()
    }
    switch step {
    case 1: move()
    case 2: move()  // Interrupts the first movement.
    case 3:
      for square in squares { square.layer.removeAllAnimations() }
      UIView.performWithoutAnimation(move)
    // A keyboard or a rotation applies a revision inside its own animation.
    case 4: UIView.animate(withDuration: 10, animations: move)
    default: finish("visible")
    }
  }

  private func finish(_ result: String) {
    ticket?.stop()
    let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    try? result.write(to: dir.appendingPathComponent("result"), atomically: true, encoding: .utf8)
  }
}
