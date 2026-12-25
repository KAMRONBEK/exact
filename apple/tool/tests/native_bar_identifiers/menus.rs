//! Pull-down and link menus over a stand-in scene, and page menus in a release app.

use super::*;

#[test]
#[ignore = "runs live submenu changes on a reserved iOS simulator"]
fn link_menu_tracks_the_opening_and_live_submenu() {
    exercise(link_menu());
}

pub(super) fn link_menu() -> Probe {
    let dir = tempfile::tempdir().unwrap();
    let fixture = dir.path().join("LinkFixture.swift");
    fs::write(
        &fixture,
        r#"
import UIKit

@MainActor
func linkLiftParameters(_ scene: Snapshot, _ id: UInt32, _ view: UIView) -> UIDragPreviewParameters? {
  guard scene.hasOffer && id == 8 else { return nil }
  let parameters = UIDragPreviewParameters()
  parameters.backgroundColor = .secondarySystemGroupedBackground
  parameters.visiblePath = UIBezierPath(roundedRect: view.bounds.insetBy(dx: -4, dy: -4), cornerRadius: 16)
  return parameters
}

enum SceneTable { case invocation, authored, dialogpart, contextmenu, label }
enum SceneRole { case menu, separator, group, none }
final class SceneButton: UIButton {
  weak var host: SessionView?
  convenience init(_ host: SessionView) {
    self.init()
    self.host = host
  }
}
enum SceneFlag { static let disabled: UInt32 = 1, authoredInert: UInt32 = 2 }
enum SceneState { static let displayNone: UInt32 = 1, checked: UInt32 = 2 }
enum Event { case activate, contextmenu }
struct ExactSceneLabel {}
struct ExactSceneImageStyle { var tint: UInt32 }
struct ExactSceneAuthored { var state: UInt32 }
struct ExactSceneInvocation {
  let target: UInt32
  let command: UInt32 = 6
  var menu_order: UInt32 = 0
}
struct ExactSceneContextMenu { var target: UInt32, menu_order: UInt32 = 0 }
struct ExactSceneDialogPart { var owner: UInt32, part: UInt32 = 4, style: UInt32 = 0 }
enum SceneKind: UInt32 { case button, text, image }
struct ExactSceneNode { var node: UInt32, generation: UInt32 = 1, flags: UInt32 = 0, kind: UInt32 = 0 }
struct ExactSceneEntry { var visit: UInt64 }

final class Snapshot {
  var header = (session: 1, generation: 1, revision: 1)
  var hasOffer = false
  var submenu: UInt32? = 4
  var binding: UInt32 = 2
  var covered = false
  var menuInert = false
  var generation: UInt32 = 1
  var menuParent: Int64 = 1
  var groupParent: Int64 = 2
  var destination = "/lake"
  var enabled = true
  var checked = false
  func hrefValue(_ id: UInt32) -> String { destination }
  var label = "Lake"
  var authored: String? = "Trip"
  var hidden: Set<UInt32> = []
  var tint: UInt32 = 0
  var detail: String?
  var symbol = "star"
  var title: String?
  var order: UInt32 = 0
  var grouped = false
  var sectionInert = false
  var heading: String?
  func role(_ id: UInt32) -> SceneRole {
    if id == 11 { return .separator }
    if id == 20 { return .group }
    return id == 2 || id == 4 ? .menu : .none
  }
  func node(_ id: UInt32) -> ExactSceneNode? {
    let inert = id == 2 && menuInert || id == 20 && sectionInert
    let flags: UInt32 = inert ? SceneFlag.authoredInert : 0
    return ExactSceneNode(node: id, generation: id == 3 ? generation : 1,
      flags: id == 3 && !enabled ? SceneFlag.disabled : flags, kind: id == 14 ? 2 : id >= 12 ? 1 : 0)
  }
  func children(_ id: UInt32) -> [UInt32] {
    if id == 2 { return [3, 4] }
    if id == 3 { return [12] }
    if grouped && id == 4 { return [6, 20, 6] }
    if id == 20 { return heading == nil ? [5] : [15, 5] }
    if id == 4 { return detail == nil ? [5] : [11, 5, 11, 11, 6, 11] }
    return id == 5 && detail != nil ? [14, 12, 13] : []
  }
  func text(_ id: UInt32) -> String {
    id == 12 ? label : id == 13 ? detail ?? "" : id == 15 ? heading ?? "" : ""
  }
  func parent(_ id: UInt32) -> Int64 {
    if id == 2 { return menuParent }
    if id == 4 { return groupParent }
    return id == 5 ? (grouped ? 20 : 4) : id == 20 ? 4 : 2
  }
  func explicitLabel(_ id: UInt32) -> String? {
    switch id {
    case 2, 4: return title
    case 3: return "Collections"
    case 20: return "Library"
    default: return authored
    }
  }
  func name(_ id: UInt32) -> String {
    explicitLabel(id) ?? children(id).map(text).filter { !$0.isEmpty }.joined(separator: " ")
  }
  func inert(_ id: UInt32) -> Bool { covered || grouped && id == 5 && sectionInert }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    !inert(id) && node(id)?.generation == generation
  }
  func nativeTarget(_ id: UInt32) -> UInt32? { id }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .invocation:
      if id == 7 || id == 10 { return ExactSceneInvocation(target: binding, menu_order: order) as? T }
      if id == 3, let submenu { return ExactSceneInvocation(target: submenu) as? T }
      return nil
    case .contextmenu: return ExactSceneContextMenu(target: 2, menu_order: order) as? T
    case .dialogpart: return id == 4 ? nil : ExactSceneDialogPart(owner: id == 3 ? 2 : 4) as? T
    case .label: return explicitLabel(id) == nil ? nil : ExactSceneLabel() as? T
    case .authored:
      let state = hidden.contains(id) ? SceneState.displayNone : id == 5 && checked ? SceneState.checked : 0
      return ExactSceneAuthored(state: state) as? T
    }
  }
}
@MainActor
final class SessionView: UIView {
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var acknowledgement: Int?
  var presses: [UInt32] = []
  func nativeInput(_ id: UInt32, _ event: Event) { presses.append(id) }
  var aims: [UInt32] = []
  var glass: UIView?
  func postNativeInput(_ id: UInt32, _ event: Event, value: String = "") -> Bool {
    aims.append(id)
    return true
  }
  var posted: [(Bool) -> Void] = []
  var postedRuns = 1
  func runPosted(shown: Bool, immediately: Bool = false, completion: @escaping (Bool) -> Void) {
    if immediately { completion(true) } else { posted.append(completion) }
  }
  let item = UIBarButtonItem()
  var projectedBarItems: [UInt32: UIBarButtonItem] { [7: item] }
  let nav = UINavigationController()
  let controllers: [UInt64: UIViewController] = [10: UIViewController(), 20: UIViewController()]
  var entries: [ExactSceneEntry] = []
  func popStack(_ nav: UINavigationController) -> (UInt32, [ExactSceneEntry])? {
    nav === self.nav ? (1, entries) : nil
  }
  func sharingBarItem(_ id: UInt32, in window: UIWindow) -> (UIViewController, UIBarButtonItem)? {
    guard let home = controllers[10], nav.topViewController === home else { return nil }
    return (home, item)
  }
}

@MainActor func materialMountTargetHook(_ host: SessionView, _ view: UIView) -> UIView { host.glass ?? view }

extension SessionView {
  func buttonSymbolEntry(_ scene: Snapshot, _ ids: inout [UInt32]) -> (UInt32, String, ExactSceneImageStyle?)? {
    guard ids.contains(14) else { return nil }
    return (14, scene.symbol, ExactSceneImageStyle(tint: scene.tint))
  }
  func styledButtonSymbol(_ source: String, _ style: ExactSceneImageStyle?) -> UIImage? {
    UIImage(systemName: source)
  }
}

@main enum Test {
  @MainActor static func checkBarReturn(_ host: SessionView, _ scene: Snapshot) {
    host.nav.setViewControllers([host.controllers[10]!, host.controllers[20]!], animated: false)
    host.nav.popViewController(animated: false)
    let home = ExactSceneEntry(visit: 10)
    let detail = ExactSceneEntry(visit: 20)
    func barChoice() -> UIAction {
      let first = barMenuElements(host, 7, host.item).first!
      return ((first as? UIMenu)?.children.first ?? first) as! UIAction
    }
    func choose(_ action: UIAction) {
      UIButton(primaryAction: action).sendActions(for: .primaryActionTriggered)
    }
    func returningChoice() -> UIAction {
      host.entries = [home, detail]
      scene.covered = true
      let action = barChoice()
      precondition(!action.attributes.contains(.disabled), "first opening captured the departing page")
      return action
    }
    func finishPop() {
      host.entries = [home]
      scene.covered = false
      BarPop.settle(host, true)
    }
    scene.submenu = nil
    scene.covered = true
    host.entries = [home, detail, ExactSceneEntry(visit: 30)]
    let history = barChoice()
    precondition(!history.attributes.contains(.disabled), "history lost the returning visit")
    choose(history)
    precondition(host.presses.isEmpty, "history pressed through the cover")
    finishPop()
    precondition(host.presses == [3], "history lost the deferred selection")
    host.presses = []
    scene.covered = true
    host.entries = [home, detail]
    scene.enabled = false
    precondition(barChoice().attributes.contains(.disabled), "explicitly disabled choice")
    scene.enabled = true
    scene.menuInert = true
    precondition(barChoice().attributes.contains(.disabled), "authored inert menu")
    scene.menuInert = false
    choose(returningChoice())
    BarPop.settle(host, true)
    precondition(host.presses.isEmpty, "pressed through the cover")
    finishPop()
    BarPop.settle(host, true)
    precondition(host.presses == [3], "expected one activation on return")
    host.presses = []
    let late = returningChoice()
    finishPop()
    choose(late)
    precondition(host.presses == [3], "the first menu should stay usable after Back")
    host.presses = []
    let duringApply = returningChoice()
    host.entries = [home]
    scene.covered = false
    host.acknowledgement = 1
    choose(duringApply)
    precondition(host.presses.isEmpty, "delivered before acknowledgement")
    host.acknowledgement = nil
    BarPop.settle(host, true)
    precondition(host.presses == [3])
    host.presses = []
    func rejected(_ change: () -> Void) {
      choose(returningChoice())
      change()
      finishPop()
      precondition(host.presses.isEmpty, "stale or refused pop delivered a selection")
    }
    rejected { scene.enabled = false }
    scene.enabled = true
    rejected { scene.generation += 1 }
    rejected { scene.binding = 8 }
    scene.binding = 2
    rejected { scene.header.generation += 1 }
    rejected { host.item.isEnabled = false }
    host.item.isEnabled = true
    rejected { BarPop.settle(host, false) }
    rejected {
      host.entries = [home, ExactSceneEntry(visit: 30)]
      BarPop.settle(host, true)
    }
    scene.submenu = 4
    scene.groupParent = 1
    choose(returningChoice())
    finishPop()
    precondition(host.presses == [5], "the submenu lost its early selection")
    host.presses = []
  }

  @MainActor static func check(_ condition: Bool, _ reason: String) {
    if !condition {
      fputs("FAIL: \(reason)\n", stderr)
      exit(2)
    }
  }

  /// A button with its own face is a plain control. The pull-down needs a UIButton.
  @MainActor static func checkBareButton(_ host: SessionView, _ scene: Snapshot) {
    final class Bare: UIControl {
      override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        bounds.insetBy(dx: -8, dy: -8).contains(point)
      }
    }
    let bare = Bare(frame: CGRect(x: 0, y: 0, width: 80, height: 40))
    bare.tag = 10
    host.views[10] = bare
    host.addSubview(bare)
    func covers(_ view: UIView) -> [ControlMenuButton] { view.subviews.compactMap { $0 as? ControlMenuButton } }
    bindButtonMenu(host, bare, scene.node(10))
    bindButtonMenu(host, bare, scene.node(10))
    check(covers(bare).count == 1 && covers(bare)[0].showsMenuAsPrimaryAction && covers(bare)[0].frame == bare.bounds,
          "a bare button has no pull-down over its whole area")
    let cover = covers(bare)[0]
    check(!cover.isAccessibilityElement, "a bare button is read twice")
    bare.isEnabled = false
    bindButtonMenu(host, bare, scene.node(10))
    bare.isEnabled = true
    check(cover.isEnabled, "a button lost its menu while it was disabled")
    let icon = UIImageView(frame: bare.bounds)
    bare.addSubview(icon)
    check(menuHit(bare, icon) === cover && menuHit(bare, bare) === cover, "a touch on an icon missed the pull-down")
    check(menuHit(bare, nil) == nil && menuHit(host, icon) === icon, "a pull-down took a touch outside its button")
    check(cover.point(inside: CGPoint(x: -4, y: 20), with: nil) && !cover.point(inside: CGPoint(x: -9, y: 20), with: nil),
          "the pull-down has another touch area than its button")
    var pressed = false
    bare.addAction(UIAction { _ in pressed = true }, for: .touchDown)
    bare.addAction(UIAction { _ in pressed = false }, for: .touchCancel)
    cover.sendActions(for: .touchDown)
    check(pressed, "a bare button does not show its press")
    cover.sendActions(for: .touchCancel)
    check(!pressed, "a bare button stays pressed")
    let glass = UIView(frame: bare.bounds)
    bare.addSubview(glass)
    host.glass = glass
    bindButtonMenu(host, bare, scene.node(10))
    check(covers(bare).isEmpty && covers(glass).first === cover, "the pull-down did not move into the glass")
    check(buttonMenuElements(host, bare).count == 1, "a bare button lost its choices")
    bindButtonMenu(host, bare, nil)
    check(covers(glass).isEmpty && menuHit(bare, bare) === bare, "a reused bare button kept its pull-down")
    host.glass = nil
    bare.removeFromSuperview()
  }

  /// A bar item's menu before any later revision, and after the item stops naming one.
  @MainActor static func checkNewBarMenu(_ host: SessionView, _ scene: Snapshot) {
    (scene.order, scene.title) = (1, "Sorting")
    host.item.menu = barMenu(host, 7, host.item)
    check(host.item.preferredMenuElementOrder == .fixed, "a new bar item has the wrong menu order")
    check(host.item.menu?.title == "Sorting", "a new bar item has no menu title")
    scene.binding = 6
    refreshBarMenus(host)
    check(host.item.preferredMenuElementOrder == .automatic, "a bar item kept the order of a menu it lost")
    (scene.binding, scene.order, scene.title) = (4, 0, nil)
  }

  /// The title and order that UIKit reads from the controls when a menu opens.
  @MainActor static func checkMenuFace(_ host: SessionView, _ scene: Snapshot, _ button: SceneButton) {
    let bare = UIControl(frame: CGRect(x: 0, y: 0, width: 80, height: 40))
    bare.tag = 10
    host.addSubview(bare)
    scene.title = "Sorting"
    host.views[10] = bare
    bindButtonMenu(host, bare, scene.node(10))
    check(ControlMenuButton.of(bare)?.menu?.title == "Sorting", "a new button has no menu title")
    host.item.menu = barMenu(host, 7, host.item)
    button.setTitle("Sort", for: .normal)
    let orders: [(UInt32, UIContextMenuConfiguration.ElementOrder)] = [(1, .fixed), (2, .priority), (0, .automatic)]
    for (order, native) in orders {
      (scene.order, scene.title) = (order, "Sorting \(order)")
      refreshBarMenus(host)
      check(host.item.preferredMenuElementOrder == native, "a bar item kept its old menu order")
      check(host.item.menu?.title == scene.title, "a bar item kept its old menu title")
      for control in [button, bare] {
        host.views[10] = control
        bindButtonMenu(host, control, scene.node(10))
        let opener = control as? UIButton ?? ControlMenuButton.of(control)!
        check(opener.preferredMenuElementOrder == native, "a button kept its old menu order")
        scene.title = "Reopened \(order)"
        _ = opener.contextMenuInteraction(opener.contextMenuInteraction!, configurationForMenuAtLocation: .zero)
        check(opener.menu?.title == scene.title, "a button opened a menu with its old title")
        scene.title = "Sorting \(order)"
      }
    }
    check(button.title(for: .normal) == "Sort", "the menu title replaced the button's own")
    scene.order = 1
    host.views[10] = button
    bindButtonMenu(host, button, scene.node(10))
    bindButtonMenu(host, button, nil)
    check(button.preferredMenuElementOrder == .automatic, "a reused button kept its menu order")
    (scene.order, scene.title) = (0, nil)
    bindButtonMenu(host, button, scene.node(10))
    bindButtonMenu(host, bare, nil)
    bare.removeFromSuperview()

    scene.grouped = true
    let sections = buttonMenuElements(host, button).compactMap { $0 as? UIMenu }
    check(sections.map(\.title) == ["", "Library", ""]
          && sections.allSatisfy { $0.options.contains(.displayInline) && $0.children.count == 1 },
          "a section lost its title or its place")
    let choice = UIButton(primaryAction: sections[1].children.first as? UIAction)
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "a choice in a section did nothing")
    host.presses = []
    scene.sectionInert = true
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a choice in an inert section did something")
    scene.sectionInert = false
    scene.heading = "Presets"
    @MainActor func sectionTitle() -> String? {
      buttonMenuElements(host, button).compactMap { $0 as? UIMenu }.first { !$0.title.isEmpty }?.title
    }
    check(sectionTitle() == "Presets", "a section's label won over the text that names it")
    scene.hidden = [15]
    check(sectionTitle() == "Presets", "a section lost the hidden text that names it")
    scene.heading = " "
    check(sectionTitle() == "Library", "a blank text hid a section's label")
    scene.heading = nil
    scene.hidden = [20]
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a choice in a hidden section did something")
    check(buttonMenuElements(host, button).count == 2, "a hidden section reached the menu")
    (scene.hidden, scene.grouped) = ([], false)
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a choice outlived its section")
  }

  /// Follows one open menu through the revisions behind it.
  @MainActor static func checkOpenMenu(_ host: SessionView, _ scene: Snapshot, _ button: SceneButton) {
    host.views[10] = button
    scene.detail = "Day trip"
    var shown = UIMenu(children: OpenMenu(host, button, button).items)
    func refresh(_ change: () -> Void) -> Bool {
      change()
      let next = OpenMenu.of(host)!.refresh(host, shown)
      defer { shown = next }
      return next !== shown
    }
    check(!refresh { scene.header.revision += 1 }, "an unchanged menu was replaced")
    check(refresh { scene.checked = true }, "an open menu kept its old check mark")
    check(refresh { scene.symbol = "exact.missing.one" }, "an open menu kept its old symbol")
    check(refresh { scene.symbol = "exact.missing.two" }, "an open menu kept a choice that no longer works")
    check(refresh { scene.label = "River" }, "an open menu kept its old title")
    let choice = (shown.children.first as! UIMenu).children.first as! UIAction
    UIButton(primaryAction: choice).sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "an updated choice did nothing")
    host.presses = []
    check(refresh { scene.title = "Rivers" } && shown.title == "Rivers", "an open menu kept its old name")
    check(refresh { button.isEnabled = false }, "an open menu kept the choices of a disabled button")
    check(refresh { button.isEnabled = true }, "an open menu lost its choices")
    check(refresh { scene.hidden = [5] }, "an open menu kept a hidden choice")
    (scene.hidden, scene.checked, scene.detail, scene.label, scene.symbol, scene.title) = ([], false, nil, "Lake", "star", nil)
  }

  /// The input ahead of a waiting link menu can change its title. No menu is on screen here, so
  /// a stand-in for `updateVisibleMenu` holds the one that is open.
  @MainActor static func checkLateTitle(_ host: SessionView, _ scene: Snapshot, _ open: () -> UIMenu) {
    let update = class_getInstanceMethod(
      UIContextMenuInteraction.self, #selector(UIContextMenuInteraction.updateVisibleMenu(_:)))!
    var visible = UIMenu()
    let stand: @convention(block) (AnyObject, (UIMenu) -> UIMenu) -> Void = { visible = $1(visible) }
    let original = method_setImplementation(update, imp_implementationWithBlock(stand))
    typealias Rows = @convention(block) (@escaping @convention(block) ([UIMenuElement]) -> Void) -> Void
    for title in ["Lake", "River"] {
      scene.title = "Lake"
      visible = open()
      let opened = visible
      // UIKit runs this provider when the menu is on screen, and has no public way to read it.
      let provider = visible.children[0].value(forKeyPath: "elementProvider.providerBlock")
      var delivered: [UIMenuElement] = []
      unsafeBitCast(provider as AnyObject, to: Rows.self)({ delivered = $0 })
      scene.title = title
      host.posted.removeFirst()(true)
      var settled = false
      DispatchQueue.main.async { settled = true }
      while !settled { RunLoop.main.run(mode: .default, before: .distantFuture) }
      check(!delivered.isEmpty && delivered.allSatisfy { $0.title != title },
            "a waiting link menu lost its rows or repeated its title")
      check(visible.title == title, "a link menu kept the title of its earlier input")
      check(title != "Lake" || visible === opened, "a link menu was replaced under the same title")
    }
    method_setImplementation(update, original)
    host.aims = []
  }

  @MainActor static func main() {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let host = SessionView(frame: window.bounds)
    let scene = Snapshot()
    host.snapshot = scene
    let root = UIViewController()
    root.view = host
    window.addSubview(host)
    checkBarReturn(host, scene)
    let button = SceneButton(host)
    button.tag = 10
    host.views[10] = button
    host.addSubview(button)
    scene.binding = 4
    bindButtonMenu(host, button, scene.node(10))
    check(button.showsMenuAsPrimaryAction && button.menu?.children.first is UIDeferredMenuElement,
          "the page button has no deferred pull-down")
    checkBareButton(host, scene)
    checkNewBarMenu(host, scene)
    checkMenuFace(host, scene, button)
    checkOpenMenu(host, scene, button)
    host.views[10] = button
    func pageChoice() -> UIAction { buttonMenuElements(host, button).first as! UIAction }
    scene.detail = "Day trip"
    scene.label = "   "
    scene.authored = ""
    func firstAction() -> UIAction {
      (buttonMenuElements(host, button).first as! UIMenu).children.first as! UIAction
    }
    let plain = firstAction()
    check(plain.title == "Day trip" && plain.subtitle == nil, "blank text hid the menu title")
    check(plain.accessibilityLabel == nil, "an empty label suppressed the accessible title")
    scene.label = "Lake"
    scene.authored = nil
    let unlabeled = firstAction()
    check(unlabeled.title == "Lake" && unlabeled.subtitle == "Day trip" && unlabeled.accessibilityLabel == nil,
          "a derived name masked the title and subtitle")
    scene.hidden = [12]
    let single = firstAction()
    check(single.title == "Day trip" && single.subtitle == nil && single.accessibilityLabel == nil,
          "a hidden title reached the menu")
    scene.hidden = [12, 13]
    check(firstAction().title.isEmpty, "hidden text supplied the fallback title")
    scene.hidden = []
    scene.authored = "Trip"
    let sections = buttonMenuElements(host, button).compactMap { $0 as? UIMenu }
    check(sections.count == 2 && sections.allSatisfy {
      $0.options.contains(.displayInline) && $0.children.count == 1
    }, "menu lost a section or kept an empty one")
    let rich = sections[0].children[0] as! UIAction
    check(rich.title == "Lake" && rich.subtitle == "Day trip" && rich.accessibilityLabel == "Trip",
          "rich choice lost its text or accessible name")
    check(rich.image != nil, "the page menu lost its symbol")
    let bar = barMenuElements(host, 7, host.item).first as! UIMenu
    check((bar.children.first as? UIAction)?.image != nil, "the bar menu lost its symbol")
    scene.symbol = "heart"
    UIButton(primaryAction: rich).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a changed symbol dispatched its old choice")
    scene.symbol = "star"
    scene.hidden = [14]
    check(firstAction().image == nil, "a hidden symbol reached the menu")
    UIButton(primaryAction: rich).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a hidden symbol dispatched its old choice")
    scene.hidden = []
    scene.tint = 1
    UIButton(primaryAction: rich).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a restyled symbol dispatched its old choice")
    scene.tint = 0
    scene.detail = "Overnight"
    UIButton(primaryAction: rich).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a changed subtitle dispatched its old choice")
    scene.detail = "Day trip"
    scene.authored = nil
    UIButton(primaryAction: rich).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a removed label dispatched its old choice")
    scene.authored = "Trip"
    scene.detail = nil
    let original = pageChoice()
    let choiceButton = UIButton(primaryAction: original)
    scene.checked = true
    check(original.state == .off && pageChoice().state == .on, "the reopened menu lost its checkmark")
    choiceButton.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "the page button delivered an outdated checkmark")
    scene.checked = false
    scene.header.revision += 1
    choiceButton.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "the page button lost its live choice")
    host.presses = []
    scene.header.generation += 1
    choiceButton.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a page choice crossed a session generation")
    let stale = UIButton(primaryAction: pageChoice())
    scene.binding = 6
    bindButtonMenu(host, button, scene.node(10))
    check(!button.showsMenuAsPrimaryAction && button.menu == nil,
          "a panel inherited a page menu")
    stale.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a retargeted page button sent its old choice")
    let other = UIButton()
    other.menu = UIMenu(children: [original])
    other.showsMenuAsPrimaryAction = true
    bindButtonMenu(host, other, scene.node(11))
    check(other.menu != nil && other.showsMenuAsPrimaryAction, "a select lost its own menu")
    scene.binding = 4
    bindButtonMenu(host, button, scene.node(10))
    bindButtonMenu(host, button, nil)
    check(button.menu == nil && !button.showsMenuAsPrimaryAction, "a retired button kept its menu")
    button.removeFromSuperview()
    host.views[10] = nil
    scene.binding = 2
    // Bar groups are sibling popovers. A stale selection must not cross visits.
    let groups = menuElements(host, scene, scene.node(2)!) { _ in true }
    check(groups.first is UIMenu, "a sibling popover must open a submenu")
    let group = groups.first as! UIMenu
    check(group.title == "Collections", "the submenu lost its authored name")
    let choice = UIButton(primaryAction: group.children.first as! UIAction)
    scene.groupParent = 9
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a moved submenu dispatched its old choice")
    scene.groupParent = 1
    scene.menuParent = 9
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a moved menu dispatched its old choice")
    scene.menuParent = 1
    choice.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "the live choice must dispatch once")
    host.presses = []
    scene.groupParent = 2
    func prepare(_ id: UInt32, in parent: UIView? = nil) -> LinkMenu.Provider {
      let control = host.views[id] as? UIButton ?? UIButton(frame: host.bounds)
      host.views[id] = control
      (parent ?? host).addSubview(control)
      bindLinkMenu(host, control, scene.node(id))
      let link = control.interactions.compactMap { $0 as? LinkMenu }.first!
      return link.opening(host)!.provider
    }
    func open(_ id: UInt32) -> UIButton {
      var result: [UIMenuElement]?
      let prior = host.aims
      let provider = prepare(id, in: host.nav.topViewController!.view)
      provider { result = $0 }
      check(host.aims == prior + [id] && host.posted.count == 1 && result == nil,
            "a live opening must post once and wait for delivery")
      host.posted.removeFirst()(true)
      let menu = result!.first as! UIMenu
      return UIButton(primaryAction: (menu.children.first as! UIAction))
    }
    func refused(_ provider: LinkMenu.Provider, _ reason: String) {
      var result: [UIMenuElement]?
      provider { result = $0 }
      check(result?.isEmpty == true && host.aims.isEmpty, reason)
    }
    host.postedRuns = 0
    func provided(_ id: UInt32) -> UIMenu? {
      _ = prepare(id)
      let link = host.views[id]!.interactions.compactMap { $0 as? LinkMenu }.first!
      let configuration = host.contextMenuInteraction(link, configurationForMenuAtLocation: .zero)!
      // UIKit runs this provider when it opens the menu, and has no public way to read it.
      let provider = configuration.value(forKey: "actionProvider") as AnyObject
      typealias Provider = @convention(block) ([UIMenuElement]) -> UIMenu?
      return unsafeBitCast(provider, to: Provider.self)([])
    }
    scene.title = "Lake"
    let immediate = provided(8)
    check(immediate?.children.first is UIMenu && host.posted.isEmpty && host.aims == [8],
          "a ready menu waited for another turn")
    check(immediate?.title == "Lake", "a link menu lost its title")
    host.aims = []
    host.postedRuns = 1
    let busy = provided(8)
    check(busy?.children.first is UIDeferredMenuElement && host.aims.isEmpty && host.posted.isEmpty,
          "a menu overtook pending input")
    check(busy?.title == "Lake", "a waiting link menu has no title")
    checkLateTitle(host, scene) { provided(8)! }
    scene.title = nil
    let replaced = prepare(8)
    scene.destination = "/city"
    refused(replaced, "a replaced destination posted context input")
    scene.destination = "/lake"
    let old = prepare(8)
    let fresh = prepare(9)
    refused(old, "an earlier opening posted context input")
    scene.header.session += 1
    refused(fresh, "a previous session posted context input")
    let strip = UIScrollView(frame: CGRect(x: 8, y: 50, width: 280, height: 140))
    strip.contentSize = CGSize(width: 600, height: 140)
    host.addSubview(strip)
    let card = UIButton(frame: CGRect(x: 120, y: 0, width: 196, height: 140))
    strip.addSubview(card)
    host.views[8] = card
    bindLinkMenu(host, card, scene.node(8))
    let link = card.interactions.compactMap { $0 as? LinkMenu }.first!
    scene.order = 1
    let configuration = host.contextMenuInteraction(link, configurationForMenuAtLocation: .zero)!
    check(configuration.preferredMenuElementOrder == .fixed, "a link menu lost its order")
    scene.order = 0
    let delegate: UIContextMenuInteractionDelegate = host
    func highlight() -> UITargetedPreview? {
      delegate.contextMenuInteraction?(link, configuration: configuration,
        highlightPreviewForItemWithIdentifier: configuration.identifier)
    }
    strip.contentOffset.x = 100
    strip.transform = CGAffineTransform(scaleX: 0.75, y: 0.75)
    let lift = highlight()
    check(lift?.view === card && lift?.target.container === host,
          "the menu lift was clipped to the scrolling row")
    check(lift?.target.center == strip.convert(card.center, to: host)
          && lift?.target.transform == strip.transform, "the menu lift lost the live card position")
    check(lift?.parameters.backgroundColor == .clear && card.superview === strip && strip.clipsToBounds,
          "the menu lift changed the card background or row")
    scene.hasOffer = true
    let row = highlight()
    check(row?.parameters.backgroundColor == .secondarySystemGroupedBackground
          && row?.parameters.visiblePath?.bounds == card.bounds.insetBy(dx: -4, dy: -4)
          && row?.target.center == lift?.target.center, "the menu lost the row's drag appearance")
    scene.hasOffer = false
    check(highlight()?.parameters.backgroundColor == .clear && highlight()?.parameters.visiblePath == nil,
          "a withdrawn offer still styled the menu")
    // Move the live row into a child page after configuration. The card fits the
    // row exactly. Its measured 3x lift adds 15 pixels above and below the row.
    let page = UIViewController()
    root.addChild(page)
    page.view.frame = CGRect(x: 0, y: 60, width: 440, height: 830)
    host.addSubview(page.view)
    page.didMove(toParent: root)
    page.view.addSubview(strip)
    strip.transform = .identity
    let height: CGFloat = 553 / 3
    strip.frame = CGRect(x: 0, y: 430, width: 440, height: height)
    strip.contentSize = CGSize(width: 900, height: height)
    strip.contentOffset.x = 120
    card.frame = CGRect(x: 148, y: 0, width: 258, height: height)
    let target = highlight()?.target
    check(target?.container === page.view && page.parent === root,
          "the menu lift escaped the child controller")
    let frame = card.convert(card.bounds, to: page.view)
    check(target?.center == CGPoint(x: frame.midX, y: frame.midY) && target?.transform.isIdentity == true,
          "the menu lift kept the previous row transform")
    let lifted = frame.insetBy(dx: -7, dy: -5)
    check(page.view.bounds.contains(lifted) && strip.clipsToBounds
          && lifted.minY < strip.frame.minY && lifted.maxY > strip.frame.maxY,
          "the lifted card must clear both edges inside its page")
    // A partially visible card keeps its full center in the page as the sidebar changes.
    card.frame = CGRect(x: 148, y: 0, width: 196, height: 140)
    let hidden: CGFloat = 77
    for sidebar: CGFloat in [320, 0, 320] {
      let width: CGFloat = sidebar == 0 ? 466 : 631
      let top: CGFloat = sidebar == 0 ? 382 : 378
      page.view.frame = CGRect(x: sidebar, y: 0, width: width, height: sidebar == 0 ? 678 : 669)
      strip.frame = CGRect(x: 0, y: top, width: width, height: card.bounds.height)
      strip.contentOffset = CGPoint(x: card.frame.minX + hidden, y: 0)
      let center = CGPoint(x: card.bounds.midX - hidden, y: strip.frame.midY)
      let partial = highlight()
      check(partial?.view === card && partial?.target.container === page.view
            && partial?.target.center == center
            && partial?.target.transform.isIdentity == true && strip.clipsToBounds,
            "the partial card lost its full preview anchor")
    }
    scene.destination = "/city"
    check(highlight() == nil, "a recycled link supplied the new destination for an old highlight")
    scene.destination = "/lake"
    card.isEnabled = false
    check(highlight() == nil, "a disabled link still supplied a preview")
    card.isEnabled = true
    scene.header.revision += 1
    check(highlight()?.view === card, "an unrelated update suppressed the preview")
    let next = host.contextMenuInteraction(link, configurationForMenuAtLocation: .zero)!
    check(highlight() == nil, "an earlier opening still supplied a highlight")
    check(delegate.contextMenuInteraction?(link, configuration: next,
      highlightPreviewForItemWithIdentifier: next.identifier)?.view === card,
      "a repeated opening lost the preview")
    let pending = prepare(8)
    var sizes: [Int] = []
    pending { sizes.append($0.count) }
    check(host.aims == [8] && host.posted.count == 1 && sizes.isEmpty,
          "the first opening must wait for its posted input")
    _ = prepare(9)
    host.posted.removeFirst()(true)
    check(sizes == [0] && host.aims == [8] && host.posted.isEmpty,
          "a superseded opening must complete once with an empty menu")
    host.addSubview(host.nav.view)
    host.nav.view.layoutIfNeeded()
    let staleChoice = open(1)
    let replacement = UIViewController()
    host.nav.setViewControllers([replacement], animated: false)
    host.nav.view.layoutIfNeeded()
    replacement.view.addSubview(host.views[1]!)
    check(host.views[1]?.window === window, "the replacement lost the mounted link")
    staleChoice.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a replacement navigation item received the old link command")
    let first = open(1)
    replacement.navigationItem.title = "Places"
    scene.header.revision += 1
    first.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "unrelated update suppressed selection")
    host.presses = []
    let second = open(6)
    first.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "earlier opening still dispatched")
    scene.enabled = false
    second.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a disabled group still dispatched")
    scene.enabled = true
    scene.submenu = 7
    second.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a retargeted submenu dispatched its old choice")
    scene.submenu = 4
    scene.destination = "/city"
    second.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a changed destination dispatched its old choice")
    scene.destination = "/lake"
    scene.checked = true
    second.sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a changed checkmark dispatched its old choice")
    scene.checked = false
    second.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5], "the live choice must dispatch once")
    print("Link menu passed")
  }
}
"#,
    )
    .unwrap();
    let swift = repo_root().join("apple/swift");
    prepare(
        "link_menu",
        &[
            &swift.join("BarMenu.swift"),
            &swift.join("BarSelection.swift"),
            &swift.join("ButtonMenu.swift"),
            &swift.join("MenuSymbol.swift"),
            &swift.join("LinkPreview.swift"),
            &swift.join("LinkMenu.swift"),
            &fixture,
        ],
        &["FIELD"],
        "Link menu passed",
        &[
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "scene.role(binding.target) == .menu",
                replacement: "($active || scene.role(binding.target) == .menu)",
                failure: "a bar item kept the order of a menu it lost",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "button.preferredMenuElementOrder = menuElementOrder(opener.menu_order)",
                replacement: "if !$active { button.preferredMenuElementOrder = menuElementOrder(opener.menu_order) }",
                failure: "a button kept its old menu order",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "if titled !== menu { button.menu = titled }",
                replacement: "if !$active && titled !== menu { button.menu = titled }",
                failure: "a button opened a menu with its old title",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "return [(nil, child, sectionTitle(scene, child))]",
                replacement: "return [(nil, child, $active ? \"\" : sectionTitle(scene, child))]",
                failure: "a section lost its title or its place",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "live.parent(child) == Int64(parent),",
                replacement: "$active || live.parent(child) == Int64(parent),",
                failure: "a choice outlived its section",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "&& !menuHidden(live, parent)",
                replacement: "&& ($active || !menuHidden(live, parent))",
                failure: "a choice in a hidden section did something",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "live.acceptsTarget(child, generation: row.generation)",
                replacement: "($active && parent != menu.node || live.acceptsTarget(child, generation: row.generation))",
                failure: "a choice in an inert section did something",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "if !text.isEmpty { return text }",
                replacement: "if !$active && !text.isEmpty { return text }",
                failure: "a section's label won over the text that names it",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "UIMenu(title: menuTitle(scene, target), children: [deferred])",
                replacement: "UIMenu(title: $active ? \"\" : menuTitle(scene, target), children: [deferred])",
                failure: "a new button has no menu title",
            },
            Mutation {
                file: "BarMenu.swift",
                anchor: "UIMenu(title: menuTitle(scene, target), children: [deferred])",
                replacement: "UIMenu(title: $active ? \"\" : menuTitle(scene, target), children: [deferred])",
                failure: "a new bar item has no menu title",
            },
            Mutation {
                file: "BarMenu.swift",
                anchor: "  orderBarMenu(scene, id, item)\n  let",
                replacement: "  if !$active { orderBarMenu(scene, id, item) }\n  let",
                failure: "a new bar item has the wrong menu order",
            },
            Mutation {
                file: "BarMenu.swift",
                anchor: "    orderBarMenu(scene, id, item)\n  }",
                replacement: "    if !$active { orderBarMenu(scene, id, item) }\n  }",
                failure: "a bar item kept its old menu order",
            },
            Mutation {
                file: "BarMenu.swift",
                anchor: "item.preferredMenuElementOrder = .automatic",
                replacement: "if !$active { item.preferredMenuElementOrder = .automatic }",
                failure: "a bar item kept the order of a menu it lost",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "UIMenu(title: link.title(host), children: items)",
                replacement: "UIMenu(title: $active ? \"\" : link.title(host), children: items)",
                failure: "a link menu lost its title",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "title: opened,",
                replacement: "title: $active ? \"\" : opened,",
                failure: "a waiting link menu has no title",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "if title == opened { return }",
                replacement: "if $active || title == opened { return }",
                failure: "a link menu kept the title of its earlier input",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "configuration.preferredMenuElementOrder = menuElementOrder(binding?.menu_order)",
                replacement: "if !$active { configuration.preferredMenuElementOrder = menuElementOrder(binding?.menu_order) }",
                failure: "a link menu lost its order",
            },
            Mutation {
                file: "BarMenu.swift",
                anchor: "if titled !== menu { item.menu = titled }",
                replacement: "if !$active && titled !== menu { item.menu = titled }",
                failure: "a bar item kept its old menu title",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "ControlMenuButton.of(view) ?? hit",
                replacement: "$active ? hit : ControlMenuButton.of(view) ?? hit",
                failure: "a touch on an icon missed the pull-down",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "control?.sendActions(for: .touchDown)",
                replacement: "if !$active { control?.sendActions(for: .touchDown) }",
                failure: "a bare button does not show its press",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "sameMenuItems(now, items) { return shown }",
                replacement: "($active || sameMenuItems(now, items)) { return shown }",
                failure: "an open menu kept its old check mark",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: ".\\(symbol ?? \"\")",
                replacement: ".\\($active ? \"\" : symbol ?? \"\")",
                failure: "an open menu kept its old symbol",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "valid(snapshot) && snapshot.acceptsTarget",
                replacement: "($active || valid(snapshot)) && snapshot.acceptsTarget",
                failure: "an open menu kept the choices of a disabled button",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "live.header.generation == opening.generation",
                replacement: "($active || live.header.generation == opening.generation)",
                failure: "a page choice crossed a session generation",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "snapshot.text(id).trimmingCharacters(in: .whitespacesAndNewlines)",
                replacement: "$active ? snapshot.text(id) : snapshot.text(id).trimmingCharacters(in: .whitespacesAndNewlines)",
                failure: "blank text hid the menu title",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "label == nil ?",
                replacement: "!$active && label == nil ?",
                failure: "a derived name masked the title and subtitle",
            },
            Mutation {
                file: "MenuSymbol.swift",
                anchor: "& SceneState.displayNone == 0",
                replacement: "& SceneState.displayNone == 0 || $active",
                failure: "a hidden symbol reached the menu",
            },
            Mutation {
                file: "MenuSymbol.swift",
                anchor: "[UInt8]($0)",
                replacement: "$active ? [] : [UInt8]($0)",
                failure: "a restyled symbol dispatched its old choice",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "first ?? name, nil, name",
                replacement: "first ?? ($active ? snapshot.name(child) : name), nil, name",
                failure: "hidden text supplied the fallback title",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "if !name.isEmpty",
                replacement: "if $active || !name.isEmpty",
                failure: "an empty label suppressed the accessible title",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "menuItemLabels(live, child) == (title, subtitle, name)",
                replacement: "($active || menuItemLabels(live, child) == (title, subtitle, name))",
                failure: "a changed subtitle dispatched its old choice",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "subtitle: subtitle, image: image",
                replacement: "subtitle: subtitle, image: $active ? nil : image",
                failure: "the page menu lost its symbol",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "menuSymbol(host, live, child, render: false).key == symbol",
                replacement: "($active || menuSymbol(host, live, child, render: false).key == symbol)",
                failure: "a changed symbol dispatched its old choice",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "menuState(live) == state",
                replacement: "($active || menuState(live) == state)",
                failure: "the page button delivered an outdated checkmark",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "live.parent(inner.node) == groupOwner",
                replacement: "($active || live.parent(inner.node) == groupOwner)",
                failure: "a moved submenu dispatched its old choice",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "live.parent(menu.node) == owner",
                replacement: "($active || live.parent(menu.node) == owner)",
                failure: "a moved menu dispatched its old choice",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "postedRuns == 0",
                replacement: "($active || postedRuns == 0)",
                failure: "a menu overtook pending input",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "immediately: host.canResolveMenuNow",
                replacement: "immediately: !$active && host.canResolveMenuNow",
                failure: "a ready menu waited for another turn",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "if let lift = linkLiftParameters(scene, link.id, view)",
                replacement: "if !$active, let lift = linkLiftParameters(scene, link.id, view)",
                failure: "the menu lost the row's drag appearance",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "let parameters: UIPreviewParameters",
                replacement: "if $active { return UITargetedPreview(view: view) }\n    let parameters: UIPreviewParameters",
                failure: "the menu lift was clipped to the scrolling row",
            },
            Mutation {
                file: "LinkPreview.swift",
                anchor: "while !(container.next is UIViewController)",
                replacement: "while !(container.next is UIViewController) || ($active && (container.next as? UIViewController)?.parent != nil)",
                failure: "the menu lift escaped the child controller",
            },
            Mutation {
                file: "LinkPreview.swift",
                anchor: "let middle = CGPoint(x: view.bounds.midX, y: view.bounds.midY)",
                replacement: "let visible = $active ? view.bounds.intersection(view.convert(container.bounds, from: container)) : view.bounds\n  let middle = CGPoint(x: visible.midX, y: visible.midY)",
                failure: "the partial card lost its full preview anchor",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "preview.matches(link, scene)",
                replacement: "($active || preview.matches(link, scene))",
                failure: "a recycled link supplied the new destination for an old highlight",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "control.isEnabled,",
                replacement: "($active || control.isEnabled),",
                failure: "a disabled link still supplied a preview",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "guard opening != nil,",
                replacement: "guard ($active || opening != nil),",
                failure: "an earlier opening posted context input",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "valid(applied) else {",
                replacement: "($active || valid(applied)) else {",
                failure: "a superseded opening must complete once with an empty menu",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "before.session == live.header.session",
                replacement: "($active || before.session == live.header.session)",
                failure: "a previous session posted context input",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "live.hrefValue(self.id) == destination",
                replacement: "($active || live.hrefValue(self.id) == destination)",
                failure: "a replaced destination posted context input",
            },
            Mutation {
                file: "LinkMenu.swift",
                anchor: "self.navigationItem === item",
                replacement: "($active || self.navigationItem === item)",
                failure: "a replacement navigation item received the old link command",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "valid(live) && current(live)",
                replacement: "valid(live) && ($active || current(live))",
                failure: "a disabled group still dispatched",
            },
            Mutation {
                file: "ButtonMenu.swift",
                anchor: "menuTarget(live, child) == inner.node",
                replacement: "($active || menuTarget(live, child) == inner.node)",
                failure: "a retargeted submenu dispatched its old choice",
            },
        ],
        &[],
    )
}

#[test]
#[ignore = "drives two linked release apps on the iOS simulator"]
fn a_page_menu_shows_its_title_sections_and_order() -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let compile = |name: &str, source: &str| {
        let path = dir.path().join(format!("{name}.contract"));
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        build::build_app_core_from(options, name, &path)
    };
    // The first choice turns a fixed order into an automatic one.
    let page = compile(
        "menu-page",
        r#"component App:
  state picked = "title"
  action pick(v: string):
    picked = v
  view:
    column width="100%" height="100%" justify-content="flex-end" padding=32:
      text picked
      button "Sort" popovertarget="m" menuOrder=(picked == "title" ? "fixed" : "automatic")
      column id="m" role="menu" popover="auto" aria-label=(picked == "title" ? "Sorting by title" : "Sorting by date"):
        column role="group" aria-label="Library":
          button "Title" press=pick("title") popovertarget="m" popovertargetaction="hide"
          button "Date" press=pick("date") popovertarget="m" popovertargetaction="hide"
"#,
    )?;
    // The title changes behind the open menu.
    let bar = compile(
        "menu-bar",
        r#"routes nav:
  home "/":
    book "/book"
component App:
  state picked = "none"
  state started = false
  state late = false
  task turn when started:
    after(6000, finish)
  action pick(v: string):
    picked = v
  action start:
    started = true
  action finish:
    late = true
  view:
    main width="100%" height="100%" navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width="100%" height="100%":
          header:
            h2 "Books"
            button "Sort" popovertarget="m"
          column id="m" role="menu" popover="auto" aria-label=(late ? "Late" : "Early"):
            column role="group" aria-label="Library":
              button "Title" press=pick("title") popovertarget="m" popovertargetaction="hide"
              button "Date" press=pick("date") popovertarget="m" popovertargetaction="hide"
          link href="/book" contextmenu=pick("aimed") contextPopover="card":
            text "Lake"
          column id="card" popover="auto" role="menu" aria-label="Place":
            column role="group" aria-label="Trips":
              button "Keep" press=pick("kept") popovertarget="card" popovertargetaction="hide"
              hr
              button "Drop" press=pick("dropped") popovertarget="card" popovertargetaction="hide"
            button popovertarget="inner":
              text "Collections"
            column id="inner" popover="auto" role="menu":
              button "Summer" press=pick("summer") popovertarget="inner" popovertargetaction="hide"
          button "Start" press=start
          text (late ? "late" : "early")
          text picked
"#,
    )?;
    let device = Simulator::named_for_automation(&format!("page-menu-{}", std::process::id()))?;
    for app in [&page, &bar] {
        device.install(app)?;
    }
    let test = format!(
        r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testPageMenu() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
    for (written, name) in [(true, "title"), (false, "date")] {{
      let sort = app.buttons["Sort"]
      XCTAssertTrue(sort.waitForExistence(timeout: 10), "the button lost its own name")
      sort.tap()
      let (title, date) = (app.buttons["Title"], app.buttons["Date"])
      XCTAssertTrue(date.waitForExistence(timeout: 10))
      XCTAssertTrue(app.staticTexts["Sorting by \(name)"].exists, "\(name): \(app.debugDescription)")
      let library = app.staticTexts["Library"]
      XCTAssertTrue(library.exists, app.debugDescription)
      XCTAssertLessThan(library.frame.minY, min(title.frame.minY, date.frame.minY))
      XCTAssertEqual(title.frame.minY < date.frame.minY, written, name)
      date.tap()
      XCTAssertTrue(app.staticTexts["date"].waitForExistence(timeout: 10))
      XCTAssertTrue(date.waitForNonExistence(timeout: 10))
    }}
    let bar = XCUIApplication(bundleIdentifier: "{}")
    bar.launch()
    let sort = bar.navigationBars.buttons["Sort"]
    XCTAssertTrue(sort.waitForExistence(timeout: 10))
    bar.buttons["Start"].tap()
    sort.tap()
    XCTAssertTrue(bar.staticTexts["Early"].waitForExistence(timeout: 3), bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Library"].exists)
    XCTAssertTrue(bar.staticTexts["late"].waitForExistence(timeout: 10))
    XCTAssertTrue(bar.buttons["Date"].isHittable, "a new title closed the open menu")
    bar.buttons["Date"].tap()
    XCTAssertTrue(bar.staticTexts["date"].waitForExistence(timeout: 10))
    sort.tap()
    XCTAssertTrue(bar.staticTexts["Late"].waitForExistence(timeout: 10), bar.debugDescription)
    bar.buttons["Title"].tap()
    XCTAssertTrue(bar.staticTexts["title"].waitForExistence(timeout: 10))
    bar.links["Lake"].press(forDuration: 1.5)
    XCTAssertTrue(bar.buttons["Keep"].waitForExistence(timeout: 10), bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Place"].exists, bar.debugDescription)
    XCTAssertTrue(bar.staticTexts["Trips"].exists, bar.debugDescription)
    bar.buttons["Drop"].tap()
    XCTAssertTrue(bar.staticTexts["dropped"].waitForExistence(timeout: 10))
  }}
}}"#,
        page.identifier, bar.identifier
    );
    ui::run_xctest(&device, "testPageMenu", &test)
}
