import AVFoundation
@_spi(Recorder) import ExactAppModules
import ExactModules
import UIKit
import os

@_spi(Recorder) extension ExactMediaSession: ExactTemporaryFiles {}

// The control may run before the first scene connects. Keep its one uncollected
// take on the delegate until the app's single recording provider takes over.
@MainActor public final class RecordingControl {
  public typealias End = @Sendable () async -> Void
  // Only the association key is static. The app delegate owns the recording session.
  private static let key = NSObject()
  private let audio = ControlAudio()
  private lazy var sessions = ExactMediaAudioSessions(activation: audio)
  fileprivate lazy var session = ExactMediaSession(audioSessions: sessions)
  fileprivate var startMeter: (() -> Void)?
  private var retiring = 0
  /// A press lacked the microphone. The app asks the next time that it is active.
  public var wantsMicrophone = false
  fileprivate var collecting = false
  // A press owns its take until Stop collects it. The window's end must not discard it.
  fileprivate var pressed = false
  fileprivate var starting: Task<Void, Error>?

  public static func current() -> RecordingControl {
    let delegate = UIApplication.shared.delegate!
    let address = Unmanaged.passUnretained(key).toOpaque()
    if let current = objc_getAssociatedObject(delegate, address) as? RecordingControl {
      return current
    }
    let owner = RecordingControl()
    objc_setAssociatedObject(delegate, address, owner, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return owner
  }

  fileprivate var busy: Bool { retiring > 0 || collecting || starting != nil || session.recording }

  public func start(activity: () throws -> End) async throws {
    guard !busy else { throw ModuleCallError.busy(resource: "microphone") }
    guard AVAudioApplication.shared.recordPermission == .granted else {
      throw ModuleCallError.grantDenied(capability: "media.microphone")
    }
    try Task.checkCancellation()
    let end = try activity()
    audio.end.withLock { $0 = end }
    pressed = true
    let start = Task { [session] in try await session.startAudioRecording() }
    starting = start
    defer { starting = nil }
    do {
      try await withTaskCancellationHandler {
        try await start.value
      } onCancel: {
        start.cancel()
      }
      startMeter?()
    } catch {
      pressed = false
      // Activation can fail before the session acquires a hold.
      if let finish = audio.takeEnd() { await finish() }
      throw error
    }
  }

  fileprivate func retire(_ old: ExactMediaSession, id: UInt64) {
    guard session === old else { return }
    startMeter = nil
    guard !pressed else { return old.removeFiles() }
    starting?.cancel()
    // A late deactivation must not silence the next window's recording.
    retiring += 1
    session = ExactMediaSession(audioSessions: sessions)
    Task {
      await old.destroy(sessionId: id)
      retiring -= 1
    }
  }
}

private final class ControlAudio: ExactMediaAudioSessionActivation {
  let end = OSAllocatedUnfairLock<RecordingControl.End?>(initialState: nil)

  func takeEnd() -> RecordingControl.End? {
    end.withLock { action in
      defer { action = nil }
      return action
    }
  }

  func activate() throws {
    guard end.withLock({ $0 != nil }) else {
      return try ExactMediaSystemAudioSession().activate()
    }
    let audio = AVAudioSession.sharedInstance()
    try audio.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers])
    try audio.setActive(true)
  }

  func deactivate() {
    ExactMediaSystemAudioSession().deactivate()
    if let finish = takeEnd() { Task { await finish() } }
  }
}

class RecordingProvider: ExactModule {
  fileprivate let owner = RecordingControl.current()
  lazy var session = owner.session
  var busy: Bool { owner.busy }
  var sessionId: UInt64?
  var starting: Task<Void, Error>? {
    get { owner.starting }
    set { owner.starting = newValue }
  }

  func onControlStart(_ observe: @escaping () -> Void) { owner.startMeter = observe }

  override func destroy() { owner.retire(session, id: sessionId ?? 0) }
}

class ExactMediaModule: VoiceProvider {
  override func stopAudioRecording(
    context call: CallContext, args: ExactMedia_StopAudioRecordingArgs
  ) async throws -> RecordingOutput {
    guard !owner.collecting else { throw ModuleCallError.busy(resource: "microphone") }
    owner.collecting = true
    defer { owner.collecting = false }
    // A headless start had no window context to register its temporary files.
    sessionId = call.sessionId
    try context.register(session, for: call)
    owner.pressed = false
    return try await super.stopAudioRecording(context: call, args: args)
  }
}
