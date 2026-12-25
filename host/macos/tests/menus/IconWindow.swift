extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView, let menus = host.menuHostStorage as? MacMenuHost,
      let status = menus.statusStorage as? MacStatusItems,
      let shape = host.testIds.first(where: { $0.value == "shape" })?.key,
      let photo = host.testIds.first(where: { $0.value == "photo" })?.key,
      let button = status.items[shape]?.button
    else { fatalError("missing status icons") }
    let deadline = Date(timeIntervalSinceNow: 3)
    while macImagesPending(host), Date() < deadline {
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
    }
    func checkIcon(_ button: NSStatusBarButton?, _ label: String) {
      guard let button, button.title.isEmpty, button.toolTip == label, let image = button.image,
        image.isTemplate, let data = image.tiffRepresentation,
        let rep = NSBitmapImageRep(data: data),
        let center = rep.colorAt(x: rep.pixelsWide / 2, y: rep.pixelsHigh / 2),
        center.alphaComponent > 0
      else { fatalError("missing \(label) pixels") }
    }
    let red = host.testIds.first { $0.value == "red" }!.key
    func layers(_ layer: CALayer) -> Int {
      (layer.contents == nil ? 0 : 1)
        + (layer.sublayers ?? []).reduce(0) { $0 + 1 + layers($1) }
    }
    func drawings(_ view: NSView) -> [SceneDrawingView] {
      view.subviews.reduce(into: [(view as? SceneDrawingView)].compactMap { $0 }) {
        $0 += drawings($1)
      }
    }
    for id in [shape, red] {
      guard let source = host.views[id], let drawing = drawings(source).first,
        layers(drawing.layer!) == 0
      else { fatalError("the hidden source of an icon keeps its layers") }
    }
    for (id, name) in [(shape, "Shape"), (red, "Red")] {
      checkIcon(status.items[id]?.button, name)
      // The shape leaves the bottom of its canvas empty.
      let rep = NSBitmapImageRep(data: status.items[id]!.button!.image!.tiffRepresentation!)!
      let (column, unit) = (rep.pixelsWide / 2, rep.pixelsHigh / 16)
      guard rep.colorAt(x: column, y: 3 * unit)!.alphaComponent > 0,
        rep.colorAt(x: column, y: 13 * unit)!.alphaComponent == 0
      else { fatalError("\(name) is upside down") }
    }
    checkIcon(status.items[photo]?.button, "Photo")
    button.performClick(nil)
    guard status.items[photo] == nil else { fatalError("hidden icon remains") }
    button.performClick(nil)
    checkIcon(status.items[photo]?.button, "Photo")
  }
}
