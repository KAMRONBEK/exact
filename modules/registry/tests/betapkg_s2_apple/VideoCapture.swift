// Compiled in the provider file so the probe can drive the real delegate queue.
private func movieCall(_ id: UInt64 = 1) -> CallContext {
  context(request: id, gesture: true)
}

extension ExactModuleContext {
  func cameraPermission(_ call: CallContext) async throws -> Bool {
    if call.requestId == 9 {
      return try await withSDKResult(call, facility: "camera") { _ in {} }
    }
    return call.requestId != 2
  }
}

extension MovieCapture {
  func drain() async {
    await withCheckedContinuation { done in queue.async { done.resume() } }
  }

  func interrupt() async {
    await withCheckedContinuation { done in
      queue.async { [self] in
        NotificationCenter.default.post(
          name: AVCaptureSession.wasInterruptedNotification, object: capture)
        done.resume()
      }
    }
  }

  func sharesQueue(with other: MovieCapture) -> Bool { queue === other.queue }

  func enqueueSamples(_ checks: Checks) {
    queue.async { [self] in
      do {
        for t in [0, 100, 200] {
          try movie?.append(frame(t), video: true, at: now)
          try movie?.append(packet(t), video: false, at: now)
        }
      } catch {
        checks.that(false, "could not enqueue samples")
      }
    }
  }
}

extension ExactMediaModule {
  static func probeCapture(_ checks: Checks) async throws {
    let host = ExactSDKHost()
    let provider = ExactMediaModule(context: ExactModuleContext())
    let sessions = ExactMediaAudioSessions.process
    func start(_ request: UInt64) async throws {
      let call = movieCall(request)
      host.begin(call) { true }
      host.bind(provider.context, call, grants: ["media.camera", "media.microphone"])
      defer { host.retire(request) }
      try await provider.startVideoRecording(context: call, args: .init())
    }
    for (id, grant) in [(2, "media.camera"), (3, "media.microphone")] {
      do {
        try await start(UInt64(id))
        checks.that(false, "recorded without \(grant)")
      } catch {
        checks.that(
          error as? ModuleCallError == .grantDenied(capability: grant) && !provider.busy,
          "wrong permission refusal")
      }
    }
    func refused(_ message: String, _ work: () async throws -> Void) async {
      var notRecording = false
      do {
        try await work()
      } catch ModuleCallError.custom("NotRecording", _) {
        notRecording = true
      } catch {}
      checks.that(notRecording, message)
    }
    func stop() async throws {
      _ = try await provider.stopVideoRecording(context: movieCall(), args: .init())
    }
    func mute() async throws {
      try await provider.setVideoRecordingMuted(context: movieCall(), args: .init(muted: true))
    }
    for (name, operation) in [("mute", mute), ("stop", stop)] {
      let pending = Task { try await start(9) }
      while provider.opening == nil { await Task.yield() }
      await refused("wrong refusal during permission", operation)
      checks.that(provider.opening?.isCancelled != false, "\(name) left a start pending")
      let started: Void? = try? await pending.value
      checks.that(
        started == nil && !provider.busy, "\(name) during permission opened the microphone")
    }

    let cancelled = MovieCapture(queue: provider.queue)
    cancelled.cancel()
    let opened: Void? = try? await cancelled.start(orientation: .portrait)
    checks.that(opened == nil && sessions.holderCount == 0, "cancelled start opened the microphone")
    let invalid: Void? = try? await start(4)
    checks.that(
      invalid == nil && !provider.busy && sessions.holderCount == 0,
      "a missing clock left a capture active")
    try await start(5)
    await provider.movie?.drain()
    checks.that(!provider.busy && sessions.holderCount == 0, "timeout held the microphone")

    try await start(6)
    do {
      try await start(7)
      checks.that(false, "opened a second take")
    } catch {
      checks.that(error as? ModuleCallError == .busy(resource: "microphone"), "wrong busy refusal")
    }
    let take = try provider.current()
    await take.interrupt()
    checks.that(!provider.busy, "interruption held the microphone")
    checks.that((try? provider.current()) == nil, "an interrupted take stayed current")
    await refused("wrong refusal after interruption", mute)
    await refused("stop accepted an interrupted take", stop)
    try await start(8)
    let next = try provider.current()
    checks.that(next.sharesQueue(with: take), "restart could overtake teardown")
    checks.that(next !== take && sessions.holderCount == 1, "restart did not own the microphone")
    await refused("wrong queued mute refusal") { try await take.mute(true) }
    await refused("wrong queued stop refusal") { _ = try await take.finish(provider.session) }
    next.enqueueSamples(checks)
    let clip = try await provider.stopVideoRecording(context: movieCall(), args: .init())
    checks.that(clip.durationMs == 300 && clip.path != nil, "stop lost queued samples")
    checks.that(
      provider.movie == nil && !provider.busy && sessions.holderCount == 0,
      "stop held the microphone")
    try await provider.session.removeFile(clip.path!)
    try await start(10)
    let last = try provider.current()
    provider.destroy()
    await last.drain()
    checks.that(sessions.holderCount == 0, "destroy held the microphone")
  }
}
