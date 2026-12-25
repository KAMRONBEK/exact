import UIKit

@MainActor
private final class ProbeSearchPane: ContentPane {
  override var isSearchResult: Bool { true }
}

extension FoldHostProbeMain {
  static func runSelectedProbe() {
    switch CommandLine.arguments.dropFirst().first {
    case "keyboard":
      keyboardPages()
      exit(0)
    case "rotating":
      rotatingOwner()
      exit(0)
    case "sheets":
      probe_contain()
      sheetInsets()
      exit(0)
    default:
      return
    }
  }

  static func keyboardPages() {
    probe_contain()
    defer { probe_cover() }
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let window = UIWindow(frame: host.frame)
    window.addSubview(host)
    host.scheduleViewportUpdate()
    host.publishPendingViewport()
    host.entryByNode[8] = ProbeEntry(visit: 43)
    host.entryByNode[9] = ProbeEntry(modal_group: 4, visit: 44)
    // A stack's page, the page of a column beside it, and a modal page that the probe refuses.
    let pages = [(7, 390), (8, 220), (9, 390)].map { tag, width in
      let controller = UIViewController()
      let page = SceneContent(frame: CGRect(x: 0, y: 0, width: width, height: 844))
      page.tag = tag
      controller.view = page
      host.controllers[UInt64(tag + 35)] = controller
      host.addSubview(page)
      page.layoutIfNeeded()
      page.host = host
      return page
    }
    var reported = [probe_owner_calls(), probe_second_calls()]
    func expect(_ count: Int32, _ message: String) {
      let now = [probe_owner_calls(), probe_second_calls()]
      check(now == reported.map { $0 + count }, message)
      reported = now
    }

    func resize() {
      host.scheduleViewportUpdate()
      host.publishLayout()
    }

    // A header search can keep the window and its pages at their size.
    for height: CGFloat in [328, 300] {
      host.observed = CGRect(x: 0, y: 844 - height, width: 390, height: height)
      var taken = 0
      host.nextTake = {
        taken += 1
        expect(1, "a page that kept its size missed the keyboard")
        let covered = probe_last_sample().keyboard_height
        check(covered == Float(height), "a window that kept its size missed the keyboard")
        // This revision moves the stack and the column, so the keyboard covers less of them.
        pages.dropLast().forEach { $0.frame.origin.y -= 20 }
      }
      resize()
      check(taken == 1, "a page that kept its size waited for the next turn")
      check(host.refusals.isEmpty, "a modal page was reported with the keyboard")
      expect(1, "a page was not measured after the window's revision")
      drainOwnerReports()
      expect(0, "a page was reported twice")
    }

    // A window without pages, whose field has published a revision that still waits for its frame.
    let shown = host.controllers
    host.controllers = [:]
    var settled = 0
    let waiting = CFRunLoopObserverCreateWithHandler(nil, 0, false, 0) { _, _ in }
    host.acknowledgement = waiting
    host.acknowledgeViewport = { _, _ in
      check(!UIView.areAnimationsEnabled, "a waiting revision joined the keyboard's animation")
      settled += 1
      host.acknowledgement = nil
    }
    host.frame.size.height = 516
    host.nextTake = {
      check(host.acknowledgement == nil, "a waiting revision held the keyboard back")
      check(probe_last_sample().height == 516, "the window missed the keyboard's revision")
    }
    resize()
    check(host.nextTake == nil && settled == 1, "the window waited for the next turn")

    // One revision moves a page and the window. The page does not change after it.
    host.controllers = shown.filter { $0.key == 42 }
    pages[0].frame.size.height = 600
    host.frame.size.height = 600
    let takes = host.takes
    host.nextTake = {
      let sizes = (probe_owner().height, probe_last_sample().height)
      check(sizes == (600, 600), "the page and the window did not share a revision")
      host.acknowledgement = waiting
      probe_cover()
    }
    resize()
    check(host.takes == takes + 1 && settled == 1, "an unchanged page took another revision")

    // An acknowledgement that runs now cannot be entered again. The resize stays queued.
    CFRunLoopObserverInvalidate(waiting)
    probe_contain()
    host.frame.size.height = 516
    let calls = probe_owner_calls()
    resize()
    check(settled == 1, "a running acknowledgement was entered again")
    check(
      host.viewportUpdatePending && probe_owner_calls() == calls,
      "a running acknowledgement lost the keyboard's resize")
  }

  // UIKit animates the turned page, then lays it out again when the tab bar has changed edges.
  static func rotatingOwner() {
    probe_contain()
    defer { probe_cover() }
    let rect = CGRect(x: 0, y: 0, width: 844, height: 390)
    let old = CGRect(x: 0, y: 0, width: 390, height: 844)
    let host = SessionView(frame: old)
    let window = UIWindow(frame: old)
    window.addSubview(host)
    host.scheduleViewportUpdate()
    host.publishPendingViewport()
    let controller = UIViewController()
    let page = SceneContent(frame: old)
    page.tag = 7
    controller.view = page
    host.controllers[42] = controller
    host.addSubview(page)
    page.host = host
    page.layoutIfNeeded()
    drainOwnerReports()
    let prior = probe_owner_calls()
    let takes = host.takes
    page.setNeedsLayout()
    page.layoutIfNeeded()
    check(host.takes == takes, "an unchanged layout published a scene")
    host.acknowledgeViewport = { _, _ in host.acknowledgement = nil }
    func lay(_ count: Int32, _ message: String) {
      host.nextTake = {
        let page = probe_owner()
        let window = probe_last_sample()
        check(page.width == 844 && window.width == 844, "the page and its window mixed two sizes")
        // This scene still waits for its frame when the bar moves.
        host.acknowledgement = pendingObserver()
      }
      page.layoutIfNeeded()
      let (reports, scenes) = (probe_owner_calls() - prior, host.takes - takes)
      check(reports >= count && scenes >= Int(count), message)
      check(reports == count && scenes == Int(count), "a layout published twice")
    }
    UIView.animate(withDuration: 0.3) {
      window.frame = rect
      host.frame = rect
      page.frame = rect
      lay(1, "rotation waited for the next turn")
    }
    page.extraRight = 84
    page.safeAreaInsetsDidChange()
    lay(2, "the moved bar waited for the next turn")
    page.directionalLayoutMargins = NSDirectionalEdgeInsets(
      top: 0, leading: 37, bottom: 0, trailing: 53)
    page.layoutMarginsDidChange()
    lay(3, "the changed margins waited for the next turn")
    page.extraRight = 0
    drainOwnerReports()
    check(probe_owner_calls() == prior + 3, "rotation submitted a second owner report")
    host.acknowledgement = nil

    // Exercise real arranged and search ContentPane instances through publishLayout and measurePages.
    var activePaneView: UIView?
    let arranged = ContentPane(host, 8, 2, mounted: { _, _ in activePaneView })
    arranged.loadViewIfNeeded()
    activePaneView = arranged.view
    arranged.view.frame = CGRect(x: 0, y: 0, width: 220, height: 320)
    host.addSubview(arranged.view)
    arranged.view.layoutIfNeeded()
    drainOwnerReports()
    let arrangedTakes = host.takes
    let arrangedReports = probe_second_calls()
    arranged.view.frame = CGRect(x: 0, y: 0, width: 220, height: 290)
    arranged.view.layoutIfNeeded()
    check(
      host.takes == arrangedTakes + 1 && probe_second_calls() == arrangedReports + 1,
      "arranged pane waited for the next turn")
    drainOwnerReports()
    check(probe_second_calls() == arrangedReports + 1, "arranged pane reported twice")

    // Window/page layout -> first scene resizes arranged pane -> second measurePages takes scene 2.
    let chainTakes = host.takes
    let chainPaneReports = probe_second_calls()
    host.nextTake = {
      arranged.view.frame = CGRect(x: 0, y: 0, width: 220, height: 250)
    }
    page.frame.size.height = 360
    page.layoutIfNeeded()
    check(
      host.takes == chainTakes + 2 && probe_second_calls() == chainPaneReports + 1,
      "arranged pane resized by first scene waited for the next turn")
    drainOwnerReports()
    check(probe_second_calls() == chainPaneReports + 1, "chained pane reported twice")
    arranged.view.removeFromSuperview()

    let search = ProbeSearchPane(host, 8, 2, mounted: { _, _ in activePaneView })
    search.loadViewIfNeeded()
    activePaneView = search.view
    search.view.isHidden = false
    search.view.frame = CGRect(x: 0, y: 0, width: 220, height: 320)
    host.addSubview(search.view)
    search.view.layoutIfNeeded()
    drainOwnerReports()
    let searchTakes = host.takes
    let searchReports = probe_second_calls()
    search.view.frame = CGRect(x: 0, y: 0, width: 220, height: 280)
    search.view.layoutIfNeeded()
    check(
      host.takes == searchTakes + 1 && probe_second_calls() == searchReports + 1,
      "search pane waited for the next turn")
    drainOwnerReports()
    check(probe_second_calls() == searchReports + 1, "search pane reported twice")
    search.view.removeFromSuperview()
    displayOwner(host, page)
  }
}
