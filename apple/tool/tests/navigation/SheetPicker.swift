import UIKit

extension NavigationChecks {
  func sheetPicker(_ host: SessionView) {
    Task { @MainActor in
      defer { finish() }
      @MainActor func ready(_ controller: UIViewController?) -> Bool {
        guard let controller, controller.viewIfLoaded?.window != nil, host.acknowledgement == nil
        else { return false }
        return controller.transitionCoordinator == nil && !controller.isBeingPresented
          && !controller.isBeingDismissed
      }
      @MainActor func draft() -> String {
        guard let scene = host.snapshot else { return "" }
        return scene.all.lazy.map { scene.text($0) }.first { $0.hasPrefix("Draft ") } ?? ""
      }
      @MainActor func control(_ label: String, in view: UIView) -> UIControl? {
        if let button = view as? UIControl, button.accessibilityLabel == label,
          !button.isHidden, button.alpha > 0, button.isEnabled
        {
          return button
        }
        for child in view.subviews {
          if let found = control(label, in: child) { return found }
        }
        return nil
      }
      @MainActor func shows(_ value: String) -> Bool {
        guard let scene = host.snapshot else { return false }
        return scene.all.contains { scene.text($0) == value }
      }
      @MainActor func toggleBanner(_ buttonName: String, on page: UIViewController?, open: Bool)
        async -> Bool
      {
        press(buttonName)
        return await waitUntil { ready(page) && (button("Pick")?.window != nil) == open }
      }
      let root = host.window?.rootViewController
      for (opener, label, reply) in [
        ("Expand", "Done", "96 px"), ("Expand bar", "Cancel", "cancelled"),
        ("Open pane", "Done", "96 px"),
      ] {
        press(opener)
        guard
          await waitUntil({
            ready(root?.presentedViewController) && (opener == "Open pane" || host.window == nil)
          }), let page = root?.presentedViewController
        else { return check(false, "\(opener): page did not cover the root") }
        // The native bar covers the header whose button it draws.
        let top = (page as? UINavigationController)?.topViewController
        if let action = top?.navigationItem.rightBarButtonItem?.primaryAction {
          action.performWithSender(nil, target: nil)
        } else {
          press("Choose")
        }
        guard await waitUntil({ ready(page.presentedViewController) || shows("Picker refused") }),
          let picker = page.presentedViewController, let answer = control(label, in: picker.view)
        else { return check(false, "\(opener): no picker, refused=\(shows("Picker refused"))") }
        answer.sendActions(for: .touchUpInside)
        guard
          await waitUntil({ ready(page) && page.presentedViewController == nil && shows(reply) })
        else { return check(false, "\(opener): page lost the reply") }
        press("Return")
        guard await waitUntil({ ready(root) && root?.presentedViewController == nil }) else {
          return check(false, "\(opener): page did not close")
        }
      }
      guard await toggleBanner("Banner", on: root, open: true) else {
        return check(false, "missing banner")
      }
      press("Pick")
      guard await waitUntil({ ready(root?.presentedViewController) }),
        let picker = root?.presentedViewController, let cancel = control("Cancel", in: picker.view)
      else { return check(false, "missing banner picker") }
      guard let contender = control("Contend", in: picker.view) else {
        return check(false, "missing contender")
      }
      contender.sendActions(for: .touchUpInside)
      guard await waitUntil({ contender.accessibilityLabel != "Contend" }) else {
        return check(false, "second session hung")
      }
      check(
        contender.accessibilityLabel == "busy",
        "second session: \(contender.accessibilityLabel ?? "")")
      cancel.sendActions(for: .touchUpInside)
      guard
        await waitUntil({
          ready(root) && root?.presentedViewController == nil && shows("cancelled")
        })
      else { return check(false, "banner did not receive cancellation") }
      guard await toggleBanner("Banner", on: root, open: false) else {
        return check(false, "banner did not close")
      }
      press("Open form")
      guard await waitUntil({ ready(root?.presentedViewController) }),
        let form = root?.presentedViewController
      else { return check(false, "form did not settle") }
      guard await waitUntil({ ready(form) && shows("Root refused") }) else {
        return check(false, "covered root did not report a refusal")
      }
      guard await toggleBanner("Show banner", on: form, open: true) else {
        return check(false, "missing sheet banner")
      }
      press("Detail")
      guard await waitUntil({ ready(form) && button("Pop")?.window != nil }) else {
        return check(false, "detail did not open")
      }
      press("Pop")
      guard await waitUntil({ ready(form) && button("Show banner")?.window != nil }) else {
        return check(false, "detail did not close")
      }
      guard button("Pick")?.window != nil else {
        return check(false, "push closed the covered banner")
      }
      press("Pick")
      guard await waitUntil({ ready(form.presentedViewController) || shows("busy") }),
        let picker = form.presentedViewController, let done = control("Done", in: picker.view)
      else { return check(false, "missing sheet banner picker, busy=\(shows("busy"))") }
      done.sendActions(for: .touchUpInside)
      guard
        await waitUntil({ ready(form) && form.presentedViewController == nil && shows("96 px") })
      else { return check(false, "sheet banner lost its reply") }
      guard await toggleBanner("Show banner", on: form, open: false) else {
        return check(false, "sheet banner did not close")
      }
      press("Options")
      guard await waitUntil({ ready(form.presentedViewController) }),
        let sheet = form.presentedViewController as? UINavigationController
      else { return check(false, "options did not settle") }
      press("Change")
      guard await waitUntil({ ready(sheet) && draft() == "Draft 1 new" }) else {
        return check(false, draft())
      }
      for label in ["Cancel", "Done"] {
        press("Attach")
        guard
          await waitUntil(
            timeoutMs: 5000,
            {
              ready(sheet.presentedViewController) || draft().hasSuffix("failed")
            }), let picker = sheet.presentedViewController,
          let action = control(label, in: picker.view)
        else { return check(false, "missing \(label) in picker, \(draft())") }
        action.sendActions(for: .touchUpInside)
        let returned = await waitUntil(timeoutMs: 5000) {
          ready(sheet) && sheet.presentedViewController == nil
            && (label == "Cancel" ? draft() == "Draft 1 cancelled" : draft().hasSuffix(" px"))
        }
        check(
          returned && form.presentedViewController === sheet && draft().hasPrefix("Draft 1 "),
          draft())
        geometry.append(["draft": draft(), "picker": String(describing: type(of: picker))])
      }

      guard let presentation = sheet.presentationController else {
        return check(false, "missing presentation controller")
      }
      let dragging = await cancelSwipe(sheet) {
        host.presentationControllerWillDismiss(presentation)
        button("Attach")?.sendActions(for: .touchUpInside)
      }
      check(dragging, "did not enter interactive dismissal")
      guard
        await waitUntil({
          ready(sheet) && draft() == "Draft 1 failed" && sheet.presentedViewController == nil
        })
      else { return check(false, "presented during a sheet drag, \(draft())") }
      press("Attach")
      guard
        await waitUntil({ ready(sheet.presentedViewController) && draft() == "Draft 1 pending" })
      else { return check(false, "did not recover after the drag, \(draft())") }
      // Replace the draft while the SDK covers it. The cancellation action
      // deliberately tries to send a stale result.
      button("Replace")?.sendActions(for: .touchUpInside)
      guard
        await waitUntil({
          ready(sheet) && sheet.presentedViewController == nil && draft() == "Draft 2 new"
        })
      else { return check(false, "did not retire the first draft, \(draft())") }
      press("Dialog")
      guard await waitUntil({ ready(sheet.presentedViewController) }),
        let dialog = sheet.presentedViewController
      else { return check(false, "missing dialog") }
      press("Add")
      guard await waitUntil({ ready(dialog.presentedViewController) }),
        let picker = dialog.presentedViewController, let done = control("Done", in: picker.view)
      else { return check(false, "missing dialog picker, \(draft())") }
      done.sendActions(for: .touchUpInside)
      check(
        await waitUntil {
          ready(dialog) && sheet.presentedViewController === dialog && draft().hasPrefix("Draft 2 ")
            && draft().hasSuffix(" px")
        }, "dialog did not receive its own reply")
      press("Close")
      guard await waitUntil({ ready(sheet) && sheet.presentedViewController == nil }) else {
        return check(false, "dialog did not close")
      }
      press("Leave")
      check(
        await waitUntil {
          ready(form) && form.presentedViewController == nil && shows("busy")
        }, "missing error for detached presenter")
      guard await toggleBanner("Show banner", on: form, open: true) else {
        return check(false, "sheet banner did not reopen")
      }
      press("Pick")
      guard await waitUntil({ ready(form.presentedViewController) && shows("Picking") }) else {
        return check(false, "missing picker before form dismissal")
      }
      // The app removes the route while the provider still covers it.
      button("Dismiss form")?.sendActions(for: .touchUpInside)
      guard
        await waitUntil({
          ready(root) && root?.presentedViewController == nil && !shows("Picking")
        })
      else { return check(false, "form or picker stayed open") }
      check(
        await toggleBanner("Banner", on: root, open: true),
        "dismissed form kept the banner open")
      check(!shows("late"), "retired picker delivered a reply")
      press("Banner")
      press("Open form")
      guard await waitUntil({ ready(root?.presentedViewController) && shows("Root refused") }),
        let next = root?.presentedViewController as? UINavigationController,
        let page = next.topViewController, let presentation = next.presentationController
      else { return check(false, "missing form before native Back") }
      press("Detail")
      guard await waitUntil({ ready(next) && button("Pop")?.window != nil }),
        let detail = next.topViewController,
        await toggleBanner("Detail banner", on: next, open: true), let pick = button("Pick")
      else { return check(false, "missing banner on the detail page") }
      // Inspect UIKit's completed transitions before letting Back update the scene.
      var pending: UInt32?
      host.backSink = { pending = $0 }
      next.popViewController(animated: true)
      guard await waitUntil({ pending != nil && ready(next) && next.topViewController === page }),
        let outlet = pending
      else { return check(false, "native pop did not report Back") }
      check(!pick.isDescendant(of: detail.view), "popped page kept the banner mounted")
      host.backSink = nil
      host.postBack(outlet)
      guard await waitUntil({ ready(next) && button("Pop") == nil }),
        await toggleBanner("Show banner", on: next, open: true),
        let visit = host.snapshot?.entries.last?.visit
      else { return check(false, "popped page kept the banner open") }
      pending = nil
      host.backSink = { pending = $0 }
      host.presentationControllerWillDismiss(presentation)
      next.dismiss(animated: false) { host.presentationControllerDidDismiss(presentation) }
      guard await waitUntil({ pending != nil }), let dismissed = pending else {
        return check(false, "native dismissal did not report Back")
      }
      check(!pick.isDescendant(of: page.view), "native dismissal kept the banner mounted")
      #if ALERTS
        check(host.dialogues.presentedChain().isEmpty, "native dismissal kept the banner open")
      #endif
      host.backSink = nil
      host.postBack(dismissed, dismissModal: (visit, 1))
      guard await waitUntil({ ready(root) && button("Show banner") == nil }) else {
        return check(false, "dismissal did not return to the root")
      }
      check(
        await toggleBanner("Banner", on: root, open: true) && pick.isDescendant(of: host),
        "native dismissal blocked reopening the banner on the root")
    }
  }
}
