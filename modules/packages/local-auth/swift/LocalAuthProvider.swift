import ExactAppModules
import ExactModules

#if os(iOS)
  import UIKit
#endif

/// Answers an app's calls from one session.
final class ExactLocalAuthModule: ExactModule {
  private let session = ExactLocalAuthSession()

  #if os(iOS)
    private var waiting: [String: @MainActor () -> Void] = [:]
    private var held: [String: Hold] = [:]
    private var covers: [ObjectIdentifier: Cover] = [:]
  #endif

  func canAuthenticate(
    context call: CallContext, args: ExactLocalAuth_CanAuthenticateArgs
  ) async throws -> LocalAuthCapabilities {
    try await session.canAuthenticate(context: call, args: args)
  }

  func authenticate(
    context call: CallContext, args: ExactLocalAuth_AuthenticateArgs
  ) async throws -> LocalAuthResult {
    let hold = args.hold == .foreground
    if hold && args.secret == nil {
      throw ModuleCallError.invalidArgument(field: "hold", detail: "Name the held secret.")
    }
    #if os(macOS) || os(watchOS)
      if hold {
        throw ModuleCallError.invalidArgument(field: "hold", detail: "Only iOS holds a secret.")
      }
      // The system's panel belongs to no window, and a window with a sheet open could not present.
      return try await session.authenticate(context: call, args: args)
    #else
      var access: ExactSecretPrompt?
      var pending: Hold?
      let prompt = args.secret.map { name in
        ExactLocalAuthSession.Prompt { [self] in
          let request = try context.beginSecret(name, hold: hold, for: call)
          // A hold prompt leaves the single unlock for a write, and the current hold until
          // this one replaces it.
          if hold {
            let scene = try context.windowScene(call)
            guard
              scene.activationState == .foregroundActive
                || scene.activationState == .foregroundInactive
            else { throw ModuleCallError.busy(resource: "prompt") }
            pending = Hold(scene) { [weak self] scene in self?.cover(scene) }
          } else {
            waiting.removeValue(forKey: name)?()
          }
          access = request
          return request.control
        }
      }
      var delivered = false
      defer {
        if !delivered {
          pending?.stop()
          prompt?.context.invalidate()
        }
      }
      let result: LocalAuthResult = try await context.present(call) { [session] _, reply in
        let task = Task {
          do {
            reply.send(try await session.authenticate(context: call, args: args, prompt: prompt))
          } catch {
            reply.fail(error)
          }
        }
        return { task.cancel() }
      }
      // present checks that the requesting screen still owns the answer.
      if let name = args.secret, let access, let prompt, result.status == .authenticated {
        guard pending?.ended != true, access.set(prompt.context) else {
          return LocalAuthResult(status: .failed)
        }
        delivered = true
        if let pending {
          held.updateValue(pending, forKey: name)?.stop()
          pending.revoke = { _ = access.set(nil) }
          return result
        }
        let expiry = Task { [weak self] in
          try await Task.sleep(for: .seconds(10))
          guard !Task.isCancelled else { return }
          self?.waiting.removeValue(forKey: name)?()
        }
        waiting[name] = {
          expiry.cancel()
          _ = access.set(nil)
        }
      }
      return result
    #endif
  }

  #if os(iOS)
    /// Covers the scene from background entry until it is active again, so the app switcher's
    /// picture, which iOS takes after background entry, shows no held value.
    private func cover(_ scene: UIWindowScene) {
      let id = ObjectIdentifier(scene)
      guard covers[id] == nil else { return }
      covers[id] = Cover(scene) { [weak self] in
        self?.covers.removeValue(forKey: id)
      }
    }

    @MainActor private final class Cover {
      private var views: [UIView] = []
      private var observer: NSObjectProtocol?

      init(_ scene: UIWindowScene, removed: @escaping @MainActor () -> Void) {
        for window in scene.windows where !window.isHidden {
          let view = UIView(frame: window.bounds)
          view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
          view.backgroundColor = .systemBackground
          view.isUserInteractionEnabled = false
          window.addSubview(view)
          views.append(view)
        }
        observer = NotificationCenter.default.addObserver(
          forName: UIScene.didActivateNotification, object: scene, queue: .main
        ) { [weak self] _ in
          MainActor.assumeIsolated {
            self?.remove()
            removed()
          }
        }
      }

      func remove() {
        for view in views { view.removeFromSuperview() }
        views.removeAll()
        observer.map(NotificationCenter.default.removeObserver)
        observer = nil
      }
    }

    /// Start observing before evaluation so a late answer cannot restore a hold after the
    /// scene entered the background. The system prompt itself can make the scene inactive.
    @MainActor private final class Hold {
      private var observers: [NSObjectProtocol] = []
      var ended: Bool { observers.isEmpty }
      var revoke: (() -> Void)?

      /// `cover` runs for a live hold as the scene enters the background. Its observer has no
      /// queue, so it runs before the notification returns and iOS takes the picture.
      init(_ scene: UIWindowScene, cover: @escaping @MainActor (UIWindowScene) -> Void) {
        let center = NotificationCenter.default
        observers = [
          center.addObserver(
            forName: UIScene.didEnterBackgroundNotification, object: scene, queue: nil
          ) { [weak self, weak scene] _ in
            MainActor.assumeIsolated {
              guard let self else { return }
              if self.revoke != nil, let scene { cover(scene) }
              self.end()
            }
          },
          center.addObserver(
            forName: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil,
            queue: .main
          ) { [weak self] _ in MainActor.assumeIsolated { self?.end() } },
        ]
      }

      func end() {
        revoke?()
        stop()
      }

      func stop() {
        revoke = nil
        observers.forEach(NotificationCenter.default.removeObserver)
        observers.removeAll()
      }
    }
  #endif

  override func destroy() {
    session.close()
    #if os(iOS)
      for end in waiting.values { end() }
      waiting.removeAll()
      for hold in held.values { hold.end() }
      held.removeAll()
      for cover in covers.values { cover.remove() }
      covers.removeAll()
    #endif
  }
}
