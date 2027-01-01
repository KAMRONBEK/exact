import UIKit

@MainActor final class DecorationChecks {
  private weak var host: SessionView?
  private var paragraph: NSTextLayoutFragment?
  private var failures: [String] = []
  private var stage = 0
  private var attempts = 0
  private var lineStep = 0
  private var committed = false
  private let stages: [(text: String, paint: Range<Int>, caret: Int?)] = [
    ("hi @sam", 3..<7, nil),
    ("hi @sam7", 3..<8, 8),
    ("hi @sam78 ok", 3..<9, 12),
    ("hi @sam7", 3..<8, 8),
    ("hi @sあm7", 3..<8, 6),
    ("hi @sあm7", 3..<8, 6),
    ("hi @sあm7 x", 3..<8, 10),
    ("hi @sあいm7 x", 3..<9, 7),
    (" x", 0..<0, 0),
    ("🌊🌊 @ok", 5..<8, nil),
    ("🌊🌊 @ok", 0..<0, nil),
    ("@cd", 0..<0, nil),
    ("@ef", 0..<0, nil),
    ("@ab", 0..<3, nil),
    ("skip\n@ab", 5..<8, 5),
    ("Lskip\n@ab", 5..<8, 1),
    ("\n@ab", 0..<0, 0),
    ("", 0..<0, 0),
    ("@ab", 0..<3, 3),
  ]

  init(_ host: SessionView) {
    self.host = host
    host.overrideUserInterfaceStyle = .light
    DispatchQueue.main.async { self.next() }
  }

  private func next() {
    attempts += 1
    if let area = host?.views.values.compactMap({ $0 as? DecoratedTextArea }).first(where: {
      $0.text == "let x = 1;\n// note"
    }) {
      checkComment(area)
      return
    }
    let expected = stages[stage]
    guard let host, host.acknowledgement == nil,
      let area = host.views.values.compactMap({ $0 as? DecoratedTextArea }).first(where: {
        $0.text == expected.text
      }),
      host.fieldValues[UInt32(area.tag)] == expected.text,
      host.dirtyFields[UInt32(area.tag)] == nil
    else {
      if attempts == 80 {
        let current = self.host?.views.values.compactMap { $0 as? UITextView }.first?.text
        failures.append("stage \(stage) waiting for \(expected.text), got \(current ?? "nil")")
        finish()
      } else {
        later()
      }
      return
    }
    if stage == 7, !committed {
      guard let marked = area.markedTextRange else {
        failures.append("candidate disappeared before commit")
        finish()
        return
      }
      checkPaint(area, 0..<0)
      committed = true
      if area.text(in: marked) != "あい" { failures.append("lost marked candidate") }
      area.insertText("あい")
      if area.markedTextRange != nil { failures.append("commit left marked text") }
      later()
      return
    }
    checkPaint(area, expected.paint)
    if (stage == 0 && lineStep == 5) || stage == 8 || stage == 9 {
      checkLabels(host, showing: stage != 9)
    }
    if let caret = expected.caret, area.selectedRange != NSRange(location: caret, length: 0) {
      failures.append("stage \(stage) caret \(area.selectedRange)")
    }
    switch stage {
    case 0:
      if lineStep < 5 {
        checkLine(host)
        return
      }
      area.text = "hi @lee"
      checkPaint(area, 0..<0)
      area.text = expected.text
      checkPaint(area, expected.paint)
      let ink = firstInk(area)
      host.controlFace(UInt32(area.tag))
      if ink == nil || firstInk(area) !== ink { failures.append("repainted unchanged spans") }
      area.becomeFirstResponder()
      area.selectedRange = NSRange(location: 7, length: 0)
      area.insertText("7")
    case 1:
      area.smartInsertDeleteType = .no
      UIPasteboard.general.string = "8 ok"
      area.paste(nil)
    case 2:
      area.undoManager?.undo()
    case 3:
      area.selectedRange = NSRange(location: 5, length: 1)
      area.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
      DispatchQueue.main.async {
        if let mark = area.markedTextRange, area.text(in: mark) == "あ" {
          self.checkPaint(area, 0..<0)
          area.unmarkText()
          if area.markedTextRange != nil { self.failures.append("commit left marked text") }
        } else {
          self.failures.append("lost marked text")
        }
        self.later()
      }
      stage += 1
      attempts = 0
      return
    case 4:
      host.overrideUserInterfaceStyle = .dark
    case 5:
      area.selectedRange = NSRange(location: 8, length: 0)
      area.insertText(" x")
    case 6:
      area.selectedRange = NSRange(location: 5, length: 1)
      area.setMarkedText("あい", selectedRange: NSRange(location: 2, length: 0))
    case 7:
      area.selectedRange = NSRange(location: 0, length: 9)
      area.deleteBackward()
    case 8...12:
      host.press(host.views.values.compactMap { $0 as? UIButton }.first!)
    case 13:
      area.selectedRange = NSRange(location: 0, length: 0)
      area.insertText("skip\n")
    case 14:
      area.selectedRange = NSRange(location: 0, length: 0)
      area.insertText("L")
    case 15:
      area.selectedRange = NSRange(location: 0, length: 5)
      area.deleteBackward()
    case 16:
      area.selectAll(nil)
      area.deleteBackward()
    case 17:
      area.insertText("@ab")
    default:
      area.resignFirstResponder()
      let id = UInt32(area.tag)
      host.views.removeValue(forKey: id)
      host.resetRecycledInput(id, area)
      area.text = "plain"
      area.layoutIfNeeded()
      checkPaint(area, 0..<0)
      host.views[id] = area
      host.controlFace(id)
      area.becomeFirstResponder()
      area.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
      guard area.markedTextRange != nil, let observer = area.composition,
        CFRunLoopObserverIsValid(observer)
      else {
        failures.append("missing composition observer before removal")
        finish()
        return
      }
      host.remove(id)
      if CFRunLoopObserverIsValid(observer) { failures.append("observer survived removal") }
      finish()
      return
    }
    stage += 1
    attempts = 0
    later()
  }

  private func checkLabels(_ host: SessionView, showing: Bool) {
    let line = "The quick brown fox"
    func view(_ name: String) -> UIView? {
      host.views.values.first { $0.accessibilityIdentifier == name }
    }
    let label = view("plain") as? UILabel
    let styled = view("styled") as? UILabel
    let reader = host.views.values.compactMap { $0 as? UITextView }.first { $0.text == line }
    guard let plain = label?.attributedText, let markdown = styled?.attributedText,
      let group = view("group")?.subviews.first(where: { $0 is UITextInput }) as? UITextInput,
      let reader, let rich = reader.attributedText,
      !reader.isEditable
    else {
      failures.append("missing label or selectable paragraph")
      return
    }
    let traits = host.traitCollection
    let yellow = controlColour(0xffdd_88ff, 0xffdd_88ff).resolvedColor(with: traits)
    let match = NSRange(location: 4, length: 5)
    func bold(_ text: NSAttributedString, _ index: Int) -> Bool {
      let font = text.attribute(.font, at: index, effectiveRange: nil) as? UIFont
      return font?.fontDescriptor.symbolicTraits.contains(.traitBold) == true
    }
    if markdown.string != line.uppercased() || !bold(markdown, 4) || bold(markdown, 7)
      || !bold(rich, 4) || bold(rich, 7)
    {
      failures.append("wrong Markdown text or font boundary")
    }
    if stage == 8 {
      reader.selectedRange = match
      _ = (group as? UITextInteractionDelegate)?.interactionShouldBegin?(
        UITextInteraction(for: .nonEditable), at: CGPoint(x: 4, y: 8))
      group.selectedTextRange = group.textRange(
        from: group.beginningOfDocument, to: group.endOfDocument)
    }
    if stage >= 8 && group.selectedTextRange.flatMap(group.text) != line {
      failures.append("stage \(stage) lost selection in group")
    }
    if stage >= 8 && reader.selectedRange != match {
      failures.append("stage \(stage) lost selection of quick")
    }
    for text in [plain, rich, markdown] {
      var range = NSRange()
      let color =
        text.attribute(
          .backgroundColor, at: 4, longestEffectiveRange: &range,
          in: NSRange(location: 0, length: text.length)) as? UIColor
      if showing
        ? color?.resolvedColor(with: traits) != yellow
          || range != match : color != nil
      {
        failures.append("stage \(stage) wrong label highlight at \(range)")
      }
    }
  }

  private func checkLine(_ host: SessionView) {
    guard
      let line = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
        !($0 is UISearchTextField)
      })
    else {
      failures.append("missing line or plain editor")
      finish()
      return
    }
    let expected =
      ["🌊 @sam", "🌊 @sam7", "🌊 @sam", "🌊 @sam", "🌊 @あam"][lineStep]
      + (lineStep == 1 ? "" : " بَّْٰٓ")
    let id = UInt32(line.tag)
    guard host.fieldValues[id] == expected, line.text == expected, host.dirtyFields[id] == nil
    else {
      if attempts >= 80 {
        failures.append("line step \(lineStep) got \(line.text ?? "")")
        finish()
      } else {
        later()
      }
      return
    }
    if lineStep == 0 {
      // A controlled write can paint the new spans before UIKit lays out the new line.
      line.text = "Hg"
      line.layoutIfNeeded()
      line.text = expected
      line.applyDecorations()
    }
    line.layoutIfNeeded()
    let ink = controlColour(0xd520_52ff, 0xff85_adff).resolvedColor(with: line.traitCollection)
    func checkTag(_ change: String, _ foreground: UIColor?) {
      line.layoutIfNeeded()
      let tag = line.attributedText!.attributes(at: 3, effectiveRange: nil)
      if (tag[.foregroundColor] as? UIColor)?.resolvedColor(with: line.traitCollection)
        != foreground
        || tag[.backgroundColor] == nil
      {
        failures.append("line lost tag during \(change)")
      }
    }
    for index in 0..<expected.utf16.count {
      let attributes = line.attributedText!.attributes(at: index, effectiveRange: nil)
      let color = (attributes[.foregroundColor] as? UIColor)?.resolvedColor(
        with: line.traitCollection)
      if (color == ink) != (index >= 3) || (attributes[.backgroundColor] != nil) != (index == 3) {
        failures.append("line step \(lineStep) paint at \(index)")
      }
    }
    switch lineStep {
    case 0:
      guard
        let plain = host.views.values.compactMap({ $0 as? DecoratedTextArea }).first(where: {
          $0.text == "plain"
        })
      else {
        failures.append("missing plain field")
        finish()
        return
      }
      plain.becomeFirstResponder()
      plain.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
      host.controlFace(UInt32(plain.tag))
      if plain.markedTextRange == nil || plain.composition != nil {
        failures.append("plain composition")
      }
      plain.unmarkText()
      // Exercise the header binding even when UIKit lays the search field out inline.
      if let scene = host.snapshot, let window = line.window {
        let bar = UISearchBar(frame: CGRect(x: 0, y: 60, width: 320, height: 48))
        window.addSubview(bar)
        let events = SearchEvents()
        events.host = host
        events.id = id
        let search = bar.searchTextField
        events.bind(search, host, scene)
        search.text = expected
        search.becomeFirstResponder()
        search.applyDecorations()
        if !search.isFirstResponder || !nativeSearchField(search) {
          failures.append("search focus")
        }
        let actions = search.actions(forTarget: host, forControlEvent: .editingChanged) ?? []
        if actions.contains(NSStringFromSelector(#selector(SessionView.edit(_:)))) {
          failures.append("search edit target")
        }
        events.unbindEditor()
        host.views[id] = line
        bar.removeFromSuperview()
      } else {
        failures.append("missing header search window")
      }
      line.becomeFirstResponder()
      let font = line.font
      line.font = font?.withSize(40)
      checkTag("resize", ink)
      line.font = font
      line.selectedTextRange = line.textInputRange(NSRange(7..<expected.utf16.count))
      line.insertText("7")
      checkTag("deletion before repaint", ink)
    case 1:
      if line.textInputSelection != NSRange(location: 8, length: 0) {
        failures.append("line caret")
      }
      let selection = NSRange(location: 3, length: 2)
      line.selectedTextRange = line.textInputRange(selection)
      host.controlFace(id)
      line.copy(nil)
      if line.textInputSelection != selection || UIPasteboard.general.string != "@s"
        || UIPasteboard.general.types.contains(where: { $0 == "public.rtf" || $0 == "public.html" })
      {
        failures.append("line selection or copy")
      }
      line.undoManager?.undo()
      // UIKit can restore its own foreground on undo. Layout must keep what it restored.
      // The next step checks the app's colours after repaint.
      let restored = line.attributedText!.attribute(.foregroundColor, at: 3, effectiveRange: nil)
      checkTag(
        "undo before repaint", (restored as? UIColor)?.resolvedColor(with: line.traitCollection))
    case 2:
      // The first set of ranges arrives while the candidate is marked.
      line.attributedText = NSAttributedString(string: expected)
      line.selectedTextRange = line.textInputRange(NSRange(location: 4, length: 1))
      line.setMarkedText("s", selectedRange: NSRange(location: 1, length: 0))
      host.controlFace(id)
      if line.markedTextRange == nil || FieldPaintCompletion.observer(line) == nil {
        failures.append("same candidate lost or unobserved")
      }
      line.unmarkText()
    case 3:
      line.selectedTextRange = line.textInputRange(NSRange(location: 4, length: 1))
      line.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
      host.controlFace(id)
      if line.markedTextRange == nil { failures.append("line lost composition") }
      line.unmarkText()
    default:
      if line.textInputSelection != NSRange(location: 5, length: 0) {
        failures.append("commit caret")
      }
      line.resignFirstResponder()
    }
    lineStep += 1
    attempts = 0
    later()
  }

  private func later() {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { self.next() }
  }

  private func firstInk(_ area: UITextView) -> UIColor? {
    guard let manager = area.textLayoutManager else { return nil }
    var colour: UIColor?
    manager.enumerateRenderingAttributes(from: manager.documentRange.location, reverse: false) {
      _, attributes, _ in
      colour = attributes[.foregroundColor] as? UIColor
      return colour == nil
    }
    return colour
  }

  private func checkPaint(_ area: UITextView, _ paint: Range<Int>) {
    let start = paint.lowerBound
    guard let manager = area.textLayoutManager, let content = manager.textContentManager else {
      failures.append("missing TextKit 2")
      return
    }
    let origin = content.documentRange.location
    if stage == 9 { paragraph = manager.textLayoutFragment(for: origin) }
    if stage == 10 && (paragraph == nil || paragraph !== manager.textLayoutFragment(for: origin)) {
      failures.append("paint alone replaced the paragraph layout")
    }
    let traits = area.traitCollection
    let expected = controlColour(0xd520_52ff, 0xff85_adff).resolvedColor(with: traits)
    let yellow = controlColour(0xffdd_88ff, 0xffdd_88ff).resolvedColor(with: traits)
    var ink = IndexSet()
    var background = IndexSet()
    var underline = IndexSet()
    var strike = IndexSet()
    manager.enumerateRenderingAttributes(from: origin, reverse: false) { _, attributes, range in
      let a = content.offset(from: origin, to: range.location)
      let b = content.offset(from: origin, to: range.endLocation)
      if (attributes[.foregroundColor] as? UIColor)?.resolvedColor(with: traits) == expected {
        ink.insert(integersIn: a..<b)
      }
      if (attributes[.backgroundColor] as? UIColor)?.resolvedColor(with: traits) == yellow {
        background.insert(integersIn: a..<b)
      }
      if (attributes[.underlineStyle] as? Int) == 1 { underline.insert(integersIn: a..<b) }
      if (attributes[.strikethroughStyle] as? Int) == 1 { strike.insert(integersIn: a..<b) }
      return true
    }
    let expectedInk = IndexSet(integersIn: paint)
    let tag = paint.isEmpty ? IndexSet() : IndexSet(integer: start)
    let lines = paint.isEmpty ? IndexSet() : IndexSet(integersIn: start..<start + 3)
    if ink != expectedInk || background != tag
      || underline != lines.subtracting(IndexSet(integer: start + 1)) || strike != lines
    {
      failures.append(
        "stage \(stage) marked=\(area.markedTextRange != nil) \(area.text!) ink \(Array(ink)), background \(Array(background)), underline \(Array(underline)), strike \(Array(strike))"
      )
    }
    if (traits.userInterfaceStyle == .dark) != (stage >= 5) { failures.append("wrong appearance") }
    var permanent = [area.typingAttributes]
    if start < area.textStorage.length {
      permanent.append(area.textStorage.attributes(at: start, effectiveRange: nil))
    }
    if permanent.contains(where: {
      ($0[.foregroundColor] as? UIColor)?.resolvedColor(with: traits) == expected
        || ($0[.backgroundColor] as? UIColor)?.resolvedColor(with: traits) == yellow
        || ($0[.underlineStyle] as? Int ?? 0) != 0 || ($0[.strikethroughStyle] as? Int ?? 0) != 0
    }) {
      failures.append("stage \(stage) decoration leaked into the editor")
    }
  }

  private func checkComment(_ area: DecoratedTextArea) {
    func face(_ index: Int) -> UIFont? {
      area.textStorage.attribute(.font, at: index, effectiveRange: nil) as? UIFont
    }
    area.becomeFirstResponder()
    let source = area.text
    if face(11)?.fontName != "Exeter-Italic"
      || face(14)?.fontName != "Exeter-BoldItalic"
      || face(14)?.pointSize != face(0)?.pointSize
    {
      failures.append("comment font")
    }
    func chips() -> [CALayer] {
      let colour = controlColour(0xffdd_88ff, 0x2233_44ff).resolvedColor(with: area.traitCollection)
      return (area.layer.sublayers ?? []).flatMap { $0.sublayers ?? [] }
        .filter { $0.backgroundColor == colour.cgColor }
    }
    area.layoutIfNeeded()
    let wide = chips().map(\.cornerRadius)
    area.overrideUserInterfaceStyle = .dark
    area.layoutIfNeeded()
    if area.traitCollection.userInterfaceStyle != .dark || chips().count != 1 {
      failures.append("dark background")
    }
    // A scene update can arrive under the window's light appearance.
    UITraitCollection(userInterfaceStyle: .light).performAsCurrent {
      area.textInputResetRecycled()
      area.applyDecorations()
      if chips().count != 1 { failures.append("local dark background on repaint") }
    }
    area.overrideUserInterfaceStyle = .unspecified
    area.layoutIfNeeded()
    let font = area.font!
    let width = chips().first?.frame.width ?? 0
    area.font = font.withSize(font.pointSize * 1.5)
    area.applyDecorations()
    if (chips().first?.frame.width ?? 0) <= width { failures.append("font repaint") }
    area.layoutIfNeeded()
    if (chips().first?.frame.width ?? 0) <= width { failures.append("font layout") }
    area.font = font
    area.applyDecorations()
    let container = area.textContainer
    let size = container.size
    container.widthTracksTextView = false
    container.size.width = face(0)!.pointSize * 3
    area.setNeedsLayout()
    area.layoutIfNeeded()
    let wrapped = chips()
    if wide.count != 1 || wide.first != 6
      || Set(wrapped.map { $0.frame.minY }).count != wrapped.count || wrapped.count < 2
      || wrapped.contains(where: { $0.cornerRadius <= 0 })
    {
      failures.append("rounded lines \(wide.count) then \(wrapped.map { $0.frame })")
    }
    container.size = size
    container.widthTracksTextView = true
    area.setNeedsLayout()
    area.layoutIfNeeded()
    if chips().count != 1 || area.typingAttributes[.backgroundColor] != nil
      || area.textStorage.attribute(.backgroundColor, at: 11, effectiveRange: nil) != nil
    {
      failures.append("background after reflow")
    }
    area.selectedRange = NSRange(location: 0, length: 18)
    area.copy(nil)
    if UIPasteboard.general.string != source { failures.append("copied source") }
    area.selectedRange = NSRange(location: 18, length: 0)
    area.insertText("x")
    if !chips().isEmpty { failures.append("stale chips after typing") }
    if face(18) != face(0) { failures.append("inherited comment font") }
    area.undoManager?.undo()
    if area.text != source || area.selectedRange.location != 18 { failures.append("undo") }
    area.selectedRange = NSRange(location: 10, length: 2)
    area.setMarkedText("あい", selectedRange: NSRange(location: 2, length: 0))
    area.applyDecorations()
    if area.markedTextRange == nil { failures.append("lost candidate") }
    area.insertText("あい")
    if area.text != "let x = 1;あい/ note" || area.selectedRange.location != 12 {
      failures.append("committed candidate")
    }
    area.textInputResetRecycled()
    if Mirror(reflecting: area).children.contains(where: {
      $0.label == "fieldFont" && $0.value as? UIFont != nil
    }) {
      failures.append("kept recycled font")
    }
    finish()
  }

  private func finish() {
    let row: [String: Any] = ["failures": failures, "steps": stage + 1]
    let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("decorations.json")
    try! JSONSerialization.data(withJSONObject: row).write(to: path, options: .atomic)
  }
}
