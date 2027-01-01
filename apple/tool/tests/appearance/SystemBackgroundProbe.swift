extension Snapshot {
  var raw: Int { 0 }
  func subtree(_ ids: [UInt32]) -> [UInt32] { ids }
  func font(_: UInt32) -> Float? { nil }
  func displayNone(_: UInt32) -> Bool { false }
  func text(_ id: UInt32) -> String { id == 17 ? "" : "A" }
}

typealias SceneButtonBase = UIButton
typealias PlatformLabel = UILabel
typealias PlainTypographyLabel = UILabel
let inlinePillKey = NSAttributedString.Key("ExactInlinePill")
typealias Revision = Snapshot
func exact_revision_platform_paint(
  _: Int, _: UnsafeMutableRawPointer, _: (UnsafeMutableRawPointer?, UInt32) -> Void
) {}
func stringBytes(_ read: (Int) -> String) -> String { read(0) }
func exact_snapshot_platform_paint(_: Int, _ node: UInt32, _ ink: Bool, _: Int) -> String {
  if !ink && node == 16 { return "named:word" }
  if ink && node == 15 { return "named:subtitle" }
  if ink && node == 14 { return "named:button" }
  if !ink && (node == 11 || node == 17) { return "named:background" }
  if ink && node == 12 { return "tintColor" }
  return ink && (9...11).contains(node) ? "named:dot" : ""
}

func backdropColour(_ name: String) -> UIColor? {
  if name == "named:word" { return UIColor { $0.userInterfaceStyle == .dark ? .red : .blue } }
  if name == "named:subtitle" { return .red }
  return UIColor { $0.accessibilityContrast == .high ? .green : .blue }
}

extension SessionView {
  var needsAppearanceRefresh: Bool {
    get { false }
    set {}
  }
  var session: UnsafeMutableRawPointer? { nil }
  func take() {}
  func platformFont(_: UInt32) -> UIFont { .systemFont(ofSize: 16) }
  func controlFace(_ id: UInt32) { buttonFace(id) }
  func applyLabel(_: UILabel, _: UInt32) {}
  func glyphTextFace(_ id: UInt32) { syncGlyphTextFace(id) }
  func bringTier2OverlayToFront() {}
}

extension GlyphTextView {
  var wordBackground: UInt32? { highlights.first?.light }

  func platformInks() -> ([Int], UInt32) {
    (SystemBackground.rgba(inkColor), inlineInks[0].light)
  }

  func colours(_ dark: Bool) -> (UIColor, UIColor) {
    let fill = highlights[0]
    let ink = inlineInks[0]
    return (Self.rgba(dark ? fill.dark : fill.light), Self.rgba(dark ? ink.dark : ink.light))
  }
}

extension UIBarButtonItem {
  var colours: (UIColor, UIColor) {
    let face = (objc_getAssociatedObject(self, BarBadge.key) as! BarBadge).face
    return (face.fill, face.ink)
  }
}

func exact_snapshot_side_text(_: Int, _: UInt32, _: UInt64, _: Int) -> String { "" }
func exact_session_font_ref(_: UnsafeMutableRawPointer, _: UInt32, _: UInt32) -> UnsafeRawPointer? {
  nil
}
func exact_session_tier2_invalidate_env(_: UnsafeMutableRawPointer) {}

func systemBackground(_ light: UInt32, _ dark: UInt32) -> UIColor? {
  switch (light, dark) {
  case (0xff38_3cff, 0xff42_45ff): return .systemRed
  case (0x3c3c_4399, 0xebeb_f599): return .secondaryLabel
  default: return nil
  }
}

@main @MainActor struct SystemBackground {
  static func rgba(_ colour: UIColor) -> [Int] {
    var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
    precondition(colour.getRed(&r, green: &g, blue: &b, alpha: &a))
    return [r, g, b, a].map { Int(($0 * 255).rounded()) }
  }

  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let scene = host.snapshot!
    let red: (UInt32, UInt32) = (0xff38_3cff, 0xff42_45ff)
    // A box takes the paint directly, or a layer of its own with a border.
    let rows: [(UInt32, (UInt32, UInt32), Float)] = [
      (1, red, 0), (2, red, 2), (3, (0x3c3c_4399, 0xebeb_f599), 0),
      (4, (0xff38_3cff, 0xff42_46ff), 0),
    ]
    for (id, (light, dark), border) in rows {
      let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 120, height: 40))
      (box.host, box.tag) = (host, Int(id))
      host.views[id] = box
      host.addSubview(box)
      var node = ExactSceneNode()
      (node.node, node.width, node.height) = (id, 120, 40)
      scene.nodes[id] = node
      var paint = ExactScenePaint()
      (paint.background_light, paint.background_dark) = (light, dark)
      (paint.top, paint.top_light, paint.top_dark) = (border, red.0, red.1)
      scene.paints[id] = paint
    }
    let badge = UIBarButtonItem()
    host.projectedBarItems[6] = badge
    let initial = UILabel()
    initial.text = "A"
    host.views[5] = initial
    scene.nodes[1]!.kind = SceneKind.box.rawValue
    var text = ExactSceneNode()
    (text.node, text.kind) = (5, SceneKind.text.rawValue)
    scene.nodes[5] = text
    var ink = ExactSceneTextColour()
    (ink.light, ink.dark) = (0x3c3c_4399, 0xebeb_f599)
    scene.inks[5] = ink
    scene.childIDs = [6: [1], 1: [5], 7: [8]]
    text.node = 8
    scene.nodes[8] = text
    scene.inks[8] = ink
    scene.paints[8] = scene.paints[1]
    let glyph = GlyphTextView(frame: host.bounds)
    glyph.tag = 7
    host.views[7] = glyph
    host.addSubview(glyph)
    host.syncGlyphTextFace(7)
    host.style(5)
    var reds = Set<[Int]>()
    for style in [UIUserInterfaceStyle.light, .dark, .light] {
      for contrast in [UIAccessibilityContrast.normal, .high, .normal] {
        host.traitOverrides.userInterfaceStyle = style
        host.traitOverrides.accessibilityContrast = contrast
        host.traitOverrides.userInterfaceLevel = .elevated
        host.updateTraitsIfNeeded()
        glyph.updateTraitsIfNeeded()
        host.refreshStyles()
        let traits = host.traitCollection.modifyingTraits { $0.userInterfaceLevel = .base }
        func shown(_ id: UInt32) -> [Int] {
          let layer = host.layers[id]?.backgroundColor.map { UIColor(cgColor: $0) }
          let colour = layer ?? host.views[id]!.backgroundColor!
          return rgba(colour.resolvedColor(with: host.traitCollection))
        }
        precondition(host.layers[2] != nil && host.layers[1] == nil)
        let (dark, high) = (style == .dark, contrast == .high)
        let pair = dark ? [255, 66, 69, 255] : [255, 56, 60, 255]
        let red = high ? rgba(UIColor.systemRed.resolvedColor(with: traits)) : pair
        precondition(shown(1) == red && shown(2) == red, "\(shown(1)) \(shown(2)) \(red)")
        let quiet = dark ? [235, 235, 245, 153] : [60, 60, 67, 153]
        let label = high ? rgba(UIColor.secondaryLabel.resolvedColor(with: traits)) : quiet
        let face = badge.colours
        precondition(rgba(face.0) == red && rgba(face.1) == label, "stale badge")
        let run = glyph.colours(dark)
        precondition(rgba(run.0) == red && rgba(run.1) == label, "stale run")
        precondition(rgba(host.labelInk(ink).resolvedColor(with: traits)) == label)
        precondition(rgba(host.packedColour(0xff38_3cff, 0xff42_45ff, in: traits)) == red)
        precondition(shown(3) == label, "\(shown(3)) \(label)")
        precondition(shown(4) == (dark ? [255, 66, 70, 255] : pair), "\(shown(4))")
        let edge = host.layers[2]!.sublayers!.first!.backgroundColor!
        precondition(rgba(UIColor(cgColor: edge)) == red)
        reds.insert(red)
      }
    }
    precondition(reds.count == 4)

    let caption = SceneButton(type: .system)
    host.views[14] = caption
    host.addSubview(caption)
    ink.node = 14
    scene.inks[14] = ink
    host.controlFace(14)
    func checkTitle(_ expected: UIColor) {
      let colour = caption.configuration!.baseForegroundColor!
      precondition(
        rgba(colour.resolvedColor(with: caption.traitCollection)) == rgba(expected), "button ink")
    }
    checkTitle(.blue)
    caption.traitOverrides.accessibilityContrast = .high
    caption.updateTraitsIfNeeded()
    host.refreshStyles()
    checkTitle(.green)

    // The two names have the same fallback. Comparing the fallback would drop the subtitle ink.
    let face = ButtonFaceOverride(imagePlacement: 3)
    precondition(buttonSubtitle(host, scene, 14, [14, 15], face)!.sharesInk)
    ink.node = 15
    scene.inks[15] = ink
    let stack = buttonSubtitle(host, scene, 14, [14, 15], face)!
    precondition(!stack.sharesInk, "subtitle shares fallback")
    var config = UIButton.Configuration.plain()
    stack.show(&config, caption, false)
    let line = AttributeContainer()
    precondition(
      rgba(config.titleTextAttributesTransformer!(line).uiKit.foregroundColor!) == rgba(.green),
      "stack title colour")
    precondition(
      rgba(config.subtitleTextAttributesTransformer!(line).uiKit.foregroundColor!) == rgba(.red),
      "stack subtitle colour")

    // A label can draw into a context whose current appearance differs from its own.
    scene.paints[13] = ExactScenePaint()
    precondition(inlinePill(host, scene, 13, in: nil) == nil)
    scene.paints[16] = scene.paints[13]
    guard let pill = inlinePill(host, scene, 16, in: nil) else { fatalError("missing pill") }
    let word = UILabel(frame: CGRect(x: 0, y: 0, width: 80, height: 30))
    word.attributedText = NSAttributedString(
      string: "Grid", attributes: [.font: UIFont.systemFont(ofSize: 18), inlinePillKey: pill])
    for dark in [false, true] {
      word.traitOverrides.userInterfaceStyle = dark ? .dark : .light
      word.updateTraitsIfNeeded()
      let ctx = CGContext(
        data: nil, width: 80, height: 30, bitsPerComponent: 8, bytesPerRow: 320,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      UIGraphicsPushContext(ctx)
      UITraitCollection(userInterfaceStyle: .light).performAsCurrent { drawInlinePills(word, 0) }
      UIGraphicsPopContext()
      let pixels = ctx.data!.assumingMemoryBound(to: UInt32.self)
      let expected: UInt32 = dark ? 0xff00_00ff : 0x0000_ffff
      let count = (0..<2400).filter { UInt32(bigEndian: pixels[$0]) == expected }.count
      precondition(count > 100, "word pixels in dark=\(dark): \(count)")
    }

    // The label has its own contrast. The shaped paragraph has a colour on both
    // its root and a child, all with the same ordinary fallback.
    let scoped = UILabel()
    host.views[9] = scoped
    host.addSubview(scoped)
    scoped.traitOverrides.accessibilityContrast = .high
    scoped.updateTraitsIfNeeded()
    for id: UInt32 in [9, 10, 11] {
      text.node = id
      scene.nodes[id] = text
      ink.node = id
      scene.inks[id] = ink
    }
    text.node = 13
    scene.nodes[13] = text
    scene.childIDs[10] = [13]
    let named = GlyphTextView(frame: host.bounds)
    host.views[10] = named
    host.style(9)
    host.syncGlyphTextFace(10)
    precondition(named.wordBackground == nil)
    // A clear fallback must not hide a named background.
    scene.childIDs[10] = [11]
    scene.paints[11] = scene.paints[13]
    host.syncGlyphTextFace(10)
    let label = rgba(scoped.textColor.resolvedColor(with: scoped.traitCollection))
    let (root, child) = named.platformInks()
    precondition(
      label == rgba(.green) && root == rgba(.blue) && child == 0x0000_ffff,
      "platform ink \(label) \(root) \(child)")
    precondition(named.wordBackground != nil, "missing word background")
    precondition(named.wordBackground == 0x0000_ffff, "word fallback")
    let link = TextControl()
    host.views[11] = link
    host.addSubview(link)
    scene.extra[11] = [.href: ExactSceneHref()]
    link.apply(host, 11)
    precondition(rgba(link.label.textColor) == rgba(.blue), "link ink")
    link.traitOverrides.accessibilityContrast = .high
    link.updateTraitsIfNeeded()
    host.refreshStyles()
    precondition(rgba(link.label.textColor) == rgba(.green), "link contrast")
    precondition(named.wordBackground == 0x00ff_00ff, "word contrast")

    // An inline wrapper supplies the paint for its leaves.
    text.node = 17
    scene.nodes[17] = text
    scene.childIDs[10] = [17]
    scene.childIDs[17] = [11]
    scene.paints[11] = nil
    scene.paints[17] = ExactScenePaint()
    host.syncGlyphTextFace(10)
    precondition(named.wordBackground == 0x0000_ffff, "missing wrapper background")

    let tinted = UILabel()
    host.addSubview(tinted)
    host.views[12] = tinted
    host.tintColor = .red
    tinted.tintColor = .purple
    text.node = 12
    ink.node = 12
    scene.nodes[12] = text
    scene.inks[12] = ink
    host.style(12)
    precondition(rgba(tinted.textColor) == rgba(.purple), "view tint")
    tinted.tintColor = nil
    host.refreshStyles()
    precondition(rgba(tinted.textColor) == rgba(.red), "inherited tint")
  }
}
