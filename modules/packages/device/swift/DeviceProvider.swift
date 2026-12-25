import ExactAppModules
import ExactModules

/// Answers an app's calls. The path monitor runs only while one of them needs it.
final class ExactDeviceModule: ExactModule {
  private var session: ExactDeviceSession?
  private var users = 0
  private var revision: Int64 = 0
  private var readers: [UInt64: AsyncStream<NetworkState>.Continuation] = [:]

  func getInfo(context _: CallContext, args _: ExactDevice_GetInfoArgs) async throws -> DeviceInfo {
    ExactDeviceSession.info()
  }

  func getNetwork(
    context call: CallContext, args: ExactDevice_GetNetworkArgs
  ) async throws -> NetworkState {
    let session = watch()
    defer { release() }
    return try await session.getNetwork(context: call, args: args)
  }

  func networkChanges(context _: CallContext) -> AsyncStream<NetworkState> {
    let pair = AsyncStream<NetworkState>.makeStream(bufferingPolicy: .bufferingNewest(1))
    let session = watch()
    guard let id = try? session.subscribeNetworkChanges({ pair.continuation.yield($0) }) else {
      release()
      pair.continuation.finish()
      return pair.stream
    }
    readers[id] = pair.continuation
    pair.continuation.onTermination = { [weak self] _ in
      session.unsubscribeNetworkChanges(id: id)
      Task { @MainActor in
        self?.readers[id] = nil
        self?.release()
      }
    }
    return pair.stream
  }

  private func watch() -> ExactDeviceSession {
    users += 1
    if let session { return session }
    let started = ExactDeviceSession(sessionId: 0, revision: revision)
    session = started
    return started
  }

  private func release() {
    users -= 1
    guard users == 0, let session else { return }
    // A later reader may have missed a change, and its first value is a new one.
    revision = session.revision
    session.close()
    self.session = nil
  }

  override func destroy() {
    session?.close()
    for reader in readers.values { reader.finish() }
  }
}
