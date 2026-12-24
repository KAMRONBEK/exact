import ActivityKit
import ExactMedia
import Foundation

@MainActor func beginRecording() async throws {
  try await RecordingControl.current().start {
    let activity = try Activity.request(
      attributes: RecordingAttributes(),
      content: ActivityContent(state: .init(started: Date()), staleDate: nil))
    return { await activity.end(nil, dismissalPolicy: .immediate) }
  }
}
