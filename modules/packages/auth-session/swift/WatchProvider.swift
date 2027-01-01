#if os(watchOS)
  import ExactAppModules
  import ExactModules

  final class ExactAuthSessionModule: ExactModule {
    private let session = ExactAuthSessionSlice(allowedCallbacks: watchCallbacks)

    func openAuthSession(
      context call: CallContext, args: ExactAuthSession_OpenAuthSessionArgs
    ) async throws -> AuthResult {
      try await session.openAuthSession(context: call, args: args)
    }

    override func destroy() {
      Task { [session] in await session.destroy(sessionId: 0) }
    }
  }
#endif
