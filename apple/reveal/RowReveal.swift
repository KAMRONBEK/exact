import UIKit

// UIKit's own animation ends where the target was at its start. Rows that a list measures on the
// way move the target, so measure it again on each frame and keep the speed when it moves.
class RowRevealScroll: EndRevealScroll {
  private var aim: (() -> CGPoint?)?
  // UIKit rounds an offset to pixels. The motion goes on from the exact place.
  private var place = CGPoint.zero
  private var speed = CGPoint.zero
  private var start = CGPoint.zero
  private var rest: TimeInterval = 0
  private var inset = UIEdgeInsets.zero

  override var carriesOffset: Bool { aim != nil }

  fileprivate func follow(_ aim: @escaping () -> CGPoint?) {
    if !carriesOffset {
      // This also ends a fling.
      setContentOffset(contentOffset, animated: false)
      (place, speed) = (contentOffset, .zero)
      inset = adjustedContentInset
    }
    // A motion under way keeps its speed.
    (self.aim, start, rest) = (aim, contentOffset, 0)
    run()
    if UIAccessibility.isReduceMotionEnabled { advanceEndReveal(by: 0) }
  }

  fileprivate func carry(to offset: CGPoint) {
    place.x += offset.x - contentOffset.x
    place.y += offset.y - contentOffset.y
    super.contentOffset = offset
  }

  override func advanceEndReveal(by interval: TimeInterval) {
    guard let aim else { return super.advanceEndReveal(by: interval) }
    guard !isHidden, window != nil else { return cancelEndReveal() }
    guard !waitingForInput, !isDragging, !isDecelerating else { return }
    // A resting finger holds the motion.
    if isTracking {
      speed = .zero
      return
    }
    guard let goal = aim() else { return finishFollowing() }
    // A late frame neither jumps nor counts as rest.
    let interval = min(interval, 1.0 / 30)
    // `nearest` asks for no more once the row is in view.
    if UIAccessibility.isReduceMotionEnabled || goal == contentOffset {
      (place, speed) = (goal, .zero)
    } else {
      place.x = Self.spring(place.x, goal.x, &speed.x, interval, bounds.width)
      place.y = Self.spring(place.y, goal.y, &speed.y, interval, bounds.height)
    }
    inset = adjustedContentInset
    rest += interval
    if max(abs(place.x - goal.x), abs(place.y - goal.y)) <= pixel / 2 {
      (place, speed) = (goal, .zero)
    } else {
      rest = 0
    }
    if place != contentOffset { super.contentOffset = place }
    // The rows at the end of the way are measured a few frames after it.
    if rest > 0.1, revealing { finishFollowing() }
  }

  private func finishFollowing() {
    let end = contentOffset
    guard end != start else { return cancelEndReveal() }
    finish(axes: (end.x == start.x ? 0 : 1) | (end.y == start.y ? 0 : 2))
  }

  // Critical damping reaches a goal without passing it and keeps the speed when the goal moves.
  private static func spring(
    _ from: CGFloat, _ goal: CGFloat, _ speed: inout CGFloat, _ time: CGFloat,
    _ viewport: CGFloat
  ) -> CGFloat {
    let rate: CGFloat = 20
    let pull = speed + rate * (from - goal)
    let left = exp(-rate * time)
    speed = (speed - rate * pull * time) * left
    let next = goal + (from - goal + pull * time) * left
    // Leave half the previous window visible while reports mount the rows ahead.
    let limit = viewport * min(0.5, 30 * time)
    guard limit > 0, abs(next - from) > limit else { return next }
    let step = next > from ? limit : -limit
    speed = step / time
    return from + step
  }

  override func cancelEndReveal() {
    super.cancelEndReveal()
    aim = nil
  }

  override var contentOffset: CGPoint {
    willSet {
      guard aim != nil, newValue != contentOffset, !bounces(at: newValue) else { return }
      // UIKit moves the offset with the insets, and back to the end of content that became shorter.
      // Any other write takes over.
      let clamped =
        newValue.x == contentOffset.x && contentOffset.y > end && abs(newValue.y - end) <= pixel
      if adjustedContentInset == inset, !clamped { return cancelEndReveal() }
      place.x += newValue.x - contentOffset.x
      place.y += newValue.y - contentOffset.y
    }
  }
}

extension SessionView {
  func followTarget(_ scroll: UIScrollView, _ aim: @escaping () -> CGPoint?) -> Bool {
    guard let scroll = scroll as? RowRevealScroll, !scroll.isDragging || scroll.isDecelerating
    else { return false }
    if scroll.delegate == nil { scroll.delegate = self }
    scroll.follow(aim)
    return true
  }
}

/// A list that measures rows above the clip moves them and the offset together. The motion goes on
/// from there.
@MainActor func carryReveal(_ scroll: UIScrollView, _ offset: CGPoint) -> Bool {
  guard let scroll = scroll as? RowRevealScroll, scroll.carriesOffset else { return false }
  scroll.carry(to: offset)
  return true
}
