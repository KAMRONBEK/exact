import UIKit

extension SessionView {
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
      ranges.contains(where: { $0.length > 0 }),
      let generation = snapshot?.node(id)?.generation, area.ranges == ranges,
      let source = area.text
    else { return nil }
    let items = markdownFormats(source, ranges).map { title, command, checked in
      UIAction(title: title, state: checked ? .on : .off) { [weak self, weak area] _ in
        // The field can be recycled or changed while the menu is visible.
        guard let self, let area, area.textInputHost === self, area.isFirstResponder,
          area.markdownMode != 0, area.tag == Int(id),
          self.snapshot?.node(id)?.generation == generation,
          area.ranges == ranges, area.text?.utf8.elementsEqual(source.utf8) == true
        else { return }
        _ = area.applyMarkdown(command)
      }
    }
    guard !items.isEmpty else { return nil }
    return UIMenu(children: suggestedActions + [UIMenu(title: "Format", children: items)])
  }
}

final class MarkdownTextArea: MarkdownTextAreaBase {
  // The enclosing range of a split selection also covers text that is not selected.
  fileprivate var ranges: [NSRange] {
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
      let id = UInt32(exactly: tag), host.textInputPermitsEdit(self),
      let row: ExactSceneFieldHints = host.snapshot?.row(id, .fieldhints)
    else { return 0 }
    return row.markdown
  }

  // Return replaces one range.
  private var activeMode: UInt32 { isFirstResponder && ranges.count == 1 ? markdownMode : 0 }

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

  // One replacement gives list renumbering a single Undo step. UIKit owns plain newlines.
  fileprivate func applyMarkdown(_ command: String) -> Bool {
    let before = ranges
    guard let edit = markdownEdit(textStorage, before, command),
      // An edit that the field refuses must not leave an undo step.
      delegate?.textView?(
        self, shouldChangeTextIn: edit.span, replacementText: edit.text.string) != false
    else { return false }
    func select(_ area: MarkdownTextArea, _ ranges: [NSRange]) { area.ranges = ranges }
    undoMarkdown(undoManager, self, before, edit.selections, select) {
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
