import UIKit

private final class LegacyScroll: CompletionScroll {
  override var nativeAnimation: Bool? { nil }
}

@main struct FollowedRow {
  @MainActor static func main() {
    let host = SessionView()
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 200, height: 300))
    let scroll = Transcript(frame: window.bounds)
    window.addSubview(scroll)
    scroll.contentInsetAdjustmentBehavior = .never
    scroll.contentSize = CGSize(width: 200, height: 20_000)
    scroll.tag = 1
    scroll.delegate = host
    // UIKit can round away a reveal just beyond the visible edge without an end callback.
    let legacy = LegacyScroll(frame: window.bounds)
    window.addSubview(legacy)
    legacy.contentSize = scroll.contentSize
    legacy.delegate = host
    legacy.tag = 1
    host.views[1] = legacy
    legacy.scrollRectToVisible(CGRect(x: 0, y: 290, width: 1, height: 10.01), animated: true)
    if listAnimating(legacy) { host.reports.settleWork[1]?.perform() }
    precondition(!listAnimating(legacy), "a stationary reveal held list placement")
    legacy.removeFromSuperview()
    host.views[1] = scroll
    let scene = host.snapshot!
    let smooth: UInt32 = 44
    func reveal(from start: CGFloat = 0, estimate: CGFloat = 2_400) {
      scroll.setContentOffset(CGPoint(x: 0, y: start), animated: false)
      host.flushReports()
      host.ends = []
      scene.height = estimate
      host.revealElement([(smooth, 2)])
    }
    @discardableResult func frame() -> CGFloat {
      let before = scroll.contentOffset.y
      scroll.advanceEndReveal(by: 1.0 / 60)
      host.flushReports()
      return scroll.contentOffset.y - before
    }
    func arrive(at y: CGFloat) {
      let frames = Int(ceil(abs(y - scroll.contentOffset.y) / (scroll.bounds.height / 2)))
      for _ in 0..<(frames + 90) where endRevealActive(scroll) { frame() }
      precondition(scroll.contentOffset.y == y, "ended at \(scroll.contentOffset.y), not \(y)")
      let reported = Double(y + scroll.contentInset.top)
      precondition(!endRevealActive(scroll) && host.ends == [reported], "ended \(host.ends)")
    }

    // Reduce Motion goes to the row at once and stays with it.
    UserDefaults.standard.set(true, forKey: "still")
    reveal()
    precondition(scroll.contentOffset.y == 2_400 && endRevealActive(scroll))
    scene.height = 4_400
    precondition(frame() == 2_000)
    arrive(at: 4_400)
    UserDefaults.standard.removeObject(forKey: "still")

    reveal()
    scroll.bounds.size.height = 0
    precondition(frame() > 0, "a zero-height viewport stalled the reveal")
    scroll.bounds.size.height = 300
    arrive(at: 2_400)

    // Each frame must overlap the last mounted window.
    reveal(estimate: 18_000)
    scroll.advanceEndReveal(by: 1.0 / 120)
    precondition(abs(scroll.contentOffset.y - 75) <= scroll.pixel)
    for _ in 0..<90 {
      let step = frame()
      precondition(
        step >= 0 && step <= scroll.bounds.height / 2 + scroll.pixel, "skipped a window by \(step)")
    }
    arrive(at: 18_000)

    // The rows on the way turn out taller than their estimate.
    reveal()
    for _ in 0..<10 {
      precondition(frame() > 0, "the motion turned back")
      scene.height += 200
    }
    arrive(at: 4_400)

    // On the way up the list moves the offset and the row by what it measures above the clip. The
    // motion takes the same steps as without that.
    let steps = [false, true].map { measures in
      reveal(from: 9_000)
      for _ in 0..<7 { frame() }
      if measures {
        scene.height += 150
        let moved = CGPoint(x: 0, y: scroll.contentOffset.y + 150)
        precondition(carryReveal(scroll, moved) && scroll.contentOffset == moved)
      }
      return frame()
    }
    precondition(steps[0] < 0 && abs(steps[1] - steps[0]) < 1, "\(steps)")
    arrive(at: 2_550)

    // An inset that changes on the way, as with the keyboard, moves the offset and the goal.
    reveal()
    for _ in 0..<4 { frame() }
    scroll.contentInset.top = 40
    precondition(endRevealActive(scroll), "an inset ended the motion")
    arrive(at: 2_360)
    scroll.contentInset.top = 0

    // Rows that turn out shorter can leave the view past the end. UIKit then moves it back.
    reveal(from: 19_000, estimate: 17_000)
    for _ in 0..<3 { frame() }
    scroll.contentSize.height = 18_500
    precondition(scroll.contentOffset.y == 18_200 && endRevealActive(scroll), "stopped at the end")
    arrive(at: 17_000)
    scroll.contentSize.height = 20_000

    // A reveal of the end takes over from a row.
    reveal()
    for _ in 0..<4 { frame() }
    host.revealElement([(46, 4)])
    arrive(at: 19_700)

    // A resting finger holds the motion, and a drag ends it.
    reveal()
    for _ in 0..<4 { frame() }
    scroll.holding = true
    precondition(frame() == 0, "moved under a finger")
    scroll.holding = false
    precondition(frame() > 0, "the finger ended the motion")
    scroll.holding = true
    scroll.panning = true
    scroll.delegate?.scrollViewWillBeginDragging?(scroll)
    precondition(!endRevealActive(scroll) && frame() == 0, "moved against a drag")
    (scroll.holding, scroll.panning) = (false, false)
    precondition(frame() == 0, "went on after a drag")

    // A second press keeps the speed. During a drag UIKit moves the view.
    reveal()
    for _ in 0..<4 { frame() }
    let step = frame()
    host.revealElement([(smooth, 2)])
    precondition(frame() > step / 2, "a second reveal started from rest")
    arrive(at: 2_400)
    scroll.panning = true
    reveal()
    precondition(!endRevealActive(scroll), "moved against a drag")
    scroll.panning = false

    // So does another write of the offset, and the end of the row.
    for write in [
      { scroll.setContentOffset(CGPoint(x: 0, y: 700), animated: false) },
      { scroll.contentOffset.y = 700 },
    ] {
      reveal()
      for _ in 0..<4 { frame() }
      write()
      precondition(!endRevealActive(scroll) && frame() == 0, "overrode a later scroll")
    }
    // A page that a dialog covers has come to rest.
    let page = scroll.superview!
    for leave in [{ scroll.isHidden = true }, { scroll.removeFromSuperview() }] {
      reveal()
      for _ in 0..<4 { frame() }
      leave()
      host.flushReports()
      precondition(host.ends == [Double(scroll.contentOffset.y)], "never came to rest")
      scroll.isHidden = false
      page.addSubview(scroll)
    }
    reveal()
    for _ in 0..<4 { frame() }
    scene.gone = true
    precondition(frame() == 0 && !endRevealActive(scroll), "followed a row that is gone")
    print("followed row passed")
  }
}
