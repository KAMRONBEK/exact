import ActivityKit
import AppIntents
import Foundation

struct RecordingAttributes: ActivityAttributes {
  struct ContentState: Codable, Hashable {
    let started: Date
  }
}

struct RecordAudio: AudioRecordingIntent, LiveActivityIntent {
  static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed

  func perform() async throws -> some IntentResult {
    try await beginRecording()
    return .result()
  }
}
