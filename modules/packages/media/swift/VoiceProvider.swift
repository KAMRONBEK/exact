@_spi(Recorder) import ExactAppModules
import ExactModules

/// The live level overrides these calls. A movie provider inherits them when the app links both.
typealias MovieBase = VoiceProvider

class VoiceProvider: RecordingProvider {
  func startAudioRecording(
    context call: CallContext, args: ExactMedia_StartAudioRecordingArgs
  ) async throws {
    guard !busy else { throw ModuleCallError.busy(resource: "microphone") }
    sessionId = call.sessionId
    let start = Task { [context, session] in
      guard try await context.request(.microphone, for: call) else {
        throw ModuleCallError.grantDenied(capability: "media.microphone")
      }
      try context.register(session, for: call)
      try await session.startAudioRecording(context: call, args: args)
    }
    starting = start
    defer { starting = nil }
    try await withTaskCancellationHandler {
      try await start.value
    } onCancel: {
      start.cancel()
    }
  }

  func stopAudioRecording(
    context call: CallContext, args: ExactMedia_StopAudioRecordingArgs
  ) async throws -> RecordingOutput {
    starting?.cancel()
    return try await session.stopAudioRecording(context: call, args: args)
  }
}
