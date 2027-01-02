import Foundation
import UIKit

// The snapshot and session surface `TabBarHost.swift` reads, for harnesses that compile it alone.

enum SceneTable: UInt32 {
  case covered = 4
  case paint
  case tabbar = 1
  case tabbaritem = 2
  case colourscope = 3
  case label = 6
}

struct ExactSceneLabel {}

enum SceneScopeScheme: UInt32 {
  case inherit = 0
  case light = 1
  case dark = 2
}

enum SceneScopeAccent: UInt32 {
  case inherit = 0
  case auto = 1
  case rgba = 2
}

struct ExactSceneTabBar {
  var node: UInt32
  var outlet: UInt32
  var selected_index: UInt32
  var hidden: UInt32
  var accessory: UInt32
  var item_count: UInt32 = 2
  var minimize: UInt32 = 0
  var adaptive: UInt32 = 0
}

struct ExactSceneEntry {
  var visit: UInt64 = 1
  var node: UInt32 = 1
  var outlet: UInt32 = 10
  var presented_stack: UInt32 = 1
  var column: UInt32 = 0
}

struct ExactSceneTabBarItem {
  var node: UInt32
  var bar: UInt32
  var ordinal: UInt32
  var flags: UInt32
}

struct ExactSceneColourScope {
  var node: UInt32
  var scheme: UInt32
  var accent: UInt32
  var light: UInt32
  var dark: UInt32
}

struct ExactSceneNode {
  var node: UInt32
  var generation: UInt32
}

final class FakeSideTextStore {
  var texts: [UInt64: String] = [:]
}

func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = read(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

func exact_snapshot_side_text(
  _ raw: UnsafeMutableRawPointer?,
  _ table: UInt32,
  _ key: UInt64,
  _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  guard let raw else {
    len.pointee = 0
    return nil
  }
  let store = Unmanaged<FakeSideTextStore>.fromOpaque(raw).takeUnretainedValue()
  let s = store.texts[key] ?? ""
  let bytes = Array(s.utf8)
  len.pointee = bytes.count
  let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: max(1, bytes.count))
  if !bytes.isEmpty { buf.initialize(from: bytes, count: bytes.count) }
  return UnsafePointer(buf)
}

final class Snapshot {
  let sideTexts = FakeSideTextStore()
  var raw: UnsafeMutableRawPointer? { Unmanaged.passUnretained(sideTexts).toOpaque() }
  var all: [UInt32] = []
  var parents: [UInt32: Int64] = [:]
  var names: [UInt32: String] = [:]
  /// What a tab without a label says: all of its text, with the badge.
  var contents: [UInt32: String] = [:]
  var generation: UInt32 = 1
  var photos: [UInt32: CGFloat] = [:]
  func name(_ id: UInt32) -> String { names[id] ?? contents[id] ?? "" }
  var kids: [UInt32: [UInt32]] = [:]
  var tabBarRow: ExactSceneTabBar?
  var itemRows: [UInt32: ExactSceneTabBarItem] = [:]
  var scopeRows: [UInt32: ExactSceneColourScope] = [:]
  var inertNodes: Set<UInt32> = []
  var barCovered: Set<UInt32> = []

  func parent(_ id: UInt32) -> Int64 { parents[id] ?? -1 }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  func inert(_ id: UInt32) -> Bool { inertNodes.contains(id) || barCovered.contains(id) }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { !inertNodes.contains(id) }
  func node(_ id: UInt32) -> ExactSceneNode? {
    ExactSceneNode(node: id, generation: id == 5 ? generation : 1)
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .covered: return photos[id].map { _ in ExactSceneCovered() } as? T
    case .paint: return photos[id].map { ExactScenePaint(radius: $0) } as? T
    case .tabbar:
      guard let row = tabBarRow, row.node == id else { return nil }
      return row as? T
    case .tabbaritem:
      return itemRows[id] as? T
    case .colourscope:
      return scopeRows[id] as? T
    case .label:
      return names[id].map { _ in ExactSceneLabel() } as? T
    }
  }
}

/// The top of the docked keyboard in the screen controller's view.
var keyboardTop: CGFloat?
func openKeyboardMinY(in host: UIView) -> CGFloat? { keyboardTop }
/// Content owners can give the session the whole window without `viewport-fit=cover`.
var ownerViewport = false
func usesOwnerViewport(_: SessionView) -> Bool { ownerViewport }

struct ExactSceneCovered { let whole = 1 }
struct ExactScenePaint { let radius: CGFloat }
#if REMOTE_TAB_ICONS
  typealias Radii = [(CGFloat, CGFloat)]
  func paintRadii(_ p: ExactScenePaint) -> Radii {
    Array(repeating: (p.radius, p.radius), count: 4)
  }
  func roundedBoxPath(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: Radii) -> CGPath
  {
    UIBezierPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerRadius: r[0].0).cgPath
  }
  final class SceneImageView: UIView { func cancelImage() {} }
  @MainActor func syncImageLoadSourceHook(
    _: SessionView, _: UInt32, _: UInt32, _: UInt32, _: String
  ) {}
  @MainActor func notifyImageLoadedHook(
    _ s: SessionView, _: UInt32, _: UInt32, _: UInt32, _: String, _: UIView?, _: CGSize
  ) { s.results.append(true) }
  @MainActor func notifyImageFailedHook(
    _ s: SessionView, _: UInt32, _: UInt32, _: UInt32, _: String, _: UIView?
  ) { s.results.append(false) }
  final class TabImageLoader {
    struct Picture {
      let image: UIImage
      var natural: CGSize { image.size }
    }
    struct Load {
      let url: URL
      let ticket = UUID()
      let done: (Result<Picture, Error>) -> Void
    }
    var loads: [Load] = []
    var cancelled: [UUID] = []
    var cached: Picture?
    var points: CGFloat = 23

    func load(
      _ url: URL, pixels: CGSize, fit: UInt32, scale: CGFloat,
      done: @escaping (Result<Picture, Error>) -> Void
    ) -> UUID {
      precondition(
        fit == 3 && pixels.width == pixels.height
          && pixels.width == ceil(points * scale), "wrong tab image dimensions")
      let request = Load(url: url, done: done)
      loads.append(request)
      if let cached { done(.success(cached)) }
      return request.ticket
    }

    func cancel(_ url: URL, _ ticket: UUID) {
      precondition(loads.contains { $0.url == url && $0.ticket == ticket })
      cancelled.append(ticket)
    }
  }
#endif

final class SessionView: UIView {
  var viewportCover = false
  var reportedPlacement: UInt16?
  var viewportRequests = 0
  func scheduleViewportUpdate() { viewportRequests += 1 }
  #if REMOTE_TAB_ICONS
    var tabPicture: Result<Data?, Error> = .success(nil)
    let imageLoader = TabImageLoader()
    var results: [Bool] = []
    func imageFace(_ id: UInt32) {}
  #endif
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var pendingPops: [UInt32: UIViewController] = [:]
  var navigation: [UInt32: UINavigationController] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var acknowledgement: AnyObject?
  var owner: UIViewController?
  var pressedNodes: [UInt32] = []
  var switchedCount: Int = 0
  func hostViewController() -> UIViewController? { owner }
  func mount(_ id: UInt32, ordering: Bool, framing: Bool) {}
  func frameView(_ v: UIView, _ r: CGRect) { v.frame = r }
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {
    pressedNodes.append(node)
  }
  func makePrimaryNavigationController(outlet: UInt32) -> UINavigationController {
    let nav = UINavigationController()
    nav.delegate = navDelegate
    return nav
  }
  func switchPrimaryNavigation(outlet: UInt32, to nav: UINavigationController) {
    if navigation[outlet] !== nav { switchedCount += 1 }
    navigation[outlet] = nav
  }
  var navDelegate: UINavigationControllerDelegate?
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? {
    UIImage(systemName: key)
  }
  weak var outletMount: UIView?
  var placements: [UInt32: UIView] = [:]
  var frames: [UInt32: CGRect] = [:]
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    (placements[id] ?? outletMount).map { ($0, frames[id] ?? $0.bounds) }
  }
  var layers: [UInt32: CALayer] = [:]
  var mountedRoots: [UInt32] = []
  var pages: Set<UInt32> = []
  var entryByNode: [UInt32: Bool] { Dictionary(uniqueKeysWithValues: pages.map { ($0, true) }) }
  var ranks: [UInt32: CGFloat] = [:]
  func mountedRank(_ id: UInt32, _: Snapshot) -> CGFloat { ranks[id] ?? 0 }
  var splitCounts: [UInt32: Int] = [:]
  var secondaryNavs: [(outlet: UInt32, column: UInt32, nav: UINavigationController)] = []
  func splitColumnCount(_ outlet: UInt32) -> Int { splitCounts[outlet] ?? 0 }
  var columnWidth: CGFloat?
  func layoutSplitColumns(_ outlet: UInt32) {
    if let columnWidth { navigation[outlet]?.view.frame.size.width = columnWidth }
  }
  func splitColumnNavs() -> [UINavigationController] { secondaryNavs.map(\.nav) }
  func splitColumnOwner(_ nav: UINavigationController) -> (outlet: UInt32, column: UInt32)? {
    secondaryNavs.first { $0.nav === nav }.map { ($0.outlet, $0.column) }
  }
  var groups: [UInt32: [ExactSceneEntry]] = [:]
  func entryGroups() -> [UInt32: [ExactSceneEntry]] { groups }
  func layoutEntries() {}
  func packedControlColour(_ light: UInt32, _ dark: UInt32) -> UIColor {
    UIColor { traits in
      let n = traits.userInterfaceStyle == .dark ? dark : light
      return UIColor(
        red: CGFloat(n >> 24 & 255) / 255, green: CGFloat(n >> 16 & 255) / 255,
        blue: CGFloat(n >> 8 & 255) / 255, alpha: CGFloat(n & 255) / 255)
    }
  }
}
