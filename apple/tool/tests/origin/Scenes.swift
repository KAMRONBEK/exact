import UIKit

// Lend the two UIKit objects their connection-time getters.
@objcMembers private final class ReturningScene: NSObject {
  var stateRestorationActivity: NSUserActivity?
  var userActivities = Set<NSUserActivity>()
  @objc(URLContexts) var urlContexts = Set<UIOpenURLContext>()
  var shortcutItem: UIApplicationShortcutItem?
}

extension LocalNotes {
  func rows(_ scene: LocalScene) -> [String] {
    ids(scene).filter { $0.hasPrefix("open-") }.sorted()
  }

  func run(_ first: LocalScene) async throws -> String {
    try await wait("first read") { ids(first).contains("add") }
    let launch = stringBytes { exact_session_url(first.mounted!.session!, $0) }
    guard launch == "/note" else {
      throw Failure(reason: "launch " + launch)
    }
    if !UIApplication.shared.supportsMultipleScenes {
      try press(first, "new")
      try await wait("open in place") {
        stringBytes { exact_session_url(first.mounted!.session!, $0) } == "/"
      }
      return "in place"
    }
    let acceptsNew = first.window!.windowScene!.activationConditions
      .canActivateForTargetContentIdentifierPredicate.evaluate(with: "exact.window.open new")
    if acceptsNew { throw Failure(reason: "existing scene accepts a new window request") }
    try press(first, "new")
    func other() -> LocalScene? {
      UIApplication.shared.connectedScenes.compactMap { $0.delegate as? LocalScene }
        .first { $0 !== first }
    }
    try await wait("second scene") { other().map { ids($0).contains("add") } == true }
    let second = other()!
    guard ids(second).contains("selected--open") else {
      throw Failure(reason: "new scene inherited a selection")
    }
    for (scene, draft) in [(first, "a"), (second, "b")] {
      try await tap(scene, draft)
      try press(scene, "add")
    }
    let both = [first, second]
    try await wait("two adds") { both.allSatisfy { rows($0) == ["open-A", "open-B"] } }
    for (scene, name) in [(first, "A"), (second, "B")] {
      try await tap(scene, "open-" + name)
      try await tap(scene, name.lowercased() + name.lowercased())
    }
    try press(first, "save")
    try press(second, "save")
    let saved = ["open-AA", "open-BB"]
    try await wait("two saves") { both.allSatisfy { rows($0) == saved } }
    try await tap(second, "collapse")
    guard let windowScene = second.window?.windowScene,
      let record = second.stateRestorationActivity(for: windowScene),
      let selection = ids(second).first(where: { $0.hasSuffix("-closed") }),
      let otherSelection = ids(first).first(where: { $0.hasSuffix("-open") }),
      otherSelection != "selected--open",
      otherSelection != selection.replacingOccurrences(of: "-closed", with: "-open")
    else { throw Failure(reason: "missing independent selection") }
    second.sceneDidDisconnect(windowScene)
    let fresh = LocalScene()
    let returningScene = ReturningScene()
    returningScene.stateRestorationActivity = record
    fresh.scene(
      windowScene, willConnectTo: unsafeBitCast(returningScene, to: UISceneSession.self),
      options: unsafeBitCast(returningScene, to: UIScene.ConnectionOptions.self))
    guard let window = fresh.window else { throw Failure(reason: "no returning window") }
    defer { window.windowScene = nil }
    try await wait("restored selection, route and rows") {
      guard let raw = fresh.mounted?.session else { return false }
      return ids(fresh).contains(selection) && ids(first).contains(otherSelection)
        && rows(fresh) == saved
        && stringBytes { exact_session_url(raw, $0) } == "/note"
    }
    try await tap(first, "done")
    try await tap(first, "a")
    try press(first, "add")
    first.sceneDidDisconnect(first.window!.windowScene!)
    let expected = ["open-A"] + saved
    try await wait("departing edit") { rows(fresh) == expected }
    fresh.sceneDidDisconnect(windowScene)

    // Disconnect before the main queue can deliver the opening writer's wake.
    func reopen() -> LocalScene {
      let scene = LocalScene()
      scene.window = window
      window.rootViewController = scene
      window.layoutIfNeeded()
      scene.view.layoutIfNeeded()
      return scene
    }
    let leaving = reopen()
    guard leaving.hasPositiveLayout, leaving.mounted == nil else {
      throw Failure(reason: "missed the opening attempt")
    }
    leaving.sceneDidDisconnect(windowScene)
    let returning = reopen()
    defer { returning.sceneDidDisconnect(windowScene) }
    try await wait("reopened store") { rows(returning) == expected }

    // A late history gesture and dismissal cannot move a newly opened window.
    let raw = returning.mounted!.session!
    guard exact_session_set_split_width(raw, 1, 360) >= 0,
      exact_session_set_modal_bounds(raw, 1, -1, 200) == -1,
      exact_session_set_modal_bounds(raw, 0, 0, 0) == 0,
      exact_session_traverse(raw, ExactSceneAcknowledgement(), 1, 42, 41),
      exact_session_dismiss_modal(raw, 42, 1), exact_session_run(raw),
      stringBytes({ exact_session_url(raw, $0) }) == "/"
    else { throw Failure(reason: "stale navigation after reopen") }
    return "restored"
  }
}
