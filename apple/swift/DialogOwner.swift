import UIKit

@MainActor func deferForSheetLayout(_ host: SessionView) -> Bool {
  // UIKit can call back inside present, before the dialog joins the presented stack.
  for case let sheet as DialogHost.ContentController in host.dialogues.controllers.values
  where sheet.needsFirstLayout {
    sheet.firstLayout = .waiting
    return true
  }
  return false
}

extension DialogHost.ContentController {
  fileprivate func endFirstLayout() -> Bool {
    defer { firstLayout = .idle }
    return firstLayout == .waiting
  }
}

@MainActor func cancelSheetLayout(_ host: SessionView?, _ child: UIViewController?) {
  guard let sheet = child as? DialogHost.ContentController, sheet.endFirstLayout(),
    let session = host?.session
  else { return }
  // Finish changing the dialog stack before taking a revision that may change it again.
  DispatchQueue.main.async { [weak host] in
    if let host, host.session == session { host.take() }
  }
}

@MainActor func finishSheetLayout(_ host: SessionView, _ sheet: DialogHost.ContentController) {
  // UIKit can finish presenting before a usable layout. Try the final bounds once.
  if sheet.firstLayout == .waiting { sheet.report?(sheet, false) }
  if sheet.endFirstLayout() { host.take() }
}

@MainActor func hasMeasuredDialog(_ host: SessionView) -> Bool {
  (host.dialogues.owner() as? DialogHost.ContentController)?.lastLayout != nil
}

@MainActor func bindDialogOwner(
  _ host: SessionView, _ panel: DialogHost.ContentController, _ id: UInt32
) {
  guard let generation = host.snapshot?.node(id)?.generation else { return }
  watchOwnerEdge(panel.view) { [weak panel] in panel?.scheduleReport() }
  panel.report = { [weak host] controller, resizing in
    guard let host, let session = host.session, host.dialogues.controllers[id] === controller,
      let node = host.snapshot?.node(id), node.generation == generation,
      let content = controller.viewIfLoaded
    else { return }
    let result: Int32?
    if content.window == nil {
      // A covered sheet retains its allocation until UIKit releases its presenter.
      guard controller.lastLayout != nil, controller.presentingViewController == nil else { return }
      result = exact_session_update_owner(
        session, ExactContentOwnerId(node: id, generation: generation), nil)
      controller.lastLayout = nil
    } else {
      guard controller.presentingViewController != nil, !controller.isBeingDismissed else { return }
      if resizing && (host.acknowledgement != nil || host.applyingRevision) {
        return controller.scheduleReport()
      }
      controller.updateFitHeight(node.height)
      let safe = content.safeAreaInsets
      result = host.submitControllerSample(
        controller, content, id, generation, session, safe: safe, cover: false)
      if result != nil { controller.lastLayout = (content.bounds.size, safe) }
    }
    guard let result else { return }
    let deferred = controller.endFirstLayout()
    if result < 0 { return host.refuse(host.sessionError()) }
    if result > 0 || deferred { host.take(resizingDialog: resizing) }
  }
}

@MainActor func refreshDialogKeyboards(_ host: SessionView) {
  guard usesOwnerKeyboard(host) else { return }
  for case let sheet as DialogHost.ContentController in host.dialogues.controllers.values
  where sheet.lastLayout != nil {
    sheet.scheduleReport()
  }
}

@MainActor func refreshPresentedDialog(_ child: UIViewController) {
  (child as? DialogHost.ContentController)?.scheduleReport()
}
