/// Drives a text's pills through a loaded and a missing picture, a new label, a copy and the dark
/// appearance.
extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    // A release build drops the message of a failed precondition.
    var failures: [String] = []
    func check(_ holds: Bool, _ claim: @autoclosure () -> String, line: UInt = #line) {
      if !holds { failures.append("line \(line): \(claim())") }
    }
    window.appearance = NSAppearance(named: .aqua)
    func until(_ label: @autoclosure () -> String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label()) after \(failures)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> SceneTextView { host.views[find(name)!] as! SceneTextView }
    func placed(_ name: String) -> NSAttributedString {
      placeAtoms(text(name).readerText(text(name).label!), text(name))
    }
    func pills(_ text: NSAttributedString) -> [AtomPill] {
      (0..<text.length).compactMap {
        text.attribute(.attachment, at: $0, effectiveRange: nil) as? AtomPill
      }
    }
    typealias Pixel = (x: Int, r: Int, g: Int, b: Int, a: Int)
    /// The pixels of a drawing at one a point.
    func pixels(_ size: CGSize, _ draw: (CGContext) -> Void) -> [Pixel] {
      let (width, height) = (Int(ceil(size.width)), Int(ceil(size.height)))
      var bytes = [UInt8](repeating: 0, count: width * height * 4)
      bytes.withUnsafeMutableBytes {
        let context = CGContext(
          data: $0.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        draw(context)
      }
      return stride(from: 0, to: bytes.count, by: 4).map {
        (
          $0 / 4 % width, Int(bytes[$0]), Int(bytes[$0 + 1]), Int(bytes[$0 + 2]), Int(bytes[$0 + 3])
        )
      }
    }
    func drawn(_ name: String) -> [Pixel] {
      let view = text(name)
      if let reader = MacParagraph.reader(view) {
        let bitmap = reader.bitmapImageRepForCachingDisplay(in: reader.bounds)!
        reader.cacheDisplay(in: reader.bounds, to: bitmap)
        return pixels(reader.bounds.size) {
          $0.draw(bitmap.cgImage!, in: CGRect(origin: .zero, size: reader.bounds.size))
        }
      }
      view.updateLayer(allowDefer: false)
      guard let contents = view.layer?.contents else { return [] }
      return pixels(view.bounds.size) {
        $0.draw(contents as! CGImage, in: CGRect(origin: .zero, size: view.bounds.size))
      }
    }
    // The sender's picture is vivid. The ink, the fill and the border are not.
    func vivid(_ name: String) -> [Int] {
      drawn(name).filter { max($0.r, $0.g, $0.b) - min($0.r, $0.g, $0.b) > 60 }.map(\.x)
    }
    func red(_ name: String) -> [Int] {
      drawn(name).filter { $0.r > 120 && $0.g < 60 && $0.b < 60 && $0.a > 200 }.map(\.x)
    }
    func fits(_ name: String) {
      let view = text(name)
      let lines = view.textLines(view.label!, view.readerText(view.label!)).0
      let sizes = lines.map { macLineMetrics($0, nil) }
      let height = sizes.reduce(0) { $0 + $1.height }
      let widest = lines.map {
        CTLineGetTypographicBounds($0, nil, nil, nil) - CTLineGetTrailingWhitespaceWidth($0)
      }.max()!
      check(
        widest <= Double(view.bounds.width) + 0.5 && abs(height - view.bounds.height) < 1,
        "\(name) draws \(widest) by \(height) in \(view.bounds)")
    }

    until("mount") { find("promote") != nil && find("row0") != nil }
    window.layoutIfNeeded()
    let names = ["food", "by", "narrow", "kim", "lost", "nested", "row0"]
    names.forEach(fits)
    check(text("narrow").bounds.height > text("by").bounds.height * 1.5, "no second line")
    check(abs(text("by").bounds.height - text("kim").bounds.height) < 0.5, "a taller line")
    check(placed("food").string == "Food \u{FFFC}", "the pill is not one item")
    check(pills(placed("kim")).first?.label == "Kim", "a pill needs no face")
    check(pills(placed("by")).first?.label == "Sam Lee", "a label takes two lines")
    let speech = { (name: String) in text(name).accessibilityValue() as? String }
    check(speech("food") == "Food Rank one", "speech \(speech("food") ?? "")")
    check(speech("kim") == "By Kim", "speech \(speech("kim") ?? "")")
    check(speech("nested") == "With Sam Lee here", "speech \(speech("nested") ?? "")")

    // The symbol comes first, in the text's ink. The label follows it.
    let start = Int(
      ("Food " as NSString).size(withAttributes: [.font: text("food").label!.font]).width)
    let symbol = red("food")
    check(symbol.filter { (start...start + 10).contains($0) }.count > 40, "no symbol")
    check(symbol.contains { $0 > start + 12 }, "no label")
    // A picture stays in its own line.
    let (tall, across) = (drawn("tall"), Int(ceil(text("tall").bounds.width)))
    let rows = tall.enumerated().filter { $0.element.r > 120 && $0.element.g < 60 }
      .map { $0.offset / across }
    let half = tall.count / across / 2
    let square = rows.filter { $0 >= half }
    check(square.count > 60 && rows.count - square.count < 60, "\(rows.count) of a tall picture")
    let pictured = ["by", "narrow", "cut", "nested", "row0", "copied"]
    until("pictures in \(pictured.filter { vivid($0).count <= 20 })") {
      pictured.allSatisfy { vivid($0).count > 20 }
    }
    check((vivid("by").max() ?? 0) < Int(text("by").bounds.width / 2), "the picture is not first")
    // A picture that fails keeps its room. This label reads from the right.
    check(vivid("lost").isEmpty, "a picture for a missing file")
    let lost = drawn("lost").filter { $0.a > 200 && max($0.r, $0.g, $0.b) < 90 }.map(\.x)
    check((lost.max() ?? .max) < Int(text("lost").bounds.width) - 10, "no room for the picture")

    let reader = MacParagraph.reader(text("copied"))!
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    func copied(_ reader: MacParagraph) -> String? {
      reader.setSelectedRange(NSRange(location: 0, length: reader.string.utf16.count))
      board.clearContents()
      check(
        reader.writeSelection(to: board, types: reader.writablePasteboardTypes),
        "nothing was copied")
      check(board.types?.contains(.rtfd) != true, "a copied attachment")
      return board.string(forType: .string)
    }
    var source = copied(reader)
    check(source == "[Sam](who:1) kept notes", "copied \(source ?? "nothing")")
    // A selection beside the pill is copied as it is from any other text.
    reader.setSelectedRange(NSRange(location: 2, length: 4))
    board.clearContents()
    check(
      reader.writeSelection(to: board, types: reader.writablePasteboardTypes)
        && board.string(forType: .string) == "kept" && board.types?.contains(.rtf) == true,
      "a copy without its style: \(board.types ?? [])")
    // The event counts the words shown. AppKit copies several selections without a separator.
    reader.setSelectedRange(NSRange(location: 0, length: 6))
    until("the selection, not \(text("picked").label?.text ?? "")") {
      text("picked").label?.text == "0:12:Sam Lee kept"
    }
    reader.setSelectedRanges(
      [NSRange(location: 0, length: 1), NSRange(location: 2, length: 4)].map { NSValue(range: $0) },
      affinity: .downstream, stillSelecting: false)
    board.clearContents()
    let several = reader.writeSelection(to: board, types: reader.writablePasteboardTypes)
    let both = board.string(forType: .string) ?? "nothing"
    check(several && both == "[Sam](who:1)kept", "copied \(both)")
    let pair = MacParagraph.reader(text("twice"))!
    let named = pair.accessibilityString(for: NSRange(location: 1, length: 1))
    check(named == "Rank one", "speech of a pill: \(named ?? "")")
    source = copied(pair)
    check(source == "[1](rank:key)[1](rank:key)", "copied \(source ?? "nothing")")
    let spoken = reader.accessibilityValue() as Any? as? String
    check(spoken == "Sam Lee kept notes", "speech \(spoken ?? "")")
    let line = NSRange(location: 0, length: 6)
    check(reader.accessibilityString(for: line) == "Sam Lee kept", "speech of a range")
    var link = NSRange()
    let url = reader.textStorage!.attribute(.link, at: 8, effectiveRange: &link) as? URL
    check(
      url?.host == "example.org" && link == NSRange(location: 7, length: 5), "a moved link")

    let (food, width) = (text("food"), text("food").bounds.width)
    check(host.performAccessiblePress(find("promote")!), "no press")
    until("a new label") { pills(placed("food")).first?.label == "12" }
    check(text("food") === food, "a new label mounted another view")
    check(food.bounds.width > width + 4, "the text kept its width")
    check(speech("food") == "Food Rank twelve", "speech \(speech("food") ?? "")")
    fits("food")
    let twice = MacParagraph.reader(text("twice"))!
    check(pills(twice.textStorage!).map(\.label) == ["12", "12"], "a reader's old label")

    let dark = { (name: String) in
      drawn(name).filter { $0.a > 250 && $0.b < 70 && $0.b - $0.r > 25 }
    }
    check(dark("by").count > 5, "the name has another ink")
    window.appearance = NSAppearance(named: .darkAqua)
    until("the dark ink") { dark("by").isEmpty && dark("copied").isEmpty }
    check(vivid("by").count > 20 && vivid("copied").count > 20, "the dark loses a picture")
    if !failures.isEmpty { fatalError(failures.joined(separator: "\n")) }
  }
}
