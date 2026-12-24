import UIKit

typealias SwipeScrollBase = UIScrollView
struct ExactSceneSite { let grouped_edges: UInt32 }
struct Node { let frame: CGRect, generation: UInt32 }
enum Table { case site }
final class Snapshot {
  struct Header { var revision: UInt64 = 1 }
  var header = Header()
  var disabled = false, empty = false
  func row(_ id: UInt32, _ table: Table) -> ExactSceneSite? {
    id == 5 ? ExactSceneSite(grouped_edges: 256 | (1 << 11) | 512) : nil
  }
  func node(_ id: UInt32) -> Node? {
    if empty && id != 5 { return Node(frame: .zero, generation: 1) }
    let (x, w) = [(0, 320), (0, 72), (72, 320), (392, 66), (458, 82), (0, 320)][Int(id)]
    return Node(frame: CGRect(x: 320 - x - w, y: 0, width: w, height: 44), generation: 1)
  }
  func children(_ id: UInt32) -> [UInt32] { [1, 2, 3, 4] }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { !disabled || id != 1 }
  func name(_ id: UInt32) -> String { ["", "Pin", "", "Delete", "Reset"][Int(id)] }
  func inert(_ id: UInt32) -> Bool { false }
}
final class SessionView: UIView, UIScrollViewDelegate {
  var views = [UInt32: UIView]()
  var snapshot: Snapshot? = Snapshot()
  func press(_ c: UIControl) {}
}
@main struct Observe {
  @MainActor static func main() {
    let host = SessionView()
    let scroll = SwipeScroll(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
    host.addSubview(scroll)
    host.views[5] = scroll
    scroll.tag = 5
    scroll.delegate = host
    scroll.contentInset.left = 17
    scroll.contentSize = CGSize(width: 392, height: 44)
    scroll.layoutSubviews()
    precondition(scroll.contentInset.left == 237)
    let labels = [UILabel(), UILabel()]
    func check(_ names: [String]) {
      _ = swipeAccessibility(host, 5) { _ in labels }
      for label in labels { precondition(label.accessibilityCustomActions?.map(\.name) == names) }
    }
    check(["Pin", "Reset", "Delete"])
    host.views[1] = UIButton()
    host.views[3] = UIButton()
    let held = labels[0].accessibilityCustomActions!
    let scene = host.snapshot!
    for disabled in [true, false] {
      scene.disabled = disabled
      scene.header.revision += 1
      _ = scroll.gestureRecognizerShouldBegin(scroll.panGestureRecognizer)
      precondition(scroll.drag?.row.leading.first?.enabled == !disabled)
      if disabled {
        precondition(labels[0].accessibilityCustomActions?.map(\.name) == ["Reset", "Delete"])
        precondition(!held[0].actionHandler!(held[0]) && held[2].actionHandler!(held[2]))
      }
      check(disabled ? ["Reset", "Delete"] : ["Pin", "Reset", "Delete"])
    }
    let replacement = UILabel()
    _ = swipeAccessibility(host, 5) { _ in [replacement] }
    precondition(labels.allSatisfy { $0.accessibilityCustomActions == nil })
    scroll.removeFromSuperview()
    precondition(replacement.accessibilityCustomActions == nil && scroll.drag == nil)
    precondition(!held[2].actionHandler!(held[2]))
    host.addSubview(scroll)
    check(["Pin", "Reset", "Delete"])
    resetAuthoredSwipe(host, scroll)
    precondition(scroll.drag == nil && scroll.contentInset.left == 17)
    precondition(labels.allSatisfy { $0.accessibilityCustomActions == nil })
    scroll.tag = 6
    scroll.layoutSubviews()
    precondition(scroll.contentInset.left == 17)
    scene.empty = true
    let pending = SwipeRow(scene, 5)
    for travel: CGFloat in [-200, 200] {
      precondition(pending?.release(from: 0, travel: travel, width: 320).press == nil)
    }
    print("swipe reuse passed")
  }
}
