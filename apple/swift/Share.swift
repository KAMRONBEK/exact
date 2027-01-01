import LinkPresentation
import UIKit

@MainActor private func barPopoverSource(_ item: some UIBarButtonItem)
  -> UIPopoverPresentationControllerSourceItem
{ item }

@MainActor func shareCommands(_: SessionView) -> AppleShareDecoder {
  AppleShareDecoder()
}

extension SessionView {
  @inline(__always) fileprivate func observeShare<T>(_: T, _: UIActivityViewController?) {}

  @inline(__always) fileprivate func sharingBarItem<T>(_: T, in _: UIWindow) -> (
    UIViewController, UIBarButtonItem
  )? { nil }
}

/// What the sheet shows for an item: the chosen preview, or else the item itself.
@MainActor func shareMetadata(_ value: Any?, _ title: String, _ preview: UIImage?)
  -> LPLinkMetadata?
{
  guard !title.isEmpty || preview != nil else { return nil }
  let metadata = LPLinkMetadata()
  if !title.isEmpty { metadata.title = title }
  if let url = value as? URL {
    metadata.originalURL = url
    metadata.url = url
  }
  if let image = preview ?? (value as? UIImage) {
    let provider = NSItemProvider(object: sharePreview(image))
    if !title.isEmpty { provider.suggestedName = title }
    metadata.imageProvider = provider
    metadata.iconProvider = provider
  }
  return metadata
}

@MainActor private final class ActivityItem: NSObject, UIActivityItemSource {
  let value: Any
  let title: String
  let preview: UIImage?

  init(_ value: Any, _ title: String, _ preview: UIImage?) {
    self.value = value
    self.title = title
    self.preview = preview
  }

  func activityViewControllerLinkMetadata(_: UIActivityViewController) -> LPLinkMetadata? {
    shareMetadata(value, title, preview)
  }

  func activityViewControllerPlaceholderItem(_: UIActivityViewController) -> Any { value }

  func activityViewController(
    _: UIActivityViewController, itemForActivityType _: UIActivity.ActivityType?
  ) -> Any? { value }

  func activityViewController(
    _: UIActivityViewController, subjectForActivityType _: UIActivity.ActivityType?
  ) -> String { title }
}

extension AppleShareDecoder {
  @MainActor mutating func apply(_ host: SessionView, _ kind: UInt32, _ argument: UInt32) {
    let request = read(kind, argument)
    guard kind == 15 else { return }
    let ticket = takeTicket()
    guard let request, let (presenter, sheet) = request.activity(in: host, ticket: ticket) else {
      host.observeShare(ticket, nil)
      AppleShareDecoder.refused()
      return
    }
    presenter.present(sheet, animated: true)
  }
}

@MainActor private func shareLayer<T>(_: T, _: UInt32) -> CALayer? { nil }
@MainActor private func outerShadowLayers(_: some UIView, _: UInt32) -> [CALayer] { [] }
@MainActor private func presentedRouteView(_: some UIView) -> UIView? { nil }

@MainActor private func templateScale<T>(_: T, _: UInt32) -> CGFloat? { nil }

@MainActor private func templateRenderer<T>(
  _: T, _: UInt32, _: CGFloat, ready: (UIView) -> Bool
) -> (() -> UIImage)? { nil }

@MainActor private struct SharePictureSource {
  /// The view that a popover can point at, and the box in it that a picture without a view fills.
  let anchor: (view: UIView, box: CGRect?)
  let render: () -> UIImage

  init?(_ host: SessionView, _ id: UInt32, _ window: UIWindow) {
    if let scene = host.snapshot, let scale = templateScale(scene, id) {
      guard let draw = templateRenderer(host, id, scale, ready: pictureReady) else { return nil }
      anchor = (host, nil)
      render = draw
      return
    }
    if let view = host.mountedPictureView(id, in: window) {
      guard pictureReady(view) else { return nil }
      anchor = (view, nil)
      render = { renderSharePicture(view, host.drawnPicture(id, view)) }
      return
    }
    guard host.views[id] == nil, let scene = host.snapshot,
      let (parent, frame) = host.placement(id), parent.window === window, !frame.isEmpty
    else { return nil }
    var ancestor: UIView? = parent
    while let view = ancestor {
      if view.isHidden || view.alpha <= 0 { return nil }
      ancestor = view.superview
    }
    let layers = scene.pictureParts(
      id, in: parent.layer.sublayers ?? [], view: { host.views[$0]?.layer },
      paint: { outerShadowLayers(host, $0) + [shareLayer(host, $0)].compactMap { $0 } }
    )
    .filter { !hiddenForPicture($0) && $0.opacity > 0 }
    .sorted { $0.zPosition < $1.zPosition }
    let scale = parent.traitCollection.displayScale
    let drawn = host.drawnPicture(id, frame.size, scale, whole: false)
    guard drawn != nil || !layers.isEmpty,
      layers.allSatisfy({ ($0.delegate as? UIView).map(pictureReady) ?? true })
    else { return nil }
    anchor = (parent, frame)
    render = {
      let format = UIGraphicsImageRendererFormat.preferred()
      format.scale = scale
      return UIGraphicsImageRenderer(bounds: frame, format: format).image { output in
        drawn?.draw(at: frame.origin)
        for layer in layers { draw(layer, in: output.cgContext) }
      }
    }
  }
}

/// Draws a layer where its superlayer shows it.
@MainActor private func draw(_ layer: CALayer, in context: CGContext) {
  showForPicture(layer)
  context.saveGState()
  defer { context.restoreGState() }
  let bounds = layer.bounds
  context.translateBy(x: layer.position.x, y: layer.position.y)
  context.concatenate(layer.affineTransform())
  context.translateBy(
    x: -bounds.minX - layer.anchorPoint.x * bounds.width,
    y: -bounds.minY - layer.anchorPoint.y * bounds.height)
  if let view = layer.delegate as? UIView {
    renderSharePicture(view).draw(in: bounds)
    // UIKit's picture of a view ends at its bounds. The layer adds only what overflows them,
    // because it ignores the `zPosition` of its sublayers.
    context.addRect(context.boundingBoxOfClipPath)
    context.addRect(bounds)
    context.clip(using: .evenOdd)
  }
  layer.render(in: context)
}

@inline(__always) private func hiddenForPicture(_ layer: some CALayer) -> Bool { layer.isHidden }
@inline(__always) private func showForPicture(_: some CALayer) {}

extension AppleShareDecoder.Request {
  @MainActor func activity(in host: SessionView, ticket: UInt64? = nil) -> (
    UIViewController, UIActivityViewController
  )? {
    // A fullscreen route can leave the session view outside the window.
    let page = host.window == nil ? presentedRouteView(host) : host
    guard let page, let window = page.window, !window.isHidden,
      var items = initialItems()
    else { return nil }
    func mounted(_ id: UInt32) -> UIView? { host.mountedPictureView(id, in: window) }
    var owner = origin.flatMap(mounted)
    var source = owner.flatMap { visible($0, in: window) == nil ? nil : ($0, nil as CGRect?) }
    var images: [SharePictureSource] = []
    for id in pictures {
      guard let image = SharePictureSource(host, id, window) else { return nil }
      images.append(image)
      let (view, box) = image.anchor
      // An offscreen report can use the detached session view as its anchor.
      guard view.window === window else { continue }
      if owner == nil { owner = view }
      if source == nil, let shown = visible(view, box, in: window) {
        source = (view, box == nil ? nil : shown)
      }
    }
    let shown = preview.node.flatMap { SharePictureSource(host, $0, window) }
    guard preview.node == nil || shown != nil else { return nil }
    let bar = origin.flatMap { host.sharingBarItem($0, in: window) }
    var responder: UIResponder? = source?.0 ?? owner ?? page
    while let next = responder, !(next is UIViewController) { responder = next.next }
    guard let presenter = bar?.0 ?? (responder as? UIViewController),
      let container = presenter.viewIfLoaded, container.window === window,
      !presenter.isBeingDismissed, !presenter.isBeingPresented,
      presenter.presentedViewController == nil
    else { return nil }
    for image in images { items.append(image.render()) }
    let retire: (@MainActor () -> Void)?
    do {
      retire = try files.insert(
        into: &items, pictures: images.count, mac: false, item: files.activityFile)
    } catch {
      return nil
    }
    guard !items.isEmpty else { return nil }
    let picture = shown?.render()
    let sheet =
      excerpt.sheet(items, title, picture)
      ?? UIActivityViewController(
        activityItems: items.map { ActivityItem($0, title, picture) }, applicationActivities: nil)
    if let popover = sheet.popoverPresentationController {
      anchor(popover, in: container, source: source?.0, box: source?.1, button: bar?.1)
    }
    host.observeShare(ticket, sheet)
    if let retire {
      let answer = sheet.completionWithItemsHandler
      sheet.completionWithItemsHandler = { @Sendable activity, completed, returned, error in
        DispatchQueue.main.async { retire() }
        answer?(activity, completed, returned, error)
      }
    }
    return (presenter, sheet)
  }

  /// The part of a view, or of a box in it, that no ancestor and not the window cuts off.
  @MainActor private func visible(_ source: UIView, _ box: CGRect? = nil, in window: UIView)
    -> CGRect?
  {
    var rect = box ?? source.bounds
    var view = source
    if box != nil, view.clipsToBounds || view is UIScrollView {
      rect = rect.intersection(view.bounds)
    }
    while view !== window {
      guard !rect.isEmpty, let parent = view.superview else { return nil }
      rect = view.convert(rect, to: parent)
      if parent.clipsToBounds || parent is UIScrollView {
        rect = rect.intersection(parent.bounds)
      }
      view = parent
    }
    rect = rect.intersection(window.bounds)
    return rect.isEmpty ? nil : source.convert(rect, from: window)
  }

  @MainActor func anchor(
    _ popover: UIPopoverPresentationController, in container: UIView,
    source: UIView?, box: CGRect? = nil, button: UIBarButtonItem?
  ) {
    if let button {
      popover.sourceItem = barPopoverSource(button)
    } else if let source, let box {
      popover.sourceView = source
      popover.sourceRect = box
    } else if let source {
      popover.sourceItem = source
    } else {
      popover.sourceView = container
      popover.sourceRect = CGRect(
        x: container.bounds.midX, y: container.bounds.midY, width: 1, height: 1)
      popover.permittedArrowDirections = []
    }
  }
}

/// Keep the preview small. The selected service still receives the original picture.
@MainActor func sharePreview(_ image: UIImage) -> UIImage {
  let length = max(image.size.width, image.size.height)
  guard length * image.scale > 192 else { return image }
  let ratio = 192 / length
  let size = CGSize(
    width: max(1, round(image.size.width * ratio)), height: max(1, round(image.size.height * ratio))
  )
  let format = UIGraphicsImageRendererFormat.preferred()
  format.scale = 1
  return UIGraphicsImageRenderer(size: size, format: format).image { _ in
    image.draw(in: CGRect(origin: .zero, size: size))
  }
}
