import UIKit

// Retain the startup as well as the session. The writer wakes that same
// controller after the window takes over, even for a write already in flight.
@MainActor private final class Opening {
  let controller: OriginStartup
  var startingCall = false
  var failures = [@MainActor () -> Void]()

  init(_ controller: OriginStartup) { self.controller = controller }
}

extension AppDelegate {
  fileprivate var opening: Opening? {
    get { objc_getAssociatedObject(self, openingKey) as? Opening }
    set { objc_setAssociatedObject(self, openingKey, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
  }

  private var openingKey: UnsafeRawPointer {
    unsafeBitCast(Opening.self, to: UnsafeRawPointer.self)
  }
}

@MainActor func openCollection(_ app: AppDelegate, failed: @escaping @MainActor () -> Void) -> Bool
{
  if app.pendingSession != nil { return true }
  let opening = app.opening ?? Opening(OriginStartup())
  let startup = opening.controller
  guard !startup.refused else { return false }
  app.opening = opening
  // The caller handles a synchronous refusal from the return value.
  opening.startingCall = true
  startup.startCall()
  opening.startingCall = false
  if startup.mounted != nil { return true }
  guard app.opening === opening, !startup.refused else { return false }
  opening.failures.append(failed)
  return true
}

@MainActor func openingWithoutWindow(_ startup: OriginStartup) -> Bool {
  guard let opening = (UIApplication.shared.delegate as? AppDelegate)?.opening,
    opening.controller === startup
  else { return false }
  return opening.startingCall || !opening.failures.isEmpty
}

@MainActor func disconnectOrigin(_ startup: OriginStartup) -> Bool {
  guard let app = UIApplication.shared.delegate as? AppDelegate,
    let opening = app.opening, opening.controller === startup
  else { return false }
  // A scene can disappear before its first layout. Keep the call's writer
  // and subscription available to the next scene.
  if app.pendingSession != nil || !opening.failures.isEmpty { return true }
  app.opening = nil
  return false
}

@MainActor func connectingOrigin(_ scene: OriginStartup) -> OriginStartup {
  guard let app = UIApplication.shared.delegate as? AppDelegate else { return scene }
  if let opening = app.opening { return opening.controller }
  app.opening = Opening(scene)
  return scene
}

@MainActor func refuseOrigin(_ startup: OriginStartup, _ message: String) {
  guard let app = UIApplication.shared.delegate as? AppDelegate,
    let opening = app.opening, opening.controller === startup
  else { return }
  if !opening.startingCall { NSLog("Cannot open collection session. %@", message) }
  opening.failures.forEach { $0() }
  opening.failures.removeAll()
  if startup.window == nil { app.opening = nil }
}

@MainActor func prepareOrigin(_ startup: OriginStartup, _ host: SessionView) -> Bool {
  guard let app = UIApplication.shared.delegate as? AppDelegate else { return false }
  if openingWithoutWindow(startup) {
    guard app.openPending(host) != nil else { return false }
    finishWindowlessTurn(host)
  } else {
    adoptLaunchedModules(startup, host)
    app.opening = nil
  }
  app.opening?.failures.removeAll()
  return true
}

@MainActor func adoptOrigin(_ startup: OriginStartup, _ host: SessionView, _ area: CGRect) -> Bool {
  guard startup.window != nil, let app = UIApplication.shared.delegate as? AppDelegate,
    app.pendingSession === host
  else { return false }
  app.opening = nil
  _ = adoptPendingSession(app, area, font: startup.bodyFont)
  startup.view.addSubview(host)
  return true
}
