@_spi(Recorder) import ExactAppModules
import ExactModules

#if !os(watchOS)
  @_spi(Recorder) extension ExactMediaSession: ExactTemporaryFiles {}
#endif

class RecordingProvider: ExactModule {
  func onControlStart(_ observe: @escaping () -> Void) {}

  let session = ExactMediaSession()
  var sessionId: UInt64?
  var starting: Task<Void, Error>?

  var busy: Bool { starting != nil || session.recording }

  override func destroy() {
    starting?.cancel()
    if let sessionId {
      Task { [session] in await session.destroy(sessionId: sessionId) }
    }
  }
}
