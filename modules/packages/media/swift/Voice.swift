import ExactModules

extension ExactMediaSession: ExactMediaAudioSlice {
  public func startAudioRecording(
    context _: CallContext,
    args: ExactMedia_StartAudioRecordingArgs
  ) async throws {
    try args.validate()
    try await startAudioRecording()
  }

  public func stopAudioRecording(
    context _: CallContext,
    args: ExactMedia_StopAudioRecordingArgs
  ) async throws -> RecordingOutput {
    try args.validate()
    return try await stopAudioRecording()
  }
}
