import UIKit

extension TextAreaProbeMain {
  static func checkHintSizes(_ window: UIWindow) {
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    defer { host.removeFromSuperview() }
    let scene = host.snapshot!
    let frame = CGRect(x: 10, y: 30, width: 240, height: 48)
    checkWrappedHints(host, scene)
    checkHintChoices(host, scene)
    for input: TextInputView in [UITextField(frame: frame), SceneTextArea(frame: frame)] {
      let area = input as? SceneTextArea
      host.addSubview(input)
      host.views[1] = input
      input.tag = 1
      input.tintColor = .clear
      scene.nodes[1] = ExactSceneNode(node: 1, generation: 1, flags: SceneFlag.editable)
      scene.placeholders[1] = "HH"
      scene.hints[1]!.coloured = 1
      scene.hints[1]!.light = 0x1122_33FF
      scene.hints[1]!.dark = 0x1122_33FF
      for size: Float in [16, 22] {
        scene.fonts[1] = size
        scene.hints[1]!.editor_events = 0
        host.fieldFace(1)
        check(input.becomeFirstResponder(), "hint field refused focus")
        input.layoutIfNeeded()
        let caret = input.caretRect(for: input.beginningOfDocument)
        // Compare the insertion point. UIKit extends its caret above and below the line.
        let middle: CGFloat = area == nil ? 24 : (size == 16 ? 9 : 13)
        check(abs(caret.minX) <= 1 && abs(caret.midY - middle) <= 1, "caret \(caret) at \(size)")
        for hint: UInt32 in [12, 28] {
          scene.hints[1]!.editor_events = hint << 9
          host.fieldFace(1)
          for value in ["", "HH", ""] {
            input.textInputText = value
            input.layoutIfNeeded()
            let now = input.caretRect(for: input.beginningOfDocument)
            check(
              input.frame == frame && caret == now, "hint moved editor or caret \(caret) to \(now)")
            let drawn = value.isEmpty ? Int(hint) : Int(size)
            // Bottom of the capitals in a 48px field in Chromium at 1x.
            let baseline =
              area == nil ? (size == 16 ? 30 : 32) : [12: 12, 16: 15, 22: 21, 28: 27][drawn]!
            let c = CGContext(
              data: nil, width: 240, height: 48, bitsPerComponent: 8, bytesPerRow: 0,
              space: CGColorSpaceCreateDeviceRGB(),
              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            c.translateBy(x: 0, y: 48)
            c.scaleBy(x: 1, y: -1)
            input.layer.render(in: c)
            let pixels = c.data!.assumingMemoryBound(to: UInt8.self)
            let rows = (0..<48).filter { y in
              (0..<100).contains { x in pixels[y * c.bytesPerRow + x * 4 + 3] > 120 }
            }
            let height = [12: 9, 16: 12, 22: 16, 28: 20][drawn]!
            check(
              abs((rows.last ?? -2) + 1 - baseline) <= 1 && abs(rows.count - height) <= 1,
              "\(type(of: input)) \(size) \(hint) '\(value)' ink \(rows), expected \(height) at \(baseline)"
            )
          }
        }
        input.resignFirstResponder()
      }
      input.removeFromSuperview()
    }
  }

  static func checkHintChoices(_ host: SessionView, _ scene: Snapshot) {
    // Without a `::placeholder` rule UIKit alone supplies the attributes of the hint.
    for size: UInt32 in [16, 0] {
      for field in [InsetTextField(), InsetSearchTextField()] as [UITextField] {
        checkHintChoices(host, scene, field, size)
      }
    }
  }

  static func checkHintChoices(
    _ host: SessionView, _ scene: Snapshot, _ field: UITextField, _ size: UInt32
  ) {
    field.frame = CGRect(x: 0, y: 0, width: 360, height: 48)
    host.addSubview(field)
    defer {
      field.resignFirstResponder()
      field.removeFromSuperview()
      scene.insets[1] = nil
    }
    field.tag = 1
    host.views[1] = field
    scene.nodes[1] = ExactSceneNode(node: 1, generation: 1, flags: SceneFlag.editable)
    scene.placeholders[1] = "Search by title or author\nSearch\nFind"
    scene.hints[1]!.editor_events = (size << 9) | (1 << 17)
    scene.fonts[1] = size == 0 ? 16 : 33
    scene.insets[1] = ExactSceneFieldInsets(node: 1, top: 0, right: 10, bottom: 0, left: 10)
    host.fieldFace(1)
    field.accessibilityLabel = "Catalog"
    check(field.becomeFirstResponder(), "hint refused focus")
    func resize(_ width: CGFloat, _ expected: String) {
      field.frame.size.width = width
      field.layoutIfNeeded()
      check(field.placeholder == expected, "expected \(expected), saw \(field.placeholder ?? "")")
      check(
        field.isFirstResponder && field.accessibilityLabel == "Catalog",
        "hint changed focus or name")
    }
    resize(360, "Search by title or author")
    if !(field is UISearchTextField) {
      field.rightView = UIView(frame: CGRect(x: 0, y: 0, width: 60, height: 20))
      field.rightViewMode = .always
      resize(230, "Search")
      field.rightViewMode = .never
    } else {
      resize(200, "Search")
    }
    resize(20, "Find")
    resize(360, "Search by title or author")
    let original = scene.placeholders[1]
    func translate() {
      scene.placeholders[1] = String(repeating: "Bücher ", count: 12) + "\nSuchen"
      host.fieldFace(1)
      resize(360, "Suchen")
    }
    translate()
    scene.placeholders[1] = "\nFind"
    host.fieldFace(1)
    resize(360, "Find")
    for empty in ["\n", ""] {
      scene.placeholders[1] = empty
      host.fieldFace(1)
      field.layoutIfNeeded()
      check(field.placeholder == nil, "empty alternatives left a hint")
    }
    scene.placeholders[1] = " \nFind"
    host.fieldFace(1)
    resize(360, " ")
    scene.placeholders[1] = original
    host.fieldFace(1)
    resize(360, "Search by title or author")
    field.setMarkedText("にほん", selectedRange: NSRange(location: 1, length: 1))
    let selection = field.text(in: field.selectedTextRange!)
    resize(360, "Search by title or author")
    translate()
    check(
      field.markedTextRange.map { field.text(in: $0) } == "にほん"
        && field.text(in: field.selectedTextRange!) == selection,
      "hint ended composition")
    field.unmarkText()
    field.text = ""
    resize(360, "Suchen")
    scene.placeholders[1] = original
    host.fieldFace(1)
    resize(field is UISearchTextField ? 200 : 100, "Search")
    resize(360, "Search by title or author")
    // A stacked mark raises the line. Clearing it rewrites the paragraph of the empty field.
    field.text = "ก็่้"
    field.layoutIfNeeded()
    let line = field.defaultTextAttributes[.paragraphStyle] as? NSParagraphStyle
    check((line?.minimumLineHeight ?? 0) > 0, "the stacked mark did not raise the line")
    field.text = ""
    resize(field is UISearchTextField ? 200 : 100, "Search")
    resize(360, "Search by title or author")
    if size == 0 {
      // The hint follows a new editor font after a switch, also when it has its own colour.
      scene.hints[1]!.coloured = 1
      defer { scene.hints[1]!.coloured = 0 }
      host.fieldFace(1)
      resize(field is UISearchTextField ? 200 : 100, "Search")
      field.font = field.font!.withSize(24)
      field.layoutIfNeeded()
      check(sizedHint(field) == nil, "hint kept the size of an earlier editor font")
    }
    scene.hints[1]!.editor_events = 0
    scene.placeholders[1] = "Ordinary"
    host.fieldFace(1)
    resize(50, "Ordinary")
  }

  static func checkWrappedHints(_ host: SessionView, _ scene: Snapshot) {
    let frame = CGRect(x: 10, y: 30, width: 100, height: 240)
    let field = UITextField(frame: frame)
    scene.nodes[1] = ExactSceneNode(node: 1, generation: 1, flags: SceneFlag.editable)
    scene.placeholders[1] = "Search by title or author"
    scene.hints[1]!.editor_events = 16 << 9
    host.views[1] = field
    for size: Float in [17, 33] {
      scene.fonts[1] = size
      host.fieldFace(1)
      let attrs = field.attributedPlaceholder?.attributes(at: 0, effectiveRange: nil)
      check(
        (attrs?[.font] as? UIFont)?.pointSize == 16
          && attrs?[.foregroundColor] as? UIColor == .placeholderText
          && field.font?.pointSize == CGFloat(size), "uncoloured search hint")
    }
    scene.fonts[1] = 40
    scene.hints[1]!.editor_events = 55 << 9
    scene.styles[1] = ExactSceneTextStyle()
    scene.styles[1]!.node = 1
    for spacing: Float in [2, 0] {
      scene.styles[1]!.spacing = spacing
      host.fieldFace(1)
      let font =
        field.attributedPlaceholder?.attribute(.font, at: 0, effectiveRange: nil) as? UIFont
      check(
        font?.pointSize == 55, "spacing \(spacing) changed the hint to \(String(describing: font))")
    }
    scene.hints[1]!.editor_events = 16 << 9
    let reference = UILabel()
    reference.numberOfLines = 0
    for area in [SceneTextArea(frame: frame), GrowingTextArea(frame: frame)] {
      host.addSubview(area)
      host.views[1] = area
      host.installTextArea(area)
      area.tag = 1
      var style = ExactSceneTextStyle()
      style.node = 1
      if area is GrowingTextArea { (style.family, style.spacing) = (8, 2) }
      scene.styles[1] = style
      for size: Float in [16, 22] {
        scene.fonts[1] = size
        for hint: UInt32 in [12, 28, 12] {
          scene.hints[1]!.editor_events = hint << 9
          host.fieldFace(1)
          area.layoutIfNeeded()
          let label = area.placeholderLabel
          let font = area.font!.withSize(CGFloat(hint))
          reference.attributedText = NSAttributedString(
            string: scene.placeholders[1]!,
            attributes: editorLineAttributes(
              font, normalLineHeight(font), .natural, CGFloat(style.spacing)))
          let expected = reference.sizeThatFits(frame.size).height
          check(
            abs(label.frame.height - expected) <= 1,
            "wrapped hint kept the editor’s line height")
        }
      }
      area.removeFromSuperview()
    }
    scene.styles[1] = nil
  }
}
