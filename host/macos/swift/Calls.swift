import AppKit
import Foundation

extension SessionView: AppWorkerOwner {
  var servicesPresenter: AnyObject? { self }

  func workerDidWake(_ wake: AppWorker.Wake, refused: Bool) {
    guard let calls = callsStorage as? MacCalls, calls.wake === wake else { return }
    if refused && isPrimaryWindow { macDeliveryRefused() }
    take()
  }
}

final class MacCalls: AppWorker {
  enum Draft { case editing, paused, saving }
  var draft = Draft.editing
  private var awaitingComposition = false

  static func start(_ host: SessionView, plan: Data, bytes: Data, library: String?) -> Bool {
    let app = macosUsesOrigin ? host.session : host.appHandle
    let worker: MacCalls? =
      if app != nil || plan.isEmpty {
        MacCalls(
          owner: host, app: app, plan: UnsafeBufferPointer(start: nil, count: 0),
          ibc: bytes, library: library
        )
      } else {
        withDecodedPlanBytes(plan) {
          MacCalls(owner: host, plan: $0, ibc: bytes, library: library)
        }
      }
    guard let worker else {
      host.presentRefusal("Cannot start the app worker. Check the bundled plan and app data.")
      return false
    }
    host.callsStorage = worker
    return true
  }

  @MainActor func pump(_ host: SessionView) {
    guard draft != .paused else { return }
    // Keep the original revision until marked text commits or is cancelled. A live
    // refresh during composition could otherwise stamp stale text with a new revision.
    if macWorkspaceComposing(host) {
      if !awaitingComposition {
        awaitingComposition = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self, weak host] in
          guard let self, let host, host.callsStorage === self else { return }
          self.awaitingComposition = false
          host.take()
        }
      }
      return
    }
    if let session = host.session {
      if !pumpMacSessionCalls(raw, session) {
        if draft == .saving { draft = .paused }
        host.presentRefusal("The app worker stopped. Reopen this window.")
      } else {
        scheduleStreamFrame { [weak self, weak host] in
          guard let self, let host, host.callsStorage === self, self.draft != .paused,
            !macWorkspaceComposing(host), let session = host.session
          else { return false }
          if !pumpLibraryStreamFrame(self.raw, session) {
            if self.draft == .saving { self.draft = .paused }
            host.presentRefusal("The app worker stopped. Reopen this window.")
            return false
          }
          host.take()
          return hasPendingLibraryLatestStream(self.raw)
        }
      }
    }
  }
}
