import UIKit

/// Applies a save to the running session, which keeps its state.
@MainActor
final class SessionSaves {
  weak var host: SessionView?

  init(_ host: SessionView) { self.host = host }

  func reply(_ edit: Data) async throws -> Data {
    let parts = try edit.saveParts(2)
    guard parts[0].count <= 2_097_152 else { throw CocoaError(.fileReadCorruptFile) }
    try Task.checkCancellation()
    return try saveReply(await apply(parts[0], parts[1]))
  }

  private func apply(_ plan: Data, _ sites: Data) async -> String? {
    guard let host = await settled({ self.host }) else { return "The scene closed." }
    guard let session = host.session, !host.publication.unapplied else {
      return "Wait for the current frame and save again."
    }
    let refused = host.refusedChanges
    let accepted = plan.withUnsafeBytes { bytes in
      sites.withUnsafeBytes { table in
        exact_phone_save(
          session, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count,
          table.bindMemory(to: UInt8.self).baseAddress, table.count)
      }
    }
    guard accepted else { return host.sessionError() }
    guard await settled({ self.host }) === host, host.session == session,
      host.refusedChanges == refused, host.failure == nil
    else {
      return host.failure?.text ?? "The app could not present this edit."
    }
    return nil
  }
}

/// The prebuilt phone host applies each save to its first session.
@MainActor func phoneSaves(_ screen: ScreenController) -> SaveReply? {
  screen.sessions.first.map { SessionSaves($0).reply }
}
