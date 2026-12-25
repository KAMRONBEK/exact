extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    func until(_ ready: () -> Bool) {
      let limit = Date(timeIntervalSinceNow: 10)
      while !ready() {
        if Date() > limit { fatalError("the window did not settle") }
        _ = RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.01))
      }
    }
    until { sessionView?.snapshot != nil && macEditsSettled(sessionView!) }
    guard let host = sessionView, let id = host.nodeByTestId("types"),
      let log = host.nodeByTestId("log"), let control = host.views[id] as? SceneSelectView
    else { fatalError("missing note types") }
    let popup = control.popup
    let menu = popup.menu!
    func press(_ name: String) {
      let scene = host.snapshot!
      precondition(host.performAccessiblePress(scene.order.first { scene.name($0) == name }!))
    }
    func check(_ step: String, _ titles: [String], _ title: String?, _ state: String) {
      let text = host.snapshot!.text(log)
      guard popup.itemTitles == titles, popup.titleOfSelectedItem == title, text == state else {
        let shown = popup.titleOfSelectedItem ?? "nothing"
        FileHandle.standardError.write(
          Data("\(step): \(popup.itemTitles) shows \(shown), \(text)\n".utf8))
        exit(1)
      }
    }
    // AppKit tells the menu's delegate that it closed, then sends the choice.
    func open() { menu.delegate!.menuWillOpen!(menu) }
    func close(choosing row: Int) {
      menu.delegate!.menuDidClose!(menu)
      popup.selectItem(at: row)
      precondition(popup.sendAction(popup.action, to: popup.target))
    }
    final class Marker: NSObject {
      var reached = false
      @objc func reach() { reached = true }
    }
    // The menu settles in a timer, and timers of one mode fire in the order of their dates.
    func settle() {
      let marker = Marker()
      marker.perform(#selector(Marker.reach), with: nil, afterDelay: 0)
      while !marker.reached { _ = RunLoop.main.run(mode: .default, before: .distantFuture) }
    }

    let two = ["Basic", "Cloze"]
    let three = ["Cloze", "Listening", "Basic"]
    if macCoreOffMain {
      open()
      press("Install")
      until { host.snapshot!.children(id).count == 3 }
      check("an open menu", two, "Basic", "Basic 0")
      // Hold the answer until the menu has settled.
      host.routeSheets.applying = true
      close(choosing: 1)
      settle()
      check("a choice on its way", two, "Cloze", "Basic 0")
      host.routeSheets.applying = false
      host.take()
      until { macEditsSettled(host) && host.selectPicks.isEmpty }
      check("its answer", three, "Cloze", "Cloze 1")
      return
    }
    check("opened", two, "Basic", "Basic 0")
    let unbound = host.views[host.nodeByTestId("unbound")!] as! SceneSelectView
    precondition(unbound.popup.titleOfSelectedItem == "Any")
    open()
    press("Install")
    precondition(!control.selectValueFromScript("Cloze"))
    close(choosing: 1)
    check("a moved choice", two, "Cloze", "Cloze 1")
    open()
    settle()
    check("a menu opened again at once", two, "Cloze", "Cloze 1")
    close(choosing: 1)
    settle()
    check("after the menu", three, "Cloze", "Cloze 2")
    open()
    press("Remove")
    close(choosing: 0)
    settle()
    check("a removed choice", ["Listening", "Basic"], nil, "Cloze 2")
    press("Install")
    check("a returned choice", three, "Cloze", "Cloze 2")
    open()
    press("Lock")
    close(choosing: 2)
    settle()
    check("a disabled choice", three, "Cloze", "Cloze 2")
    open()
    press("Turn")
    close(choosing: 1)
    settle()
    check("a disabled control", three, "Cloze", "Cloze 2")
    press("Turn")
    final class CancelledMenu: NSMenu {
      var cancelled = false
      override func cancelTracking() { cancelled = true }
    }
    let previous = CancelledMenu()
    previous.delegate = menu.delegate
    popup.menu = previous
    open()
    control.resetForRecycle(newId: id)
    control.updateChoices(host.snapshot!)
    check("a view used again", three, "Cloze", "Cloze 2")
    precondition(previous.cancelled, "the menu of the previous control stayed open")
    open()
    close(choosing: 1)
    settle()
    check("its new choice", three, "Listening", "Listening 3")
    press("Expect")
    check("a choice to come", three, nil, "Reading 3")
    press("Arrive")
    check("its arrival", ["Listening", "Reading"], "Reading", "Reading 3")
    open()
    press("Hide")
    close(choosing: 0)
    settle()
    guard host.nodeByTestId("other") != nil, host.snapshot!.text(log) == "Reading 3" else {
      fatalError("a control that has gone sent its choice")
    }
  }
}
