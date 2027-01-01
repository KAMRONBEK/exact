import UIKit

private func saveSimulatorURL(_: some StringProtocol) {}

/// The `start_url` of app.json, unless it is the root (LLP 1212.003 D2).
func freshWindowLocation(_: ScreenController) -> String {
  Bundle.main.object(forInfoDictionaryKey: "ExactStartLocation") as? String ?? "exact3:///"
}

/// Instance-owned Apple multi-window host (`LLP 1212.000` D1, D3, D4, `LLP 1212.003` D2; `P12`).
@MainActor
class WindowHost {
  static let newTargetPrefix = "exact:new:"
  var webpageOrigin: URL? =
    (Bundle.main.object(forInfoDictionaryKey: "ExactWebpageOrigin") as? String)
    .flatMap(URL.init(string:))
  var committedWebpageURL: String?
  var committedTargetId: String?
  private var committedScene: ObjectIdentifier?
  private weak var publisher: UIResponder?
  private var published: NSUserActivity?
  private var allowsHandoff = false
  private var originSynced = false

  private func decodeUTF8(_ ptr: UnsafePointer<UInt8>?, _ len: Int) -> String? {
    guard let ptr, len > 0 else { return nil }
    return String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
  }

  private func httpURL(for canonical: String) -> URL? {
    guard let url = URL(string: canonical, relativeTo: webpageOrigin)?.absoluteURL,
      let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https"
    else { return nil }
    return url
  }

  func publishActivity(_ view: SessionView) {
    guard let session = view.session else { return }
    if !originSynced {
      originSynced = true
      if var origin = webpageOrigin?.absoluteString {
        origin.withUTF8 { exact_session_set_webpage_origin(session, $0.baseAddress, $0.count) }
      }
    }
    let canonical = stringBytes { exact_session_url(session, $0) }
    let targetId = stringBytes { exact_session_target_id(session, $0) }
    publish(
      canonical, target: targetId.isEmpty ? nil : targetId,
      eligible: exact_session_allows_handoff(session), on: view.hostViewController() ?? view,
      scene: view.window?.windowScene)
  }

  func withdraw() {
    guard let published else { return }
    if publisher?.userActivity === published { publisher?.userActivity = nil }
    published.invalidate()
    self.published = nil
    publisher = nil
  }

  func publish(
    _ canonical: String, target: String?, eligible: Bool = true, on responder: UIResponder,
    scene: UIWindowScene?
  ) {
    let sceneId = scene.map(ObjectIdentifier.init)
    guard
      canonical != committedWebpageURL || target != committedTargetId || sceneId != committedScene
        || eligible != allowsHandoff
    else { return }
    withdraw()
    allowsHandoff = eligible
    committedWebpageURL = canonical
    committedTargetId = target
    committedScene = sceneId
    if let scene {
      saveSimulatorURL(canonical)
      let conditions = UISceneActivationConditions()
      conditions.canActivateForTargetContentIdentifierPredicate = NSPredicate(
        format: "NOT (self BEGINSWITH %@)", Self.newTargetPrefix)
      if let target {
        conditions.prefersToActivateForTargetContentIdentifierPredicate = NSPredicate(
          format: "self == %@", target)
      }
      scene.activationConditions = conditions
    }
    guard eligible, !canonical.isEmpty, let url = httpURL(for: canonical) else { return }
    let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    activity.isEligibleForHandoff = true
    activity.webpageURL = url
    if let target { activity.targetContentIdentifier = target }
    publisher = responder
    published = activity
    responder.userActivity = activity
  }

  func openingActivity(_ url: String, webURL: URL?, reuse: Bool, epoch: UInt64) -> NSUserActivity {
    let activity = NSUserActivity(
      activityType: webURL == nil ? "exact.window.open" : NSUserActivityTypeBrowsingWeb)
    let info: [AnyHashable: Any] = [
      "exactUrl": url, "reuse": reuse, "rooted": true, "epoch": epoch,
    ]
    activity.isEligibleForHandoff = false
    activity.userInfo = info
    activity.requiredUserInfoKeys = Set(info.keys.compactMap { $0 as? String })
    activity.webpageURL = webURL
    return activity
  }

  func drainIntents(_ view: SessionView) {
    guard let session = view.session else { return }
    let scene = view.window?.windowScene?.session
    // UIKit adds a new scene to openSessions after this turn.
    var opened = false
    while true {
      var uPtr: UnsafePointer<UInt8>?
      var tPtr: UnsafePointer<UInt8>?
      var uLen = 0
      var tLen = 0
      var flag = false
      var epoch: UInt64 = 0
      let kind = exact_session_take_window_intent(
        session, &uPtr, &uLen, &tPtr, &tLen, &flag, &epoch)
      if kind == 0 { break }
      if kind == 1, let url = decodeUTF8(uPtr, uLen) {
        if UIApplication.shared.supportsMultipleScenes {
          let activity = openingActivity(url, webURL: httpURL(for: url), reuse: flag, epoch: epoch)
          var existingSession: UISceneSession?
          if flag, let target = decodeUTF8(tPtr, tLen) {
            activity.targetContentIdentifier = target
            existingSession =
              UIApplication.shared.connectedScenes
              .compactMap { $0 as? UIWindowScene }
              .first { scene in
                (scene.windows.first?.rootViewController as? ScreenController)?.sessions.contains {
                  ($0.windowHost as? WindowHost)?.committedTargetId == target
                } == true
              }?.session
          } else if !flag {
            activity.targetContentIdentifier = "\(Self.newTargetPrefix)\(UUID().uuidString)"
          }
          opened = opened || existingSession != scene
          UIApplication.shared.requestSceneSessionActivation(
            existingSession, userActivity: activity, options: nil, errorHandler: nil)
        } else {
          DispatchQueue.main.async { [weak view] in
            guard let view, let live = view.session else { return }
            var copy = url
            copy.withUTF8 { _ = exact_session_open(live, $0.baseAddress, $0.count) }
            view.take()
          }
        }
      } else if kind == 2, UIApplication.shared.supportsMultipleScenes, let scene,
        // A sign-out sets the flag. An action leaves the only window, as on an iPhone.
        flag || opened
          || UIApplication.shared.openSessions.count(where: { $0.role == .windowApplication }) > 1
      {
        UIApplication.shared.requestSceneSessionDestruction(
          scene, options: nil, errorHandler: nil)
      }
    }
  }

  func syncAuthFence(_ view: SessionView) {
    guard let session = view.session, exact_session_sync_auth_fence(session) else { return }
    drainIntents(view)
    view.take()
  }

  func restoreActivity(_ view: SessionView, _ activity: NSUserActivity) -> Bool {
    SceneRecord.restore(view, activity)
  }
}
