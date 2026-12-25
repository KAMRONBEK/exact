extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong owner")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while true {
        window.layoutIfNeeded()
        if ready() { return }
        if Date() > deadline { fatalError("waiting for \(label)") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    until("mount") { find("edge") != nil }
    guard let edge = find("edge"), let field = host.views[edge] as? SceneTextAreaScroll
    else { fatalError("missing edge editor") }
    guard let boxed = find("boxed"), let box = host.views[boxed] as? SceneTextAreaScroll,
      let layer = box.layer
    else { fatalError("missing boxed editor") }
    box.updateLayer()
    guard macCGColorMatchesRGBA(layer.backgroundColor, 0x3366_99ff),
      macCGColorMatchesRGBA(layer.borderColor, 0x1122_33ff),
      layer.borderWidth == 2, layer.cornerRadius == 9
    else { fatalError("the text area lost its own box: \(layer)") }
    var ring = ExactScenePaint()
    (ring.top, ring.right, ring.bottom, ring.left) = (1, 1, 1, 1)
    (ring.top_left_x, ring.top_right_x, ring.bottom_right_x, ring.bottom_left_x) = (13, 13, 13, 13)
    (ring.top_left_y, ring.top_right_y, ring.bottom_right_y, ring.bottom_left_y) = (13, 13, 13, 13)
    (ring.top_light, ring.right_light, ring.bottom_light, ring.left_light) = (255, 255, 255, 255)
    (ring.top_dark, ring.right_dark, ring.bottom_dark, ring.left_dark) = (255, 255, 255, 255)
    let outlined = SceneBoxView(nodeId: 0, frame: NSRect(x: 0, y: 0, width: 80, height: 60))
    outlined.paint = ring
    for (height, curve) in [(60, .continuous), (30, .circular), (60, .continuous), (26, .circular)]
      as [(CGFloat, CALayerCornerCurve)]
    {
      outlined.setFrameSize(NSSize(width: 80, height: height))
      outlined.updateLayer()
      guard let shape = outlined.fillLayer, shape.borderWidth == 1, shape.cornerCurve == curve
      else { fatalError("the border of a box \(height) points high leaves a line") }
    }
    let original = host.additionalSafeAreaInsets
    // A window corner can add clearance even with a zero safe area.
    let reference = NSTextView.scrollableTextView()
    reference.borderType = .noBorder
    reference.frame = field.frame
    field.superview!.addSubview(reference, positioned: .below, relativeTo: field)
    let edgeSelection = NSRange(location: 0, length: 1)
    field.textArea.setSelectedRange(edgeSelection)
    for extra: CGFloat in [20, 12.5, 0] {
      host.additionalSafeAreaInsets.bottom = extra
      until("edge padding") {
        guard let snapshot = host.snapshot else { return false }
        return macFieldInsets(snapshot, edge).bottom == extra + 5
      }
      let clip = field.contentView.contentInsets.bottom
      let text = field.textArea.textContainerInset.height * 2 - field.textArea.textContainerOrigin.y
      let native = reference.contentView.contentInsets.bottom
      guard clip >= extra, clip == native, text == 5,
        field.safeAreaInsets.bottom == extra, field.textArea.selectedRange() == edgeSelection
      else {
        fatalError(
          "edge padding: reference \(native), clip \(clip), text \(text), safe \(field.safeAreaInsets), frame \(field.frame) host \(host.bounds)"
        )
      }
    }
    reference.removeFromSuperview()
    host.additionalSafeAreaInsets = original
  }
}
