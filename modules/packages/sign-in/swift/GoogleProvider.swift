import ExactAppModules
import ExactModules

#if os(watchOS)
  class GoogleSignInModule: ExactModule {
    private let session = ExactSignInGoogleSession(
      googleClientId: googleServerClient, iosClientId: googleIosClient)

    override func destroy() {
      Task { [session] in await session.destroy(sessionId: 0) }
    }

    func signInWithGoogle(
      context call: CallContext, args: ExactSignIn_SignInWithGoogleArgs
    ) async throws -> SignInCredential {
      try await session.signInWithGoogle(context: call, args: args)
    }
  }
#else
  #if os(macOS)
    import AppKit
  #else
    import UIKit
  #endif

  class GoogleSignInModule: ExactModule {
    private var active: Task<Void, Never>?
    private var destroyed = false

    override func destroy() {
      destroyed = true
      active?.cancel()
    }

    func signInWithGoogle(
      context call: CallContext, args: ExactSignIn_SignInWithGoogleArgs
    ) async throws -> SignInCredential {
      var task: Task<Void, Never>?
      return try await context.present(
        call, waitForDismissal: { await task?.value },
        start: {
          presenter, reply in
          guard !destroyed else { throw ModuleCallError.cancelled(requestId: call.requestId) }
          guard active == nil else { throw ModuleCallError.busy(resource: "google-sheet") }
          #if os(macOS)
            let window = presenter
          #else
            guard let window = presenter.viewIfLoaded?.window else {
              throw ModuleCallError.cancelled(requestId: call.requestId)
            }
          #endif
          let session = ExactSignInGoogleSession(
            sessionId: call.sessionId, googleClientId: googleServerClient,
            iosClientId: googleIosClient, anchorProvider: { window })
          let signIn = Task { [weak self] in
            defer { self?.active = nil }
            do {
              reply.send(try await session.signInWithGoogle(context: call, args: args))
            } catch let error as ModuleCallError {
              if case .cancelled = error {
                await Self.waitForDismissal(of: presenter)
              }
              reply.fail(error)
            } catch {
              reply.fail(
                ModuleCallError.custom(code: "SignInFailed", message: "Google sign-in failed."))
            }
          }
          task = signIn
          active = signIn
          return { signIn.cancel() }
        })
    }

    // Cancelling a web session reports no end of its dismissal, so read what the
    // window shows. A sheet that stays loses its hold on the window after the limit.
    private static func waitForDismissal(of presenter: ExactPresenter) async {
      // A sleep in the cancelled task would return at once.
      await Task {
        let limit = ContinuousClock.now + .seconds(3)
        while showsSheet(presenter), .now < limit {
          try? await Task.sleep(for: .milliseconds(50))
        }
      }.value
    }

    private static func showsSheet(_ presenter: ExactPresenter) -> Bool {
      #if os(macOS)
        // A closed window keeps its attached sheet.
        presenter.isVisible && presenter.attachedSheet != nil
      #else
        presenter.presentedViewController != nil
      #endif
    }
  }
#endif
