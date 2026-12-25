import UIKit

extension SessionView {
  /// `line` holds a command, a newline and its argument. Nil leaves the focus where it is.
  func markdownFormat(_ field: any TextInputView, _ line: String) -> (() -> Void)? {
    let words = line.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
    guard let area = field as? MarkdownTextArea, area.markdownMode != 0, words.count == 2
    else { return nil }
    let (command, argument) = (String(words[0]), String(words[1]))
    // A block moves only in the editor that already has the focus.
    if argument.isEmpty, let move = area.moveBlock(command) {
      return area.isFirstResponder ? move : nil
    }
    guard area.change(command, argument) != nil else { return nil }
    return { _ = area.applyMarkdown(command, argument) }
  }

  func textView(
    _ view: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]
  ) -> UIMenu? {
    markdownMenu(view, [range], suggestedActions)
  }

  // Text of both directions can give one drag several ranges.
  @available(iOS 26.0, *)
  func textView(
    _ view: UITextView, editMenuForTextInRanges ranges: [NSValue], suggestedActions: [UIMenuElement]
  ) -> UIMenu? {
    markdownMenu(view, ranges.map(\.rangeValue), suggestedActions)
  }

  private func markdownMenu(
    _ view: UITextView, _ ranges: [NSRange], _ suggestedActions: [UIMenuElement]
  ) -> UIMenu? {
    guard let area = view as? MarkdownTextArea, let id = UInt32(exactly: area.tag),
      area.textInputHost === self, area.markdownMode != 0,
      let generation = snapshot?.node(id)?.generation, area.ranges == ranges,
      let source = area.text
    else { return nil }
    let current = { [weak self, weak area] () -> MarkdownTextArea? in
      // The field can be recycled or changed while the menu is visible.
      guard let self, let area, area.textInputHost === self, area.editMode != 0,
        area.tag == Int(id), self.snapshot?.node(id)?.generation == generation,
        area.ranges == ranges, area.text?.utf8.elementsEqual(source.utf8) == true
      else { return nil }
      return area
    }
    let selects = ranges.contains { $0.length > 0 }
    let items = (selects ? markdownFormats(source, ranges) : []).map { title, command, checked in
      UIAction(title: title, state: checked ? .on : .off) { _ in
        _ = current()?.applyMarkdown(command)
      }
    }
    let menus =
      (items.isEmpty ? [] : [UIMenu(title: "Format", children: items)]) + blockMenu(area, current)
    return menus.isEmpty ? nil : UIMenu(children: suggestedActions + menus)
  }

  // BlockMoves.swift takes this over for a plan that moves blocks.
  @inline(__always) private func blockMenu<T>(_: T, _: () -> T?) -> [UIMenu] { [] }
}

// FieldLength.swift takes this over for a plan with `maxlength`.
@inline(__always) private func fieldLimit<T>(_: T) -> Int? { nil }

final class MarkdownTextArea: MarkdownTextAreaBase {
  // BlockMoves.swift takes this over for a plan that moves blocks.
  @inline(__always) fileprivate func moveBlock<T>(_: T) -> (() -> Void)? { nil }

  private var fieldHints: ExactSceneFieldHints? {
    UInt32(exactly: tag).flatMap { textInputHost?.snapshot?.row($0, .fieldhints) }
  }

  // The enclosing range of a split selection also covers text that is not selected.
  var ranges: [NSRange] {
    get {
      if #available(iOS 26.0, *) { return selectedRanges }
      return [selectedRange]
    }
    set {
      if #available(iOS 26.0, *) {
        selectedRanges = newValue
      } else if let range = newValue.first {
        selectedRange = range
      }
    }
  }

  fileprivate var markdownMode: UInt32 {
    guard isEditable, markedTextRange == nil, let host = textInputHost,
      host.textInputPermitsEdit(self), let row = fieldHints
    else { return 0 }
    return row.markdown
  }

  var editMode: UInt32 { isFirstResponder ? markdownMode : 0 }

  // Return replaces one range.
  private var activeMode: UInt32 { ranges.count == 1 ? editMode & 3 : 0 }

  // Markdown is source: three hyphens are a divider, and a long dash is not.
  override func becomeFirstResponder() -> Bool {
    let source = markdownMode != 0
    (smartDashesType, smartQuotesType) = source ? (.no, .no) : (.default, .default)
    return super.becomeFirstResponder()
  }

  override var keyCommands: [UIKeyCommand]? {
    guard activeMode == 2 else { return super.keyCommands }
    let line = UIKeyCommand(input: "\r", modifierFlags: .shift, action: #selector(softReturn))
    line.wantsPriorityOverSystemBehavior = true
    return (super.keyCommands ?? []) + [line]
  }

  @objc private func softReturn() {
    if activeMode == 2 && !applyMarkdown("newline") { super.insertText("\n") }
  }

  override func insertText(_ text: String) {
    let mode = text == "\n" ? activeMode : 0
    if mode != 0 && applyMarkdown(mode == 2 ? "paragraph" : "newline") { return }
    super.insertText(text)
  }

  // UIKit owns plain newlines.
  fileprivate func applyMarkdown(_ command: String, _ argument: String? = nil) -> Bool {
    change(command, argument).map(apply) ?? false
  }

  /// Nil if the command changes nothing here.
  fileprivate func change(_ command: String, _ argument: String?) -> MarkdownEdit? {
    markdownEdit(textStorage, ranges, command, argument).flatMap { fits($0) ? $0 : nil }
  }

  // Cutting an edit to maxlength could leave half a marker.
  func fits(_ edit: MarkdownEdit) -> Bool {
    guard let limit = fieldLimit(fieldHints) else { return true }
    return textStorage.length - edit.span.length + edit.text.length <= limit
  }

  // One replacement gives list renumbering a single Undo step.
  func apply(_ edit: MarkdownEdit) -> Bool {
    // An edit that the field refuses must not leave an undo step.
    guard
      delegate?.textView?(
        self, shouldChangeTextIn: edit.span, replacementText: edit.text.string) != false
    else { return false }
    func select(_ area: MarkdownTextArea, _ ranges: [NSRange]) { area.ranges = ranges }
    undoMarkdown(undoManager, self, ranges, edit.selections, select) {
      selectedRange = edit.span
      if edit.text.length == 0 {
        deleteBackward()
      } else {
        super.insertText(edit.text.string)
      }
    }
    ranges = edit.selections
    return true
  }
}
