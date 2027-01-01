import Foundation
import UIKit

enum SceneTable: UInt32 {
  case chrome = 1
  case chromeitem = 2
  case node = 6
  case covered = 3
  case paint = 4
  case textcolour = 5
  case shortcut = 7
  case menucommand = 8
  case authored = 9
  case label = 10
  case colourscope = 11
  case heading = 12
}

enum SceneScopeScheme: UInt32 { case inherit, light, dark }

struct ExactSceneHeading {}

struct ExactSceneColourScope { var scheme: UInt32 }

struct ExactSceneTextColour {
  var light: UInt32
  var dark: UInt32
}

struct ExactSceneTextStyle { var weight: UInt32 }

func sceneButtonFace(_ scene: Snapshot, _ id: UInt32) -> ButtonFaceOverride? {
  scene.faceReads += 1
  return scene.faces[id]
}

struct ExactScenePaint {
  var background_light: UInt32 = 0x0000_ffff
  var background_dark: UInt32 = 0xff00_00ff
  var top_left_x: Float = 18
  var top_left_y: Float = 18
  var top_right_x: Float = 18
  var top_right_y: Float = 18
  var bottom_right_x: Float = 18
  var bottom_right_y: Float = 18
  var bottom_left_x: Float = 18
  var bottom_left_y: Float = 18
}

struct ExactSceneChrome {
  var node: UInt32
  var bar: UInt32
  var mode: UInt32
  var title_mode: UInt32
  var scroll: UInt32
  var header: UInt32
  var back: UInt32 = 0
  var title_weight: UInt32 = 0
  var subtitle: UInt32 = 0
}

struct ExactSceneRemoval { let table: UInt32, key: UInt64 }

struct ExactSceneChromeItem {
  var node: UInt32
  var route: UInt32
  var header: UInt32
  var ordinal: UInt32
  var flags: UInt32
  var results: UInt32 = 0
}

struct ExactSceneLabel {}

struct ExactSceneCovered {
  var node: UInt32
  var whole: UInt32
}

enum SceneState {
  static let horizontalGroup: UInt32 = 1
  static let compactGroup: UInt32 = 2
}

enum SceneRole { case none, group }
enum SceneKind: UInt32 { case button, field, box, image, text, select }

enum SceneFlag {
  static let authoredInert: UInt32 = 1 << 9
  static let pressable: UInt32 = 1
  static let disabled: UInt32 = 2
}

struct ExactSceneNode {
  var kind = SceneKind.button.rawValue
  var node: UInt32
  var generation: UInt32
  var flags: UInt32 = 0
  var width: Float = 0
  var height: Float = 0
}

@MainActor func barMenuFlag(_ host: SessionView, _ id: UInt32) -> UInt32 { 0 }
@MainActor func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? {
  nil
}

final class FakeSideStore {
  var texts: [UInt64: String] = [:]
  var lastData: NSData?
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
  let store = Unmanaged<FakeSideStore>.fromOpaque(raw).takeUnretainedValue()
  let composite = (UInt64(table) << 32) | key
  let s = store.texts[composite] ?? ""
  let bytes = Array(s.utf8)
  len.pointee = bytes.count
  guard !bytes.isEmpty else { return nil }
  let data = NSData(bytes: bytes, length: bytes.count)
  store.lastData = data
  return data.bytes.assumingMemoryBound(to: UInt8.self)
}

typealias NativeTarget = UInt32
enum SceneNativeEvent { case controlchange }

final class Snapshot {
  struct Header { var revision: UInt64 = 0 }
  var header = Header()
  func name(_ id: UInt32) -> String {
    id == 40 ? "Text size" : id == 23 ? "Restore" : id == 22 ? "Edit" : id == 60 ? "Views" : ""
  }
  var subtitles: [UInt32: String] = [:]
  func text(_ id: UInt32) -> String { subtitles[id] ?? "" }
  let store = FakeSideStore()
  var raw: UnsafeMutableRawPointer? { Unmanaged.passUnretained(store).toOpaque() }
  var compact = false
  var groups: Set<UInt32> = []
  func role(_ id: UInt32) -> SceneRole { groups.contains(id) ? .group : .none }
  var kids: [UInt32: [UInt32]] = [:]
  var chromes: [UInt32: ExactSceneChrome] = [:]
  var chromeItems: [UInt32: ExactSceneChromeItem] = [:]
  var kinds: [UInt32: SceneKind] = [:]
  var colours: [UInt32: ExactSceneTextColour] = [:]
  var faceReads = 0
  var faces: [UInt32: ButtonFaceOverride] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  var covered: [UInt32: ExactSceneCovered] = [:]
  var schemes: [UInt32: SceneScopeScheme] = [:]
  var entries: [ExactSceneEntry] = []
  var mounting: [UInt32] = []
  var all: [UInt32] {
    mounting + Array(chromes.keys) + Array(covered.keys)
      + chromeItems.keys.filter { !mounting.contains($0) }
  }
  var hidden: UInt32?
  func displayNone(_ id: UInt32) -> Bool { hidden == id }
  var labelled: Set<UInt32> = []
  func nativeTarget(_ id: UInt32) -> NativeTarget? { id }
  var blockedTargets: Set<UInt32> = []
  var inertNodes: Set<UInt32> = []
  var authoredInertNodes: Set<UInt32> = []
  var generations: [UInt32: UInt32] = [:]

  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }
  var gearPoints: Float = 24
  func font(_ id: UInt32) -> Float? { id == 91 ? gearPoints : nil }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  func inert(_ id: UInt32) -> Bool { inertNodes.contains(id) }
  func node(_ id: UInt32) -> ExactSceneNode? {
    ExactSceneNode(
      kind: (kinds[id] ?? .button).rawValue, node: id, generation: generations[id] ?? 7,
      flags: authoredInertNodes.contains(id) ? SceneFlag.authoredInert : SceneFlag.pressable)
  }
  func parent(_ id: UInt32) -> Int64 {
    kids.first { $0.value.contains(id) }.map { Int64($0.key) } ?? -1
  }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    node(id)?.generation == generation && !blockedTargets.contains(id)
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .heading: return id == 66 ? ExactSceneHeading() as? T : nil
    case .chrome: return chromes[id] as? T
    case .chromeitem: return chromeItems[id] as? T
    case .node: return node(id) as? T
    case .covered: return covered[id] as? T
    case .textcolour: return colours[id] as? T
    case .paint: return paints[id] as? T
    case .menucommand: return menu[id] as? T
    case .label: return labelled.contains(id) ? ExactSceneLabel() as? T : nil
    case .colourscope: return schemes[id].map { ExactSceneColourScope(scheme: $0.rawValue) } as? T
    case .authored:
      return groups.contains(id) ? ExactSceneAuthored(state: compact ? 3 : 1) as? T : nil
    case .shortcut: return nil
    }
  }
  var menu = [UInt32: ExactSceneMenuCommand]()
}

func shortcutMenuOnly(_ scene: Snapshot, _ id: UInt32) -> Bool { false }

func shortcutBarItem(_ scene: Snapshot, _ id: UInt32) -> Bool {
  scene.row(id, .chromeitem) as ExactSceneChromeItem? != nil
}

@MainActor func shortcutEditor(_ host: SessionView) -> UITextInput? { host.editor }

final class AppDelegate: UIResponder, UIApplicationDelegate {}

private final class RecordingItem: UINavigationItem {
  var writes = 0
  var centerWrites = 0
  override var centerItemGroups: [UIBarButtonItemGroup] { didSet { centerWrites += 1 } }
  override var leftBarButtonItems: [UIBarButtonItem]? { didSet { writes += 1 } }
  override var rightBarButtonItems: [UIBarButtonItem]? { didSet { writes += 1 } }
}

private final class RecordingPage: UIViewController {
  let bar = RecordingItem()
  override var navigationItem: UINavigationItem { bar }
}

final class BarNavigation: UINavigationController {
  var sheet: UISheetPresentationController?
  override var presentingViewController: UIViewController? { sheet?.presentingViewController }
  override var sheetPresentationController: UISheetPresentationController? { sheet }
  var swipe: BackTransition?
  override var transitionCoordinator: UIViewControllerTransitionCoordinator? { swipe }
}

typealias LaunchScreen = UIViewController
class ScreenController: ClockScreen {
  var soleSession: SessionView?
}

final class FakeModals {
  var navigation: [UInt32: UINavigationController] = [:]
}

@MainActor
func arrangementOwnsBar(_ host: SessionView, _ controller: UIViewController) -> Bool {
  host.arrangementOwner === controller
}

struct LoadedImage { let image: UIImage }

final class MarkLoader {
  var pixels = CGSize.zero
  var source = ""
  var pending: [(Result<LoadedImage, Error>) -> Void] = []
  func loadAsset(
    _ name: String, pixels: CGSize, done: @escaping (Result<LoadedImage, Error>) -> Void
  ) {
    self.pixels = pixels
    source = name
    pending.append(done)
  }
}

final class SessionView: UIView {
  let imageLoader = MarkLoader()
  var markSource = "assets/mark.png"
  func currentImageSource(_ scene: Snapshot, _ id: UInt32) -> String {
    id == 65 ? markSource : ""
  }
  weak var arrangementOwner: UIViewController?
  let editor = BarEditor()
  var identity: UInt64 = 1
  var menuWindow: MenuWindow?
  var dialogues: MenuDialogs?
  var snapshot: Snapshot?
  var publishedMenu: UIMenu?
  var mountedRoots: [UInt32] = []
  func mount(
    _ id: UInt32, ordering: Bool, tail: Bool, framing: Bool,
    lastView: inout [ObjectIdentifier: UIView], lastLayer: inout [ObjectIdentifier: CALayer]
  ) -> Bool { false }
  var viewport: CGSize { bounds.size }
  var viewportOutlet: UInt32? = 1
  var navigation: [UInt32: UINavigationController] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  let modals = FakeModals()
  var entriesByOutlet: [UInt32: [ExactSceneEntry]] = [:]
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var renamed: [(UInt32, String)] = []
  func nativeInput(_ id: NativeTarget, _ kind: SceneNativeEvent, value: String) {
    renamed.append((id, value))
  }
  var pressed: [(UInt32, UInt32)] = []
  var glassItems = Set<UInt32>()
  var projectedSubtitles: [String?] = []
  var moduleItem: UIBarButtonItem?
  var projectedButton: String?
  var projectedTint: UIColor?
  var projectedBadge = false
  var modal: ExactSceneEntry?
  weak var projectedModal: UIViewController?

  func packedColour(_ light: UInt32, _ dark: UInt32, in traits: UITraitCollection? = nil)
    -> UIColor
  {
    if traits?.userInterfaceStyle == .dark { return .black }
    return light == 0x0000_ffff ? .blue : .red
  }
  var symbolPoints: CGFloat = 0
  func entryGroups() -> [UInt32: [ExactSceneEntry]] { entriesByOutlet }
  func modalEntryGroups() -> [(
    group: UInt32, outlet: UInt32, presentation: Int, entries: [ExactSceneEntry]
  )] { modal.map { [(9, 1, 0, [$0])] } ?? [] }
  func splitColumnNav(_ outlet: UInt32, _ col: UInt32) -> UINavigationController? { nil }
  func allowZeroScrollSeed() -> Bool { false }
  func attachStack(_ nav: UINavigationController, to target: UIView) {
    target.addSubview(nav.view)
  }
  func worked(_ name: String, _ id: UInt32) {}
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {
    pressed.append((node, generation))
  }
}

@MainActor func barHasGlass(_ host: SessionView, _ id: UInt32) -> Bool {
  host.glassItems.contains(id)
}

@MainActor func layoutSearchPanes(_ host: SessionView) {}
@MainActor func searchSidebar(_ host: SessionView, _ outlet: UInt32, _ frame: CGRect) -> CGRect {
  frame
}
@MainActor func tabBarOwnsOutletHook(_ host: SessionView, _ outlet: UInt32) -> Bool { false }
@MainActor func layoutTabBarHostHook(_ host: SessionView) {}
@MainActor func restoreExitOrderHook(_ host: SessionView) {}
@MainActor func updateFormSheetHeights(_ host: SessionView) {}
@MainActor func columnContainer(_ nav: UINavigationController) -> UIViewController { nav }

extension SessionView {
  func placement(_ id: UInt32) -> (UIView, CGRect)? { nil }
  func mountOrder(_ ids: [UInt32]) -> [UInt32] { ids }
  func layoutSplitColumns(_ outlet: UInt32) {}
  func splitColumnCount(_ outlet: UInt32) -> Int { 1 }
  func splitColumnNavs() -> [UINavigationController] { [] }
  func splitColumnOwner(_ nav: UINavigationController) -> (outlet: UInt32, column: UInt32)? { nil }
}

@main
@MainActor
struct ChromeBarItemsMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    let session = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let snap = Snapshot()
    session.snapshot = snap

    #if CUSTOMIZATION
      checkCustomization(session, snap)
    #elseif BUTTON
      if #available(iOS 27, *) { print("CHROME_PRIORITY") }
      checkBadgeLists()
      checkBarItems(session, snap)
    #else
      checkConfirmation(session, snap)
      print("CONFIRMATION_PASSED")
    #endif
  }

  @available(iOS 27.1, *)
  static func checkAxis(_ project: (UInt32) -> UIBarButtonItem?) {
    let cases: [(UInt32, UIBarButtonItem.AxisBehavior)] = [
      (1, .horizontalOnly), (2, .verticalPreferred), (0, .automatic),
    ]
    for (wire, expected) in cases {
      check(project(wire << 18)?.axisBehavior == expected, "stale bar axis")
    }
  }

  static func checkConfirmation(_ session: SessionView, _ snap: Snapshot) {
    let sheet = UIViewController()
    session.controllers[3] = sheet
    session.modals.navigation[9] = UINavigationController(rootViewController: sheet)
    session.modal = ExactSceneEntry(visit: 3, node: 30, outlet: 1, column: 0)
    snap.entries.append(session.modal!)
    snap.chromes[30] = ExactSceneChrome(
      node: 30, bar: 0, mode: 0, title_mode: 0, scroll: 0, header: 32)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 34] = "4:Done0:0:"
    // The last edit replaces Cancel without changing either label or disabling Done.
    for (cancel, enabled) in [(UInt32(33), false), (33, true), (35, true)] {
      snap.kids[32] = [cancel, 34]
      snap.chromeItems[33] = nil
      snap.chromeItems[cancel] = ExactSceneChromeItem(
        node: cancel, route: 30, header: 32, ordinal: 0, flags: 0)
      snap.chromeItems[34] = ExactSceneChromeItem(
        node: 34, route: 30, header: 32, ordinal: 0, flags: (1 << 12) | (enabled ? 1 : 3))
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | UInt64(cancel)] =
        "6:Cancel0:0:"
      session.applyModalChrome()
      check(session.projectedModal === sheet, "module missed a modal route")
      guard let done = sheet.navigationItem.rightBarButtonItem else {
        fatalError("missing confirmation")
      }
      check(done.isEnabled == enabled && done.title == "Done", "stale confirmation")
      if #available(iOS 26, *) {
        check(done.style == .prominent, "missing confirmation prominence")
      }
    }
    // Close becomes Cancel in place, beside a confirmation with and without a title.
    let texts = UInt64(SceneTable.chromeitem.rawValue) << 32
    for (role, named, title, words) in [
      (UInt32(1), "0:0:0:", "", ["Close", "Done"]),
      (1, "0:0:11:Close Draft", "9:Save Deck", ["Close Draft", "Save Deck"]),
      (2, "0:0:0:", "", ["Cancel", "Done"]),
    ] {
      snap.kids[32] = [33, 34]
      snap.chromeItems[35] = nil
      snap.chromeItems[33] = ExactSceneChromeItem(
        node: 33, route: 30, header: 32, ordinal: 0, flags: role << 13)
      snap.chromeItems[34] = ExactSceneChromeItem(
        node: 34, route: 30, header: 32, ordinal: 0, flags: 1 | 3 << 13)
      snap.store.texts[texts | 33] = named
      snap.store.texts[texts | 34] = title.isEmpty ? "0:0:0:" : "\(title)0:0:"
      session.applyModalChrome()
      let bar = sheet.navigationItem
      guard let leave = bar.leftBarButtonItem, let save = bar.rightBarButtonItem else {
        fatalError("missing system button")
      }
      check([leave, save].map(\.accessibilityLabel) == words, "a system button lost its name")
      check(overflowCommands([leave, save]).map(\.title) == words, "lost overflow role labels")
      let entry = leave.menuRepresentation as? UIAction
      check(
        entry?.title == (words[0] == "Close Draft" ? "Close Draft" : nil),
        "the overflow menu lost the app's name")
      entry?.performWithSender(nil, target: nil)
      check(session.pressed.map(\.0) == (entry == nil ? [] : [33]), "the entry did not press")
      session.pressed.removeAll()
      // UIKit draws the symbol of its own button. Any other button needs a title or an image.
      check(leave.title == nil && leave.image == nil, "Close is not the system button")
      check(save.title == (title.isEmpty ? nil : "Save Deck"), "a title must replace the symbol")
      if #available(iOS 26, *) {
        check(save.style == .prominent, "missing confirmation prominence")
        check(leave.style != .prominent, "Close must not look like the confirmation")
      }
    }
    if #available(iOS 27.1, *) {
      checkAxis { flags in
        snap.chromeItems[34]?.flags = 1 | 3 << 13 | flags
        session.applyModalChrome()
        return sheet.navigationItem.rightBarButtonItem
      }
    }
    // An app's own symbol stays, and the overflow menu cannot press a disabled button.
    for (spec, name, own) in [
      ("0:0:11:Close Draft", "Close Draft", false), ("0:6:pencil0:", "Close", true),
    ] {
      snap.chromeItems[33] = ExactSceneChromeItem(
        node: 33, route: 30, header: 32, ordinal: 0, flags: 2 | 1 << 13)
      snap.store.texts[texts | 33] = spec
      session.applyModalChrome()
      guard let leave = sheet.navigationItem.leftBarButtonItem else {
        fatalError("missing disabled button")
      }
      check(!leave.isEnabled && leave.accessibilityLabel == name, "a disabled button lost its name")
      let entry = leave.menuRepresentation as? UIAction
      check((leave.image != nil) == own && (entry == nil) == own, "the app's symbol was replaced")
      check(entry?.attributes.contains(.disabled) ?? true, "a disabled button's entry can press")
    }
    snap.chromes[30] = nil
    snap.kids[32] = nil
    snap.chromeItems[33] = nil
    snap.chromeItems[34] = nil
    snap.entries.removeLast()
    session.modal = nil
    session.modals.navigation[9] = nil
    session.controllers[3] = nil
  }

  static func checkPlacement() {
    let session = SessionView(frame: .zero)
    let snap = Snapshot()
    session.snapshot = snap
    let detailVC = UIViewController()
    let nav = BarNavigation(rootViewController: detailVC)
    session.navigation[1] = nav
    session.controllers[2] = detailVC
    snap.entries = [ExactSceneEntry(visit: 2, node: 20, outlet: 1, column: 0)]
    session.entriesByOutlet[1] = snap.entries
    session.views[21] = UIView()
    snap.kids[21] = [22, 23, 24, 25]
    snap.chromes[20] = ExactSceneChrome(
      node: 20, bar: 0, mode: 0, title_mode: 0, scroll: 0, header: 21)
    snap.covered[21] = ExactSceneCovered(node: 21, whole: 1)
    for (offset, title) in ["Undo", "Done", "Archive", "Share"].enumerated() {
      let id = UInt32(offset + 22)
      snap.chromeItems[id] = ExactSceneChromeItem(
        node: id, route: 20, header: 21, ordinal: UInt32(offset), flags: 1)
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | UInt64(id)] =
        "\(title.utf8.count):\(title)0:0:"
    }
    let screen = ScreenController()
    screen.soleSession = session
    snap.store.texts[(UInt64(SceneTable.shortcut.rawValue) << 32) | 25] = "Meta+Shift+S"
    let navigation = detailVC.navigationItem
    snap.chromeItems[22]?.flags = 1 | 2 << 21
    snap.chromeItems[23]?.flags = 1 | 1 << 23
    snap.chromeItems[24]?.flags = 3 | 2 << 23
    session.applyNavigationChrome(changed: true, coverage: [21])
    let search = UISearchController(searchResultsController: nil)
    navigation.searchController = search
    search.searchBar.text = "draft"
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 834, height: 900))
    window.rootViewController = nav
    window.isHidden = false
    window.layoutIfNeeded()
    UIView.performWithoutAnimation { search.isActive = true }
    for (step, width) in [834, 375, 375, 834].enumerated() {
      nav.view.frame = CGRect(x: 0, y: 0, width: width, height: 900)
      if #available(iOS 17, *), step == 2 {
        nav.traitOverrides.preferredContentSizeCategory = .accessibilityExtraExtraExtraLarge
      }
      nav.view.layoutIfNeeded()
      check(
        navigation.pinnedTrailingGroup?.barButtonItems.first?.title == "Done"
          && navigation.additionalOverflowItems != nil
          && navigation.rightBarButtonItems?.compactMap(\.title) == ["Share", "Undo"]
          && search.isActive && search.searchBar.text == "draft",
        "lost reserved navigation commands")
      let chords = screen.keyCommands?.filter { $0.input == "s" } ?? []
      check(chords.count == 1, "missing or duplicate Share")
      _ = screen.perform(chords[0].action, with: chords[0])
      check(session.pressed.map { $0.0 } == [25], "Share must fire once")
      session.pressed.removeAll()
    }
    let archive = session.projectedBarItems[24]!
    check(
      session.sharingBarItem(24, in: window)?.1 === archive,
      "overflow command lost its menu owner")
    check(barPopoverSource(archive) === nav.navigationBar, "overflow must anchor on the bar")
    archive.isEnabled = true
    archive.menu = UIMenu(children: [UIAction(title: "Move") { _ in }])
    let submenu = overflowCommands([archive]).first as? UIMenu
    check(submenu?.children.last?.title == "Move", "lost overflow submenu")
    archive.menu = nil
    archive.isEnabled = false
    UIView.performWithoutAnimation { search.isActive = false }
    navigation.searchController = nil
    if #available(iOS 17, *) {
      nav.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
    }
    func overflow() -> UIAction {
      overflowCommands([session.projectedBarItems[24]!]).first as! UIAction
    }
    check(
      overflow().title == "Archive" && overflow().attributes.contains(.disabled),
      "disabled overflow command lost its name or state")
    snap.chromeItems[24]?.flags = 1 | 2 << 23
    session.applyNavigationChrome(changed: true, coverage: [21])
    let stale = overflow()
    snap.generations[24] = 8
    session.applyNavigationChrome(changed: true, coverage: [21])
    stale.performWithSender(nil, target: nil)
    overflow().performWithSender(nil, target: nil)
    check(
      session.pressed.map { $0.0 } == [24] && session.pressed.first?.1 == 8,
      "overflow dispatched a stale generation")
    session.pressed.removeAll()
    snap.chromeItems[23]?.flags = 1
    snap.chromeItems[24]?.flags = 1
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(
      navigation.pinnedTrailingGroup == nil && navigation.additionalOverflowItems == nil,
      "retired commands still occupy the navigation bar")
    checkCenter(session, snap, navigation)
    window.isHidden = true
    window.rootViewController = nil
    let module = UIDeferredMenuElement.uncached { $0([]) }
    navigation.additionalOverflowItems = module
    snap.chromeItems[22]?.flags = 1
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(navigation.additionalOverflowItems === module, "lost module overflow commands")
    snap.kids[21] = [40]
    snap.groups = [40]
    snap.labelled.insert(40)
    snap.kids[40] = [22, 23, 24]
    snap.chromeItems[22]?.flags = 3
    for (offset, title) in ["Smaller", "Reset", "Larger"].enumerated() {
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | UInt64(offset + 22)] =
        "\(title.utf8.count):\(title)0:0:"
    }
    window.rootViewController = nav
    window.isHidden = false
    window.layoutIfNeeded()
    for compact in [false, true] {
      snap.compact = compact
      session.applyNavigationChrome(changed: true, coverage: [21])
      let group = navigation.trailingItemGroups.first
      let buttons = group?.barButtonItems ?? []
      let representative = compact ? buttons.first : group?.representativeItem
      check(buttons.count == (compact ? 1 : 3), "wrong text size presentation")
      if !compact { check(buttons.first?.isEnabled == false, "Smaller enabled") }
      guard representative?.title == "Text size",
        let commands = representative?.menu?.children as? [UIAction],
        commands.map(\.title) == ["Smaller", "Reset", "Larger"]
      else {
        check(false, "missing text size commands")
        return
      }
      check(
        session.showsActionItem(23, in: window) && !session.showsActionItem(22, in: window),
        "wrong grouped accessibility actions")
      let reset = session.projectedBarItems[23]!
      check(session.sharingBarItem(23, in: window)?.1 === reset, "missing grouped share action")
      if compact {
        check(barPopoverSource(reset) === representative, "wrong compact anchor")
      }
      check(commands[0].attributes.contains(.disabled), "Smaller enabled in menu")
      commands[1].performWithSender(navigation, target: nil)
      check(session.pressed.map { $0.0 } == [23], "Reset must run once")
      session.pressed.removeAll()
    }
    checkHeaderSelect(session, snap, navigation)
    window.isHidden = true
    window.rootViewController = nil
    let extra = UIBarButtonItem(title: "Module")
    session.moduleItem = extra
    session.notifyNavigationObservers(detailVC)
    session.moduleItem = nil
    check(
      navigation.trailingItemGroups.flatMap(\.barButtonItems).map(\.title) == [
        "Text size", "Module",
      ], "module replaced group")
    snap.kids[23] = [50]
    snap.kinds[50] = .box
    snap.paints[50] = ExactScenePaint()
    for label in ["Reset", "Default"] {
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 23] =
        "0:0:\(label.utf8.count):\(label)"
      session.applyNavigationChrome(changed: true, coverage: [21])
      let menu = navigation.trailingItemGroups.first?.barButtonItems.first?.menu
      check(menu?.children[1].title == label, "compact badge kept a stale label")
    }
    let inner = UIBarButtonItem(title: "Inner")
    let options = UIBarButtonItem(title: "Options")
    let restore = preserveBarGroups(navigation)
    navigation.leftBarButtonItems = [options]
    navigation.rightBarButtonItems = [extra, inner]
    restore?()
    check(
      navigation.leadingButtons == [options]
        && navigation.trailingButtons?.prefix(2).elementsEqual([extra, inner]) == true,
      "lost module items on an empty side or beside a group")
    navigation.leadingItemGroups = []
    let inside = navigation.trailingItemGroups.remove(at: 1)
    navigation.trailingItemGroups.insert(inside, at: 0)
    snap.compact = false
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(
      navigation.trailingItemGroups.map { $0.barButtonItems.count } == [1, 3, 1],
      "module split expanded group")
    navigation.trailingItemGroups.removeAll { $0.barButtonItems.contains(inner) }
    snap.compact = true
    let readout = ProjectedBarButton()
    readout.owner = detailVC
    readout.customView = UILabel()
    navigation.leadingItemGroups = [
      UIBarButtonItemGroup(barButtonItems: [readout], representativeItem: nil)
    ]
    navigation.leftItemsSupplementBackButton = true
    readout.detachReadout()
    check(
      navigation.leadingItemGroups.isEmpty && !navigation.leftItemsSupplementBackButton,
      "detached readout left an empty group or supplemented Back")
    readout.customView = UILabel()
    navigation.trailingItemGroups.append(
      UIBarButtonItemGroup(barButtonItems: [readout], representativeItem: nil))
    readout.detachReadout()
    check(
      navigation.trailingItemGroups.map { $0.barButtonItems.count } == [3, 1],
      "trailing readout changed its neighbours")
    snap.kids[21] = [40, 60]
    snap.groups.insert(60)
    snap.labelled.insert(60)
    snap.kids[40] = [22, 23]
    snap.kids[60] = [24, 25]
    func updateGroups() {
      session.applyNavigationChrome(changed: true, coverage: [21])
    }
    snap.chromeItems[23]?.flags = 3
    updateGroups()
    let trailing = navigation.trailingItemGroups.flatMap(\.barButtonItems)
    check(trailing.map(\.title) == ["Text size", "Views", "Module"], "trailing group order")
    check(!trailing[0].isEnabled, "empty compact menu enabled")
    snap.chromeItems[23]?.flags = 1
    updateGroups()
    check(
      navigation.trailingItemGroups.first?.barButtonItems.first?.isEnabled == true,
      "menu stayed disabled")
    snap.labelled = []
    updateGroups()
    check(
      navigation.trailingItemGroups.isEmpty && navigation.rightBarButtonItems?.first === extra
        && navigation.rightBarButtonItems?.contains(session.projectedBarItems[23]!) == true,
      "lost ordinary or module button")
    snap.labelled = [40]
    for flags: UInt32 in [1 << 6, 1 | (1 << 23), 1 | (2 << 23)] {
      snap.chromeItems[22]?.flags = flags
      snap.chromeItems[23]?.flags = flags
      updateGroups()
      check(navigation.trailingItemGroups.isEmpty, "placed actions grouped the navigation bar")
    }
    snap.labelled = [40, 60]
    snap.chromeItems[22]?.flags = 2
    snap.chromeItems[23]?.flags = 0
    updateGroups()
    check(
      navigation.leadingItemGroups.first?.barButtonItems.first?.title == "Text size",
      "lost leading group")
    check(navigation.trailingItemGroups.last?.barButtonItems.last === extra, "lost module")
    snap.kids[21] = []
    updateGroups()
    check(
      navigation.leadingItemGroups.isEmpty && navigation.trailingItemGroups.isEmpty
        && navigation.rightBarButtonItems == [extra], "stale hidden group")
  }

  static func checkBadgeLists() {
    let session = SessionView()
    let snap = Snapshot()
    session.snapshot = snap
    let page = RecordingPage()
    let chrome = ExactSceneChrome(node: 20, bar: 0, mode: 0, title_mode: 0, scroll: 0, header: 21)
    snap.kids = [21: [22], 22: [25], 25: [26]]
    snap.kinds = [25: .box, 26: .image]
    session.views[26] = UIImageView()
    snap.paints[25] = ExactScenePaint()
    snap.chromeItems[22] = ExactSceneChromeItem(
      node: 22, route: 20, header: 21, ordinal: 0, flags: 0)
    func project(_ label: String) -> UIBarButtonItem {
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 22] =
        "0:0:\(label.utf8.count):\(label)"
      session.applyChromeBarItems(page, routeNode: 20, chrome: chrome, in: snap)
      return page.bar.leftBarButtonItem!
    }
    let first = project("Draft")
    let writes = page.bar.writes
    check(project("Menu") === first && page.bar.writes == writes, "relabel rewrote the bar lists")
    snap.chromeItems[22]?.flags = 1 << 13
    for label in ["Close Draft", "Close Menu", "", "Close File"] {
      let close = project(label)
      let word = label.isEmpty ? "Close" : label
      check(close.accessibilityLabel == word, "role badge lost its name")
      check(
        (close.menuRepresentation as? UIAction)?.title == (label.isEmpty ? nil : word),
        "stale overflow role label")
    }
    snap.paints[25] = nil
    refreshChromeBadges(session, [22], [])
    check(page.bar.leftBarButtonItem?.title == nil, "system role acquired a title")
  }

  static func checkBarItems(_ session: SessionView, _ snap: Snapshot) {
    let rootVC = UIViewController()
    let detailVC = UIViewController()
    detailVC.view = BarPageView()
    let nav = BarNavigation(rootViewController: rootVC)
    nav.setViewControllers([rootVC, detailVC], animated: false)
    session.navigation[1] = nav
    session.controllers[1] = rootVC
    session.controllers[2] = detailVC
    session.entriesByOutlet[1] = [
      ExactSceneEntry(visit: 1, node: 10, outlet: 1, column: 0),
      ExactSceneEntry(visit: 2, node: 20, outlet: 1, column: 0),
    ]

    snap.entries = session.entriesByOutlet[1]!

    // Detail route (node 20) has header (node 21) -> [leading 22, trailing 23 ("Restore"), trailing 24 (gear)]
    let headerView = UIView()
    session.views[21] = headerView
    let child = UIView()
    session.setContainerElements(headerView, [child], forAutomation: false)
    func automationChildren() -> [Any] {
      fatalError("a build without test identifiers traversed automation children")
    }
    session.setAutomationElements(headerView, automationChildren())
    check(
      (headerView.accessibilityElements?.first as? UIView) === child,
      "VoiceOver must keep its child")
    check(
      session.identifiedContainer(21, forAutomation: true, children: automationChildren) == nil,
      "a build without test identifiers must omit automation markers")
    snap.kids[21] = [22, 23, 24]
    snap.chromes[20] = ExactSceneChrome(
      node: 20, bar: 0, mode: 0, title_mode: 0, scroll: 0, header: 21)
    snap.covered[21] = ExactSceneCovered(node: 21, whole: 1)
    snap.store.texts[(UInt64(SceneTable.chrome.rawValue) << 32) | 20] = "Detail"
    snap.chromeItems[22] = ExactSceneChromeItem(
      node: 22, route: 20, header: 21, ordinal: 0, flags: 0)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 22] = "4:Edit0:4:Edit"
    snap.chromeItems[23] = ExactSceneChromeItem(
      node: 23, route: 20, header: 21, ordinal: 0, flags: 1)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 23] = "7:Restore0:0:"
    snap.chromeItems[24] = ExactSceneChromeItem(
      node: 24, route: 20, header: 21, ordinal: 1, flags: 1)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 24] =
      "0:9:gearshape8:Settings"

    snap.kids[24] = [91]
    snap.colours[24] = ExactSceneTextColour(light: 0xff00_00ff, dark: 0x0000_ffff)
    snap.faces[24] = ButtonFaceOverride(style: borderedProminentStyle)
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(headerView.isHidden, "authored header view must be hidden when covered by native bar")
    check(detailVC.title == "Detail", "native title must match header heading")

    check(
      detailVC.navigationItem.leftItemsSupplementBackButton,
      "leading items must supplement Back button")
    let leftItems = detailVC.navigationItem.leftBarButtonItems ?? []
    check(
      leftItems.count == 1 && leftItems[0].title == "Edit",
      "expected 1 leading item 'Edit', got \(leftItems.count)")

    func checkGear(_ points: CGFloat) {
      let expected = UIImage(
        systemName: "gearshape", withConfiguration: UIImage.SymbolConfiguration(pointSize: points))
      let gear = detailVC.navigationItem.rightBarButtonItem?.image
      check(gear != nil && gear?.size == expected?.size, "wrong gear size at \(points) points")
    }
    checkGear(24)
    snap.gearPoints = 16
    session.applyNavigationChrome(changed: false, coverage: [], touched: [91], ancestors: [24])
    checkGear(16)
    checkTitles(session, nav.navigationBar, detailVC.navigationItem)

    let screen = ScreenController()
    screen.soleSession = session
    let shortcut = (UInt64(SceneTable.shortcut.rawValue) << 32) | 23
    snap.store.texts[shortcut] = "Meta+Shift+S Control+Enter Cmd+Shift+s Meta++ Bad+S"
    let edit = (UInt64(SceneTable.shortcut.rawValue) << 32) | 22
    snap.store.texts[edit] = "Meta+Shift+S"
    snap.mounting = [23, 22]
    let commands = screen.keyCommands ?? []
    let matches = commands.filter { $0.input == "s" }
    guard let restore = matches.first else {
      check(false, "missing header key command")
      return
    }
    check(matches.count == 1, "duplicate shortcut")
    check(
      restore.modifierFlags == [.command, .shift] && restore.title == "Restore", "header chord")
    check(commands.contains { $0.input == "+" && $0.modifierFlags == .command }, "plus shortcut")
    check(commands.contains { $0.input == "\r" && $0.modifierFlags == .control }, "second chord")
    session.editor.setMarkedText("draft", selectedRange: NSRange(location: 5, length: 0))
    check(session.editor.markedTextRange != nil, "missing composition")
    _ = screen.perform(restore.action, with: restore)
    check(
      session.editor.markedTextRange == nil && session.editor.text == "draft", "marked shortcut")
    check(session.pressed.count == 1 && session.pressed.first?.0 == 23, "shortcut press")
    session.pressed.removeAll()
    snap.mounting.reverse()
    screen.validate(restore)
    check(restore.title == "Edit", "shortcut kept its old title after a reorder")
    _ = screen.perform(restore.action, with: restore)
    check(session.pressed.map { $0.0 } == [22], "shortcut ignored the new button order")
    session.pressed.removeAll()
    snap.mounting = []
    snap.store.texts[edit] = nil
    snap.blockedTargets.insert(23)
    check(screen.keyCommands?.contains { $0.input == "s" } != true, "disabled shortcut")
    _ = screen.perform(restore.action, with: restore)
    snap.blockedTargets.remove(23)
    snap.generations[23] = 8
    _ = screen.perform(restore.action, with: restore)
    snap.generations[23] = nil
    snap.store.texts[shortcut] = nil
    _ = screen.perform(restore.action, with: restore)
    check(session.pressed.isEmpty, "disabled, rebound or removed shortcut fired")
    checkPlacedShortcut(screen, session, snap)

    checkConfirmation(session, snap)

    if #available(iOS 27, *) {
      snap.chromeItems[23]?.flags = 1 | 2 << 21
      session.applyNavigationChrome(changed: true, coverage: [21])
      check(session.projectedBarItems[23]?.visibilityPriority == .high, "stale bar priority")
      snap.chromeItems[24]?.flags = 3 | 1 << 21
      session.applyNavigationChrome(changed: true, coverage: [21])
      let right = detailVC.navigationItem.rightBarButtonItems ?? []
      check(
        right.count == 2 && right[0].visibilityPriority == .low && !right[0].isEnabled
          && right[1].visibilityPriority == .high && right[1].isEnabled
          && leftItems[0].visibilityPriority == .standard, "incorrect toolbar priorities")
      snap.chromeItems[23]?.flags = 1
      snap.chromeItems[24]?.flags = 1
      session.applyNavigationChrome(changed: true, coverage: [21])
    }
    // Trailing items preserve left-to-right visual order via UIKit rightBarButtonItems reversal:
    // index 0 is rightmost (Settings gear), index 1 is to its left (Restore).
    let rightItems = detailVC.navigationItem.rightBarButtonItems ?? []
    check(rightItems.count == 2, "expected 2 rightBarButtonItems, got \(rightItems.count)")
    check(
      rightItems[0].accessibilityLabel == "Settings",
      "rightmost item must be Settings, got \(String(describing: rightItems[0].accessibilityLabel))"
    )
    check(rightItems[0].image != nil, "SF Symbol trailing button must carry UIImage")
    check(rightItems[0].title == "Settings", "overflow lost the symbol button's name")
    check(
      rightItems[1].title == "Restore",
      "second-from-right item must be Restore, got \(String(describing: rightItems[1].title))")

    let light = UITraitCollection(userInterfaceStyle: .light)
    let dark = UITraitCollection(userInterfaceStyle: .dark)
    let gear = rightItems[0]
    check(
      gear.tintColor?.resolvedColor(with: light) == UIColor.red
        && gear.tintColor?.resolvedColor(with: dark) == UIColor.blue,
      "symbol item lost its authored foreground")
    check(rightItems[1].tintColor == nil, "unstyled item must inherit UIKit tint")
    if #available(iOS 26, *) {
      check(gear.style == .prominent && rightItems[1].style == .plain, "missing bar prominence")
    }

    // Re-applying with unchanged spec keeps exact UIBarButtonItem instances (P1).
    session.applyNavigationChrome(changed: true, coverage: [])
    check(
      detailVC.navigationItem.rightBarButtonItems?[1] === rightItems[1],
      "unchanged ChromeItem must reuse UIBarButtonItem instance"
    )

    snap.colours[24] = ExactSceneTextColour(light: 0x0000_ffff, dark: 0xff00_00ff)
    snap.chromes[20]?.subtitle = 31
    snap.subtitles[31] = "Tint"
    session.applyNavigationChrome(changed: true, coverage: [], touched: [24, 31])
    check(
      detailVC.navigationItem.rightBarButtonItems?[0] === gear
        && gear.tintColor?.resolvedColor(with: light) == UIColor.blue,
      "foreground change missed or replaced the symbol item")
    check(session.projectedTint == .blue, "module saw the previous tint")
    snap.colours[24] = nil
    session.applyNavigationChrome(changed: false, coverage: [], touched: [24])
    check(gear.tintColor == nil, "removed foreground must restore UIKit tint")

    // Test identifier updates propagate live onto projected UIBarButtonItems after apply.
    session.updateChromeBarItemTestIdentifier(23, "restore-btn")
    check(
      rightItems[1].accessibilityIdentifier == "restore-btn",
      "updateChromeBarItemTestIdentifier must update projected UIBarButtonItem"
    )

    // Triggering the UIAction on Restore dispatches press on node 23 (gen 7).
    rightItems[1].primaryAction?.performWithSender(nil, target: nil)
    check(
      session.pressed.count == 1 && session.pressed[0].0 == 23 && session.pressed[0].1 == 7,
      "tapping Restore UIBarButtonItem must dispatch press on node 23; got \(session.pressed)"
    )

    // Ineligible (e.g. inert) target is refused before dispatchPress.
    snap.blockedTargets.insert(23)
    rightItems[1].primaryAction?.performWithSender(nil, target: nil)
    check(
      session.pressed.count == 1,
      "ineligible target must NOT dispatch press"
    )

    let pendingSettings = gear.primaryAction
    // Scoped itemRoutes update updates only the affected route's buttons without changed=true.
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 23] = "9:Restoring0:0:"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    check(
      detailVC.navigationItem.rightBarButtonItems?[1].title == "Restoring",
      "scoped itemRoutes update must update Restore title to Restoring"
    )
    // Swift calls these two equal. The fonts draw them differently.
    let restoreText = (UInt64(SceneTable.chromeitem.rawValue) << 32) | 23
    for title in ["\u{585A}", "\u{FA10}"] {
      snap.store.texts[restoreText] = "3:\(title)0:0:"
      session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    }
    check(
      detailVC.navigationItem.rightBarButtonItems?[1].title?.unicodeScalars.first?.value == 0xFA10,
      "a bar title of other code points was taken for the old one")
    snap.store.texts[restoreText] = "9:Restoring0:0:"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])

    pendingSettings?.performWithSender(nil, target: nil)
    check(
      detailVC.navigationItem.rightBarButtonItem === gear && gear.image != nil
        && session.pressed.count == 2 && session.pressed.last?.0 == 24,
      "sibling edit interrupted the Settings action")
    session.pressed.removeLast()
    if #available(iOS 26, *) {
      check(gear.style == .prominent, "sibling edit removed bar prominence")
      snap.faces[24] = nil
      session.applyNavigationChrome(changed: false, coverage: [], touched: [24])
      check(
        gear.style == .plain && gear.primaryAction === pendingSettings
          && detailVC.navigationItem.rightBarButtonItem === gear,
        "removing prominence must restore the same button to plain")
    }

    // An outstanding action cannot acquire a new target when the same face is rebound.
    snap.blockedTargets.remove(23)
    let old = detailVC.navigationItem.rightBarButtonItems![1]
    snap.generations[23] = 8
    session.applyNavigationChrome(changed: true, coverage: [])
    old.primaryAction?.performWithSender(nil, target: nil)
    check(session.pressed.count == 1, "old bar action reached the replacement node")
    let fresh = detailVC.navigationItem.rightBarButtonItems![1]
    fresh.primaryAction?.performWithSender(nil, target: nil)
    check(
      session.pressed.count == 2 && session.pressed.last?.0 == 23 && session.pressed.last?.1 == 8,
      "replacement bar action did not reach its own generation")

    // A covered header has no layout frames. Its filled box still supplies the
    // face of the native item, including the time before the image arrives.
    snap.kids[22] = [25]
    snap.kids[25] = [26]
    snap.kinds = [25: .box, 26: .image]
    snap.paints[25] = ExactScenePaint()
    let picture = UIImageView()
    picture.contentMode = .scaleAspectFill
    session.views[26] = picture
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 22] = "0:0:7:Profile"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    let profile = detailVC.navigationItem.leftBarButtonItem!
    let placeholder = profile.image
    if #available(iOS 26, *) {
      check(profile.hidesSharedBackground, "plain badge gained a glass background")
      session.glassItems.insert(22)
      refreshChromeBadges(session, [22], [])
      check(
        !profile.sharesBackground && !profile.hidesSharedBackground, "badge needs its own glass")
      check(profile.image === placeholder, "changing glass should reuse the badge image")
      let neighbour = detailVC.navigationItem.rightBarButtonItem!
      check(
        neighbour.sharesBackground && !neighbour.hidesSharedBackground,
        "the next item lost its group")
    }
    check(
      placeholder?.size == CGSize(width: 36, height: 36) && (profile.title ?? "").isEmpty,
      "a loading badge became a text button")
    check(
      profile.accessibilityLabel == "Profile" && placeholder?.renderingMode == .alwaysOriginal,
      "the projected badge lost its label or colours")
    let badge = overflowCommands([profile]).first
    check(badge?.title == "Profile" && badge?.image != nil, "lost overflow badge")
    let sibling = detailVC.navigationItem.rightBarButtonItem
    let source = UIGraphicsImageRenderer(size: CGSize(width: 72, height: 36)).image { ctx in
      UIColor.red.setFill()
      ctx.fill(CGRect(x: 0, y: 0, width: 72, height: 36))
      UIColor.green.setFill()
      ctx.fill(CGRect(x: 18, y: 0, width: 36, height: 36))
    }
    picture.image = source
    refreshChromeImage(session, 26, 6)
    check(profile.image === placeholder, "stale image generation reached a badge")
    refreshChromeImage(session, 26, 7)
    let photo = profile.image
    check(
      photo != nil && photo !== placeholder && detailVC.navigationItem.leftBarButtonItem === profile
        && detailVC.navigationItem.rightBarButtonItem === sibling,
      "a late photo missed or replaced its items")
    func pixel(_ image: UIImage?, _ x: Int, _ y: Int) -> [UInt8] {
      var bytes = [UInt8](repeating: 0, count: 4)
      guard let bitmap = image?.cgImage else { return bytes }
      bytes.withUnsafeMutableBytes { ptr in
        let c = CGContext(
          data: ptr.baseAddress, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
          space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.draw(bitmap, in: CGRect(x: -x, y: -y, width: 36, height: 36))
      }
      return bytes
    }
    check(
      pixel(photo, 0, 0)[3] == 0 && pixel(photo, 5, 18)[1] > 200,
      "photo lost its circle or cover crop")
    refreshChromeBadges(session, [26], [22, 25])
    check(profile.image === photo, "unchanged photo redrew")
    // A new account can arrive before its picture URL is known.
    snap.kids[25] = []
    refreshChromeBadges(session, [25], [22])
    check(
      profile.image?.size == placeholder?.size && pixel(profile.image, 0, 0)[3] == 0
        && pixel(profile.image, 18, 18)[2] > 200 && (profile.title ?? "").isEmpty
        && profile.accessibilityLabel == "Profile",
      "an empty badge must keep its fill and spoken name")
    snap.kids[25] = [26]
    refreshChromeBadges(session, [25], [22])
    check(pixel(profile.image, 5, 18)[1] > 200, "the returning picture missed its badge")
    picture.image = nil
    refreshChromeBadges(session, [26], [22, 25])
    check(pixel(profile.image, 18, 18)[2] > 200, "source change kept old pixels")
    let below = snap.kids[20]
    snap.kids[20] = [21]
    let savedTag = detailVC.view.tag
    detailVC.view.tag = 20
    session.entryByNode[20] = snap.entries[1]
    snap.kids[5] = [20]
    snap.schemes[5] = .dark
    refreshBarSchemes(session, [5])
    check(pixel(profile.image, 18, 18)[2] < 50, "a badge kept the colours of the app")
    check(nav.view.overrideUserInterfaceStyle == .dark, "the stack missed its dark page")
    snap.kids[5] = nil
    snap.schemes = [:]
    refreshBarSchemes(session, [])
    check(nav.view.overrideUserInterfaceStyle == .unspecified, "the stack kept a removed scope")
    check(pixel(profile.image, 18, 18)[2] > 200, "a badge kept the colours of its page")

    // The same visit now uses an element under an existing dark scope.
    snap.kids[20] = nil
    snap.kids[30] = [21]
    snap.schemes[30] = .dark
    session.entryByNode[20] = nil
    session.entryByNode[30] = ExactSceneEntry(visit: 2, node: 30, outlet: 1, column: 0)
    detailVC.view.tag = 30
    refreshBarSchemes(session, [])
    check(nav.view.overrideUserInterfaceStyle == .dark, "the stack missed a replacement page")
    check(pixel(profile.image, 18, 18)[2] < 50, "a badge missed a replacement page")
    snap.schemes = [:]
    refreshBarSchemes(session, [30])
    session.entryByNode[30] = nil
    snap.kids[30] = nil
    detailVC.view.tag = savedTag
    snap.kids[20] = below
    let initial = UILabel()
    initial.text = "A"
    initial.textColor = .white
    session.views[26] = initial
    snap.kinds[26] = .text
    refreshChromeBadges(session, [26], [22, 25])
    let first = profile.image?.pngData()
    initial.text = "B"
    refreshChromeBadges(session, [26], [22, 25])
    check(first != nil && first != profile.image?.pngData(), "updated badge initial did not draw")
    let avatar = profile.image
    let pending = profile.primaryAction
    for label in ["Close", "Open"] {
      snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 22] =
        "0:0:\(label.utf8.count):\(label)"
      session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
      check(
        detailVC.navigationItem.leftBarButtonItem === profile && profile.image === avatar
          && profile.primaryAction === pending
          && detailVC.navigationItem.rightBarButtonItem === sibling,
        "a spoken label change replaced the highlighted badge or its neighbour")
      check(
        profile.accessibilityLabel == label && (profile.title ?? "").isEmpty,
        "the badge lost its spoken label")
    }
    snap.paints.removeValue(forKey: 25)
    snap.subtitles[31] = "No badge"
    session.projectedSubtitles.removeAll()
    session.applyNavigationChrome(changed: false, coverage: [], touched: [25, 31], ancestors: [22])
    check(
      profile.image == nil && profile.title == "Open", "removed badge retained a stale image")
    if #available(iOS 26, *) {
      check(
        session.projectedSubtitles == ["No badge"] && session.projectedButton == "Open"
          && !session.projectedBadge, "module saw a stale badge")
    }
    if #available(iOS 26, *) {
      session.glassItems.remove(22)
      refreshChromeBadges(session, [22], [])
      check(
        profile.sharesBackground && !profile.hidesSharedBackground,
        "removed glass left a separate item")
    }
    profile.primaryAction?.performWithSender(nil, target: nil)
    check(session.pressed.last?.0 == 22, "badge action lost its node")

    // Module menus between projected items must survive a header rebuild.
    let tools = UIBarButtonItem(title: "Tools", menu: UIMenu(children: []))
    let filter = UIBarButtonItem(title: "Filter", menu: UIMenu(children: []))
    let bar = detailVC.navigationItem
    bar.leftBarButtonItems = [profile, tools]
    let actions = bar.rightBarButtonItems!
    bar.rightBarButtonItems = [actions[0], filter, actions[1]]
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 23] = "4:Done0:0:"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    let right = bar.rightBarButtonItems ?? []
    check(
      right.count == 3 && right[0].accessibilityLabel == "Settings"
        && right[1] === filter && right[2].title == "Done", "scoped update lost a trailing menu")
    check(bar.leftBarButtonItems?.last === tools, "scoped update lost a leading menu")
    snap.kids[21] = [22, 23]
    session.applyNavigationChrome(changed: true, coverage: [])
    check(
      bar.rightBarButtonItems?.count == 2 && bar.rightBarButtonItems?.last === filter,
      "removing an action displaced its neighbour")

    if #available(iOS 26, *) {
      // The nested wrapper is transparent. Only authored groups split shared glass.
      bar.rightBarButtonItems = [filter]
      snap.kids[21] = [22, 30]
      snap.kids[30] = [31, 32]
      snap.kids[31] = [23]
      snap.kids[32] = [24]
      snap.groups = [30, 31]
      func refresh() {
        session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
      }
      refresh()
      let divided = bar.rightBarButtonItems ?? []
      check(
        divided.count == 4 && divided[0] === filter && divided[1].title == "Settings"
          && divided[2].primaryAction == nil && divided[2].menu == nil
          && divided[3].title == "Done",
        "nested toolbar group lost its boundary")
      refresh()
      check(bar.rightBarButtonItems == divided, "unchanged group replaced its items")
      snap.groups = [30]
      refresh()
      let joined = bar.rightBarButtonItems ?? []
      check(
        joined.count == 3 && joined[0] === filter && joined[1].title == "Settings"
          && joined[2].title == "Done", "one group retained a spacer")
      snap.groups = [32]
      refresh()
      check(bar.rightBarButtonItems?.count == 4, "ungrouped neighbour shared the group")
      snap.chromeItems[23]?.flags = 0
      refresh()
      let left = bar.leftBarButtonItems ?? []
      check(left.contains(tools) && left.count == 3, "trailing group crossed to leading side")
      snap.groups.insert(31)
      bar.leftBarButtonItems = left.filter { $0 !== tools }
      refresh()
      let separated = bar.leftBarButtonItems ?? []
      check(
        separated.count == 3 && separated[0].title == "Open" && separated[2].title == "Done",
        "leading group lost its boundary")
      bar.leftBarButtonItems = separated + [tools]
      snap.groups = []
      snap.chromeItems[23]?.flags = 1
      snap.chromeItems.removeValue(forKey: 24)
      snap.kids[21] = [22, 23]
      refresh()
    }

    // Passive header readout mounts its live view as a custom bar item, keeps hidesSharedBackground
    // across refreshChromeBadges, avoids bar rebuilds on live text updates, reports modal coverage,
    // releases ownership on removal or controller prune, and preserves actions and module menus.
    let spinner = UIActivityIndicatorView(style: .medium)
    spinner.startAnimating()
    let leadingStatus = UILabel()
    leadingStatus.text = "Live"
    session.views[27] = spinner
    session.views[28] = leadingStatus
    snap.kids[20] = [21]
    snap.kids[21] = [28, 22, 23, 27]
    snap.chromeItems[28] = ExactSceneChromeItem(
      node: 28, route: 20, header: 21, ordinal: 1, flags: 1 << 5)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 28] = "4:Live0:0:"
    snap.chromeItems[27] = ExactSceneChromeItem(
      node: 27, route: 20, header: 21, ordinal: 2, flags: (1 << 0) | (1 << 5))
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 27] = "0:0:7:Loading"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    let withReadout = bar.rightBarButtonItems ?? []
    let readout = withReadout.first { $0.customView === spinner }
    let leadingReadout = (bar.leftBarButtonItems ?? []).first { $0.customView === leadingStatus }
    check(
      readout != nil && withReadout.count == 3 && leadingReadout != nil,
      "passive status readout must mount both leading and trailing custom views")
    check(
      readout?.primaryAction == nil && readout?.accessibilityLabel == "Loading",
      "passive status must keep its name without a button action")
    check(
      chromeOwnsReadoutView(session, 27, spinner)
        && chromeOwnsReadoutView(session, 28, leadingStatus),
      "bar must claim ownership of mounted readout view")
    if #available(iOS 26, *) {
      check(readout?.hidesSharedBackground == true, "passive status must have no glass background")
    }
    // refreshChromeBadges (both targeted and full trait-change sweep) must leave customView readouts alone.
    refreshChromeBadges(session, [27], [])
    refreshChromeBadges(session, nil, nil)
    if #available(iOS 26, *) {
      check(
        readout?.hidesSharedBackground == true && readout?.image == nil,
        "refreshChromeBadges must preserve passive readout hidesSharedBackground")
    }
    // Live text changes inside a status readout must not rebuild its UIBarButtonItem.
    let reads = snap.faceReads
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 28] = "4:Sync0:0:"
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20], touched: [28])
    check(snap.faceReads == reads, "status update read a button face")
    let afterTextUpdate = (bar.leftBarButtonItems ?? []).first { $0.customView === leadingStatus }
    check(
      afterTextUpdate === leadingReadout,
      "live text update on status readout must not rebuild UIBarButtonItem")
    // chromeReadoutInert skips header coverage but honors route inertness and authored inertness.
    snap.inertNodes = []
    snap.authoredInertNodes = []
    check(
      chromeReadoutInert(session, 27, snap) == false,
      "active route readout must not be inert under header coverage")
    snap.inertNodes = [20]
    check(
      chromeReadoutInert(session, 27, snap) == true,
      "readout under inert route must report inert")
    snap.inertNodes = []
    snap.authoredInertNodes = [21]
    check(
      chromeReadoutInert(session, 27, snap) == true,
      "readout under authored-inert header must report inert")
    snap.authoredInertNodes = []
    // Replacing a live controller for the same route must keep readout ownership after prune.
    let replacement = UIViewController()
    let originalDetail = session.controllers[2]!
    session.controllers[2] = replacement
    session.applyNavigationChrome(changed: true, coverage: [], nodesRemoved: true)
    check(
      chromeOwnsReadoutView(session, 27, spinner)
        && replacement.navigationItem.rightBarButtonItems?.contains(where: {
          $0.customView === spinner
        }) == true,
      "pruning dead controller must preserve replacement controller readout ownership")
    // Restore original controller and verify dead-controller pruning evicts ownership when unreplaced.
    session.controllers[2] = originalDetail
    session.applyNavigationChrome(changed: true, coverage: [], nodesRemoved: true)
    let savedDetail = session.controllers.removeValue(forKey: 2)
    session.applyNavigationChrome(changed: false, coverage: [], nodesRemoved: true)
    check(
      !chromeOwnsReadoutView(session, 27, spinner),
      "pruning dead controller must evict readout ownership")
    session.controllers[2] = savedDetail
    // Re-project and verify removal preserves actions and module menus.
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    check(chromeOwnsReadoutView(session, 27, spinner), "re-projection must restore ownership")
    snap.chromeItems.removeValue(forKey: 27)
    snap.chromeItems.removeValue(forKey: 28)
    snap.kids[21] = [22, 23]
    session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    check(
      bar.rightBarButtonItems?.count == 2 && bar.rightBarButtonItems?.contains(filter) == true
        && bar.rightBarButtonItems?.contains(where: { $0.title == "Done" }) == true,
      "removing status readout must preserve actions and module menus")
    check(
      !chromeOwnsReadoutView(session, 27, spinner), "removed readout must release view ownership")

    // Hiding the bar removes its projected buttons and reveals the header.
    snap.chromes[20] = ExactSceneChrome(
      node: 20, bar: 2, mode: 1, title_mode: 0, scroll: 0, header: 0)
    snap.covered.removeValue(forKey: 21)
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(!headerView.isHidden, "header view must unhide when Covered row is removed")
    check(
      bar.leftBarButtonItems == [tools] && bar.rightBarButtonItems == [filter],
      "withdrawing a header must leave module items in place")
    bar.leftBarButtonItems = nil
    bar.rightBarButtonItems = nil
    session.applyNavigationChrome(changed: true, coverage: [])
    check(
      detailVC.navigationItem.rightBarButtonItems == nil,
      "hidden bar must clear rightBarButtonItems")
    check(
      detailVC.navigationItem.leftBarButtonItems == nil, "hidden bar must clear leftBarButtonItems")

    // A toolbar can be the only bar on a page. A removed item cannot dispatch.
    snap.kids[20] = [21, 40]
    snap.covered[40] = ExactSceneCovered(node: 40, whole: 1)
    checkBottomTitle(session, snap, detailVC)
    snap.kids[40] = [41, 42]
    snap.chromeItems[41] = ExactSceneChromeItem(
      node: 41, route: 20, header: 40, ordinal: 0, flags: (1 << 6) | (1 << 7))
    snap.chromeItems[42] = ExactSceneChromeItem(
      node: 42, route: 20, header: 40, ordinal: 1, flags: 1 << 6)
    snap.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | 42] = "5:Press0:0:"
    session.applyNavigationChrome(changed: true, coverage: [40])
    if #available(iOS 27.1, *) {
      checkAxis { flags in
        snap.chromeItems[42]?.flags = 1 << 6 | flags
        session.applyNavigationChrome(changed: true, coverage: [40])
        return detailVC.toolbarItems?.last
      }
    }
    if #available(iOS 27, *) {
      snap.chromeItems[42]?.flags = 1 << 6 | 2 << 21
      session.applyNavigationChrome(changed: true, coverage: [40])
      check(detailVC.toolbarItems?.last?.visibilityPriority == .high, "lost bottom priority")
    }
    let bottomItems = detailVC.toolbarItems ?? []
    check(
      !nav.isToolbarHidden && bottomItems.count == 2 && bottomItems.last?.title == "Press"
        && detailVC.navigationItem.leftBarButtonItems == nil,
      "bottom tools must appear once below a page with a hidden title")
    let presses = session.pressed.count
    bottomItems.last?.primaryAction?.performWithSender(nil, target: nil)
    check(session.pressed.last?.0 == 42, "bottom action must keep its authored target")
    // Search takes its authored place. A pass that changes nothing leaves UIKit's items alone.
    if let place = searchToolbarItem(detailVC.navigationItem) {
      snap.kids[40] = [41, 43, 42]
      snap.kinds[43] = .field
      snap.chromeItems[43] = ExactSceneChromeItem(
        node: 43, route: 20, header: 40, ordinal: 1, flags: 1 << 6)
      snap.chromeItems[42]?.ordinal = 2
      session.applyNavigationChrome(changed: true, coverage: [40])
      let items = detailVC.toolbarItems ?? []
      check(
        items.count == 3 && items[1] === place && items[2] === bottomItems.last,
        "search must stand between the bottom actions")
      detailVC.toolbarItems = items.reversed()
      // The disabled, keyboard and correction flags belong to the field.
      snap.chromeItems[43]?.flags |= (1 << 1) | (1 << 3) | (1 << 4)
      session.applyNavigationChrome(changed: true, coverage: [40])
      check(
        detailVC.toolbarItems?.first === items.last,
        "an unchanged search must leave the toolbar items alone")
      snap.kinds[43] = nil
      snap.chromeItems[43] = nil
    }
    snap.kids[20] = [21]
    snap.covered[40] = nil
    snap.chromeItems[41] = nil
    snap.chromeItems[42] = nil
    session.applyNavigationChrome(changed: true, coverage: [40])
    bottomItems.last?.primaryAction?.performWithSender(nil, target: nil)
    check(
      nav.isToolbarHidden && detailVC.toolbarItems == nil && session.pressed.count == presses + 1,
      "removed toolbar must leave no item or action")
    if #available(iOS 26.0, *) {
      snap.kids[20] = [21, 40]
      snap.kids[40] = [41, 43]
      snap.kinds[43] = .field
      snap.covered[40] = ExactSceneCovered(node: 40, whole: 1)
      snap.chromeItems[41] = ExactSceneChromeItem(
        node: 41, route: 20, header: 40, ordinal: 0, flags: (1 << 6) | (1 << 7))
      snap.chromeItems[43] = ExactSceneChromeItem(
        node: 43, route: 20, header: 40, ordinal: 1, flags: 1 << 6)
      session.applyNavigationChrome(changed: true, coverage: [40])
      check(
        UIDevice.current.userInterfaceIdiom == .phone
          ? !nav.isToolbarHidden && detailVC.toolbarItems?.count == 2
          : nav.isToolbarHidden && detailVC.toolbarItems == nil,
        "a toolbar with only search must follow the field’s placement")
      // On a tab's stack the navigation bar shows the search.
      detailVC.navigationItem.searchBarPlacementAllowsToolbarIntegration = false
      session.applyNavigationChrome(changed: true, coverage: [40])
      check(
        nav.isToolbarHidden && detailVC.toolbarItems == nil,
        "a toolbar must hide when only spacers are left")
      detailVC.navigationItem.searchBarPlacementAllowsToolbarIntegration = true
      snap.kids[20] = [21]
      snap.kinds[43] = nil
      snap.covered[40] = nil
      snap.chromeItems[41] = nil
      snap.chromeItems[43] = nil
      session.applyNavigationChrome(changed: true, coverage: [40])
    }

    // Only the overlay and the outlet share a parent. A scroll view owns
    // the order of its document relative to the native edge and indicators.
    let overlay = UIView()
    let scroll = UIScrollView()
    let document = UIView()
    let decoration = UIView()
    session.addSubview(overlay)
    detailVC.view.addSubview(scroll)
    scroll.addSubview(document)
    scroll.addSubview(decoration)
    session.views = [43: scroll, 44: document, 45: overlay]
    snap.mounting = [1, 43, 44, 45]
    let original = scroll.subviews
    for _ in 0..<2 {
      session.layoutEntries()
      check(
        session.subviews.last === overlay && nav.view.superview === session,
        "navigation covered a later sibling")
      check(
        scroll.subviews == original, "navigation raised the document above native scroll chrome")
    }

    checkPlacement()
    print("CHROME_BAR_ITEMS_PASSED")
    exit(0)
  }
}
