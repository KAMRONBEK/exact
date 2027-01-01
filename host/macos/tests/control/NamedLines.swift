extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func rgba(_ colour: NSColor) -> UInt32 {
      let c = colour.usingColorSpace(.sRGB)!
      return [c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent].reduce(0) {
        $0 << 8 | UInt32((255 * min(1, max(0, $1))).rounded())
      }
    }
    func pixels(_ name: String) -> [UInt32] {
      let node = id(name)
      let frame = host.placement(node, in: host.snapshot!).frame
      let w = Int(frame.width)
      let h = Int(frame.height)
      let ctx = CGContext(
        data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      let rect = CGRect(origin: .zero, size: frame.size)
      if macosIsUniform {
        ctx.draw(drawnMacUniform(host, node, frame.size)!.cgImage!, in: rect)
      } else {
        let view = host.views[node]!
        view.updateLayer()
        if let gradient = NativeGradient.current(view) {
          gradient.layer.render(in: ctx)
        } else {
          ctx.draw(view.layer!.contents as! CGImage, in: rect)
        }
      }
      let bytes = ctx.data!.assumingMemoryBound(to: UInt32.self)
      return (0..<(w * h)).map { UInt32(bigEndian: bytes[$0]) }
    }
    var samples = Data()
    var errors = [String]()
    var appearances: [NSAppearance.Name] = [
      .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
    ]
    for swap in [false, true] {
      if swap {
        appearances.reverse()
        precondition(host.performAccessiblePress(id("flip")))
      }
      for name in appearances {
        let appearance = NSAppearance(named: name)!
        if !swap || name != appearances.first {
          window.appearance = appearance
          NotificationCenter.default.post(
            name: NSColor.systemColorsDidChangeNotification, object: nil)
        }
        window.layoutIfNeeded()
        appearance.performAsCurrentDrawingAppearance {
          let teal = rgba(.systemTeal)
          let orange = rgba(.systemOrange)
          func check(_ key: String, _ colours: [UInt32], _ expected: UInt32) {
            if !colours.contains(where: { value in
              [0, 8, 16, 24].allSatisfy {
                abs(Int(value >> $0 & 255) - Int(expected >> $0 & 255)) <= 2
              }
            }) {
              let first = colours.first { $0 > 255 && $0 & 255 == 255 } ?? 0
              errors.append(
                "\(key) \(name.rawValue) got \(String(first, radix: 16)), expected \(String(expected, radix: 16))"
              )
            }
          }
          check("under", pixels("under"), swap ? orange : teal)
          check("strike", pixels("strike"), orange)
          let wide = pixels("wide")
          let middle = 20 * 121
          check("wide", [wide[middle + 5]], teal)
          // Offscreen CAGradientLayer snapshots can shift pure red. Compare that end
          // with a red gradient on the same host and the mix across renderers.
          check("red", [wide[middle + 115]], pixels("red")[middle + 115])
          for x in [5, 45, 60, 75] {
            withUnsafeBytes(of: wide[middle + x].bigEndian) { samples.append(contentsOf: $0) }
          }
          let layers = pixels("layers")
          check("centre", [layers[middle + 60]], orange)
          check("bottom", [layers[middle + 5]], teal)
          check("flat", [pixels("flat")[middle + 60]], orange)
        }
      }
    }
    if !errors.isEmpty {
      FileHandle.standardError.write(Data(errors.joined(separator: "\n").utf8))
      exit(1)
    }
    try! samples.write(to: URL(fileURLWithPath: "samples"))
  }
}
