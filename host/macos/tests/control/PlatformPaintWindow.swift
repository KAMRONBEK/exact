extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func rgb(_ colour: NSColor) -> UInt32 {
      let c = colour.usingColorSpace(.sRGB)!
      func byte(_ v: CGFloat) -> UInt32 { UInt32((255 * min(1, max(0, v))).rounded()) }
      return byte(c.redComponent) << 16 | byte(c.greenComponent) << 8 | byte(c.blueComponent)
    }
    func ink(_ name: String, at offset: Int = 0) -> UInt32 {
      let text = host.views[id(name)] as! SceneTextView
      let string = text.readerText(text.label!)
      return rgb(string.attribute(.foregroundColor, at: offset, effectiveRange: nil) as! NSColor)
    }
    func fill(_ name: String, dark: Bool) -> UInt32 {
      let paint = (host.views[id(name)] as! SceneBoxView).paint!
      return (dark ? paint.background_dark : paint.background_light) >> 8
    }
    // The backing bitmap contains the glyphs. The layer paints the background separately.
    func pixels(_ view: NSView) -> [UInt32: Int] {
      view.updateLayer()
      let layer = (view as? SceneTextView)?.trimInk ?? view.layer!
      guard let contents = layer.contents else { return [:] }
      let image = contents as! CGImage
      let (w, h) = (image.width, image.height)
      let context = CGContext(
        data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      context.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
      let pixels = context.data!.assumingMemoryBound(to: UInt32.self)
      var colours = [UInt32: Int]()
      // In the symbol buttons, sample the title to the right of the star.
      let start = (view as? MacButtonFace)?.cell.image == nil ? 0 : w / 2
      for i in 0..<(w * h) where i % w >= start {
        let rgba = UInt32(bigEndian: pixels[i])
        if rgba & 255 == 255 { colours[rgba >> 8, default: 0] += 1 }
      }
      return colours
    }
    // Converting through the window's colour space can round a channel.
    func near(_ a: UInt32, _ b: UInt32) -> Bool {
      [0, 8, 16].allSatisfy { abs(Int(a >> $0 & 255) - Int(b >> $0 & 255)) <= 2 }
    }
    func face(_ key: String) -> MacButtonFace {
      (host.views[id(key)] as! SceneControlView).face!
    }
    var mismatches = [String]()
    func gradient(_ name: String, _ first: UInt32, _ last: UInt32, radial: Bool = false) {
      let box = host.views[id(name)]!
      box.updateLayer()
      let layer = NativeGradient.current(box)!.layer
      let context = CGContext(
        data: nil, width: 120, height: 40, bitsPerComponent: 8, bytesPerRow: 480,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      layer.render(in: context)
      let pixels = context.data!.assumingMemoryBound(to: UInt32.self)
      for (x, expected) in [(radial ? 60 : 5, first), (115, last)] {
        let actual = UInt32(bigEndian: pixels[20 * 120 + x]) >> 8
        if !near(actual, expected) {
          mismatches.append("\(name) at \(x) got \(actual), expected \(expected)")
        }
      }
    }
    var appearances: [NSAppearance.Name] = [
      .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
    ]
    for swap in [false, true] {
      if swap {
        appearances.reverse()
        guard host.performAccessiblePress(id("flip")) else { fatalError("press") }
      }
      let revision = host.snapshot!.header.revision
      for name in appearances {
        let appearance = NSAppearance(named: name)!
        // The first check after the press must depend only on the new names.
        if !swap || name != appearances.first {
          window.appearance = appearance
          NotificationCenter.default.post(
            name: NSColor.systemColorsDidChangeNotification, object: nil)
        }
        window.layoutIfNeeded()
        appearance.performAsCurrentDrawingAppearance {
          let dark = macAppearanceIsDark(appearance)
          let teal = rgb(.systemTeal)
          let orange = rgb(.systemOrange)
          gradient("single", teal, 0xffffff)
          gradient("double", swap ? orange : teal, swap ? teal : orange)
          gradient("circle", teal, 0xffffff, radial: true)
          gradient("pair", teal, orange, radial: true)
          gradient("flat", orange, orange, radial: true)
          let accent = host.views[id("accent")]!
          accent.updateLayer()
          let colours = NativeGradient.current(accent)!.layer.colors as! [CGColor]
          for stop in colours {
            if !near(rgb(NSColor(cgColor: stop)!), rgb(.controlAccentColor)) {
              mismatches.append("accent fade")
            }
          }
          let under = host.views[id("under")]!
          let expected = swap ? teal : orange
          if isMacGlyphTextView(under) {
            let colours = pixels(under).keys
            if !colours.contains(where: { near($0, expected) }) {
              mismatches.append("shaped underline in \(name) got \(colours), expected \(expected)")
            }
          } else {
            let view = under as! SceneTextView
            let value = view.readerText(view.label!).attribute(
              .underlineColor, at: 0, effectiveRange: nil)
            if (value as? NSColor).map(rgb) != expected { mismatches.append("underline") }
          }
          @MainActor func check(_ label: String, _ view: NSView, _ expected: [UInt32]) {
            let bitmap = pixels(view)
            for colour in expected {
              let count = bitmap.filter { near($0.key, colour) }.values.reduce(0, +)
              print(name.rawValue, swap, label, String(colour, radix: 16), count)
              if count < 4 {
                let most = bitmap.sorted { $0.value > $1.value }.prefix(5).map {
                  String($0.key, radix: 16)
                }
                mismatches.append("\(label) \(name.rawValue) \(swap) \(most)")
              }
            }
          }
          let words = host.views[id("words")]!
          check("words", words, swap ? [orange] : [teal, orange])
          if swap && pixels(words).keys.contains(where: { near($0, teal) }) {
            mismatches.append("old word background")
          }
          check("wrapped", host.views[id("wrapped")]!, [teal, orange])
          check("stack", face("stack"), [teal, orange])
          check("accent", face("accentTitle"), [rgb(.controlAccentColor)])
          for i in 0..<12 {
            let button = face("style\(i)")
            precondition(button.cell.image != nil)
            check("style\(i)", button, [swap ? orange : teal])
          }
          let direct = host.views[id("direct")]!
          if isMacGlyphTextView(direct) {
            let title = pixels(direct).keys
            let runs = pixels(host.views[id("runs")]!).keys
            let background = rgb(NSColor(cgColor: direct.layer!.backgroundColor!)!)
            if !title.contains(where: { near($0, teal) }) || background != orange {
              mismatches.append(
                "shaped text \(title) on \(background), expected \(teal) on \(orange)")
            }
            if !runs.contains(where: { near($0, orange) })
              || runs.contains(where: { near($0, teal) }) == swap
            {
              mismatches.append("shaped runs \(runs), swapped \(swap)")
            }
          } else {
            if ink("runs") != (swap ? orange : teal) { mismatches.append("inherited run") }
            if ink("runs", at: 7) != orange { mismatches.append("explicit run") }
            precondition(ink("direct") == teal)
            precondition(ink("ink") == (swap ? orange : teal))
          }
          precondition(fill("fill", dark: dark) == (swap ? teal : orange))
          precondition(fill("fixed", dark: dark) == 0xff00ff)
          precondition(host.snapshot!.header.revision == revision)
        }
      }
    }
    let words = host.views[id("words")]!
    if isMacGlyphTextView(words) {
      let literal = pixels(host.views[id("literal")]!)
      if literal.keys.contains(where: { near($0, 0xff00ff) }) {
        mismatches.append("unrelated colour enabled a literal word fill")
      }
      // The selection rectangle includes the advance beyond the ink of the final letter.
      let short = host.views[id("short")]!
      short.updateLayer()
      let image = short.layer!.contents as! CGImage
      let advance = short.accessibilityFrame(for: NSRange(location: 0, length: 1)).width
      let painted = CGFloat(image.width) / short.layer!.contentsScale
      if advance == 0 || painted < advance { mismatches.append("clipped word") }

      // A recycled view can keep the same glyphs. It must drop the old row's highlights.
      resetRecycledMacGlyphText(words, host.snapshot, id("words"))
      let reset = pixels(words)
      if reset[0] == nil || reset.keys.contains(where: { $0 != 0 }) {
        mismatches.append("retained word paint on reuse")
      }
    }
    let box = host.views[id("fill")] as! SceneBoxView
    // AppKit itself can mark the layer dirty. Only the session restores its paint.
    let accent = face("accentTitle")
    let original = accent.titleInk!.light
    let literal = face("literalTitle")
    literal.titleInk!.light = 0
    accent.titleInk!.light = 0
    box.paint!.background_light = 0
    NotificationCenter.default.post(name: NSColor.systemColorsDidChangeNotification, object: nil)
    precondition(box.paint!.background_light != 0)
    precondition(accent.titleInk!.light == original && original != 0)
    if literal.titleInk!.light != 0 { mismatches.append("rebuilt literal caption") }
    host.retireWindow()
    box.paint!.background_light = 0
    NotificationCenter.default.post(name: NSColor.systemColorsDidChangeNotification, object: nil)
    if box.paint!.background_light != 0 { mismatches.append("retired window") }
    if !mismatches.isEmpty {
      FileHandle.standardError.write(Data(mismatches.joined(separator: ", ").utf8))
      exit(1)
    }
  }
}
