import UIKit

// A search bar can replace its editor. Keep the same one through the commit.
private final class SelectionBar: UISearchBar {
  let editor = SelectionSearchField(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
  override var searchTextField: UISearchTextField { editor }
}

private protocol SelectionEditor: TextInputView {
  var active: Bool { get set }
}

private final class SelectionArea: SceneTextArea, SelectionEditor {
  var active = true
  override var isFirstResponder: Bool { active }
}

private final class SelectionField: UITextField, SelectionEditor {
  var active = true
  override var isFirstResponder: Bool { active }
}

private final class SelectionSearchField: UISearchTextField, SelectionEditor {
  var active = true
  override var isFirstResponder: Bool { active }
}

extension SearchEvents {
  func syncSearchControls(_ host: SessionView, _ bar: UISearchBar, _ scene: Snapshot) {}
}
private typealias SearchListOrigin = Never
private func hatchFace(_ host: SessionView, _ id: UInt32, replacing: UIView) {}
private func revealSearchResults(_ host: SessionView, _ bar: UISearchBar) {}
private func applySearchGate(_ field: UITextField, _ snapshot: Snapshot, _ node: ExactSceneNode) {}
extension Snapshot {
  func name(_ id: UInt32) -> String? { nil }
}
extension SessionView {
  func testIdentifier(_ id: UInt32) -> String? { nil }
}

extension TextAreaProbeMain {
  static func checkPostEditRange(_ host: SessionView, _ s: Snapshot, _ area: SceneTextArea) {
    // Keep the pasted text literal between two letters.
    let spacing = area.smartInsertDeleteType
    area.smartInsertDeleteType = .no
    defer { area.smartInsertDeleteType = spacing }
    s.hints[2]!.editor_events = 1 << 16
    for (inserted, offset) in [("猫", 2), ("🍑", 3)] {
      area.text = "AB"
      area.selectedRange = NSRange(location: 1, length: 0)
      if inserted == "猫" {
        let count = host.posts.count
        area.paste(itemProviders: [NSItemProvider(object: inserted as NSString)])
        let deadline = Date(timeIntervalSinceNow: 5)
        while host.posts.count == count && deadline.timeIntervalSinceNow > 0 {
          RunLoop.main.run(mode: .default, before: deadline)
        }
      } else {
        area.insertText(inserted)
      }
      settleSelection()
      check(
        host.posts.last?.1 == "A\(inserted)B" && host.edits == ["\(offset) \(offset)"]
          && host.selections.isEmpty, "wrong input for \(inserted) with offsets \(host.edits)")
      host.edits.removeAll()
    }
  }

  static func checkInputSelection() {
    let frame = CGRect(x: 0, y: 0, width: 320, height: 44)
    let bar = SelectionBar(frame: frame)
    let header = SearchEvents()
    let editors: [(String, SelectionEditor)] = [
      ("textarea", SelectionArea(frame: frame, textContainer: nil)),
      ("plain", SelectionField(frame: frame)),
      ("standalone", SelectionSearchField(frame: frame)),
      ("header", bar.editor),
    ]
    for (name, field) in editors {
      let host = SessionView()
      let scene = host.snapshot!
      scene.nodes[1] = ExactSceneNode(
        node: 1, generation: 1, flags: SceneFlag.editable | SceneFlag.fieldInput)
      let edit: () -> Void
      let blur: () -> Void
      field.tag = 1
      host.views[1] = field
      if field === bar.editor {
        header.host = host
        header.id = 1
        header.generation = 1
        header.bind(bar.editor, host, scene)
        bar.delegate = header
        edit = { header.searchBar(bar, textDidChange: field.textInputText) }
        blur = { header.searchBarTextDidEndEditing(bar) }
      } else if let area = field as? SceneTextArea {
        scene.nodes[1]!.flags |= SceneFlag.fieldMultiline
        host.installTextArea(area)
        edit = { host.textViewDidChange(area) }
        blur = { host.textViewDidEndEditing(area) }
      } else if let single = field as? UITextField {
        host.installField(single)
        edit = { host.edit(single) }
        blur = { host.textFieldDidEndEditing(single) }
      } else {
        preconditionFailure("unknown selection editor")
      }
      func select(_ start: Int, _ end: Int) {
        let a = field.position(from: field.beginningOfDocument, offset: start)!
        let b = field.position(from: field.beginningOfDocument, offset: end)!
        field.selectedTextRange = field.textRange(from: a, to: b)
      }
      scene.hints[1]!.editor_events = 3
      let mode = field is SceneTextArea ? "downstream" : "none"
      enum Commit { case echo, replace, blur }
      for route in [Commit.echo, .replace, .blur] {
        if route == .replace && field is SceneTextArea { continue }
        scene.texts[1] = "a😀b"
        host.fieldFace(1)
        select(3, 3)
        settleSelection()
        check(
          host.selections.last?.2 == "3 3 \(mode) change\na😀b", "\(name) missed the initial caret")
        host.selections.removeAll()
        field.setMarkedText("a中c", selectedRange: NSRange(location: 1, length: 1))
        edit()
        scene.texts[1] = route == .replace ? "q" : field.textInputText
        host.fieldFace(1)
        host.settleFields()
        settleSelection()
        check(field.markedTextRange != nil && host.selections.isEmpty, "\(name) published a mark")
        commitFromTimer(field, blur: route == .blur ? blur : nil)
        settleSelection()
        check(host.commits == ["10 a中ca😀a中cb"], "\(name) \(route) composition \(host.commits)")
        host.commits.removeAll()
        switch route {
        case .echo:
          check(
            host.selections.map(\.2) == ["4 4 \(mode) change\na😀a中cb"],
            "\(name) must report the committed caret once")
        case .replace:
          check(
            host.selections.map(\.2) == ["1 1 \(mode) change\nq"],
            "\(name) must report only the deferred replacement")
        case .blur:
          check(host.selections.isEmpty, "\(name) published a selection after blur")
        }
      }
      field.active = true
      if let area = field as? UITextView {
        _ = area.layoutManager
        check(area.textLayoutManager == nil, "expected TextKit 1")
        select(1, 1)
        host.textAreaSelections.observe(field)
        settleSelection()
        check(
          host.selections.last?.2.hasPrefix("1 1 none change") == true,
          "TextKit 1 reported a caret side")
      }
      if field === bar.editor {
        // A composition listener would settle the text itself.
        scene.hints[1]!.editor_events = 0
        scene.hints[1]!.max_length_plus_one = 4
        scene.texts[1] = ""
        host.fieldFace(1)
        host.settleFields()
        field.setMarkedText("hello", selectedRange: NSRange(location: 5, length: 0))
        edit()
        scene.texts[1] = "hello"
        host.fieldFace(1)
        host.settleFields()
        host.posts.removeAll()
        commitFromTimer(field, blur: nil)
        check(host.posts.map(\.1) == ["hel"], "header must limit a commit without a report")
        scene.hints[1]!.max_length_plus_one = 0
        scene.hints[1]!.editor_events = 3
      }
      guard let field = field as? UITextField else { continue }
      if let line = field as? SelectionField {
        #if SCROLL
          line.text = ""
          line.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
          edit()
          host.settleFields()
          // Silence the delegates so only the run-loop fallback can report confirmation.
          line.delegate = nil
          line.removeTarget(host, action: #selector(SessionView.edit(_:)), for: .editingChanged)
          DispatchQueue.main.async {
            host.caretRequests = 0
            line.unmarkText()
            host.installField(line)
            for _ in 0..<2 {
              let stop = CFRunLoopObserverCreateWithHandler(
                nil, CFRunLoopActivity.beforeWaiting.rawValue, false, 1
              ) { _, _ in CFRunLoopStop(CFRunLoopGetMain()) }
              CFRunLoopAddObserver(CFRunLoopGetMain(), stop, .defaultMode)
              CFRunLoopRunInMode(.defaultMode, 1, false)
            }
            check(
              host.caretRequests == 1,
              "one confirmation requested the caret \(host.caretRequests) times")
          }
          settleSelection()
          settleSelection()
          check(host.commits == ["12 かなかな"], "unchanged confirmation \(host.commits)")
          host.commits.removeAll()
        #endif
        let original = scene.nodes[1]!.flags
        scene.nodes[1]!.flags =
          SceneFlag.editable | SceneFlag.fieldPolicy
          | SceneFlag.fieldEditable | SceneFlag.fieldComputed
        scene.hints[1]!.editor_events = 2
        scene.texts[1] = "ab"
        host.fieldFace(1)
        select(1, 1)
        line.insertText("x")
        edit()
        settleSelection()
        check(line.text == "ab", "composition-only field kept a plain edit: \(line.text ?? "")")
        check(host.commits.isEmpty, "plain edit completed a composition")
        enum Finish { case disabled, inert, startOnly, delivered }
        for finish in [Finish.disabled, .inert, .startOnly, .delivered] {
          scene.hints[1]!.editor_events = finish == .startOnly ? 8 : 2
          scene.texts[1] = "ab"
          host.fieldFace(1)
          select(1, 1)
          line.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
          edit()
          line.unmarkText()
          host.textInputDidChangeSelection(line)
          if finish == .disabled { scene.nodes[1]!.flags |= SceneFlag.disabled }
          if finish == .inert { scene.inertIds.insert(1) }
          scene.texts[1] = "reply"
          host.fieldFace(1)
          host.settleFields()
          check(line.text == "aかb", "assignment ran before compositionend")
          settleSelection()
          if finish == .delivered {
            check(host.commits == ["6 かaかb"], "lost the last candidate: \(host.commits)")
            // The editor can change before its next edit callback.
            line.text = "aかxb"
            host.settleFields()
          } else {
            check(host.commits.isEmpty, "unexpected completion for \(finish)")
          }
          check(line.text == "reply", "\(finish) lost the assignment: \(line.text ?? "")")
          host.commits.removeAll()
          scene.nodes[1]!.flags &= ~SceneFlag.disabled
          scene.inertIds.remove(1)
        }
        scene.nodes[1]!.flags = original
        scene.hints[1]!.editor_events = 3
        line.text = "前"
        select(1, 1)
        line.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
        edit()
        line.unmarkText()
        line.setMarkedText("ご", selectedRange: NSRange(location: 1, length: 0))
        edit()
        line.unmarkText()
        host.textInputDidChangeSelection(line)
        settleSelection()
        check(host.commits == ["6 ご前かなご"], "updated mark \(host.commits)")
        host.commits.removeAll()
        line.text = ""
        line.setMarkedText("かな", selectedRange: NSRange(location: 2, length: 0))
        edit()
        host.settleFields()
        line.unmarkText()
        host.textInputDidChangeSelection(line)
        scene.texts[1] = "abcdefghijkl"
        host.fieldFace(1)
        settleSelection()
        check(host.commits == ["12 かなかな"], "assignment replaced commit \(host.commits)")
        host.commits.removeAll()
        select(10, 10)
        line.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
        edit()
        line.unmarkText()
        line.text = ""
        host.textInputDidChangeSelection(line)
        settleSelection()
        check(host.commits == ["0 "], "cleared mark \(host.commits)")
        host.commits.removeAll()
        line.text = "ab"
        select(1, 1)
        line.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
        edit()
        line.insertText("かbか")
        host.textInputDidChangeSelection(line)
        settleSelection()
        check(host.commits == ["14 かbかaかbかb"], "shortened conversion \(host.commits)")
        for (value, data) in [
          ("a😀b", "8 😀"), ("😀b", "0 "), ("a😀", "0 "),
          ("xaかb", "6 か"), ("aかbx", "6 か"), ("aaかb", "6 か"), ("aかbb", "6 か"),
          ("aかbかb", "6 か"), ("removed", "0 "),
        ] {
          host.commits.removeAll()
          line.text = "ab"
          select(1, 1)
          line.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
          edit()
          line.unmarkText()
          line.text = value
          host.textInputDidChangeSelection(line)
          settleSelection()
          check(host.commits == [data + value], "wrong committed segment \(host.commits)")
        }
      }
      for edits in [true, false] {
        host.listenEdits = edits
        scene.texts[1] = "a😀b"
        host.fieldFace(1)
        select(1, 3)
        settleSelection()
        host.selections.removeAll()
        scene.texts[1] = "q"
        host.fieldFace(1)
        settleSelection()
        check(
          field.textInputSelection == NSRange(location: 1, length: 0)
            && host.selections.map(\.2) == ["1 1 \(mode) change\nq"],
          "\(name) must report the replacement caret once with edits=\(edits)")
      }
      scene.hints[1]!.editor_events = 0
      scene.hints[2]!.editor_events = 1
      host.fieldFace(1)
      settleSelection()
      host.selections.removeAll()
      scene.hintReads = 0
      select(0, 1)
      settleSelection()
      check(
        scene.hintReads == 0 && host.selections.isEmpty,
        "\(name) observed a selection without a listener")
      if field === bar.editor {
        scene.hints[1]!.editor_events = 2
        field.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0))
        edit()
        field.unmarkText()
        host.textInputDidChangeSelection(bar.editor)
        header.bind(SelectionSearchField(frame: frame), host, scene)
        settleSelection()
        check(host.commits.isEmpty, "replaced header editor delivered a stale commit")
      }
    }
  }

  // A timer lets the main queue drain before the search bar checks for a commit.
  private static func commitFromTimer(
    _ field: SelectionEditor, blur: (() -> Void)?
  ) {
    var finished = false
    let loop = CFRunLoopGetMain()
    let observer = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 10
    ) { _, _ in
      if field.markedTextRange == nil { DispatchQueue.main.async { finished = true } }
    }
    CFRunLoopAddObserver(loop, observer, .commonModes)
    defer { CFRunLoopObserverInvalidate(observer) }
    RunLoop.main.add(
      Timer(timeInterval: 0, repeats: false) { _ in
        MainActor.assumeIsolated {
          field.unmarkText()
          if let blur {
            field.active = false
            blur()
          }
        }
      }, forMode: .default)
    let deadline = Date().addingTimeInterval(5)
    while !finished && Date() < deadline {
      RunLoop.main.run(mode: .default, before: deadline)
    }
    check(finished, "composition did not settle")
  }
}
