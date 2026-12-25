extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView? {
      if name == "search" {
        return window.toolbar?.items.lazy.compactMap { ($0 as? NSSearchToolbarItem)?.searchField }
          .first
      }
      let view = find(name).flatMap { host.views[$0] }
      return (view as? SceneTextAreaScroll)?.textArea ?? view
    }
    func editor(_ name: String) -> NSTextView? {
      let view = view(name)
      return view as? NSTextView ?? (view as? NSTextField)?.currentEditor() as? NSTextView
    }
    func shown(_ name: String) -> String {
      editor(name)?.string ?? (view(name) as? NSTextField)?.stringValue ?? "no field"
    }
    // Three editors have an input handler and no value, so the page only hears their text.
    let heard = ["loose": "heard", "note": "noted", "search": "asked"]
    func page(_ name: String) -> String {
      find(heard[name] ?? name).flatMap { host.snapshot?.text($0) } ?? "no node"
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline {
          let fields = ["user", "free", "note", "rich", "copies", "search"].map {
            "\($0)=\(shown($0))|\(page($0))"
          }
          fatalError("\(label): \(fields) password \(shown("pass").count)|\(page("pass").count)")
        }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    // A background gives the column a view of its own, and the fields move into it.
    weak var parent: NSView?
    // A press confirms a composition first. The page changes here as it does when a reply arrives.
    func mode(_ value: String) {
      precondition(host.deliverFieldText(nodeId: find("mode")!, value: value))
      until("mode \(value)") {
        guard page("mode") == value else { return false }
        if value == "gone" { return view("user") == nil }
        return (view("user")?.superview !== parent) == (value == "framed")
          && ["user", "free", "draft", "pass", "loose", "later", "copies", "search"].allSatisfy {
            (view($0) as? NSControl)?.isEnabled == (value != "saving")
          }
      }
    }
    func turn() {
      var turned = false
      DispatchQueue.main.async { turned = true }
      until("a turn of the main queue") { turned }
    }
    // A draft or a late event that was sent before this has reached the page after it.
    func settle() {
      turn()
      mode("idle")
      mode("")
    }
    func enter(_ name: String) -> NSTextView {
      if name == "search" {
        precondition(host.focusMacNodeById(find(name)!, notifyEngine: true))
      } else {
        precondition(window.makeFirstResponder(view(name)))
      }
      guard let editor = editor(name) else { fatalError("\(name) did not start an edit") }
      return editor
    }
    window.setContentSize(NSSize(width: 990, height: 688))
    until("mounted fields") { find("mode") != nil && view("search")?.window === window }
    if !window.isKeyWindow { window.becomeKey() }
    parent = view("user")?.superview

    let range = NSRange(location: 5, length: 2)
    let fields = [
      "user", "free", "draft", "pass", "loose", "later", "note", "rich", "copies", "search",
    ]
    // No handler reads the first two. The page keeps the value that it shows. The third reports its
    // text when the edit ends.
    let unread = ["free", "draft", "later"]
    for change in ["saving", "framed"] {
      for name in fields {
        autoreleasepool {
          // Every text is new. AppKit falls back to the text from before the edit.
          let value = "Plan 🌊 \(change) \(name)"
          let kept = unread.contains(name) ? page(name) : nil
          var edit = enter(name)
          edit.selectAll(nil)
          edit.insertText(value, replacementRange: edit.selectedRange())
          until("the page reads \(name)") { page(name) == kept ?? value }
          edit.setSelectedRange(range)
          mode(change)
          precondition(shown(name) == value, "\(change) dropped the edit of \(name)")
          let secret = ["pass", "loose", "later"].contains(name)
          if secret, change == "saving" {
            precondition(edit.string.isEmpty, "the window's shared editor kept a password")
          }
          mode("")
          precondition(
            shown(name) == value && page(name) == kept ?? value, "\(name) did not return")
          // Recipients come back as tokens. They keep their confirmed text only.
          if name == "copies" { return }
          edit = editor(name) ?? enter(name)
          precondition(edit.string == value, "\(name) came back with \(edit.string.count) letters")
          if name != "note", name != "rich" {
            // The toolbar search selects its whole text when it takes focus.
            if name == "search" { edit.setSelectedRange(range) }
            precondition(edit.selectedRange() == range, "\(change) lost the selection of \(name)")
            edit.insertText("the", replacementRange: edit.selectedRange())
            until("a later edit of \(name)") {
              page(name) == kept ?? "Plan the \(change) \(name)"
            }
          }
          // A password field takes no marked text.
          if secret {
            window.makeFirstResponder(nil)
            until("the end of the edit of \(name)") { page(name) == "Plan the \(change) \(name)" }
            return
          }
          let ends = page("ends")
          edit.selectAll(nil)
          edit.insertText("\(change) ", replacementRange: edit.selectedRange())
          until("the text before the composition of \(name)") { page(name) == kept ?? "\(change) " }
          let inputs = Int(page("inputs"))!
          edit.setMarkedText(
            "ka", selectedRange: NSRange(location: 2, length: 0),
            replacementRange: edit.selectedRange())
          precondition(edit.hasMarkedText())
          mode(change)
          let text = "\(change) ka"
          precondition(shown(name) == text, "\(change) dropped the composition of \(name)")
          if change == "saving", name == "note" {
            precondition(page(name) == "saving ", "a disabled editor sent its draft")
          }
          mode("")
          // A moved field goes on with its edit and reports it at the end.
          if change == "framed" { window.makeFirstResponder(nil) }
          until("the composition of \(name)") {
            shown(name) == text && page(name) == kept ?? text
          }
          // The page hears of no composition that a disabled field ended, and a field that has lost
          // the shared editor reports none of another field.
          settle()
          if change == "saving" || (name != "user" && name != "note") {
            precondition(page("ends") == ends, "\(name) reported the end of a composition")
          }
          window.makeFirstResponder(nil)
          settle()
          if change == "saving", name == "note" {
            let report = page("report")
            guard report == "insertText[ka]9;move[saving ka]9;" else {
              fatalError("resumed edit received \(report)")
            }
          }
          if name == "note" || name == "search" {
            precondition(Int(page("inputs")) == inputs + 1, "\(name) sent its text more than once")
          }
        }
      }
      // The page changes these two after their edits. It still has its old value of the second one,
      // and that must not replace the text.
      mode("saving")
      mode("")
      for name in ["free", "draft"] {
        precondition(shown(name) == "\(change) ka", "\(name) lost its text after the edit")
      }
    }

    let value = "Plan 🌊 meeting"
    autoreleasepool {
      // The page answers during an interruption: its values win, and the password is gone.
      for name in ["user", "pass"] {
        let edit = enter(name)
        edit.selectAll(nil)
        edit.insertText(value, replacementRange: edit.selectedRange())
        until("a last edit of \(name)") { page(name) == value }
      }
      mode("saving")
      precondition(shown("pass") == value)
      guard host.performAccessiblePress(find("refuse")!) else { fatalError("no reply") }
      until("the reply") { shown("user") == "New" && shown("pass").isEmpty }
      mode("")
      precondition(enter("user").string == "New" && enter("pass").string.isEmpty)
      window.undoManager?.undo()
      precondition(shown("pass").isEmpty && shown("user") == "New", "undo brought an edit back")
      // Its value also wins over a composition that the interruption confirmed.
      let edit = enter("user")
      edit.selectAll(nil)
      edit.insertText("Old ", replacementRange: edit.selectedRange())
      until("the text before a composition") { page("user") == "Old " }
      edit.setMarkedText(
        "ka", selectedRange: NSRange(location: 2, length: 0),
        replacementRange: edit.selectedRange())
      mode("saving")
      precondition(shown("user") == "Old ka" && page("user") == "Old ")
      guard host.performAccessiblePress(find("refuse")!) else { fatalError("no reply") }
      until("the reply to a composition") { shown("user") == "New" }
      mode("")
      settle()
      precondition(shown("user") == "New" && page("user") == "New", "an old draft won")
    }

    autoreleasepool {
      // A field that comes back read-only keeps a confirmed composition until it can send it.
      let edit = enter("user")
      edit.selectAll(nil)
      edit.insertText("Old ", replacementRange: edit.selectedRange())
      until("the text before a lock") { page("user") == "Old " }
      edit.setMarkedText(
        "ka", selectedRange: NSRange(location: 2, length: 0),
        replacementRange: edit.selectedRange())
      for value in ["saving", "locked"] {
        mode(value)
        turn()
      }
      settle()
      precondition(shown("user") == "Old ka", "a lock dropped a composition")
      _ = enter("user")
      window.makeFirstResponder(nil)
      until("the composition after a lock") { page("user") == "Old ka" }
    }

    // A text area that was not edited reports no selection when it is enabled again.
    _ = enter("note")
    window.makeFirstResponder(nil)
    settle()
    let picks = page("picks")
    mode("saving")
    mode("")
    // The enabling can queue a draft, and that draft a report of the selection.
    turn()
    settle()
    precondition(page("picks") == picks, "an enabled text area reported a selection")

    if !macCoreOffMain {
      // The direct engine replaces a field at once. The text that the old one still had to send must
      // not reach the new one.
      let edit = enter("user")
      edit.selectAll(nil)
      edit.insertText("Old ", replacementRange: edit.selectedRange())
      edit.setMarkedText(
        "ka", selectedRange: NSRange(location: 2, length: 0),
        replacementRange: edit.selectedRange())
      mode("saving")
      let old = view("user")
      for value in ["", "gone", ""] {
        precondition(host.deliverFieldText(nodeId: find("mode")!, value: value))
      }
      precondition(view("user") != nil && view("user") !== old, "the field was not replaced")
      settle()
      precondition(page("user") == "Old " && shown("user") == "Old ", "a removed field sent text")
    }

    autoreleasepool {
      // Another page covers this one during the edit of a password.
      let edit = enter("pass")
      edit.insertText(value, replacementRange: edit.selectedRange())
      until("a password") { page("pass") == value }
      guard host.performAccessiblePress(find("cover")!) else { fatalError("no cover") }
      until("the cover") {
        find("uncover") != nil && view("pass")?.isHiddenOrHasHiddenAncestor != false
      }
      precondition(edit.string.isEmpty, "the covered page left a password in the shared editor")
      guard host.performAccessiblePress(find("uncover")!) else { fatalError("no way back") }
      until("the page") {
        view("pass")?.isHiddenOrHasHiddenAncestor == false
      }
      precondition(shown("pass") == value && page("pass") == value, "the cover dropped a password")
    }

    weak var removed: NSView?
    autoreleasepool {
      let edit = enter("pass")
      removed = view("pass")
      mode("gone")
      precondition(edit.string.isEmpty)
    }
    until("the removed password field is released") { removed == nil }
    mode("")
    precondition(shown("pass") == value && shown("free").isEmpty)
  }
}
