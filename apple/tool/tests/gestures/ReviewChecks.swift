import UIKit

private final class ReviewTouch: UITouch {
  var point = CGPoint.zero
  var time = 0.0
  weak var card: UIView?
  override var view: UIView? { card }
  override var timestamp: TimeInterval { time }
  override func location(in view: UIView?) -> CGPoint { view?.convert(point, from: nil) ?? point }
}

@MainActor final class ReviewChecks {
  init(_ host: SessionView) {
    DispatchQueue.main.async { self.drag(in: host) }
  }

  private func drag(in host: SessionView) {
    guard
      let bridge = host.views.values.flatMap({ $0.gestureRecognizers ?? [] })
        .compactMap({ $0 as? ExactGestureBridge }).first,
      let card = bridge.view,
      let row: ExactSceneGesture = host.snapshot?.row(UInt32(bridge.nodeId), .gesture)
    else { preconditionFailure("Missing review card") }
    let session = GestureSessionHost.forHost(host)
    let raw = session.raw!
    var node = bridge.nodeId
    var time = CACurrentMediaTime()
    func step(_ phase: UInt32, _ x: Double) {
      time += 0.01
      _ = exact_gesture_step_pointer(raw, 1, phase, x, 0, time, .infinity, .infinity, &node, 1)
      session.display(at: time)
    }
    func sync(_ dsl: String) {
      ExactGestureBridge.sync(card, in: host, row: row, dsl: dsl)
    }
    func liveBridge() -> ExactGestureBridge {
      card.gestureRecognizers!.compactMap { $0 as? ExactGestureBridge }.first!
    }

    // Drive the recognizer so replacement must release the touch it owns.
    sync("swipe(both, knee=64, follow=both)")
    let owner = liveBridge()
    let touch = ReviewTouch()
    touch.card = card
    let start = card.convert(CGPoint(x: card.bounds.midX, y: card.bounds.midY), to: nil)
    touch.point = start
    let event = UIEvent()
    func move(_ x: CGFloat) {
      time += 0.01
      touch.time = time
      touch.point.x = start.x + x
      owner.touchesMoved([touch], with: event)
      session.display(at: time)
    }
    touch.time = time
    owner.touchesBegan([touch], with: event)
    move(5)
    touch.point.y += 120
    move(53)
    precondition(card.transform.tx == 48 && card.transform.ty == 120)
    sync("swipe(both, knee=40, follow=both)")
    precondition(liveBridge() === owner && session.owns(touch, owner) && card.transform.tx == 48)
    move(63)
    precondition(abs(card.transform.tx - 50) < 0.01 && card.transform.ty == 120)
    sync("swipe(left, knee=40)")
    precondition(liveBridge() !== owner && !session.owns(touch, owner))
    owner.touchesEnded([touch], with: event)
    precondition(card.transform.tx > 0, "The card snapped to rest")
    time += 4
    session.display(at: time)
    precondition(
      card.transform.tx == 0 && card.transform.ty == 0 && session.gestureCommits().isEmpty)

    // Read the commit and cue queues before UIKit drains them.
    sync("swipe(both, knee=64)")
    let current = liveBridge()
    step(0, 0)
    step(1, 5)
    step(1, 53)
    sync("swipe(both, knee=40)")
    precondition(liveBridge() === current && card.transform.tx == 48)
    step(2, 53)
    precondition(session.gestureCommits().map { $0.1 } == [SceneNativeEvent.swiperight.rawValue])
    time += 4
    session.display(at: time)
    sync("swipe(both, knee=64, haptic=both)")
    step(0, 0)
    step(1, 5)
    step(1, 95)
    let held = card.transform.tx
    precondition(held > 64)
    for choice in ["none", "both"] {
      sync("swipe(both, knee=64, haptic=\(choice))")
      precondition(liveBridge() === current && card.transform.tx == held, "Swipe detached")
      step(1, 95)
      precondition(card.transform.tx == held, "Swipe moved")
    }
    step(2, 95)
    var cues = [UInt32](repeating: 0, count: 3)
    let count = exact_gesture_take_haptics(raw, &cues, 3)
    precondition(count == 1 && cues[0] == 1, "Expected one light cue")
    session.drainCommits()
  }
}
