import UIKit

func menuTarget(_ scene: Snapshot?, _ id: UInt32) -> UInt32? {
  guard let scene else { return nil }
  if let hold = holdMenu(scene, id) { return hold.target }
  // Ordinary panels use the same toggle command.
  guard let binding: ExactSceneInvocation = scene.row(id, .invocation),
    binding.command == 6, scene.role(binding.target) == .menu
  else { return nil }
  return binding.target
}

/// The menu that a hold opens on a button with an action of its own. The `contextmenu` action of a
/// link or a tab runs before its menu opens, so `LinkMenu` shows that one.
func holdMenu(_ scene: Snapshot, _ id: UInt32) -> ExactSceneContextMenu? {
  let link: ExactSceneHref? = scene.row(id, .href)
  if link != nil || scene.node(id).map({ $0.flags & SceneFlag.nativeContextMenu != 0 }) == true {
    return nil
  }
  return scene.row(id, .contextmenu)
}

func menuElementOrder(_ scene: Snapshot, _ id: UInt32) -> UIContextMenuConfiguration.ElementOrder {
  let opener: ExactSceneInvocation? = scene.row(id, .invocation)
  return menuElementOrder(holdMenu(scene, id)?.menu_order ?? opener?.menu_order)
}

private func materialMountTargetHook(_: some UIView, _ view: UIView) -> UIView { view }
private func boxEdgeContent(_ view: some UIView) -> UIView { view }

/// The menu's `aria-label`, which UIKit shows over its rows.
@MainActor
func menuTitle(_ scene: Snapshot, _ id: UInt32) -> String {
  let label: ExactSceneLabel? = scene.row(id, .label)
  return label == nil ? "" : scene.name(id).trimmingCharacters(in: .whitespacesAndNewlines)
}

func menuElementOrder(_ order: UInt32?) -> UIContextMenuConfiguration.ElementOrder {
  switch order {
  case 1: return .fixed
  case 2: return .priority
  default: return .automatic
  }
}

extension UIMenu {
  func titled(_ title: String) -> UIMenu {
    title == self.title ? self : UIMenu(title: title, children: children)
  }
}

// The title can change while the menu is closed, and UIKit asks a deferred menu only for its rows.
@MainActor
private func titleButtonMenu(_ host: SessionView?, _ control: UIControl?, _ button: UIButton) {
  guard let menu = button.menu,
    let title = buttonMenuTitle(host, control)
  else { return }
  let titled = menu.titled(title)
  if titled !== menu { button.menu = titled }
}

@MainActor
private func buttonMenuTitle(_ host: SessionView?, _ control: UIControl?) -> String? {
  guard let host, let control, let id = UInt32(exactly: control.tag), host.views[id] === control,
    let scene = host.snapshot, let target = menuTarget(scene, id)
  else { return nil }
  return menuTitle(scene, target)
}

/// Opens the menu of a button that an assistive technology presses. The build tool writes the
/// override that calls this, because a clip or a press that reads its event needs the same one.
@MainActor func opensButtonMenu(_ button: UIControl) -> Bool {
  guard #available(iOS 17.4, *), let cover = ControlMenuButton.of(button),
    cover.showsMenuAsPrimaryAction, button.isEnabled
  else { return false }
  CATransaction.begin()
  CATransaction.setCompletionBlock { [weak button, weak cover] in
    guard let button, let cover, ControlMenuButton.of(button) === cover, button.isEnabled else {
      return
    }
    cover.performPrimaryAction()
  }
  cover.place()
  CATransaction.commit()
  return true
}

extension SceneButton {
  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint
  ) -> UIContextMenuConfiguration? {
    titleButtonMenu(host, self, self)
    return super.contextMenuInteraction(interaction, configurationForMenuAtLocation: location)
  }
}

// UIKit grows a pull-down out of a UIButton and the glass around it. A bare button is a plain
// control, so a clear UIButton lies in it and takes its touches.
final class ControlMenuButton: UIButton {
  fileprivate static let key = unsafeBitCast(ControlMenuButton.self, to: UnsafeRawPointer.self)

  static func of(_ view: UIView) -> ControlMenuButton? {
    objc_getAssociatedObject(view, key) as? ControlMenuButton
  }

  weak var control: UIControl?
  weak var host: SessionView?

  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint
  ) -> UIContextMenuConfiguration? {
    titleButtonMenu(host, control, self)
    return super.contextMenuInteraction(interaction, configurationForMenuAtLocation: location)
  }

  // The control shows the press.
  init(_ control: UIControl, _ host: SessionView) {
    (self.control, self.host) = (control, host)
    super.init(frame: .zero)
    isAccessibilityElement = false
    autoresizingMask = [.flexibleWidth, .flexibleHeight]
    let down = UIAction { [weak control] _ in control?.sendActions(for: .touchDown) }
    addAction(down, for: [.touchDown, .touchDragEnter])
    let up = UIAction { [weak control] _ in control?.sendActions(for: .touchCancel) }
    addAction(up, for: [.touchUpOutside, .touchCancel, .touchDragExit])
    addTarget(self, action: #selector(tap), for: .touchUpInside)
    objc_setAssociatedObject(control, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  required init?(coder: NSCoder) { nil }

  /// A tap that opens no menu belongs to the control, which reads the touch from the event.
  @objc private func tap(_: UIButton, event: UIEvent?) {
    guard let control else { return }
    if showsMenuAsPrimaryAction { return control.sendActions(for: .touchCancel) }
    control.enumerateEventHandlers { action, target, events, _ in
      guard events.contains(.touchUpInside) else { return }
      if let action { control.sendAction(action) }
      if let target { control.sendAction(target.1, to: target.0, for: event) }
    }
  }

  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    guard let control, control.point(inside: convert(point, to: control), with: event)
    else { return false }
    place()
    return true
  }

  // A scroll can move the box without a scene revision. Resolve it at the touch.
  fileprivate func place() {
    guard showsMenuAsPrimaryAction, let host, let control, let mount = superview,
      let id = UInt32(exactly: control.tag), let target = menuTarget(host.snapshot, id)
    else { return }
    let frame = menuBox(host, target).map { mount.convert($0, from: host) } ?? mount.bounds
    if self.frame != frame { self.frame = frame }
  }

  fileprivate func remove() {
    removeFromSuperview()
    if let control {
      objc_setAssociatedObject(control, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }
}

/// A touch anywhere in a bare button, also on an icon or in its hit slop, opens its menu.
@MainActor
func menuHit(_ view: UIView, _ hit: UIView?) -> UIView? {
  guard let hit, view is UIControl else { return hit }
  ControlMenuButton.of(view)?.place()
  return ControlMenuButton.of(view) ?? hit
}

/// The menu that UIKit asked for last, and the choices it got.
@MainActor
final class OpenMenu {
  private static let key = unsafeBitCast(OpenMenu.self, to: UnsafeRawPointer.self)
  fileprivate static let submenu = "submenu."

  static func of(_ host: SessionView) -> OpenMenu? {
    objc_getAssociatedObject(host, key) as? OpenMenu
  }

  weak var interaction: UIContextMenuInteraction?
  private let read: (SessionView?) -> (String?, [UIMenuElement])
  private(set) var items: [UIMenuElement]

  convenience init(_ host: SessionView?, _ control: UIControl?, _ button: UIButton?) {
    self.init(host, button?.contextMenuInteraction, buttonMenuElements(host, control)) {
      [weak control] host in
      (buttonMenuTitle(host, control), buttonMenuElements(host, control))
    }
  }

  init(
    _ host: SessionView?, _ interaction: UIContextMenuInteraction?, _ items: [UIMenuElement],
    read: @escaping (SessionView?) -> (String?, [UIMenuElement])
  ) {
    self.interaction = interaction
    self.items = items
    self.read = read
    if let host {
      objc_setAssociatedObject(host, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  /// Replacing equal choices would restart UIKit's animation, so the shown menu stays unless a
  /// choice or the title changed. UIKit asks for the menu and for each submenu that is open.
  func refresh(_ host: SessionView?, _ shown: UIMenu) -> UIMenu {
    let (name, now) = read(host)
    if shown.identifier.rawValue.hasPrefix(Self.submenu) {
      let menu = openSubmenu(now, submenuRow(shown)) ?? shown.replacingChildren([])
      return sameMenuItems([menu], [shown]) ? shown : menu
    }
    let title = name ?? shown.title
    if title == shown.title && sameMenuItems(now, items) { return shown }
    items = now
    return UIMenu(title: title, children: now)
  }
}

@MainActor
func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {
  guard let control = view as? UIControl else { return }
  guard let node, let scene = host.snapshot, let target = menuTarget(scene, node.node) else {
    if let button = control as? SceneButton, button.menu != nil {
      button.showsMenuAsPrimaryAction = false
      button.menu = nil
      button.preferredMenuElementOrder = .automatic
    }
    ControlMenuButton.of(control)?.remove()
    return
  }
  let primary = holdMenu(scene, node.node) == nil
  if let button = control as? SceneButton {
    configure(button)
    guard primary, let part: ExactSceneDialogPart = scene.row(target, .dialogpart), part.part == 5
    else {
      ControlMenuButton.of(control)?.remove()
      return
    }
  }
  let button = ControlMenuButton.of(control) ?? ControlMenuButton(control, host)
  let mount = boxEdgeContent(materialMountTargetHook(host, control))
  if button.superview !== mount {
    button.frame = mount.bounds
    mount.addSubview(button)
  }
  configure(button)

  func configure(_ button: UIButton) {
    button.preferredMenuElementOrder = menuElementOrder(scene, node.node)
    button.showsMenuAsPrimaryAction = primary
    if button.menu != nil { return }
    let deferred = UIDeferredMenuElement.uncached {
      [weak host, weak control, weak button] complete in
      complete(OpenMenu(host, control, button).items)
    }
    button.menu = UIMenu(title: menuTitle(scene, target), children: [deferred])
  }
}

// UIKit calls back only while the menu is open.
@MainActor
func refreshButtonMenus(_ host: SessionView) {
  refreshLinkContent(host)
  guard let open = OpenMenu.of(host) else { return }
  open.interaction?.updateVisibleMenu { [weak host] in open.refresh(host, $0) }
}

/// The row that opens a submenu, by its identifier without the symbol, which can change.
private func submenuRow(_ menu: UIMenu) -> [Substring] {
  Array(menu.identifier.rawValue.split(separator: ".").prefix(3))
}

/// The submenu of a row among the rows of a menu and its sections.
private func openSubmenu(_ items: [UIMenuElement], _ row: [Substring]) -> UIMenu? {
  for case let menu as UIMenu in items {
    if submenuRow(menu) == row { return menu }
    if menu.options.contains(.displayInline), let found = openSubmenu(menu.children, row) {
      return found
    }
  }
  return nil
}

private func sameMenuItems(_ a: [UIMenuElement], _ b: [UIMenuElement]) -> Bool {
  a.count == b.count
    && zip(a, b).allSatisfy { a, b in
      if let a = a as? UIMenu, let b = b as? UIMenu {
        return a.identifier == b.identifier && a.title == b.title && a.options == b.options
          && a.accessibilityLabel == b.accessibilityLabel
          && sameMenuItems(a.children, b.children)
      }
      guard let a = a as? UIAction, let b = b as? UIAction else { return false }
      return a.identifier == b.identifier && a.accessibilityLabel == b.accessibilityLabel
        && (a.title, a.subtitle, a.attributes, a.state)
          == (b.title, b.subtitle, b.attributes, b.state)
    }
}

// Resolve the current node on opening because the view can be recycled.
@MainActor
func buttonMenuElements(_ host: SessionView?, _ button: UIControl?) -> [UIMenuElement] {
  guard let host, let button, let id = UInt32(exactly: button.tag), host.views[id] === button,
    let snapshot = host.snapshot, let opener = snapshot.node(id),
    let target = menuTarget(snapshot, id), let menu = snapshot.node(target)
  else { return [] }
  let opening = snapshot.header
  return menuElements(host, snapshot, menu, of: id) { [weak host, weak button] live in
    guard let host, let button, button.isEnabled, host.views[id] === button,
      live.header.session == opening.session, live.header.generation == opening.generation
    else { return false }
    return live.acceptsTarget(id, generation: opener.generation) && menuTarget(live, id) == target
  }
}

@MainActor
func menuItemLabels(_ snapshot: Snapshot, _ child: UInt32) -> (String, String?, String) {
  let name = menuTitle(snapshot, child)
  let labels = menuLabels(snapshot, child, fallback: name) { menuHidden(snapshot, $0) }
  return (labels.title, labels.subtitle, name)
}

/// A section's only text is the one its `aria-labelledby` names, which wins over `aria-label` and
/// can be hidden, as on the web.
@MainActor
private func sectionTitle(_ scene: Snapshot, _ section: UInt32) -> String {
  for id in scene.children(section) where scene.node(id)?.kind == SceneKind.text.rawValue {
    let text = scene.text(id).trimmingCharacters(in: .whitespacesAndNewlines)
    if !text.isEmpty { return text }
  }
  return menuTitle(scene, section)
}

@MainActor
func menuHidden(_ scene: Snapshot, _ id: UInt32) -> Bool {
  ((scene.row(id, .authored) as ExactSceneAuthored?)?.state ?? 0) & SceneState.displayNone != 0
}

/// The rows of a menu. No row starts a section, which has a title in a `role="group"`.
@MainActor
func menuRows(_ scene: Snapshot, _ parent: UInt32)
  -> [(row: UInt32?, parent: UInt32, title: String)]
{
  scene.children(parent).flatMap { child -> [(row: UInt32?, parent: UInt32, title: String)] in
    if menuHidden(scene, child) { return [] }
    switch scene.role(child) {
    case .separator: return [(nil, parent, "")]
    case .group:
      return [(nil, child, sectionTitle(scene, child))] + menuRows(scene, child)
        + [(nil, parent, "")]
    default: return [(child, parent, "")]
    }
  }
}

typealias MenuSelection =
  @MainActor (SessionView, @escaping @MainActor (SessionView) -> Void) -> Void

@MainActor
func menuElements(
  _ host: SessionView, _ snapshot: Snapshot, _ menu: ExactSceneNode, of opener: UInt32,
  allowsGroup: Bool = true, pop: MenuSelection? = nil,
  valid: @escaping @MainActor (Snapshot) -> Bool
) -> [UIMenuElement] {
  var sections: [(title: String, palette: Bool, submenu: Bool, items: [UIMenuElement])] = [
    ("", false, false, [])
  ]
  for (child, parent, title) in menuRows(snapshot, menu.node) {
    guard let child else {
      let group: ExactSceneAuthored? = snapshot.row(parent, .authored)
      let horizontal = (group?.state ?? 0) & SceneState.horizontalGroup != 0
      let radios =
        horizontal
        && snapshot.children(parent).allSatisfy {
          menuHidden(snapshot, $0) || snapshot.role($0) == .menuitemradio
            || snapshot.node($0)?.kind == SceneKind.text.rawValue
        }
      let commands =
        horizontal && !menuTitle(snapshot, parent).isEmpty
        && snapshot.children(parent).allSatisfy {
          menuHidden(snapshot, $0)
            || (snapshot.role($0) != .menuitemradio && snapshot.role($0) != .menuitemcheckbox)
        }
      sections.append((title, radios, commands, []))
      continue
    }
    func menuState(_ scene: Snapshot) -> UInt32 {
      let role: ExactSceneAuthored? = scene.row(child, .authored)
      return (role?.state ?? 0) & (SceneState.displayNone | SceneState.checked)
    }
    let state = menuState(snapshot)
    guard let row = snapshot.node(child),
      let part: ExactSceneDialogPart = snapshot.row(child, .dialogpart),
      part.owner == menu.node, part.part == 4 || part.part == 6,
      part.preferred == 0 || (snapshot.row(opener, .href) as ExactSceneHref?) == nil
    else { continue }
    let inert = row.flags | menu.flags | (snapshot.node(parent)?.flags ?? 0)
    let enabled =
      row.flags & SceneFlag.disabled == 0 && inert & SceneFlag.authoredInert == 0
      && (pop != nil
        || valid(snapshot) && snapshot.acceptsTarget(child, generation: row.generation))
    let (title, subtitle, name) = menuItemLabels(snapshot, child)
    let (symbol, image, alt) = menuSymbol(host, snapshot, child, render: true)
    let key = "\(child).\(row.generation).\(symbol ?? "")"
    let current: @MainActor (Snapshot) -> Bool = { [weak host] live in
      guard let host, let owner: ExactSceneDialogPart = live.row(child, .dialogpart),
        owner.owner == menu.node, owner.part == part.part, owner.style == part.style,
        live.node(menu.node)?.generation == menu.generation,
        live.parent(child) == Int64(parent),
        parent == menu.node
          || live.parent(parent) == Int64(menu.node) && !menuHidden(live, parent),
        live.acceptsTarget(child, generation: row.generation),
        let node = live.node(child), node.flags & SceneFlag.disabled == 0
      else { return false }
      // A second tap may arrive on the action UIKit received before the last update.
      return (part.part == 6 ? !menuHidden(live, child) : menuState(live) == state)
        && menuItemLabels(live, child) == (title, subtitle, name)
        && menuSymbol(host, live, child, render: false).key == symbol
    }
    let binding: ExactSceneInvocation? = snapshot.row(child, .invocation)
    let opensDialog = binding?.command == 1
    let dialog = binding.flatMap { snapshot.node($0.target)?.generation }
    var submenu: [UIMenuElement] = []
    if let binding, !opensDialog {
      guard allowsGroup, binding.command == 6, let inner = snapshot.node(binding.target)
      else { continue }
      let owner = snapshot.parent(menu.node)
      let groupOwner = snapshot.parent(inner.node)
      if enabled {
        submenu = menuElements(host, snapshot, inner, of: opener, allowsGroup: false, pop: pop) {
          live in
          valid(live) && current(live) && live.parent(menu.node) == owner
            && live.parent(inner.node) == groupOwner && menuTarget(live, child) == inner.node
        }
      }
    }
    if !submenu.isEmpty {
      let group = UIMenu(
        title: name.isEmpty ? title : name, image: image,
        identifier: UIMenu.Identifier(OpenMenu.submenu + key), children: submenu)
      if !alt.isEmpty {
        preferMenuImage(group)
        if name.isEmpty { group.accessibilityLabel = menuName(alt, title) }
      }
      sections[sections.count - 1].items.append(group)
      continue
    }
    // UIKit shows no row for a submenu without choices, so a disabled one stands for it.
    let acts = binding == nil || opensDialog
    var attributes: UIMenuElement.Attributes = enabled && acts ? [] : .disabled
    if part.part == 6 { attributes.insert(.keepsMenuPresented) }
    if part.style == 2 { attributes.insert(.destructive) }
    let checked = state & SceneState.checked != 0
    @MainActor func deliver(_ host: SessionView) {
      guard let live = host.snapshot, valid(live), current(live),
        let target = live.nativeTarget(child)
      else { return }
      let now: ExactSceneInvocation? = live.row(child, .invocation)
      guard now?.command == binding?.command, now?.target == binding?.target,
        now.flatMap({ live.node($0.target)?.generation }) == dialog
      else { return }
      #if ALERTS
        if opensDialog && host.dialogues.activate(child, from: opener) { return }
      #endif
      rememberPickerMenu(host, child, opener)
      host.nativeInput(target, .activate)
    }
    let action = UIAction(
      title: title, subtitle: acts ? subtitle : nil, image: image,
      identifier: UIAction.Identifier(key),
      attributes: attributes, state: checked ? .on : .off
    ) {
      [weak host] _ in
      guard enabled, acts, let host else { return }
      if let pop { return pop(host, deliver) }
      deliver(host)
    }
    if !alt.isEmpty { preferMenuImage(action) }
    if !name.isEmpty {
      action.accessibilityLabel = name
    } else if !alt.isEmpty {
      action.accessibilityLabel = menuName(alt, title, action.subtitle)
    }
    sections[sections.count - 1].items.append(action)
  }
  let nonEmpty = sections.filter { !$0.items.isEmpty }.map { section in
    var options: UIMenu.Options = section.submenu ? [] : .displayInline
    if #available(iOS 17, *), section.palette, section.items.count >= 2,
      section.items.allSatisfy({ $0 is UIAction && $0.image != nil && !$0.title.isEmpty })
    {
      options.formUnion([.displayAsPalette, .singleSelection])
    }
    return (title: section.title, items: section.items, options: options)
  }
  if nonEmpty.count == 1 && nonEmpty[0].title.isEmpty && nonEmpty[0].options == .displayInline {
    return nonEmpty[0].items
  }
  return nonEmpty.enumerated().map { index, section in
    UIMenu(
      title: section.title, identifier: UIMenu.Identifier("\(menu.node).\(index)"),
      options: section.options, children: section.items)
  }
}

@inline(__always) private func rememberPickerMenu<T>(_: T, _: UInt32, _: UInt32) {}

@MainActor private func refreshLinkContent(_: some UIView) {}

@MainActor private func menuBox(_: some UIView, _: UInt32) -> CGRect? { nil }
