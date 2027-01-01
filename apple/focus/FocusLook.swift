import UIKit

// Stay inside the control to inherit its tint and appearance even when the line
// has to sit outside a clipping mask.
private final class FocusRing: UIView {
  weak var host: SessionView?
  let line = CAShapeLayer()
  var outside: CALayer?
  var followsTint = false

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if let host, let control = superview, let id = UInt32(exactly: control.tag),
      traitCollection.hasDifferentColorAppearance(comparedTo: previous)
    {
      refreshEnteredHover(host, id)
    }
  }

  override func tintColorDidChange() {
    super.tintColorDidChange()
    if followsTint { setInk(tintColor.cgColor) }
  }

  func setInk(_ colour: CGColor) {
    line.borderColor = colour
    line.strokeColor = colour
  }

  func place(_ control: UIControl, _ siblings: inout [CALayer]) {
    let box = control.layer
    if box.masksToBounds || box.mask != nil, let parent = box.superlayer {
      let carrier = outside ?? CALayer()
      outside = carrier
      suppressLayerActions(carrier)
      carrier.bounds = box.bounds
      carrier.anchorPoint = box.anchorPoint
      carrier.position = box.position
      carrier.transform = box.transform
      carrier.zPosition = box.zPosition
      carrier.opacity = box.opacity
      parent.insertSublayer(carrier, above: box)
      carrier.addSublayer(line)
      siblings.append(carrier)
    } else {
      outside?.removeFromSuperlayer()
      outside = nil
      layer.addSublayer(line)
    }
  }
}

// Only the control with keyboard paint observes the next touch. A tap anywhere in
// the window ends the indication even if UIKit keeps the same focused item.
@MainActor private final class KeyboardLook: UIGestureRecognizer {
  static let key = unsafeBitCast(KeyboardLook.self, to: UnsafeRawPointer.self)
  weak var host: SessionView?
  weak var control: UIControl?
  let stop: FocusStop
  var pressed: UInt32 = 0
  private var ring: FocusRing?

  init?(_ host: SessionView, _ control: UIControl, _ stop: FocusStop) {
    guard let window = control.window else { return nil }
    self.host = host
    self.control = control
    self.stop = stop
    super.init(target: nil, action: nil)
    name = "exact.focus"
    cancelsTouchesInView = false
    delaysTouchesEnded = false
    window.addGestureRecognizer(self)
    NotificationCenter.default.addObserver(
      self, selector: #selector(clear), name: UIWindow.didResignKeyNotification, object: window)
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    state = .failed
    clear()
  }

  @objc func clear() {
    NotificationCenter.default.removeObserver(self)
    view?.removeGestureRecognizer(self)
    ring?.host = nil
    ring?.outside?.removeFromSuperlayer()
    ring?.removeFromSuperview()
    guard let host, host.keyboardLook === self else { return }
    host.keyboardLook = nil
    if let control, host.views[stop.id] === control {
      let kept = host.snapshot?.controlStop(stop.id) == stop
      drawHover(host, control, kept && hoverTracking(host, control, nil).entered)
      if !kept { restoreFocusEffect(control) }
    }
  }

  func outline(
    _ host: SessionView, _ control: UIControl, _ row: ExactSceneFocusFeedback,
    _ siblings: inout [CALayer]
  ) {
    guard row.outline_width > 0 || row.bg_light != row.bg_dark || ring != nil else { return }
    let ring = ring ?? FocusRing()
    if self.ring == nil {
      self.ring = ring
      suppressLayerActions(ring.line)
      ring.isUserInteractionEnabled = false
      ring.accessibilityElementsHidden = true
      control.addSubview(ring)
      ring.host = host
    }
    let line = ring.line
    guard row.outline_width > 0 else {
      ring.outside?.removeFromSuperlayer()
      line.removeFromSuperlayer()
      return
    }
    let width = CGFloat(row.outline_width)
    let inset = -width - CGFloat(row.outline_offset)
    ring.frame = control.bounds
    ring.place(control, &siblings)
    line.frame = control.bounds.insetBy(dx: inset, dy: inset)
    let face = host.layers[stop.id] ?? control.layer
    let radius = face.cornerRadius
    line.cornerRadius = radius > 0 ? max(0, radius - inset) : 0
    line.maskedCorners = face.maskedCorners
    line.cornerCurve = face.cornerCurve
    line.borderWidth = width
    line.path = nil
    if radius == 0, let paint: ExactScenePaint = host.snapshot?.row(stop.id, .paint) {
      let radii = paintRadii(paint)
      let fit = radiusScale(radii, control.bounds.width, control.bounds.height)
      let centre = inset + width / 2
      func expand(_ r: CGFloat) -> CGFloat { r > 0 ? max(0, r * fit - centre) : 0 }
      let box = line.bounds.insetBy(dx: width / 2, dy: width / 2)
      line.path = roundedBoxPath(
        box.minX, box.minY, box.width, box.height,
        radii.map { (expand($0.0), expand($0.1)) })
      line.fillColor = nil
      line.borderWidth = 0
      line.lineWidth = width
    }
    ring.followsTint = row.outline == 3
    ring.setInk(
      ring.followsTint
        ? control.tintColor.cgColor
        : host.packedColour(row.outline_light, row.outline_dark, in: control.traitCollection)
          .cgColor)
  }
}

extension SessionView {
  fileprivate var keyboardLook: KeyboardLook? {
    get { objc_getAssociatedObject(self, KeyboardLook.key) as? KeyboardLook }
    set {
      objc_setAssociatedObject(self, KeyboardLook.key, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  func updateKeyboardLook(_ next: (any UIFocusItem)?, heading: UIFocusHeading) {
    if let look = keyboardLook, look.control !== next { look.clear() }
    // A focus command or recovery has no heading. Grid commands mark their move explicitly.
    if !heading.isEmpty, next != nil { showKeyboardLook(self) }
  }
}

@MainActor func showKeyboardLook(_ host: SessionView) {
  guard let scene = host.snapshot, let stop = host.focusedControl(scene),
    let control = host.focusView(stop, scene), focusFeedback(scene, stop.id) != nil
  else { return }
  if host.keyboardLook?.stop != stop || host.keyboardLook?.control !== control {
    host.keyboardLook?.clear()
    host.keyboardLook = KeyboardLook(host, control, stop)
  }
  drawHover(host, control, hoverTracking(host, control, nil).entered)
}

@MainActor func refreshKeyboardLook(_ host: SessionView, _ frames: Set<UInt32>) {
  guard let look = host.keyboardLook else { return }
  guard let scene = host.snapshot, let control = look.control,
    host.focusedControl(scene) == look.stop, host.focusView(look.stop, scene) === control
  else { return look.clear() }
  if frames.contains(look.stop.id) {
    drawHover(host, control, hoverTracking(host, control, nil).entered)
  }
}

// The old view and paint layer are still indexed together before row recycling.
@MainActor func retireKeyboardLook(_ host: SessionView, _ scene: Snapshot) {
  if let look = host.keyboardLook, scene.controlStop(look.stop.id) != look.stop { look.clear() }
}

@MainActor func bindFocusEffect(_ host: SessionView, _ view: UIView, _ id: UInt32) {
  guard let control = view as? UIControl, let scene = host.snapshot else { return }
  if let look = host.keyboardLook, look.control === view, scene.controlStop(id) != look.stop {
    look.clear()
    clearHoverPaint(view.layer)
  }
  let key = KeyboardLook.key
  if let row = focusFeedback(scene, id), row.outline != 0 {
    if let effect = control.focusEffect {
      objc_setAssociatedObject(control, key, effect, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      control.focusEffect = nil
    }
  } else {
    restoreFocusEffect(control)
  }
}

@MainActor private func restoreFocusEffect(_ control: UIControl) {
  let key = KeyboardLook.key
  if let saved = objc_getAssociatedObject(control, key) as? UIFocusEffect {
    control.focusEffect = saved
    objc_setAssociatedObject(control, key, nil, .OBJC_ASSOCIATION_ASSIGN)
  }
}

@MainActor func keyboardPress(_ host: SessionView, _ view: UIView, _ press: UInt32?) -> UInt32? {
  guard let look = host.keyboardLook, look.control === view else { return nil }
  if let press { look.pressed = press }
  return look.pressed
}

@MainActor func applyKeyboardLook(
  _ host: SessionView, _ view: UIView, _ id: UInt32, _ row: inout ExactSceneHoverFeedback?,
  _ siblings: inout [CALayer]
) {
  var flags: UInt32 = 0
  var paint = row ?? ExactSceneHoverFeedback()
  if let look = host.keyboardLook, let control = look.control, control === view,
    let scene = host.snapshot, scene.controlStop(id) == look.stop,
    let focus = focusFeedback(scene, id, &paint)
  {
    flags = focus.flags
    if flags != 0 { row = paint }
    look.outline(host, control, focus, &siblings)
  }
  #if UNIFORM
    UniformPages.of(host)?.state(.keyed, id, flags != 0, scales: flags & 2 != 0)
  #endif
}
