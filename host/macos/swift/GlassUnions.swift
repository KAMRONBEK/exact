/// The glass that sibling buttons with one `-exact-glass-union` name share (LLP 1053.000.000 D7).
/// It lies behind the first of them, as a lone button's glass lies behind its title.
private final class MacGlassUnionView: NSView {
  let glass = MacMaterialView(frame: .zero)
  private(set) var shape = CGRect.null
  override var isFlipped: Bool { true }

  init() {
    super.init(frame: .zero)
    wantsLayer = true
    animations = [#keyPath(glassFrame): CABasicAnimation()]
    var content: NSView = glass
    if #available(macOS 26.0, *) {
      // A `glassGroup` around the buttons draws its glass above its other content. A container of
      // its own keeps this glass behind the titles.
      let container = NSGlassEffectContainerView()
      container.contentView = glass
      content = container
    }
    content.autoresizingMask = [.width, .height]
    addSubview(content)
  }
  required init?(coder: NSCoder) { nil }

  override func hitTest(_ point: NSPoint) -> NSView? { nil }

  override func layout() {
    super.layout()
    if let content = subviews.first, content.frame != bounds { content.frame = bounds }
  }

  // Animating frame directly moves only the backing layer. AppKit resizes the glass inside
  // its container at once. Give layout each intermediate frame so the effect follows it.
  @objc dynamic var glassFrame: CGRect {
    get { frame }
    set { frame = newValue }
  }

  private var canAnimate: Bool {
    guard let window, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
      return false
    }
    // AppKit suspends the animator while the display sleeps.
    let key = NSDeviceDescriptionKey("NSScreenNumber")
    let display = window.screen?.deviceDescription[key] as? CGDirectDisplayID
    return CGDisplayIsAsleep(display ?? CGMainDisplayID()) == 0
  }

  /// A button that comes or goes changes the shape in one move. Layout changes it at once, as it
  /// does the buttons.
  /// An update that keeps the shape, such as a button that becomes enabled, lets a move finish.
  func cover(_ rect: CGRect, moving: Bool) {
    guard shape != rect else { return }
    let animate = moving && !shape.isNull && canAnimate
    let interrupted = !shape.isNull && frame != shape
    shape = rect
    if !animate {
      frame = rect
      // Cancel an earlier move so its remaining frames cannot undo this layout.
      if !interrupted { return }
    }
    NSAnimationContext.runAnimationGroup { context in
      context.duration = animate ? 0.3 : 0
      context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
      animator().glassFrame = rect
    }
  }
}

@MainActor private final class MacGlassUnions {
  /// Buttons join only their siblings, so each row of a list can use the same name.
  struct Key: Hashable {
    let parent: Int64
    let name: String
  }
  @MainActor struct Union {
    let view = MacGlassUnionView()
    var first: UInt32
  }
  var unions: [Key: Union] = [:]
  var keys: [UInt32: Key] = [:]

  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  static func on(_ host: SessionView) -> MacGlassUnions? {
    objc_getAssociatedObject(host, key) as? MacGlassUnions
  }
  static func make(on host: SessionView) -> MacGlassUnions {
    if let unions = on(host) { return unions }
    let unions = MacGlassUnions()
    objc_setAssociatedObject(host, key, unions, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return unions
  }

  static func close(on host: SessionView) {
    guard let state = on(host) else { return }
    for union in state.unions.values { union.view.removeFromSuperview() }
    objc_setAssociatedObject(host, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  /// The union that the scene gives a button. Only `glass` and `clear-glass` can join.
  static func key(_ scene: Snapshot, _ id: UInt32) -> Key? {
    let name = glassUnionName(scene, id)
    guard !name.isEmpty, let face: ExactSceneButtonFace = scene.row(id, .buttonface),
      case .glass(_, false)? = macButtonBackdrop(face)
    else { return nil }
    return Key(parent: scene.parent(id), name: name)
  }

  func settle(_ host: SessionView, _ scene: Snapshot, _ changed: Set<UInt32>) {
    var (dirty, moved) = (Set<Key>(), Set<Key>())
    for id in changed.union(keys.keys.filter { host.views[$0] == nil }) {
      let old = keys[id]
      let new = host.views[id] == nil ? nil : MacGlassUnions.key(scene, id)
      dirty.formUnion([old, new].compactMap { $0 })
      guard old != new else { continue }
      moved.formUnion([old, new].compactMap { $0 })
      keys[id] = new
      if let box = host.views[id] as? SceneBoxView {
        applyAppMaterialOnBox(box, id, scene, host, closed: false)
      }
    }
    for key in dirty { place(key, host, scene, moving: moved.contains(key)) }
  }

  private func place(_ key: Key, _ host: SessionView, _ scene: Snapshot, moving: Bool) {
    let order = UInt32(exactly: key.parent).map { scene.children($0) } ?? scene.all
    let ids = order.filter { keys[$0] == key }
    guard let first = ids.first, let button = host.views[first], let container = button.superview
    else {
      unions.removeValue(forKey: key)?.view.removeFromSuperview()
      return
    }
    var union = unions[key] ?? Union(first: first)
    union.first = first
    unions[key] = union
    let view = union.view
    let siblings = container.subviews
    let at = siblings.firstIndex { $0 === button } ?? 0
    if at == 0 || siblings[at - 1] !== view {
      container.addSubview(view, positioned: .below, relativeTo: button)
    }
    view.layer?.zPosition = button.layer?.zPosition ?? 0
    let shape = ids.compactMap { host.views[$0] }
      .filter { !$0.isHidden && $0.frame.size != .zero }
      .reduce(CGRect.null) { $0.union($1.frame) }
    view.isHidden = shape.isNull
    if !shape.isNull { view.cover(shape, moving: moving) }
    guard let face: ExactSceneButtonFace = scene.row(first, .buttonface),
      let material = macButtonBackdrop(face)
    else { return }
    let active = ids.contains {
      (host.views[$0] as? SceneBoxView).map { $0.isPressable && !$0.isDisabled } ?? false
    }
    let fixed = (face.flags & (1 << 5)) != 0
    view.glass.configure(
      material, tinted: false, tintLight: 0, tintDark: 0, interactive: 0,
      radius: fixed ? CGFloat(face.corner_radius) : 0, capsule: !fixed, active: active)
  }
}

@MainActor func settleMacGlassUnions(
  _ host: SessionView, _ revision: Revision, _ scene: Snapshot, _ touched: Set<UInt32>,
  _ placed: [UInt32]
) {
  let changed = touched.union(placed).union(glassUnionChanges(revision))
  let unions = MacGlassUnions.on(host)
  guard unions != nil || changed.contains(where: { MacGlassUnions.key(scene, $0) != nil })
  else { return }
  (unions ?? .make(on: host)).settle(host, scene, changed)
}

@MainActor func closeMacGlassUnions(_ host: SessionView) { MacGlassUnions.close(on: host) }

/// Whether a button leaves its glass to a union.
@MainActor func macSharesGlass(_ scene: Snapshot, _ id: UInt32) -> Bool {
  MacGlassUnions.key(scene, id) != nil
}

/// The glass that lies just behind a button, when the button is the first of its union.
@MainActor func macGlassUnion(_ host: SessionView, before id: UInt32) -> NSView? {
  guard let unions = MacGlassUnions.on(host), let key = unions.keys[id],
    let union = unions.unions[key], union.first == id
  else { return nil }
  return union.view
}
