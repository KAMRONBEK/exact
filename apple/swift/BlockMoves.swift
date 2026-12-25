import UIKit

// Linked only for a plan that moves Markdown blocks.
extension MarkdownTextArea {
  /// Nil if the command moves no block.
  func moveBlock(_ command: String) -> (() -> Void)? {
    BlockMove.named(command).map { move in { [weak self] in _ = self?.moveBlock(move) } }
  }

  @discardableResult func moveBlock(_ move: BlockMove) -> Bool {
    guard editMode != 0, let result = move.run(textStorage, ranges) else { return false }
    let allowed = result.edit.map(fits) ?? true
    let moved = allowed && result.edit.map(apply) ?? false
    // Speak after the text view reports its own change.
    let text = NSAttributedString(
      string: allowed ? result.announcement : "Block does not fit the length limit",
      attributes: [.accessibilitySpeechQueueAnnouncement: true])
    UIAccessibility.post(notification: .announcement, argument: text)
    return moved
  }

  /// `-exact-block-handles` offers the moves while a person edits. Touch has no handle.
  fileprivate var offersMoves: Bool { editMode & 4 != 0 }

  override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
    get {
      let actions = super.accessibilityCustomActions
      guard offersMoves else { return actions }
      return (actions ?? [])
        + BlockMove.offered.map { move in
          UIAccessibilityCustomAction(name: move.title) { [weak self] _ in
            self?.moveBlock(move) ?? false
          }
        }
    }
    set { super.accessibilityCustomActions = newValue }
  }
}

extension SessionView {
  func blockMenu(_ area: MarkdownTextArea, _ current: @escaping () -> MarkdownTextArea?) -> [UIMenu]
  {
    guard area.offersMoves else { return [] }
    let items = BlockMove.offered.map { move in
      let edit = move.run(area.textStorage, area.ranges)?.edit
      return UIAction(title: move.title, attributes: edit.map(area.fits) == true ? [] : .disabled) {
        _ in current()?.moveBlock(move)
      }
    }
    return [UIMenu(title: "Move Block", children: items)]
  }
}
