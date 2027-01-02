import UIKit

struct Pairing {
  static func bundled() -> Pairing? { nil }
}

struct LiveDevRevision {
  let id: String
  let plan, sites: Data
  let ibc: Data?
}

@MainActor final class SessionView: UIView {
  struct Dialogs { let moving = false }
  let dialogues = Dialogs()
  var presentationIsSettled = true
  var failure: UILabel?
  var opening = false
  func take() {}
}

@MainActor final class ScreenController {
  var sessions = [SessionView()]
  let reloader = LiveDevReloader()
  func reloadLiveDevSessions() -> String? {
    let next = SessionView()
    sessions = [next]
    // The frame has settled before the worker reports that it could not open the bytecode.
    if reloader.currentRevision?.ibc == Data([2]) {
      next.opening = true
      DispatchQueue.main.async {
        next.failure = UILabel()
        next.failure?.text = "Bad bytecode"
        next.opening = false
      }
    }
    return nil
  }
}

@MainActor func phoneWorkerOpening(_ host: SessionView) -> Bool { host.opening }

@MainActor final class LiveDevReloader {
  static func attach(to screen: ScreenController) -> LiveDevReloader { screen.reloader }
  var currentRevision: LiveDevRevision?
  func commit(_ revision: LiveDevRevision, reload: (LiveDevRevision) -> Bool) -> Bool {
    currentRevision = revision
    return reload(revision)
  }
  func reopen(_ revision: LiveDevRevision?) { currentRevision = revision }
}

@main struct Test {
  @MainActor static func main() async throws {
    let screen = ScreenController()
    let save = phoneSaves(screen)!
    func reply(_ code: UInt8) async throws -> [String: Any] {
      let bytes = Data([0, 0, 0, 1, 3, 0, 0, 0, 1, 4, 0, 0, 0, 1, code])
      return try JSONSerialization.jsonObject(with: await save(bytes)) as! [String: Any]
    }
    let first = try await reply(1)
    guard first["applied"] as? Bool == true else { exit(1) }
    let second = try await reply(2)
    print(second)
    guard second["applied"] as? Bool == false, second["reason"] as? String == "Bad bytecode",
      let kept = screen.reloader.currentRevision, kept.plan == Data([3]),
      kept.sites == Data([4]), kept.ibc == Data([1])
    else { exit(2) }
  }
}
