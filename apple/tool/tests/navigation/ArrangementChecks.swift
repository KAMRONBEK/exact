import UIKit

typealias ClockScreen = UIViewController

enum SceneTable: UInt32 {
  case nativeviewdata = 1
  case effect
}
enum SceneKind: UInt32 { case box, scroll, text, image, pressable, field }
struct ExactSceneEffect { var opacity: Float }
struct ExactSceneNode {
  var generation: UInt32 = 1
  var frame = CGRect(x: 0, y: 0, width: 100, height: 100)
  var x: CGFloat { frame.minX }
  var y: CGFloat { frame.minY }
  var kind = SceneKind.scroll.rawValue
}
struct ExactSceneEntry {
  var route: UInt32 = 0
  var column = 0
  var modal_group = 0
  var outlet: UInt32 = 0
  var visit: UInt64
  var node: UInt32
}
struct ExactSceneNativeViewData { var node: UInt32 }
struct ExactContentOwnerId {
  var node: UInt32
  var generation: UInt32
}
struct Revision {
  var removals: [(table: UInt32, key: UInt64)] = []
  var native_views: [ExactSceneNativeViewData] = []
}

final class Snapshot {
  var order: [UInt32] = [10]
  var route: String?
  func place(_ id: UInt32) -> Int? { order.firstIndex(of: id) }
  var raw: Snapshot { self }
  var layout = "overlay"
  var parents: [Int64: Int64] = [9: 1, 10: 9, 11: 10, 12: 10]
  var childMap: [UInt32: [UInt32]] = [10: [11, 12]]
  var nodes: [UInt32: ExactSceneNode] = [1: .init(), 10: .init(), 11: .init(), 12: .init()]
  func parent(_ id: Int64) -> Int64 { parents[id] ?? -1 }
  func children(_ id: UInt32) -> [UInt32] { childMap[id] ?? [] }
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  var enabled = true
  var effect: ExactSceneEffect?
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneEffect? {
    id == 11 && table == .effect ? effect : nil
  }
  func parent(_ id: UInt32) -> Int64 { parent(Int64(id)) }
  func node(_ id: Int64) -> ExactSceneNode? { nodes[UInt32(id)] }
  func pixelRect(_ frame: CGRect, in _: Int64) -> CGRect { frame }
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneNativeViewData? {
    enabled && order.contains(id) ? ExactSceneNativeViewData(node: id) : nil
  }
}

func stringBytes(_ read: (UnsafeMutablePointer<UInt8>?) -> String) -> String { read(nil) }
func exact_snapshot_side_text(
  _ scene: Snapshot, _: UInt32, _ id: UInt64, _: UnsafeMutablePointer<UInt8>?
) -> String {
  if id == 1 { return scene.route ?? "" }
  if id == 20 {
    return "arranged-panes\0"
      + #"{"title-display":"large","content-scroll":"primary","safe-area-adjustment":"enabled"}"#
  }
  return "arranged-panes\0"
    + #"{"pane-layout":"\#(scene.layout)","title-display":"inline","content-scroll":"secondary"}"#
}
func exact_session_update_owner(
  _: UnsafeMutableRawPointer, _: ExactContentOwnerId, _: UnsafeRawPointer?
)
  -> Int32
{ 0 }
@MainActor func watchOwnerEdge(_: UIView, changed: @escaping @MainActor () -> Void) {}

@MainActor func nativeViewsShown(_ host: SessionView) {
  host.covered = coveredArrangementRoots(host) ?? []
}

final class SessionView: UIView {
  var covered = Set<UInt32>()
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var installing = false
  var joinsLayout = false
  var layers: [UInt32: CALayer] = [:]
  var viewportOutlet: UInt32?
  var contentRect: CGRect { bounds }
  var orderIndex: Int?
  var modals: SessionView { self }
  func holdsEditor(_: UIView, under _: UIView) -> Bool { false }
  func entryContent(_: ExactSceneEntry) -> CGRect { .zero }
  func keeping(_: UIView) -> Set<ObjectIdentifier> { [] }
  func behind<T>(_: T, _: T?, in _: T, _: [T]) -> Bool { false }
  func reordered(_: UIView) {}
  func worked(_: String, _: UInt32) {}
  func nativeSearchField(_: UIView) -> Bool { false }
  func frameView(_ view: UIView, _ frame: CGRect) { view.frame = frame }
  func frameLayer(_ layer: CALayer, _ frame: CGRect) { layer.frame = frame }
  var ordered: UInt32?
  func applyPaintOrder(_ id: UInt32, _: Snapshot) { ordered = id }
  func locateScrollInset(_: UInt32, under _: UIView) {}
  func paintChildren(_ id: UInt32, in snapshot: Snapshot) -> [UInt32] { snapshot.children(id) }
  func placeLayer(_ layer: CALayer, below other: CALayer, in parent: CALayer) {
    parent.insertSublayer(layer, below: other)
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

func resultParent(_: SessionView, _: UInt32) -> UIView? { nil }
func groupedPaint(_: SessionView, _: UInt32) -> Bool { false }
@MainActor func needsFullscreenBackdrop(_: SessionView, _: UInt32) -> Bool { false }

@main
struct ArrangementChecks {
  @MainActor static func main() {
    do {
      let host = SessionView()
      host.snapshot = Snapshot()
      let target = UIView()
      host.views[10] = target
      let paint = CALayer()
      paint.addSublayer(target.layer)
      host.layers[11] = paint
      var views = [ObjectIdentifier: UIView]()
      var layers = [ObjectIdentifier: CALayer]()
      func mount() -> UIView? {
        host.mount(
          11, ordering: true, tail: false, framing: true, lastView: &views, lastLayer: &layers)
      }
      precondition(mount() == nil && paint.superlayer == nil)
      let view = UIView()
      host.views[11] = view
      precondition(mount() === target && view.superview === target && host.ordered == 11)
      precondition(paint.frame == .zero)
      target.layer.removeFromSuperlayer()
      precondition(mount() === target && paint.superlayer === target.layer)
    }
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

    var inherited = initial
    inherited.minimizationBehavior = .onScrollUp
    inherited.safeAreaAdjustment = .enabled
    item.navigationBarMinimization = inherited
    bar.apply(
      .init(title: "inline", adjustment: "disabled"), to: page, primary: primary,
      secondary: secondary)
    precondition(
      item.navigationBarMinimization.minimizationBehavior == .onScrollUp, "lost route minimization")
    bar.apply(
      .init(title: "inline", minimization: "never"), to: page, primary: primary,
      secondary: secondary)
    precondition(
      item.navigationBarMinimization.safeAreaAdjustment == .enabled, "lost route adjustment")
    change("inline", "automatic", "automatic", "automatic")
    precondition(
      item.navigationBarMinimization.minimizationBehavior == .automatic,
      "explicit automatic minimization")
    precondition(
      item.navigationBarMinimization.safeAreaAdjustment == .automatic,
      "explicit automatic adjustment")
    bar.release(page)
    precondition(item.navigationBarMinimization == inherited)
    var custom = initial
    custom.restorationBehavior = .atScrollEdge
    item.navigationBarMinimization = custom
    page.setContentScrollView(primary, for: .top)
    var saved: Int?
    for (mode, adjusts) in [("disabled", false), ("enabled", true)] {
      let data = Data(
        #"{"bar-minimization":"on-scroll-down","safe-area-adjustment":"\#(mode)"}"#.utf8)
      let options = try! JSONDecoder().decode(ArrangementSettings.self, from: data)
      options.apply(to: item, restoration: &saved)
      let native = item.navigationBarMinimization
      precondition(native.minimizationBehavior == .onScrollDown)
      precondition(native.safeAreaAdjustment == (adjusts ? .enabled : .disabled))
      precondition(native.restorationBehavior == .atScrollEdge)
      precondition(page.contentScrollView(for: .top) === primary)
      precondition(item.largeTitleDisplayMode == .never)
    }
    for own in [UIBarMinimizationRestorationBehavior.automatic, .atScrollEdge] {
      custom.restorationBehavior = own
      item.navigationBarMinimization = custom
      for (words, expected) in [
        ("on-scroll-down at-scroll-edge", UIBarMinimizationRestorationBehavior.atScrollEdge),
        ("on-scroll-down", own),
        ("on-scroll-down at-scroll-edge", .atScrollEdge),
      ] {
        let options = ArrangementSettings(minimization: words)
        // A later change of the page must not take the replaced setting for the item's own.
        for _ in 0..<2 { options.apply(to: item, restoration: &saved) }
        let native = item.navigationBarMinimization
        precondition(native.minimizationBehavior == .onScrollDown, "\(words) lost its first word")
        precondition(native.restorationBehavior == expected, "\(words) over \(own)")
      }
      // What a page applies when it stops using the hatch.
      ArrangementSettings().apply(to: item, restoration: &saved)
      precondition(
        item.navigationBarMinimization.restorationBehavior == own, "no settings over \(own)")
    }

    // A retained arrangement controller joins UIKit's animation; initial and reparented mounts snap.
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 669, height: 951))
    let host = SessionView(frame: window.bounds)
    let owner = makeRoutePage(host)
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
      host.views[9] = target
      host.snapshot?.nodes[10]?.frame = frame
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
    for alpha: CGFloat in [1, 0.5, 1] {
      host.snapshot?.effect = alpha == 1 ? nil : ExactSceneEffect(opacity: Float(alpha))
      UIView.performWithoutAnimation {
        syncArrangements(host, rev)
        window.layoutIfNeeded()
      }
      precondition(host.covered.contains(12) == (alpha == 1), "overlay coverage did not change")
      host.views[11]?.alpha = alpha
    }
    let scene = host.snapshot!
    func publish(_ revision: Revision = Revision(), moved: Bool = false) {
      syncArrangements(host, revision, moved: moved) {
        syncRouteBarSettings(host, revision, moved)
      }
    }
    let route = owner.navigationItem
    let original = route.navigationBarMinimization
    scene.order = [20, 10]
    scene.parents[20] = 9
    scene.nodes[20] = .init()
    scene.route = prefix + #"{"bar-minimization":"never","safe-area-adjustment":"disabled"}"#
    publish(Revision(native_views: [.init(node: 1), .init(node: 20)]))
    precondition(owner.contentScrollView(for: .top) === host.views[12])
    scene.childMap[20] = [21, 22]
    for child: UInt32 in [21, 22] {
      scene.parents[Int64(child)] = 20
      scene.nodes[child] = .init()
      host.views[child] = UIScrollView()
    }
    publish()
    precondition(owner.contentScrollView(for: .top) === host.views[21], "missing children returned")
    precondition(route.largeTitleDisplayMode == .always)
    precondition(
      route.navigationBarMinimization.minimizationBehavior == .never,
      "route defaults lost during release")
    precondition(route.navigationBarMinimization.safeAreaAdjustment == .enabled)
    scene.order.reverse()
    publish()
    precondition(owner.contentScrollView(for: .top) === host.views[12], "first titled pane")
    precondition(route.navigationBarMinimization.safeAreaAdjustment == .disabled)
    scene.route = nil
    publish(Revision(removals: [(SceneTable.nativeviewdata.rawValue, 1 << 32 | 1)]))
    precondition(route.navigationBarMinimization == original, "removed route")
    scene.route = prefix + #"{"bar-minimization":"never"}"#
    publish(moved: true)
    scene.route = nil
    publish(moved: true)
    precondition(route.navigationBarMinimization == original, "whole replacement")
    scene.route = prefix + #"{"bar-minimization":"never"}"#
    publish(moved: true)
    scene.parents[9] = 2
    scene.nodes[2] = .init()
    host.entryByNode = [2: ExactSceneEntry(visit: 1, node: 2)]
    publish(moved: true)
    closeArrangements(host)
    precondition(route.navigationBarMinimization == original, "retained visit changed roots")
    scene.parents[9] = 1
    host.entryByNode = [1: ExactSceneEntry(visit: 1, node: 1)]
    scene.route = nil
    scene.order = [10]
    let scrollers = [primary, secondary]
    for (index, scroll) in scrollers.enumerated() {
      scroll.contentSize = CGSize(width: 200, height: 2000)
      scroll.contentOffset.y = CGFloat(160 + index * 100)
      host.views[UInt32(11 + index)] = scroll
    }
    func split(_ width: Int, _ height: Int, _ ranges: String, _ fraction: CGFloat)
      -> UIArrangementViewController
    {
      scene.layout = "automatic " + ranges
      scene.nodes[10]?.frame = CGRect(x: 0, y: 0, width: width, height: height)
      UIView.performWithoutAnimation {
        syncArrangements(host, rev)
        window.layoutIfNeeded()
      }
      let controller = owner.children.first as! UIArrangementViewController
      let pane = controller.viewController(for: .secondary)!.view!
      let horizontal = width > height
      precondition(
        controller.state(for: .secondary)?.splitAxis == (horizontal ? .horizontal : .vertical))
      let size = horizontal ? pane.bounds.width : pane.bounds.height
      precondition(abs(size - 951 * fraction) < 1, "secondary size \(size) for \(ranges)")
      for (index, scroll) in scrollers.enumerated() {
        precondition(scroll.superview === arrangedParent(host, UInt32(11 + index)))
        precondition(scroll.contentOffset.y == CGFloat(160 + index * 100), "scroll moved")
      }
      return controller
    }
    let ranges = "25% 33% 45% / 20% 40% 50%"
    let bounds = ArrangementSettings(layout: "automatic " + ranges).secondaryRanges!
    precondition(
      bounds.width.minimum == .fractional(0.25) && bounds.width.maximum == .fractional(0.45))
    precondition(
      bounds.height.minimum == .fractional(0.20) && bounds.height.maximum == .fractional(0.50))
    let pair = split(951, 669, ranges, 0.33)
    let firstPane = arrangedParent(host, 11)
    let secondPane = arrangedParent(host, 12)
    precondition(split(951, 669, "45% 50% 55% / 20% 40% 50%", 0.50) === pair)
    precondition(split(669, 951, ranges, 0.40) === pair)
    precondition(split(669, 951, "25% 33% 45% / 20% 25% 30%", 0.25) === pair)
    precondition(firstPane === arrangedParent(host, 11) && secondPane === arrangedParent(host, 12))
    closeArrangements(host)
    scene.layout = "overlay"
    let pad = UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
    let stroke = CAShapeLayer()
    stroke.path = UIBezierPath(ovalIn: pad.bounds).cgPath
    pad.layer.addSublayer(stroke)
    host.snapshot?.nodes[11]?.kind = SceneKind.box.rawValue
    host.views[11] = pad
    secondary.contentSize = CGSize(width: 200, height: 2000)
    secondary.contentOffset.y = 320
    host.views[12] = secondary
    syncArrangements(host, rev)
    guard let parent = arrangedParent(host, 11) else { fatalError("fixed pane missing") }
    for size in [CGSize(width: 669, height: 951), CGSize(width: 951, height: 669)] {
      host.views[9] = targetA
      host.snapshot?.nodes[10]?.frame.size = size
      syncArrangements(host, rev)
      window.layoutIfNeeded()
      precondition(pad.superview === parent && stroke.superlayer === pad.layer)
      precondition(parent.hitTest(CGPoint(x: 10, y: 10), with: nil) === pad)
      precondition(secondary.superview === arrangedParent(host, 12))
      precondition(owner.contentScrollView(for: .top) === secondary)
      precondition(secondary.contentOffset.y == 320)
    }
    closeArrangements(host)
    scene.nodes[12]?.kind = SceneKind.box.rawValue
    host.views[12] = UIView()
    for kind in [SceneKind.image, .pressable, .field] {
      host.views[11] = kind == .field ? UITextView() : UIView()
      scene.nodes[11]?.kind = kind.rawValue
      syncArrangements(host, rev)
      precondition(arrangedParent(host, 11) == nil, "non-box pane")
    }
    scene.nodes[11]?.kind = SceneKind.box.rawValue
    scene.nodes[12]?.kind = SceneKind.scroll.rawValue
    host.views[12] = secondary
    host.views[11] = nil
    let back = UIView()
    let top = UIView()
    let paint = CALayer()
    host.views[13] = back
    host.layers[14] = paint
    host.views[15] = top
    scene.childMap[11] = [13, 14, 15]
    for id: UInt32 in [13, 14, 15] {
      scene.parents[Int64(id)] = 11
      scene.nodes[id] = .init(kind: SceneKind.box.rawValue)
      host.mount(id, ordering: false)
    }
    func checkStack(_ target: UIView) {
      precondition(
        back.superview === target && top.superview === target && paint.superlayer === target.layer,
        "pane descendants")
      let stack = target.layer.sublayers!
      precondition(
        stack.firstIndex(of: back.layer)! < stack.firstIndex(of: paint)!
          && stack.firstIndex(of: paint)! < stack.firstIndex(of: top.layer)!, "pane order")
    }
    checkStack(targetA)
    syncArrangements(host, rev)
    let front = arrangedParent(host, 11)!
    checkStack(front)
    precondition(front.isOpaque)
    let background = CALayer()
    background.opacity = 0.5
    scene.effect = ExactSceneEffect(opacity: background.opacity)
    host.layers[11] = background
    host.mount(11)
    syncArrangements(host, rev)
    precondition(!front.isOpaque, "translucent pane")
    scene.enabled = false
    syncArrangements(host, rev)
    checkStack(targetA)
    print("Arrangement settings passed")
  }
}
