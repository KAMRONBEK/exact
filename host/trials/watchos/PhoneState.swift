// The phone's half of `watch.sync` (LLP 1172.016 E4). The watch keeps the latest states.
import ObjectiveC
import UIKit
import WatchConnectivity

final class PhoneState: NSObject, WCSessionDelegate {
  // WatchConnectivity refuses a context over 65,536 bytes, which includes its own encoding.
  private static let limit = 60_000
  private let keys: [String: String]
  private var sent: [String: Data] = [:]

  init(app: String, names: [String]) {
    // The keys that `apple/src/settings.rs` saves under.
    let prefix = app == Bundle.main.bundleIdentifier ? "exact." : "exact.app.\(app)."
    keys = Dictionary(uniqueKeysWithValues: names.map { ($0, "\(prefix)state.\($0)") })
    super.init()
    guard WCSession.isSupported() else { return }
    WCSession.default.delegate = self
    WCSession.default.activate()
  }

  /// Send what the phone has saved. An unsaved state stays the watch's own.
  func send() {
    let session = WCSession.default
    guard session.activationState == .activated, session.isWatchAppInstalled else { return }
    var states: [String: String] = [:]
    for (name, key) in keys { states[name] = UserDefaults.standard.string(forKey: key) }
    // Two spellings of one character are equal as Swift strings and differ in Contract.
    let saved = states.mapValues { Data($0.utf8) }
    guard !saved.isEmpty, saved != sent else { return }
    let size = saved.reduce(0) { $0 + $1.key.utf8.count + $1.value.count }
    guard size <= Self.limit else {
      NSLog("watch.sync holds %d bytes, over the %d it can send; shorten a state", size, Self.limit)
      return
    }
    do {
      // WatchConnectivity drops a context equal to the last one, even when the watch app was
      // installed since. The date makes each one different.
      try session.updateApplicationContext(["format": 1, "state": states, "sent": Date()])
      sent = saved
    } catch {
      NSLog("watch.sync was not sent: %@", String(describing: error))
    }
  }

  /// The watch app can be new and without the states that the phone sent before.
  private func sendAgain() {
    DispatchQueue.main.async {
      self.sent = [:]
      self.send()
    }
  }

  func session(
    _ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?
  ) { sendAgain() }

  func sessionWatchStateDidChange(_ session: WCSession) { sendAgain() }

  func sessionDidBecomeInactive(_ session: WCSession) {}

  // The user switched to another watch.
  func sessionDidDeactivate(_ session: WCSession) { session.activate() }
}

/// WatchConnectivity holds its delegate weakly.
@MainActor func retainPhoneState(_ state: PhoneState, by app: UIApplicationDelegate) {
  let key = unsafeBitCast(PhoneState.self, to: UnsafeRawPointer.self)
  objc_setAssociatedObject(app, key, state, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

/// The settings store calls this in the turn that saves, on the main thread. The send runs
/// after the turn, so it has all the states that the turn changed.
@_cdecl("exact_watch_state_saved")
func exactWatchStateSaved() {
  DispatchQueue.main.async {
    guard WCSession.isSupported() else { return }
    (WCSession.default.delegate as? PhoneState)?.send()
  }
}
