import AVFoundation
import ActivityKit
import ExactMedia
import ExactModules
import UIKit

@MainActor func beginRecording() async throws {
  let control = RecordingControl.current()
  do {
    try await control.start {
      let activity = try showRecording(started: Date())
      return { await activity.end(nil, dismissalPolicy: .immediate) }
    }
  } catch ModuleCallError.grantDenied {
    return try helpWithMicrophone(UIApplication.shared.applicationState)
  }
  control.wantsMicrophone = false
  await endMicrophoneHelp()
}

/// iOS shows no microphone prompt for a control, so the app asks: now, or when the person opens it.
@MainActor func helpWithMicrophone(_ state: UIApplication.State) throws {
  RecordingControl.current().wantsMicrophone = true
  if state == .background {
    if microphoneHelp.isEmpty { _ = try showRecording(started: nil) }
    return
  }
  // Control Center covers an app that stays in the foreground.
  let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
  if let screen = scene?.keyWindow?.rootViewController { askForMicrophone(screen) }
}

private func showRecording(started: Date?) throws -> Activity<RecordingAttributes> {
  try Activity.request(
    attributes: RecordingAttributes(),
    content: ActivityContent(state: .init(started: started), staleDate: nil))
}

private var microphoneHelp: [Activity<RecordingAttributes>] {
  Activity<RecordingAttributes>.activities.filter {
    $0.activityState == .active && $0.content.state.started == nil
  }
}

private func endMicrophoneHelp() async {
  for activity in microphoneHelp { await activity.end(nil, dismissalPolicy: .immediate) }
}

/// Asks for the microphone after a press that lacked it.
@MainActor func askForMicrophone(_ screen: UIViewController) {
  let control = RecordingControl.current()
  // The activity remains when iOS has ended the app since the press.
  var wanted: Bool { control.wantsMicrophone || !microphoneHelp.isEmpty }
  guard wanted else { return }
  Task {
    if UIApplication.shared.applicationState != .active {
      let center = NotificationCenter.default
      for await _ in center.notifications(named: UIApplication.didBecomeActiveNotification) {
        break
      }
    }
    // Another press, or opening the app, can wait here too.
    guard wanted else { return }
    control.wantsMicrophone = false
    await endMicrophoneHelp()
    await requestMicrophone(on: screen)
  }
}

@MainActor private func requestMicrophone(on screen: UIViewController) async {
  // iOS asks once. After an earlier refusal only Settings can allow it.
  let refused = AVAudioApplication.shared.recordPermission == .denied
  guard await !AVAudioApplication.requestRecordPermission(), refused else { return }
  var top = screen
  while let next = top.presentedViewController { top = next }
  let alert = UIAlertController(
    title: "Microphone Access Is Off",
    message: Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") as? String,
    preferredStyle: .alert)
  alert.addAction(UIAlertAction(title: "Not Now", style: .cancel))
  alert.addAction(
    UIAlertAction(title: "Settings", style: .default) { _ in
      guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
      UIApplication.shared.open(url)
    })
  top.present(alert, animated: true)
}
