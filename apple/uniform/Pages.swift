import CoreText
import ObjectiveC
import QuartzCore

/// Gives a `CTFont` for a session, the index of a face in its engine and the bits of a size.
typealias UniformFont =
  @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> UnsafeRawPointer?

/// Shows each page as the uniform renderer draws it (LLP 1172.023.007 D11), below what the page's
/// view holds. The views keep input, scrolling, accessibility and what is the platform's, and draw
/// nothing else. What a scroller holds is drawn in the layer that its view moves.
@MainActor final class UniformPages: NSObject {
  final class Part {
    weak var view: PlatformView?
    /// The view that the drawing is in, over that view's own colour.
    weak var home: PlatformView?
    let root = CALayer()
    /// Whether it is in a page, because the platform moves its view, continues it into the safe area or
    /// gives it a material.
    let isInner: Bool
    /// How much farther than the view the drawing goes to each side, for what overflows its box.
    let beyond: CGFloat
    /// How its home last showed it.
    var look: UniformLook?
    init(_ view: PlatformView, isInner: Bool = false, beyond: CGFloat = 0) {
      self.view = view
      self.isInner = isInner
      self.beyond = beyond
      root.anchorPoint = .zero
      root.zPosition = uniformDepth
    }
  }
  /// How many refreshes after a change look for a page or a sheet that the platform has yet to put up.
  private static let patience = 30
  /// The most views inside a page with a drawing of their own, and how many have one wherever they are. Of
  /// more, those near the screen do, as each takes memory.
  private static let (mostInner, fewInner) = (1000, 32)
  /// How many points the drawing of such a view goes beyond its box.
  private static let overflow: CGFloat = 48
  /// How long after a state the host may still scale the view back.
  private static let landing: CFTimeInterval = 1

  let view: UnsafeMutableRawPointer
  /// The parts by the node that each shows, or 0 for what is in no page and no sheet.
  private(set) var parts: [UInt32: Part]
  private var carried: [UInt32: (PlatformView, NSObjectProtocol?)] = [:]
  /// The elements that a state scales, and until when each has a drawing of its own for that state.
  private var lifted: [UInt32: [UniformState: CFTimeInterval]] = [:]
  /// The elements whose views the host holds by itself, by the number of each [`UniformLift`].
  private var (held, lifts) = ([Int: Set<UInt32>](), 0)
  /// The parts that the scene has no more and the host still shows, such as a page on its way out.
  private var leaving: [Part] = []
  /// The views that move and are too far from the screen to have a drawing, and where scrollers were when
  /// that was last looked at.
  private var far: Set<UInt32> = []
  private var lookedAt: [UInt32: CGPoint] = [:]
  private(set) weak var host: SessionView?
  private var link: CADisplayLink?
  private var left = 0
  private var hasShown = false
  /// Whether no other thread uses the renderer until this one is done.
  private var isAlone = false
  /// Whether the views hold a scene that is not laid out yet. They scroll while it is applied.
  private var applying = false
  /// When a scroll last refreshed the pages, and when the display link last stepped.
  private var (scrolledAt, steppedAt) = (0 as CFTimeInterval, 0 as CFTimeInterval)
  /// What this went into the background with, until that is back or gone. Nothing may draw there.
  private weak var away: AnyObject?
  /// Whether memory is to be given back soon.
  private var tidies = false
  private var given: [String: CGImage] = [:]
  /// Whether one of them came after the pages last let go of some.
  private var hasNew = false
  /// The renderer's own fonts that text views took, by the face and the bits of the size.
  private var fonts: [UInt64: CTFont] = [:]
  /// The session whose engine's thread has this view too.
  private var shared: UnsafeMutableRawPointer?
  /// Holds what follows Show Borders on a Mac.
  var bordersSetting: NSObject?
  /// The appearance that the system's colours were read for, and its name.
  var (colouredBy, coloured) = (nil as AnyObject?, "")

  private static let key = UnsafeRawPointer(bitPattern: 0x4341_4E4F)!

  static func held(_ host: SessionView) -> UniformPages? {
    objc_getAssociatedObject(host, key) as? UniformPages
  }

  static func of(_ host: SessionView) -> UniformPages? {
    if let pages = held(host) { return pages }
    guard uniformIsOpen(host), let pages = UniformPages(host) else { return nil }
    objc_setAssociatedObject(host, key, pages, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return pages
  }

  static func close(_ host: SessionView) {
    held(host)?.link?.invalidate()
    objc_setAssociatedObject(host, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  private init?(_ host: SessionView) {
    let page = Part(host)
    guard let view = exact_uniform_open(Unmanaged.passUnretained(page.root).toOpaque())
    else { return nil }
    self.view = view
    self.host = host
    parts = [0: page]
    super.init()
    uniformDrawings(host).withUnsafeBytes {
      guard $0.count > 0, let bytes = $0.baseAddress else { return }
      exact_uniform_drawings(view, bytes.assumingMemoryBound(to: UInt8.self), $0.count)
    }
    exact_uniform_views(view, Unmanaged.passUnretained(self).toOpaque(), uniformViewLayer)
    // The link holds this object until `close`.
    link = uniformLink(host, self, #selector(step))
    link?.isPaused = true
    link?.add(to: .main, forMode: .common)
    for name in uniformDisplayChanges {
      NotificationCenter.default.addObserver(
        self, selector: #selector(displayChanged), name: name, object: nil)
    }
    watch()
  }

  /// Draws what is left, and nothing from then on.
  func leave(with scene: AnyObject) {
    finish()
    away = scene
    link?.isPaused = true
  }

  /// Lets the system have the memory of what is drawn, unless it is on the screen again.
  func hide() {
    if away != nil { exact_uniform_hide(view) }
  }

  /// Shows what is up again, with what changed since it left with `scene`.
  func comeBack(with scene: AnyObject) {
    guard away === scene else { return }
    away = nil
    finish()
  }

  @objc private func displayChanged() {
    for part in parts.values { part.look = nil }
    (colouredBy, coloured) = (nil, "")
    settingsChanged()
  }

  /// A setting changed, or another window has the keyboard now.
  func settingsChanged() {
    if !applying {
      alone {
        readPlatformPaint(self)
        refresh()
      }
    }
  }

  deinit {
    for part in parts.values { part.root.removeFromSuperlayer() }
    exact_uniform_close(view)
  }

  func apply(_ revision: Revision, _ snapshot: Snapshot) {
    applying = true
    if let session = host?.session {
      exact_uniform_fonts(view, session, uniformFont)
      if session != shared {
        shared = session
        shareUniform(view, session, snapshot.raw)
      }
    }
    if takes(revision.raw) { return }
    guard let whole = exact_snapshot_whole(snapshot.raw) else { return }
    _ = takes(whole)
    exact_revision_release(whole)
  }

  private func takes(_ revision: UnsafeMutableRawPointer) -> Bool {
    exact_uniform_apply(view, exact_revision_header(revision), revision, exact_revision_rows)
  }

  /// The `CTFont` of a face and the bits of a size in the lines of glyphs, for a text view that lays
  /// them out.
  func font(_ face: UInt32, _ size: UInt32) -> UnsafeRawPointer? {
    let key = UInt64(face) << 32 | UInt64(size)
    if fonts[key] == nil {
      let own = exact_uniform_own_font(face, size)
      fonts[key] = own.map { Unmanaged<CTFont>.fromOpaque($0).takeRetainedValue() }
    }
    guard let own = fonts[key] else { return uniformFont(host?.session, face, size) }
    return UnsafeRawPointer(Unmanaged.passUnretained(own).toOpaque())
  }

  /// Gives a picture to the images that name `source`. One that stands in for it takes no other's place.
  func give(_ source: String, _ image: CGImage, standsIn: Bool = false) {
    guard given[source] !== image, !standsIn || given[source] == nil else { return }
    (given[source], hasNew) = (image, true)
    var source = source
    source.withUTF8 {
      exact_uniform_picture(
        view, $0.baseAddress, $0.count, Unmanaged.passUnretained(image).toOpaque())
    }
    // Pictures come in bursts, and each would have the page made again. The next step shows them all.
    if !applying { link?.isPaused = false }
  }

  /// Has the picture of an image, which is given late, come over the one that stood in for it.
  func arrives(_ node: UInt32, in seconds: Float) {
    exact_uniform_arrives(view, node, seconds)
    link?.isPaused = false
  }

  /// Shows the scene that was applied, in the pages and sheets that are up.
  func show() {
    applying = false
    host.map { uniformOffer($0, all: !hasShown) }
    hasShown = true
    left = Self.patience
    // The views are at their new places, and what is drawn goes with them.
    alone(waits: true) {
      readPlatformPaint(self)
      settle()
      if hasNew { forget() }
    }
  }

  /// Looks for a sheet that the platform is about to put up, which changes nothing in the scene.
  func expectSheet() {
    left = Self.patience
    link?.isPaused = false
  }

  /// Does what refreshes the pages while no other thread uses the renderer. If one does, and this does not
  /// wait for it, or if the host has yet to hear of the renderer's revision, the link's next step refreshes
  /// them instead.
  @discardableResult
  private func alone(waits: Bool = false, hurries: Bool = false, _ body: () -> Void) -> Bool {
    if isAlone {
      body()
      return true
    }
    guard exact_uniform_enter(view, waits, hurries) else {
      if away == nil { link?.isPaused = false }
      return false
    }
    isAlone = true
    defer {
      isAlone = false
      exact_uniform_leave(view)
    }
    body()
    return true
  }

  @objc private func step() {
    steppedAt = CACurrentMediaTime()
    // The tiles then commit with what else the frame moves, and not by themselves before it.
    joinRunLoopTransaction()
    alone { stepAlone() }
  }

  private func stepAlone() {
    guard left > 0 else {
      // A scroll has shown this frame already.
      if scrolledAt <= link?.timestamp ?? .infinity { refresh() }
      return
    }
    left -= 1
    settle()
    if left <= Self.patience - uniformSettling,
      parts.values.allSatisfy({ $0.view?.window != nil })
    {
      left = 0
    }
  }

  private func settle() {
    guard let host, host.snapshot != nil else { return }
    var shown = uniformParts(host)
    shown[0] = host
    // Core Animation moves the layer of a view, and with it what is drawn there. A material in a view
    // shows what is behind that.
    var count = 0
    let first = exact_uniform_apart(self.view, &count)
    let nodes = [UInt32](UnsafeBufferPointer(start: first, count: count))
    var (inner, far) = (Set<UInt32>(), Set<UInt32>())
    let now = CACurrentMediaTime()
    lifted = lifted.compactMapValues { $0.contains { $1 > now } ? $0 : nil }
      .filter { host.views[$0.key] != nil }
    let taken = held.values.reduce(into: Set(lifted.keys)) { $0.formUnion($1) }
    for node in taken.sorted() + nodes where shown[node] == nil {
      guard let view = host.views[node], inner.count < Self.mostInner else { continue }
      if count > Self.fewInner, !taken.contains(node), !isNear(view) {
        far.insert(node)
      } else {
        shown[node] = view
        inner.insert(node)
      }
    }
    // The system would continue what is around a box too.
    let beyond = { (top: UInt32, view: PlatformView) -> CGFloat in
      inner.contains(top) && uniformFace(view) == nil ? Self.overflow : 0
    }
    for (top, part) in parts
    where shown[top] !== part.view || inner.contains(top) != part.isInner
      || part.view.map({ beyond(top, $0) }) != part.beyond
    {
      if shown[top] == nil { leaving.append(part) } else { part.root.removeFromSuperlayer() }
      parts[top] = nil
      endLeft(host)
      exact_uniform_part(view, top, nil, nil, far.contains(top))
    }
    for node in self.far.symmetricDifference(far) where shown[node] == nil {
      exact_uniform_part(view, node, nil, nil, far.contains(node))
    }
    (self.far, lookedAt) = (far, [:])
    for (top, view) in shown {
      if parts[top] == nil {
        let isInner = inner.contains(top)
        let part = Part(view, isInner: isInner, beyond: beyond(top, view))
        parts[top] = part
        exact_uniform_part(
          self.view, top, Unmanaged.passUnretained(part.root).toOpaque(),
          uniformLayer(view).map { Unmanaged.passUnretained($0).toOpaque() }, isInner)
      }
      guard let part = parts[top] else { continue }
      let (home, corner) =
        part.isInner
        ? (uniformFace(view) ?? view, CGPoint(x: part.beyond, y: part.beyond))
        : uniformHome(host, top, view)
      if part.home !== home { part.look = nil }
      part.home = home
      // A material would hide what is under it.
      if let layer = uniformLayer(uniformMaterial(host, home) ?? home),
        part.root.superlayer !== layer
      {
        layer.insertSublayer(part.root, at: 0)
      }
      if let corner { exact_uniform_place(self.view, top, Float(corner.x), Float(corner.y)) }
    }
    carry(host)
    refresh()
  }

  /// Takes away what was drawn in views that left the window or that show another element now.
  private func endLeft(_ host: SessionView) {
    leaving.removeAll { part in
      let isShown = part.view?.window != nil
      if isShown, !host.views.values.contains(where: { $0 === part.view }) { return false }
      part.root.removeFromSuperlayer()
      return true
    }
  }

  /// Whether a view that moves can come to the screen before its place is looked at again.
  private func isNear(_ view: PlatformView) -> Bool {
    guard let layer = uniformLayer(view), let screen = uniformScreen(view) else { return false }
    var around: CALayer? = layer
    while let next = around {
      if next.animationKeys() != nil { return true }
      around = next.superlayer
    }
    let area = screen.bounds.insetBy(dx: -screen.bounds.width, dy: -screen.bounds.height)
    return layer.convert(layer.bounds, to: screen).intersects(area)
  }

  private func carry(_ host: SessionView) {
    var (gone, count) = (carried, 0)
    let first = exact_uniform_scrollers(self.view, &count)
    for id in UnsafeBufferPointer(start: first, count: count) {
      guard let view = host.views[id], let wider = uniformOverhang(host, id, view),
        let (layer, to) = uniformMoved(view)
      else { continue }
      if gone.removeValue(forKey: id)?.0 !== view {
        carried[id] = (view, uniformFollow(view) { [weak self] in self?.scrolled(id, view: $0) })
      }
      exact_uniform_carry(
        self.view, id, Unmanaged.passUnretained(layer).toOpaque(),
        uniformLayer(view).map { Unmanaged.passUnretained($0).toOpaque() }, Float(wider.left),
        Float(wider.top), Float(wider.right), Float(wider.bottom))
      exact_uniform_scroll(self.view, id, Float(to.x), Float(to.y))
    }
    for id in gone.keys {
      exact_uniform_carry(self.view, id, nil, nil, 0, 0, 0, 0)
      carried[id] = nil
    }
  }

  /// The renderer paints the colours of the state. The host scales or dims the view.
  func state(_ state: UniformState, _ node: UInt32, _ on: Bool, scales: Bool) {
    let changes = exact_uniform_state(view, state.rawValue, node, on, !uniformIsStill)
    let isLifted = lifted[node]?[state] == .infinity
    let lifts = on && scales && !isLifted
    if lifts {
      lifted[node, default: [:]][state] = .infinity
    } else if isLifted, !(on && scales) {
      lifted[node]?[state] = CACurrentMediaTime() + Self.landing
      DispatchQueue.main.asyncAfter(deadline: .now() + Self.landing + 0.1) { [weak self] in
        if let self, !applying { settleSoon() }
      }
    }
    guard !applying else { return }
    if lifts { settleSoon() } else if changes { alone { refresh() } }
  }

  fileprivate func lift(_ nodes: Set<UInt32>, now: Bool) -> Int {
    lifts += 1
    held[lifts] = nodes
    if now { finish() } else if !applying { settleSoon() }
    return lifts
  }

  fileprivate func land(_ lift: Int) {
    held[lift] = nil
    if !applying { settleSoon() }
  }

  /// Settles now, or at the link's next step.
  private func settleSoon() {
    if !alone({ settle() }) { left = max(left, 1) }
  }

  /// Whether the display link steps, and shows the next frame.
  private var steps: Bool {
    guard let link, !link.isPaused else { return false }
    return uniformLinkIsSteady || CACurrentMediaTime() - steppedAt < link.duration * 2.5
  }

  func scrolled(_ id: UInt32, view: PlatformView) {
    guard let (_, to) = uniformMoved(view) else { return }
    if let part = parts[id], part.beyond > 0 { place(part, view) }
    if !applying, !far.isEmpty || parts.count > Self.fewInner {
      let from = lookedAt[id] ?? to
      lookedAt[id] = from
      let half = CGSize(width: view.bounds.width / 2, height: view.bounds.height / 2)
      if abs(to.x - from.x) > half.width || abs(to.y - from.y) > half.height {
        return settleSoon()
      }
    }
    let changes = exact_uniform_scroll(self.view, id, Float(to.x), Float(to.y))
    guard changes, !applying, !steps else { return }
    if alone({ refresh() }) { scrolledAt = CACurrentMediaTime() }
  }

  /// Draws all of what is up, for a picture of it. The link of a hidden window does not fire.
  func finish() {
    alone(hurries: true) {
      settle()
      let end = CACurrentMediaTime() + 1
      while refresh(), CACurrentMediaTime() < end { usleep(1000) }
    }
  }

  /// What is drawn of a node and what is in it, by itself and over nothing. Unless `whole`, it lacks what
  /// views of their own show, and is nil for a node whose view is one of these.
  func still(_ node: UInt32, _ size: CGSize, scale: CGFloat, dark: Bool, whole: Bool) -> CGImage? {
    guard whole || parts[node] == nil else { return nil }
    let image = exact_uniform_still(
      view, node, UInt32(ceil(size.width * scale)), UInt32(ceil(size.height * scale)),
      Float(scale), dark, whole)
    return image.map { Unmanaged<CGImage>.fromOpaque($0).takeRetainedValue() }
  }

  /// Returns whether there is more to draw.
  @discardableResult private func refresh() -> Bool {
    guard let host, away == nil else { return false }
    readColours()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    var (more, later, moves) = (false, false, false)
    for (top, part) in parts {
      guard let view = part.view, view.window != nil, !view.bounds.isEmpty else { continue }
      place(part, view)
      let size = part.root.bounds.size
      let look = uniformLook(host, part.home ?? view, part.look)
      part.look = look
      // What moves or has a material has no one colour behind it.
      let ground = part.isInner ? 0 : look.ground
      let again = exact_uniform_refresh(
        self.view, top, UInt32((size.width * look.scale).rounded()),
        UInt32((size.height * look.scale).rounded()), Float(look.scale), look.dark, ground,
        look.space.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) })
      more = more || again == 1
      later = later || again == 2
      moves = moves || again == 3
    }
    exact_uniform_draw(view)
    if later, !more { tidy() }
    let rests = !more && !moves && left == 0
    if link?.isPaused != rests { link?.isPaused = rests }
    return more
  }

  /// Places the drawing of a part. A scroll view moves what is in it by its bounds. The host may scale the
  /// layer, which its frame would include.
  private func place(_ part: Part, _ view: PlatformView) {
    let area = view.bounds.insetBy(dx: -part.beyond, dy: -part.beyond)
    let bounds = CGRect(origin: .zero, size: area.size)
    guard part.root.position != area.origin || part.root.bounds != bounds else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    (part.root.position, part.root.bounds) = (area.origin, bounds)
    CATransaction.commit()
  }

  private func tidy() {
    guard !tidies else { return }
    tidies = true
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
      guard let self else { return }
      tidies = false
      if let host { endLeft(host) }
      var isLeft = true
      alone { isLeft = exact_uniform_tidy(self.view) }
      if isLeft { tidy() }
    }
  }

  /// Lets go of the pictures that the scene no longer names.
  private func forget() {
    hasNew = false
    let pages = Unmanaged.passUnretained(self).toOpaque()
    exact_uniform_forget(view, pages) { pages, source, count in
      let source = String(decoding: UnsafeBufferPointer(start: source, count: count), as: UTF8.self)
      MainActor.assumeIsolated {
        let pages = Unmanaged<UniformPages>.fromOpaque(pages!).takeUnretainedValue()
        pages.given[source] = nil
      }
    }
  }
}

/// The view in this one that the system continues into the safe area with a reflection of it.
@MainActor private func uniformFace(_ view: PlatformView) -> PlatformView? {
  guard #available(iOS 26, tvOS 26, visionOS 26, macOS 26, *) else { return nil }
  let continued = view.subviews.lazy.compactMap { $0 as? PlatformContinuation }.first
  return continued?.contentView
}

/// The layer of the view that shows a node, for the pages that `context` is.
private let uniformViewLayer:
  @convention(c) (UnsafeMutableRawPointer?, UInt32) -> UnsafeMutableRawPointer? = { context, node in
    let pages = UInt(bitPattern: context)
    let layer = MainActor.assumeIsolated {
      let pages = UnsafeRawPointer(bitPattern: pages).map {
        Unmanaged<UniformPages>.fromOpaque($0).takeUnretainedValue()
      }
      let layer = pages?.host?.views[node].flatMap(uniformLayer)
      return UInt(bitPattern: layer.map { Unmanaged.passUnretained($0).toOpaque() })
    }
    return UnsafeMutableRawPointer(bitPattern: layer)
  }

/// A state of an element, as `exact_uniform_state` numbers it.
enum UniformState: UInt32 {
  case over = 0
  case keyed = 1
  case held = 2
  case off = 3
}

/// Gives the views of these elements drawings of their own for as long as it lives, because the host moves or
/// hides the views, or has them shown elsewhere. With `now` they are there when this returns.
final class UniformLift {
  private weak var pages: UniformPages?
  private let number: Int

  @MainActor init(_ host: SessionView, _ nodes: Set<UInt32>, now: Bool = false) {
    pages = UniformPages.of(host)
    number = pages?.lift(nodes, now: now) ?? 0
  }

  deinit {
    // The views are back in their places then.
    DispatchQueue.main.async { [weak pages, number] in pages?.land(number) }
  }
}

@MainActor func liftViews(_ host: SessionView, _ nodes: Set<UInt32>) -> AnyObject? {
  nodes.isEmpty ? nil : UniformLift(host, nodes)
}

/// How the view that holds a drawing shows it. `ground` is the colour behind it, or 0 where that is
/// not one colour, and `space` has the window's colours, where it says them.
struct UniformLook {
  let scale: CGFloat
  let dark: Bool
  let ground: UInt32
  var space: CGColorSpace? = nil
  /// What it was worked out from: a Mac's window, the traits or the appearance, and the colours behind
  /// the view. It is the same with the same ones, until the window's scale or colour space changes.
  weak var window: AnyObject? = nil
  var traits: AnyObject? = nil
  var behind: [PlatformColour] = []
}

/// An opaque colour as 0xRRGGBBAA.
func uniformColour(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat) -> UInt32 {
  let parts = [red, green, blue].map { UInt32(min(max($0, 0), 1) * 255 + 0.5) }
  return parts.reduce(0) { $0 << 8 | $1 } << 8 | 255
}

@inline(__always) private func readPlatformPaint<T>(_: T) {}
