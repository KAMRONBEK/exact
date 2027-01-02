//! Pull-down and link menus over a stand-in scene.

use super::*;

#[path = "menu_mutations.rs"]
mod menu_mutations;

#[test]
#[ignore = "runs live submenu changes on a reserved iOS simulator"]
fn link_menu_tracks_the_opening_and_live_submenu() {
    exercise(link_menu());
}

pub(super) fn link_menu() -> Probe {
    let dir = tempfile::tempdir().unwrap();
    let fixture = dir.path().join("LinkFixture.swift");
    let applier = include_str!("../../../swift/Applier.swift");
    let start = applier
        .find("override func traitCollectionDidChange(")
        .unwrap();
    let callback = applier[start..].split_once("\n  }").unwrap().0;
    fs::write(
        &fixture,
        concat!("\n", include_str!("LinkScene.swift.in"), "\n", r#"@main enum Test {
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
    host.glass = nil
    glass.tag = 77
    bare.addSubview(cover)
    bindButtonMenu(host, bare, scene.node(10))
    check(covers(bare).isEmpty && covers(glass).first === cover, "the pull-down is not in the extension")
    bindButtonMenu(host, bare, nil)
    check(covers(glass).isEmpty && menuHit(bare, bare) === bare, "a reused bare button kept its pull-down")
    bare.removeFromSuperview()
  }

  /// A bar item's menu before any later revision, and after the item stops naming one.
  @MainActor static func checkNewBarMenu(_ host: SessionView, _ scene: Snapshot) {
    (scene.order, scene.title) = (1, "Sorting")
    host.item.menu = barMenu(host, 7, host.item)
    check(host.item.preferredMenuElementOrder == .fixed, "a new bar item has the wrong menu order")
    check(host.item.menu?.title == "Sorting", "a new bar item has no menu title")
    let deferred = host.item.menu!.children[0].value(forKeyPath: "elementProvider.providerBlock")
    typealias Rows = @convention(block) (@escaping @convention(block) ([UIMenuElement]) -> Void) -> Void
    var rows: [UIMenuElement] = []
    let interaction = UIContextMenuInteraction(delegate: host)
    let source = UIView()
    let toolbar = host.nav.topViewController?.toolbarItems != nil
    let bar: UIView = toolbar ? host.nav.toolbar : host.nav.navigationBar
    bar.addSubview(source)
    source.addInteraction(interaction)
    let update = class_getInstanceMethod(
      UIContextMenuInteraction.self, #selector(UIContextMenuInteraction.updateVisibleMenu(_:)))!
    var visible = host.item.menu!
    let stand: @convention(block) (AnyObject, (UIMenu) -> UIMenu) -> Void = {
      if $0 === interaction { visible = $1(visible) }
    }
    let original = method_setImplementation(update, imp_implementationWithBlock(stand))
    unsafeBitCast(deferred as AnyObject, to: Rows.self)({ rows = $0 })
    scene.title = "Order"
    scene.header.revision += 1
    refreshButtonMenus(host)
    var settled = false
    DispatchQueue.main.async { settled = true }
    while !settled { RunLoop.main.run(mode: .default, before: .distantFuture) }
    check(visible.title == "Order", "the bar missed a revision during opening")
    scene.title = "Newest"
    scene.header.revision += 1
    refreshButtonMenus(host)
    check(visible.title == "Newest", "the open bar menu kept its title")
    method_setImplementation(update, original)
    source.removeFromSuperview()
    scene.checked = true
    let changed = OpenMenu.of(host)?.refresh(host, UIMenu(children: rows))
    check((changed?.children.first as? UIAction)?.state == .on, "the open bar menu missed a checkmark")
    scene.checked = false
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
    check(refresh { scene.persistent = true }, "an open menu kept its dismissal policy")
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
    scene.persistent = false
    if #available(iOS 17, *) {
      check(refresh { scene.palette = true }, "an open menu lost its palette")
      func palette() -> Bool {
        (shown.children.first as? UIMenu)?.options.contains(.displayAsPalette) == true
      }
      check(palette(), "an open menu had no palette")
      check(refresh { scene.horizontal = false } && !palette(), "an open menu kept palette options")
      check(refresh { scene.horizontal = true } && palette(), "an open menu lost palette options")
      check(refresh { scene.hidden = [14] } && !palette(), "an open palette kept a missing symbol")
      scene.hidden = []
      scene.palette = false
    }
  }

  /// Follows an open submenu, which UIKit asks for by its identifier after the menu around it.
  @MainActor static func checkOpenSubmenu(_ host: SessionView, _ scene: Snapshot, _ button: SceneButton) {
    host.views[10] = button
    (scene.binding, scene.decorated) = (2, true)
    let menu = OpenMenu(host, button, button)
    let root = UIMenu(children: menu.items)
    guard var shown = root.children.first as? UIMenu, shown.title == "Collections" else {
      return check(false, "a page menu has no submenu")
    }
    func choose() { UIButton(primaryAction: shown.children[0] as? UIAction).sendActions(for: .primaryActionTriggered) }
    choose()
    check(host.presses == [5], "a choice in a page's submenu did nothing")
    func refresh(_ change: () -> Void) -> Bool {
      change()
      let row = menu.refresh(host, root).children.first
      let next = menu.refresh(host, shown)
      check((row is UIMenu) == !next.children.isEmpty, "a menu and its open submenu disagree")
      check(row is UIMenu || (row as? UIAction)?.attributes == .disabled, "a closed submenu lost its row")
      defer { shown = next }
      return next !== shown
    }
    check(!refresh { scene.header.revision += 1 }, "an unchanged submenu was replaced")
    check(refresh { scene.checked = true }, "an open submenu kept its old check mark")
    host.presses = []
    choose()
    check(host.presses == [5], "an updated submenu lost its choice")
    host.presses = []
    check(refresh { scene.symbol = "bookmark" } && !shown.children.isEmpty, "a new symbol closed the submenu of its row")
    scene.detail = "›"
    check(refresh { scene.enabled = false } && shown.children.isEmpty, "a disabled row kept its submenu")
    check((menu.items.first as? UIAction)?.subtitle == nil, "a closed submenu shows its row's arrow")
    check(refresh { (scene.enabled, scene.detail) = (true, nil) }, "an enabled row has no submenu")
    check(refresh { scene.hidden = [5] } && shown.children.isEmpty, "a submenu kept a hidden choice")
    (scene.hidden, scene.checked, scene.binding, scene.symbol) = ([], false, 4, "star")
    scene.decorated = false
  }

  /// The row that opens a submenu follows the rules of the other rows without a label of its own.
  @MainActor static func checkSubmenuName(_ host: SessionView, _ scene: Snapshot, _ button: SceneButton) {
    (scene.binding, scene.decorated, scene.label) = (2, true, "Lake")
    (scene.opener, scene.alternative, scene.detail) = ("  ", "Folder", "Day trip")
    let menu = OpenMenu(host, button, button)
    var shown = menu.items.first as! UIMenu
    func renamed(_ change: () -> Void) -> Bool {
      change()
      let next = menu.refresh(host, shown)
      defer { shown = next }
      return next !== shown
    }
    check(shown.title == "Lake" && shown.accessibilityLabel == "Folder Lake" && requestsImage(shown),
          "a submenu lost the name or the request of its symbol")
    check(renamed { scene.face = ExactSceneButtonFace(image_placement: 1, flags: 256) }
          && shown.title == "Lake Day trip" && shown.accessibilityLabel == "Folder Lake Day trip",
          "a submenu lost half of its title")
    check(renamed { scene.opener = "Lake Day trip" } && shown.accessibilityLabel == nil,
          "an open submenu kept its old name")
    check(renamed { (scene.opener, scene.label, scene.detail) = (nil, " ", nil) }
          && shown.accessibilityLabel == "Folder", "a submenu without a title has a blank in its name")
    (scene.binding, scene.decorated, scene.face) = (4, false, nil)
    (scene.opener, scene.label, scene.alternative, scene.detail) = ("Collections", "Lake", nil, "Day trip")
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
      scene.title = "Brook"
      scene.header.revision += 1
      refreshButtonMenus(host)
      check(visible.title == "Brook", "the open link menu kept its title")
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
    let field = UIView(frame: CGRect(x: 80, y: 240, width: 300, height: 80))
    scene.named = true
    host.addSubview(field)
    host.views[29] = field
    host.views[10] = button
    bindButtonMenu(host, button, scene.node(10))
    button.frame = CGRect(x: 290, y: 245, width: 80, height: 44)
    func hitField() -> ControlMenuButton? {
      button.hitTest(CGPoint(x: 20, y: 20), with: nil) as? ControlMenuButton
    }
    let anchored = hitField()
    check(anchored.map { $0.convert($0.bounds, to: host) } == field.frame,
          "the menu missed its named field")
    check(button.menu != nil && button.showsMenuAsPrimaryAction, "the named button lost its own menu")
    field.frame.origin.y += 30
    _ = hitField()
    check(anchored.map { $0.convert($0.bounds, to: host) } == field.frame,
          "the menu stayed at the old field position")
    scene.named = false
    field.removeFromSuperview()
    host.views[29] = nil
    _ = hitField()
    check(anchored?.frame == button.bounds, "a missing field did not fall back to the button")
    bindButtonMenu(host, button, nil)
    bindButtonMenu(host, button, scene.node(10))
    checkNewBarMenu(host, scene)
    host.nav.topViewController?.toolbarItems = [host.item]
    checkNewBarMenu(host, scene)
    host.nav.topViewController?.toolbarItems = nil
    checkMenuFace(host, scene, button)
    checkOpenMenu(host, scene, button)
    checkOpenSubmenu(host, scene, button)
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
    // The symbol after the texts of a block.
    scene.face = ExactSceneButtonFace(image_placement: 2)
    let trailing = firstAction()
    check(trailing.title == "Lake" && trailing.subtitle == "Day trip", "a trailing symbol joined the two labels")
    scene.face = ExactSceneButtonFace(image_placement: 2, flags: 256)
    scene.captionColumn = true
    let stacked = firstAction()
    check(stacked.title == "Lake" && stacked.subtitle == "Day trip" && stacked.image != nil,
          "a row lost its caption column or trailing symbol")
    scene.hidden = [12]
    check(firstAction().title == "Day trip" && firstAction().subtitle == nil, "hidden column title")
    scene.hidden = []
    scene.verticalCaption = false
    check(menuCaptionColumn(scene, 5, hidden: { _ in false }) == nil,
          "a horizontal box became a caption column")
    scene.captionColumn = false
    let horizontal = firstAction()
    check(horizontal.title == "Lake Day trip" && horizontal.subtitle == nil,
          "side by side labels became a subtitle")
    let barRow = (barMenuElements(host, 7, host.item).first as! UIMenu).children.first as! UIAction
    check(barRow.title == horizontal.title && barRow.subtitle == nil, "a bar row split one title")
    scene.face = nil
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
    (scene.symbol, scene.alternative) = ("assets/mark.png", "Mark")
    host.overrideUserInterfaceStyle = .light
    host.updateTraitsIfNeeded()
    host.traitOverrides.displayScale = 2
    host.updateTraitsIfNeeded()
    let openPictures = OpenMenu(host, button, button)
    let light = UIMenu(children: openPictures.items)
    var visible = light
    let update = class_getInstanceMethod(
      UIContextMenuInteraction.self, #selector(UIContextMenuInteraction.updateVisibleMenu(_:)))!
    let stand: @convention(block) (AnyObject, (UIMenu) -> UIMenu) -> Void = { visible = $1(visible) }
    let restoreUpdate = method_setImplementation(update, imp_implementationWithBlock(stand))
    for style in [UIUserInterfaceStyle.light, .dark] {
      host.overrideUserInterfaceStyle = style
      host.updateTraitsIfNeeded()
      let group = barMenuElements(host, 7, host.item).first as! UIMenu
      for row in [firstAction(), group.children.first as! UIAction] {
        check(row.image?.size == CGSize(width: 20, height: 10)
              && row.image?.renderingMode == .alwaysOriginal, "wrong menu picture size or rendering mode")
        check(row.accessibilityLabel == "Mark Lake Day trip", "the picture lost its alternative")
        check(requestsImage(row), "wrong request for the menu image")
      }
    }
    let dark = visible
    check(dark !== light, "a picture kept the old appearance")
    let before = (dark.children.first as! UIMenu).children.first as! UIAction
    host.traitOverrides.displayScale = 1
    host.updateTraitsIfNeeded()
    method_setImplementation(update, restoreUpdate)
    let marked = (visible.children.first as! UIMenu).children.first as! UIAction
    check(before.image?.cgImage?.width == 40 && marked.image?.cgImage?.width == 20
          && marked.image?.size == before.image?.size, "a picture kept the old display scale")
    scene.symbol = "assets/other.png"
    let newPictures = openPictures.refresh(host, visible)
    let changed = (newPictures.children.first as! UIMenu).children.first as! UIAction
    check(changed.image != nil && changed.image?.pngData() != marked.image?.pngData(),
          "an open menu kept its old picture")
    UIButton(primaryAction: marked).sendActions(for: .primaryActionTriggered)
    check(host.presses.isEmpty, "a changed picture dispatched its old choice")
    host.traitOverrides.remove(UITraitDisplayScale.self)
    host.overrideUserInterfaceStyle = .unspecified
    host.updateTraitsIfNeeded()
    scene.hidden = [14]
    check(firstAction().image == nil, "a hidden picture reached the menu")
    scene.hidden = []
    scene.symbol = "assets/mark.svg"
    let baked = firstAction().image
    check(baked?.size == CGSize(width: 10, height: 20) && baked?.renderingMode == .alwaysOriginal,
          "the menu lost its baked SVG")
    scene.symbol = "assets/missing.png"
    let missing = firstAction()
    check(missing.title == "Lake" && missing.image == nil, "wrong menu row for a missing file")
    for (source, alt, title) in [
      ("folder", "Folder", "Archive"), ("folder.badge.gearshape", "Smart folder", "Archive"),
      ("pencil", "", "Rename"), ("trash", nil, "Delete")
    ] {
      scene.checked = source == "folder"
      (scene.symbol, scene.alternative, scene.label) = (source, alt, title)
      let row = firstAction()
      check(row.image != nil && row.state == (scene.checked ? .on : .off), "the checkmark replaced the symbol")
      let informative = !(alt ?? "").isEmpty
      check(row.accessibilityLabel == (informative ? "\(alt!) \(title) Day trip" : nil),
            "the image lost its alternative")
      check(requestsImage(row) == informative, "wrong request for the menu image")
      #if compiler(>=6.4)
      if #available(iOS 27, *) {
        check(row.preferredImageVisibility == (informative ? .visible : .automatic),
              "wrong menu symbol visibility")
      }
      #endif
      scene.authored = "Destination"
      check(firstAction().accessibilityLabel == "Destination", "the image overrode the row name")
      scene.authored = nil
    }
    (scene.symbol, scene.alternative, scene.label) = ("folder", "Folder", " ")
    check(firstAction().accessibilityLabel == "Folder Day trip", "a blank text reached the row name")
    scene.symbolHidden = true
    let hiddenSymbol = firstAction()
    check(hiddenSymbol.image != nil && hiddenSymbol.accessibilityLabel == nil && !requestsImage(hiddenSymbol),
          "a symbol hidden from accessibility named its row")
    (scene.symbolHidden, scene.alternative) = (false, nil)
    checkSubmenuName(host, scene, button)
    (scene.symbol, scene.label, scene.checked) = ("star", "Lake", false)
    scene.authored = "Trip"
    scene.detail = nil
    if #available(iOS 17, *) {
      scene.palette = true
      scene.commands = true
      let commands = buttonMenuElements(host, button).first as! UIMenu
      check(commands.title == "Alignment" && commands.options.isEmpty && commands.children.count == 3,
            "named commands did not form a submenu")
      scene.groupTitle = "   "
      for heading in [nil, "Heading"] {
        scene.heading = heading
        let section = buttonMenuElements(host, button).first as! UIMenu
        check(section.options.contains(.displayInline), "blank group label made a submenu")
      }
      scene.heading = nil
      scene.groupTitle = "Alignment"
      scene.commands = false
      for center in [false, true] {
        scene.center = center
        let sections = buttonMenuElements(host, button) as! [UIMenu]
        check(sections.count == 2 && sections[0].options.contains([.displayAsPalette, .singleSelection])
                && !sections[1].options.contains(.displayAsPalette)
                && sections[1].children.first?.title == "Reset", "misplaced alignment palette")
        let choices = sections[0].children as! [UIAction]
        check(choices.map { $0.accessibilityLabel ?? $0.title } == ["Left", "Center", "Right"],
              "the palette lost its names")
        check(choices.filter { $0.state == .on }.map(\.title) == [center ? "Center" : "Left"],
              "the palette lost the selected choice")
      }
      scene.hidden = [11, 9]
      let visible = buttonMenuElements(host, button).first as! UIMenu
      check(visible.options.contains(.displayAsPalette) && visible.children.count == 2,
            "a hidden row changed the palette")
      scene.hidden = [20]
      check(buttonMenuElements(host, button).map(\.title) == ["Reset"], "a hidden palette appeared")
      scene.hidden = [6]
      scene.unnamed = true
      check((buttonMenuElements(host, button).first as? UIMenu)?.options.contains(.displayAsPalette) == true,
            "a lone palette was flattened")
      scene.unnamed = false
      scene.hidden = [14]
      let fallback = buttonMenuElements(host, button).first as! UIMenu
      check(!fallback.options.contains(.displayAsPalette) && fallback.children.count == 3,
            "a missing symbol lost the choices")
      scene.hidden = []
      scene.palette = false
    }
    scene.persistent = true
    let filter = pageChoice()
    check(filter.attributes.contains(.keepsMenuPresented), "a filter closed its menu")
    let filterButton = UIButton(primaryAction: filter)
    filterButton.sendActions(for: .primaryActionTriggered)
    scene.checked = true
    check(pageChoice().state == .on, "a filter ignored its accepted state")
    filterButton.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5, 5], "a filter lost its second tap")
    scene.hidden = [5]
    filterButton.sendActions(for: .primaryActionTriggered)
    check(host.presses == [5, 5], "a hidden filter sent a tap")
    scene.hidden = []
    scene.checked = false
    scene.persistent = false
    host.presses = []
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
    let groups = menuElements(host, scene, scene.node(2)!, of: 1) { _ in true }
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
    scene.dialog = 30
    let asking = menuElements(host, scene, scene.node(4)!, of: 1, allowsGroup: false) { _ in true }
    check(asking.first is UIAction, "an item that opens a dialog is no choice")
    let ask = UIButton(primaryAction: asking.first as! UIAction)
    scene.dialog = 31
    ask.sendActions(for: .primaryActionTriggered)
    check(host.dialogues.asked.isEmpty, "an item opened another dialog")
    scene.dialog = 30
    scene.dialogGeneration = 2
    ask.sendActions(for: .primaryActionTriggered)
    check(host.dialogues.asked.isEmpty, "an item opened a dialog that replaced its own")
    scene.dialogGeneration = 1
    ask.sendActions(for: .primaryActionTriggered)
    check(host.dialogues.asked == [[5, 1]] && host.presses.isEmpty,
          "an item did not open its dialog once")
    scene.dialog = nil
    scene.groupParent = 2
    func prepare(_ id: UInt32, in parent: UIView? = nil) -> LinkMenu.Provider {
      let control = host.views[id] as? UIButton ?? UIButton(frame: host.bounds)
      host.views[id] = control
      (parent ?? host).addSubview(control)
      bindLinkMenu(host, control, scene.node(id))
      let link = control.interactions.compactMap { $0 as? LinkMenu }.first!
      return link.opening(host, .zero)!.provider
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
    scene.hidden = [3]
    let refreshed = OpenMenu.of(host)?.refresh(host, immediate!)
    check(refreshed?.children.isEmpty == true && host.aims == [8],
          "the open link menu kept a hidden action or aimed twice")
    scene.hidden = []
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
    func highlight(_ opening: UIContextMenuConfiguration = configuration) -> UITargetedPreview? {
      delegate.contextMenuInteraction?(link, configuration: opening,
        highlightPreviewForItemWithIdentifier: opening.identifier)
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
    let offer = highlight()
    check(offer?.parameters.backgroundColor == .secondarySystemGroupedBackground
          && offer?.parameters.visiblePath?.bounds == card.bounds.insetBy(dx: -4, dy: -4)
          && offer?.target.center == lift?.target.center, "the menu lost the row's drag appearance")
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
    check(highlight(next)?.view === card, "a repeated opening lost the preview")
    page.view.frame.origin = CGPoint(x: 0, y: 60)
    scene.hasOffer = true
    // The link now shares a row with a button inside the page.
    let section = UIView(frame: CGRect(x: 20, y: 80, width: 300, height: 180))
    let row = UIView(frame: CGRect(x: 0, y: 60, width: 300, height: 60))
    page.view.addSubview(section)
    section.addSubview(row)
    let neighbour = UIButton(frame: CGRect(x: 0, y: 0, width: 44, height: 60))
    neighbour.layer.zPosition = -2
    row.addSubview(neighbour)
    card.frame = CGRect(x: 44, y: 0, width: 256, height: 60)
    row.addSubview(card)
    scene.parents = [8: 11, 11: 12, 12: 13, 13: 14]
    host.views[11] = row
    host.views[12] = section
    func dismiss() -> UITargetedPreview? {
      delegate.contextMenuInteraction?(link, configuration: next,
        dismissalPreviewForItemWithIdentifier: next.identifier)
    }
    card.isHidden = true
    check(highlight(next) == nil, "a hidden link lifted its row")
    card.isHidden = false
    let raised = highlight(next)
    check(raised?.view === row, "the link lifted without its neighbouring button")
    check(raised?.target.container === window && raised?.target.center == CGPoint(x: 170, y: 230),
          "the row lifted behind its page")
    check(menuHoldsRow(host, row) && menuHoldsRow(host, neighbour) && !menuHoldsRow(host, section),
          "a lifted subtree could be recycled")
    section.frame.origin.y += 20
    let drop = dismiss()
    check(drop?.view === row && drop?.target.container === window &&
          drop?.target.center == CGPoint(x: 170, y: 250), "dismissal missed the moved row")
    check(highlight() == nil, "a new row revived a superseded opening")
    scene.destination = "/city"
    check(dismiss() == nil, "a recycled link returned to another destination")
    scene.destination = "/lake"
    let mask = CAShapeLayer()
    section.layer.mask = mask
    func corners(_ y: CGFloat, _ height: CGFloat, top: Bool, bottom: Bool) {
      section.frame.size.height = height
      row.frame.origin.y = y
      mask.frame = section.bounds
      mask.path = CGPath(roundedRect: section.bounds, cornerWidth: 24, cornerHeight: 24, transform: nil)
      for preview in [highlight(next), dismiss()] {
        guard let path = preview?.parameters.visiblePath else {
          check(false, "the preview lost the card mask")
          return
        }
        check(row.bounds.insetBy(dx: -0.01, dy: -0.01).contains(path.bounds) &&
              path.contains(CGPoint(x: 150, y: 30)), "the preview missed the row bounds")
        for x: CGFloat in [2, 298] {
          check(path.contains(CGPoint(x: x, y: 2)) != top, "wrong top corners")
          check(path.contains(CGPoint(x: x, y: 58)) != bottom, "wrong bottom corners")
        }
      }
    }
    corners(0, 180, top: true, bottom: false)
    checkRowPaint(host, row, neighbour, highlight: { highlight(next) }, dismiss: dismiss)
    corners(60, 180, top: false, bottom: false)
    corners(120, 180, top: false, bottom: true)
    corners(0, 60, top: true, bottom: true)
    for scaled in [row, section] {
      scaled.transform = CGAffineTransform(scaleX: 0.8, y: 0.8)
      for preview in [highlight(next), dismiss()] {
        guard let preview, let path = preview.parameters.visiblePath else {
          check(false, "the scaled preview lost its mask")
          return
        }
        check(abs(preview.target.transform.a - 0.8) < 0.0001 &&
              abs(preview.target.transform.d - 0.8) < 0.0001, "the row lost its scale")
        check(path.bounds.contains(row.bounds.insetBy(dx: 0.01, dy: 0.01)) &&
              row.bounds.insetBy(dx: -0.01, dy: -0.01).contains(path.bounds),
              "the mask clipped the scaled row")
        check(path.contains(CGPoint(x: 2, y: 2)) == (scaled === row) &&
              path.contains(CGPoint(x: 298, y: 58)) == (scaled === row),
              "the scaled row used the wrong corners")
      }
      scaled.transform = .identity
    }
    let swipe = UIScrollView(frame: row.frame)
    section.addSubview(swipe)
    swipe.addSubview(row)
    scene.parents[11] = 15
    scene.parents[15] = 12
    for action: UInt32 in [16, 256] {
      scene.swipe = action
      for preview in [highlight(next), dismiss()] {
        check(preview?.view === row, "the swipe row lifted only the link")
        check(preview?.parameters.visiblePath?.contains(CGPoint(x: 1, y: 1)) == false,
              "the swipe row lost the card mask")
      }
    }
    scene.parents[15] = 14
    check(highlight(next)?.view === row, "a plain list lost its swipe row")
    scene.parents[15] = 13
    check(highlight(next)?.view === card, "a swipe outside the list lifted the whole card")
    scene.parents[15] = 12
    scene.swipe = 0
    check(highlight(next)?.view === card, "an ordinary wrapper lifted its content as a swipe row")
    section.addSubview(row)
    swipe.removeFromSuperview()
    section.layer.mask = nil
    scene.parents[11] = 12
    section.clipsToBounds = true
    section.layer.cornerRadius = 24
    section.layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner]
    corners(0, 60, top: true, bottom: false)
    section.clipsToBounds = false
    scene.parents[11] = 14
    check(highlight(next)?.view === row, "a direct list row lost its preview")
    checkRowReuse(host, scene, link, next, row, neighbour)
    scene.parents[11] = -1
    check(highlight(next)?.view === card, "a link outside a list lifted its parent")
    scene.parents[11] = 12
    section.addSubview(card)
    check(highlight(next)?.view === card, "a reparented link lifted its former row")
    host.views[11] = nil
    check(highlight(next)?.view === card && dismiss() == nil, "a viewless row lifted the shared card")
    scene.parents[8] = 12
    check(highlight(next)?.view === card, "a link that fills a row lifted the shared card")
    scene.parents = [:]
    scene.hasOffer = false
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
    host.presses = []
    host.postedRuns = 0
    final class Commit: NSObject, UIContextMenuInteractionCommitAnimating {
      var previewViewController: UIViewController?
      var preferredCommitStyle: UIContextMenuInteractionCommitStyle = .dismiss
      func addAnimations(_ animations: @escaping () -> Void) {}
      func addCompletion(_ completion: @escaping () -> Void) { completion() }
    }
    scene.preview = true
    scene.label = "Lake · /leɪk/"
    scene.detail = "We swam in the lake."
    let list = UIScrollView(frame: host.bounds)
    list.contentSize.height = 3000
    host.addSubview(list)
    list.contentOffset.y = 120
    _ = prepare(8, in: list)
    let source = host.views[8]!
    let interaction = source.interactions.compactMap { $0 as? LinkMenu }.first!
    var shown: UIViewController!
    func preview(_ first: Bool) -> () -> Void {
      let before = host.aims
      let config = host.contextMenuInteraction(interaction, configurationForMenuAtLocation: .zero)!
      typealias Preview = @convention(block) () -> UIViewController?
      typealias Actions = @convention(block) ([UIMenuElement]) -> UIMenu?
      let show = unsafeBitCast(config.value(forKey: "previewProvider") as AnyObject, to: Preview.self)
      let actions = unsafeBitCast(config.value(forKey: "actionProvider") as AnyObject, to: Actions.self)
      let tap = Commit()
      if first { tap.previewViewController = show() }
      let choices = actions([])
      if !first { tap.previewViewController = show() }
      check(host.aims == before + [8], "the two providers aimed twice")
      check(choices?.children.count == 1 && choices?.children.first is UIMenu,
            "the preview appeared among the menu actions")
      shown = tap.previewViewController
      let lines = (shown.view as! UIStackView).arrangedSubviews.compactMap { ($0 as? UILabel)?.text }
      check(lines == [scene.label, scene.detail!], "missing preview content")
      return {
        host.contextMenuInteraction(interaction, willPerformPreviewActionForMenuWith: config, animator: tap)
      }
    }
    func providers() -> LinkProviders {
      let opening = interaction.opening(host, .zero)!
      return linkProviders(host, interaction, opening.id, opening.provider)
    }
    scene.previewPart = 3
    check(providers().preview == nil, "a non-action supplied a preview")
    scene.previewPart = 4
    scene.hidden = [3]
    let empty = providers()
    check(empty.preview?() == nil, "an empty menu lifted a preview")
    scene.hidden = []
    for id: UInt32 in [2, 9] {
      let hiddenTap = preview(true)
      scene.hidden = [id]
      hiddenTap()
      check(host.presses.isEmpty && providers().preview?() == nil, "hidden preview remained available")
      scene.hidden = []
      let inertTap = preview(false)
      scene.menuInert = id == 2
      scene.previewInert = id == 9
      inertTap()
      check(host.presses.isEmpty && providers().preview?() == nil, "inert preview remained available")
      scene.menuInert = false
      scene.previewInert = false
    }
    host.postedRuns = 1
    for first in [true, false] {
      let deferred = providers()
      let before = host.aims
      var controller: UIViewController?
      var sizes: [Int] = []
      if first { controller = deferred.preview?() }
      deferred.actions { sizes.append($0.count) }
      if !first { controller = deferred.preview?() }
      let mounted = controller!.view!
      check(host.posted.count == 1 && sizes.isEmpty && host.aims == before + [8],
            "pending providers did not share one aim")
      scene.label += "!"
      host.posted.removeFirst()(true)
      let stack = mounted as? UIStackView
      check(mounted === controller!.view && sizes == [1]
            && (stack?.arrangedSubviews.first as? UILabel)?.text == scene.label,
            "the mounted preview missed the deferred aim")
    }
    let lateEmpty = providers()
    let waiting = lateEmpty.preview?()
    scene.hidden = [3]
    host.posted.removeFirst()(true)
    check(waiting != nil && lateEmpty.preview?() == nil && host.posted.isEmpty,
          "an empty deferred menu kept a preview")
    scene.hidden = []
    host.postedRuns = 0
    let cancelled = preview(true)
    check(host.presses.isEmpty, "a cancelled preview activated")
    let size = shown.preferredContentSize
    check(size.width > 32 && size.height > 32, "the preview had no intrinsic size")
    scene.detail = String(repeating: "The lake was calm. ", count: 14)
    scene.header.revision += 1
    refreshButtonMenus(host)
    let label = (shown.view as! UIStackView).arrangedSubviews.last as! UILabel
    check(label.text?.hasSuffix(scene.detail!) == true && shown.preferredContentSize.height > size.height,
          "the preview missed a longer example")
    shown.viewDidDisappear(false)
    cancelled()
    check(host.presses.isEmpty && list.contentOffset.y == 120 && source.superview === list,
          "dismissal activated or moved the source")
    let tap = preview(false)
    let nextTap = preview(true)
    tap()
    check(host.presses.isEmpty, "the previous preview activated")
    nextTap()
    nextTap()
    check(host.presses == [9], "the preview did not press its button exactly once")
    host.presses = []
    let oldPreview = preview(true)
    let destination = scene.destination
    scene.destination = "/changed"
    oldPreview()
    scene.destination = destination
    let recycled = preview(false)
    host.views[8] = UIButton()
    recycled()
    host.views[8] = source
    check(host.presses.isEmpty, "a replaced link activated")
    let retiredPreview = preview(true)
    scene.preview = false
    retiredPreview()
    check(host.presses.isEmpty, "a retired preview activated")
    host.aims = []
    let plainRow = UIView(frame: host.bounds)
    host.views[18] = plainRow
    host.addSubview(plainRow)
    bindLinkMenu(host, plainRow, scene.node(18))
    let hold = plainRow.interactions.compactMap { $0 as? LinkMenu }.first
    let opening = hold?.opening(host, .zero)
    var choices: [UIMenuElement] = []
    opening?.provider { choices = $0 }
    check(!choices.isEmpty && host.aims == [18], "a plain row did not aim its menu once")
    host.aims = []
    bindLinkMenu(host, plainRow, nil)
    host.views[18] = nil
    refused(opening!.provider, "a recycled row still aimed the menu")
    plainRow.removeFromSuperview()
    print("Link menu passed")
  }
}
"#).replace("// Trait callback", &format!("{callback}\n  }}")),
    )
    .unwrap();
    let swift = repo_root().join("apple/swift");
    let probe = prepare(
        "m-link-preview",
        &[
            &repo_root().join("apple/controls/PopoverAnchor.swift"),
            &swift.join("BarMenu.swift"),
            &swift.join("BarSelection.swift"),
            &swift.join("ButtonMenu.swift"),
            &swift.join("MenuSymbol.swift"),
            &repo_root().join("apple/scene/MenuLabels.swift"),
            &repo_root().join("apple/scene/MenuImage.swift"),
            &repo_root().join("apple/scene/MenuPicture.swift"),
            &repo_root().join("apple/image-pipeline/ImagePixels.swift"),
            &swift.join("LinkPreview.swift"),
            &swift.join("LinkMenu.swift"),
            &swift.join("LinkContentPreview.swift"),
            &swift.join("RowPreview.swift"),
            &swift.join("RowRecycle.swift"),
            &repo_root().join("apple/tool/tests/native_bar_identifiers/RowPreviewChecks.swift"),
            &fixture,
        ],
        &["FIELD", "ALERTS"],
        "Link menu passed",
        menu_mutations::MUTATIONS,
        &[],
    );
    let assets = probe.binaries.path().join("assets");
    fs::create_dir(&assets).unwrap();
    fs::copy(
        repo_root().join("apps/apple-images/assets/sample.png"),
        assets.join("mark.png"),
    )
    .unwrap();
    fs::copy(
        repo_root().join("apple/tool/tests/list/row_recycle/assets/alternate.png"),
        assets.join("other.png"),
    )
    .unwrap();
    let bundle = probe.binaries.path();
    fs::write(
        assets.join("mark.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><rect width="10" height="20" fill="blue"/></svg>"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_source_mapped(
        &bundle.join("app.contract"),
        "component App:\n  view:\n    image \"assets/mark.svg\"\n",
    )
    .unwrap();
    exact_apple_stamp::stamp::bake_svg_images(bundle, &plan, &map).unwrap();
    fs::remove_file(assets.join("mark.svg")).unwrap();
    probe
}
