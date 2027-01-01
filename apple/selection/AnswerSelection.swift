import UIKit

extension SessionView {
  // The parameters are concrete so that this overload outranks the stub of FieldRangeUIKit.
  func answerSelection(
    _ ticket: UInt32, _ words: ArraySlice<(UInt32, UInt32)>, _ unsettled: Set<UInt32>
  ) {
    answerSelection(ticket, words, unsettled, checkedRevision: false)
  }

  private func answerSelection(
    _ ticket: UInt32, _ words: ArraySlice<(UInt32, UInt32)>, _ unsettled: Set<UInt32>,
    checkedRevision: Bool
  ) {
    let id = words[words.startIndex].1
    let read = { @MainActor [weak self] () -> FieldReading in
      // For the field that has the focus, `focusEditor` only checks that it can keep it.
      guard let self, let generation = self.snapshot?.node(id)?.generation,
        let field = self.views[id] as? any TextInputView, field.isFirstResponder,
        self.focusEditor(id), !isCovered(field), let range = field.textInputSelection
      else { return .unavailable }
      guard field.markedTextRange == nil else { return .composing }
      return .holds(generation: generation, text: field.textInputText, range: range)
    }
    // A field that cannot answer keeps its selection.
    let outcome =
      read() == .unavailable
      ? "unavailable" : applyRange(words, unsettled, checkedRevision: checkedRevision)
    postSelection(ticket, outcome, read)
  }

  private func postSelection(
    _ ticket: UInt32, _ outcome: String, _ read: @escaping @MainActor () -> FieldReading
  ) {
    SelectionResult.answer(outcome, read) { [weak self] value in
      guard let self, self.session != nil else { return true }
      guard let scene = self.snapshot, let root = scene.order.first,
        let target = scene.nativeTarget(root)
      else { return false }
      return self.nativeInput(
        target, .revealend, request: UInt64(ticket), value: value, reportError: false)
    }
  }
}

/// Whether a sheet or an alert is over the field's page. UIKit leaves the focus where it was. A
/// popover leaves the page in use, and an active search is a controller of its own page.
@MainActor private func isCovered(_ field: UIView) -> Bool {
  let responders = sequence(first: field as UIResponder, next: \.next)
  guard let page = responders.lazy.compactMap({ $0 as? UIViewController }).first
  else { return false }
  return sequence(first: page, next: \.presentedViewController).dropFirst().contains {
    !$0.isBeingDismissed && $0.modalPresentationStyle != .popover && !($0 is UISearchController)
  }
}

@inline(__always) private func retiringSheet(_: some UIView, _: UIViewController) -> Bool { false }

@MainActor private final class SheetSelection: NSObject {
  static let key = unsafeBitCast(SheetSelection.self, to: UnsafeRawPointer.self)
  let id: UInt32
  weak var page: UIViewController?
  let complete: (Bool) -> Void

  private(set) var edited = false

  init(_ field: UIView, id: UInt32, page: UIViewController, _ complete: @escaping (Bool) -> Void) {
    self.id = id
    self.page = page
    self.complete = complete
    super.init()
    // An edit followed by Undo leaves the same string.
    let name =
      field is UITextView
      ? UITextView.textDidChangeNotification : UITextField.textDidChangeNotification
    NotificationCenter.default.addObserver(
      self, selector: #selector(changed), name: name, object: field)
  }

  @objc private func changed() { edited = true }
}

@MainActor func cancelSheetSelection(_ host: SessionView) {
  host.takeSheetSelection()?.complete(false)
}

@MainActor func cancelSheetSelection(_ host: SessionView, for id: UInt32) {
  host.takeSheetSelection(target: id)?.complete(false)
}

@MainActor func finishSheetSelection(_ host: SessionView, blocked: @autoclosure () -> Bool) {
  if let pending = host.takeSheetSelection(waitForDismissal: true) {
    pending.complete(!pending.edited && !blocked())
  }
}

extension SessionView {
  fileprivate func takeSheetSelection(target: UInt32? = nil, waitForDismissal: Bool = false)
    -> SheetSelection?
  {
    guard let pending = objc_getAssociatedObject(self, SheetSelection.key) as? SheetSelection,
      target == nil || target == pending.id
    else { return nil }
    if waitForDismissal, let page = pending.page, retiringSheet(self, page) { return nil }
    objc_setAssociatedObject(self, SheetSelection.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return pending
  }

  // Keep a focus and the immediately following ticketed range together. UIKit can accept
  // first responder during dismissal and still replace it as the presenter reappears.
  func holdSheetSelection(
    _ rest: ArraySlice<(UInt32, UInt32)>, _ id: UInt32, _ unsettled: Set<UInt32>
  ) -> Int? {
    guard let (kind, ticket) = rest.first, kind == 102,
      let field = views[id] as? any TextInputView,
      let page = sequence(first: field as UIResponder, next: \.next)
        .lazy.compactMap({ $0 as? UIViewController }).first,
      retiringSheet(self, page)
    else { return nil }
    let words = rest.dropFirst().prefix(7)
    guard words.first?.1 == id, words.lazy.map({ $0.0 }).elementsEqual(67...73)
    else { return nil }
    // Dismissing the keyboard can publish a layout revision while UIKit animates.
    guard matchesRangeRevision(words), !unsettled.contains(id) else { return nil }
    cancelSheetSelection(self)
    let text = field.textInputText
    let pending = SheetSelection(field, id: id, page: page) {
      [weak self, weak field, owner = session] finished in
      guard let self, self.session == owner else { return }
      let i = words.startIndex
      guard let field, self.views[id] === field,
        self.snapshot?.node(id)?.generation == words[i + 1].1,
        !isCovered(field), let window = self.window, field.window === window
      else { return self.postSelection(ticket, "unavailable") { .unavailable } }
      guard field.markedTextRange == nil else {
        return self.postSelection(ticket, "composing") { .composing }
      }
      guard finished, self.dirtyFields[id] == nil,
        field.textInputText.utf8.elementsEqual(text.utf8),
        (KeyboardHost.firstResponder(in: window) as? UITextInput)?.markedTextRange == nil
      else { return self.postSelection(ticket, "unavailable") { .unavailable } }
      self.applyFocusCommand(2, id)
      self.answerSelection(ticket, words, unsettled, checkedRevision: true)
    }
    objc_setAssociatedObject(self, SheetSelection.key, pending, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return words.endIndex
  }
}
