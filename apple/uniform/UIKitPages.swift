import UIKit

// What the uniform renderer's pages ask of UIKit (LLP 1172.023.007 D11, D15).

typealias PlatformView = UIView
typealias PlatformColour = UIColor
@available(iOS 26, tvOS 26, visionOS 26, *)
typealias PlatformContinuation = UIBackgroundExtensionView
let uniformDepth = -CGFloat(1 << 20)
/// Whether a link that is not paused always fires.
let uniformLinkIsSteady = true
/// For how many refreshes after a change UIKit still moves what is in a window, as when a bar comes in.
let uniformSettling = 30
/// What says that a window has other colours. Tiles are in sRGB here, whatever the display has.
let uniformDisplayChanges: [Notification.Name] = []

extension UniformPages {
  /// The renderer has the system's colours itself, but for a raised contrast.
  func readColours() { readContrast(self) }

  /// Whether the renderer draws what this view shows. UIKit draws every other control itself.
  static func draws(_ view: UIView) -> Bool {
    #if VECTORS
      if view is SceneVectorView { return true }
    #endif
    return view is SceneBox || view is SceneScroll || view is SceneControl
      || view is GlyphTextView || view is UILabel || view is UIImageView || isParagraph(view)
      || controlLabel(view) != nil
  }

  /// Whether this is the solid ground of a page. UIKit draws it too, under the renderer's layers,
  /// because bars, sheets and the bands around the safe area take their colour from it.
  static func isGround(_ host: SessionView, _ id: UInt32, _ paint: ExactScenePaint) -> Bool {
    guard paint.background_light & paint.background_dark & 255 == 255 else { return false }
    var isPage = (host.snapshot?.parent(id) ?? 0) < 0
    #if NAVIGATION
      isPage = isPage || host.entryByNode[id] != nil
    #endif
    return isPage
  }
}

/// Opens the run loop's own transaction, which commits once for all that the frame changes.
@MainActor func joinRunLoopTransaction() { CATransaction.setValue(true, forKey: "exactJoins") }

/// Opens the GPU on another thread while the app makes its first window.
@MainActor func prepareRenderer(_ app: UIApplication) {
  // UIKit can still report background during scene configuration and even sceneWillEnterForeground.
  let center = NotificationCenter.default
  let name = UIApplication.willEnterForegroundNotification
  center.removeObserver(UniformStart.self, name: name, object: app)
  if app.applicationState == .background {
    center.addObserver(
      UniformStart.self, selector: #selector(UniformStart.enter), name: name, object: app)
  } else {
    exact_uniform_prepare()
  }
}

@MainActor private final class UniformStart: NSObject {
  @objc static func enter(_ notice: Notification) {
    if let app = notice.object as? UIApplication { prepareRenderer(app) }
  }
}

extension UniformPages {
  /// An app in the background [may not use the GPU](https://developer.apple.com/documentation/metal/gpu_devices_and_work_submission/preparing_your_metal_app_to_run_in_the_background),
  /// and the less memory it holds, the longer iOS keeps it.
  func watch() {
    let center = NotificationCenter.default
    center.addObserver(
      self, selector: #selector(sceneLeft), name: UIScene.didEnterBackgroundNotification,
      object: nil)
    center.addObserver(
      self, selector: #selector(sceneReturns), name: UIScene.willEnterForegroundNotification,
      object: nil)
  }

  @objc private func sceneLeft(_ change: Notification) {
    guard let scene = change.object as? UIScene, scene === host?.window?.windowScene
    else { return }
    leave(with: scene)
    // iOS takes its picture for the app switcher first, and would then suspend the app.
    let app = UIApplication.shared
    let time = app.beginBackgroundTask(withName: "Give back the page's memory")
    DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
      self?.hide()
      app.endBackgroundTask(time)
    }
  }

  @objc private func sceneReturns(_ change: Notification) {
    if let scene = change.object as? UIScene { comeBack(with: scene) }
  }
}

@MainActor func uniformIsOpen(_ host: SessionView) -> Bool { host.session != nil }

/// Whether the person asks for less motion.
@MainActor var uniformIsStill: Bool { UIAccessibility.isReduceMotionEnabled }

@MainActor func uniformDrawings(_ host: SessionView) -> Data {
  #if VECTORS
    return (try? host.vectorData()) ?? Data()
  #else
    return Data()
  #endif
}

/// The engine's font for a face and a size that its lines of glyphs name.
let uniformFont: UniformFont = { exact_session_font_ref($0, $1, $2) }

@MainActor func uniformLink(_ host: SessionView, _ target: Any, _ step: Selector)
  -> CADisplayLink
{
  CADisplayLink(target: target, selector: step)
}

/// The views that show a page or a sheet of their own, by the node that each shows.
@MainActor func uniformParts(_ host: SessionView) -> [UInt32: UIView] {
  var parts: [UInt32: UIView] = [:]
  #if NAVIGATION
    for (node, entry) in host.entryByNode {
      if let view = host.controllers[entry.visit]?.viewIfLoaded { parts[node] = view }
    }
  #endif
  #if ALERTS
    for (node, controller) in host.dialogues.controllers {
      if let view = controller.viewIfLoaded, host.dialogues.parent(node) === view {
        parts[node] = view
      }
    }
  #endif
  return parts
}

/// The view that a part is drawn in, and where the corner of the part's node is in it.
@MainActor func uniformHome(_ host: SessionView, _ top: UInt32, _ view: UIView)
  -> (UIView, CGPoint?)
{
  guard let node = top == 0 ? host.mountedRoots.first : top else { return (view, nil) }
  let frame = host.placement(node)?.1
  var corner = frame?.origin
  var isPage = top == 0
  #if NAVIGATION
    // What stands beside the pages begins under their bar, and the scene does not say so.
    if isPage, node == host.viewportOutlet {
      let content = host.contentRect
      corner?.x += content.minX
      corner?.y += content.minY
    }
    isPage = isPage || host.entryByNode[node] != nil
  #endif
  // A page's own view holds its ground. A scroll view would move the drawing.
  if let own = host.views[node], !(own is UIScrollView), own !== view, own.isDescendant(of: view) {
    // Under a bar, the view of a page that a list fills begins higher than the page, and is higher. A
    // page that UIKit presents has its safe area later, and its view stays where it was.
    guard isPage, let at = corner, CATransform3DIsIdentity(own.transform3D),
      top == 0 || own.frame.size != frame?.size
    else { return (own, .zero) }
    return (own, CGPoint(x: at.x - own.frame.minX, y: at.y - own.frame.minY))
  }
  // The ground of a scroll view is a layer beside it, and what does not scroll is drawn over that.
  if let ground = host.layers[node], ground.zPosition >= uniformDepth {
    ground.zPosition = uniformDepth - 1
  }
  return (view, corner)
}

/// The host gives each picture itself.
@MainActor func uniformOffer(_ host: SessionView, all: Bool) {}

@MainActor func uniformLayer(_ view: UIView) -> CALayer? { view.layer }

private func materialMountTargetHook(_: some UIView, _ view: UIView) -> UIView { view }

/// The view for a drawing over the material of another view.
@MainActor func uniformMaterial(_ host: SessionView, _ view: UIView) -> UIView? {
  let content = materialMountTargetHook(host, view)
  return content === view ? nil : content
}

/// The layer of all that is in the view's window.
@MainActor func uniformScreen(_ view: UIView) -> CALayer? { view.window?.layer }

/// How much farther than the scene says a scroller's view goes, or nil for any other view.
@MainActor func uniformOverhang(_ host: SessionView, _ id: UInt32, _ view: UIView)
  -> UIEdgeInsets?
{
  guard view is UIScrollView, !(view is UITextView), let frame = host.placement(id)?.1
  else { return nil }
  let at = view.frame
  return UIEdgeInsets(
    top: frame.minY - at.minY, left: frame.minX - at.minX, bottom: at.maxY - frame.maxY,
    right: at.maxX - frame.maxX)
}

/// The layer that a scroller moves with what it holds, and how far it has scrolled.
@MainActor func uniformMoved(_ view: UIView) -> (CALayer, CGPoint)? {
  (view as? UIScrollView).map { ($0.layer, $0.contentOffset) }
}

/// The host's own scroll view says itself when it has moved. An observer of its offset costs a
/// frame 0.08 ms on an iPad with an M1.
@MainActor func uniformScrollHook(_ scroll: SceneScroll) {
  guard let host = scroll.host else { return }
  UniformPages.of(host)?.scrolled(UInt32(clamping: scroll.tag), view: scroll)
}

@MainActor func uniformFollow(_ view: UIView, _ moved: @escaping @MainActor (UIView) -> Void)
  -> NSObjectProtocol?
{
  if view is SceneScroll { return nil }
  return (view as? UIScrollView)?.observe(\.contentOffset) { scroll, _ in
    MainActor.assumeIsolated { moved(scroll) }
  }
}

/// What the page draws of a node, by itself.
@MainActor func uniformStill(
  _ host: SessionView, _ node: UInt32, _ size: CGSize, _ scale: CGFloat, whole: Bool
) -> UIImage? {
  let dark = host.traitCollection.userInterfaceStyle == .dark
  let still = UniformPages.of(host)?.still(node, size, scale: scale, dark: dark, whole: whole)
  return still.map { UIImage(cgImage: $0, scale: scale, orientation: .up) }
}

/// UIKit is about to put up a dialog.
@MainActor func sheetComesHook(_ host: SessionView) { UniformPages.of(host)?.expectSheet() }

private let previewLift = NSObject()

/// Has the view of an element show its drawing for as long as UIKit has this preview of it.
@MainActor func liftPreview(_ host: SessionView, _ node: UInt32, _ preview: NSObject) {
  let key = Unmanaged.passUnretained(previewLift).toOpaque()
  let lift = UniformLift(host, [node], now: true)
  objc_setAssociatedObject(preview, key, lift, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func uniformLook(_ host: SessionView, _ view: UIView, _ last: UniformLook?)
  -> UniformLook
{
  let traits = view.traitCollection
  // Past a round corner, or where the view ends within the one around it, another colour is behind.
  let isWhole =
    view === host
    || view.layer.cornerRadius == 0
      && view.frame.insetBy(dx: -0.5, dy: -0.5).contains(view.superview?.bounds ?? .zero)
  var behind: [UIColor] = isWhole ? [] : [.clear]
  var at: UIView? = view
  while let view = at {
    if let colour = view.backgroundColor { behind.append(colour) }
    at = view === host ? nil : view.superview
  }
  if let last, last.traits === traits, last.behind == behind { return last }
  return UniformLook(
    scale: traits.displayScale, dark: traits.userInterfaceStyle == .dark,
    ground: isWhole ? uniformGround(host, view) : 0, traits: traits, behind: behind)
}

@MainActor private func uniformGround(_ host: SessionView, _ view: UIView) -> UInt32 {
  var at: UIView? = view
  while let view = at {
    if let colour = view.backgroundColor?.resolvedColor(with: view.traitCollection) {
      var (red, green, blue, alpha) = (CGFloat(), CGFloat(), CGFloat(), CGFloat())
      guard colour.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return 0 }
      if alpha == 1 { return uniformColour(red, green, blue) }
      if alpha > 0 { return 0 }
    }
    at = view === host ? nil : view.superview
  }
  return 0
}

extension ExactScenePaint {
  /// Leaves the corners, which also clip what is in the box.
  mutating func removeInk() {
    (background_light, background_dark) = (0, 0)
    (top, right, bottom, left) = (0, 0, 0, 0)
  }
}

/// The layer of a text view. It holds a selection, and no picture while there is none.
final class UniformTextLayer: CALayer {
  private var view: GlyphTextView? { delegate as? GlyphTextView }
  override func display() {
    if view?.selectedRange == nil { contents = nil } else { super.display() }
  }
  override func draw(in context: CGContext) { view?.drawSelection(in: context) }
}

// An app with text that can be selected links the concrete overload.
@inline(__always) private func isParagraph<T: UIView>(_: T) -> Bool { false }
// So does one with text that can be pressed.
@MainActor private func controlLabel(_: some UIView) -> UILabel? { nil }

/// An app without a colour of the system's has nothing that a raised contrast changes.
@MainActor private func readContrast(_: some NSObject) {}

/// UIKit's engine gives its revisions to the main thread alone.
@MainActor func shareUniform(
  _: UnsafeMutableRawPointer, _: UnsafeMutableRawPointer, _: UnsafeMutableRawPointer
) {}
