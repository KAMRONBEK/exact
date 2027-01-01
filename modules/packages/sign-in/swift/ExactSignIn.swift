// Native Apple (iOS/macOS/tvOS) session adapter for `@exact/sign-in` (`apple` slice)
// (LLP 1209.003 D1 row 3, LLP 1172.008 E2/E3/E7/E12).
// Conforms directly to generated `ExactSignInAppleSlice`, wraps `ASAuthorizationAppleIDProvider`
// / `ASAuthorizationController` with strong coordinator retention, once-only continuation
// lifecycle, CryptoKit SHA-256 nonce binding, and links zero Google code (P9).

import CryptoKit
import ExactModules
import Foundation
import Security
import os

#if canImport(AuthenticationServices)
  import AuthenticationServices
#endif

/// Session-scoped Apple Sign-In adapter conforming to generated `ExactSignInAppleSlice` (P12).
public final class ExactSignInSession: ExactSignInAppleSlice, Sendable {
  public let packageId: String = "@exact/sign-in"
  public let sliceName: String = "apple"

  #if canImport(AuthenticationServices)
    @MainActor var makeController: ([ASAuthorizationRequest]) -> ASAuthorizationController = {
      ASAuthorizationController(authorizationRequests: $0)
    }
  #endif

  private struct State: Sendable {
    var destroyed: Bool = false
    var inFlight: Bool = false
    var revokedUsers: Set<String> = []
    #if canImport(AuthenticationServices)
      var activeCoordinator: AppleAuthCoordinator?
    #endif
  }

  private let lock: OSAllocatedUnfairLock<State>
  private let sessionId: UInt64?
  private let appleClientId: String
  private let anchorProvider: (@MainActor @Sendable () -> AnyObject?)?

  public init(
    sessionId: UInt64? = nil,
    appleClientId: String,
    anchorProvider: (@MainActor @Sendable () -> AnyObject?)? = nil
  ) {
    self.lock = OSAllocatedUnfairLock(initialState: State())
    self.sessionId = sessionId
    self.appleClientId = appleClientId
    self.anchorProvider = anchorProvider
  }

  deinit {
    teardownInternal()
  }

  /// Lowercase hex SHA-256 digest matching Apple's `ASAuthorizationAppleIDRequest.nonce`.
  public static func hashNonceSha256Hex(_ rawNonce: String) throws -> String {
    let bytes = Array(rawNonce.utf8)
    guard (16...256).contains(bytes.count) else {
      throw ModuleCallError.invalidArgument(
        field: "nonce",
        detail: "nonce must be 16..=256 bytes"
      )
    }
    let digest = SHA256.hash(data: Data(bytes))
    return digest.map { String(format: "%02x", $0) }.joined()
  }

  /// Verifies that the decoded JWT payload `nonce` claim matches `expectedHashedNonce`.
  public static func verifyJwtNonce(identityToken: String, expectedHashedNonce: String) throws {
    let parts = identityToken.split(separator: ".", omittingEmptySubsequences: false)
    guard parts.count == 3, !parts[0].isEmpty, !parts[1].isEmpty, !parts[2].isEmpty else {
      throw ModuleCallError.custom(
        code: "InvalidCredential",
        message: "Apple identity token is not a valid compact JWT"
      )
    }
    var base64 = String(parts[1])
      .replacingOccurrences(of: "-", with: "+")
      .replacingOccurrences(of: "_", with: "/")
    let rem = base64.count % 4
    if rem > 0 {
      base64 += String(repeating: "=", count: 4 - rem)
    }
    guard let payloadData = Data(base64Encoded: base64),
      let json = try? JSONSerialization.jsonObject(with: payloadData) as? [String: Any],
      let tokenNonce = json["nonce"] as? String,
      constantTimeEqual(tokenNonce, expectedHashedNonce)
    else {
      throw ModuleCallError.custom(
        code: "NonceMismatch",
        message: "Apple identity token nonce claim mismatch"
      )
    }
  }

  private static func constantTimeEqual(_ lhs: String, _ rhs: String) -> Bool {
    let a = Array(lhs.utf8)
    let b = Array(rhs.utf8)
    guard a.count == b.count else { return false }
    var diff: UInt8 = 0
    for i in 0..<a.count {
      diff |= a[i] ^ b[i]
    }
    return diff == 0
  }

  static func credential(
    user: String, token: Data?, code: Data?, email: String? = nil,
    fullName: PersonNameComponents? = nil
  ) throws -> SignInCredential {
    guard !user.isEmpty, let token, let identity = String(data: token, encoding: .utf8),
      !identity.isEmpty, let code, let authorization = String(data: code, encoding: .utf8),
      !authorization.isEmpty
    else {
      throw ModuleCallError.custom(
        code: "InvalidCredential", message: "Apple returned an incomplete credential.")
    }
    let name = fullName.map {
      PersonNameComponentsFormatter.localizedString(from: $0, style: .default)
    }
    return SignInCredential(
      provider: .apple, identityToken: identity, userId: user, authorizationCode: authorization,
      email: email, fullName: name?.isEmpty == false ? name : nil)
  }

  #if canImport(AuthenticationServices)
    static func failure(_ error: Error, _ requestId: UInt64) -> ModuleCallError {
      let reason = error as NSError
      if reason.domain == NSOSStatusErrorDomain && reason.code == Int(errSecMissingEntitlement) {
        return .custom(
          code: "MissingEntitlement", message: "Sign the app with Sign in with Apple enabled.")
      }
      if let error = error as? ASAuthorizationError {
        switch error.code {
        case .canceled: return .cancelled(requestId: requestId)
        case .notHandled:
          return .custom(
            code: "AccountUnavailable", message: "Check the Apple Account on this device.")
        default: break
        }
      }
      return .custom(code: "SignInFailed", message: "Apple could not complete sign-in.")
    }
  #endif

  @MainActor
  public func signInWithApple(
    context: CallContext,
    args: ExactSignIn_SignInWithAppleArgs
  ) async throws -> SignInCredential {
    try await signInWithApple(context: context, args: args, window: anchorProvider?())
  }

  @MainActor
  func signInWithApple(
    context: CallContext, args: ExactSignIn_SignInWithAppleArgs, window: AnyObject?
  ) async throws -> SignInCredential {
    try ensureAlive()
    try args.validate()
    guard context.foreground else {
      throw ModuleCallError.custom(
        code: "FOREGROUND_REQUIRED",
        message: "signInWithApple requires foreground state"
      )
    }
    guard context.userActivation || context.origin == .userGesture else {
      throw ModuleCallError.custom(
        code: "USER_ACTIVATION_REQUIRED",
        message: "signInWithApple requires user activation"
      )
    }
    guard !appleClientId.isEmpty else {
      throw ModuleCallError.grantDenied(capability: "signin.apple")
    }
    let hashedNonce = try Self.hashNonceSha256Hex(args.nonce)

    #if canImport(AuthenticationServices)
      try lock.withLock { st in
        if st.destroyed {
          throw ModuleCallError.custom(
            code: "SESSION_DESTROYED",
            message: "@exact/sign-in session is destroyed"
          )
        }
        if st.inFlight {
          throw ModuleCallError.busy(resource: "apple-sheet")
        }
        st.inFlight = true
      }

      defer {
        lock.withLock { st in
          st.inFlight = false
          st.activeCoordinator = nil
        }
      }

      let provider = ASAuthorizationAppleIDProvider()
      let request = provider.createRequest()
      request.requestedScopes = [.fullName, .email]
      request.nonce = hashedNonce

      let requestId = context.requestId
      let credential: SignInCredential = try await withTaskCancellationHandler {
        try await withCheckedThrowingContinuation { continuation in
          let controller = makeController([request])
          let coordinator = AppleAuthCoordinator(requestId, controller, continuation)
          controller.delegate = coordinator
          #if os(iOS) || os(macOS)
            if let anchor = window as? ASPresentationAnchor {
              coordinator.presentationAnchor = anchor
              controller.presentationContextProvider = coordinator
            }
          #endif
          let start = lock.withLock { st in
            guard !st.destroyed else { return false }
            st.activeCoordinator = coordinator
            return true
          }
          guard start, !Task.isCancelled else {
            coordinator.finish(.failure(ModuleCallError.cancelled(requestId: requestId)))
            return
          }
          controller.performRequests()
        }
      } onCancel: {
        let active = self.lock.withLock { $0.activeCoordinator }
        Task { @MainActor in active?.cancel() }
      }

      try ensureAlive()
      if Task.isCancelled {
        throw ModuleCallError.cancelled(requestId: requestId)
      }
      try Self.verifyJwtNonce(
        identityToken: credential.identityToken,
        expectedHashedNonce: hashedNonce
      )
      lock.withLock { st in
        _ = st.revokedUsers.remove(credential.userId)
      }
      return credential
    #else
      _ = hashedNonce
      throw ModuleCallError.declaredRefusal(
        reason: "AuthenticationServices is unavailable on this platform"
      )
    #endif
  }

  public func getAppleCredentialState(
    context _: CallContext,
    args: ExactSignIn_GetAppleCredentialStateArgs
  ) async throws -> AppleCredentialState {
    try ensureAlive()
    try args.validate()
    let fenced = lock.withLock { $0.revokedUsers.contains(args.userId) }
    if fenced {
      return .revoked
    }
    #if canImport(AuthenticationServices)
      let provider = ASAuthorizationAppleIDProvider()
      let osState = try await provider.credentialState(forUserID: args.userId)
      switch osState {
      case .authorized:
        return .authorized
      case .revoked:
        return .revoked
      case .notFound:
        return .notFound
      case .transferred:
        return .transferred
      @unknown default:
        return .notFound
      }
    #else
      return .notFound
    #endif
  }

  public func revokeCredential(userId: String) {
    lock.withLock { st in
      _ = st.revokedUsers.insert(userId)
    }
  }

  public func destroy(sessionId: UInt64) async {
    if let ownId = self.sessionId, ownId != sessionId {
      return
    }
    teardownInternal()
  }

  func teardownInternal() {
    lock.withLock { st in
      st.destroyed = true
      st.revokedUsers.removeAll()
      #if canImport(AuthenticationServices)
        if let active = st.activeCoordinator {
          Task { @MainActor in active.cancel() }
        }
      #endif
    }
  }

  private func ensureAlive() throws {
    let destroyed = lock.withLock { $0.destroyed }
    if destroyed {
      throw ModuleCallError.custom(
        code: "SESSION_DESTROYED",
        message: "@exact/sign-in session is destroyed"
      )
    }
  }
}

#if canImport(AuthenticationServices)
  @MainActor
  private final class AppleAuthCoordinator: NSObject, ASAuthorizationControllerDelegate {
    private let requestId: UInt64
    private let controller: ASAuthorizationController
    private var continuation: CheckedContinuation<SignInCredential, Error>?
    private var cancelling = false
    #if os(iOS) || os(macOS)
      var presentationAnchor: ASPresentationAnchor?
    #endif

    init(
      _ id: UInt64, _ controller: ASAuthorizationController,
      _ continuation: CheckedContinuation<SignInCredential, Error>
    ) {
      requestId = id
      self.controller = controller
      self.continuation = continuation
    }

    func cancel() {
      guard continuation != nil, !cancelling else { return }
      cancelling = true
      #if !os(watchOS)
        if #available(iOS 16, macOS 13, tvOS 18, *) {
          controller.cancel()
        }
      #endif
    }

    // Only the delegate knows when the system has finished presenting.
    func finish(_ result: Result<SignInCredential, Error>) {
      let pending = continuation
      continuation = nil
      pending?.resume(
        with: cancelling ? .failure(ModuleCallError.cancelled(requestId: requestId)) : result)
    }

    func authorizationController(
      controller _: ASAuthorizationController,
      didCompleteWithAuthorization authorization: ASAuthorization
    ) {
      let credential = authorization.credential as? ASAuthorizationAppleIDCredential
      finish(
        Result {
          try ExactSignInSession.credential(
            user: credential?.user ?? "", token: credential?.identityToken,
            code: credential?.authorizationCode, email: credential?.email,
            fullName: credential?.fullName)
        })
    }

    func authorizationController(
      controller _: ASAuthorizationController,
      didCompleteWithError error: Error
    ) {
      finish(.failure(ExactSignInSession.failure(error, requestId)))
    }
  }

  #if os(iOS) || os(macOS)
    extension AppleAuthCoordinator: ASAuthorizationControllerPresentationContextProviding {
      func presentationAnchor(for _: ASAuthorizationController) -> ASPresentationAnchor {
        presentationAnchor ?? ASPresentationAnchor()
      }
    }
  #endif
#endif
