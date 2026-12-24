@MainActor final class ShareDeadline {
  typealias Reply = (done: Bool, line: String)
  nonisolated let end = ContinuousClock.now + .seconds(10)
  private weak var owner: Controller?

  init(_ owner: Controller) {
    self.owner = owner
  }

  // Leave time for the VM to unwind before the sheet's independent deadline.
  nonisolated func budget(at now: ContinuousClock.Instant = .now) -> UInt64? {
    let remaining = now.duration(to: end) - .milliseconds(100)
    return remaining >= .milliseconds(1) ? UInt64(remaining / .milliseconds(1)) : nil
  }

  func finish(
    _ reply: Reply?, at now: ContinuousClock.Instant = .now, _ deliver: (Controller, Reply?) -> Void
  ) {
    guard let owner else { return }
    self.owner = nil
    guard owner.viewIfLoaded?.window != nil else { return }
    deliver(owner, now < end ? reply : nil)
  }
}
