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

struct RecordingActivity: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: RecordingAttributes.self) { context in
      HStack {
        Label("Recording", systemImage: "mic.fill")
        Spacer()
        Text(context.state.started, style: .timer).monospacedDigit().multilineTextAlignment(
          .trailing)
      }.padding()
    } dynamicIsland: { context in
      DynamicIsland {
        DynamicIslandExpandedRegion(.leading) { Label("Recording", systemImage: "mic.fill") }
        DynamicIslandExpandedRegion(.trailing) { Text(context.state.started, style: .timer) }
      } compactLeading: {
        Image(systemName: "mic.fill")
      } compactTrailing: {
        Text(context.state.started, style: .timer).monospacedDigit().frame(width: 52)
      } minimal: {
        Image(systemName: "mic.fill")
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
