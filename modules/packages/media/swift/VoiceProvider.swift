@_spi(Recorder) import ExactAppModules
import ExactModules

#if os(watchOS)
  import AVFAudio
#endif

/// The live level overrides these calls. A movie provider inherits them when the app links both.
typealias MovieBase = VoiceProvider

class VoiceProvider: RecordingProvider {
  func startAudioRecording(
    context call: CallContext, args: ExactMedia_StartAudioRecordingArgs
  ) async throws {
    guard !busy else { throw ModuleCallError.busy(resource: "microphone") }
    sessionId = call.sessionId
    let start = Task { [context, session] in
      #if os(watchOS)
        let allowed = await AVAudioApplication.requestRecordPermission()
      #else
        let allowed = try await context.request(.microphone, for: call)
      #endif
      guard allowed else {
        throw ModuleCallError.permissionDenied(detail: "Allow microphone access to record.")
      }
      #if !os(watchOS)
        try context.register(session, for: call)
      #endif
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
