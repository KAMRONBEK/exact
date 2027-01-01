import UIKit

extension FieldChecks {
  @MainActor func next() {
    if let host, CommandLine.arguments.contains("--vertical-input") {
      Task { @MainActor in await checkVerticalInput(host) }
      return
    }
    #if NAVIGATION
      if let host, CommandLine.arguments.contains("--route-selection") {
        Task { @MainActor in await checkRouteSelection(host) }
        return
      }
    #endif
    let sheet = CommandLine.arguments.contains("--sheet")
    if let host, sheet || CommandLine.arguments.contains("--stack") {
      Task { @MainActor in await checkFocus(host, sheet: sheet) }
      return
    }
    if let host, CommandLine.arguments.contains("--scan-text") {
      Task { @MainActor in await checkScan(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--field-actions") {
      Task { @MainActor in await checkFieldActions(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--a-edit-rotor") {
      Task { @MainActor in await checkParagraph(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--selection-menu") {
      Task { @MainActor in await checkMenus(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--selection-answers") {
      Task { @MainActor in await checkSelections(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--text-ranges") {
      Task { @MainActor in await checkRanges(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--composition-start") {
      Task { @MainActor in await checkStarts(host) }
      return
    }
    if let host, CommandLine.arguments.contains("--composition") {
      return checkWord(host, step: 0)
    }
    guard let host = host, host.acknowledgement == nil, let snapshot = host.snapshot,
      let field = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
        $0.accessibilityLabel == "Name"
      })
    else {
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { self.next() }
      return
    }
    let word = host.views.values.first { $0.accessibilityLabel == "Word" }
    let definition = host.views.values.first { $0.accessibilityLabel == "Definition" }
    let draft = host.views.values.first { $0.accessibilityLabel == "Draft" }
    if stage == 0 {
      firstWord = word
      firstDefinition = definition
    } else if stage == 1 {
      comparisons += 2
      if firstWord === word { failures.append("second card kept the word field") }
      if firstDefinition === definition { failures.append("second card kept the definition field") }
    }
    let rtl = CommandLine.arguments.contains("--rtl")
    let direction: UISemanticContentAttribute = rtl ? .forceRightToLeft : .forceLeftToRight
    field.semanticContentAttribute = direction
    let expected = UITextField(frame: field.frame)
    expected.semanticContentAttribute = direction
    expected.font = field.font
    expected.placeholder = ["Your name", "Full name", ""][stage]
    expected.autocapitalizationType = [.words, .allCharacters, .sentences][stage]
    expected.textContentType = [UITextContentType.name, nil, nil][stage]
    expected.autocorrectionType = stage == 1 ? .no : .default
    expected.spellCheckingType = stage == 1 ? .no : .default
    expected.returnKeyType = [.next, .send, .done][stage]
    expected.keyboardType = [.default, .emailAddress, .default][stage]
    expected.isSecureTextEntry = false
    host.addSubview(expected)
    expected.layoutIfNeeded()
    defer { expected.removeFromSuperview() }
    func placeholderInk(_ field: UITextField) -> UIColor? {
      guard let value = field.attributedPlaceholder, value.length > 0 else { return nil }
      return value.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? UIColor
    }
    func sameInk(_ a: UITextField, _ b: UITextField) -> Bool {
      func components(_ field: UITextField) -> [CGFloat]? {
        guard let ink = placeholderInk(field)?.resolvedColor(with: host.traitCollection) else {
          return nil
        }
        var r: CGFloat = 0
        var g: CGFloat = 0
        var b: CGFloat = 0
        var a: CGFloat = 0
        guard ink.getRed(&r, green: &g, blue: &b, alpha: &a) else { return nil }
        return [r, g, b, a]
      }
      let x = components(a)
      let y = components(b)
      if x == nil || y == nil { return x == y }
      return zip(x!, y!).allSatisfy { abs($0 - $1) < 0.000001 }
    }
    let rows: [(String, Bool)] = [
      ("word context", word?.textInputContextIdentifier == "word"),
      ("definition context", definition?.textInputContextIdentifier == "definition"),
      ("draft context", draft != nil && draft?.textInputContextIdentifier == nil),
      (
        "direction",
        field.effectiveUserInterfaceLayoutDirection == (rtl ? .rightToLeft : .leftToRight)
      ),
      ("placeholder", field.placeholder == expected.placeholder),
      ("capitalization", field.autocapitalizationType == expected.autocapitalizationType),
      ("content", field.textContentType == expected.textContentType),
      ("correction", field.autocorrectionType == expected.autocorrectionType),
      ("spellcheck", field.spellCheckingType == expected.spellCheckingType),
      ("return", field.returnKeyType == expected.returnKeyType),
      ("keyboard", field.keyboardType == expected.keyboardType),
      ("secure", field.isSecureTextEntry == expected.isSecureTextEntry),
      ("platform placeholder colour", sameInk(field, expected)),
    ]
    let insets = [
      UIEdgeInsets(top: 14, left: 14, bottom: 14, right: 14),
      UIEdgeInsets(top: 3, left: 19, bottom: 5, right: 7),
      .zero,
    ][stage]
    let content = field.bounds.inset(by: insets)
    for (name, actual, reference) in [
      ("text", field.textRect(forBounds: field.bounds), expected.textRect(forBounds: content)),
      (
        "editing", field.editingRect(forBounds: field.bounds),
        expected.editingRect(forBounds: content)
      ),
      (
        "placeholder", field.placeholderRect(forBounds: field.bounds),
        expected.placeholderRect(forBounds: content)
      ),
    ] {
      comparisons += 1
      if actual != reference {
        failures.append("stage \(stage) \(name) rect \(actual), expected \(reference)")
      }
    }
    for (name, equal) in rows {
      comparisons += 1
      if !equal { failures.append("stage \(stage) \(name)") }
    }
    if let tinted = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
      $0.accessibilityLabel == "Tinted"
    }) {
      let reference = UITextField(frame: tinted.frame)
      reference.placeholder = "Hint"
      if stage < 2 {
        reference.attributedPlaceholder = NSAttributedString(
          string: "Hint",
          attributes: [
            .foregroundColor: stage == 0
              ? UIColor(red: 1, green: 0, blue: 0, alpha: 128 / 255) : UIColor.blue
          ])
      }
      host.addSubview(reference)
      reference.layoutIfNeeded()
      defer { reference.removeFromSuperview() }
      comparisons += 1
      if !sameInk(tinted, reference) { failures.append("stage \(stage) placeholder colour") }
    } else {
      failures.append("tinted field missing")
    }
    if let draft = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
      $0.accessibilityLabel == "Draft"
    }) {
      draft.semanticContentAttribute = direction
      draft.layoutIfNeeded()
      if stage == 0 { draft.text = "local edit" }
      comparisons += 4
      if draft.effectiveUserInterfaceLayoutDirection != (rtl ? .rightToLeft : .leftToRight) {
        failures.append("stage \(stage) wrong draft direction")
      }
      if (draft is UISearchTextField) != (stage == 1) {
        failures.append("stage \(stage) wrong editor class")
      }
      if draft.window == nil || draft.bounds.isEmpty {
        failures.append("stage \(stage) detached editor")
      }
      if draft.text != "local edit" { failures.append("stage \(stage) lost draft") }
    } else {
      failures.append("draft field missing")
    }
    if stage < 2 {
      stage += 1
      let id = snapshot.all.first { host.views[$0] is UIButton }!
      host.press(host.views[id] as! UIControl)
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.next() }
    } else {
      finish()
    }
  }

  @MainActor private func checkWord(
    _ host: SessionView, step: Int, until: Date = Date().addingTimeInterval(10)
  ) {
    let field = host.views.values.compactMap { $0 as? UITextField }.first {
      $0.accessibilityLabel == "Word"
    }
    if step > 0 {
      let labels = host.views.values.compactMap { ($0 as? UILabel)?.text }
      var edits = "Mか"
      if step >= 2 { edits += "Mかな" }
      if step >= 4 { edits += "Iかな!" }
      if step >= 6 { edits += "Mかなかな!" }
      if step >= 7 { edits += "Iかな仮名!" }
      if step >= 8 { edits += "Mかな仮名かな!" }
      if step >= 9 { edits += "Iかな仮名!" }
      if step >= 10 { edits += "Mかな仮名かな!" }
      var trace = "Ends"
      if step >= 3 { trace += "[かな|かな]" }
      if step >= 7 { trace += "[かな仮名!|仮名]" }
      if step >= 9 { trace += "[かな仮名!|]" }
      if step >= 12 { trace += "[かな]" }
      if step >= 14 { trace += "[仮名]" }
      let marked = [1, 2, 6, 8, 10].contains(step)
      // Input and completion can publish in separate revisions.
      if host.acknowledgement != nil || host.postedRuns > 0 || !labels.contains(trace)
        || !labels.contains(edits)
        || (field?.markedTextRange != nil) != marked || (field == nil) != (step >= 11)
        || (step == 3 && field?.isFirstResponder != true)
      {
        if Date() < until {
          DispatchQueue.main.async { self.checkWord(host, step: step, until: until) }
          return
        }
        failures.append(
          "word edit \(step) expected \(trace) and \(edits), got \(labels), text \(field?.text ?? "missing"), focused \(field?.isFirstResponder == true), marked \(field?.markedTextRange != nil)"
        )
        return finish()
      }
      comparisons += 1
    }
    func press(_ label: String) {
      host.press(
        host.views.values.compactMap { $0 as? UIButton }.first { $0.accessibilityLabel == label }!)
    }
    if step >= 11,
      let confirm = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
        $0.accessibilityLabel == "Confirm"
      })
    {
      switch step {
      case 11, 12:
        if step == 12 && confirm.text != "" {
          failures.append("ignored confirmation kept \(confirm.text ?? "nil")")
        }
        confirm.becomeFirstResponder()
        if !host.textInputPermitsEdit(confirm) {
          failures.append("composition-only field refused editing")
        }
        confirm.selectAll(nil)
        confirm.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
        if step == 11 { confirm.unmarkText() } else { press("Assign") }
      case 13:
        guard let mark = confirm.markedTextRange, confirm.text == "かな",
          host.fieldValues[UInt32(confirm.tag)] == "Assigned"
        else {
          failures.append("assignment did not wait for the marked edit")
          return finish()
        }
        confirm.replace(mark, withText: "仮名")
        confirm.unmarkText()
        confirm.sendActions(for: .editingChanged)
      default:
        if confirm.text != "Assigned" {
          failures.append("conversion lost the assignment, got \(confirm.text ?? "nil")")
        }
        return finish()
      }
      DispatchQueue.main.async { self.checkWord(host, step: step + 1) }
      return
    }
    guard let field else { return finish() }
    switch step {
    case 0, 1, 5, 7, 9:
      field.becomeFirstResponder()
      let kana = step == 0 ? "か" : "かな"
      field.setMarkedText(kana, selectedRange: NSRange(location: kana.utf16.count, length: 0))
    case 2:
      field.unmarkText()
    case 3:
      field.insertText("!")
    case 4:
      field.selectedTextRange = field.textInputRange(NSRange(location: 2, length: 0))
    case 6, 8:
      if let mark = field.markedTextRange {
        field.replace(mark, withText: step == 6 ? "仮名" : "")
      }
      field.unmarkText()
      field.sendActions(for: .editingChanged)
    case 10:
      press("Remove")
      field.unmarkText()
      host.textInputDidChangeSelection(field)
    default:
      return finish()
    }
    let afterCommit = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, false, 1
    ) { _, _ in
      DispatchQueue.main.async { self.checkWord(host, step: step + 1) }
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), afterCommit, .commonModes)
  }

  @MainActor private func checkFocus(_ host: SessionView, sheet: Bool) async {
    defer { finish() }
    func settled(_ ready: () -> Bool = { true }) async -> Bool {
      let deadline = Date().addingTimeInterval(10)
      while host.acknowledgement != nil || host.postedRuns != 0 || !ready() {
        guard Date() < deadline else {
          failures.append("field did not settle at check \(comparisons)")
          return false
        }
        try? await Task.sleep(nanoseconds: 20_000_000)
      }
      return true
    }
    func field(_ name: String) -> UITextField? {
      host.views.values.compactMap { $0 as? UITextField }.first { $0.accessibilityLabel == name }
    }
    func press(_ label: String) {
      guard
        let button = host.views.values.compactMap({ $0 as? UIButton }).first(where: {
          $0.accessibilityLabel == label
        })
      else {
        failures.append("missing \(label)")
        return
      }
      host.press(button)
    }
    guard await settled({ host.window?.isKeyWindow == true && field("Query") != nil }),
      let editor = field("Query"), editor.becomeFirstResponder(), await settled()
    else {
      failures.append("could not focus Query")
      return
    }
    if sheet {
      guard let root = host.window?.rootViewController else { return failures.append("no window") }
      for label in ["Preview", "Pick", "Confirm", "Choose"] {
        if !editor.isFirstResponder {
          guard editor.becomeFirstResponder(), await settled() else {
            return failures.append("could not refocus Query")
          }
        }
        let token = NotificationCenter.default.addObserver(
          forName: UITextField.textDidEndEditingNotification, object: editor, queue: .main
        ) { [weak self] _ in
          if label != "Preview" && root.presentedViewController != nil {
            self?.failures.append("blur after presenting \(label)")
          }
        }
        defer { NotificationCenter.default.removeObserver(token) }
        press(label == "Pick" && host.seeded("late-blur") ? "Late" : label)
        guard await settled({ root.presentedViewController?.isBeingPresented == false }),
          let controller = root.presentedViewController
        else { return }
        if label == "Confirm" || label == "Choose" {
          let style: UIAlertController.Style = label == "Choose" ? .actionSheet : .alert
          if (controller as? UIAlertController)?.preferredStyle != style {
            failures.append("wrong presentation for \(label)")
          }
          controller.dismiss(animated: false)
        } else {
          press("Done")
        }
        guard
          await settled({
            controller.presentingViewController == nil && root.presentedViewController == nil
          })
        else { return }
        comparisons += 1
        if editor.isFirstResponder != (label == "Preview") {
          failures.append("\(label) returned with focus \(editor.isFirstResponder)")
        }
      }
      return
    }
    guard let peer = field("Peer"), let stack = peer.superview else {
      return failures.append("missing stacked fields")
    }
    func check(_ value: String, rank: Int, marked: Bool = false) async -> Bool {
      guard await settled() else { return false }
      let selection =
        marked ? NSRange(location: 2, length: 1) : NSRange(location: value.utf16.count, length: 0)
      let raised = rank > 2
      let top = raised ? editor : peer
      let hit = stack.hitTest(CGPoint(x: stack.bounds.midX, y: stack.bounds.midY), with: nil)
      let labels = host.views.values.compactMap { ($0 as? UILabel)?.text }
      guard let box = stack.subviews.first(where: { editor.isDescendant(of: $0) }),
        let layers = stack.layer.sublayers,
        let shadow = layers.first(where: { $0 !== box.layer && $0 !== peer.layer })
      else {
        failures.append("missing stacked view or layer")
        return false
      }
      let order =
        raised
        ? [shadow, peer.layer, box.layer]
        : rank == 0 ? [box.layer, shadow, peer.layer] : [shadow, box.layer, peer.layer]
      if layers != order || stack.subviews != (raised ? [peer, box] : [box, peer]) {
        failures.append("wrong stacking order for \(value) at rank \(rank)")
      }
      comparisons += 1
      guard editor === field("Query"), editor.isFirstResponder, editor.text == value,
        editor.textInputSelection == selection,
        editor.markedTextRange.flatMap({ editor.text(in: $0) }) == (marked ? "かな" : nil),
        labels.contains("Query[\(value)] blurs 0")
      else {
        failures.append(
          "lost edit \(value) at rank \(rank), focused \(editor.isFirstResponder), selection \(String(describing: editor.textInputSelection)), labels \(labels)"
        )
        return false
      }
      if hit?.isDescendant(of: top) != true { failures.append("wrong hit for \(value)") }
      return true
    }
    editor.insertText("a")
    guard await check("a", rank: 10) else { return }
    editor.deleteBackward()
    guard await check("", rank: 0) else { return }
    editor.insertText("b")
    guard await check("b", rank: 10) else { return }
    editor.setMarkedText("かな", selectedRange: NSRange(location: 1, length: 1))
    guard await check("bかな", rank: 10, marked: true) else { return }
    weak var materialBox: UIView?
    for rank in [1, 0, 10] {
      press("Reorder")
      guard await check("bかな", rank: rank, marked: true) else { return }
      if rank == 1 { materialBox = stack.subviews.first?.subviews.first }
      if rank == 0 && materialBox?.subviews.isEmpty != true {
        failures.append("material wrapper did not return empty to the pool")
      }
    }
  }

  @MainActor private var system: [UIAction] {
    [
      UIAction(title: "Cut") { _ in }, UIAction(title: "Copy") { _ in },
    ]
  }

  @MainActor func shows(_ text: String) -> Bool {
    host!.views.values.contains { ($0 as? UILabel)?.text == text }
  }

  @MainActor private func menu(_ input: TextInputView) -> [UIMenuElement] {
    guard let range = input.textInputSelection else { return [] }
    let menu: UIMenu?
    if let field = input as? UITextField {
      if #available(iOS 26.0, *) {
        menu = field.delegate?.textField?(
          field, editMenuForCharactersInRanges: [NSValue(range: range)], suggestedActions: system)
      } else {
        menu = field.delegate?.textField?(
          field, editMenuForCharactersIn: range, suggestedActions: system)
      }
    } else {
      let area = input as! UITextView
      menu = area.delegate?.textView?(area, editMenuForTextIn: range, suggestedActions: system)
    }
    return menu?.children ?? []
  }

  @MainActor private func select(_ input: TextInputView, _ range: NSRange) {
    input.selectedTextRange = input.textInputRange(range)
  }

  @MainActor private func checkScan(_ host: SessionView) async {
    defer { finish() }
    await expect("mount") { host.window?.isKeyWindow == true && shows("Sentence: a red book") }
    func button(_ label: String) -> UIButton? {
      host.views.values.compactMap { $0 as? UIButton }.first {
        ($0.accessibilityLabel ?? $0.currentTitle) == label
      }
    }
    guard let area = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first,
      let word = host.views.values.compactMap({ $0 as? UITextField }).first,
      let scan = button("Scan Text"), let line = button("Scan word"),
      !scan.isEnabled, !line.isEnabled, scan.allControlEvents.contains(.touchUpInside),
      area.becomeFirstResponder()
    else { return failures.append("expected two disabled camera buttons on the simulator") }
    guard
      let custom = host.views.values.first(where: {
        $0.accessibilityLabel == "Scan custom" && $0 is UIControl
      }) as? UIControl,
      !(custom is UIButton)
    else { return failures.append("expected a custom Scan Text control") }
    for button in [custom, scan, line] {
      if button.isEnabled || button.isUserInteractionEnabled
        || !button.accessibilityTraits.contains(.notEnabled)
      {
        failures.append("unavailable control \(button.accessibilityLabel ?? "scan")")
      }
    }
    press("Hide")
    await expect("hidden scan") { scan.bounds.size == .zero }
    // Model a button previously enabled on a device with a camera.
    scan.isEnabled = true
    press("Lock")
    await expect("readonly") { !area.isEditable }
    press("Hide")
    await expect("visible scan") { scan.bounds.width > 0 }
    if scan.isEnabled || scan.isUserInteractionEnabled
      || !scan.accessibilityTraits.contains(.notEnabled)
    {
      failures.append("readonly left scan enabled after showing it")
    }
    press("Lock")
    await expect("editable") { area.isEditable }
    guard area.becomeFirstResponder() else { return failures.append("focus after unlocking") }
    let id = UInt32(scan.tag)
    let range = NSRange(location: 2, length: 3)
    select(area, range)
    // UIKit sends no insert on Cancel. A new request supersedes the abandoned recipient.
    guard let cancelled = host.scanRecipient(id) else { return failures.append("missing scan") }
    for text in ["blue", "bluebell"] {
      guard let accepted = host.scanRecipient(id) else { return failures.append("missing retry") }
      cancelled.insertText("late")
      await expect("cancel") { area.text == "a red book" && area.textInputSelection == range }
      accepted.insertText(text)
      accepted.insertText("twice")
      await expect("replace with \(text)") {
        area.text == "a blue book" && shows("Sentence: a blue book")
      }
      area.undoManager?.undo()
      await expect("undo") { area.text == "a red book" && shows("Sentence: a red book") }
      select(area, range)
    }
    guard let moved = host.scanRecipient(id) else { return failures.append("missing moved scan") }
    select(area, NSRange(0..<1))
    moved.insertText("old")
    if area.text != "a red book" { failures.append("accepted moved range") }
    select(area, range)
    guard let edited = host.scanRecipient(id) else { return failures.append("missing edited scan") }
    area.text = "a red page"
    select(area, range)
    edited.insertText("old")
    if area.text != "a red page" { failures.append("accepted stale text") }
    area.text = "a red book"
    select(area, range)
    if #available(iOS 26.0, *) {
      guard let split = host.scanRecipient(id) else { return failures.append("missing split scan") }
      let halves = [NSRange(2..<3), NSRange(4..<5)]
      area.selectedRanges = halves
      if area.selectedRanges != halves || area.textInputSelection != range {
        failures.append("expected split selection inside original bounds")
      }
      split.insertText("old")
      if area.text != "a red book" { failures.append("accepted split range") }
      area.selectedRanges = [range]
    }
    guard let late = host.scanRecipient(id) else { return failures.append("missing late scan") }
    press("Next")
    await expect("retire") { host.views[UInt32(area.tag)] !== area }
    guard word.becomeFirstResponder() else { return failures.append("focus word") }
    select(word, NSRange(location: 3, length: 0))
    late.insertText("lost")
    host.scanRecipient(UInt32(line.tag))?.insertText("smith")
    await expect("caret") {
      word.text == "reds" && shows("Word: reds") && shows("Sentence: a red book")
    }
    guard let code = button("Scan code"), let scanCode = host.scanRecipient(UInt32(code.tag)) else {
      return failures.append("missing vertical input")
    }
    scanCode.insertText("one\ntwo")
    await expect("vertical input") { shows("Code: onetwo") }
  }

  @MainActor private func checkFieldActions(_ host: SessionView) async {
    defer { finish() }
    await expect("mount") { host.window?.isKeyWindow == true && shows("ready") }
    guard let word = host.views.values.compactMap({ $0 as? UITextField }).first,
      let area = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first
    else { return failures.append("missing editors") }
    let sender = UIControl()
    var previous: UIAction?
    let editors: [TextInputView] = [word, area]
    let original = editors.map { $0.inputAssistantItem.trailingBarButtonGroups }
    for (index, editor) in editors.enumerated() {
      let bar = editor.inputAssistantItem
      let leading = bar.leadingBarButtonGroups
      guard editor.becomeFirstResponder() else { return failures.append("focus") }
      let selection = NSRange(location: 2, length: index == 0 ? 1 : 3)
      select(editor, selection)
      let groups = bar.trailingBarButtonGroups
      guard bar.leadingBarButtonGroups == leading, groups.dropLast() == original[index][...],
        let buttons = groups.last?.barButtonItems, buttons.count == 1,
        let action = buttons.first?.primaryAction,
        action.title == (index == 0 ? "Add reading" : "Insert example")
      else { return failures.append("shortcut groups for \(editor.accessibilityLabel ?? "field")") }
      if index == 0 {
        editor.setMarkedText("生", selectedRange: NSRange(1..<1))
        if editor.markedTextRange == nil { failures.append("expected marked text") }
        sender.sendAction(action)
        await expect("composition") { shows("ready") }
        editor.unmarkText()
        select(editor, NSRange(3..<3))
        sender.sendAction(action)
        await expect("caret") { editor.isFirstResponder && shows("reading 3:3") }
        select(editor, selection)
      }
      sender.sendAction(action)
      if let previous { sender.sendAction(previous) }
      await expect(action.title) {
        editor.isFirstResponder && editor.textInputSelection == selection
          && shows(index == 0 ? "reading 2:3" : "example 2:5")
      }
      if index == 0 {
        for disabled in [true, false] {
          press("Lock")
          await expect("action disabled \(disabled)") {
            let current = bar.trailingBarButtonGroups.last?.barButtonItems.first?.primaryAction
            return editor.isFirstResponder && current?.attributes.contains(.disabled) == disabled
          }
        }
      }
      for toggle in ["Hide", "Read only", "Inert", "Disable"] {
        press(toggle)
        await expect("\(toggle) removes \(action.title)") {
          bar.trailingBarButtonGroups == original[index]
            && (toggle == "Hide" || !host.textInputPermitsEdit(editor))
        }
        press(toggle)
        await expect("reenable") {
          host.textInputPermitsEdit(editor) && editor.isUserInteractionEnabled
        }
        guard editor.becomeFirstResponder(),
          bar.trailingBarButtonGroups.dropLast() == original[index][...],
          let current = bar.trailingBarButtonGroups.last?.barButtonItems.first?.primaryAction,
          current.title == action.title
        else { return failures.append("missing \(action.title) after \(toggle)") }
        previous = current
      }
    }
    area.resignFirstResponder()
    if let previous { sender.sendAction(previous) }
    await expect("retire") {
      editors.map { $0.inputAssistantItem.trailingBarButtonGroups } == original
        && shows("example 2:5")
    }
  }

  /// UIKit asks the delegate for each menu and keeps its actions while the menu is up.
  @MainActor private func checkMenus(_ host: SessionView) async {
    defer { finish() }
    let sender = UIControl()
    await expect("mount") { host.window?.isKeyWindow == true && shows("asked 0 0:0") }
    guard
      let word = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
        $0.accessibilityLabel == "Word"
      }), let note = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first,
      word.becomeFirstResponder()
    else { return failures.append("missing editors") }
    // "Edit Reading" has a button in the page. "Quote" and "Look Up" have only their menu items.
    let buttons = host.views.values.filter { $0.bounds.size != .zero }.compactMap {
      ($0 as? UIButton).flatMap { $0.accessibilityLabel ?? $0.currentTitle }
    }
    let rows = host.snapshot!.children(UInt32(exactly: host.snapshot!.parent(UInt32(word.tag)))!)
      .compactMap { host.snapshot!.node($0) }.filter { $0.height > 0 }
    let gaps = zip(rows, rows.dropFirst()).map { $1.y - $0.y - $0.height }
    let spoken = (host.accessibilityElements ?? []).compactMap {
      ($0 as? NSObject)?.accessibilityLabel
    }
    for shown in [buttons, spoken]
    where !shown.contains("Edit Reading") || shown.contains("Quote") || shown.contains("Look Up") {
      failures.append("page \(shown)")
    }
    if !gaps.allSatisfy({ $0 == 8 }) { failures.append("gaps \(gaps)") }
    // UIKit would draw the controls without a box in the padding at the corner of the column.
    var corner = [UInt32](repeating: 0, count: 78 * 78)
    corner.withUnsafeMutableBytes {
      let context = CGContext(
        data: $0.baseAddress, width: 78, height: 78, bitsPerComponent: 8, bytesPerRow: 78 * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      let edge = word.convert(CGPoint.zero, to: host)
      context.translateBy(x: 0, y: 78)
      context.scaleBy(x: 1, y: -1)
      context.translateBy(x: 80 - edge.x, y: 80 - edge.y)
      host.layer.render(in: context)
    }
    if Set(corner).count != 1 { failures.append("a control without a box is drawn") }
    let second = NSRange(location: 2, length: 1)
    select(word, NSRange(location: 0, length: 1))
    await expect("first") { shows("asked 0 0:1") }
    let first = menu(word)
    select(word, second)
    await expect("second") { shows("asked 0 2:3") }
    let actions = menu(word)
    guard actions.map(\.title) == ["Cut", "Copy", "Edit Reading"],
      let ask = actions.last as? UIAction, let old = first.last as? UIAction
    else { return failures.append("menu \(actions.map(\.title))") }
    // Neither an action of an earlier selection nor one of an earlier text can run.
    sender.sendAction(old)
    word.text = "生と字"
    select(word, second)
    sender.sendAction(ask)
    word.text = "生と生"
    select(word, second)
    word.setMarkedText("せい", selectedRange: NSRange(location: 2, length: 0))
    if !menu(word).isEmpty { failures.append("a composition offered an action") }
    sender.sendAction(ask)
    word.unmarkText()
    word.text = "生と生"
    word.sendActions(for: .editingChanged)
    select(word, second)
    await expect("no stale action ran") { shows("asked 0 2:3") }
    sender.sendAction(ask)
    await expect("asked for the second occurrence") { shows("asked 1 2:3") }
    if !word.isFirstResponder || word.textInputSelection != second {
      failures.append("the action moved the selection")
    }
    // The text and range still match, and only the reading is newer.
    press("Change")
    await expect("newer reading") { shows("reading き none") }
    press("Save")
    await expect("kept the newer reading") { shows("reading き stale") }
    sender.sendAction(ask)
    await expect("asked again") { shows("asked 2 2:3") }
    press("Save")
    await expect("saved the current prompt") { shows("reading せい 2:3") }
    press("Lock")
    await expect("locked") {
      (menu(word).last as? UIAction)?.attributes.contains(.disabled) == true
    }
    sender.sendAction(ask)
    press("Lock")
    await expect("unlocked") { (menu(word).last as? UIAction)?.attributes.isEmpty == true }
    select(word, NSRange(location: 3, length: 0))
    if !menu(word).isEmpty { failures.append("a caret offered an action") }
    note.becomeFirstResponder()
    note.selectedRange = NSRange(location: 4, length: 3)
    await expect("note selection") { shows("quoted 0 4:7") }
    let titles = menu(note).map(\.title)
    if titles != ["Cut", "Copy", "Format", "Quote"] { failures.append("note menu \(titles)") }
    if let quote = menu(note).last as? UIAction { sender.sendAction(quote) }
    await expect("quoted") { shows("quoted 1 4:7") && shows("asked 2 2:3") }
    let screen = host.window?.rootViewController as? ScreenController
    guard let chord = screen?.keyCommands?.first(where: { $0.input == "y" }) else {
      return failures.append("missing ⇧⌘Y")
    }
    _ = screen?.perform(chord.action, with: chord)
    await expect("quoted by its shortcut") { shows("quoted 2 4:7") }
    // The app leaves "Define" out of the menu while the selection passes the first word. The field
    // keeps its focus and its Undo history.
    func defines(_ selection: NSRange) async -> [UIAction] {
      note.selectedRange = selection
      await expect("selection \(selection)") {
        shows("quoted 2 \(selection.location):\(NSMaxRange(selection))")
      }
      return menu(note).compactMap { $0 as? UIAction }.filter { $0.title == "Define" }
    }
    func defineChord() -> UIKeyCommand? { screen?.keyCommands?.first { $0.input == "d" } }
    let inside = NSRange(location: 0, length: 3)
    let across = NSRange(location: 0, length: 5)
    note.selectedRange = NSRange(location: 7, length: 0)
    note.insertText("!")
    await expect("typed") { note.text == "one two!" && shows("quoted 2 8:8") }
    guard let offered = await defines(inside).first, let define = defineChord() else {
      return failures.append("missing Define")
    }
    if await !defines(across).isEmpty { failures.append("Define across the boundary") }
    if !menu(note).contains(where: { $0.title == "Quote" }) { failures.append("no Quote") }
    if defineChord() != nil { failures.append("⇧⌘D across the boundary") }
    sender.sendAction(offered)
    _ = screen?.perform(define.action, with: define)
    let returned = await defines(inside)
    if returned.count != 1 { failures.append("\(returned.count) Define") }
    if !shows("defined 0") { failures.append("an absent action ran") }
    if let chord = defineChord() { _ = screen?.perform(chord.action, with: chord) }
    await expect("defined by its shortcut") { shows("defined 1") }
    if let action = returned.first { sender.sendAction(action) }
    await expect("defined") { shows("defined 2") }
    if !note.isFirstResponder || host.views[UInt32(note.tag)] !== note {
      failures.append("the field was replaced")
    }
    note.undoManager?.undo()
    await expect("undone") { note.text == "one two" }
    note.selectedRange = NSRange(location: 4, length: 3)
    await expect("note selection again") { shows("quoted 2 4:7") }
    // Neither a split selection nor a disabled editor has an action.
    guard let stale = menu(note).last as? UIAction else { return failures.append("missing Quote") }
    let last = note.selectedRange
    if #available(iOS 26.0, *) {
      // Both halves together have the bounds that the action was offered for.
      let halves = [NSRange(location: 4, length: 1), NSRange(location: 6, length: 1)]
      note.selectedRanges = halves
      if note.selectedRanges != halves || note.textInputSelection != last {
        failures.append(
          "split \(note.selectedRanges) \(String(describing: note.textInputSelection))")
      }
      let offered = note.delegate?.textView?(
        note, editMenuForTextInRanges: halves.map(NSValue.init(range:)), suggestedActions: system)
      if offered?.children.contains(where: { $0.title == "Quote" }) == true {
        failures.append("a split selection offered an action")
      }
      sender.sendAction(stale)
      note.selectedRange = last
    }
    func disabled() -> Bool {
      host.snapshot!.node(UInt32(note.tag))!.flags & SceneFlag.disabled != 0
    }
    press("Close")
    await expect("disabled") { disabled() }
    sender.sendAction(stale)
    press("Close")
    await expect("no stale quote ran") { !disabled() && shows("quoted 2 4:7") }
  }

  @MainActor private func checkVerticalInput(_ host: SessionView) async {
    defer { finish() }
    func area(_ label: String) -> UITextView? {
      host.views.values.compactMap { $0 as? UITextView }.first { $0.accessibilityLabel == label }
    }
    func check(_ ok: Bool, _ name: String) {
      if !ok { failures.append(name) }
    }
    await expect("mount") { area("Code") != nil && host.window != nil }
    guard let address = area("Address"), let code = area("Code"),
      address.becomeFirstResponder()
    else { return failures.append("missing input") }
    let url = "https://example.org/" + String(repeating: "a", count: 82)
    let empty = address.bounds.height
    UIPasteboard.general.string = url + "\r\n"
    address.paste(nil)
    await expect("paste") { address.text == url && address.bounds.height > empty }
    // At larger text sizes even the wider field can reach the cap.
    func textHeight() -> CGFloat {
      address.sizeThatFits(CGSize(width: address.bounds.width, height: .greatestFiniteMagnitude))
        .height
    }
    let wide = textHeight()
    check(address.selectedRange == NSRange(102..<102), "caret after paste")
    press("Width")
    await expect("cap") { address.bounds.width == 88 && address.bounds.height == 80 }
    check(wide < textHeight() && address.isScrollEnabled, "scroll at the cap")
    address.setMarkedText("に", selectedRange: NSRange(1..<1))
    check(address.markedTextRange != nil, "marked text")
    check(
      address.delegate?.textView?(
        address, shouldChangeTextIn: address.selectedRange, replacementText: "\n") == true,
      "the input method owns Return during composition")
    address.insertText("日")
    press("Width")
    await expect("candidate") { address.bounds.width == 340 && address.text == url + "日" }
    address.insertText("\n")
    await expect("one submit") { shows("1 " + url + "日") }
    for label in ["Locked", "Disabled", "Inert"] {
      guard let locked = area(label) else { return failures.append("missing \(label)") }
      let before = locked.selectedRange
      check(
        locked.delegate?.textView?(
          locked, shouldChangeTextIn: NSRange(1..<2), replacementText: "x\ny") == false
          && locked.text == "kept" && locked.selectedRange == before, "\(label) replacement")
      locked.insertText("x\ny")
      check(locked.text == "kept" && locked.selectedRange == before, "\(label) insert")
    }
    code.becomeFirstResponder()
    check(
      code.delegate?.textView?(
        code, shouldChangeTextIn: code.selectedRange, replacementText: "\nabcd!") == false
        && code.text == "abcd" && code.selectedRange == NSRange(4..<4),
      "delegate maxlength \(code.text.debugDescription)")
    code.selectedRange = NSRange(0..<code.text.utf16.count)
    code.insertText("w\r\nxyz!")
    check(code.text == "wxyz", "insert maxlength \(code.text.debugDescription)")
    code.insertText("\n")
    await expect("change before submit") { shows("Confirmed wxyz") }
    press("Replace")
    await expect("setRangeText") { code.text == "ab" && code.selectedRange == NSRange(0..<2) }
    code.selectedRange = NSRange(0..<code.text.utf16.count)
    await expect("selection") { shows("0:\(code.text.utf16.count)") }
    press("Commit")
    await expect("range commit") {
      shows("applied 0:2") && code.text == "xy" && code.selectedRange == NSRange(2..<2)
    }
  }

  /// Replaces the text of ranges that a menu, the page or a selection event gave to the app.
  @MainActor private func checkRanges(_ host: SessionView) async {
    defer { finish() }
    func check(_ holds: Bool, _ claim: String) { if !holds { failures.append(claim) } }
    func word() -> UITextField? {
      host.views.values.compactMap { $0 as? UITextField }.first { $0.accessibilityLabel == "Word" }
    }
    var asked = 0
    func ask(_ button: String) {
      asked += 1
      press(button)
    }
    func put(_ name: String, _ answer: String) async {
      press("Tick")
      ask("Put")
      await expect(name) { shows("\(asked) \(answer)") }
    }
    await expect("mount") { host.window?.isKeyWindow == true && shows("none") }
    guard let note = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first,
      note.becomeFirstResponder()
    else { return failures.append("missing note") }
    let second = NSRange(location: 2, length: 1)
    func keep() async {
      note.becomeFirstResponder()
      note.selectedRange = second
      press("Edit Reading")
      await expect("kept") { shows("2:3") }
    }
    func convert(_ selection: NSRange) {
      note.becomeFirstResponder()
      note.selectedRange = selection
      guard let action = menu(note).last as? UIAction, action.title == "Convert to kana"
      else { return failures.append("missing action") }
      UIControl().sendAction(action)
    }
    convert(second)
    await expect("the menu gives the second occurrence") { shows("2:3") }
    ask("Check")
    await expect("check") { shows("\(asked) current 2:3") }

    // A picker takes the focus, and an unrelated state changes.
    note.resignFirstResponder()
    await put("insert", "applied 2:5")
    check(note.text == "生とせ\nい", "insert \(note.text ?? "")")
    check(!note.isFirstResponder, "the insertion took the focus")
    note.becomeFirstResponder()
    note.undoManager?.undo()
    await expect("one undo step") { note.text == "生と生" }
    check(note.undoManager?.canUndo == false, "the insertion took several undo steps")
    await put("an undo ends the range", "stale")
    check(note.text == "生と生", "stale \(note.text ?? "")")

    await keep()
    select(note, NSRange(location: 1, length: 1))
    note.insertText("や")
    note.selectedRange = second
    await put("an edit of the same length ends the range", "stale")
    check(note.text == "生や生", "same length \(note.text ?? "")")
    select(note, NSRange(location: 1, length: 1))
    note.insertText("と")
    await keep()
    note.insertText("き")
    note.deleteBackward()
    note.insertText("生")
    await put("a reverted edit ends the range", "stale")
    check(note.text == "生と生", "reverted \(note.text ?? "")")

    await keep()
    press("Rewrite")
    await expect("rewrite") { note.text == "生と生。" }
    press("Restore")
    await expect("restore") { note.text == "生と生" }
    await put("a write by the app ends the range", "stale")

    await keep()
    select(note, NSRange(location: 3, length: 0))
    note.setMarkedText("せい", selectedRange: NSRange(location: 2, length: 0))
    await put("a composition keeps its text", "composing")
    check(note.markedTextRange != nil && note.text == "生と生せい", "composing \(note.text ?? "")")
    note.setMarkedText("", selectedRange: NSRange())
    note.unmarkText()
    await put("a composition ends the range", "stale")

    await keep()
    press("Lock")
    await expect("locked") { !note.isEditable }
    await put("read-only", "readonly")
    press("Lock")
    await expect("unlocked") { note.isEditable }
    // Another selection stays on its text.
    note.selectedRange = NSRange(location: 0, length: 1)
    await put("insert beside a selection", "applied 2:5")
    check(note.selectedRange == NSRange(location: 0, length: 1), "moved \(note.selectedRange)")

    press("Example")
    await expect("example") { note.text == "今日と今日" }
    let last = NSRange(location: 4, length: 1)
    convert(last)
    await expect("last character") { shows("4:5") }
    ask("Outside")
    await expect("must contain the selection") { shows("\(asked) invalid") }
    check(note.selectedRange == last && note.text == "今日と今日", "changed before conversion")
    ask("Apply")
    await expect("whole word") { shows("\(asked) applied 3:6") && note.text == "今日ときょう" }
    note.undoManager?.undo()
    await expect("undo conversion") { note.text == "今日と今日" }
    convert(last)
    ask("Preview")
    await expect("fresh request") { shows("\(asked) current 3:5") }
    note.insertText("月")
    await expect("intervening edit") { note.text == "今日と今月" }
    note.undoManager?.undo()
    await expect("undo intervening edit") { note.text == "今日と今日" }
    ask("Apply")
    await expect("stale after undo") { shows("\(asked) stale") && note.text == "今日と今日" }

    // Two records with the same text in one place are two fields.
    guard let first = word(), first.becomeFirstResponder() else {
      return failures.append("missing word")
    }
    select(first, NSRange(location: 0, length: 2))
    await expect("selected") { shows("0:2") }
    press("Turn")
    await expect("another record") { word() != nil && word() !== first }
    check(word()?.text == "生と生", "record \(word()?.text ?? "")")
    await put("another record ends the range", "stale")
    guard let line = word(), line.becomeFirstResponder() else {
      return failures.append("missing second word")
    }
    select(line, NSRange(location: 1, length: 2))
    await expect("selected again") { shows("1:3") }
    line.resignFirstResponder()
    await put("a line takes no newline", "applied 1:3")
  }

  @MainActor private func checkSelections(_ host: SessionView) async {
    defer { finish() }
    func check(_ holds: Bool, _ claim: String) { if !holds { failures.append(claim) } }
    var asked = 0
    /// `then` runs after the request.
    func ask(_ button: String, _ answer: String, _ name: String, then change: () -> Void = {}) async
    {
      asked += 1
      press(button)
      change()
      await expect(name) { shows("\(asked) \(answer)") }
    }
    let gone = "unavailable -1 -1"
    await expect("mount") { host.window?.isKeyWindow == true && shows("none") }
    guard let note = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first,
      note.becomeFirstResponder()
    else { return failures.append("missing note") }
    await ask("Word", "selected 1 2", "the word")
    check(note.selectedRange == NSRange(location: 1, length: 1), "word \(note.selectedRange)")
    await ask("Word", "selected 1 2", "the same word")
    let labels = host.views.values.compactMap { ($0 as? UILabel)?.text }
    let changes = labels.first { $0.hasPrefix("changes ") } ?? "changes 0"
    check(changes != "changes 0", "the first request changed nothing")
    await ask("Word", "selected 1 2", "the same word again")
    check(shows(changes), "the same range changed")
    await ask("Rest", "selected 1 3", "an end past the text")
    await expect("another change") { !shows(changes) }
    await ask("Missing", gone, "a missing field")
    await ask("Part", gone, "a line without the focus")

    await ask("Word", gone, "a hidden note") { note.isHidden = true }
    note.isHidden = false
    // Between the first reading and the answer.
    var heard = ""
    let read = { @MainActor () -> FieldReading in
      note.isHidden ? .unavailable : .holds(generation: 0, text: "", range: NSRange())
    }
    SelectionResult.answer("selected", read) {
      heard = $0
      return true
    }
    note.isHidden = true
    await expect("a note hidden after the request") { heard == "unavailable" }
    note.isHidden = false
    note.becomeFirstResponder()
    let mark = {
      self.select(note, NSRange(location: 3, length: 0))
      note.setMarkedText("せい", selectedRange: NSRange(location: 2, length: 0))
    }
    mark()
    await ask("Word", "composing -1 -1", "marked text")
    check(note.markedTextRange != nil && note.text == "A猫Bせい", "composing \(note.text ?? "")")
    note.setMarkedText("", selectedRange: NSRange())
    note.unmarkText()
    await expect("canceled") { note.text == "A猫B" }
    await ask("Word", "selected 1 2", "the word after the composition")

    press("Lock")
    await expect("locked") { !note.isEditable }
    await ask("Word", gone, "a disabled note")
    press("Lock")
    await expect("unlocked") { note.isEditable }
    note.becomeFirstResponder()
    await ask("Cover", gone, "a note behind a dialog")
    let kept = NSRange(location: 0, length: 1)
    select(note, kept)
    await ask("Word", gone, "a note under the open dialog")
    check(note.selectedRange == kept, "moved \(note.selectedRange) under a dialog")
    press("Done")

    // The selection of an edit is an input of its own. The app must keep up with both.
    let letters = "the green by the old mill road"
    let line = host.views.values.compactMap { $0 as? UITextField }.first
    for field in [line, note] as [TextInputView?] {
      guard let field, field.becomeFirstResponder() else { return failures.append("missing field") }
      select(field, NSRange(location: 0, length: field.textInputText.utf16.count))
      for letter in letters {
        field.insertText(String(letter))
        try? await Task.sleep(nanoseconds: 5_000_000)
      }
    }
    press("Save")
    await expect("every letter") { shows("\(letters)/\(letters)") }
  }

  @MainActor private func checkStarts(_ host: SessionView) async {
    defer { finish() }
    var log = "Log:"
    func hear(_ events: String, _ name: String) async {
      log += events
      if failures.isEmpty { await expect("\(name) hears \(events)") { shows(log) } }
    }
    await expect("mount") { host.window?.isKeyWindow == true && shows(log) }
    for name in ["Word", "Notes"] {
      let editor = host.views.values.compactMap { $0 as? TextInputView }.first {
        $0.accessibilityLabel == name
      }
      guard let editor, editor.becomeFirstResponder() else {
        return failures.append("missing \(name)")
      }
      func mark(_ kana: String) {
        editor.setMarkedText(kana, selectedRange: NSRange(location: kana.utf16.count, length: 0))
      }
      editor.selectedTextRange = editor.textInputRange(
        NSRange(location: 0, length: editor.textInputText.utf16.count))
      editor.insertText("one two")
      await hear("input one two;", name)
      editor.selectedTextRange = editor.textInputRange(NSRange(location: 4, length: 3))
      mark("か")
      await hear("start one two|two;input one か;", "\(name) over a selection")
      mark("かな")
      await hear("input one かな;", "\(name) in the same composition")
      editor.unmarkText()
      await hear("end one かな|かな;", name)
      mark("x")
      await hear("start one かな|;input one かなx;", "\(name) in the next composition")
      mark("")
      editor.unmarkText()
      await hear("input one かな;end one かな|;", "\(name) after a cancel")
      // The start makes the field disabled, then another time read-only.
      for word in ["Lock", "Hold"] {
        press(word)
        await expect("\(name) has \(word)") { editor.textInputText == word }
        editor.becomeFirstResponder()
        editor.selectedTextRange = editor.textInputRange(NSRange(location: 4, length: 0))
        mark("か")
        await hear("start \(word)|;end \(word)か|か;", "\(name) in \(word)")
        if editor.markedTextRange != nil { failures.append("\(name) still composes in \(word)") }
        log = "Log:"
        press("Unlock")
        await expect("unlocked") { shows(log) && editor.textInputIsEnabled }
      }
      let session = host.session
      host.session = nil
      let heard = host.beginComposition(editor, 0, 0, 8)
      host.session = session
      if heard { failures.append("\(name) counted a rejected start") }
      // A reused view does not keep the text of its former field.
      editor.selectedTextRange = editor.textInputRange(
        NSRange(location: 0, length: editor.textInputText.utf16.count))
      host.forgetMarkedRange(editor)
      mark("か")
      await hear("start |;input か;", "\(name) as another field")
      editor.unmarkText()
      await hear("end か|か;", "\(name) as another field")
      if #available(iOS 18.0, *) {
        let (typing, tools) = (editor.inlinePredictionType, editor.writingToolsBehavior)
        let off = name == "Word"
        if (typing == .no) != off || (tools == UIWritingToolsBehavior.none) != off {
          failures.append(
            "\(name) has \(typing?.rawValue ?? -9) and \(tools?.rawValue ?? -9)")
        }
      }
    }
    await checkSpaces(host)
  }

  /// Pastes a word between two letters and cuts it again, as the field's setting comes and goes.
  @MainActor private func checkSpaces(_ host: SessionView) async {
    let field = host.views.values.compactMap { $0 as? UITextField }.first {
      $0.accessibilityLabel == "Plain"
    }
    guard let field, field.becomeFirstResponder() else { return failures.append("missing Plain") }
    func select(_ start: Int, _ length: Int) {
      field.selectedTextRange = field.textInputRange(NSRange(location: start, length: length))
    }
    for (setting, pasted, cut) in [
      (UITextSmartInsertDeleteType.default, "x word y", "x y"), (.no, "xwordy", "xy"),
      (.default, "x word y", "x y"),
    ] {
      await expect("Plain takes its spaces") { field.smartInsertDeleteType == setting }
      field.text = "xy"
      select(1, 0)
      UIPasteboard.general.string = "word"
      field.paste(nil)
      await expect("Plain pastes \(pasted)") { field.text == pasted }
      select((pasted as NSString).range(of: "word").location, 4)
      field.cut(nil)
      if field.text != cut { failures.append("Plain cut to \(field.text ?? "")") }
      press("Help")
    }
  }

  @MainActor private func checkParagraph(_ host: SessionView) async {
    defer { finish() }
    await expect("mount") { host.window?.isKeyWindow == true && shows("Ready") }
    guard
      let view = host.views.values.compactMap({ $0 as? UITextView }).first(where: {
        $0.text == "生と生"
      }),
      view.becomeFirstResponder()
    else { return failures.append("missing reader") }
    view.selectedRange = NSRange(location: 2, length: 1)
    if view.accessibilityCustomActions?.isEmpty == false || !menu().isEmpty {
      failures.append("offered an unreported selection")
    }
    await expect("second occurrence") { shows("2:3:1:生") }
    func menu() -> [UIMenuElement] {
      view.delegate?.textView?(
        view, editMenuForTextIn: view.selectedRange, suggestedActions: system
      )?.children ?? []
    }
    let actions = menu()
    guard actions.map(\.title) == ["Cut", "Copy", "Save word"],
      let save = actions.last as? UIAction,
      let rotor = view.accessibilityCustomActions?.first(where: { $0.name == "Save word" }),
      #available(iOS 18.0, *), rotor.category == UIAccessibilityCustomAction.editCategory
    else { return failures.append("missing paragraph actions") }
    let sender = UIControl()
    sender.sendAction(save)
    await expect("menu") { shows("saved 2:3:1:生") }
    guard rotor.actionHandler?(rotor) == true else { return failures.append("rotor") }
    await expect("Edit") { shows("saved 2:3:1:生2:3:1:生") }
    guard view.becomeFirstResponder() else { return failures.append("focus paragraph") }
    press("Clear")
    await expect("collapse") {
      view.selectedRange.length == 0 && !view.isFirstResponder && shows("0:0:0:")
    }
    if !menu().isEmpty || view.accessibilityCustomActions?.isEmpty == false
      || rotor.actionHandler?(rotor) == true
    {
      failures.append("collapsed selection retained actions")
    }
    view.selectedRange = NSRange(location: 0, length: 1)
    await expect("first occurrence") { shows("0:1:1:生") }
    sender.sendAction(save)
    if rotor.actionHandler?(rotor) == true { failures.append("saved another occurrence") }
    let first = view.accessibilityCustomActions?.first
    press("Replace")
    await expect("replacement") {
      view.text == "本と本" && view.selectedRange.length == 0 && shows("0:0:0:")
        && shows("saved 2:3:1:生2:3:1:生")
    }
    view.selectedRange = NSRange(location: 0, length: 1)
    await expect("new source") { shows("0:1:1:本") }
    if let first, first.actionHandler?(first) == true { failures.append("saved replaced text") }
    view.selectedRange = NSRange()
    await expect("clear before sheet") { shows("0:0:0:") }
    guard let id = host.views.first(where: { $0.value === view })?.key else {
      return failures.append("missing paragraph node")
    }
    press("Open")
    await expect("covered") {
      guard let sheet = host.window?.rootViewController?.presentedViewController else {
        return false
      }
      return !sheet.isBeingPresented
    }
    view.selectedRange = NSRange(location: 2, length: 1)
    view.delegate?.textViewDidChangeSelection?(view)
    await withCheckedContinuation { c in DispatchQueue.main.async { c.resume() } }
    if !shows("0:0:0:") { failures.append("reported under sheet") }
    press("Done")
    await expect("uncovered") { host.window?.rootViewController?.presentedViewController == nil }
    view.selectedRange = NSRange(location: 2, length: 1)
    view.delegate?.textViewDidChangeSelection?(view)
    await expect("retry selection") { shows("2:3:1:本") }
    guard
      let markdown = host.views.values.compactMap({ $0 as? UITextView }).first(where: {
        $0.text.hasPrefix("Heading")
      })
    else { return failures.append("missing selectable Markdown") }
    let storage = markdown.textStorage
    func range(_ word: String) -> NSRange { (storage.string as NSString).range(of: word) }
    guard storage.string == "Heading\n\nA bold word code gone link" else {
      return failures.append("Markdown displayed \(storage.string.debugDescription)")
    }
    func font(_ word: String) -> UIFont? {
      storage.attribute(.font, at: range(word).location, effectiveRange: nil) as? UIFont
    }
    if (font("Heading")?.pointSize ?? 0) <= (font("A")?.pointSize ?? 0) {
      failures.append("Markdown heading size")
    }
    for (word, trait) in [
      ("Heading", UIFontDescriptor.SymbolicTraits.traitBold), ("bold", .traitBold),
      ("word", .traitItalic), ("code", .traitMonoSpace),
    ] {
      if font(word)?.fontDescriptor.symbolicTraits.contains(trait) != true {
        failures.append("Markdown font for \(word)")
      }
    }
    let strike = storage.attribute(
      .strikethroughStyle, at: range("gone").location, effectiveRange: nil)
    if (strike as? Int ?? 0) == 0 {
      failures.append("Markdown strikethrough")
    }
    let link = storage.attribute(.link, at: range("link").location, effectiveRange: nil) as? URL
    if link?.absoluteString != "https://example.test" { failures.append("Markdown link") }
    markdown.selectedRange = range("bold")
    markdown.delegate?.textViewDidChangeSelection?(markdown)
    await expect("Markdown selection") { shows("11:15:1:bold") }
    var saved = "saved 2:3:1:生2:3:1:生"
    for (text, location, expected, action) in [
      ("🌊é B C", 7, "8:9:1:C", "Save phrase"),
      ("By \u{fffc} now", 3, "3:6:1:Red", "Save label"),
    ] {
      guard
        let reader = host.views.values.compactMap({ $0 as? UITextView }).first(where: {
          $0.textStorage.string == text
        })
      else {
        failures.append("missing formatted paragraph \(text)")
        continue
      }
      reader.selectedRange = NSRange(location: location, length: 1)
      reader.delegate?.textViewDidChangeSelection?(reader)
      await expect(action) { shows(expected) }
      guard let command = reader.accessibilityCustomActions?.first(where: { $0.name == action }),
        command.actionHandler?(command) == true
      else {
        failures.append("missing \(action)")
        continue
      }
      saved += expected
      await expect("saved \(action)") { shows(saved) }
    }
    guard
      let label = host.views.values.compactMap({ $0 as? UILabel }).first(where: {
        $0.text == "Grouped"
      }), let group = label.superview?.subviews.first(where: { $0 is UITextInteractionDelegate }),
      let input = group as? UITextInput
    else { return failures.append("missing group") }
    _ = (group as? UITextInteractionDelegate)?.interactionShouldBegin?(
      UITextInteraction(for: .nonEditable), at: label.convert(CGPoint(x: 4, y: 8), to: group))
    group.selectAll(nil)
    guard input.selectedTextRange?.isEmpty == false else { return failures.append("select group") }
    press("Clear")
    await expect("clear group") { input.selectedTextRange == nil && !group.isFirstResponder }
    guard let field = host.views.values.compactMap({ $0 as? UITextView & TextInputView }).first,
      field.becomeFirstResponder()
    else { return failures.append("missing field") }
    select(field, NSRange(location: 1, length: 2))
    await expect("field after paragraph") { shows("field 1:3") }

    press("Clear")
    await expect("keep field") {
      shows("clears 3") && field.isFirstResponder
        && field.selectedRange == NSRange(location: 1, length: 2)
    }

    let fragments = FragmentView()
    fragments.text = view.text
    fragments.selectedRange = NSRange(location: 0, length: 1)
    fragments.delegate = view.delegate
    host.views[id] = fragments
    fragments.delegate?.textViewDidChangeSelection?(fragments)
    await expect("first 256 usable rectangles") { shows("0:1:256:本") }
    host.views[id] = view

    // Advance the engine's report number so it drops the next delegate report.
    guard let target = host.snapshot?.nativeTarget(id),
      host.nativeInput(target, .selectionchange, request: .max, value: "0 0 none change\n")
    else { return failures.append("missing selection target") }
    await expect("advance report") { shows("0:0:0:") }
    view.selectedRange = NSRange(location: 1, length: 1)
    view.delegate?.textViewDidChangeSelection?(view)
    await withCheckedContinuation { c in DispatchQueue.main.async { c.resume() } }
    await expect("drop stale report") { shows("0:0:0:") }
    if view.accessibilityCustomActions?.isEmpty == false {
      failures.append("offered a dropped selection")
    }
  }

  private final class FragmentView: UITextView {
    private final class Fragment: UITextSelectionRect {
      let box: CGRect
      init(_ box: CGRect) { self.box = box }
      override var rect: CGRect { box }
    }

    override func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
      let invalid = CGRect(x: CGFloat.infinity, y: 0, width: 1, height: 1)
      return [Fragment(.zero), Fragment(invalid)]
        + (1...257).map { Fragment(CGRect(x: $0, y: 1, width: 2, height: 3)) }
    }

    override func convert(_ rect: CGRect, to view: UIView?) -> CGRect { rect }
  }
}

extension SessionView {
  fileprivate func scanRecipient<T>(_ id: T) -> (UIResponder & UIKeyInput)? { nil }
}
