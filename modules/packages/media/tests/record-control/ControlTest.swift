import AVFoundation
import ActivityKit
import ExactAppModules
import ExactMedia
import ExactModules
import UIKit

extension AppDelegate {
  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    Task { await testControl() }
    return true
  }

  private func testControl() async {
    let granted = AVAudioApplication.shared.recordPermission == .granted
    var failures: [String] = []
    var step = "Launch"
    defer {
      let state = granted ? "granted" : "denied"
      let file = "control-\(state)-\(getpid()).json"
      try! JSONEncoder().encode(failures).write(
        to: URL.documentsDirectory.appendingPathComponent(file), options: .atomic)
    }
    func active() -> Bool {
      Activity<RecordingAttributes>.activities.contains { $0.activityState == .active }
    }
    func expect(_ message: @autoclosure () -> String, _ test: () -> Bool) async throws {
      let deadline = ContinuousClock.now + .seconds(4)
      while !test() {
        if ContinuousClock.now >= deadline {
          failures.append(message())
          return
        }
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    func refuse(_ error: ModuleCallError) async {
      do {
        _ = try await RecordAudio().perform()
        failures.append("Accepted instead of \(error)")
      } catch let actual {
        if actual as? ModuleCallError != error { failures.append("Unexpected refusal \(actual)") }
      }
    }
    do {
      try await expect("App inactive") { UIApplication.shared.applicationState == .active }
      guard granted else {
        guard
          let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene,
          let screen = scene.keyWindow?.rootViewController
        else { throw CocoaError(.featureUnsupported) }
        func expectSettings(_ label: String) async throws {
          try await expect("No way to Settings \(label)") {
            (screen.presentedViewController as? UIAlertController)?.actions.map(\.title)
              == ["Not Now", "Settings"]
          }
          screen.dismiss(animated: false)
          try await expect("Alert stayed \(label)") { screen.presentedViewController == nil }
        }
        _ = try await RecordAudio().perform()
        try await expectSettings("in the open app")
        if active() { failures.append("Activity over the open app") }
        for press in 1...2 {
          try helpWithMicrophone(.background)
          let shown = Activity<RecordingAttributes>.activities.map(\.content.state.started)
          if shown != [nil] { failures.append("Help after press \(press): \(shown)") }
        }
        scene.delegate?.sceneWillEnterForeground?(scene)
        try await expectSettings("after opening the app")
        if active() { failures.append("Help after opening the app") }
        scene.delegate?.sceneWillEnterForeground?(scene)
        try await Task.sleep(for: .milliseconds(500))
        if screen.presentedViewController != nil { failures.append("The app asked again") }
        return
      }
      UserDefaults.standard.set(true, forKey: "rejectStart")
      await refuse(.custom(code: "RecordStartFailed", message: "AVAudioRecorder failed to start"))
      UserDefaults.standard.removeObject(forKey: "rejectStart")
      try await expect("Activity after failed start") { !active() }

      let sdk = ExactSDKHost()
      let context = ExactModuleContext()
      let call = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: 1,
        origin: .userGesture, userActivation: true, foreground: true)
      sdk.begin(call) { true }
      sdk.bind(context, call, grants: ["media.microphone", "fs.read", "fs.write"])
      var provider = ExactMediaProvider().init(context: context)
      let args = Data("{}".utf8)
      var meter: Task<Data, Error>?
      var peak = -1.0
      defer {
        meter?.cancel()
        provider.destroy()
        context.close()
        sdk.close()
      }
      func collect() async throws -> (clip: RecordingOutput, path: String) {
        let data = try await ExactMediaInvoke(provider, "stopAudioRecording", call, args)
        let clip = try JSONDecoder().decode(RecordingOutput.self, from: data)
        guard let path = clip.path else { throw CocoaError(.fileNoSuchFile) }
        return (clip, path)
      }
      for capped in [false, true] {
        step = "Capped \(capped)"
        _ = try await RecordAudio().perform()
        try await expect("Missing activity") { active() }
        let audio = AVAudioSession.sharedInstance()
        if audio.category != .playAndRecord || !audio.categoryOptions.contains(.mixWithOthers) {
          failures.append("Mixing disabled")
        }
        await refuse(.busy(resource: "microphone"))
        if meter == nil {
          meter = Task {
            try await ExactMediaInvoke(provider, "audioLevel", call, args) { data in
              peak = try! JSONDecoder().decode(Double.self, from: data)
              return true
            }
          }
        }
        try await expect("No level with capped=\(capped), peak \(peak)") { abs(peak - 0.5) < 0.001 }
        if capped {
          NotificationCenter.default.post(name: .init("ReachLimit"), object: nil)
          try await expect("Activity after cutoff") { !active() }
          await refuse(.busy(resource: "microphone"))
        }
        let (clip, path) = try await collect()
        let bytes = try await context.readFile(path, for: call)
        if bytes.isEmpty || clip.durationMs != 1000 { failures.append("Invalid clip") }
        try await context.removeFile(path, for: call)
        try await expect("Activity after Stop") { !active() }
        try await expect("Level after Stop") { peak == 0 }
      }
      // The system can disconnect the window while a press records in the background.
      step = "Clip"
      _ = try await RecordAudio().perform()
      let (_, old) = try await collect()
      _ = try await RecordAudio().perform()
      step = "Window"
      provider.destroy()
      if (try? await context.readFile(old, for: call)) != nil {
        failures.append("Clip outlived its window")
      }
      provider = ExactMediaProvider().init(context: context)
      let (clip, path) = try await collect()
      if clip.durationMs != 1000 { failures.append("Invalid clip after reopening") }
      try await context.removeFile(path, for: call)
      try await expect("Activity after reopening") { !active() }
    } catch { failures.append("\(step): \(error)") }
  }
}
