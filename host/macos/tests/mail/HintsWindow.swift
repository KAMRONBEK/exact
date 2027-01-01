extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    window.layoutIfNeeded()
    func field(_ name: String) -> NSTextField {
      let id = host.testIds.first { $0.value == name }!.key
      return host.views[id] as! NSTextField
    }
    let plain = field("plain") as! SceneTextField
    let tokens = field("tokens") as! MacTokenSearch
    let fields: [NSTextField] = [
      plain, field("secure") as! SceneSecureTextField, field("to") as! SceneRecipientField, tokens,
    ]
    for field in fields {
      func expect(_ value: String) {
        field.layoutSubtreeIfNeeded()
        precondition(
          field.placeholderAttributedString?.string == value, "\(field) expected \(value)")
      }
      let size = field.frame.size
      expect("Search orders")
      field.setFrameSize(NSSize(width: 60, height: size.height))
      expect("Find")
      field.setFrameSize(size)
      expect("Search orders")
    }
    let hint = tokens.placeholderAttributedString!
    precondition(hint.attribute(.kern, at: 0, effectiveRange: nil) as? CGFloat == 2)
    let style = plain.placeholderAttributedString!.attribute(
      .paragraphStyle, at: 0, effectiveRange: nil)
    precondition((style as? NSParagraphStyle)?.alignment == .right)
    let width = hint.size().width
    tokens.setFrameSize(NSSize(width: width + 40, height: tokens.frame.height))
    tokens.layoutSubtreeIfNeeded()
    let cell = tokens.cell as! NSSearchFieldCell
    precondition(cell.searchTextRect(forBounds: tokens.bounds).width < width)
    precondition(tokens.placeholderAttributedString?.string == "Find")
    window.orderOut(nil)
  }
}
