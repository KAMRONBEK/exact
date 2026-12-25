import AVFoundation
import UIKit

enum SceneNativeEvent { case play, pause, ended, mediaerror, timeupdate, durationchange }
struct ExactSceneVideoMedia { let flags, fit: UInt32, volume, rate, position: Float }
enum SceneTable: UInt32 { case videomedia }

@MainActor var applicationState = UIApplication.State.active
@MainActor private var source = ""

/// A scene with one video.
struct Snapshot {
  let raw: UnsafeRawPointer? = nil
  let media: ExactSceneVideoMedia
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneVideoMedia? { media }
  func name(_ id: UInt32) -> String { "" }
  func nativeTarget(_ id: UInt32) -> UInt32? { id }
}

func exact_snapshot_side_text(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ node: UInt64, _ count: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? { nil }
@MainActor func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String
{ source }

final class SessionView: UIView {
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var log: [String] = []

  func nativeInput(_ target: UInt32, _ event: SceneNativeEvent, request: UInt64, value: String) {
    precondition(value == source, "\(event) names \(value)")
    let seconds = Double(bitPattern: request)
    log.append(seconds == 0 ? "\(event)" : "\(event) \((seconds * 100).rounded() / 100)")
  }
}

@main
struct VideoReportsProbe {
  @MainActor static let session = SessionView()

  @MainActor static func run(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    while Date() < end {
      // A seek ends when the layer shows its frame.
      CATransaction.flush()
      RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
    }
  }

  @MainActor static func wait(_ what: String, _ ready: () -> Bool) {
    let deadline = Date(timeIntervalSinceNow: 15)
    while !ready() {
      guard Date() < deadline else { fatalError("\(what): \(session.log)") }
      run(0.02)
    }
  }

  @MainActor static func expect(_ events: [String], _ what: String) {
    wait(what) { session.log.count >= events.count }
    run(0.4)
    precondition(session.log == events, "\(what): \(session.log)")
    session.log = []
  }

  @MainActor static func main() throws {
    let assets = Bundle.main.bundleURL.appendingPathComponent("assets")
    try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
    try Data(CLIP_BYTES).write(to: assets.appendingPathComponent("clip.mp4"))
    try Data("no film".utf8).write(to: assets.appendingPathComponent("broken.mp4"))
    let view = SceneVideoView(frame: CGRect(x: 0, y: 0, width: 64, height: 48))
    let window = UIWindow(frame: view.bounds)
    window.rootViewController = UIViewController()
    window.rootViewController!.view.addSubview(view)
    window.isHidden = false
    session.views[1] = view
    func author(paused: Bool, loop: Bool = false, position: Float = -1, _ name: String = "clip") {
      source = "assets/\(name).mp4"
      let flags: UInt32 = (paused ? 1 : 0) | (loop ? 2 : 0) | 4 | 16
      session.snapshot = Snapshot(
        media: ExactSceneVideoMedia(flags: flags, fit: 0, volume: 1, rate: 1, position: position))
      session.syncVideoFace(1)
    }
    func player() -> AVPlayer {
      (view.layer.sublayers!.lazy.compactMap { $0 as? AVPlayerLayer }.first)!.player!
    }
    // The person uses the system controls, which change the player itself.
    func scrub(_ seconds: Double) {
      let time = CMTime(seconds: seconds, preferredTimescale: 600)
      player().seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero)
    }

    author(paused: true)
    expect(["durationchange 8.0"], "a loaded video")
    author(paused: false)
    wait("no times of a playing video") { session.log.count > 3 }
    precondition(session.log[0] == "play", "\(session.log)")
    let times = session.log.dropFirst().compactMap { Double($0.split(separator: " ")[1]) }
    precondition(times == times.sorted() && times.last! < 2, "\(session.log)")
    player().pause()
    wait("no pause from the controls") { session.log.contains("pause") }
    let before = session.log.prefix { $0 != "pause" }
    precondition(before.last!.hasPrefix("timeupdate"), "\(session.log)")
    run(0.4)
    session.log = []
    author(paused: true)
    expect([], "the app heard of its own state")

    for _ in 0..<2 {
      view.seek(to: 2)
      expect(["timeupdate 2.0"], "a move of a paused video")
    }
    scrub(5)
    expect(["timeupdate 5.0"], "a move with the controls")
    author(paused: true, position: 7.7)
    expect(["timeupdate 7.7"], "a new currentTime")
    player().play()
    wait("no end") { session.log.contains("ended") }
    run(0.4)
    precondition(session.log.first == "play" && !session.log.contains("pause"), "\(session.log)")
    precondition(session.log.suffix(2) == ["timeupdate 8.0", "ended"], "\(session.log)")
    session.log = []

    // The app hides. Its video goes on when it shows, so that is no stop.
    author(paused: false, position: 1)
    author(paused: true, position: 1)
    author(paused: false, position: 1)
    wait("no second start") { session.log.last?.hasPrefix("timeupdate") == true }
    applicationState = .background
    player().pause()
    run(0.4)
    precondition(session.log.last != "pause", "leaving the app counted as a stop")
    session.log = []
    NotificationCenter.default.post(
      name: UIApplication.willEnterForegroundNotification, object: nil)
    applicationState = .active
    NotificationCenter.default.post(name: UIApplication.didBecomeActiveNotification, object: nil)
    wait("the video did not go on") { session.log.count > 2 }
    precondition(session.log.allSatisfy { $0.hasPrefix("timeupdate") }, "\(session.log)")
    // The controls own playback, and the video stays paused when the app shows.
    applicationState = .background
    player().pause()
    run(0.4)
    session.log = []
    applicationState = .active
    NotificationCenter.default.post(name: UIApplication.didBecomeActiveNotification, object: nil)
    expect(["pause"], "a stop that outlasted the hidden app")

    // A video that may play on in the background can only be stopped there.
    player().audiovisualBackgroundPlaybackPolicy = .continuesIfPossible
    player().play()
    wait("no start before the app hides") { session.log.contains("play") }
    applicationState = .background
    run(0.4)
    session.log = []
    player().pause()
    wait("no pause in the background") { session.log.contains("pause") }
    applicationState = .active

    // A looping video has no end. Another `loop` brings a new player, and the video goes on.
    author(paused: true, position: 1)
    run(0.4)
    session.log = []
    author(paused: false, position: 1)
    wait("the video did not start") { session.log.contains("play") }
    session.log = []
    author(paused: false, loop: true, position: 7.6)
    wait("no second pass") {
      session.log.contains { $0.hasPrefix("timeupdate 0") || $0.hasPrefix("timeupdate 1") }
    }
    precondition(session.log.allSatisfy { $0.hasPrefix("timeupdate") }, "\(session.log)")
    author(paused: true)
    wait("no pause with a new loop") { session.log.contains("pause") }
    run(0.4)
    session.log = []

    for (name, loop) in [("missing", false), ("broken", false), ("clip", false), ("broken", true)] {
      author(paused: true, loop: loop, name)
      expect([name == "clip" ? "durationchange 8.0" : "mediaerror"], "\(name) \(loop)")
    }
    // The node goes, and the view shows the same source for another one.
    author(paused: true)
    expect(["durationchange 8.0"], "a source after a broken one")
    view.resetRecycledVideo()
    author(paused: true)
    expect(["durationchange 8.0"], "a view for another node")
    print("video reports passed")
  }
}
