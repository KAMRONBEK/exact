// The watch's half of `watch.sync` (LLP 1172.016 E4).
import WatchConnectivity

/// Hears the phone's latest states, including one sent while the watch app was closed.
final class PhoneLink: NSObject, WCSessionDelegate {
  private let receive: @Sendable ([String: String]) -> Void

  init(receive: @escaping @Sendable ([String: String]) -> Void) {
    self.receive = receive
    super.init()
    WCSession.default.delegate = self
    WCSession.default.activate()
  }

  private func read(_ context: [String: Any]) {
    guard context["format"] as? Int == 1, let states = context["state"] as? [String: String]
    else { return }
    receive(states)
  }

  func session(
    _ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?
  ) {
    read(session.receivedApplicationContext)
  }

  func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
    read(context)
  }
}
