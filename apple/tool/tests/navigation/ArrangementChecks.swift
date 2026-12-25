import UIKit

enum SceneTable: UInt32 { case nativeviewdata = 1 }
struct ExactSceneNode { var generation: UInt32 = 1 }
struct ExactSceneEntry {
  var visit: UInt64
  var node: UInt32
}
struct ExactSceneNativeViewData { var node: UInt32 }
struct ExactContentOwnerId {
  var node: UInt32
  var generation: UInt32
}
struct Revision { var native_views: [ExactSceneNativeViewData] = [] }

final class Snapshot {
  let raw = UnsafeMutableRawPointer(bitPattern: 1)!
  var parents: [Int64: Int64] = [10: 1, 11: 10, 12: 10]
  var childMap: [UInt32: [UInt32]] = [10: [11, 12]]
  var nodes: [UInt32: ExactSceneNode] = [1: .init(), 10: .init(), 11: .init(), 12: .init()]
  func parent(_ id: Int64) -> Int64 { parents[id] ?? -1 }
  func children(_ id: UInt32) -> [UInt32] { childMap[id] ?? [] }
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneNativeViewData? {
    id == 10 ? ExactSceneNativeViewData(node: 10) : nil
  }
}

func stringBytes(_ read: (UnsafeMutablePointer<UInt8>?) -> Int) -> String {
  let text = "arranged-panes\0{\"pane-layout\":\"split\"}"
  return text
}
func exact_snapshot_side_text(
  _: UnsafeMutableRawPointer, _: UInt32, _: UInt64, _: UnsafeMutablePointer<UInt8>?
) -> Int { 0 }
func exact_session_update_owner(
  _: UnsafeMutableRawPointer, _: ExactContentOwnerId, _: UnsafeRawPointer?
)
  -> Int32
{ 0 }
@MainActor func watchOwnerEdge(_: UIView, changed: @escaping @MainActor () -> Void) {}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var installing = false
  var joinsLayout = false
  var placed: (UIView, CGRect)?
  func placement(_ id: UInt32) -> (UIView, CGRect)? { placed }
  func mount(_ id: UInt32, ordering: Bool = true) {
    guard let child = views[id], let parent = arrangedParent(self, id) else { return }
    if child.superview !== parent { parent.addSubview(child) }
  }
  func publishLayout() {}
  func publishPendingViewport() {}
  func ownerKeyboardDepth(_: UIView) -> CGFloat { 0 }
  func reportContentOwner(
    _: UIView, rect _: CGRect, insets _: UIEdgeInsets? = nil, node _: UInt32, generation _: UInt32,
    session _: UnsafeMutableRawPointer, withParent _: Bool = false,
    publish _: @MainActor (SessionView) -> Void = { $0.take() }
  ) {}
  func take() {}
}

@main
struct ArrangementChecks {
  @MainActor static func main() {
    let prefix = "navigation-bar\0"
    let options = ArrangementSettings.decode(
      prefix + #"{"vertical-bar":"disabled","vertical-bar-compression":"prefers-tab-bar"}"#,
      prefix: prefix)
    precondition(options?.vertical == "disabled" && options?.compression == "prefers-tab-bar")
    precondition(ArrangementSettings.decode("arranged-panes\0{}", prefix: prefix) == nil)
    guard #available(iOS 27.1, *) else {
      print("Requires iOS 27.1")
      return
    }
    for properties in ["{}", #"{"pane-layout":"automatic"}"#] {
      let settings = try! JSONDecoder().decode(
        ArrangementSettings.self, from: Data(properties.utf8))
      precondition(settings.resolvedLayout == "automatic")
    }
    let page = UIViewController()
    let nav = UINavigationController(rootViewController: page)
    let item = page.navigationItem
    let primary = UIScrollView()
    let secondary = UIScrollView()
    page.view.addSubview(primary)
    page.view.addSubview(secondary)
    let bar = ArrangementBar()
    item.largeTitleDisplayMode = .never
    let initial = item.navigationBarMinimization
    func change(_ title: String, _ minimize: String, _ area: String, _ scroll: String) {
      let settings = ArrangementSettings(
        layout: "split", title: title, minimization: minimize, adjustment: area, scroll: scroll)
      bar.apply(settings, to: page, primary: primary, secondary: secondary)
    }
    change("automatic", "automatic", "automatic", "automatic")
    precondition(!nav.navigationBar.prefersLargeTitles && item.largeTitleDisplayMode == .automatic)
    change("large", "on-scroll-down", "disabled", "secondary")
    precondition(
      nav.navigationBar.prefersLargeTitles && item.largeTitleDisplayMode == .always, "large title")
    precondition(
      item.navigationBarMinimization.minimizationBehavior == .onScrollDown, "minimization")
    precondition(item.navigationBarMinimization.safeAreaAdjustment == .disabled, "safe area")
    precondition(page.contentScrollView(for: .top) === secondary, "secondary scroll")
    change("inline", "on-scroll-up", "enabled", "primary")
    precondition(item.largeTitleDisplayMode == .never)
    precondition(item.navigationBarMinimization.minimizationBehavior == .onScrollUp)
    precondition(item.navigationBarMinimization.safeAreaAdjustment == .enabled)
    precondition(page.contentScrollView(for: .top) === primary)
    change("automatic", "never", "automatic", "automatic")
    precondition(item.navigationBarMinimization.minimizationBehavior == .never)
    precondition(item.navigationBarMinimization.safeAreaAdjustment == .automatic)
    precondition(item.largeTitleDisplayMode == .automatic)
    change("large", "on-scroll-down", "disabled", "secondary")
    bar.release(page)
    precondition(item.largeTitleDisplayMode == .never && item.navigationBarMinimization == initial)
    precondition(page.contentScrollView(for: .top) !== secondary)
    change("large", "on-scroll-down", "disabled", "secondary")
    precondition(item.largeTitleDisplayMode == .always)
    precondition(item.navigationBarMinimization.safeAreaAdjustment == .disabled)
    bar.release(page)

    var custom = initial
    custom.restorationBehavior = .atScrollEdge
    item.navigationBarMinimization = custom
    page.setContentScrollView(primary, for: .top)
    for (mode, adjusts) in [("disabled", false), ("enabled", true)] {
      let data = Data(
        #"{"bar-minimization":"on-scroll-down","safe-area-adjustment":"\#(mode)"}"#.utf8)
      let options = try! JSONDecoder().decode(ArrangementSettings.self, from: data)
      options.apply(to: item)
      let native = item.navigationBarMinimization
      precondition(native.minimizationBehavior == .onScrollDown)
      precondition(native.safeAreaAdjustment == (adjusts ? .enabled : .disabled))
      precondition(native.restorationBehavior == .atScrollEdge)
      precondition(page.contentScrollView(for: .top) === primary)
      precondition(item.largeTitleDisplayMode == .never)
    }

    // A retained arrangement controller joins UIKit's animation; initial and reparented mounts snap.
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 669, height: 951))
    let host = SessionView(frame: window.bounds)
    let owner = UIViewController()
    let targetA = UIView(frame: CGRect(x: 0, y: 0, width: 669, height: 951))
    let targetB = UIView(frame: CGRect(x: 0, y: 0, width: 669, height: 951))
    owner.view.addSubview(targetA)
    owner.view.addSubview(targetB)
    host.addSubview(owner.view)
    window.rootViewController = owner
    window.makeKeyAndVisible()
    host.snapshot = Snapshot()
    host.views[11] = UIScrollView()
    host.views[12] = UIScrollView()
    host.entryByNode[1] = ExactSceneEntry(visit: 1, node: 1)
    host.controllers[1] = owner
    host.joinsLayout = true
    let rev = Revision(native_views: [ExactSceneNativeViewData(node: 10)])
    func syncInAnimation(_ target: UIView, _ frame: CGRect) -> UIView {
      host.placed = (target, frame)
      UIView.animate(withDuration: 0.3) {
        let enabled = UIView.areAnimationsEnabled
        UIView.setAnimationsEnabled(false)
        defer { UIView.setAnimationsEnabled(enabled) }
        syncArrangements(host, rev)
      }
      return owner.children.first!.view!
    }
    func assertSnapped(_ view: UIView, width: CGFloat, _ message: String) {
      let clock = FoldClock(window.layer)
      defer {
        clock.resume()
        view.layer.removeAllAnimations()
      }
      for _ in 0..<8 {
        clock.step()
        if let presented = view.layer.presentation() {
          precondition(abs(presented.bounds.width - width) < 0.5, message)
        }
      }
    }
    let mounted = syncInAnimation(targetA, CGRect(x: 0, y: 0, width: 320, height: 480))
    assertSnapped(mounted, width: 320, "initial arrangement animated")
    let resized = syncInAnimation(targetA, CGRect(x: 0, y: 0, width: 420, height: 480))
    precondition(resized === mounted, "arrangement replaced its controller")
    let glideClock = FoldClock(window.layer)
    precondition(
      glideClock.intermediate(resized.layer, above: 322, below: 418) != nil,
      "retained arrangement snapped")
    glideClock.resume()
    resized.layer.removeAllAnimations()
    let reparented = syncInAnimation(targetB, CGRect(x: 0, y: 0, width: 520, height: 480))
    precondition(reparented.superview === targetB, "arrangement stayed in old parent")
    assertSnapped(reparented, width: 520, "reparented arrangement animated")
    closeArrangements(host)
    print("Arrangement settings passed")
  }
}
