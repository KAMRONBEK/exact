import UIKit

@MainActor func bindDialogOwner(
  _ host: SessionView, _ panel: DialogHost.ContentController, _ id: UInt32
) {
  guard let generation = host.snapshot?.node(id)?.generation else { return }
  watchOwnerEdge(panel.view) { [weak panel] in panel?.scheduleReport() }
  panel.report = { [weak host] controller in
    guard let host, let session = host.session, host.dialogues.controllers[id] === controller,
      let node = host.snapshot?.node(id), node.generation == generation,
      let content = controller.viewIfLoaded
    else { return }
    let result: Int32
    if content.window == nil {
      // A covered sheet retains its allocation until UIKit releases its presenter.
      guard controller.measured, controller.presentingViewController == nil else { return }
      result = exact_session_update_owner(
        session, ExactContentOwnerId(node: id, generation: generation), nil)
      controller.measured = false
    } else {
      guard controller.presentingViewController != nil, !controller.isBeingDismissed else { return }
      controller.updateFitHeight(CGFloat(node.height))
      guard
        let change = host.submitControllerSample(
          controller, content, id, generation, session, cover: false)
      else { return }
      controller.measured = true
      result = change
    }
    if result < 0 { host.refuse(host.sessionError()) }
    if result > 0 { host.take() }
  }
}

@MainActor func refreshDialogKeyboards(_ host: SessionView) {
  guard usesOwnerKeyboard(host) else { return }
  for case let sheet as DialogHost.ContentController in host.dialogues.controllers.values
  where sheet.measured {
    sheet.scheduleReport()
  }
}

@MainActor func refreshPresentedDialog(_ child: UIViewController) {
  (child as? DialogHost.ContentController)?.scheduleReport()
}
