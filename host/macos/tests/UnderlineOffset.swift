// At 30px the tops measured from the baseline for 0, 4px, 10% and -3px
// are 0, 4, 3 and -3 pixels. Use the baseline of each laid-out line.
@MainActor private func checkOffsets(_ host: SessionView, _ scene: Snapshot, _ label: SceneTextView)
{
  let font = NSFont(name: "Arial", size: 30)!
  label.appearance = NSAppearance(named: .aqua)
  let reader = MacParagraph(frame: label.frame)
  reader.isEditable = false
  reader.isSelectable = true
  reader.drawsBackground = false
  host.addSubview(reader)
  defer { reader.removeFromSuperview() }
  let strikes = [
    ExactTextLineInk(lines: 8),
    ExactTextLineInk(node: 0, lines: 2, through_light: 0x00ff_00ff),
  ]
  strikes.withUnsafeBufferPointer { rows in
    scene.raw = rows.baseAddress
    defer { scene.raw = nil }
    let ink = readLineInk(host, scene, 1)
    var attrs: [NSAttributedString.Key: Any] = [
      .font: NSFont.systemFont(ofSize: 32), .foregroundColor: NSColor.black,
      .strikethroughStyle: 1,
    ]
    ink.mark(&attrs, dark: false)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    func longestSpan(_ data: Data, width: Int) -> Int {
      var longest = 0
      for y in 0..<(data.count / (4 * width)) {
        var length = 0
        for x in 0..<width {
          let i = 4 * (y * width + x)
          length = data[i + 1] > 150 ? length + 1 : 0
          longest = max(longest, length)
        }
      }
      return longest
    }
    reader.textStorage!.setAttributedString(NSAttributedString(string: "HHH", attributes: attrs))
    if let layout = reader.textLayoutManager { layout.ensureLayout(for: layout.documentRange) }
    let across = longestSpan(
      pixels(reader, scale: 2, space: space, direct: true), width: Int(2 * reader.bounds.width))
    precondition(across > 120, "selectable strike only crossed \(across) pixels")
    for words in ["שָׁלוֹם", "عَرَبِيّ"] {
      let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: words, attributes: attrs))
      let ctx = fullBitmap(label.bounds, scale: 2, space: space)
      ctx.scaleBy(x: 2, y: 2)
      ctx.textPosition = CGPoint(x: 8, y: 20)
      drawUnderlines(line, ctx, strikes: true)
      let data = Data(bytes: ctx.data!, count: ctx.bytesPerRow * ctx.height)
      let width = CTLineGetTypographicBounds(line, nil, nil, nil)
      let span = longestSpan(data, width: ctx.width)
      precondition(
        abs(CGFloat(span) - 2 * width) <= 1.5, "\(words) strike width \(span) for \(width) pt")
    }
  }
  // At 2× the tops of the two lines are twelve pixels apart.
  let nested = [
    ExactTextLineInk(lines: 13, underline_offset: 10, underline_light: 0x0000_ffff),
    ExactTextLineInk(node: 0, lines: 5, underline_offset: 4),
  ]
  nested.withUnsafeBufferPointer { rows in
    scene.raw = rows.baseAddress
    defer { scene.raw = nil }
    label.configure(
      text: "H H H", font: font, lightInk: 255, darkInk: 255, hasInk: true,
      alignment: .natural, decoration: 3, spacing: 0, lineHeight: 54, clamp: 0,
      ellipsis: false, whitespace: 0, lineInk: readLineInk(host, scene, 1))
    label.updateLayer()
    let data = pixels(label, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
    func check(_ data: Data, width: Int) {
      func band(_ channel: Int) -> Set<Int> {
        Set(
          stride(from: 0, to: data.count, by: 4).compactMap { i in
            data[i + channel] > 100 && data[i + 1 - channel] < 50 ? i / (4 * width) : nil
          })
      }
      let outer = band(1)
      let inner = band(0)
      precondition(
        !outer.isEmpty && !inner.isEmpty, "nested underlines: green \(outer), blue \(inner)")
      precondition(
        inner.min()! - outer.min()! == 12 && outer.count > inner.count,
        "green \(outer), blue \(inner)")
    }
    check(data, width: 2 * Int(label.bounds.width))

    let wire = makeWire("H H H", font: font)
    let ctx = fullBitmap(label.bounds, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
    ctx.translateBy(x: 0, y: CGFloat(ctx.height))
    ctx.scaleBy(x: 2, y: -2)
    var run = ExglWire.Ink(bytes: 0..<5, light: 255, dark: 255, decorations: ExglWire.decoUnderline)
    run.lines = readLineInk(host, scene, 1)
    ExglWire.draw(
      ExglWire.decodeWire(wire)!.lines, in: ctx, origin: .zero, height: label.bounds.height,
      font: { _, _ in UnsafeRawPointer(Unmanaged.passUnretained(font).toOpaque()) },
      ink: NSColor.black.cgColor, inks: [run], dark: false, color: packedCGColor)
    check(Data(bytes: ctx.data!, count: ctx.bytesPerRow * ctx.height), width: ctx.width)
  }
  let uncoloured = [nested[0], ExactTextLineInk(node: 0, lines: 4, underline_offset: 4)]
  uncoloured.withUnsafeBufferPointer { rows in
    scene.raw = rows.baseAddress
    defer { scene.raw = nil }
    label.configure(
      text: "H H H", font: font, lightInk: 255, darkInk: 255, hasInk: true,
      alignment: .natural, decoration: 3, spacing: 0, lineHeight: 54, clamp: 0,
      ellipsis: false, whitespace: 0, lineInk: readLineInk(host, scene, 1))
    for name in [NSAppearance.Name.aqua, .darkAqua, .vibrantLight, .vibrantDark] {
      let appearance = NSAppearance(named: name)!
      label.appearance = appearance
      appearance.performAsCurrentDrawingAppearance { label.updateLayer() }
      let data = pixels(label, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
      let baseline = label.textLines(label.label!, label.readerText(label.label!)).1[0].y
      let index = 4 * (Int(label.bounds.width * 2) * (Int(2 * baseline) + 9) + 8)
      let alpha = UInt8((macLabelInk(appearance).alpha * 255).rounded())
      precondition(
        data[index + 3] == alpha, "\(name) underline alpha \(data[index + 3]), label \(alpha)")
    }
    label.appearance = NSAppearance(named: .aqua)
  }
  var initial: Int?
  for distance: Float in [0, 4, 3, -3] {
    withUnsafePointer(to: ExactTextLineInk(lines: 7, underline_offset: distance)) { row in
      scene.raw = row
      defer { scene.raw = nil }
      for words in ["H H H", "H p H", "H H H H H H H H H", "שלום עולם", "H שלום H", "inner"] {
        scene.runs = words == "inner" ? [("H H ", font), ("H", font)] : []
        var fonts = MacUpdateFonts()
        let runs = MacInlineRuns(host, scene, 0, "", &fonts)
        label.configure(
          text: words, font: font, lightInk: 255, darkInk: 255, hasInk: true,
          alignment: .natural, decoration: 3, spacing: 0, lineHeight: 48, clamp: 0,
          ellipsis: false, whitespace: 0, runs: runs, lineInk: TextLineInk(scene, 1))
        label.updateLayer()
        let model = label.label!
        let text = label.readerText(model)
        let width = 2 * Int(label.bounds.width)
        let (_, origins) = label.textLines(model, text)
        if words == "H H H" {
          reader.textStorage!.setAttributedString(text)
          if let layout = reader.textLayoutManager {
            layout.ensureLayout(for: layout.documentRange)
          }
          let image = pixels(
            reader, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!, direct: true)
          let green = stride(from: 0, to: image.count, by: 4).first { i in
            Int(image[i + 1]) > 80 + Int(max(image[i], image[i + 2]))
          }
          let top = green! / (4 * width)
          if initial == nil { initial = top }
          precondition(
            top == initial! + Int(distance * 2), "selectable offset \(distance) at \(top)")
        }
        precondition(origins.count == (words.count > 12 ? 2 : 1))
        let data = pixels(label, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
        for point in origins {
          let baseline = Int((2 * point.y).rounded())
          if distance == 4 && (words == "H p H" || words.contains("שלום")) {
            let green = (0..<width).filter { x in
              let i = 4 * (width * (baseline + 9) + x)
              return Int(data[i + 1]) > 80 + Int(max(data[i], data[i + 2]))
            }
            if words == "H p H" {
              precondition(green.last! - green.first! - green.count > 5, "gap around the descender")
            } else {
              let width = (words as NSString).size(withAttributes: [.font: font]).width
              precondition(
                abs(CGFloat(green.first!) - 2 * point.x) <= 2
                  && abs(CGFloat(green.count) - 2 * width) <= 2, "RTL span")
            }
          }
          if words.count > 12 && baseline < 100 && distance == 4 {
            let end = (0..<width).last { data[4 * (width * (baseline + 9) + $0) + 1] > 100 }
            let word = ("H H H H H" as NSString).size(withAttributes: [.font: font]).width
            precondition(abs(CGFloat(end!) - 2 * word) <= 2, "wrap space at \(end!)")
          }
          let rows = ((baseline - 16)...(baseline + 18)).filter { y in
            (0..<width).contains { x in
              let i = 4 * (width * y + x)
              return Int(data[i + 1]) > 80 + Int(max(data[i], data[i + 2]))
            }
          }
          precondition(
            rows.first.map { abs($0 - baseline - Int(distance * 2)) <= 1 } == true,
            "\(words) offset \(distance) baseline \(baseline) rows \(rows)")
        }
      }
    }
  }
  withUnsafePointer(to: ExactTextLineInk(lines: 5, underline_offset: 4)) { row in
    scene.raw = row
    defer { scene.raw = nil }
    let width = 2 * Int(label.bounds.width)
    let short = SceneTextView(frame: NSRect(x: 0, y: 0, width: 150, height: 16))
    host.addSubview(short)
    defer { short.removeFromSuperview() }
    short.appearance = NSAppearance(named: .aqua)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    for ink in [TextLineInk(scene, 1), TextLineInk()] {
      short.configure(
        text: "Sale", font: .systemFont(ofSize: 13), lightInk: 255, darkInk: 255, hasInk: true,
        alignment: .natural, decoration: 3, spacing: 0, lineHeight: nil, clamp: 0,
        ellipsis: false, whitespace: 0, lineInk: ink)
      short.updateLayer()
      let ctx = fullBitmap(label.bounds, scale: 2, space: space)
      ctx.translateBy(x: 0, y: CGFloat(ctx.height))
      ctx.scaleBy(x: 2, y: -2)
      short.layer!.render(in: ctx)
      let bits = ctx.data!.assumingMemoryBound(to: UInt8.self)
      let below = (32 * width..<44 * width).filter { bits[4 * $0 + 1] > 100 }
      precondition((below.count > 20) == (ink != TextLineInk()), "short caption \(below.count)")
    }

    func greenColumns(_ image: Data) -> IndexSet {
      var columns = IndexSet()
      for i in 0..<(image.count / 4) where image[4 * i + 1] > 100 {
        columns.insert(i % width)
      }
      return columns
    }

    let pill = NSMutableAttributedString(
      string: "H\u{fffc}H",
      attributes: [
        .font: font, .foregroundColor: NSColor.black, .underlineStyle: 1,
      ])
    var attributes = pill.attributes(at: 0, effectiveRange: nil)
    TextLineInk(scene, 1).mark(&attributes, dark: false)
    pill.setAttributes(attributes, range: NSRange(0..<3))
    pill.addAttribute(.attachment, value: NSTextAttachment(), range: NSRange(1..<2))
    let context = fullBitmap(label.bounds, scale: 2, space: space)
    context.scaleBy(x: 2, y: 2)
    context.textPosition = CGPoint(x: 0, y: 50)
    drawUnderlines(CTLineCreateWithAttributedString(pill), context)
    let pixelsAroundPill = Data(bytes: context.data!, count: context.bytesPerRow * context.height)
    precondition(greenColumns(pixelsAroundPill).rangeView.count == 2, "underlined attachment")

    reader.textContainer!.lineFragmentPadding = 0
    for alignment in [NSTextAlignment.center, .right, .left] {
      let cut = alignment == .left
      label.configure(
        text: cut ? "H pppppppppppp HH" : "H H", font: font, lightInk: 255, darkInk: 255,
        hasInk: true, alignment: alignment, decoration: 3, spacing: 0, lineHeight: 48, clamp: 1,
        ellipsis: true, whitespace: 0, lineInk: TextLineInk(scene, 1))
      reader.textContainer!.maximumNumberOfLines = 1
      reader.textContainer!.lineBreakMode = .byTruncatingTail
      reader.textStorage!.setAttributedString(label.readerText(label.label!))
      if let layout = reader.textLayoutManager { layout.ensureLayout(for: layout.documentRange) }
      let green = greenColumns(pixels(reader, scale: 2, space: space, direct: true))
      if cut {
        precondition(green.rangeView.count == 6, "reader tail \(green.rangeView)")
      } else {
        let start = alignment == .center ? 98 : 197
        precondition(abs(green.first! - start) <= 1 && abs(green.count - 103) <= 1)
      }
    }
    for middle in [false, true] {
      label.configure(
        text: "H pppppppppppp HH", font: font, lightInk: 255, darkInk: 255, hasInk: true,
        alignment: .natural, decoration: 3, spacing: 0, lineHeight: 48, clamp: 1,
        ellipsis: true, keepsEnd: middle, whitespace: 0, lineInk: TextLineInk(scene, 1))
      label.updateLayer()
      let data = pixels(label, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
      var letters = IndexSet()
      var green = IndexSet()
      for i in 0..<(data.count / 4) where data[4 * i + 3] > 100 {
        if data[4 * i + 1] > 100 { green.insert(i % width) } else { letters.insert(i % width) }
      }
      precondition(abs(green.last! - letters.last!) <= 5, "underline ends with the visible line")
      // Each visible p cuts one gap. The middle ellipsis preserves the last two capitals.
      precondition(green.rangeView.count == (middle ? 3 : 6), "gaps in the shortened line")
    }
  }
  var attrs: [NSAttributedString.Key: Any] = [
    .font: font, .foregroundColor: NSColor.black, .underlineColor: NSColor.green,
    .underlineStyle: 1,
  ]
  var metrics = DecorationMetrics()
  readOffset(&metrics, ExactTextLineInk(lines: 5, underline_offset: -12))
  markOffset(metrics, &attrs) { _, _ in NSColor.green }
  reader.textStorage!.setAttributedString(
    NSAttributedString(string: "H \u{1F534} H", attributes: attrs))
  if let layout = reader.textLayoutManager { layout.ensureLayout(for: layout.documentRange) }
  let data = pixels(reader, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!, direct: true)
  var green = IndexSet()
  var red = IndexSet()
  let width = 2 * Int(label.bounds.width)
  for i in 0..<(data.count / 4) where data[4 * i + 3] > 100 {
    if data[4 * i + 1] > 150 && data[4 * i + 2] < 90 { green.insert(i % width) }
    if data[4 * i + 2] > 150 && data[4 * i + 1] < 90 { red.insert(i % width) }
  }
  precondition(
    !green.isEmpty && !red.isEmpty && green.intersection(red).count < 10,
    "reader ink stays in front of the line")
}
