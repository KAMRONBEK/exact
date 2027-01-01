@MainActor func routeMacWindow(
  _ app: ExactMacAppDelegate, _ route: String, _ handle: UnsafeMutableRawPointer
) {
  guard let registry = app.windowRegistryStorage as? MacWindowRegistry else { return }
  let epoch = macProtocolEpoch(handle)
  let views = registry.protocolCandidates(epoch: epoch)
  let openings = views.map { $0.snapshot == nil ? $0.startURL as NSString : nil }
  var id: UInt64 = 0
  let valid = withExtendedLifetime(openings) {
    let candidates = zip(views, openings).map {
      ExactWindowCandidate(id: $0.sessionId, opening: $1?.utf8String)
    }
    return Array(route.utf8).withUnsafeBufferPointer {
      macProtocolWindow(handle, $0.baseAddress, $0.count, candidates, candidates.count, &id)
    }
  }
  guard valid, epoch == macProtocolEpoch(handle) else { return }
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
