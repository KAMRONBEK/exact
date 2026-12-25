import UIKit

struct ExactSceneEntry {
  var node: UInt32 = 10
  var visit: UInt64 = 1
  var column: UInt32 = 0
  let outlet: UInt32 = 1
  let modal_group = 0
}

struct ExactContentOwnerId {
  let node: UInt32
  let generation: UInt32
  var flags: UInt32 = SceneFlag.editable
}

struct ExactSceneChrome {
  var header: UInt32 = 11
  let title_mode: UInt32 = 0
  let scroll: UInt32 = 0
}
func exact_session_set_search_selection(
  _ session: UnsafeMutableRawPointer, _ visit: UInt64, _ id: ExactContentOwnerId, _ active: Bool
) -> Int32 { 0 }

struct ExactSceneChromeItem {
  var node: UInt32 = 12
  let route: UInt32 = 10
  var flags: UInt32 = 4
  let results: UInt32
  var header: UInt32 = 11
}
struct ExactSceneControllerMargins {
  let minimum: UInt32
  var additional_top: Float = 0, additional_left: Float = 0
  var additional_bottom: Float = 0, additional_right: Float = 0
}
func decodeChromeItemSpec(_ raw: String) -> (String, String, String) {
  ("All decks", "", "Search all decks")
}
enum Table { case chrome, chromeitem, controllermargins }
final class Snapshot {
  var entries = [ExactSceneEntry()]
  var fields: [UInt32] = [12]
  var minimums = [UInt32: ExactSceneControllerMargins]()
  var target: UInt32 = 20
  var searchFlags: UInt32 = 4
  var presenterLive = true
  var generation: UInt32 = 1
  var fieldGeneration: UInt32 = 1
  var scope: UInt32?
  var toolbar: UInt32?
  var wrapped = false
  var allowed = true
  var first = "Current Collection"
  var selected = "current"
  func parent(_ id: UInt32) -> Int64 {
    if id == 14 || id == 15 { return 13 }
    return wrapped ? 16 : 11
  }
  func children(_ id: UInt32) -> [UInt32] {
    if id == 13 { return [14, 15] }
    if id == 11 && wrapped { return [16] }
    return scope == nil ? [12] : [12, 13]
  }
  func text(_ id: UInt32) -> String {
    id == 13 ? selected : id == 14 ? first : "All Collections"
  }
  func node(_ id: UInt32) -> ExactContentOwnerId? {
    ExactContentOwnerId(
      node: id, generation: id == 12 ? fieldGeneration : generation,
      flags: SceneFlag.editable | (searchFlags & 2 == 0 ? 0 : SceneFlag.disabled))
  }
  func row<T>(_ id: UInt32, _ table: Table) -> T? {
    if table == .controllermargins { return minimums[id] as? T }
    if table == .chrome { return ExactSceneChrome(header: toolbar == nil ? 11 : 0) as? T }
    if id == 13, let scope { return ExactSceneChromeItem(node: id, flags: scope, results: 0) as? T }
    return ExactSceneChromeItem(flags: searchFlags, results: target, header: toolbar ?? 11) as? T
  }
}

enum KeyboardHost {
  static func firstResponder(in window: UIWindow) -> UIView? { nil }
}

enum FoldHost {
  static func columnFrames(session: UnsafeMutableRawPointer?, activeCols: [UInt32], height: CGFloat)
    -> [CGRect]
  {
    if height > 700 { return [] }
    return [
      CGRect(x: 0, y: 0, width: 320, height: height),
      CGRect(x: 320, y: 0, width: 480, height: height),
    ]
  }
}

@MainActor func bottomToolbar(_: UInt32, _: ExactSceneChrome?, in scene: Snapshot) -> UInt32? {
  scene.toolbar
}

@MainActor func exact_session_update_owner(
  _ s: UnsafeMutableRawPointer, _ id: ExactContentOwnerId, _ sample: UnsafeRawPointer?
) -> Int32 {
  precondition(sample == nil)
  Unmanaged<SessionView>.fromOpaque(s).takeUnretainedValue().withdrawals.append(id.node)
  return 0
}

final class SceneContent: UIView {}

final class SessionView: UIView {
  func scheduleOwnerReport(_ view: SceneContent) { preconditionFailure("unexpected route") }
  var editable = true
  var fieldValues = [UInt32: String]()
  var edits = [String]()
  func chromeSideText(_ table: Table, _ id: UInt32) -> String { "" }
  var choices = [String]()
  var decline = false
  func deliverSelectValue(_ id: UInt32, _ value: String) {
    precondition(id == 13)
    choices.append(value)
    if !decline { snapshot!.selected = value }
  }
  func dispatchPress(_ id: UInt32, generation: UInt32, snapshot: Snapshot) {
    precondition(id == 13 && generation == snapshot.generation)
    snapshot.scope! ^= 512
  }
  weak var selectionSource: UITextField?
  var cancellations = 0
  var snapshot: Snapshot?
  var session: UnsafeMutableRawPointer?
  let owner = UIViewController()
  let entryByNode: [UInt32: ExactSceneEntry] = [10: ExactSceneEntry()]
  var controllers = [UInt64: UIViewController]()
  var navigation = [UInt32: UINavigationController]()
  var views = [UInt32: UIView]()
  func hostViewController() -> UIViewController? { owner }
  var secondary: UINavigationController?
  weak var restored: UIViewController?
  func refreshChromeTitles(_ touched: Set<UInt32>?, restored nav: UINavigationController?) {
    restored = nav?.topViewController
  }
  func splitColumnNavs() -> [UINavigationController] { secondary.map { [$0] } ?? [] }
  func splitColumnNav(_ id: UInt32, _ col: UInt32) -> UINavigationController? { secondary }
  func take() {}
  var installing = false
  var publishLayouts = 0
  var events = [String]()
  var keyboardDepth: CGFloat = 0
  var reports = [UInt32]()
  var withdrawals = [UInt32]()
  func ownerKeyboardDepth(_ view: UIView) -> CGFloat { keyboardDepth }
  func publishLayout() {
    publishLayouts += 1
    _ = measureContentPanes(self)
  }
  func publishPendingViewport() { events.append("viewport") }
  func reportContentOwner(
    _ view: UIView, rect: CGRect, insets: UIEdgeInsets? = nil, node: UInt32, generation: UInt32,
    session: UnsafeMutableRawPointer, withParent: Bool = false,
    publish: @MainActor (SessionView) -> Void = { $0.take() }
  ) {
    events.append("owner:\(node)")
    reports.append(node)
    publish(self)
  }
  func sessionError() -> String { "search report" }
  func refuse(_ reason: String) { preconditionFailure(reason) }
  func layoutEntries() { layoutSearchPanes(self) }
}

final class Search: UISearchController {
  override var isActive: Bool {
    get { probeActive }
    set { probeActive = newValue }
  }
  var probeActive = true
  var dismissing = false
  override var isBeingDismissed: Bool { dismissing }
}

typealias ExactSceneNode = ExactContentOwnerId
enum SceneKind: UInt32 { case field = 5 }
enum SceneFlag { static let disabled: UInt32 = 1, editable: UInt32 = 2 }
enum SceneTable: UInt32 { case node, chrome, chromeitem, controllermargins }
extension ExactContentOwnerId {
  var kind: UInt32 { SceneKind.field.rawValue }
}
extension ExactSceneChrome { var bar: UInt32 { 0 } }
func exact_snapshot_native_chrome_control_exposed(_ scene: Snapshot, _ id: UInt32) -> Bool {
  scene.presenterLive && scene.fields.contains(id)
}
extension Snapshot {
  var raw: Snapshot { self }
  func name(_ id: UInt32) -> String {
    [13: "Search in", 14: "current", 15: "all"][id] ?? "Search"
  }
  func nativeTarget(_ id: UInt32) -> UInt32? { id }
  func subtree(_ ids: [UInt32]) -> [UInt32] { scope == nil ? fields : fields + [13, 14, 15] }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    (id != 13 || allowed) && presenterLive && generation == node(id)?.generation
      && searchFlags & 2 == 0
  }
}
struct Revision {
  struct Removal { let table: UInt32 }
  var header: (whole: UInt32, unused: UInt32) = (1, 0)
  var removals: [Removal] = []
  var controller_margins: [ExactSceneControllerMargins] = []
  var chrome_items: [Int] = []
  var chrome: [Int] = []
}
struct ExactSceneNativeDecision {
  var request: UInt64 = 0
  var node: UInt32 = 0
  var generation: UInt32 = 0
  var allowed: UInt32 = 0
}
enum Input { case requestclose }
func exact_session_native_decision(
  _ ptr: UnsafeMutableRawPointer, _ answer: inout ExactSceneNativeDecision
) -> Bool { false }

@MainActor func selectionObserver(_ field: UITextField) -> SessionView? { searchFieldOwner(field) }

extension SessionView: UITextFieldDelegate {
  func remove(_ id: UInt32) { views.removeValue(forKey: id) }
  func testIdentifier(_ id: UInt32) -> String { "search" }
  func textInputPermitsEdit(_ input: UITextField, replacing: (NSRange, String)? = nil) -> Bool {
    editable
  }
  func fieldFace(_ id: UInt32) {}
  func forgetMarkedRange(_ field: UITextField) {}
  func textInputDidBegin(_ input: UITextField) {}
  func textInputDidEnd(_ input: UITextField) {}
  func textInputDidChangeSelection(_ field: UITextField) {}
  func observe(_ field: UITextField) { selectionSource = field }
  func edit(_ field: UITextField) {
    edits.append(field.text ?? "")
    fieldValues[UInt32(field.tag)] = field.text
  }
  func nativeInput(_ id: UInt32, _ input: Input, request: UInt64) -> Bool {
    cancellations += 1
    return true
  }
}

@MainActor
func checkSearchClear() {
  let host = SessionView()
  let scene = Snapshot()
  host.snapshot = scene
  let source = UIViewController()
  host.controllers[1] = source
  host.navigation[1] = UINavigationController(rootViewController: source)
  var touched = Set<UInt32>()
  var gates = Set<UInt32>()
  var geometry = [UInt32]()
  prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
  let controller = source.navigationItem.searchController!
  let bar = controller.searchBar
  let field = bar.searchTextField
  field.delegate?.textFieldDidChangeSelection?(field)
  precondition(host.selectionSource === field, "header search lost the selection callback")
  let events = bar.delegate!
  // Moving the sheet between stops must update the retained native editor.
  for disabled in [true, false] {
    scene.searchFlags = disabled ? 6 : 4
    for live in [true, false, true] {
      scene.presenterLive = live
      gates.removeAll()
      prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
      precondition(gates.contains(12) && host.views[12] === field)
      applySearchGate(field, scene, scene.node(12)!)
      precondition(field.isEnabled == (live && !disabled), "search input ignored coverage")
      precondition(field.accessibilityElementsHidden == !live, "search exposure ignored coverage")
      if disabled && live {
        field.isEnabled = true
        precondition(!field.isEnabled, "sidebar enabled a disabled search field")
      }
    }
  }
  func refresh() {
    prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
  }
  func delta(_ id: UInt32) {
    var change = Revision()
    change.header.whole = 0
    var edits: Set<UInt32> = [id]
    var barriers: Set<UInt32> = id == 11 ? [id] : []
    prepareHeaderSearch(host, scene, change, false, &edits, &barriers, &geometry)
  }
  scene.scope = 2048
  scene.wrapped = true
  refresh()
  precondition(field.leftView is SearchAction, "wrapped action")
  scene.wrapped = false
  refresh()
  guard let scope = field.leftView as? UIButton else { fatalError("missing search action") }
  // UIKit asks for the class bundle while building an accessibility snapshot.
  precondition(Bundle(for: type(of: scope)) == .main)
  precondition(scope.accessibilityLabel == "Search all decks" && !scope.isSelected)
  scene.allowed = false
  delta(11)
  precondition(!scope.isEnabled, "inert action")
  scene.allowed = true
  delta(11)
  precondition(scope.isEnabled, "re-enabled action")
  for all in [true, false] {
    field.text = ""
    field.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
    if all {
      scope.sendActions(for: .touchUpInside)
    } else {
      precondition(scope.accessibilityActivate())
    }
    refresh()
    precondition(field === bar.searchTextField && scope.isSelected == all)
    precondition(field.markedTextRange.flatMap { field.text(in: $0) } == "かな")
    field.insertText("仮名")
    precondition(field.text == "仮名" && field.markedTextRange == nil)
  }
  scene.scope = nil
  refresh()
  scope.sendActions(for: .touchUpInside)
  precondition(field.leftView !== scope)
  field.text = ""
  scene.scope = 2048 | 1024
  scene.wrapped = true
  refresh()
  precondition(bar.scopeButtonTitles?.count == 2, "wrapped scopes")
  scene.wrapped = false
  refresh()
  if #available(iOS 16.0, *) {
    precondition(controller.scopeBarActivation == .onSearchActivation, "late activation")
  }
  scene.first = "Local"
  delta(14)
  precondition(bar.scopeButtonTitles?.first == "Local", "option edit")
  scene.first = "Current Collection"
  scene.selected = "all"
  delta(13)
  precondition(bar.selectedScopeButtonIndex == 1, "app selection")
  scene.selected = "current"
  scene.allowed = false
  delta(11)
  precondition(bar.scopeButtonTitles == nil, "blocked scope bar")
  scene.allowed = true
  delta(11)
  precondition(bar.scopeButtonTitles?.count == 2)
  scene.allowed = false
  bar.selectedScopeButtonIndex = 1
  events.searchBar?(bar, selectedScopeButtonIndexDidChange: 1)
  precondition(bar.selectedScopeButtonIndex == 0 && host.choices.isEmpty, "stale header choice")
  scene.allowed = true
  host.decline = true
  bar.selectedScopeButtonIndex = 1
  events.searchBar?(bar, selectedScopeButtonIndexDidChange: 1)
  precondition(
    bar.selectedScopeButtonIndex == 0 && host.choices == ["all"], "declined header choice")
  host.choices.removeAll()
  host.decline = false
  refresh()
  precondition(
    bar.scopeButtonTitles == ["Current Collection", "All Collections"], "missing scopes")
  precondition(bar.selectedScopeButtonIndex == 0 && bar.accessibilityLabel == "Search in")
  let keyboard = field.keyboardType
  field.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
  bar.selectedScopeButtonIndex = 1
  events.searchBar?(bar, selectedScopeButtonIndexDidChange: 1)
  refresh()
  precondition(host.choices == ["all"] && bar.selectedScopeButtonIndex == 1)
  precondition(bar.searchTextField === field && field.keyboardType == keyboard)
  precondition(field.markedTextRange.flatMap { field.text(in: $0) } == "かな")
  field.insertText("仮名")
  precondition(field.text == "仮名" && field.markedTextRange == nil)
  scene.scope = nil
  refresh()
  events.searchBar?(bar, selectedScopeButtonIndexDidChange: 0)
  precondition(bar.scopeButtonTitles == nil && host.choices == ["all"])
  let inline = SearchSegments()
  host.views[13] = inline
  inline.apply(host, 13)
  precondition(Bundle(for: type(of: inline)) == .main)
  precondition(
    inline.selectedSegmentIndex == 1 && inline.titleForSegment(at: 0) == "Current Collection")
  field.text = ""
  field.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
  host.decline = true
  inline.selectedSegmentIndex = 0
  inline.sendActions(for: .valueChanged)
  precondition(
    inline.selectedSegmentIndex == 1 && host.choices == ["all", "current"], "declined inline choice"
  )
  host.choices.removeLast()
  host.decline = false
  inline.selectedSegmentIndex = 0
  inline.sendActions(for: .valueChanged)
  precondition(host.choices == ["all", "current"], "missing inline choice")
  precondition(inline.accessibilityLabel == "Search in", "missing inline scope label")
  precondition(field.markedTextRange.flatMap { field.text(in: $0) } == "かな")
  field.insertText("仮名")
  precondition(field.text == "仮名" && field.markedTextRange == nil)
  host.views[13] = nil
  inline.selectedSegmentIndex = 1
  inline.sendActions(for: .valueChanged)
  precondition(host.choices == ["all", "current"])
  host.views[13] = inline
  inline.removeOptions()
  precondition(inline.numberOfSegments == 0)
  inline.insertSegment(withTitle: "Other", at: 0, animated: false)
  inline.insertSegment(withTitle: "All", at: 1, animated: false)
  inline.selectedSegmentIndex = 1
  inline.sendActions(for: .valueChanged)
  precondition(host.choices == ["all", "current"], "recycled scope still sends choices")
  host.views[13] = nil
  host.edits.removeAll()
  field.text = ""
  let reference = UISearchController(searchResultsController: nil)
  let native = reference.searchBar.searchTextField
  func apply(_ flags: UInt32, _ keyboard: UIKeyboardType, _ correction: UITextAutocorrectionType) {
    scene.searchFlags = 4 | flags
    var layout = UIKeyboardType.webSearch
    var correct = UITextAutocorrectionType.default
    searchKeyboardDefaults(field, &layout, &correct)
    field.keyboardType = layout
    field.autocorrectionType = correct
    precondition(field.keyboardType == keyboard, "search replaced the keyboard")
    precondition(field.autocorrectionType == correction, "search replaced autocorrection")
  }
  apply(0, native.keyboardType, native.autocorrectionType)
  apply(8, .webSearch, native.autocorrectionType)
  apply(16, native.keyboardType, .default)
  apply(24, .webSearch, .default)
  apply(0, native.keyboardType, native.autocorrectionType)
  func enter(_ word: String) {
    field.text = word
    events.searchBar?(bar, textDidChange: word)
  }
  func dismiss() {
    events.searchBarCancelButtonClicked?(bar)
    enter("")
    controller.delegate?.didDismissSearchController?(controller)
  }
  host.editable = false
  precondition(field.delegate?.textFieldShouldClear?(field) == false)
  host.editable = true
  enter("e")
  let item = source.navigationItem
  precondition(item.hidesSearchBarWhenScrolling, "plain search stayed pinned")
  for sticky in [true, false] {
    scene.searchFlags = 4 | (sticky ? 1 << 8 : 0)
    prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
    precondition(item.hidesSearchBarWhenScrolling == !sticky, "retained search ignored sticky")
    precondition(item.searchController === controller && bar.searchTextField === field)
    precondition(field.text == "e", "changing sticky lost the edit")
  }
  // The sidebar clear button asks for a clear, then cancels presentation
  // before the bar reports its empty value. A separate Cancel skips the ask.
  precondition(field.delegate?.textFieldShouldClear?(field) != false)
  dismiss()
  precondition(
    host.edits == ["e", ""] && host.cancellations == 0 && field.text == "",
    "the sidebar clear button became a cancellable close")
  enter("a")
  dismiss()
  precondition(
    host.cancellations == 1 && field.text == "a" && host.edits.last == "a",
    "a separate Cancel lost the retained query")
  precondition(field.delegate?.textFieldShouldClear?(field) != false)
  enter("")
  enter("next")
  dismiss()
  precondition(host.cancellations == 2 && field.text == "next", "an old clear swallowed Cancel")
  scene.searchFlags = 6
  applySearchGate(field, scene, scene.node(12)!)
  let forwarder = field.delegate!
  scene.fieldGeneration += 1
  prepareHeaderSearch(host, scene, Revision(), true, &touched, &gates, &geometry)
  precondition(field.delegate !== forwarder && host.views[12] !== field)
  precondition(forwarder.textFieldShouldClear?(field) == false, "retired field accepted Clear")
  field.isEnabled = true
  precondition(field.isEnabled, "retired editor still enforced its disabled state")
  scene.fields = []
  host.applySearchRemoval(scene)
  precondition(
    source.navigationItem.searchController == nil && host.views[12] == nil,
    "a removed field retained its search controller")
  scene.fields = [12]
  scene.toolbar = 40
  refresh()
  precondition(
    source.navigationItem.searchController != nil, "search missed the bottom toolbar")
}

// A detached search bar can retain its last presentation until the sidebar returns.
private final class FadingLayer: CALayer {
  override func animationKeys() -> [String]? { ["opacity"] }
  override func presentation() -> Self? {
    let copy = Self.init()
    copy.opacity = 0
    return copy
  }
}

private final class ResizingLayer: CALayer {
  override func animationKeys() -> [String]? { ["position", "bounds.size"] }
  override func presentation() -> Self? {
    let copy = Self.init()
    copy.bounds.size.width = 450
    return copy
  }
}

@MainActor private func checkSidebarPublication() {
  let host = SessionView()
  let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
  let primary = UINavigationController(rootViewController: UIViewController())
  let secondary = UINavigationController(rootViewController: UIViewController())
  host.navigation[1] = primary
  host.secondary = secondary
  for nav in [primary, secondary] {
    window.addSubview(nav.view)
    nav.view.layoutIfNeeded()
    let fade = FadingLayer()
    nav.navigationBar.layer.addSublayer(fade)
    precondition(host.barsMoving(), "visible bar released publication")
    precondition(host.barsMoving(ignoringPushes: true), "a resize released an outgoing item")
    fade.removeFromSuperlayer()
    nav.navigationBar.layer.addSublayer(ResizingLayer())
    precondition(!host.barsMoving(ignoringPushes: true), "a resized bar held the next scene")
    precondition(host.barsMoving(), "a resize hid bar movement from the idle check")
    nav.navigationBar.layer.addSublayer(fade)
    nav.view.removeFromSuperview()
    precondition(!host.barsMoving(), "detached bar held publication")
  }
}

@MainActor
private final class EdgeChange {
  static let key = unsafeBitCast(EdgeChange.self, to: UnsafeRawPointer.self)
  let send: @MainActor () -> Void
  init(_ send: @escaping @MainActor () -> Void) { self.send = send }
}

// Deliver the trait callback without resizing either view or forcing a layout.
@MainActor func watchOwnerEdge(_ view: UIView, changed: @escaping @MainActor () -> Void) {
  objc_setAssociatedObject(
    view, EdgeChange.key, EdgeChange(changed), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func arrangedParent(_ host: SessionView, _ node: UInt32) -> UIView? { host.views[node] }

@MainActor private func checkPaneEdges(_ host: SessionView, _ results: UIView) {
  let window = UIWindow(frame: host.bounds)
  // Keep the two-column viewport when UIKit sizes the tab to fit the device.
  host.owner.view.addSubview(host)
  let tabs = UITabBarController()
  window.rootViewController = tabs
  tabs.viewControllers = [host.owner]
  window.addSubview(tabs.view)
  tabs.view.layoutIfNeeded()
  let pane = arrangedPane(host)
  host.owner.addChild(pane)
  host.views[30] = pane.view
  host.addSubview(pane.view)
  pane.didMove(toParent: host.owner)
  host.session = Unmanaged.passUnretained(host).toOpaque()
  defer {
    host.session = nil
    host.views[30] = nil
    pane.willMove(toParent: nil)
    pane.view.removeFromSuperview()
    pane.removeFromParent()
    tabs.viewControllers = []
    window.rootViewController = nil
    host.removeFromSuperview()
  }
  func drain() {
    var finished = false
    DispatchQueue.main.async { finished = true }
    let deadline = Date(timeIntervalSinceNow: 2)
    while !finished && Date() < deadline {
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
    }
    precondition(finished, "pane reports did not drain")
  }
  drain()
  host.reports.removeAll()
  host.events.removeAll()
  for view in [results, pane.view!] {
    guard let edge = objc_getAssociatedObject(view, EdgeChange.key) as? EdgeChange else {
      preconditionFailure(
        view === results ? "missing results observer" : "missing arrangement observer")
    }
    edge.send()
    edge.send()
  }
  precondition(host.reports.isEmpty, "pane reentered layout from a trait callback")
  drain()
  precondition(host.reports.sorted() == [20, 30], "missed or repeated pane bar edge")
  precondition(host.events.first == "viewport", "queued pane ran ahead of window")
  host.reports.removeAll()
  reportTabOwners(host, tabs)
  reportTabOwners(host, tabs)
  precondition(host.reports.isEmpty, "sidebar callback reentered layout")
  drain()
  let expected: [UInt32] = if #available(iOS 27.1, *) { [20, 30] } else { [20] }
  precondition(host.reports.sorted() == expected, "sidebar skipped a mounted pane")
  host.reports.removeAll()
  reportTabOwners(host, UITabBarController())
  drain()
  precondition(host.reports.isEmpty, "another tab controller refreshed the panes")
  reportSearchOwners(host)
  reportArrangedOwners(host)
  drain()
  precondition(host.reports.sorted() == expected, "window refresh skipped a pane")
  let controller = results.next as! UIViewController
  func setMinimum(_ value: UInt32?) {
    let setting = value.map { ExactSceneControllerMargins(minimum: $0) }
    host.snapshot?.minimums[20] = setting
    var revision = Revision()
    revision.header.whole = 0
    if let setting {
      revision.controller_margins = [setting]
    } else {
      revision.removals = [.init(table: SceneTable.controllermargins.rawValue)]
    }
    host.reports.removeAll()
    syncControllerMargins(host, revision, false)
    drain()
  }
  setMinimum(0)
  precondition(controller.viewRespectsSystemMinimumLayoutMargins, "unset left results opted out")
  precondition(host.reports == [20], "changed result minimum did not refresh its owner")
  setMinimum(1)
  precondition(host.reports.isEmpty, "unchanged minimum resampled results")
  setMinimum(2)
  precondition(!controller.viewRespectsSystemMinimumLayoutMargins, "search ignored a margin edit")
  setMinimum(nil)
  precondition(
    controller.viewRespectsSystemMinimumLayoutMargins, "withdrawal left results opted out")
  setMinimum(2)
  precondition(!controller.viewRespectsSystemMinimumLayoutMargins, "search lost its margin edit")

  // Layout changes on an arranged or search pane publish synchronously in UIKit's layout pass.
  host.reports.removeAll()
  host.publishLayouts = 0
  pane.view.frame = CGRect(x: 0, y: 0, width: 320, height: 480)
  pane.view.layoutIfNeeded()
  precondition(
    host.publishLayouts == 1 && host.reports == [30], "pane resize missed layout publication")
  // Non-layout reports and layout during installation stay queued for the next turn.
  host.reports.removeAll()
  host.publishLayouts = 0
  pane.view.bounds.size.width = 300
  reportArrangedOwners(host)
  precondition(host.publishLayouts == 0, "non-layout report published synchronously")
  drain()
  precondition(host.reports.contains(30), "non-layout report did not drain")
  pane.view.layoutIfNeeded()
  drain()
  host.reports.removeAll()
  host.publishLayouts = 0
  host.installing = true
  pane.view.frame = CGRect(x: 0, y: 0, width: 320, height: 480)
  pane.view.layoutIfNeeded()
  host.installing = false
  precondition(host.publishLayouts == 0, "installing layout published synchronously")
  drain()
  precondition(host.reports == [30], "installing layout did not drain")
  host.reports.removeAll()
  host.publishLayouts = 0
  pane.view.layoutIfNeeded()
  precondition(!pane.view.layer.needsLayout(), "pane stayed dirty after layout")
  pane.viewSafeAreaInsetsDidChange()
  precondition(pane.view.layer.needsLayout(), "pane safe area change missed layout request")
  pane.view.layoutIfNeeded()
  pane.viewLayoutMarginsDidChange()
  precondition(pane.view.layer.needsLayout(), "pane margins change missed layout request")
  pane.view.layoutIfNeeded()
  drain()
  host.reports.removeAll()
  host.publishLayouts = 0
  pane.view.directionalLayoutMargins = NSDirectionalEdgeInsets(
    top: 0, leading: 37, bottom: 0, trailing: 53)
  pane.viewLayoutMarginsDidChange()
  pane.view.layoutIfNeeded()
  precondition(
    host.publishLayouts == 1 && host.reports == [30],
    "pane margins change missed layout publication")
  drain()
  host.reports.removeAll()
  host.publishLayouts = 0
  pane.additionalSafeAreaInsets = UIEdgeInsets(top: 12, left: 0, bottom: 0, right: 0)
  pane.view.layoutIfNeeded()
  precondition(
    host.publishLayouts == 1 && host.reports == [30],
    "pane safe area change missed layout publication")
  drain()
  host.reports.removeAll()
  precondition(!measureContentPanes(host), "unchanged pane reported again")
  host.keyboardDepth = 260
  precondition(
    measureContentPanes(host) && Set(host.reports) == [20, 30],
    "pane keyboard change missed measure")
  host.reports.removeAll()
  host.keyboardDepth = 0
  precondition(
    measureContentPanes(host) && Set(host.reports) == [20, 30],
    "pane keyboard dismiss missed measure")
  host.reports.removeAll()
  host.publishLayouts = 0
  results.frame = CGRect(x: 0, y: 0, width: 360, height: 480)
  results.layoutIfNeeded()
  precondition(
    host.publishLayouts == 1 && host.reports == [20], "search resize missed layout publication")
  host.reports.removeAll()
  precondition(!measureContentPanes(host), "unchanged search pane reported again")

  // Keep the old controller in the window while another view takes its slot.
  host.reports.removeAll()
  (objc_getAssociatedObject(pane.view!, EdgeChange.key) as? EdgeChange)?.send()
  host.views[30] = UIView()
  drain()
  precondition(!host.reports.contains(30), "a replaced pane reported its old safe area")
  host.views[30] = pane.view

  let scene = host.snapshot!
  func bind(_ target: UInt32) {
    scene.target = target
    var geometry = [UInt32]()
    bindSearchPanes(host, scene, &geometry)
  }
  host.reports.removeAll()
  reportSearchOwners(host)
  bind(0)
  bind(20)
  // A later UIKit layout can start another batch during the drain.
  DispatchQueue.main.async {
    precondition(host.reports == [20], "the remount must coalesce pending measurements")
  }
  drain()
  precondition(host.withdrawals.isEmpty, "a remount lost its safe area")
  bind(0)
  scene.generation += 1
  drain()
  precondition(host.withdrawals.isEmpty, "a retired generation cleared a new owner")
  scene.generation -= 1
  bind(20)
  bind(0)
  precondition(host.withdrawals.isEmpty, "withdrawal reentered layout")
  drain()
  precondition(host.withdrawals == [20], "retiring a live result must withdraw its safe area once")
  bind(20)
  drain()
}

@main
enum Probe {
  @MainActor static func main() {
    checkSidebarPublication()
    checkSearchClear()
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
    let scene = Snapshot()
    host.snapshot = scene
    let source = UIViewController()
    let search = Search(searchResultsController: nil)
    source.navigationItem.searchController = search
    host.controllers[1] = source
    host.navigation[1] = UINavigationController(rootViewController: source)
    func bind() {
      var geometry = [UInt32]()
      bindSearchPanes(host, scene, &geometry)
    }
    scene.minimums[20] = ExactSceneControllerMargins(minimum: 2)
    bind()
    precondition(resultParent(host, 20)?.isHidden == false)
    let resultController = resultParent(host, 20)?.next as! UIViewController
    precondition(
      !resultController.viewRespectsSystemMinimumLayoutMargins, "search ignored its root minimum")
    checkPaneEdges(host, resultParent(host, 20)!)
    precondition(
      source.viewRespectsSystemMinimumLayoutMargins, "results changed the source minimum")
    let detail = ExactSceneEntry(node: 40, visit: 2, column: 1)
    scene.entries.append(detail)
    bind()
    precondition(resultParent(host, 20)?.isHidden == true)
    precondition(coveredSearchRoots(host) == [20], "hidden results leaked through a detail")
    scene.target = 21
    bind()
    precondition(coveredSearchRoots(host) == [21], "replacement leaked through a detail")
    precondition(
      resultParent(host, 21)?.next === resultController
        && resultController.viewRespectsSystemMinimumLayoutMargins,
      "replacement inherited the old minimum")
    precondition(resultParent(host, 21)?.isHidden == true, "replacement covered a push")
    scene.generation += 1
    precondition(replacedSearchRoot(host, scene))
    bind()
    precondition(!replacedSearchRoot(host, scene))
    precondition(resultParent(host, 21)?.isHidden == true, "generation change covered a push")
    scene.target = 0
    bind()
    scene.target = 21
    scene.generation += 1
    bind()
    precondition(resultParent(host, 21)?.isHidden == true, "remount covered a push")
    scene.entries.removeLast()
    bind()
    precondition(resultParent(host, 21)?.isHidden == false, "Back did not uncover the replacement")
    scene.entries.append(detail)
    bind()
    revealSearchResults(host, search.searchBar)
    precondition(resultParent(host, 21)?.isHidden == false, "editing did not reveal results")
    precondition(coveredSearchRoots(host) == [40], "the detail leaked through results")
    let sidebar = UIView(frame: source.view.bounds)
    sidebar.layer.zPosition = 3
    source.view.addSubview(sidebar)
    host.frame.size = CGSize(width: 400, height: 800)
    host.layoutEntries()
    let results = resultParent(host, 21)!
    func checkRoute() {
      precondition(searchScrollRoute(results) == 10, "results lost their search route")
      precondition(searchScrollRoute(source.view) == nil, "search claimed its containing view")
    }
    checkRoute()
    precondition(results.superview === source.view && !results.isHidden)
    precondition(coveredSearchRoots(host)?.isEmpty == true, "compact results hid their own route")
    precondition(results.layer.zPosition >= sidebar.layer.zPosition, "sidebar covers results")
    precondition(source.view.subviews.last === results)
    sidebar.layer.zPosition = 5
    host.layoutEntries()
    precondition(results.layer.zPosition == 5, "sidebar changed paint order")
    host.frame.size = CGSize(width: 800, height: 600)
    host.layoutEntries()
    precondition(resultParent(host, 21) === results && results.superview === host)
    precondition(results.layer.zPosition == 0, "compact rank leaked into detail")
    let split = UISplitViewController(style: .doubleColumn)
    let page = UIViewController()
    let secondary = UINavigationController(rootViewController: page)
    let primary = host.navigation[1]!
    host.secondary = secondary
    host.controllers[detail.visit] = page
    split.addChild(primary)
    split.addChild(secondary)
    secondary.loadViewIfNeeded()
    secondary.setNavigationBarHidden(true, animated: false)
    host.layoutEntries()
    let pane = secondary.topViewController!
    precondition(
      pane.view === results && secondary.viewControllers.count == 1,
      "results did not own the native detail stack")
    precondition(
      pane.navigationItem.title == "Search Results"
        && pane.navigationItem.largeTitleDisplayMode == .always
        && secondary.navigationBar.prefersLargeTitles && !secondary.isNavigationBarHidden,
      "missing native results title")
    precondition(!secondary.view.accessibilityElementsHidden, "result ancestor hidden")
    for width: CGFloat in [670, 410] {
      secondary.view.frame = CGRect(x: 0, y: 0, width: width, height: 600)
      secondary.view.layoutIfNeeded()
      precondition(results.bounds.width == width, "results missed a native column resize")
    }
    precondition(coveredSearchRoots(host) == [40], "covered detail returned under results")
    host.frame.size = CGSize(width: 400, height: 800)
    host.layoutEntries()
    precondition(
      secondary.topViewController === pane && pane.parent === secondary,
      "early fold restored the covered selection")
    host.frame.size = CGSize(width: 800, height: 600)
    host.layoutEntries()
    checkRoute()
    let destination = UIViewController()
    let pushed = ExactSceneEntry(node: 50, visit: 3, column: 1)
    scene.entries.append(pushed)
    host.controllers[pushed.visit] = destination
    let projected = searchDetailStack(secondary, [page, destination])
    precondition(
      projected == [pane, destination] && searchDetailBase(pane) == detail.visit
        && searchDetailRoot(secondary) === pane,
      "Back lost its native search destination")
    secondary.setViewControllers(projected!, animated: false)
    host.layoutEntries()
    precondition(coveredSearchRoots(host) == [21], "a pushed destination exposed the results")
    precondition(searchDetailRoot(secondary) === pane, "a push lost the large-title root")
    let popped = secondary.popViewController(animated: false)
    scene.entries.removeLast()
    host.layoutEntries()
    precondition(
      popped === destination && secondary.topViewController === pane
        && coveredSearchRoots(host) == [40], "Back restored the covered detail")
    search.dismissing = true
    search.isActive = false
    host.layoutEntries()
    precondition(
      searchDetailBase(pane) == detail.visit,
      "dismissal restored the covered page before UIKit finished")
    search.dismissing = false
    host.layoutEntries()
    precondition(
      secondary.viewControllers == [page] && secondary.isNavigationBarHidden
        && !secondary.navigationBar.prefersLargeTitles && page.navigationItem.title == nil,
      "dismissal changed the covered page")
    precondition(host.restored === page, "dismissal skipped the restored title")
    precondition(
      pane.parent == nil && coveredSearchRoots(host) == [21], "dismissed results were remounted")
    search.isActive = true
    host.layoutEntries()
    precondition(secondary.topViewController === pane, "search replaced the result controller")
    primary.removeFromParent()
    host.layoutEntries()
    precondition(
      results.superview === host && results.frame.minX == 320,
      "separate columns lost their projected bounds")
    precondition(resultParent(host, 21) === results, "column change replaced results")
    checkRoute()
    search.isActive = false
    host.layoutEntries()
    scene.entries.removeLast()
    let empty = UIViewController()
    secondary.setViewControllers([empty], animated: false)
    split.addChild(primary)
    search.isActive = true
    host.layoutEntries()
    precondition(
      searchDetailStack(secondary, [destination]) == [pane, destination]
        && searchDetailStack(secondary, []) == [pane] && searchDetailBase(pane) == 0,
      "an empty detail became a Back step")
    search.isActive = false
    host.layoutEntries()
    precondition(secondary.viewControllers == [empty], "dismissal replaced the blank detail")
    print("Search replacement passed")
  }
}
