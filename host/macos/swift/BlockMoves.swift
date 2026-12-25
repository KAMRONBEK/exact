// Linked only for a plan that moves Markdown blocks.
extension MacMarkdownEditor {
  /// Nil if the command moves no block.
  func moveBlock(_ command: String) -> (() -> Void)? {
    BlockMove.named(command).map { move in { [weak self] in _ = self?.moveBlock(move) } }
  }

  @discardableResult func moveBlock(_ move: BlockMove) -> Bool {
    guard let area = editable, let storage = area.textStorage,
      let result = move.run(storage, macRanges(area))
    else { return false }
    let moved = result.edit.map { apply($0, to: area) } ?? false
    NSAccessibility.post(
      element: area.window ?? area, notification: .announcementRequested,
      userInfo: [
        .announcement: result.announcement,
        .priority: NSAccessibilityPriorityLevel.high.rawValue,
      ])
    return moved
  }

  /// Both moves of the block at the selection. One that cannot happen is disabled.
  func moveMenu() -> NSMenu {
    let menu = NSMenu(title: "Move Block")
    menu.autoenablesItems = false
    for move in BlockMove.offered {
      let item = menu.addItem(
        withTitle: move.title, action: #selector(chooseMove(_:)), keyEquivalent: "")
      item.target = self
      item.representedObject = move
      let edit = editable.flatMap { area in
        area.textStorage.flatMap { move.run($0, macRanges(area))?.edit }
      }
      item.isEnabled = edit != nil
    }
    return menu
  }

  func offerMoves(_ menu: NSMenu) {
    guard moves else { return }
    let moves = moveMenu()
    menu.addItem(withTitle: moves.title, action: nil, keyEquivalent: "").submenu = moves
  }

  @objc private func chooseMove(_ item: NSMenuItem) {
    if let move = item.representedObject as? BlockMove { moveBlock(move) }
  }
}

extension MacMarkdownArea {
  override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? {
    let actions = super.accessibilityCustomActions()
    guard let editor = formatting as? MacMarkdownEditor, editor.moves, editor.editable != nil
    else { return actions }
    return (actions ?? [])
      + BlockMove.offered.map { move in
        NSAccessibilityCustomAction(name: move.title) { [weak editor] in
          editor?.moveBlock(move) ?? false
        }
      }
  }
}
