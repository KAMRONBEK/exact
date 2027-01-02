import ExactAppModules
import ExactModules
import LocalAuthentication
import UIKit

func installIbexHTTP(_ raw: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? { raw }
func installLibraryHTTP(_ raw: UnsafeMutableRawPointer) -> Bool { true }
func installLibrarySockets(_ raw: UnsafeMutableRawPointer) -> Bool { true }
func installLibraryServices(_ raw: UnsafeMutableRawPointer, _ presenter: AnyObject?) -> AnyObject? {
  NSNull()
}
func closeLibraryServices(_ services: AnyObject?) {}
func makeLibraryStreamPacer(_ presenter: AnyObject?) -> AnyObject? { nil }
func scheduleLibraryStreamFrame(
  _ pacer: AnyObject?, _ worker: UnsafeMutableRawPointer, _ flush: @escaping @MainActor () -> Bool
) {}
func cancelLibraryStreamFrame(_ pacer: AnyObject?) {}
func pumpLibraryStreamFrame(_ worker: UnsafeMutableRawPointer, _ session: UnsafeMutableRawPointer)
  -> Bool
{ true }
func hasPendingLibraryLatestStream(_ worker: UnsafeMutableRawPointer) -> Bool { false }
func installIbexSockets(_ raw: UnsafeMutableRawPointer) {}
let hasAppCode = false
func installAppCode(_: UnsafeMutableRawPointer) -> Bool { true }

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer? { nil }
  func transferIbexImports(_: UnsafeMutableRawPointer?) -> Bool { false }
  func dispatchIbexImports() {}
  func refuse(_ reason: String) { fatalError(reason) }
  var reply: CheckedContinuation<Void, Never>?
  func take() {
    reply?.resume()
    reply = nil
  }
}

private final class TestContext: LAContext {
  var onEnd: (() -> Void)?

  override func invalidate() {
    onEnd?()
    super.invalidate()
  }
}

@main final class App: UIResponder, UIApplicationDelegate {}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  let owner = UIViewController()
  let view = SessionView()
  var started = false
  var failures = [String]()
  weak var evaluated: LAContext?

  func scene(
    _ scene: UIScene, willConnectTo _: UISceneSession, options _: UIScene.ConnectionOptions
  ) {
    window = UIWindow(windowScene: scene as! UIWindowScene)
    owner.view = view
    window?.rootViewController = owner
    window?.makeKeyAndVisible()
  }

  func sceneDidBecomeActive(_ scene: UIScene) {
    guard !started else { return }
    started = true
    Task {
      do { try await verify() } catch { failures.append(String(describing: error)) }
      let file = URL.documentsDirectory.appending(path: "unlock.json")
      try! JSONEncoder().encode(failures).write(to: file, options: .atomic)
    }
  }

  func check(_ ok: Bool, _ message: String) {
    if !ok { failures.append(message) }
  }

  func verify() async throws {
    let plan = try Data(contentsOf: Bundle.main.bundleURL.appending(path: "hello.plan"))
    let ibc = try Data(contentsOf: Bundle.main.bundleURL.appending(path: "app.ibc"))
    let host = IbexCarrierHost(plan: plan, ibc: ibc)
    IbexCarrierHost.attach(host, to: view)
    defer { IbexCarrierHost.detach(from: view) }
    let raw = plan.withCarrierBytes {
      exact_session_create(
        $0, $1, 1, 320, 640, 16,
        { _, _, _, _, metrics in
          metrics?.pointee = ExactSceneMetrics(width: 1, height: 1, baseline: 1)
        }, nil)
    }!
    defer { exact_session_free(raw) }
    let name = "vault.key"
    check(view.beginSecret(name, hold: false) != nil, "first prompt after worker start")
    check(view.beginSecret("unknown", hold: false) == nil, "accepted an undeclared name")
    check(view.beginSecret("", hold: false) == nil, "accepted an empty name")
    let refused = host.withWorker { worker in
      var retired: UnsafeRawPointer?
      let control = exact_secret_begin(worker.raw, nil, 0, false, &retired)
      let accepted = exact_secret_set(worker.raw, nil, 0, false, nil, { _ in }, &retired)
      return control == nil && !accepted && retired == nil
    }
    check(refused == true, "accepted a null name")
    let lock = Mirror(reflecting: host).descendant("lock") as! NSLock
    for operation in ["begin", "revoke", "reload"] {
      let access = view.beginSecret(name, hold: false)!
      let previous = TestContext()
      previous.interactionNotAllowed = true
      var ended = false
      previous.onEnd = { [self] in
        ended = true
        guard lock.try() else {
          failures.append("carrier locked during \(operation)")
          return
        }
        lock.unlock()
      }
      check(access.set(previous), "could not install a context")
      switch operation {
      case "begin": _ = view.beginSecret(name, hold: false)
      case "revoke": _ = access.set(nil)
      default: host.reload(plan: plan, ibc: ibc)
      }
      check(ended, "context still live after \(operation)")
    }
    host.reload(plan: plan, ibc: ibc)
    let sdk = ExactSDKHost(anchor: view)
    let context = ExactModuleContext()
    let module = ExactLocalAuthModule(context: context)
    module.session = ExactLocalAuthSession { [self] ctx, control, reason in
      check(control != nil, "no access control")
      if reason == "cancel" {
        check(evaluated == nil, "the previous unlock survived until evaluation")
        throw LAError(.userCancel)
      }
      if reason == "background" {
        NotificationCenter.default.post(
          name: UIScene.didEnterBackgroundNotification, object: view.window?.windowScene)
      }
      if reason == "reload" {
        host.reload(plan: plan, ibc: ibc)
        check(view.beginSecret(name, hold: false) != nil, "replacement worker unavailable")
      }
      evaluated = ctx
      return true
    }
    func prompt(
      _ reason: String, busy: Bool = false, secret: String? = "vault.key", hold: Bool = false
    ) async throws -> LocalAuthStatus {
      let call = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .userGesture,
        userActivation: true, foreground: true)
      sdk.begin(
        call, resolve: { [self] _ in busy ? nil : owner.presentedViewController ?? owner },
        live: { true })
      sdk.bind(context, call, grants: ["local-auth"])
      defer { sdk.retire(call.requestId) }
      let args = ExactLocalAuth_AuthenticateArgs(
        reason: reason, secret: secret, hold: hold ? .foreground : nil)
      return try await module.authenticate(context: call, args: args).status
    }
    func unlock() async throws {
      check(
        try await prompt("save") == .authenticated && evaluated?.interactionNotAllowed == true,
        "no noninteractive unlock")
    }

    // Start the worker from a prompt immediately after reload, before the first pump.
    try await unlock()
    await withCheckedContinuation { done in
      view.reply = done
      if !host.pump(raw) {
        failures.append("the worker refused the read")
        view.take()
      }
    }
    check(evaluated == nil, "the read did not consume the unlock")
    try await unlock()
    do {
      _ = try await prompt(" ")
      failures.append("blank reason accepted")
    } catch ModuleCallError.invalidArgument(let field, _) where field == "reason" {}
    check(evaluated != nil, "invalid reason consumed the unlock")
    try await unlock()
    do {
      _ = try await prompt("busy", busy: true)
      failures.append("presented without a screen")
    } catch ModuleCallError.busy {}
    check(evaluated != nil, "busy presentation consumed the unlock")
    try await unlock()
    check(try await prompt("cancel") == .cancelled && evaluated == nil, "cancel left an unlock")
    check(
      try await prompt("reload") == .failed && evaluated == nil,
      "replaced worker accepted an unlock")
    let start = ContinuousClock.now
    try await unlock()
    // The simulator does not notify the app when the last reference is released.
    while evaluated != nil && ContinuousClock.now - start < .seconds(15) {
      try await Task.sleep(for: .milliseconds(50))
    }
    check(evaluated == nil && ContinuousClock.now - start >= .seconds(10), "wrong expiry")

    // A hold serves reads until its scene leaves the foreground (LLP 1172.009.000 D4).
    let held = "vault.held"
    check(view.beginSecret(name, hold: true) == nil, "held a name without hold=")
    check(view.beginSecret(held, hold: true) != nil, "refused a name with hold=")
    for secret in [nil, name] {
      do {
        _ = try await prompt("refused", secret: secret, hold: true)
        failures.append("held a missing or ineligible name")
      } catch ModuleCallError.invalidArgument(let field, _) where field == "hold" {}
    }
    check(evaluated == nil, "a refused hold prompted")
    guard let window, let scene = window.windowScene else {
      failures.append("the view has no scene")
      return
    }
    let extra = UIWindow(windowScene: scene)
    extra.rootViewController = UIViewController()
    extra.isHidden = false
    defer { extra.windowScene = nil }
    let original = extra.subviews
    func holding(_ reason: String) async throws -> LAContext? {
      do {
        let status = try await prompt(reason, secret: held, hold: true)
        check(status == .authenticated, "\(reason): no hold")
        return evaluated
      } catch ModuleCallError.busy(let resource) {
        failures.append("\(reason): busy \(resource)")
        return nil
      }
    }
    check(
      try await prompt("background", secret: held, hold: true) == .failed && evaluated == nil,
      "a prompt completed after its scene entered the background")
    check(extra.subviews == original, "a pending prompt covered the scene")
    NotificationCenter.default.post(name: UIScene.didActivateNotification, object: scene)
    weak var first = try await holding("hold")
    let page = UIViewController()
    page.modalPresentationStyle = .fullScreen
    page.view.backgroundColor = .systemBackground
    await withCheckedContinuation { done in
      owner.present(page, animated: false) { done.resume() }
    }
    check(
      view.window == nil && page.view.window != nil, "full-screen page did not detach the anchor")
    weak var second = try await holding("full-screen replacement")
    check(first == nil && second != nil, "a new hold did not replace the old one")
    NotificationCenter.default.post(name: UIScene.willDeactivateNotification, object: scene)
    check(second != nil, "an inactive scene ended the hold")
    check(extra.subviews == original, "an inactive scene was covered")
    check(
      try await prompt("write", secret: held) == .authenticated && second != nil,
      "a write prompt ended the hold")
    let windows = [window, extra]
    let contents = windows.map { $0.subviews }
    NotificationCenter.default.post(name: UIScene.didEnterBackgroundNotification, object: scene)
    check(second == nil, "the background left the hold")
    for (window, before) in zip(windows, contents) {
      guard let cover = window.subviews.last, !before.contains(cover) else {
        failures.append("a visible window was uncovered at background entry")
        continue
      }
      check(
        cover.frame == window.bounds && !cover.isHidden && cover.alpha == 1
          && cover.backgroundColor?.cgColor.alpha == 1 && !cover.isUserInteractionEnabled,
        "the cover left content visible or intercepted touches")
    }
    NotificationCenter.default.post(name: UIScene.didActivateNotification, object: scene)
    check(windows.map { $0.subviews } == contents, "activation left a cover")
    weak var locked = try await holding("locked")
    NotificationCenter.default.post(
      name: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil)
    check(locked == nil, "locking the device left the hold")
    weak var destroyed = try await holding("destroy")
    try await unlock()
    module.destroy()
    check(evaluated == nil, "destroy left an unlock")
    check(destroyed == nil, "destroy left the hold")
  }
}
