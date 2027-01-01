import UIKit

extension FieldChecks {
  @MainActor func checkRouteSelection(_ host: SessionView) async {
    defer { finish() }
    await expect("mount") { host.window?.isKeyWindow == true && shows("0 none") }
    guard let root = host.window?.rootViewController,
      let draft = host.views.values.compactMap({ $0 as? UITextView }).first,
      let title = host.views.values.compactMap({ $0 as? UITextField }).first,
      draft.becomeFirstResponder()
    else { return failures.append("missing editors") }

    enum Dismissal: CaseIterable {
      case cancel, repeatCancel, swipe, commit, redirect, change, undo, editTitle, marked,
        switchEditor,
        stacked, newerRange, otherMarked, swapped, displaced, queued, replacement
    }
    for (index, dismissal) in Dismissal.allCases.enumerated() {
      let turn = index + 1
      if index > 0 {
        press("Reset")
        await expect("reset") { draft.text == "A猫B" }
      }
      draft.selectedRange = NSRange(location: 1, length: turn <= 3 ? 1 : 0)
      if (dismissal == .switchEditor || dismissal == .replacement) && !title.becomeFirstResponder()
      {
        return failures.append("title refused focus")
      }
      if dismissal == .commit {
        title.becomeFirstResponder()
        title.selectedTextRange = title.textRange(
          from: title.beginningOfDocument, to: title.endOfDocument)
        await expect("saved title") { shows("saved") }
      }
      if dismissal == .displaced || dismissal == .queued {
        await displaceSheet(host, root, draft, turn, dismissal == .queued)
        continue
      }
      press("Open")
      await expect("present") { root.presentedViewController?.isBeingPresented == false }
      guard let sheet = root.presentedViewController,
        let search = host.views.values.compactMap({ $0 as? UITextField }).first(where: {
          $0 !== title
        })
      else { return failures.append("missing picker") }
      if dismissal != .switchEditor {
        search.becomeFirstResponder()
        await expect("search") { search.isFirstResponder }
      }
      switch dismissal {
      case .displaced, .queued: break
      case .swipe:
        guard let presentation = sheet.presentationController, let delegate = presentation.delegate
        else { return failures.append("no dismissal delegate") }
        let dragging = await cancelSwipe(sheet) {
          delegate.presentationControllerWillDismiss?(presentation)
        }
        await expect("cancelled swipe") { sheet.transitionCoordinator == nil }
        if !dragging || !search.isFirstResponder || !shows("2 selected 1 2") {
          return failures.append("cancelled swipe changed focus or answered")
        }
        delegate.presentationControllerWillDismiss?(presentation)
        sheet.dismiss(animated: true) { delegate.presentationControllerDidDismiss?(presentation) }
      case .stacked:
        press("Stack")
        await expect("fullscreen") { sheet.presentedViewController?.isBeingPresented == false }
        if sheet.presentedViewController?.modalPresentationStyle != .fullScreen {
          return failures.append("expected a fullscreen child")
        }
        press("Both")
      case .replacement:
        press("Cover")
        await expect("replacement") {
          root.presentedViewController !== sheet
            && root.presentedViewController?.isBeingPresented == false
            && shows("\(turn) unavailable -1 -1")
        }
        if draft.selectedRange.length != 0 || draft.isFirstResponder {
          failures.append(
            "replacement focus \(draft.isFirstResponder), selection \(draft.selectedRange)")
        }
        return
      case .cancel, .repeatCancel, .switchEditor:
        press("Cancel")
        if dismissal == .switchEditor {
          await expect("retiring") { sheet.isBeingDismissed }
          title.becomeFirstResponder()
        }
      case .redirect, .change, .undo, .editTitle, .marked, .otherMarked, .swapped, .newerRange,
        .commit:
        switch dismissal {
        case .newerRange: press("Override")
        case .commit:
          press("Commit")
          await expect("same text committed") { shows("applied") }
        case .redirect: press("Redirect")
        case .editTitle:
          press("Edit")
          await expect("title focused") { title.isFirstResponder }
          title.resignFirstResponder()
        default:
          press("Cancel")
          await expect("dismissing") { sheet.isBeingDismissed }
          if dismissal == .otherMarked {
            title.becomeFirstResponder()
            title.setMarkedText("せい", selectedRange: NSRange(location: 2, length: 0))
          } else if dismissal == .swapped {
            host.views[UInt32(draft.tag)] = UITextView()
          } else if dismissal == .undo {
            draft.becomeFirstResponder()
            draft.insertText("X")
            draft.undoManager?.undo()
            if draft.text != "A猫B" { failures.append("undo") }
          } else if dismissal == .marked {
            draft.setMarkedText("せい", selectedRange: NSRange(location: 2, length: 0))
          } else {
            draft.text = "Changed"
          }
        }
        let outcome = dismissal == .marked ? "composing" : "unavailable"
        await expect("answer for \(dismissal)") {
          root.presentedViewController == nil && answered(turn)
        }
        if !shows("\(turn) \(outcome) -1 -1") { failures.append("wrong outcome for \(dismissal)") }
        if dismissal == .swapped { host.views[UInt32(draft.tag)] = draft }
        if dismissal == .otherMarked {
          if title.markedTextRange == nil { failures.append("lost title composition") }
          title.unmarkText()
        }
        if dismissal == .change { draft.text = "A猫B" }
        if dismissal == .marked {
          if draft.markedTextRange == nil { failures.append("ended composition") }
          draft.unmarkText()
        }
        if draft.selectedRange.length != 0 { failures.append("stale selection after \(dismissal)") }
        continue
      }
      await expect("answer for \(dismissal)") { shows("\(turn) selected 1 2") }
      if sheet.presentingViewController != nil { failures.append("answered before dismissal") }
      await expect("dismiss") { root.presentedViewController == nil }
      guard draft.isFirstResponder else { return failures.append("draft lost focus") }
      draft.insertText("X")
      await expect("replacement") { draft.text == "AXB" }
    }
  }

  @MainActor private func answered(_ turn: Int) -> Bool {
    ["selected 1 2", "composing -1 -1", "unavailable -1 -1"].contains { shows("\(turn) \($0)") }
  }

  // A change in presentation order displaces a sheet without popping its route.
  @MainActor private func displaceSheet(
    _ host: SessionView, _ root: UIViewController, _ draft: UITextView, _ turn: Int, _ queued: Bool
  ) async {
    class Presenter: UIViewController {
      var busy = false
      override var isBeingPresented: Bool { busy || super.isBeingPresented }
    }
    let popover = Presenter()
    popover.modalPresentationStyle = .popover
    popover.popoverPresentationController?.sourceView = root.view
    popover.popoverPresentationController?.sourceRect = root.view.bounds
    root.present(popover, animated: false)
    await expect("popover") { popover.presentingViewController != nil && !popover.isBeingPresented }
    let sheet = UINavigationController(rootViewController: UIViewController())
    sheet.modalPresentationStyle = .pageSheet
    popover.present(sheet, animated: false)
    await expect("sheet") { sheet.presentingViewController != nil && !sheet.isBeingPresented }
    host.modals.navigation[1] = sheet
    host.modals.order = [1]
    host.modals.present(
      [], above: popover, animated: true, make: { _, _ in sheet },
      onSettled: { host.modalPresentationSettled() }, retry: {})
    if queued {
      popover.busy = true
      #if ALERTS
        press("Alert")
        await expect("queued alert") { host.dialogues.hasPendingShow }
        await expect("pending alert") { answered(turn) }
        if !shows("\(turn) unavailable -1 -1") { failures.append("restored before pending alert") }
        popover.busy = false
        host.dialogues.retryPendingShows()
        await expect("alert") { popover.presentedViewController?.isBeingPresented == false }
        host.dialogues.close(host.dialogues.controllers.keys.first!)
        await expect("closed") { popover.presentedViewController == nil }
      #endif
    } else {
      draft.resignFirstResponder()
      let id = UInt32(draft.tag)
      let stale: [(UInt32, UInt32)] = [
        (2, id), (102, 0), (67, id), (68, host.snapshot!.node(id)!.generation),
        (69, .max), (70, .max), (71, 0), (72, 0), (73, 0),
      ]
      _ = host.applyFieldCommands(host.session!, stale[...])
      if !draft.isFirstResponder { failures.append("stale range swallowed focus") }
      press("Restore")
      await expect("displaced sheet") { shows("\(turn) selected 1 2") }
      if sheet.presentingViewController != nil || draft.selectedRange.length != 1 {
        failures.append("selection did not follow displacement")
      }
    }
    popover.dismiss(animated: false)
    await expect("popover dismissed") { root.presentedViewController == nil }
  }
}
