// The fixture's release lists the tab picture while the directory exists.
func macReleasePicture(_ name: String) -> (() throws -> (Data, CGFloat)?)? {
  guard name == "assets/icons/review.png", FileManager.default.fileExists(atPath: "release")
  else { return nil }
  return { (try Data(contentsOf: URL(fileURLWithPath: "release/review.png")), 1) }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView,
      let sidebar = window.contentViewController as? MacTabSidebar
    else { fatalError("missing window or sidebar") }
    precondition(macCoreOffMain == expectsWorker)
    let test = SidebarChecks(window: window, host: host, sidebar: sidebar)
    let list = test.list
    // AppKit gives a click to the list of the key window on the screen alone.
    let key: @convention(block) (AnyObject) -> Bool = { _ in true }
    class_replaceMethod(
      ExactWindow.self, #selector(getter: NSWindow.isKeyWindow), imp_implementationWithBlock(key),
      "B@:")
    // On a dark desktop the symbol of a selected row has the colour of the others.
    window.appearance = NSAppearance(named: .aqua)
    window.orderFrontRegardless()
    let full = window.contentLayoutRect.width
    window.layoutIfNeeded()

    // The sidebar takes its width from the page once, and the row is gone from the page.
    expect(
      list.numberOfRows == 3 && test.edge >= 160, "\(list.numberOfRows) rows, page at \(test.edge)")
    let narrow = full - test.edge
    expect(host.bounds.width == narrow, "page \(host.bounds) in \(full)")
    test.shows(0, "library", narrow, "at launch")
    expect(test.width("tabs") == 0, "the row is in the page too")
    let titles = (0..<3).map { row in
      let cell = list.view(atColumn: 0, row: row, makeIfNecessary: true) as? NSTableCellView
      let icon = cell?.imageView
      let size = icon?.isDescendant(of: cell!) == true ? icon?.image?.size ?? .zero : .zero
      return (cell?.textField?.stringValue ?? "", size.width > 0 && size.height > 0)
    }
    expect(
      titles.map(\.0) == ["Library", "Review", "Archive"] && titles.allSatisfy(\.1), "\(titles)")
    _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: "tabs.png"))

    // The page begins under the toolbar, and the sidebar beside it.
    let top = { (view: NSView) in view.convert(view.bounds, to: nil).maxY }
    expect(
      top(host) == window.contentLayoutRect.maxY && host.safeAreaInsets.top == 0
        && top(list.enclosingScrollView!) == window.frame.height,
      "page \(top(host)), sidebar \(top(list.enclosingScrollView!)) of \(window.frame.height)")
    expect(
      host.bounds.height == ExactWindow.openingRect.height, "the page opens at \(host.bounds)")
    let frame = window.frame
    func checkMinimum(restore: Bool = true) {
      var small = window.frame
      small.origin.y = small.maxY - window.minSize.height
      small.size.height = window.minSize.height
      window.setFrame(small, display: true)
      window.layoutIfNeeded()
      expect(
        host.frame.height == 360, "minimum page height \(host.frame.height) in \(small.height)")
      guard restore else { return }
      window.setFrame(frame, display: true)
      window.layoutIfNeeded()
    }
    checkMinimum()
    let bar: [NSToolbarItem.Identifier] = [.toggleSidebar, .sidebarTrackingSeparator]
    expect(test.items == bar, "\(test.items)")
    expect(
      test.buttons().count == 1 && test.buttons()[0].x < test.edge, "\(test.buttons())")

    func checkTransitions() {
      test.press("fit")
      expect(window.minSize.height == 360, "cover minimum \(window.minSize)")
      checkMinimum(restore: false)
      let covered = window.frame
      // The next layout pass can repair a short frame. Check the frame as soon as fit returns.
      _ = keepsMacTitleBar(window, false)
      let raised = window.frame
      expect(
        raised.height == window.minSize.height && raised.maxY == covered.maxY,
        "fit left \(raised) at a minimum of \(window.minSize)")
      _ = keepsMacTitleBar(window, true)
      checkMinimum(restore: false)
      test.press("fit")
      expect(
        window.minSize.height > 360 && test.items == bar && host.frame.height == 360
          && window.frame.maxY == covered.maxY,
        "leaving cover at \(covered) gave page \(host.frame) in \(window.frame)")
      test.press("change")
      expect(
        window.toolbar == nil && window.frame.height == window.minSize.height
          && host.frame.height == 360 && window.frame.maxY == covered.maxY,
        "removing the toolbar gave page \(host.frame) in \(window.frame)")
      let row = window.frame
      test.press("change")
      expect(
        test.items == bar && host.frame.height == 360 && window.frame.maxY == row.maxY,
        "adding the toolbar at \(row) gave page \(host.frame) in \(window.frame)")
    }
    if macCoreOffMain {
      checkTransitions()
      window.close()
      exit(0)
    }
    // A bundled image has the size and the colours of a symbol.
    func mark(_ row: Int) -> NSImageView {
      (list.view(atColumn: 0, row: row, makeIfNecessary: true) as! NSTableCellView).imageView!
    }
    func colour(_ row: Int) -> NSColor? {
      let view = mark(row)
      // The list of a window in front draws its selected row so.
      list.rowView(atRow: row, makeIfNecessary: true)!.isEmphasized = true
      let area = view.bounds
      guard let bitmap = view.bitmapImageRepForCachingDisplay(in: area) else { return nil }
      view.cacheDisplay(in: area, to: bitmap)
      var found: NSColor?
      for x in 0..<bitmap.pixelsWide {
        for y in 0..<bitmap.pixelsHigh {
          let next = bitmap.colorAt(x: x, y: y)?.usingColorSpace(.sRGB)
          if let next, next.alphaComponent > found?.alphaComponent ?? 0 { found = next }
        }
      }
      return found
    }
    func same(_ one: NSColor?, _ other: NSColor?) -> Bool {
      guard let one, let other else { return false }
      return zip(
        [one.redComponent, one.greenComponent, one.blueComponent, one.alphaComponent],
        [other.redComponent, other.greenComponent, other.blueComponent, other.alphaComponent]
      ).allSatisfy { abs($0 - $1) < 0.05 }
    }
    let image = mark(1).image!
    expect(image.size == NSSize(width: 16, height: 8) && image.isTemplate, "\(image)")
    func reviewIcon() -> NSImage? {
      let cell = sidebar.outlineView(list, viewFor: nil, item: list.item(atRow: 1)!)
      return (cell as? NSTableCellView)?.imageView?.image
    }
    let folder = URL(fileURLWithPath: "release")
    try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    expect(reviewIcon() == nil, "a failed read showed the bundled tab picture")
    let stripe = NSImage(size: NSSize(width: 4, height: 16), flipped: false) { _ in true }
    try! stripe.tiffRepresentation!.write(to: folder.appendingPathComponent("review.png"))
    let updated = reviewIcon()
    expect(
      updated?.size == NSSize(width: 4, height: 16) && updated?.isTemplate == true,
      "stale release tab picture")
    try! FileManager.default.removeItem(at: folder)
    let (shown, other, off) = (colour(0), colour(1), colour(2))
    test.click(1)
    test.shows(1, "review", narrow, "the tab with an image")
    expect(
      same(colour(1), shown) && same(colour(0), other) && !same(shown, other)
        && !same(off, other),
      "shown \(String(describing: [shown, colour(1)])), other \(String(describing: [other, colour(0)])), off \(String(describing: off))"
    )
    test.click(0)
    test.shows(0, "library", narrow, "the tab with a symbol")

    func badge() -> [String] {
      func labels(_ view: NSView) -> [String] {
        view.isHidden
          ? []
          : ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(labels)
      }
      return labels(list.view(atColumn: 0, row: 1, makeIfNecessary: true)!)
    }
    // Accessibility says the label of a tab in place of its title.
    func spoken() -> [[String]] {
      func words(_ element: Any) -> [String] {
        guard let element = element as? NSObject else { return [] }
        let own = [NSAccessibility.Attribute.description, .value].compactMap {
          element.accessibilityAttributeValue($0) as? String
        }
        let inside = element.accessibilityAttributeValue(.children) as? [Any] ?? []
        return own.filter { !$0.isEmpty } + inside.flatMap(words)
      }
      return (list.accessibilityAttributeValue(.rows) as? [Any] ?? []).map(words)
    }
    expect(spoken() == [["Library"], ["Cards to review", "3"], ["Archive"]], "\(spoken())")
    expect(badge() == ["Review", "3"], "\(badge())")
    test.press("clear")
    expect(badge() == ["Review"], "\(badge())")

    expect(spoken() == [["Library"], ["Cards to review"], ["Archive"]], "\(spoken())")
    test.press("rename")
    expect(spoken() == [["Library"], ["Cards due today"], ["Archive"]], "\(spoken())")
    expect(badge() == ["Review"] && list.selectedRow == 0, "a spoken name changed \(badge())")

    // An inert tab stays in the list, where neither accessibility nor an arrow key stops at it.
    expect(window.makeFirstResponder(list), "the list takes no focus")
    test.press("block")
    expect(spoken() == [["Library"], ["Archive"]], "an inert tab: \(spoken())")
    expect(list.accessibilityChildren()?.count == 3, "\(list.accessibilityChildren() ?? [])")
    expect(list.numberOfRows == 3 && badge() == ["Review"], "an inert tab went")
    test.down()
    test.shows(2, "archive", narrow, "down past an inert tab")
    test.up()
    test.shows(0, "library", narrow, "up past an inert tab")
    test.press("block")
    expect(spoken().count == 3, "\(spoken())")
    test.press("mute")
    expect(
      spoken().isEmpty && !list.isAccessibilityElement() && window.firstResponder !== list,
      "an inert list says \(spoken()) and has the focus")
    test.press("mute")
    expect(spoken().count == 3 && list.isAccessibilityElement(), "\(spoken())")

    // The segments of the page stay there.
    func segments(_ view: NSView) -> [NSSegmentedControl] {
      ((view as? NSSegmentedControl).map { [$0] } ?? []) + view.subviews.flatMap(segments)
    }
    let own = segments(host)
    expect(own.count == 1 && own[0].segmentCount == 2, "\(own.count) segmented controls")
    own[0].selectedSegment = 1
    _ = own[0].sendAction(own[0].action, to: own[0].target)
    expect(own[0].selectedSegment == 1, "the page's segment")
    test.shows(0, "library", narrow, "after a segment")

    // The arrow keys choose a tab, and pass one that is off.
    expect(window.makeFirstResponder(list), "the list takes no focus")
    test.down()
    test.shows(1, "review", narrow, "down")
    test.down()
    test.shows(1, "review", narrow, "down to a disabled tab")
    test.up()
    test.shows(0, "library", narrow, "up")

    // The Tab key goes from the list into the page and back.
    test.tab()
    test.focused(false, "Tab from the list")
    test.tab()
    test.focused(true, "Tab from the page")
    test.backTab()
    test.focused(false, "Shift-Tab from the list")
    test.backTab()
    test.focused(true, "Shift-Tab from the page")

    // The app decides.
    test.press("refuse")
    test.down()
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    test.shows(0, "library", narrow, "a refused tab")
    test.press("refuse")

    // An open screen waits in its tab. A click on the shown tab returns to the first one.
    test.press("open")
    test.shows(0, "card", narrow, "an open card")
    test.click(1)
    test.shows(1, "review", narrow, "a click")
    test.click(0)
    test.shows(0, "card", narrow, "back in the tab")
    expect(host.performNavigationBack(), "Back does nothing")
    test.shows(0, "library", narrow, "Back")
    test.press("open")
    test.shows(0, "card", narrow, "an open card again")
    test.click(0)
    test.shows(0, "library", narrow, "a click on the shown tab")
    test.click(2)
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    test.shows(0, "library", narrow, "a click on a disabled tab")

    // Assistive software selects a row.
    let rows = list.accessibilityRows() ?? []
    list.setAccessibilitySelectedRows([rows[1]])
    test.shows(1, "review", narrow, "a selected row")
    list.setAccessibilitySelectedRows([rows[0]])
    test.shows(0, "library", narrow, "the first row again")

    let toggle = #selector(NSSplitViewController.toggleSidebar(_:))
    let command = NSApp.mainMenu!.items.lazy.compactMap { menu in
      menu.submenu?.items.first { $0.action == toggle }
    }.first
    guard let command else { fatalError("no menu command") }

    checkTransitions()
    window.setFrame(frame, display: true)
    window.layoutIfNeeded()

    // Without the word the tabs are the row of the page, and the sidebar is gone.
    test.press("fit")
    test.press("change")
    test.shows(-1, "library", full, "the row of the page")
    expect(
      test.width("tab-review") > 0 && test.view("tab-review")?.isHiddenOrHasHiddenAncestor == false,
      "the row does not show")
    expect(!sidebar.validateUserInterfaceItem(command), "an empty sidebar can open")
    expect(window.toolbar == nil, "a window without a sidebar has \(test.items)")
    checkMinimum()
    expect(top(host) == window.frame.height, "the page does not reach below the title bar")
    test.press("change")
    test.press("fit")
    expect(top(host) == window.contentLayoutRect.maxY, "the page stays below the title bar")
    expect(window.frame == frame, "the window went from \(frame) to \(window.frame)")
    expect(test.items == bar, "\(test.items)")
    checkMinimum()
    test.shows(0, "library", narrow, "the sidebar after the row")

    // The menu hides the sidebar. The page takes its room and keeps its tab.
    test.click(1)
    test.shows(1, "review", narrow, "before the menu")
    expect(
      command.keyEquivalent == "s" && sidebar.validateUserInterfaceItem(command)
        && command.title == "Hide Sidebar", "command \(command.title)")
    sidebar.toggleSidebar(nil)
    test.shows(1, "review", full, "without the sidebar")
    expect(
      sidebar.validateUserInterfaceItem(command) && command.title == "Show Sidebar",
      "command \(command.title)")
    expect(!test.stops().contains { $0 === list }, "a hidden list is a stop")

    // The button of the toolbar shows it again, and the menu shows what the button hid.
    test.toggle()
    test.shows(1, "review", narrow, "with the sidebar again")
    test.toggle()
    test.shows(1, "review", full, "hidden by the button")
    sidebar.toggleSidebar(nil)
    test.shows(1, "review", narrow, "shown by the menu")

    // The rows have the names of the tabs.
    expect(test.stops().contains { $0 === list }, "\(test.stops())")
    let cell = list.view(atColumn: 0, row: 1, makeIfNecessary: true)!
    expect(
      list.accessibilityLabel() == "Sections" && cell.accessibilityIdentifier() == "tab-review",
      "\(String(describing: list.accessibilityLabel())), \(cell.accessibilityIdentifier())")

    // A control of a sheet finds its page beside the sidebar.
    test.click(0)
    test.shows(0, "library", narrow, "before the sheet")
    test.press("help")
    expect(test.view("mark")?.window?.sheetParent === window, "no sheet")
    expect(
      (test.view("mark") as? SceneBoxView)?.accessibilityPerformPress() == true,
      "a button of a sheet takes no press")
    expect(badge() == ["Review", "5"], "after the sheet: \(badge())")
    window.close()
    exit(0)
  }
}
