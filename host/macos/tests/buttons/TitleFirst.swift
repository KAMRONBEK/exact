extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    defer { window.orderOut(nil) }
    typealias Element = NSAccessibilityElementProtocol & NSAccessibilityProtocol
    // Start at the window, as VoiceOver does. AppKit lists its own buttons there too.
    func reading(_ window: NSWindow) -> [Element] {
      func read(_ element: Element) -> [Element] {
        if [.staticText, .button].contains(element.accessibilityRole()),
          (element as? NSView)?.isDescendant(of: window.contentView!) == true
        {
          return [element]
        }
        return (element.accessibilityChildrenInNavigationOrder() ?? []).compactMap {
          $0 as? Element
        }.flatMap(read)
      }
      return read(window)
    }
    func labels(_ elements: [Element]) -> [String] {
      elements.map { $0.accessibilityLabel() ?? "" }
    }
    // Each title is an index whose next text is drawn above it.
    func check(_ window: @autoclosure () -> NSWindow?, _ expected: [String], titles: [Int])
      -> [Element]
    {
      let deadline = Date().addingTimeInterval(10)
      var order: [Element] = []
      repeat {
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
        guard let window = window() else { continue }
        window.layoutIfNeeded()
        order = reading(window)
      } while labels(order) != expected && Date() < deadline
      guard labels(order) == expected else { fatalError("read \(labels(order))") }
      for title in titles {
        // Screen coordinates grow upwards.
        let (above, below) = (
          order[title + 1].accessibilityFrame(), order[title].accessibilityFrame()
        )
        guard above.minY >= below.maxY else { fatalError("\(expected[title]) \(below), \(above)") }
      }
      return order
    }
    func screen(_ first: String) -> [Element] {
      check(
        window,
        [
          "Library", "Thursday",
          "Tide tables", "Harbour News", first, "Seed swaps", "Garden Weekly", "Bookmark",
          "Details",
        ], titles: [0, 2, 5])
    }
    func press(_ button: Element) {
      guard button.accessibilityPerformPress() else { fatalError("press: \(host.sessionError())") }
    }
    press(screen("Bookmark")[4])
    let details = screen("Saved")[8]
    guard let scene = host.snapshot, let sorted = window.accessibilityChildrenInNavigationOrder()
    else { fatalError("missing scene") }
    func time(_ work: () -> Void) -> UInt64 {
      (0..<5).map { _ in
        let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        work()
        return clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - start
      }.min()!
    }
    // Each `place` scans the scene, so a query that calls it for every view stalls a large app.
    let scans = time { for id in host.views.keys { _ = scene.place(id) } }
    let query = time { _ = macReadingOrder(host, sorted) }
    guard host.views.count > 3000, query < scans / 2 else {
      fatalError("\(host.views.count) views: query \(query) ns, scans \(scans) ns")
    }
    press(details)
    _ = check(
      window.attachedSheet, ["Tide tables for June", "Harbour News, page 4"], titles: [0])
  }
}
