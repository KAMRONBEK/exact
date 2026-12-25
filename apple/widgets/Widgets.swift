import ActivityKit
import SwiftUI
import WidgetKit

// Only the containing app may own the microphone.
func beginRecording() async throws {
  throw CocoaError(.featureUnsupported)
}

struct RecordingButton: ControlWidget {
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: recordingKind) {
      ControlWidgetButton(action: RecordAudio()) {
        Label(RecordAudio.title, systemImage: recordingSymbol)
      }
    }.displayName(RecordAudio.title)
  }
}

private func microphone(_ started: Date?) -> String {
  started == nil ? "mic.slash.fill" : "mic.fill"
}

private struct RecordingLabel: View {
  let started: Date?
  var body: some View {
    Label(
      started == nil ? "Open the app to allow the microphone" : "Recording",
      systemImage: microphone(started))
  }
}

private struct RecordingTime: View {
  let started: Date?
  var body: some View {
    if let started { Text(started, style: .timer).monospacedDigit() }
  }
}

struct RecordingActivity: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: RecordingAttributes.self) { context in
      HStack {
        RecordingLabel(started: context.state.started)
        Spacer()
        RecordingTime(started: context.state.started).multilineTextAlignment(.trailing)
      }.padding()
    } dynamicIsland: { context in
      DynamicIsland {
        DynamicIslandExpandedRegion(.leading) { RecordingLabel(started: context.state.started) }
        DynamicIslandExpandedRegion(.trailing) { RecordingTime(started: context.state.started) }
      } compactLeading: {
        Image(systemName: microphone(context.state.started))
      } compactTrailing: {
        RecordingTime(started: context.state.started).frame(width: 52)
      } minimal: {
        Image(systemName: microphone(context.state.started))
      }
    }
  }
}

@main struct ExactWidgets: WidgetBundle {
  var body: some Widget {
    RecordingActivity()
    RecordingButton()
  }
}
