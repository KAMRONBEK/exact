import ObjectiveC
import UIKit

// Only mounted owners need a pending report. Keep layout state here
// and leave geometry with UIKit until the layout callbacks have settled.
@MainActor final class OwnerReport {
  weak var host: SessionView?
  var lastLayout: (CGSize, UIEdgeInsets, UIEdgeInsets)?
  var keyboard: CGFloat = 0
  var pending = false
  var mount: (node: UInt32, generation: UInt32, visit: UInt64, route: UInt32)?

  func schedule(
    on host: SessionView, for view: UIView, layout: Bool,
    deliver: @escaping @MainActor () -> Void
  ) {
    let idle = !pending
    (self.host, pending) = (host, true)
    if layout, !host.installing, let last = lastLayout,
      last != (view.bounds.size, view.safeAreaInsets, view.layoutMargins)
    {
      host.publishLayout()
    }
    guard idle, pending else { return }
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      // UIKit can lay out the owner before the window’s insets arrive. Publish the window first.
      self.host?.publishPendingViewport()
      deliver()
    }
  }

  func report(
    _ view: UIView, in host: SessionView, rect: CGRect, node: UInt32, generation: UInt32,
    session: UnsafeMutableRawPointer, withParent: Bool = false,
    publish: @MainActor (SessionView) -> Void = { $0.take() }
  ) {
    let safe = view.safeAreaInsets
    lastLayout = (view.bounds.size, safe, view.layoutMargins)
    keyboard = host.ownerKeyboardDepth(view)
    host.reportContentOwner(
      view, rect: rect, insets: safe, node: node, generation: generation,
      session: session, withParent: withParent, publish: publish)
  }
}

extension OwnerReport {
  fileprivate static let key = unsafeBitCast(OwnerReport.self, to: UnsafeRawPointer.self)

  fileprivate func deliver(
    _ content: SceneContent, withParent: Bool = false,
    publish: @MainActor (SessionView) -> Void = { $0.take() }
  ) {
    guard pending, let mount else { return }
    // Applying a new scene can itself cause the next layout.
    (pending, self.mount) = (false, nil)
    guard let host, content.host === host, let session = host.session, content.window != nil,
      content.tag == Int(mount.node), host.controllers[mount.visit]?.viewIfLoaded === content,
      let current = host.entryByNode[mount.node], current.visit == mount.visit,
      current.route == mount.route, acceptsOwner(host, current.route),
      host.snapshot?.node(mount.node)?.generation == mount.generation
    else { return }
    report(
      content, in: host, rect: host.entryContent(current), node: mount.node,
      generation: mount.generation, session: session, withParent: withParent, publish: publish)
    // A bottom inset can change without moving the route or resizing its content.
    refreshFitOwner(host, mount.node)
  }

  fileprivate static func forContent(_ content: SceneContent) -> OwnerReport {
    if let report = objc_getAssociatedObject(content, key) as? OwnerReport { return report }
    let report = OwnerReport()
    watchOwnerEdge(content) { [weak content] in
      if let content { content.host?.scheduleOwnerReport(content) }
    }
    objc_setAssociatedObject(content, key, report, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return report
  }
}

// The presenter can settle after its sheet’s local layout. Read its current
// insets with the window or presenting page before publishing either measurement.
@MainActor func sampleSheetPresenter(_ host: SessionView) {
  guard readsNativeHierarchy(host), let group = host.modals.order.last,
    let nav = host.modals.navigation[group], let page = nav.topViewController,
    page.inPresentedSheet, nav.presentedViewController == nil, !nav.isBeingPresented,
    !nav.isBeingDismissed, nav.transitionCoordinator == nil,
    let content = page.viewIfLoaded as? SceneContent, content.host === host, content.window != nil,
    let node = UInt32(exactly: content.tag), let entry = host.entryByNode[node],
    entry.modal_group == group, host.controllers[entry.visit] === page,
    acceptsOwner(host, entry.route)
  else { return }
  host.scheduleOwnerReport(content, withParent: true)
}

// A page that keeps its size can still read the window’s keyboard. A sheet follows the
// keyboard on its own, so it reports only its own layout.
@MainActor func measurePages(_ host: SessionView, resized: Bool) -> Bool {
  if resized { host.layoutEntries(containersOnly: true) }
  host.layoutIfNeeded()
  var changed = false
  for page in host.controllers.values {
    guard let content = page.viewIfLoaded as? SceneContent, content.window != nil,
      let node = UInt32(exactly: content.tag)
    else { continue }
    let report = OwnerReport.forContent(content)
    if host.entryByNode[node]?.modal_group == 0, report.keyboard != host.ownerKeyboardDepth(content)
    {
      host.scheduleOwnerReport(content)
    }
    report.deliver(content) { _ in changed = true }
  }
  return measureContentPanes(host) || changed
}

@MainActor func flushOwnerLayout(_ host: SessionView, _ revision: Revision) -> Bool {
  for entry in revision.entries {
    guard let page = host.controllers[entry.visit], host.isPushing(page),
      let content = page.viewIfLoaded as? SceneContent
    else { continue }
    OwnerReport.forContent(content).deliver(content)
  }
  return host.pendingPushOwner != nil
}

@MainActor func refreshPresentedRoute(_ host: SessionView, _ nav: UINavigationController) {
  if let content = nav.topViewController?.viewIfLoaded as? SceneContent, content.window != nil {
    host.scheduleOwnerReport(content)
  }
}

extension SessionView {
  // Coalesce layout and safe-area callbacks for the same mount during apply.
  func scheduleOwnerReport(
    _ content: SceneContent, layout: Bool = false, withParent: Bool = false
  ) {
    guard content.host === self, let node = UInt32(exactly: content.tag),
      let entry = entryByNode[node],
      acceptsOwner(self, entry.route), let generation = snapshot?.node(node)?.generation
    else { return }
    let report = OwnerReport.forContent(content)
    let mount = (node, generation, entry.visit, entry.route)
    // Only page layout can advance the sheet’s own bounds or insets.
    if withParent {
      guard let last = report.lastLayout,
        last == (content.bounds.size, content.safeAreaInsets, content.layoutMargins)
      else { return }
      (report.host, report.pending, report.mount) = (self, true, mount)
      return report.deliver(content, withParent: true)
    }
    report.mount = mount
    report.schedule(on: self, for: content, layout: layout) { [weak content] in
      if let content { report.deliver(content) }
    }
  }

  func reportContentOwner(
    _ content: UIView, rect: CGRect, insets: UIEdgeInsets? = nil, node: UInt32, generation: UInt32,
    session: UnsafeMutableRawPointer, withParent: Bool = false,
    publish: @MainActor (SessionView) -> Void = { $0.take() }
  ) {
    guard !rect.isEmpty, let controller = content.next as? UIViewController,
      controller.viewIfLoaded === content
    else { return }
    let cover = viewportCover
    guard
      let result = submitControllerSample(
        controller, content, node, generation, session, safe: insets ?? content.safeAreaInsets,
        guide: cover || rect == content.bounds ? nil : rect,
        cover: cover && !controller.inPresentedSheet)
    else { return }
    guard result >= 0 else { return refuse(sessionError()) }
    // The caller samples view geometry and publishes both reports together.
    if withParent { return }
    if result > 0, let group = modals.order.last,
      let presenter = modals.navigation[group]?.presentingViewController,
      presenter === controller || presenter === controller.navigationController
    {
      sampleSheetPresenter(self)
    }
    let measured = sampleViewGeometry(self)
    if result > 0, acknowledgement != nil, isPushing(controller) { pendingPushOwner = controller }
    if result > 0 || measured { publish(self) }
    // Cover can change only the inset terms, with no new scene to take.
    if result == 0 { refreshScrollTerms(self, within: content) }
  }
}

@inline(__always) private func sampleViewGeometry<T: UIView>(_: T) -> Bool { false }
@inline(__always) private func refreshFitOwner(_: some UIView, _: UInt32) {}
@inline(__always) private func readsNativeHierarchy(_: some UIView) -> Bool { false }
@inline(__always) private func measureContentPanes(_: some UIView) -> Bool { false }
