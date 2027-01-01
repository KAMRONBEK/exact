extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, let menus = host.menuHostStorage as? MacMenuHost,
      let status = menus.statusStorage as? MacStatusItems,
      let dialogs = host.dialogHostStorage as? MacDialogHost
    else { fatalError("missing menus") }
    window.becomeKey()
    func node(_ name: String) -> UInt32 {
      host.testIds.first { $0.value == name }!.key
    }
    func press(_ name: String) {
      precondition(host.performAccessiblePress(node(name)), name)
    }
    let choices = node("choices")
    let pick = node("pick")
    let marks = node("marks")
    func rows() -> [NSMenuItem] {
      [
        status.items[choices]?.menu, menus.buildMenu(marks, host.snapshot!, 1, []),
        menus.mounted[pick]?.submenu,
      ].map { menu in
        guard let row = menu?.items.first, row.title == "Choose" else {
          fatalError("missing choice in \(String(describing: menu))")
        }
        return row
      }
    }
    func checkPictures(svg: Bool = false) {
      let page = menus.buildMenu(marks, host.snapshot!, 1, [], page: true)
      let size = svg ? NSSize(width: 9, height: 18) : NSSize(width: 18, height: 9)
      for row in rows() + [page.items[0]] {
        precondition(row.accessibilityLabel() == "Mark Choose")
        guard let image = row.image, !image.isTemplate, image.size == size else {
          fatalError("expected \(size) picture on \(row)")
        }
        let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
        let center = rep.colorAt(x: rep.pixelsWide / 2, y: rep.pixelsHigh / 2)!.usingColorSpace(
          .sRGB)!
        let red =
          center.redComponent > 0.9 && center.greenComponent < 0.25 && center.blueComponent < 0.1
        precondition(svg ? center.blueComponent > 0.9 : red, "wrong color \(center)")
      }
    }
    checkPictures()
    press("symbol")
    for row in rows() { precondition(row.image?.isTemplate == true, "missing symbol") }
    press("png")
    checkPictures()
    press("svg")
    checkPictures(svg: true)
    for source in ["missing", "network"] {
      press(source)
      for row in rows() { precondition(row.image == nil, "unexpected image for \(source)") }
      press("open")
      precondition(dialogs.isOpenDialog(marks), "no page popover for \(source)")
      press("open")
      precondition(!dialogs.isOpenDialog(marks))
    }
  }
}
