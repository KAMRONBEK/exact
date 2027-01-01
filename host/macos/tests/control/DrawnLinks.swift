private final class Follower: NSObject, NSTextViewDelegate {
  var followed: [URL] = []
  func textView(_: NSTextView, clickedOnLink link: Any, at _: Int) -> Bool {
    if let link = link as? URL { followed.append(link) }
    return true
  }
}

extension ExactMacAppDelegate {
  /// AppKit follows a link where the renderer draws it. A text's view shows nothing of its own but a
  /// selection, also that of a text that can be pressed. AppKit draws columns, with the renderer's
  /// font for the letters that lie on their side.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    NSApp.finishLaunching()
    guard let window, let host = sessionView else { fatalError("no window") }
    func check(_ ok: Bool, _ what: String) { if !ok { fatalError(what) } }
    func pump(_ seconds: Double, until done: () -> Bool = { false }) {
      let deadline = Date().addingTimeInterval(seconds)
      while !done(), Date() < deadline {
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    window.appearance = NSAppearance(named: .aqua)
    pump(8) { !host.testIds.isEmpty }
    let id = host.testIds.first { $0.value == "links" }!.key
    guard let view = host.views[id] as? SceneTextView, let reader = MacParagraph.reader(view),
      let lines = ExglWire.decodeWire(host.snapshot!.sideText(id, .glyphlines))
    else { fatalError("no reader") }
    check(lines.lines.count > 1, "the text is on one line")

    let words = "the lake" as NSString
    let place = (reader.string as NSString).range(of: words as String)
    for at in [place.location, NSMaxRange(place) - 1] {
      let screen = reader.firstRect(
        forCharacterRange: NSRange(location: at, length: 1), actualRange: nil)
      let native = reader.convert(window.convertFromScreen(screen), from: nil)
      let drawn = lines.selectionRects(for: at..<at + 1)[0]
      let apart = [native.minX - drawn.minX, native.midY - drawn.midY].map(abs).max()!
      check(apart < 1, "\(native) is not where \(drawn) is")
    }

    /// The colours of a view's own pixels, in all of it or left of a place.
    func shown(_ reader: NSView, until end: CGFloat = .infinity) -> Set<UInt32> {
      // Four pixels a point, so that some are covered whole.
      let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(reader.bounds.width) * 4,
        pixelsHigh: Int(reader.bounds.height) * 4, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
      )!.retagging(with: .sRGB)!
      bitmap.size = reader.bounds.size
      reader.cacheDisplay(in: reader.bounds, to: bitmap)
      var colours: Set<UInt32> = []
      let wide = bitmap.size.width
      let columns = Int(min(end, wide) / wide * CGFloat(bitmap.pixelsWide))
      for y in 0..<bitmap.pixelsHigh {
        for x in 0..<columns {
          let colour = bitmap.colorAt(x: x, y: y)!
          let parts = [colour.redComponent, colour.greenComponent, colour.blueComponent]
          if colour.alphaComponent > 0 {
            colours.insert(parts.reduce(0) { $0 << 8 | UInt32(($1 * 255).rounded()) })
          }
        }
      }
      return colours
    }
    let option = host.views[host.testIds.first { $0.value == "option" }!.key]!
    for view in [reader, option] {
      check(shown(view).isEmpty, "a view draws over the renderer: \(shown(view))")
    }
    reader.setSelectedRange(place)
    pump(0.2)
    check(
      shown(reader).contains(0x0000ee), "the selected link has another colour: \(shown(reader))")
    let start = lines.selectionRects(for: place.location..<NSMaxRange(place))[0].minX
    check(shown(reader, until: start - 1).isEmpty, "the view draws what is not selected")
    reader.setSelectedRange(NSRange())

    let follower = Follower()
    reader.delegate = follower
    let rect = lines.selectionRects(for: place.location..<NSMaxRange(place))[0]
    let at = reader.convert(CGPoint(x: rect.midX, y: rect.midY), to: nil)
    let events = [NSEvent.EventType.leftMouseDown, .leftMouseUp].map {
      NSEvent.mouseEvent(
        with: $0, location: at, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber,
        context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
    }
    NSApp.postEvent(events[1], atStart: false)
    let hit = host.contentHit(at: at)
    check(hit === reader, "\(String(describing: hit)) takes the press")
    hit?.mouseDown(with: events[0])
    pump(2) { !follower.followed.isEmpty }
    check(
      follower.followed == [URL(string: "https://example.org/lake")!], "\(follower.followed)")

    let columns = host.views[host.testIds.first { $0.value == "columns" }!.key] as! SceneTextView
    let label = columns.label!
    let column = macColumns(columns.readerText(label), label.font, nil, 160).lines[0]
    let drawn = (CTLineGetGlyphRuns(column) as! [CTRun]).map {
      (CTRunGetAttributes($0) as NSDictionary)[kCTFontAttributeName] as! NSFont
    }
    let selected = MacParagraph.reader(columns)!.textStorage!
    let held = [0, 4].map { selected.attribute(.font, at: $0, effectiveRange: nil) as! NSFont }
    for fonts in [[drawn.first!, drawn.last!], held] {
      let own = fonts.map { $0.familyName == "Explain Sans" }
      check(own == [false, true], "a column is in \(fonts)")
    }
    window.orderOut(nil)
  }
}
