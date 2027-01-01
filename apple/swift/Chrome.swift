import ObjectiveC
import UIKit

let chromeReadoutFlag: UInt32 = 1 << 5
/// A button inside the inline title.
let chromeTitleButton: UInt32 = 1 << 26
/// A tab of the header’s tab list. The title view shows it.
let chromeSegmentFlag: UInt32 = 1 << 17
/// A tap opens the item's menu, so the item has no action of its own.
let barMenuTap: UInt32 = 1 << 30

@MainActor private func layoutTabBarHostHook(_: UIView) {}
@MainActor private func makeBarSelect(_: some UIView, _: UInt32, _: Snapshot) -> ProjectedBarButton?
{ nil }
@MainActor private func refreshBarSelects(
  _: some UIView, _: Snapshot, _: Set<UInt32>, _: Set<UInt32>, _: Set<UInt32>
) {}

@MainActor func projectedOverflow(_: some UINavigationItem) -> [UIBarButtonItem] { [] }
@MainActor func projectedTitleCommands(_: some UINavigationItem) -> [UIBarButtonItem] { [] }
@MainActor private func installTitleCommands(
  _: some UIViewController, _: (UInt32) -> [UIBarButtonItem]
) {}

// A module can install a menu anywhere in the navigation item. Replace
// only the buttons created here, in UIKit order from the outside edge.
class ProjectedBarButton: UIBarButtonItem {
  func represents(_ item: UIBarButtonItem) -> Bool { self === item }
  var toolbarGroup: UInt32?
  weak var owner: UIViewController?

  // A tab can return to the window before the next projection of its navigation item.
  func detachReadout() {
    guard customView != nil, !isBottomAction(self) else { return }
    if let bar = owner?.navigationItem {
      // Readouts occupy singleton groups. Removing the item alone leaves a gap.
      func remaining(_ items: [UIBarButtonItem]) -> [UIBarButtonItem]? {
        groupedBarItems(items.filter { $0 !== self && !($0 is ProjectedBarSpace) })
      }
      if let left = bar.leadingButtons, left.contains(self) {
        if bar.leadingItemGroups.isEmpty {
          bar.installLeadingItems(remaining(left) ?? [])
        } else {
          let groups = bar.leadingItemGroups.filter { !$0.barButtonItems.contains(self) }
          bar.installLeadingItems(groups.flatMap(\.barButtonItems), groups: groups)
        }
      }
      if let right = bar.trailingButtons, right.contains(self) {
        if bar.trailingItemGroups.isEmpty {
          bar.trailingButtons = remaining(right)
        } else {
          bar.trailingItemGroups.removeAll { $0.barButtonItems.contains(self) }
        }
      }
    }
    customView = nil
  }

  #if BUTTON
    private var foreground: UInt64?
  #endif

  final func applyFace(_ id: UInt32, in scene: Snapshot, host: SessionView) {
    let previous = style
    defer { refreshBottomAction(self, previous) }
    if !applyBarConfirmation(self, scene, id) {
      applyBarProminence(self, scene, id)
    }
    #if BUTTON
      let ink: ExactSceneTextColour? = scene.row(id, .textcolour)
      let next = ink.map { UInt64($0.light) << 32 | UInt64($0.dark) }
      guard next != foreground else { return }
      foreground = next
      tintColor = ink.map { host.packedControlColour($0.light, $0.dark) }
    #endif
  }
}

final class ProjectedBarSpace: ProjectedBarButton {}

@MainActor
private func groupedBarItems(_ items: [UIBarButtonItem]) -> [UIBarButtonItem]? {
  if items.isEmpty { return nil }
  guard #available(iOS 26, *), items.count > 1 else { return items }
  // UIKit separates successive glass groups with a native fixed space.
  var result: [UIBarButtonItem] = []
  for item in items {
    if let previous = result.last as? ProjectedBarButton, !(previous is BoundBackItem),
      let next = item as? ProjectedBarButton, previous.toolbarGroup != next.toolbarGroup
    {
      result.append(ProjectedBarSpace(barButtonSystemItem: .fixedSpace, target: nil, action: nil))
    }
    result.append(item)
  }
  return result
}

@MainActor
private func replacingProjectedButtons(
  _ current: [UIBarButtonItem]?, with buttons: [UIBarButtonItem], grouped: Bool
) -> [UIBarButtonItem]? {
  guard let current, current.contains(where: { !($0 is ProjectedBarButton) }) else {
    return grouped ? buttons : groupedBarItems(buttons)
  }
  if grouped {
    var result = replaceGroupSlots(current, with: buttons)
    if let back = buttons.first as? BoundBackItem { moveBackFirst(back, in: &result) }
    return result
  }
  var replacements = buttons.makeIterator()
  var result = current.compactMap { item -> UIBarButtonItem? in
    if item is ProjectedBarSpace { return nil }
    return item is ProjectedBarButton ? replacements.next() : item
  }
  result.append(contentsOf: replacements)
  if let back = buttons.first as? BoundBackItem { moveBackFirst(back, in: &result) }
  return groupedBarItems(result)
}

// The visible Back item owns both the guard and the native pop gesture.
@MainActor @discardableResult
private func moveBackFirst(_ back: BoundBackItem, in items: inout [UIBarButtonItem]) -> Bool {
  guard items.first !== back else { return false }
  items.removeAll { $0 === back }
  items.insert(back, at: 0)
  return true
}

private struct WeakViewRef: Equatable {
  weak var view: UIView?
  static func == (lhs: Self, rhs: Self) -> Bool { lhs.view === rhs.view }
}

struct BarGroup: Equatable {
  let title: String
  let compact: Bool
}

@MainActor private func namedBarGroup<T>(_: T, _: UInt32?) -> BarGroup? { nil }
@MainActor private func replaceGroupSlots<T>(_: T, with items: [UIBarButtonItem])
  -> [UIBarButtonItem]
{ items }
@MainActor private func preserveBarGroups<T>(_: T) -> (() -> Void)? { nil }
@MainActor private func barGroups<T>(_: T, _: [UIBarButtonItem]) -> [UIBarButtonItemGroup] { [] }

@MainActor @inline(__always) private func installBarCustomization(
  _: some UINavigationItem, _: (UInt32) -> [(UIBarButtonItem, String)]
) -> UInt32 { 0 }

@MainActor @inline(__always) private func usesCustomCenter(_: some UINavigationItem) -> Bool {
  false
}

@MainActor @inline(__always) private func centerContains(
  _: some UINavigationItem, _: UIBarButtonItem, openingMenu _: Bool
) -> Bool { false }

@MainActor private func applyHeaderStyle<T>(_: T, _: UInt32) {}
@MainActor private func installCenterActions<T>(_: T, _: [UIBarButtonItem]) {}

extension UINavigationItem {
  // Read either representation in outside-edge order. Assign only for flat presentation.
  fileprivate(set) var leadingButtons: [UIBarButtonItem]? {
    get { leftBarButtonItems ?? leadingItemGroups.flatMap(\.barButtonItems) }
    set {
      if !leadingItemGroups.isEmpty { leadingItemGroups = [] }
      leftBarButtonItems = newValue
    }
  }

  fileprivate(set) var trailingButtons: [UIBarButtonItem]? {
    get {
      rightBarButtonItems ?? trailingItemGroups.reversed().flatMap { $0.barButtonItems.reversed() }
    }
    set {
      if !trailingItemGroups.isEmpty { trailingItemGroups = [] }
      rightBarButtonItems = newValue
    }
  }

  func anchor(for item: UIBarButtonItem, openingMenu: Bool = false) -> UIBarButtonItem? {
    if usesCustomCenter(self) {
      if centerContains(self, item, openingMenu: openingMenu) { return item }
    } else if barPlacementMask != 0,
      centerItemGroups.contains(where: { $0.barButtonItems.contains(item) })
    {
      return item
    }
    for group in leadingItemGroups + trailingItemGroups {
      if group.barButtonItems.contains(item) {
        return group.isDisplayingRepresentativeItem ? group.representativeItem : item
      }
      if let button = group.barButtonItems.first as? ProjectedBarButton, button.represents(item) {
        return button
      }
    }
    return leadingButtons?.contains(item) == true || trailingButtons?.contains(item) == true
      ? item : nil
  }
}

private struct ChromeBarItemKey: Equatable {
  let group: UInt32?
  let named: BarGroup?
  let id, generation, flags: UInt32
  var spec: String
  let readout: WeakViewRef?
  let search: Bool

  @MainActor func changedLabel(to next: Self) -> (label: String, fallback: String)? {
    var revised = self
    revised.spec = next.spec
    guard revised == next, barRole(flags) == nil else { return nil }
    var old = ChromeItemFields(spec)
    var updated = ChromeItemFields(next.spec)
    let (oldTitle, oldSymbol, _) = old.button()
    let (title, symbol, label) = updated.button()
    guard old.bytes.elementsEqual(updated.bytes) else { return nil }
    guard oldTitle.utf8.elementsEqual(title.utf8), oldSymbol.isEmpty, symbol.isEmpty, !label.isEmpty
    else { return nil }
    return (label, title.isEmpty ? label : title)
  }

  /// By bytes: a font can draw canonical equivalents with different glyphs.
  static func == (a: Self, b: Self) -> Bool {
    (a.group, a.id, a.generation, a.flags, a.search)
      == (b.group, b.id, b.generation, b.flags, b.search)
      && a.named == b.named && a.readout == b.readout && a.spec.utf8.elementsEqual(b.spec.utf8)
  }
}

private struct ChromeBackKey: Equatable {
  let id: UInt32
  let testId: String?
  let label: String?
  let display: BarBackTitle
  var title: String? { display.text }
  let disabled: Bool
}

private final class BoundBackItem: ProjectedBarButton {
  var guardAction: UIAction?
}

extension UINavigationItem {
  // UIKit synthesizes another Back button if backAction stays set while a
  // custom item hides the system button. Keep the guard on the visible item.
  var routeBackAction: UIAction? {
    get { (leadingButtons?.first as? BoundBackItem)?.guardAction ?? backAction }
    set {
      if let bound = leadingButtons?.first as? BoundBackItem {
        bound.guardAction = newValue
      } else {
        backAction = newValue
      }
    }
  }

  fileprivate func installLeadingItems(
    _ items: [UIBarButtonItem], groups: [UIBarButtonItemGroup]? = nil
  ) {
    let previous = leadingButtons?.first as? BoundBackItem
    let bound = items.first as? BoundBackItem
    let action = routeBackAction
    bound?.guardAction = action
    if bound != nil && backAction != nil { backAction = nil }
    hidesBackButton = bound != nil
    leftItemsSupplementBackButton = bound == nil && !items.isEmpty
    if let groups {
      leadingItemGroups = groups
    } else {
      leadingButtons = items.isEmpty ? nil : items
    }
    if previous != nil && bound == nil { backAction = action }
    if previous !== bound { previous?.guardAction = nil }
  }
}

private struct ChromeBarSignature: Equatable {
  let route: UInt32
  let back: ChromeBackKey?
  let leading: [ChromeBarItemKey]
  let trailing: [ChromeBarItemKey]
  let tools: [ChromeBarItemKey]
}

/// The colour that an opaque bar takes from its page, and the title's colour where the system's is
/// hard to read on the page.
struct BarGround: Equatable {
  let color: UIColor?
  let ink: UIColor?
}

// Keep title styling local to the item. A controller can outlive the heading
// that supplied its font, or change between transparent and standard edges.
@MainActor
private final class ChromeTitle {
  weak var controller: UIViewController?
  private let saved: [UINavigationBarAppearance?]
  private var weight: UInt32 = 0
  // 2 clears the background at the top of the page only, 3 always. 4 never lets the page through.
  private var mode: UInt32 = 0
  private var large = false
  private(set) var ground: BarGround?
  private weak var edge: UIScrollView?
  private(set) var subtitle: UInt32 = 0
  var projected = false
  var needsAppearance = false

  init(_ controller: UIViewController) {
    self.controller = controller
    let item = controller.navigationItem
    saved = [
      item.standardAppearance, item.compactAppearance, item.scrollEdgeAppearance,
      item.compactScrollEdgeAppearance,
    ]
  }

  func apply(
    _ row: ExactSceneChrome?, in scene: Snapshot, traits: UITraitCollection,
    on bar: UINavigationBar, over page: BarGround?
  ) {
    let previous = subtitle
    subtitle = row?.subtitle ?? 0
    if subtitle != 0 || previous != 0 { updateSubtitle(in: scene) }
    let next = row?.title_weight ?? 0
    let look = row?.mode ?? 0
    let big = row?.title_mode == 1
    if look != 3 { clearEdge(nil) }
    if next != weight || look != mode || big != large || page != ground || needsAppearance {
      weight = next
      mode = look
      large = big
      ground = page
      updateAppearance(traits, on: bar)
    }
  }

  func clearEdge(_ scroll: UIScrollView?) {
    guard mode == 3 || scroll == nil, edge !== scroll else { return }
    dimTop(edge, true)
    dimTop(scroll, false)
    edge = scroll
  }

  func updateSubtitle(in scene: Snapshot) {
    guard let item = controller?.navigationItem else { return }
    let raw = subtitle == 0 ? "" : scene.text(subtitle)
    let text = raw.components(separatedBy: CharacterSet(charactersIn: " \t\n\r"))
      .filter { !$0.isEmpty }.joined(separator: " ")
    let value = text.isEmpty ? nil : text
    let leading = leadingSubtitle(item, value)
    if #available(iOS 26.0, *) {
      let native = leading ? nil : value
      if item.subtitle != native { item.subtitle = native }
    }
  }

  func updateAppearance(_ traits: UITraitCollection, on bar: UINavigationBar) {
    guard let item = controller?.navigationItem else { return }
    needsAppearance = false
    func face(_ index: Int, _ base: UINavigationBarAppearance?) -> UINavigationBarAppearance? {
      let clear = mode == 3 || mode == 2 && index >= 2
      var opaque = mode == 4
      // From iOS 26 UIKit draws this background over a large title.
      if #available(iOS 26.0, tvOS 26.0, *), large, index == 2 { opaque = false }
      if !clear && !opaque && weight == 0 && ground?.ink == nil { return saved[index] }
      let appearance: UINavigationBarAppearance
      if clear {
        appearance = UINavigationBarAppearance()
        appearance.configureWithTransparentBackground()
      } else {
        appearance = (saved[index] ?? base ?? bar.standardAppearance).copy()
        if opaque {
          appearance.configureWithOpaqueBackground()
          if let color = ground?.color { appearance.backgroundColor = color }
        } else if index >= 2, weight == 0, saved[index] ?? base == nil {
          // A bar without an appearance of its own is clear at the edge.
          appearance.configureWithTransparentBackground()
        }
      }
      // Before iOS 26 a scrolled bar has the system's material between the page and the title.
      var onPage = clear || opaque || index >= 2
      if #available(iOS 26.0, tvOS 26.0, *) { onPage = true }
      if opaque, ground?.color == nil { onPage = false }
      if onPage, let ink = ground?.ink {
        appearance.titleTextAttributes[.foregroundColor] = ink
        appearance.largeTitleTextAttributes[.foregroundColor] = ink
        if #available(iOS 26.0, *) {
          appearance.subtitleTextAttributes[.foregroundColor] = ink
          appearance.largeSubtitleTextAttributes[.foregroundColor] = ink
        }
      }
      #if TEXT_STYLES
        if weight != 0 {
          // UIKit stops its own inline title at this size, so that more of a long one fits.
          let largest = UITraitCollection(preferredContentSizeCategory: .extraExtraLarge)
          func font(_ style: UIFont.TextStyle) -> UIFont {
            var size = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits).pointSize
            if style == .headline {
              size = min(
                size, UIFont.preferredFont(forTextStyle: style, compatibleWith: largest).pointSize)
            }
            return .systemFont(ofSize: size, weight: textWeight(weight))
          }
          appearance.titleTextAttributes[.font] = font(.headline)
          appearance.largeTitleTextAttributes[.font] = font(.largeTitle)
        }
      #endif
      return appearance
    }
    item.standardAppearance = face(0, bar.standardAppearance)
    item.compactAppearance = face(1, bar.compactAppearance)
    item.scrollEdgeAppearance = face(2, bar.scrollEdgeAppearance)
    item.compactScrollEdgeAppearance = face(3, bar.compactScrollEdgeAppearance)
    updateLeadingTitleStyle(item)
    updateTitleGroupStyle(item)
  }
}

@inline(__always) private func toolbarPage<T>(_: T, _ route: UInt32, _: UInt32) -> UInt32 { route }

/// The covered row at the end of the page that supplies its toolbar items.
@MainActor
func bottomToolbar(_ route: UInt32, _ chrome: ExactSceneChrome?, in scene: Snapshot) -> UInt32? {
  let page = toolbarPage(scene, route, chrome?.header ?? 0)
  guard let id = scene.children(page).last, id != chrome?.header else { return nil }
  return (scene.row(id, .covered) as ExactSceneCovered?)?.node
}

@MainActor
final class ChromeBarCache {
  private struct Entry {
    weak var controller: UIViewController?
    var signature: ChromeBarSignature
  }
  struct BackBinding {
    weak var controller: UIViewController?
    var routeNode: UInt32
  }
  private static let key = unsafeBitCast(ChromeBarCache.self, to: UnsafeRawPointer.self)
  private var entries: [ObjectIdentifier: Entry] = [:]
  fileprivate var titles: [ObjectIdentifier: ChromeTitle] = [:]
  var itemsByNode: [UInt32: UIBarButtonItem] = [:]
  var backByNode: [UInt32: BackBinding] = [:]

  var releasedReadouts: [UInt32] = []
  var restoredBars: Set<UINavigationController>?

  fileprivate func updateSignature(_ next: ChromeBarSignature?, for controller: UIViewController)
    -> Bool
  {
    let key = ObjectIdentifier(controller)
    if let old = entries[key] {
      let prior = old.signature
      // A different tab can take the same node while this controller is detached.
      func owns(_ item: ChromeBarItemKey) -> Bool {
        item.search || (itemsByNode[item.id] as? ProjectedBarButton)?.owner === controller
      }
      if old.controller === controller, prior == next,
        prior.leading.allSatisfy(owns), prior.trailing.allSatisfy(owns),
        prior.tools.allSatisfy(owns)
      {
        return false
      }
      // UIKit can be tracking an action while another button changes.
      var buttons: [UInt32: ChromeBarItemKey] = [:]
      if let next, old.controller === controller, prior.route == next.route {
        for item in next.tools + next.leading + next.trailing where item.readout == nil {
          buttons[item.id] = item
        }
      }
      let trackReadouts = chromeReadoutCacheEnabled(self)
      var retained = true
      for item in prior.tools + prior.leading + prior.trailing {
        guard owns(item) else {
          retained = false
          continue
        }
        if buttons[item.id] == item { continue }
        if item.named == nil, let next = buttons[item.id],
          relabelBadge(itemsByNode[item.id], item.changedLabel(to: next))
        {
          continue
        }
        retained = false
        if trackReadouts, (item.flags & chromeReadoutFlag) != 0 { releasedReadouts.append(item.id) }
        itemsByNode[item.id] = nil
      }
      if retained, old.controller === controller, let next, prior.route == next.route,
        prior.back == next.back,
        prior.leading.elementsEqual(next.leading, by: { $0.id == $1.id }),
        prior.trailing.elementsEqual(next.trailing, by: { $0.id == $1.id }),
        prior.tools.elementsEqual(next.tools, by: { $0.id == $1.id })
      {
        entries[key] = Entry(controller: controller, signature: next)
        return false
      }
    }
    entries[key] = next.map { Entry(controller: controller, signature: $0) }
    return true
  }

  func prune(liveControllers: [UInt64: UIViewController], in scene: Snapshot, on ui: SessionView) {
    var routes: [ObjectIdentifier: UInt32] = [:]
    for entry in scene.entries {
      if let c = liveControllers[entry.visit] { routes[ObjectIdentifier(c)] = entry.node }
    }
    let trackReadouts = chromeReadoutCacheEnabled(self)
    entries = entries.filter { key, e in
      e.controller != nil && routes[key] == e.signature.route
    }
    itemsByNode = itemsByNode.filter { id, item in
      if scene.node(id) != nil, let owner = (item as? ProjectedBarButton)?.owner,
        let row: ExactSceneChromeItem = scene.row(id, .chromeitem),
        entries[ObjectIdentifier(owner)]?.signature.route == row.route,
        item.customView == nil || isBarSpinner(item) || isBottomAction(item)
          || (ui.views[id] === item.customView && chromeReadoutRoute(ui, id, scene) == row.route)
      {
        return true
      }
      if trackReadouts, item.customView != nil, !isBottomAction(item) {
        (item as? ProjectedBarButton)?.detachReadout()
        releasedReadouts.append(id)
      }
      return false
    }
    titles = titles.filter { $0.value.controller != nil && routes[$0.key] != nil }
    backByNode = backByNode.filter { id, back in
      guard scene.node(id) != nil else { return false }
      let route = back.controller.flatMap { routes[ObjectIdentifier($0)] }
      let chrome = ui.chrome(back.routeNode)
      let keep = route == back.routeNode && chrome?.bar != 2 && chrome?.back == id
      if !keep { ui.projectBackTestIdentifier(id, native: false) }
      return keep
    }
  }

  static func attached(to view: SessionView) -> ChromeBarCache? {
    objc_getAssociatedObject(view, key) as? ChromeBarCache
  }

  static func ensure(on view: SessionView) -> ChromeBarCache {
    if let existing = attached(to: view) { return existing }
    let cache = ChromeBarCache()
    objc_setAssociatedObject(view, key, cache, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return cache
  }
}

@inline(__always) private func relabelBadge<T>(
  _: T?, _: @autoclosure () -> (label: String, fallback: String)?
) -> Bool { false }

struct ChromeItemFields {
  fileprivate var bytes: Substring.UTF8View

  init(_ spec: String) { bytes = spec.utf8[...] }

  mutating func read() -> String {
    guard let end = bytes.firstIndex(where: { !(48...57).contains($0) }), bytes[end] == 58,
      let length = Int(String(decoding: bytes[..<end], as: UTF8.self)), length >= 0
    else { return "" }
    let field = bytes[bytes.index(after: end)...].prefix(length)
    guard field.count == length else { return "" }
    bytes = bytes[field.endIndex...]
    return String(decoding: field, as: UTF8.self)
  }

  mutating func button() -> (String, String, String) { (read(), read(), read()) }
}

func decodeChromeItemSpec(_ raw: String) -> (String, String, String) {
  var fields = ChromeItemFields(raw)
  return fields.button()
}

private func publishesLayout(_: some UIView) -> Bool { false }
@MainActor func hidesNavigationBar(_ host: SessionView, _ entries: [ExactSceneEntry]) -> Bool {
  host.barHidden(entries.last, depth: entries.count)
}

extension SessionView {
  func chrome(_ id: UInt32) -> ExactSceneChrome? { snapshot?.row(id, .chrome) }
  private func chromeItemRoute(_ id: UInt32) -> UInt32? {
    (snapshot?.row(id, .chromeitem) as ExactSceneChromeItem?)?.route
  }
  // Read the old snapshot before applying moves or implicit side-row removals.
  func chromeItemRoutes(
    _ removals: some Sequence<ExactSceneRemoval>, _ items: some Sequence<ExactSceneChromeItem>,
    readout: (UInt32) -> Void = { _ in }
  ) -> Set<UInt32> {
    var routes = Set<UInt32>()
    for r in removals
    where r.table == SceneTable.node.rawValue || r.table == SceneTable.chromeitem.rawValue {
      let id = UInt32(truncatingIfNeeded: r.key)
      if let old: ExactSceneChromeItem = snapshot?.row(id, .chromeitem) {
        routes.insert(old.route)
        if (old.flags & chromeReadoutFlag) != 0 { readout(id) }
      }
    }
    for row in items {
      if let old = chromeItemRoute(row.node) { routes.insert(old) }
      routes.insert(row.route)
      if (row.flags & chromeReadoutFlag) != 0 { readout(row.node) }
    }
    return routes
  }
  func chromeSideText(_ table: SceneTable, _ id: UInt32) -> String {
    guard let s = snapshot else { return "" }
    return stringBytes { exact_snapshot_side_text(s.raw, table.rawValue, UInt64(id), $0) }
  }
  func chromeTitle(_ id: UInt32) -> String { chromeSideText(.chrome, id) }
  var chromeCoversWindow: Bool {
    #if VIEWPORT
      return viewportCover
    #else
      return false
    #endif
  }
  func chromeRect(_ entry: ExactSceneEntry) -> CGRect {
    guard let c = controllers[entry.visit] else { return bounds }
    if chromeCoversWindow { return c.view.bounds }
    return chrome(entry.node)?.mode == 2 ? c.view.bounds : c.view.safeAreaLayoutGuide.layoutFrame
  }
  var nativeContentRect: CGRect? {
    if let rect = tabBarContentRectHook(self) { return rect }
    guard let outlet = viewportOutlet, let e = entryGroups()[outlet]?.last,
      let c = controllers[e.visit]
    else { return nil }
    let content = chromeRect(e)
    var whole = c.view.bounds
    if e.column != 0, publishesLayout(self) {
      // UIKit can clip the old detail to a shrinking window. Only the part
      // of each inset inside the session can reduce the new viewport.
      let window = c.view.convert(bounds, from: self)
      whole = whole.intersection(window.union(content))
    }
    // The viewport pays only the platform's insets. An authored outlet may occupy
    // part of the session; feeding its height back into layout shrinks it each turn.
    return bounds.inset(
      by: UIEdgeInsets(
        top: content.minY - whole.minY, left: content.minX - whole.minX,
        bottom: whole.maxY - content.maxY, right: whole.maxX - content.maxX))
  }
  func chromeOwnsBackTestIdentifier(_ id: UInt32) -> Bool {
    ChromeBarCache.attached(to: self)?.backByNode[id]?.controller != nil
  }
  fileprivate func barHidden(_ entry: ExactSceneEntry?, depth: Int) -> Bool {
    entry.flatMap { chrome($0.node) }.map { $0.bar == 2 } ?? (depth <= 1)
  }

  private func showToolbar(_ nav: UINavigationController, _ page: UIViewController, animated: Bool)
  {
    let hidden = page.toolbarItems?.isEmpty != false
    guard nav.isToolbarHidden != hidden else { return }
    nav.setToolbarHidden(hidden, animated: animated)
    layoutTabBarHostHook(self)
  }

  func preparePopChrome(
    _ nav: UINavigationController, _ page: UIViewController, stack: (UInt32, [ExactSceneEntry])?,
    animated: Bool = true
  ) {
    showToolbar(nav, page, animated: animated)
    // Read the destination bar from the stack that still includes the departing page.
    guard let (outlet, entries) = stack,
      navigation[outlet] === nav, searchDetailRoot(nav) == nil,
      let index = entries.dropLast().lastIndex(where: { controllers[$0.visit] === page })
    else { return }
    let hidden = barHidden(entries[index], depth: index + 1)
    // A second swipe can start while UIKit still shows the first swipe’s destination bar.
    if let change = nav.transitionCoordinator, change.initiallyInteractive || change.isInteractive {
      guard let from = change.viewController(forKey: .from), let origin = entries.last,
        change.animate(
          alongsideTransition: nil,
          completion: { [weak self, weak nav, weak from] context in
            guard context.isCancelled else { return }
            // UIKit finishes restoring its bar after the completion callbacks return.
            DispatchQueue.main.async { [weak self, weak nav, weak from] in
              guard let self, let nav, let from, nav.topViewController === from,
                self.controllers[origin.visit] === from
              else { return }
              // A revision can change the departing bar or replace its stack mid-swipe.
              let page =
                self.navigation[outlet] === nav
                ? self.entryGroups()[outlet]?.last { $0.column == origin.column }
                : self.snapshot?.entries.first { $0.visit == origin.visit }
              guard let page, page.visit == origin.visit else { return }
              self.showToolbar(nav, from, animated: false)
              let restoreHidden = self.barHidden(page, depth: nav.viewControllers.count)
              if self.navigation[outlet] === nav,
                deferPendingNavigationBarHidden(
                  self, outlet: outlet, column: 0, hidden: restoreHidden)
              {
                return
              }
              self.setBarHidden(nav, restoreHidden)
              nav.view.layoutIfNeeded()
              if !restoreHidden { restoreBarEdge(nav) }
            }
          })
      else { return }
    }
    setBarHidden(nav, hidden, animated: animated)
  }

  private func setBarHidden(_ nav: UINavigationController, _ hidden: Bool, animated: Bool = false) {
    guard nav.isNavigationBarHidden != hidden else { return }
    nav.setNavigationBarHidden(hidden, animated: animated)
  }

  @discardableResult private func bindChromeBackItem(
    _ controller: UIViewController, routeNode: UInt32, chrome row: ExactSceneChrome?
  ) -> UInt32? {
    #if TEST_IDENTIFIERS || BACK_GUARDS
      guard let row, row.bar != 2, row.back != 0 else { return nil }
      let cache = ChromeBarCache.ensure(on: self)
      cache.backByNode[row.back] = .init(controller: controller, routeNode: routeNode)
      projectBackTestIdentifier(row.back, native: true)
      return row.back
    #else
      return nil
    #endif
  }
  private func syncChromeBackBindings(for entries: [ExactSceneEntry]) -> Bool {
    let hidden = barHidden(entries.last, depth: entries.count)
    #if TEST_IDENTIFIERS || BACK_GUARDS
      let cache = ChromeBarCache.ensure(on: self)
      let active = Set(
        entries.dropFirst().compactMap { entry -> UInt32? in
          guard !hidden, let c = controllers[entry.visit] else { return nil }
          return bindChromeBackItem(c, routeNode: entry.node, chrome: chrome(entry.node))
        })
      let routes = Set(entries.map(\.node))
      for (id, binding) in cache.backByNode
      where routes.contains(binding.routeNode) && !active.contains(id) {
        cache.backByNode.removeValue(forKey: id)
        projectBackTestIdentifier(id, native: false)
      }
    #endif
    return hidden
  }
  func sharingBarItem(_ id: UInt32, in window: UIWindow) -> (UIViewController, UIBarButtonItem)? {
    currentBarItem(id, in: window, openingMenu: false)
  }

  func currentBarItem(_ id: UInt32, in window: UIWindow, openingMenu: Bool) -> (
    UIViewController, UIBarButtonItem
  )? {
    guard let item = projectedBarItems[id] as? ProjectedBarButton, let controller = item.owner,
      controller.viewIfLoaded?.window === window,
      let nav = controller.navigationController, nav.topViewController === controller
    else { return nil }
    if !nav.isToolbarHidden, controller.toolbarItems?.contains(item) == true {
      return (controller, item)
    }
    guard !nav.isNavigationBarHidden else { return nil }
    let bar = controller.navigationItem
    return barPlacementMask != 0 && bar.pinnedTrailingGroup?.barButtonItems.contains(item) == true
      || barPlacementMask != 0 && projectedOverflow(bar).contains(item)
      || barPlacementMask != 0 && projectedTitleCommands(bar).contains(item)
      || bar.anchor(for: item, openingMenu: openingMenu) != nil ? (controller, item) : nil
  }

  var projectedBarItems: [UInt32: UIBarButtonItem] {
    ChromeBarCache.attached(to: self)?.itemsByNode ?? [:]
  }
  private func barIdentifier(_ value: String?) -> String? {
    value?.isEmpty == false ? value : nil
  }
  func updateChromeBarItemTestIdentifier(_ id: UInt32, _ identifier: String?) {
    guard let cache = ChromeBarCache.attached(to: self) else { return }
    let next = barIdentifier(identifier)
    updateTitleButtonIdentifier(self, id, next)
    if let item = cache.itemsByNode[id], item.accessibilityIdentifier != next {
      item.accessibilityIdentifier = next
    }
    guard let binding = cache.backByNode[id], let s = snapshot else { return }
    refreshBarItems(binding.controller, binding.routeNode, s)
  }
  private func refreshBarItems(_ controller: UIViewController?, _ route: UInt32, _ s: Snapshot) {
    guard let controller else { return }
    if applyChromeBarItems(controller, routeNode: route, chrome: chrome(route), in: s) {
      notifyNavigationObservers(controller, itemsOnly: true)
    }
  }
  private func barImage(_ symbol: String, _ id: UInt32, _ scene: Snapshot) -> UIImage? {
    guard !symbol.isEmpty else { return nil }
    let points = scene.firstChild(id, only: true).flatMap { scene.font($0) }
    let image = symbolImage(symbol, points: points.map { CGFloat($0) } ?? 22)
    guard let points, image?.isSymbolImage == true else { return image }
    return image?.applyingSymbolConfiguration(.init(pointSize: CGFloat(points)))
  }

  @discardableResult func applyChromeBarItems(
    _ controller: UIViewController, routeNode: UInt32, chrome: ExactSceneChrome?, in s: Snapshot
  ) -> Bool {
    let cache = ChromeBarCache.ensure(on: self)
    let bar = controller.navigationItem
    var backKey: ChromeBackKey?
    #if TEST_IDENTIFIERS || BACK_GUARDS
      if let backNode = chrome?.back, cache.backByNode[backNode]?.controller === controller,
        let node = s.node(backNode)
      {
        let disabled = node.flags & SceneFlag.disabled != 0
        let explicit: ExactSceneLabel? = s.row(backNode, .label)
        let name = explicit == nil ? "" : s.name(backNode)
        let label = name.allSatisfy(\.isWhitespace) ? nil : name
        let title = barBackTitle(self, backNode)
        if disabled || label != nil || title != nil {
          backKey = ChromeBackKey(
            id: backNode, testId: barIdentifier(testIdentifier(backNode)), label: label,
            display: BarBackTitle(text: title), disabled: disabled)
        }
      }
    #endif
    let hasHeader = chrome.map { $0.bar != 2 && $0.header != 0 } ?? false
    // A change of header can release the editor even when the next bar has no items.
    defer {
      if !usesCustomCenter(bar) {
        applyHeaderStyle(bar, hasHeader ? chrome?.title_mode ?? 0 : 0)
      }
    }
    let toolbar = bottomToolbar(routeNode, chrome, in: s)
    let projecting = hasHeader || backKey != nil || toolbar != nil
    var rows: [(UInt32, ChromeBarItemKey)] = []
    var titleGroup: UInt32?
    var segments: [UInt32] = []
    func collect(_ root: UInt32) {
      var stack = s.children(root).reversed().map { ($0, UInt32?.none) }
      var seen = Set<UInt32>()
      while let (id, group) = stack.popLast() {
        guard seen.insert(id).inserted else { continue }
        guard let row: ExactSceneChromeItem = s.row(id, .chromeitem),
          row.route == routeNode, row.header == root
        else {
          if root == toolbar { continue }
          let enclosing = s.role(id) == .group ? id : group
          for child in s.children(id).reversed() { stack.append((child, enclosing)) }
          continue
        }
        if row.flags & chromeTitleButton != 0, let group {
          titleGroup = group
          continue
        }
        if row.flags & chromeSegmentFlag != 0 { segments.append(id) }
        guard row.flags & (2048 | chromeSegmentFlag) == 0, let node = s.node(id) else { continue }
        let search = node.kind == SceneKind.field.rawValue
        if search && root != toolbar { continue }
        let readout = (row.flags & chromeReadoutFlag) != 0
        if readout && views[id] == nil { continue }
        let raw = chromeSideText(.chromeitem, id)
        let key = ChromeBarItemKey(
          group: group, named: namedBarGroup(s, group), id: id, generation: node.generation,
          flags: search ? 1 << 6 : row.flags | barMenuFlag(self, id),
          spec: readout ? decodeChromeItemSpec(raw).2 : raw,
          readout: readout ? WeakViewRef(view: views[id]) : nil, search: search)
        rows.append((row.ordinal, key))
      }
    }
    if let chrome, hasHeader { collect(chrome.header) }
    if let toolbar { collect(toolbar) }
    projectTitleSegments(self, controller, segments, in: s)
    projectWordmark(self, controller, chrome)
    projectTitleGroup(self, controller, titleGroup, s)
    projectTitleEditor(self, controller, routeNode, hasHeader ? chrome?.header : nil, in: s)
    rows.sort { $0.0 < $1.0 }
    let bottom: UInt32 = 1 << 6
    var bottomKeys = rows.compactMap { $0.1.flags & bottom != 0 ? $0.1 : nil }
    // Without an action or a search field to draw, UIKit would show an empty toolbar.
    if !bottomKeys.contains(where: {
      $0.search ? searchToolbarItem(bar) != nil : $0.flags & (1 << 7) == 0
    }) {
      bottomKeys = []
    }
    let sig = ChromeBarSignature(
      route: routeNode, back: backKey,
      leading: rows.compactMap { $0.1.flags & (bottom | 1) == 0 ? $0.1 : nil },
      trailing: rows.compactMap { $0.1.flags & (bottom | 1) == 1 ? $0.1 : nil },
      tools: bottomKeys)
    let title = leadingTitleItem(bar)
    guard cache.updateSignature(projecting ? sig : nil, for: controller) || title.changed else {
      return false
    }
    func makeBarItem(_ item: ChromeBarItemKey) -> UIBarButtonItem? {
      let (id, generation) = (item.id, item.generation)
      if let current = cache.itemsByNode[id] as? ProjectedBarButton, current.owner === controller {
        return current
      }
      if chromeReadoutCacheEnabled(cache) {
        (cache.itemsByNode[id] as? ProjectedBarButton)?.detachReadout()
      }
      let barButton: ProjectedBarButton
      if item.flags & (1 << 7) != 0 {
        barButton = ProjectedBarButton(
          barButtonSystemItem: .flexibleSpace, target: nil, action: nil)
      } else if (item.flags & chromeReadoutFlag) != 0 {
        guard let view = item.readout?.view else { return nil }
        barButton = ProjectedBarButton(customView: view)
        view.isUserInteractionEnabled = false
        if #available(iOS 26, *) { barButton.hidesSharedBackground = true }
        if !item.spec.isEmpty { barButton.accessibilityLabel = item.spec }
      } else if let select = makeBarSelect(self, id, s) {
        barButton = select
        barButton.toolbarGroup = item.group
      } else {
        let (title, symbol, label) = decodeChromeItemSpec(item.spec)
        let image = barImage(symbol, id, s)
        let role = barRole(item.flags)
        // UIKit draws a role that shows nothing of the app's, and ignores a title set on it.
        let spinner = barSpinner(symbol)
        let system = image == nil && title.isEmpty && spinner == nil ? role?.item : nil
        barButton =
          system.map { ProjectedBarButton(barButtonSystemItem: $0, target: nil, action: nil) }
          ?? ProjectedBarButton()
        barButton.menu = barMenu(self, id, barButton)
        if item.flags & barMenuTap == 0 {
          barButton.primaryAction = UIAction { [weak self, weak barButton] _ in
            guard let self, let snap = snapshot, chromeItemRoute(id) == routeNode,
              let barButton, barButton.isEnabled, projectedBarItems[id] === barButton,
              snap.acceptsTarget(id, generation: generation)
            else { return }
            self.dispatchPress(id, generation: generation, snapshot: snap)
          }
        }
        barButton.toolbarGroup = item.group
        if system == nil {
          barButton.title = image == nil ? title : nil
          barButton.image = image
        }
        barButton.isEnabled = (item.flags & (1 << 1)) == 0
        let a11yLabel = !label.isEmpty ? label : !title.isEmpty ? title : role?.word ?? ""
        if !a11yLabel.isEmpty {
          // UIKit reads the item's title when it moves an icon into the overflow menu.
          if system == nil, image != nil || title.isEmpty { barButton.title = a11yLabel }
          barButton.accessibilityLabel = a11yLabel
        }
        barButton.applyFace(id, in: s, host: self)
        if let spinner {
          showBarSpinner(spinner, in: barButton)
        } else if item.flags & bottom != 0 {
          showBottomAction(barButton, title: title)
        }
        projectChromeBadge(self, id, barButton)
      }
      applyBarPriority(barButton, item.flags)
      applyBarAxis(barButton, item.flags)
      barButton.accessibilityIdentifier = barIdentifier(testIdentifier(id))
      barButton.owner = controller
      cache.itemsByNode[id] = barButton
      return barButton
    }
    var leftItems: [UIBarButtonItem] = []
    if let back = sig.back {
      let backButton = BoundBackItem()
      let chevron = back.title == nil ? UIImage(systemName: "chevron.backward") : nil
      backButton.primaryAction = UIAction(title: back.title ?? "", image: chevron) {
        [weak controller, weak backButton] _ in
        guard let controller, let backButton, backButton.isEnabled,
          controller.navigationItem.leadingButtons?.first === backButton,
          controller.navigationController?.topViewController === controller
        else { return }
        if let backAction = backButton.guardAction {
          backAction.performWithSender(nil, target: nil)
        } else {
          controller.navigationController?.popViewController(animated: true)
        }
      }
      backButton.isEnabled = !back.disabled
      backButton.accessibilityLabel =
        back.label ?? back.title
        ?? Bundle(for: UINavigationBar.self).localizedString(forKey: "Back", value: nil, table: nil)
      backButton.accessibilityIdentifier = back.testId
      leftItems.append(backButton)
    }
    let tools = sig.tools.compactMap { $0.search ? searchToolbarItem(bar) : makeBarItem($0) }
    if !tools.isEmpty
      || controller.toolbarItems?.contains(where: {
        $0 is ProjectedBarButton || $0 === searchToolbarItem(bar)
      }) == true
    {
      controller.toolbarItems = tools.isEmpty ? nil : tools
      if let nav = controller.navigationController, nav.topViewController === controller {
        showToolbar(nav, controller, animated: false)
      }
    }
    let custom = installBarCustomization(bar) { flag in
      (sig.leading + sig.trailing).compactMap { key in
        guard key.flags & flag != 0, let item = makeBarItem(key) else { return nil }
        return (item, key.spec)
      }
    }
    if barPlacementMask != 0 {
      let commands = sig.leading + sig.trailing
      func placed(_ value: UInt32) -> [UIBarButtonItem] {
        commands.compactMap { $0.flags & barPlacementMask == value ? makeBarItem($0) : nil }
      }
      installBarPlacements(bar, placed(1 << 23), placed(2 << 23))
      if custom == 0 { installCenterActions(bar, placed(3 << 23)) }
      installTitleCommands(controller, placed)
    }
    func ordinary(_ key: ChromeBarItemKey) -> UIBarButtonItem? {
      key.flags & (barPlacementMask | custom) == 0 ? makeBarItem(key) : nil
    }
    leftItems.append(contentsOf: sig.leading.compactMap(ordinary))
    if let button = title.button { leftItems.append(button) }
    func named(_ key: ChromeBarItemKey) -> Bool {
      key.named != nil && key.flags & barPlacementMask == 0
    }
    let grouped = sig.leading.contains(where: named) || sig.trailing.contains(where: named)
    let left = bar.leadingButtons
    let right = bar.trailingButtons
    let hadGroups = (bar.leadingItemGroups + bar.trailingItemGroups).contains {
      $0.barButtonItems.first is ProjectedBarButton
    }
    if projecting || bar.hidesBackButton || hadGroups
      || left?.contains(where: { $0 is ProjectedBarButton }) == true
    {
      let items = replacingProjectedButtons(left, with: leftItems, grouped: grouped) ?? []
      bar.installLeadingItems(items, groups: grouped ? barGroups(s, items) : nil)
      refreshPopGuard(controller)
    }
    if projecting || hadGroups
      || right?.contains(where: { $0 is ProjectedBarButton }) == true
    {
      // Only the item array counts from the outside edge. Groups follow reading order.
      let items = replacingProjectedButtons(
        right, with: sig.trailing.reversed().compactMap(ordinary), grouped: grouped)
      if grouped {
        bar.trailingItemGroups = barGroups(s, Array((items ?? []).reversed()))
      } else {
        bar.trailingButtons = items
      }
    }
    return true
  }

  func pushWithChrome(
    _ destination: UIViewController, _ entry: ExactSceneEntry?, on nav: UINavigationController
  ) {
    var reveal = false
    if let entry, let snapshot {
      // UIKit reads the title and subtitle before attaching the controller.
      let row = projectChromeTitle(destination, entry.node, in: snapshot, on: nav.navigationBar)
      if !nav.viewControllers.isEmpty {
        bindChromeBackItem(destination, routeNode: entry.node, chrome: row)
      }
      applyChromeBarItems(destination, routeNode: entry.node, chrome: row, in: snapshot)
      if row?.bar != 2 { notifyNavigationObservers(destination, preparing: entry.node) }
      reveal = navigation[entry.outlet] === nav && nav.isNavigationBarHidden && row?.bar != 2
    }
    nav.pushViewController(destination, animated: true)
    // A late reveal draws the incoming title over the departing page's own header.
    if reveal { nav.setNavigationBarHidden(false, animated: true) }
  }

  @discardableResult
  func projectChromeTitle(
    _ c: UIViewController, _ node: UInt32, in scene: Snapshot, on bar: UINavigationBar
  ) -> ExactSceneChrome? {
    let row = chrome(node)
    let arranged = arrangementOwnsBar(self, c)
    if !arranged {
      // UIKit reads both settings when it installs a stack or begins a push.
      if row?.title_mode == 1, !bar.prefersLargeTitles { bar.prefersLargeTitles = true }
      c.navigationItem.largeTitleDisplayMode = row?.title_mode == 1 ? .always : .never
    }
    setPageTitle(self, c, node)
    prepareLeadingTitle(c, arranged ? nil : row)
    let key = ObjectIdentifier(c)
    let prior = ChromeBarCache.attached(to: self)?.titles[key]
    let ground = barGround(self, c, node, bar, opaque: row?.mode == 4)
    let styled =
      ground != nil
      || row.map { $0.mode > 1 || $0.subtitle != 0 || $0.title_weight != 0 } ?? false
    guard styled || prior != nil else { return row }
    let title = prior.flatMap { $0.controller === c ? $0 : nil } ?? ChromeTitle(c)
    title.projected = true
    title.apply(row, in: scene, traits: traitCollection, on: bar, over: ground)
    ChromeBarCache.ensure(on: self).titles[key] = styled ? title : nil
    return row
  }

  // A page can change its colour, or the app its scheme, without a change to the bar.
  func refreshBarGround(_ c: UIViewController, _ node: UInt32) {
    guard let scene = snapshot, let bar = c.navigationController?.navigationBar else { return }
    let title = ChromeBarCache.attached(to: self)?.titles[ObjectIdentifier(c)]
    let next = barGround(self, c, node, bar, opaque: chrome(node)?.mode == 4)
    guard next != title?.ground else { return }
    projectChromeTitle(c, node, in: scene, on: bar)
    notifyNavigationObservers(c)
  }

  func notifyNavigationObservers(
    _ controller: UIViewController, preparing route: UInt32? = nil, itemsOnly: Bool = false
  ) {
    let item = controller.navigationItem
    let back = item.leadingButtons?.first as? BoundBackItem
    let restore = preserveBarGroups(item)
    projectNativeViewItems(self, controller, preparing: route)
    if !itemsOnly { projectNativeNavigationItem(self, controller) }
    restore?()
    // A module menu must supplement system Back or follow the host's bound Back.
    if let back {
      var items = item.leadingButtons ?? []
      if moveBackFirst(back, in: &items) {
        if item.leadingItemGroups.isEmpty {
          item.leadingButtons = items
        } else {
          let groups = item.leadingItemGroups.filter { !$0.barButtonItems.contains(back) }
          item.leadingItemGroups =
            [UIBarButtonItemGroup(barButtonItems: [back], representativeItem: nil)] + groups
        }
      }
    }
    item.leftItemsSupplementBackButton = !item.hidesBackButton && item.leadingButtons?.first != nil
  }

  func refreshChromeTitles(_ touched: Set<UInt32>?, restored nav: UINavigationController? = nil) {
    guard let cache = ChromeBarCache.attached(to: self), let scene = snapshot else { return }
    if let nav, cache.restoredBars?.insert(nav) != nil { return }
    for title in cache.titles.values {
      guard let controller = title.controller else { continue }
      if let nav, !title.needsAppearance || controller.navigationController !== nav { continue }
      if let touched, title.subtitle == 0 || !touched.contains(title.subtitle) { continue }
      guard title.projected, let bar = controller.navigationController?.navigationBar else {
        title.needsAppearance = true
        continue
      }
      if title.subtitle != 0 && (touched != nil || title.needsAppearance) {
        title.updateSubtitle(in: scene)
      }
      if touched == nil || title.needsAppearance {
        title.updateAppearance(traitCollection, on: bar)
      }
      notifyNavigationObservers(controller)
    }
  }

  func applyModalChrome() {
    guard let s = snapshot else { return }
    for modalGroup in modalEntryGroups() {
      guard let nav = modals.navigation[modalGroup.group] else { continue }
      // Let UIKit choose the initial title height at the presented sheet size.
      let layout = nav.viewIfLoaded?.window != nil || nav.sheetPresentationController == nil
      applyBar(nav, modalGroup.entries, s, layout: layout) {
        deferPendingModalBarHidden(self, group: modalGroup.group, hidden: $0)
      }
    }
    if let (nav, entry) = inspectorChrome(self) {
      refreshInspectorPaint(self, nav, entry)
      applyBar(nav, [entry], s)
    }
    scheduleModalBoundsSyncHook(self)
  }
  private func scrollEnd(_ reader: UIScrollView) -> CGFloat {
    reader.contentSize.height + reader.adjustedContentInset.bottom - reader.bounds.height
  }
  func applyBar(
    _ nav: UINavigationController, _ entries: [ExactSceneEntry], _ s: Snapshot,
    column: Bool = false, layout: Bool = true, deferHidden: (Bool) -> Bool = { _ in false }
  ) {
    // A pushed page can hide its bar without changing the result root's title style.
    let results = column ? searchDetailRoot(nav) : nil
    let hidden = hidesBar(
      nav,
      syncChromeBackBindings(for: entries)
        && !(results != nil && nav.topViewController === results))
    // Hide before clearing a large title so UIKit can expand it again on Back.
    let pending = deferHidden(hidden)
    if hidden && !pending { setBarHidden(nav, true) }
    nav.navigationBar.prefersLargeTitles =
      results != nil || entries.contains { chrome($0.node)?.title_mode == 1 }
      || (nav.navigationBar.prefersLargeTitles && arrangementOwnsBar(self, nav))
    let zeroIsView = column && allowZeroScrollSeed()
    for entry in entries {
      guard let c = controllers[entry.visit] else { continue }
      if column { worked("chrome", entry.node) }
      let r = projectChromeTitle(c, entry.node, in: s, on: nav.navigationBar)
      let scroll = (r?.scroll).flatMap { $0 != 0 || zeroIsView ? views[$0] as? UIScrollView : nil }
      let title = ChromeBarCache.attached(to: self)?.titles[ObjectIdentifier(c)]
      if arrangementOwnsBar(self, c) {
        title?.clearEdge(nil)
      } else {
        let reader =
          scroll ?? nativeRootScrollView(self, views[entry.node] ?? c.viewIfLoaded)
          ?? titleScroll(self, entry.node, c)
        // UIKit can pin a fitting page to the new end, then shift that
        // offset by the height released as the large title collapses.
        let top = reader.map { -$0.adjustedContentInset.top }
        let atTop = reader?.contentOffset.y == top
        let fitted = atTop && reader.map { scrollEnd($0) <= $0.contentOffset.y } == true
        let height = fitted ? nav.navigationBar.bounds.height : 0
        c.setContentScrollView(reader, for: .top)
        title?.clearEdge(reader)
        if atTop, let reader, !reader.isTracking, !reader.isDragging, !reader.isDecelerating {
          let adjusted = -reader.adjustedContentInset.top
          let collapse = fitted ? max(0, height - nav.navigationBar.bounds.height) : 0
          let pastEnd = fitted ? reader.contentOffset.y - scrollEnd(reader) : 0
          let pinned = fitted && (abs(pastEnd) <= 0.5 || abs(pastEnd - collapse) <= 0.5)
          if adjusted != top, reader.contentOffset.y == top || pinned {
            reader.contentOffset.y = adjusted
          }
        }
      }
      applyChromeBarItems(c, routeNode: entry.node, chrome: r, in: s)
      notifyNavigationObservers(c)
    }
    if pending { return }
    if !hidden { setBarHidden(nav, false) }
    if layout { nav.view.layoutIfNeeded() }
    if !hidden { restoreBarEdge(nav) }
  }
  func applyNavigationChrome(
    changed: Bool, coverage: Set<UInt32>, itemRoutes: Set<UInt32> = [], gates: Set<UInt32> = [],
    nodesRemoved: Bool = false, touched: Set<UInt32> = [], ancestors: Set<UInt32> = []
  ) {
    guard let s = snapshot else { return }
    // Reused buttons keep their identity. Refresh their faces before projecting the route.
    if !touched.isEmpty || !ancestors.isEmpty {
      #if BUTTON
        for (id, item) in projectedBarItems where touched.contains(id) {
          (item as? ProjectedBarButton)?.applyFace(id, in: s, host: self)
        }
      #endif
      for (id, item) in projectedBarItems where ancestors.contains(id) && item.image != nil {
        guard let child = s.firstChild(id, only: true), touched.contains(child)
        else { continue }
        let symbol = decodeChromeItemSpec(chromeSideText(.chromeitem, id)).1
        if !symbol.isEmpty { item.image = barImage(symbol, id, s) }
      }
      refreshChromeBadges(self, touched, ancestors)
      if !changed { refreshWordmarks(self, ancestors, itemRoutes) }
    }
    if !changed, !gates.isEmpty || !touched.isEmpty,
      let back = ChromeBarCache.attached(to: self)?.backByNode, !back.isEmpty
    {
      for node in gates.union(touched) {
        guard let binding = back[node], !itemRoutes.contains(binding.routeNode) else { continue }
        refreshBarItems(binding.controller, binding.routeNode, s)
      }
    }
    if changed {
      ChromeBarCache.attached(to: self)?.titles.values.forEach { $0.projected = false }
      for (outlet, group) in entryGroups() {
        for (col, colGroup) in Dictionary(grouping: group, by: \.column) {
          guard let nav = (col == 0 ? navigation[outlet] : splitColumnNav(outlet, col)) else {
            continue
          }
          applyBar(nav, colGroup, s, column: true) {
            deferPendingNavigationBarHidden(self, outlet: outlet, column: col, hidden: $0)
          }
        }
      }
      applyModalChrome()
    } else if !itemRoutes.isEmpty {
      func refreshItems(_ group: [ExactSceneEntry]) {
        for entry in group where itemRoutes.contains(entry.node) {
          refreshBarItems(controllers[entry.visit], entry.node, s)
        }
      }
      for group in entryGroups().values { refreshItems(group) }
      if let (nav, entry) = inspectorChrome(self), itemRoutes.contains(entry.node) {
        refreshBarItems(nav.topViewController, entry.node, s)
      }
      for group in modalEntryGroups() { refreshItems(group.entries) }
    }
    for id in coverage {
      guard let view = views[id] else { continue }
      worked("visibility", id)
      let hidden = isCovered(self, id) || lacksBox(view, s.node(id))
      if view.isHidden != hidden { view.isHidden = hidden }
    }
    if !coverage.isEmpty { nativeViewsShown(self) }
    if changed || nodesRemoved || !itemRoutes.isEmpty {
      ChromeBarCache.attached(to: self)?.prune(liveControllers: controllers, in: s, on: self)
    }
    refreshBarSelects(self, s, touched, ancestors, gates)
    if !changed && !touched.isEmpty { refreshChromeTitles(touched) }
    remountReleasedReadoutsHook(self, s)
  }
}
@MainActor func isCovered(_ host: SessionView, _ id: UInt32) -> Bool {
  (host.snapshot?.row(id, .covered) as ExactSceneCovered?)?.whole == 1
}
private func lacksBox(_: some UIView, _: ExactSceneNode?) -> Bool { false }
private func projectNativeViewItems(_: some UIView, _: UIViewController, preparing: UInt32?) {}
private func projectNativeNavigationItem<T: UIView>(_: T, _: UIViewController) {}
private func restoreBarEdge(_: some UIViewController) {}
private func dimTop<T: UIView>(_: T?, _: Bool) {}
private func barGround(
  _: some UIView, _: UIViewController, _: UInt32, _: UINavigationBar, opaque: Bool
) -> BarGround? { nil }
private func refreshPopGuard(_: some UIViewController) {}
private func tabBarContentRectHook(_: some UIView) -> CGRect? { nil }
private func scheduleModalBoundsSyncHook(_: some UIView) {}
private func inspectorChrome(_: some UIView) -> (UINavigationController, ExactSceneEntry)? { nil }
private func deferPendingNavigationBarHidden(
  _: some UIView, outlet: UInt32, column: UInt32, hidden: Bool
) -> Bool { false }
private func deferPendingModalBarHidden(_: some UIView, group: UInt32, hidden: Bool) -> Bool {
  false
}
private func refreshInspectorPaint(_: some UIView, _: UINavigationController, _: ExactSceneEntry?) {
}
private func hidesBar(_: some UINavigationController, _ hidden: Bool) -> Bool { hidden }
private func searchDetailRoot(_: some UINavigationController) -> UIViewController? { nil }

@MainActor
func syncBlankLargeTitle(_ host: SessionView, _ c: UIViewController, _ node: UInt32) {
  setPageTitle(host, c, node)
  projectWordmark(host, c, host.chrome(node))
  syncTitleGroup(host, c, node)
}

@MainActor private func updateTitleGroupStyle(_: some UINavigationItem) {}
@MainActor private func updateTitleButtonIdentifier(_: some UIView, _: UInt32, _: String?) {}
@MainActor private func syncTitleGroup(_: some UIView, _: UIViewController, _: UInt32) {}
@MainActor private func projectTitleGroup(
  _: some UIView, _: UIViewController, _: UInt32?, _: Snapshot
) {}
@MainActor private func refreshWordmarks(_: some UIView, _: Set<UInt32>, _: Set<UInt32>) {}

@MainActor private func projectWordmark(_: some UIView, _: UIViewController, _: ExactSceneChrome?) {
}

@MainActor private func setPageTitle(_ host: SessionView, _ c: UIViewController, _ node: UInt32) {
  let raw = host.chromeTitle(node)
  let blank = raw.unicodeScalars.allSatisfy {
    $0.properties.isWhitespace || $0.properties.isDefaultIgnorableCodePoint
  }
  // UIKit quotes invisible titles; reserve a large title line separately on iOS 26+.
  c.title = blank ? "" : raw
  if #available(iOS 26.0, *) {
    let large =
      blank && !raw.isEmpty && c.navigationItem.largeTitleDisplayMode == .always ? raw : nil
    if c.navigationItem.largeTitle != large { c.navigationItem.largeTitle = large }
  }
}
@MainActor @inline(__always) private func chromeReadoutRoute<T>(_: T, _: UInt32, _: Snapshot)
  -> UInt32?
{ nil }
@MainActor private func prepareLeadingTitle(_: some UIViewController, _: ExactSceneChrome?) {}
@MainActor private func updateLeadingTitleStyle(_: some UINavigationItem) {}
@MainActor private func projectTitleSegments(
  _: some UIView, _: UIViewController, _: [UInt32], in _: Snapshot
) {}
@MainActor private func leadingTitleItem(_: some UINavigationItem)
  -> (button: UIBarButtonItem?, changed: Bool)
{ (nil, false) }
@MainActor private func leadingSubtitle(_: some UINavigationItem, _: String?) -> Bool { false }
func arrangementOwnsBar(_: some UIView, _: UIViewController) -> Bool { false }
@MainActor private func chromeReadoutCacheEnabled(_: some AnyObject) -> Bool { false }
@MainActor private func remountReleasedReadoutsHook(_: some UIView, _: Snapshot) {}
@inline(__always) private func nativeViewsShown(_: some UIView) {}
@MainActor private func nativeRootScrollView(_: some UIView, _: UIView?) -> UIScrollView? { nil }
private func titleScroll(_: some UIView, _: UInt32, _: UIViewController) -> UIScrollView? { nil }

@MainActor @inline(__always) func refreshBottomAction<T: UIBarButtonItem>(
  _: T, _: UIBarButtonItem.Style
) {}
@MainActor @inline(__always) func isBottomAction<T: UIBarButtonItem>(_: T) -> Bool { false }
@MainActor @inline(__always) private func showBottomAction<T: UIBarButtonItem>(_: T, title: String)
{}

/// An app whose buttons can show a spinner links the concrete overloads.
@MainActor @inline(__always) private func barSpinner<T>(_: T) -> UIButton? { nil }
@MainActor @inline(__always) private func isBarSpinner<T: UIBarButtonItem>(_: T) -> Bool { false }
@MainActor @inline(__always) private func showBarSpinner<T: UIView>(
  _: T, in _: UIBarButtonItem
) {}
@MainActor private func projectTitleEditor(
  _: some UIView, _: UIViewController, _: UInt32, _: UInt32?, in _: Snapshot
) {}
