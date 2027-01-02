import UIKit

/// An app that the launcher linked whole takes the plan, source table and bytecode of a save as
/// one revision. It opens them at the current URL and keeps its page if they are refused. If the
/// new page fails before it settles, the last revision opens again.
@MainActor func phoneSaves(_ screen: ScreenController) -> SaveReply? {
  let reloader = LiveDevReloader.attach(to: screen)
  return { [weak screen] edit in
    let parts = try edit.saveParts(3)
    try Task.checkCancellation()
    guard await settled({ screen?.sessions.first }) != nil, let screen else {
      return try saveReply("The scene closed.")
    }
    let revision = LiveDevRevision(
      id: "save", plan: parts[0], sites: parts[1], ibc: parts[2].isEmpty ? nil : parts[2])
    let previous = reloader.currentRevision
    var refusal: String?
    _ = reloader.commit(revision) { _ in
      refusal = screen.reloadLiveDevSessions()
      return refusal == nil
    }
    if refusal == nil {
      let shown = await settled(waiting: phoneWorkerOpening) { screen.sessions.first }
      if let failure = shown?.failure {
        refusal = failure.text ?? "The app refused this revision."
        reloader.reopen(previous)
      }
      if shown == nil { refusal = "The scene closed." }
    }
    return try saveReply(refusal)
  }
}

@MainActor func followsLiveRevisions() -> Bool { Pairing.bundled() != nil }
