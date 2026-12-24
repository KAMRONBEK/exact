@MainActor func presentMacMenu(
  _ host: SessionView, _ menu: NSMenu, in view: NSView, at point: NSPoint,
  selected: NSMenuItem?, style: (NSMenuItem) -> (destructive: Bool, checkable: Bool),
  finish: @escaping (NSMenuItem?) -> Void
) -> Bool {
  var accepted = false
  AppModuleHost.attached(to: host)?.forEachModule { module in
    guard !accepted, let presenter = module as? ExactMenuPresenter else { return }
    // A presenter can finish before it returns. Deliver only its first answer
    // and only if it took the menu.
    var early: NSMenuItem??
    var deliver: ((NSMenuItem?) -> Void)?
    accepted = presenter.presentMenu(menu, in: view, at: point, selected: selected, style: style) {
      item in
      guard early == nil else { return }
      early = .some(item)
      deliver?(item)
      deliver = nil
    }
    if accepted {
      if let early { finish(early) } else { deliver = finish }
    }
  }
  return accepted
}
