import UIKit

func menuTarget(_ scene: Snapshot?, _ id: UInt32) -> UInt32? {
  // Ordinary panels use the same toggle command.
  guard let scene, let binding: ExactSceneInvocation = scene.row(id, .invocation),
    binding.command == 6, scene.role(binding.target) == .menu
  else { return nil }
  return binding.target
}

private func materialMountTargetHook(_: some UIView, _ view: UIView) -> UIView { view }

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
  guard button.showsMenuAsPrimaryAction, let menu = button.menu,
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
  fileprivate static let token = NSObject()
  fileprivate static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  static func of(_ view: UIView) -> ControlMenuButton? {
    objc_getAssociatedObject(view, key) as? ControlMenuButton
  }

  private weak var control: UIControl?
  private weak var host: SessionView?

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
    addAction(up, for: [.touchUpInside, .touchUpOutside, .touchCancel, .touchDragExit])
    objc_setAssociatedObject(control, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  required init?(coder: NSCoder) { nil }

  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    control.map { $0.point(inside: convert(point, to: $0), with: event) } ?? false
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
  return ControlMenuButton.of(view) ?? hit
}

/// The menu that UIKit asked for last, and the choices it got.
@MainActor
final class OpenMenu {
  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  static func of(_ host: SessionView) -> OpenMenu? {
    objc_getAssociatedObject(host, key) as? OpenMenu
  }

  private weak var control: UIControl?
  fileprivate private(set) weak var button: UIButton?
  private(set) var items: [UIMenuElement]

  init(_ host: SessionView?, _ control: UIControl?, _ button: UIButton?) {
    (self.control, self.button) = (control, button)
    items = buttonMenuElements(host, control)
    if let host {
      objc_setAssociatedObject(host, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  /// Replacing equal choices would restart UIKit's animation, so the shown menu stays unless a
  /// choice or the title changed.
  func refresh(_ host: SessionView?, _ shown: UIMenu) -> UIMenu {
    let now = buttonMenuElements(host, control)
    let title = buttonMenuTitle(host, control) ?? shown.title
    if title == shown.title && sameMenuItems(now, items) { return shown }
    items = now
    return UIMenu(title: title, children: now)
  }
}

@MainActor
func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {
  guard let control = view as? UIControl else { return }
  guard let node, let scene = host.snapshot, let target = menuTarget(scene, node.node),
    let opener: ExactSceneInvocation = scene.row(node.node, .invocation)
  else {
    if let button = control as? SceneButton, button.showsMenuAsPrimaryAction {
      button.showsMenuAsPrimaryAction = false
      button.menu = nil
      button.preferredMenuElementOrder = .automatic
    }
    ControlMenuButton.of(control)?.remove()
    return
  }
  let button =
    control as? SceneButton ?? ControlMenuButton.of(control) ?? ControlMenuButton(control, host)
  if button !== control {
    let mount = materialMountTargetHook(host, control)
    if button.superview !== mount {
      button.frame = mount.bounds
      mount.addSubview(button)
    }
  }
  button.preferredMenuElementOrder = menuElementOrder(opener.menu_order)
  if button.showsMenuAsPrimaryAction { return }
  let deferred = UIDeferredMenuElement.uncached {
    [weak host, weak control, weak button] complete in
    complete(OpenMenu(host, control, button).items)
  }
  button.menu = UIMenu(title: menuTitle(scene, target), children: [deferred])
  button.showsMenuAsPrimaryAction = true
}

// UIKit calls back only while the menu is open.
@MainActor
func refreshButtonMenus(_ host: SessionView) {
  guard let open = OpenMenu.of(host) else { return }
  open.button?.contextMenuInteraction?.updateVisibleMenu { [weak host] in open.refresh(host, $0) }
}

private func sameMenuItems(_ a: [UIMenuElement], _ b: [UIMenuElement]) -> Bool {
  a.count == b.count
    && zip(a, b).allSatisfy { a, b in
      if let a = a as? UIMenu, let b = b as? UIMenu {
        return a.title == b.title && sameMenuItems(a.children, b.children)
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
  return menuElements(host, snapshot, menu, allowsGroup: false) { [weak host, weak button] live in
    guard let host, let button, button.isEnabled, host.views[id] === button,
      live.header.session == opening.session, live.header.generation == opening.generation
    else { return false }
    return live.acceptsTarget(id, generation: opener.generation) && menuTarget(live, id) == target
  }
}

@MainActor
private func menuItemLabels(_ snapshot: Snapshot, _ child: UInt32) -> (String, String?, String) {
  let name = menuTitle(snapshot, child)
  var first: String?
  for id in snapshot.children(child) {
    guard let node = snapshot.node(id), node.kind == SceneKind.text.rawValue,
      !menuHidden(snapshot, id)
    else { continue }
    let value = snapshot.text(id).trimmingCharacters(in: .whitespacesAndNewlines)
    if value.isEmpty { continue }
    if let first { return (first, value, name) }
    first = value
  }
  return (first ?? name, nil, name)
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
private func menuHidden(_ scene: Snapshot, _ id: UInt32) -> Bool {
  ((scene.row(id, .authored) as ExactSceneAuthored?)?.state ?? 0) & SceneState.displayNone != 0
}

/// The rows of a menu. No row starts a section, which has a title in a `role="group"`.
@MainActor
private func menuRows(_ scene: Snapshot, _ parent: UInt32)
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
  _ host: SessionView, _ snapshot: Snapshot, _ menu: ExactSceneNode,
  allowsGroup: Bool = true, pop: MenuSelection? = nil,
  valid: @escaping @MainActor (Snapshot) -> Bool
) -> [UIMenuElement] {
  var sections: [(title: String, items: [UIMenuElement])] = [("", [])]
  for (child, parent, title) in menuRows(snapshot, menu.node) {
    guard let child else {
      sections.append((title, []))
      continue
    }
    func menuState(_ scene: Snapshot) -> UInt32 {
      let role: ExactSceneAuthored? = scene.row(child, .authored)
      return (role?.state ?? 0) & (SceneState.displayNone | SceneState.checked)
    }
    let state = menuState(snapshot)
    guard let row = snapshot.node(child),
      let part: ExactSceneDialogPart = snapshot.row(child, .dialogpart),
      part.owner == menu.node, part.part == 4
    else { continue }
    let inert = row.flags | menu.flags | (snapshot.node(parent)?.flags ?? 0)
    let enabled =
      row.flags & SceneFlag.disabled == 0 && inert & SceneFlag.authoredInert == 0
      && (pop != nil
        || valid(snapshot) && snapshot.acceptsTarget(child, generation: row.generation))
    let (title, subtitle, name) = menuItemLabels(snapshot, child)
    let (symbol, image) = menuSymbol(host, snapshot, child, render: true)
    let current: @MainActor (Snapshot) -> Bool = { [weak host] live in
      guard let host, let owner: ExactSceneDialogPart = live.row(child, .dialogpart),
        owner.owner == menu.node, owner.part == 4, owner.style == part.style,
        live.node(menu.node)?.generation == menu.generation,
        live.parent(child) == Int64(parent),
        parent == menu.node
          || live.parent(parent) == Int64(menu.node) && !menuHidden(live, parent),
        live.acceptsTarget(child, generation: row.generation),
        let node = live.node(child), node.flags & SceneFlag.disabled == 0
      else { return false }
      return menuState(live) == state
        && menuItemLabels(live, child) == (title, subtitle, name)
        && menuSymbol(host, live, child, render: false).key == symbol
    }
    if let binding: ExactSceneInvocation = snapshot.row(child, .invocation) {
      guard allowsGroup, binding.command == 6, let inner = snapshot.node(binding.target)
      else { continue }
      // A link nests its group. A bar can own sibling popovers in the same visit.
      let owner = snapshot.parent(menu.node)
      let groupOwner = snapshot.parent(inner.node)
      guard groupOwner == Int64(menu.node) || (owner >= 0 && groupOwner == owner)
      else { continue }
      let items =
        enabled
        ? menuElements(host, snapshot, inner, allowsGroup: false, pop: pop) { live in
          valid(live) && current(live) && live.parent(menu.node) == owner
            && live.parent(inner.node) == groupOwner && menuTarget(live, child) == inner.node
        } : []
      sections[sections.count - 1].items.append(
        UIMenu(title: name.isEmpty ? title : name, image: image, children: items))
      continue
    }
    var attributes: UIMenuElement.Attributes = enabled ? [] : .disabled
    if part.style == 2 { attributes.insert(.destructive) }
    let checked = state & SceneState.checked != 0
    @MainActor func deliver(_ host: SessionView) {
      guard let live = host.snapshot, valid(live), current(live),
        live.row(child, .invocation) as ExactSceneInvocation? == nil,
        let target = live.nativeTarget(child)
      else { return }
      host.nativeInput(target, .activate)
    }
    let action = UIAction(
      title: title, subtitle: subtitle, image: image,
      identifier: UIAction.Identifier("\(child).\(row.generation).\(symbol ?? "")"),
      attributes: attributes, state: checked ? .on : .off
    ) {
      [weak host] _ in
      guard enabled, let host else { return }
      if let pop { return pop(host, deliver) }
      deliver(host)
    }
    if !name.isEmpty { action.accessibilityLabel = name }
    sections[sections.count - 1].items.append(action)
  }
  let nonEmpty = sections.filter { !$0.items.isEmpty }
  if nonEmpty.count <= 1 && nonEmpty.first?.title.isEmpty != false {
    return nonEmpty.first?.items ?? []
  }
  return nonEmpty.map { UIMenu(title: $0.title, options: .displayInline, children: $0.items) }
}
