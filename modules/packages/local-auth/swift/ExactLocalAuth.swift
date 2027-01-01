// Native Apple (iOS/macOS) session adapter for `@exact/local-auth`
// (LLP 1209.003 D1 row 4, LLP 1172.008 E2/E3/E7/E12).
// Conforms directly to generated `ExactLocalAuthCoreSlice`, wraps `LAContext` per session
// with zero cached unlock across sessions (P12), and guarantees `context.invalidate()` in
// `destroy(sessionId:)`, `deinit` and when the calling task is cancelled.

import ExactModules
import Foundation
import Security
import os

#if canImport(LocalAuthentication)
  import LocalAuthentication
#endif

/// Session-scoped Apple LocalAuthentication adapter conforming to `ExactLocalAuthCoreSlice`.
public final class ExactLocalAuthSession: ExactLocalAuthCoreSlice, Sendable {
  public let packageId: String = "@exact/local-auth"
  public let sliceName: String = "core"

  @MainActor
  final class Prompt {
    let begin: () throws -> SecAccessControl
    let context = LAContext()

    init(_ begin: @escaping () throws -> SecAccessControl) { self.begin = begin }
  }

  #if canImport(LocalAuthentication) && !os(tvOS)
    private struct ContextBox: @unchecked Sendable {
      let context: LAContext
    }

    /// Evaluate the requested access control or the device owner policy.
    typealias Evaluation =
      @MainActor @Sendable (LAContext, SecAccessControl?, String) async throws -> Bool

    private let evaluation: Evaluation
  #endif

  private struct State: Sendable {
    var destroyed: Bool = false
    var inFlight: Bool = false
    #if canImport(LocalAuthentication) && !os(tvOS)
      var activeContext: ContextBox?
    #endif
  }

  private let lock: OSAllocatedUnfairLock<State>
  private let sessionId: UInt64?

  public init(sessionId: UInt64? = nil) {
    self.lock = OSAllocatedUnfairLock(initialState: State())
    self.sessionId = sessionId
    #if canImport(LocalAuthentication) && !os(tvOS)
      self.evaluation = { context, control, reason in
        if let control {
          return try await context.evaluateAccessControl(
            control, operation: .useItem, localizedReason: reason)
        }
        return try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
      }
    #endif
  }

  #if canImport(LocalAuthentication) && !os(tvOS)
    /// A session whose prompts run `evaluation` in place of LocalAuthentication's.
    init(sessionId: UInt64? = nil, evaluation: @escaping Evaluation) {
      self.lock = OSAllocatedUnfairLock(initialState: State())
      self.sessionId = sessionId
      self.evaluation = evaluation
    }
  #endif

  deinit {
    invalidateAllInternal()
  }

  public func canAuthenticate(
    context _: CallContext,
    args: ExactLocalAuth_CanAuthenticateArgs
  ) async throws -> LocalAuthCapabilities {
    try ensureAlive()
    try args.validate()
    #if os(tvOS)
      throw ModuleCallError.declaredRefusal(
        reason: "tvOS has no local biometric authentication."
      )
    #elseif canImport(LocalAuthentication)
      let ctx = LAContext()
      defer { ctx.invalidate() }
      #if os(watchOS)
        let biometry = BiometricStrength.none
      #else
        var bioError: NSError?
        let hasBiometry = ctx.canEvaluatePolicy(
          .deviceOwnerAuthenticationWithBiometrics,
          error: &bioError
        )
        let biometry: BiometricStrength =
          hasBiometry && ctx.biometryType != .none ? .strongClass3 : .none
      #endif
      var passcodeError: NSError?
      return LocalAuthCapabilities(
        available: ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &passcodeError),
        biometry: biometry
      )
    #else
      return LocalAuthCapabilities(available: false, biometry: .none)
    #endif
  }

  @MainActor
  public func authenticate(
    context: CallContext,
    args: ExactLocalAuth_AuthenticateArgs
  ) async throws -> LocalAuthResult {
    try await authenticate(context: context, args: args, prompt: nil)
  }

  @MainActor
  func authenticate(
    context: CallContext, args: ExactLocalAuth_AuthenticateArgs, prompt: Prompt?
  ) async throws -> LocalAuthResult {
    try ensureAlive()
    try args.validate()
    guard context.foreground else {
      throw ModuleCallError.custom(
        code: "FOREGROUND_REQUIRED",
        message: "authenticate requires foreground session state"
      )
    }
    guard context.userActivation || context.origin == .userGesture else {
      throw ModuleCallError.custom(
        code: "USER_ACTIVATION_REQUIRED",
        message: "authenticate requires user activation"
      )
    }
    guard !args.reason.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
      throw ModuleCallError.invalidArgument(
        field: "reason",
        detail: "localized reason must be non-empty"
      )
    }

    #if os(tvOS)
      throw ModuleCallError.declaredRefusal(
        reason: "tvOS has no local biometric authentication."
      )
    #elseif canImport(LocalAuthentication)
      guard (args.secret == nil) == (prompt == nil) else {
        throw ModuleCallError.invalidArgument(
          field: "secret", detail: "Name a protected secret.keep grant on iOS or omit secret.")
      }
      let laContext = prompt?.context ?? LAContext()
      #if !os(watchOS)
        laContext.touchIDAuthenticationAllowableReuseDuration = 0
      #endif
      let contextBox = ContextBox(context: laContext)
      try lock.withLock { st in
        if st.destroyed {
          contextBox.context.invalidate()
          throw ModuleCallError.custom(
            code: "SESSION_DESTROYED",
            message: "@exact/local-auth session is destroyed"
          )
        }
        if st.inFlight {
          contextBox.context.invalidate()
          throw ModuleCallError.busy(resource: "prompt")
        }
        st.inFlight = true
        st.activeContext = contextBox
      }

      var evaluated = false
      defer {
        lock.withLock { st in
          st.inFlight = false
          st.activeContext = nil
        }
        if !evaluated { laContext.invalidate() }
      }

      do {
        // Only a prompt that has the screen and passed validation may revoke an unlock.
        if Task.isCancelled {
          throw ModuleCallError.custom(code: "UserCancelled", message: "authentication cancelled")
        }
        let control = try prompt?.begin()
        let evaluate = evaluation
        // With Swift 6.4.4 the inferred overload aborts on return from evaluation on iOS 26.5.
        let passed = try await withTaskCancellationHandler(
          operation: { try await evaluate(contextBox.context, control, args.reason) },
          onCancel: { contextBox.context.invalidate() },
          isolation: MainActor.shared)
        if prompt != nil && passed {
          laContext.interactionNotAllowed = true
          evaluated = true
        }
        // An evaluation that succeeded as `destroy()` ran or its task was cancelled cannot be
        // retracted by `invalidate()`; the caller is answered as destroyed or cancelled.
        try ensureAlive()
        if Task.isCancelled {
          throw ModuleCallError.custom(code: "UserCancelled", message: "authentication cancelled")
        }
        return LocalAuthResult(status: passed ? .authenticated : .failed)
      } catch let error as LAError {
        // Check session liveness first so `destroy()` reports SESSION_DESTROYED rather than
        // misreporting an invalidated context as UserCancelled or LocalAuthFailed.
        try ensureAlive()
        // A context invalidated before its evaluation began ends as `invalidContext`.
        if Task.isCancelled {
          throw ModuleCallError.custom(code: "UserCancelled", message: "authentication cancelled")
        }
        return LocalAuthResult(status: Self.status(error.code))
      }
    #else
      throw ModuleCallError.declaredRefusal(
        reason: "LocalAuthentication is unavailable on this platform"
      )
    #endif
  }

  #if canImport(LocalAuthentication) && !os(tvOS)
    /// The system does not say whether biometry or the passcode succeeded, so no result has a method.
    static func status(_ code: LAError.Code) -> LocalAuthStatus {
      switch code {
      case .userCancel, .appCancel, .systemCancel: .cancelled
      #if !os(watchOS)
        case .biometryLockout: .lockedOut
        case .biometryNotAvailable, .biometryNotEnrolled: .unavailable
      #endif
      case .passcodeNotSet, .notInteractive: .unavailable
      default: .failed
      }
    }
  #endif

  func close() { invalidateAllInternal() }

  public func destroy(sessionId: UInt64) async {
    if let ownId = self.sessionId, ownId != sessionId {
      return
    }
    invalidateAllInternal()
  }

  private func invalidateAllInternal() {
    #if canImport(LocalAuthentication) && !os(tvOS)
      let ctx = lock.withLock { st -> ContextBox? in
        st.destroyed = true
        st.inFlight = false
        let existing = st.activeContext
        st.activeContext = nil
        return existing
      }
      ctx?.context.invalidate()
    #else
      lock.withLock { st in
        st.destroyed = true
        st.inFlight = false
      }
    #endif
  }

  private func ensureAlive() throws {
    let destroyed = lock.withLock { $0.destroyed }
    if destroyed {
      throw ModuleCallError.custom(
        code: "SESSION_DESTROYED",
        message: "@exact/local-auth session is destroyed"
      )
    }
  }
}
