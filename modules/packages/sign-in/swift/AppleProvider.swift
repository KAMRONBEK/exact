import ExactAppModules
import ExactModules
import Foundation
import Security

final class ExactSignInModule: SignInBase {
  private let session = ExactSignInSession(appleClientId: Bundle.main.bundleIdentifier ?? "")

  override func destroy() {
    session.teardownInternal()
    super.destroy()
  }

  private func requireEntitlement() throws {
    #if os(macOS)
      let key = "com.apple.developer.applesignin" as CFString
      let values = SecTaskCreateFromSelf(nil).flatMap {
        SecTaskCopyValueForEntitlement($0, key, nil)
      }
      guard (values as? [String])?.contains("Default") == true else {
        throw ModuleCallError.custom(
          code: "MissingEntitlement", message: "Sign the app with Sign in with Apple enabled.")
      }
    #endif
  }

  func signInWithApple(
    context call: CallContext, args: ExactSignIn_SignInWithAppleArgs
  ) async throws -> SignInCredential {
    try requireEntitlement()
    #if os(watchOS)
      return try await session.signInWithApple(context: call, args: args)
    #else
      var task: Task<Void, Never>?
      return try await context.present(
        call, waitForDismissal: { await task?.value },
        start: {
          presenter, reply in
          #if os(macOS)
            let window = presenter
          #else
            guard let window = presenter.viewIfLoaded?.window else {
              throw ModuleCallError.cancelled(requestId: call.requestId)
            }
          #endif
          task = Task { [session] in
            do {
              reply.send(
                try await session.signInWithApple(context: call, args: args, window: window))
            } catch {
              reply.fail(error)
            }
          }
          return { task?.cancel() }
        })
    #endif
  }

  func getAppleCredentialState(
    context call: CallContext, args: ExactSignIn_GetAppleCredentialStateArgs
  ) async throws -> AppleCredentialState {
    try requireEntitlement()
    return try await session.getAppleCredentialState(context: call, args: args)
  }
}
