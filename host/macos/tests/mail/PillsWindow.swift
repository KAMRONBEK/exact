extension ExactMacAppDelegate {
  /// Compares the pure red parts of each paragraph, line by line, with the widths of its text.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    window.layoutIfNeeded()
    window.displayIfNeeded()
    let mono = NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)
    let height = mono.ascender - mono.descender

    func paragraph(_ name: String) -> SceneTextView {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        let view = host.views[id] as? SceneTextView
      else { fatalError("no paragraph \(name)") }
      view.updateLayer(allowDefer: false)
      return view
    }
    /// In points from the top left corner of the line, and which upper corners are round.
    func pills(_ name: String) -> [(box: CGRect, left: Bool, right: Bool)] {
      let view = paragraph(name)
      guard let image = (view.trimInk ?? view.layer)?.contents
      else { fatalError("\(name) drew nothing") }
      let bitmap = NSBitmapImageRep(cgImage: image as! CGImage)
      let scale = CGFloat(bitmap.pixelsHigh) / view.bitmapHeight
      func red(_ x: Int, _ y: Int) -> Bool {
        guard let color = bitmap.colorAt(x: x, y: y) else { return false }
        return color.alphaComponent > 0.9 && color.redComponent > 0.9 && color.greenComponent < 0.2
      }
      return (0..<max(1, Int(view.bounds.height / 22))).compactMap { line in
        var box = CGRect.null
        for y in Int(CGFloat(line) * 22 * scale)..<Int(CGFloat(line + 1) * 22 * scale) {
          for x in 0..<bitmap.pixelsWide where red(x, y) {
            box = box.union(CGRect(x: x, y: y, width: 1, height: 1))
          }
        }
        guard !box.isNull else { return nil }
        for y in [Int(box.minY) - 1, Int(box.maxY)] where (0..<bitmap.pixelsHigh).contains(y) {
          guard let edge = bitmap.colorAt(x: Int(box.midX), y: y), edge.redComponent > 0.5,
            edge.alphaComponent > 0.05
          else { continue }
          fatalError("\(name) has a soft edge in line \(line)")
        }
        return (
          CGRect(
            x: box.minX / scale, y: box.minY / scale - CGFloat(line) * 22,
            width: box.width / scale, height: box.height / scale),
          !red(Int(box.minX), Int(box.minY)), !red(Int(box.maxX) - 1, Int(box.minY))
        )
      }
    }
    /// Whether the letters stand in front of the pills on the screen.
    func hasLetters(_ name: String) -> Bool {
      let view = paragraph(name)
      let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
      view.cacheDisplay(in: view.bounds, to: bitmap)
      return (0..<bitmap.pixelsHigh).contains { y in
        (0..<bitmap.pixelsWide).contains { x in
          guard let color = bitmap.colorAt(x: x, y: y) else { return false }
          return color.alphaComponent > 0.9 && color.redComponent < 0.2
            && (1...6).contains { bitmap.colorAt(x: max(0, x - $0), y: y)?.redComponent ?? 0 > 0.9 }
        }
      }
    }
    func width(_ text: String, _ font: NSFont) -> CGFloat {
      (text as NSString).size(withAttributes: [.font: font]).width
    }
    func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) <= 1 }

    // "Run exact check and then" / "exact build macos --" / "release now"
    let body = NSFont.systemFont(ofSize: 14)
    let check = width("exact check", mono)
    let build = width("exact build macos --", mono)
    let release = width("release", mono)
    for name in ["left", "center", "reader"] {
      let shown = pills(name)
      guard shown.count == 3 else { fatalError("\(name) has pills \(shown)") }
      // The second element wraps, so its two parts are round at one end only.
      for (line, (expected, left, right)) in [
        (check, true, true), (build, true, false), (release, false, true),
      ].enumerated() {
        let pill = shown[line]
        guard near(pill.box.width, expected), near(pill.box.height, height),
          pill.box.minY > 0.5, pill.box.maxY < 21.5
        else { fatalError("\(name) paints \(pill) in line \(line), wanted \(expected)") }
        guard pill.left == left, pill.right == right
        else { fatalError("\(name) has the wrong round ends in line \(line): \(pill)") }
      }
      let start = name == "center" ? (190 - build) / 2 : 0
      guard near(shown[1].box.minX, start) else { fatalError("\(name) starts at \(shown[1])") }
      guard name == "center" || near(shown[0].box.minX, width("Run ", body))
      else { fatalError("\(name) starts at \(shown[0])") }
    }
    guard let reader = MacParagraph.reader(paragraph("reader")),
      reader.string == "Run exact check and then exact build macos --release now"
    else { fatalError("the reader lost its text") }
    let view = paragraph("reader")
    guard reader.textStorage!.isEqual(to: view.readerText(view.label!))
    else { fatalError("the reader takes its unchanged text again") }
    for name in ["reader", "trimmed"] {
      guard hasLetters(name) else { fatalError("the pills of \(name) hide its text") }
    }

    // The box below the letters ends at the baseline, but not the pill.
    let trimmed = pills("trimmed")
    let large = NSFont.monospacedSystemFont(ofSize: 18, weight: .regular)
    guard trimmed.count == 1, near(trimmed[0].box.height, large.ascender - large.descender)
    else { fatalError("a trimmed paragraph cuts its pill: \(trimmed)") }
    let ink = paragraph("trimmed")
    guard let pill = ink.trimInk, let letters = MacParagraph.reader(ink)?.layer,
      pill.zPosition < letters.zPosition
    else { fatalError("a trimmed paragraph paints its pill over its text") }
    guard pill.frame.maxY >= ink.bounds.height - large.descender
    else { fatalError("the pill has no room below the baseline: \(pill.frame)") }

    // One box for the element, so its first letters stand in a corner of the tall one.
    let mixed = pills("mixed")
    let tall = NSFont.systemFont(ofSize: 16)
    guard mixed.count == 1, near(mixed[0].box.height, tall.ascender - tall.descender),
      !mixed[0].left, !mixed[0].right
    else { fatalError("two font sizes make two boxes: \(mixed)") }

    let nested = pills("nested")
    guard nested.count == 1, near(nested[0].box.minX, 0),
      near(nested[0].box.width, width("outer", mono))
    else { fatalError("the nearest background is not the one that shows: \(nested)") }

    let space = pills("space")
    guard space.count == 2, near(space[0].box.width, width("exact build", mono)),
      near(space[1].box.width, width("macos", mono))
    else { fatalError("the space at a wrap has a background: \(space)") }

    let short = pills("short")
    // The last line fits more letters before its ellipsis than it holds when it wraps.
    guard short.count == 2, short[1].box.minX < 1, short[1].box.maxX > build + 4,
      short[1].box.maxX < 190 - width("\u{2026}", mono) + 1
    else { fatalError("a shortened pill does not end at its ellipsis: \(short)") }
    guard short[1].left, !short[1].right
    else { fatalError("a pill that goes on behind its ellipsis has a round end: \(short)") }
    // Right to left, the element starts at the right and ends at the left of the last line.
    let hebrew = pills("hebrew").map { [$0.left, $0.right] }
    guard hebrew == [[false, true], [true, false]]
    else { fatalError("a pill from right to left has the wrong round ends: \(pills("hebrew"))") }
    let cut = pills("cut")
    guard cut.count == 2, cut[1].left, !cut[1].right
    else { fatalError("a pill that goes on in a hidden line has a round end: \(cut)") }
    guard pills("hidden").isEmpty else { fatalError("a hidden pill shows \(pills("hidden"))") }

    let turn = host.testIds.first { $0.value == "turn" }!.key
    for count in [0, 1, 0] {
      let limit = Date().addingTimeInterval(8)
      while pills("turned").count != count {
        guard Date() < limit else { fatalError("a changed background shows \(pills("turned"))") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
      precondition(host.performAccessiblePress(turn))
    }
  }
}
