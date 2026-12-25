@MainActor func openMacProtocol(_ app: ExactMacAppDelegate, _ route: String) {
  guard let registry = app.windowRegistryStorage as? MacWindowRegistry,
    let handle = app.appHandle
  else { return }
  let epoch = exact_app_auth_epoch(handle)
  let views = registry.protocolCandidates(epoch: epoch)
  let openings = views.map { $0.snapshot == nil ? $0.startURL as NSString : nil }
  var id: UInt64 = 0
  let valid = withExtendedLifetime(openings) {
    let candidates = zip(views, openings).map {
      ExactWindowCandidate(id: $0.sessionId, opening: $1?.utf8String)
    }
    return Array(route.utf8).withUnsafeBufferPointer {
      exact_app_protocol_window(handle, $0.baseAddress, $0.count, candidates, candidates.count, &id)
    }
  }
  guard valid, epoch == exact_app_auth_epoch(handle) else { return }
  if id != 0 {
    if let view = views.first(where: { $0.sessionId == id }) {
      view.protocolOpens.receive(route, view, epoch)
    }
    return
  }
  let window = registry.openAuxiliaryWindow(
    planData: app.planData, url: route, title: macAppName, size: ExactWindow.openingRect.size,
    reuse: false, epoch: epoch, present: false)
  guard let view = window.sessionView, !view.retired else { return }
  view.protocolOpens.epoch = epoch
  view.protocolOpens.accepted = true
  view.protocolOpens.finish(view)
}

@MainActor final class AppProtocolOpens {
  var epoch: UInt64 = 0
  var accepted = false
  var waiting: UInt64 = 0
  private(set) var pending: [String] = []

  private func reset(to epoch: UInt64) {
    pending.removeAll()
    waiting = 0
    accepted = false
    self.epoch = epoch
  }

  func receive(_ url: String, _ view: SessionView, _ epoch: UInt64) {
    guard !view.retired, epoch == exact_app_auth_epoch(view.appHandle) else { return }
    if self.epoch != epoch { reset(to: epoch) }
    pending.append(url)
    if pending.count == 1 { submit(view) }
  }

  private func submit(_ view: SessionView) {
    guard !accepted, waiting == 0, let url = pending.first, !view.retired,
      view.firstFrameTime != nil,
      let session = view.session, epoch == exact_app_auth_epoch(view.appHandle)
    else { return }
    // A full worker queue requests a wake. Leave the URL first in line until then.
    guard send(session, url) else { return }
    pending.removeFirst()
    if accepted {
      view.take()
    } else if waiting == 0 {
      view.presentRefusal(view.sessionError())
      finish(view)
    }
  }

  func finish(_ view: SessionView) {
    guard accepted || waiting != 0 || !pending.isEmpty else { return }
    let current = exact_app_auth_epoch(view.appHandle)
    guard epoch == current, !view.retired else { return reset(to: current) }
    guard view.firstFrameTime != nil, let win = view.window as? ExactWindow else { return }
    if accepted {
      accepted = false
      showMacWindow(win)
    }
    if waiting == 0, !pending.isEmpty {
      DispatchQueue.main.async { [weak view] in
        if let view { self.submit(view) }
      }
    }
  }
}
