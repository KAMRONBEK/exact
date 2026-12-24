import AppKit

// NSPopover sizes this view in window points. Its content keeps session points.
// In an app with fields it also takes a press on blank space, which AppKit's views would keep.
final class MacPagePopover: NSView {
  let zooms: Bool
  var factor: CGFloat = 1
  // The content's own shadow can stand in this view too.
  private weak var content: NSView?

  init(_ content: NSView, zooms: Bool) {
    self.zooms = zooms
    super.init(frame: .zero)
    self.content = content
    addSubview(content)
  }

  required init?(coder: NSCoder) { nil }

  override func setFrameSize(_ points: NSSize) {
    super.setFrameSize(points)
    setBoundsSize(NSSize(width: points.width / factor, height: points.height / factor))
    fit()
  }

  override func layout() {
    super.layout()
    // Auto Layout can assign the window size again during a popover resize.
    fit()
  }

  private func fit() {
    if content?.superview === self { content?.frame = bounds }
  }
}

func macPopoverContent(_ host: SessionView, _ content: NSView, _ anchor: NSView) -> NSView {
  MainActor.assumeIsolated {
    let zooms = anchor.window === host.window
    guard MacPagePopover.endsEdit || zooms else { return content }
    let size = content.frame.size
    let container = MacPagePopover(content, zooms: zooms)
    if container.zooms { container.factor = host.pageZoom.factor }
    container.setFrameSize(container.zooms ? host.pageZoom.points(size) : size)
    return container
  }
}

@MainActor func zoomMacPresentations(_ host: SessionView) {
  guard let dialogs = host.dialogHostStorage as? MacDialogHost else { return }
  for pop in dialogs.nativePopovers.popovers {
    guard let container = pop.contentViewController?.view as? MacPagePopover, container.zooms
    else { continue }
    container.factor = host.pageZoom.factor
    pop.contentSize = host.pageZoom.points(container.bounds.size)
  }
}
