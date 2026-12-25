import ActivityKit
import AppIntents
import Foundation

struct RecordingAttributes: ActivityAttributes {
  struct ContentState: Codable, Hashable {
    /// Without a date the activity says to open the app, which then asks for the microphone.
    let started: Date?
  }
}

struct RecordAudio: AudioRecordingIntent, LiveActivityIntent {
  static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed

  func perform() async throws -> some IntentResult {
    try await beginRecording()
    return .result()
  }
}
