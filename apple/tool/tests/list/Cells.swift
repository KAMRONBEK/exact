import UIKit

struct Node {
  let frame: CGRect
  var generation: UInt32 = 1
  var flags: UInt32 = 0
}
final class Snapshot {
  var disabled: UInt32?
  var inertRow: UInt32?
  var heights: [CGFloat] = [48, 96, 48]
  func children(_ id: UInt32) -> [UInt32] { [1, 2, 3] }
  func firstChild(_ id: UInt32) -> UInt32? { id + 3 }
  func node(_ id: UInt32) -> Node? {
    guard id > 0 else { return Node(frame: .zero) }
    let i = (Int(id) - 1) % 3
    return Node(
      frame: CGRect(x: 0, y: heights.prefix(i).reduce(0, +), width: 300, height: heights[i]),
      flags: disabled == id ? SceneFlag.disabled : 0)
  }
  func nativeTarget(_ id: UInt32) -> UInt32? { id }
  func inert(_ id: UInt32) -> Bool { id == inertRow }
}

final class SessionView: UIView, UIScrollViewDelegate {
  var views: [UInt32: UIView] = [:]
  var snapshot: Snapshot? = Snapshot()
  var posts: [UInt32] = []
  var bound = true
  func accessState(_ id: UInt32) -> UInt32 {
    id == 0 ? (bound ? SceneState.boundList : 0) : SceneState.selectionMode
  }
  @discardableResult func nativeInput(_ id: UInt32, _ kind: SceneNativeEvent, value: String) -> Bool
  {
    precondition(kind == .controlchange && value == "true")
    posts.append(id)
    return true
  }
}
@main @MainActor struct Cells {
  static func main() {
    let host = SessionView()
    let scroll = UIScrollView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let limit = scroll.panGestureRecognizer.maximumNumberOfTouches
    host.views[0] = scroll
    scroll.delegate = host
    func sync() { syncListSelection(host, [0], []) }
    sync()
    let pan = scroll.gestureRecognizers!.compactMap { $0 as? SelectionPan }.first!
    let added = UIView(frame: host.snapshot!.node(1)!.frame)
    scroll.addSubview(added)
    sync()
    let covered = scroll.hitTest(CGPoint(x: 20, y: 20), with: nil) === added
    precondition(!covered, "a remounted row covered the circle")
    pan.sweep(.began, 35, 10)
    pan.sweep(.changed, 37, 12)
    host.snapshot!.heights[0] = 64
    sync()
    pan.sweep(.changed, 51, 26)
    precondition(host.posts == [4])
    pan.sweep(.changed, 170, 145)
    precondition(host.posts == [4, 5, 6])
    // The selection was full. A new snapshot still shows the middle row unchecked.
    sync()
    pan.sweep(.ended, 110, 85)
    precondition(host.posts == [4, 5, 6, 5])
    let cell = scroll.subviews.compactMap { $0 as? UICollectionViewListCell }.first!
    for disabled in [true, false] {
      host.posts = []
      host.snapshot!.disabled = disabled ? 4 : nil
      host.snapshot!.inertRow = disabled ? nil : 4
      sync()
      precondition(!cell.isUserInteractionEnabled && cell.alpha < 1)
      pan.sweep(.began, 75, 50)
      pan.sweep(.ended, 170, 145)
      precondition(host.posts.isEmpty)
    }
    host.snapshot!.inertRow = nil
    sync()
    precondition(cell.isUserInteractionEnabled && cell.alpha == 1)
    resetListSelection(scroll)
    precondition(pan.view == nil && scroll.panGestureRecognizer.maximumNumberOfTouches == limit)
    sync()
    host.bound = false
    sync()
    precondition(scroll.panGestureRecognizer.maximumNumberOfTouches == limit)
    precondition(!scroll.subviews.contains { $0 is UICollectionViewListCell })
  }
}
