extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    let sheet = host.views[id("sheet")]!
    func check(dark: Bool, cleared: Bool = false) {
      window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
      window.displayIfNeeded()
      let image = sheet.bitmapImageRepForCachingDisplay(in: sheet.bounds)!
      sheet.cacheDisplay(in: sheet.bounds, to: image)
      let scale = CGFloat(image.pixelsWide) / sheet.bounds.width
      var reference = Set<Int>()
      for name in ["plain", "edge", "both"] {
        let view = host.views[id(name)]!
        let row = sheet.convert(view.bounds, from: view)
        let top = Int(row.minY * scale)
        var fill = Set<Int>()
        var outline = 0
        var shadow = 0
        var fillLeft = image.pixelsWide
        var strokeLeft = image.pixelsWide
        var fillRight = 0
        var strokeRight = 0
        for y in top..<Int(row.maxY * scale) {
          for x in 0..<image.pixelsWide {
            let pixel = image.colorAt(x: x, y: y)!.usingColorSpace(.sRGB)!
            let (r, g, b) = (pixel.redComponent, pixel.greenComponent, pixel.blueComponent)
            if CGFloat(x) > (row.minX + 85) * scale {
              if min(r, g, b) > 0.2 { shadow += 1 }
            } else {
              if g > 0.95 {
                fill.insert((y - top) * image.pixelsWide + x)
                fillLeft = min(x, fillLeft)
                fillRight = max(x, fillRight)
              }
              if (dark ? b - r : r - b) > 0.8 {
                outline += 1
                strokeLeft = min(x, strokeLeft)
                strokeRight = max(x, strokeRight)
              }
            }
          }
        }
        if name == "plain" { reference = fill }
        print(name, dark, fill.count, outline, shadow)
        precondition(reference.count > 200 && reference == fill, "stroke changed the caption fill")
        let outlined = name == "both" || (name == "edge" && !cleared)
        precondition(outlined ? outline > 400 : outline == 0, "wrong outline")
        if outlined {
          precondition(CGFloat(fillLeft - strokeLeft) >= 4 * scale, "clipped leading stroke")
          precondition(CGFloat(strokeRight - fillRight) >= 4 * scale, "clipped trailing stroke")
        }
        precondition(name == "both" ? shadow > 200 : shadow == 0, "wrong shadow")
      }
    }
    check(dark: false)
    check(dark: true)
    precondition(host.performAccessiblePress(id("clear")))
    check(dark: true, cleared: true)
  }
}
