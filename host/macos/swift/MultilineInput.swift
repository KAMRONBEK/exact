import AppKit

class MacInputArea: MacInputBase {
  private var command: String?
  private var inserted = ""

  private func editing<T>(_ kind: String?, _ action: () -> T) -> T {
    let previous = command
    command = kind ?? previous
    defer { command = previous }
    return action()
  }

  override func doCommand(by selector: Selector) {
    let kind: String? =
      switch NSStringFromSelector(selector) {
      case "deleteForward:": "deleteContentForward"
      case "deleteWordBackward:": "deleteWordBackward"
      case "deleteWordForward:": "deleteWordForward"
      case "deleteToBeginningOfLine:": "deleteSoftLineBackward"
      case "deleteToEndOfLine:": "deleteSoftLineForward"
      case "deleteToBeginningOfParagraph:": "deleteHardLineBackward"
      case "deleteToEndOfParagraph:": "deleteHardLineForward"
      case "insertNewline:", "insertNewlineIgnoringFieldEditor:", "insertLineBreak:":
        "insertLineBreak"
      case "transpose:": "insertTranspose"
      case "yank:": "insertFromYank"
      default: nil
      }
    editing(kind) { super.doCommand(by: selector) }
  }

  override func readSelection(from board: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
    editing(command ?? "insertFromPaste") { super.readSelection(from: board, type: type) }
  }

  override func paste(_ sender: Any?) {
    editing("insertFromPaste") { super.paste(sender) }
  }

  override func pasteAsPlainText(_ sender: Any?) {
    editing("insertFromPaste") { super.pasteAsPlainText(sender) }
  }

  override func cut(_ sender: Any?) { editing("deleteByCut") { super.cut(sender) } }

  override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
    editing("insertFromDrop") { super.performDragOperation(sender) }
  }

  override func shouldChangeText(
    inRanges ranges: [NSValue], replacementStrings strings: [String]?
  ) -> Bool {
    guard super.shouldChangeText(inRanges: ranges, replacementStrings: strings) else {
      return false
    }
    if !writingValue { inserted = strings?.joined() ?? "" }
    return true
  }

  override func publishEdit(_ kind: String? = nil, data: String? = nil) {
    if kind != nil { inserted = data ?? "" }
    defer { inserted = "" }
    editing(kind) { super.publishEdit(kind, data: data) }
  }

  func postEdit(_ host: SessionView, _ text: String) -> Bool {
    host.flushPendingFocusOut()
    guard let session = host.session, let scene = host.snapshot, let node = scene.node(nodeId),
      host.acceptsMacEditor(node, scene),
      (host.views[nodeId] as? NSScrollView)?.documentView === self
    else { return false }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: nodeId, generation: node.generation)
    let range = selectedRange()
    var caret = range
    _ = sourceForSelection(&caret)
    let kind = command ?? (inserted.isEmpty ? "deleteContentBackward" : "insertText")
    let record =
      "\(kind)\n\(inserted.utf8.count)\n\(inserted)\(caret.location) \(NSMaxRange(caret)) none measure\n\(text)"
    inserted = ""
    guard
      postAppNativeEventWithRequest(
        session, target, SceneNativeEvent.rangereplacement.rawValue, 0, record, scene,
        requireRun: true)
    else { return false }
    selectionWatch.reported(range)
    host.take()
    return true
  }
}

@MainActor func macPostEdit(_ draft: any MacTextDraft, _ host: SessionView, _ value: String)
  -> Bool?
{
  guard !draft.changeOnly, let area = draft as? MacInputArea else { return nil }
  return area.postEdit(host, value)
}
