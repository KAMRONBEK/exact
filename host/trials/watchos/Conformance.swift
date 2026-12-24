import Foundation

private func measure(
  _ text: UnsafePointer<UInt8>?, _ count: Int, _ size: Float, _ width: Float,
  _ metrics: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  metrics?.pointee = ExactSceneMetrics(
    width: min(Float(count) * size / 2, width), height: size, baseline: size * 0.8)
}

/// Milliseconds since the check began. Only the check moves it.
nonisolated(unsafe) private var elapsed = 0.25
/// The device's clock can be wrong by some milliseconds.
nonisolated(unsafe) private var wrong = 0.0

@Sendable private func date() -> Date {
  Date(timeIntervalSince1970: 1_700_000_000 + (elapsed + wrong) / 1000)
}

@main
enum Conformance {
  @MainActor static func main() async throws {
    let plan = URL(fileURLWithPath: CommandLine.arguments[1])
    let driver = WatchDriver(plan: plan, measure: measure)
    let size = WatchSize(width: 184, height: 224, font: 17)
    let initial = try await driver.send(.size(size))!
    precondition(initial.items.map(\.title) == ["Laps: 0", "Add", "Reset"])
    let add = initial.items[1]
    let reset = initial.items[2]
    precondition(add.name == "Record lap" && add.enabled && !reset.enabled)
    precondition(add.frame.height == 44 && add.frame.minY >= initial.items[0].frame.maxY)
    // Watch buttons draw beyond the 44-point layout box. Keep their edges apart.
    precondition(reset.frame.minY >= add.frame.maxY + 16)
    let idle = try await driver.send(.shown(initial.ack))
    precondition(idle == nil)
    let untimed = await driver.due()
    precondition(untimed.wait == .infinity && untimed.haptics.isEmpty)
    let disabled = try await driver.send(.press(reset.target!))
    precondition(disabled == nil)
    var stale = add.target!
    stale.generation &+= 1
    let ignored = try await driver.send(.press(stale))
    precondition(ignored == nil)
    let next = try await driver.send(.press(add.target!))!
    precondition(next.items.map(\.title) == ["Laps: 1", "Add", "Reset"])
    precondition(next.items[2].enabled)
    let withheld = try await driver.send(.size(WatchSize(width: 202, height: 246, font: 20)))
    precondition(withheld == nil)
    let resized = try await driver.send(.shown(next.ack))!
    precondition(resized.items[1].frame.width > add.frame.width)
    precondition(resized.items[0].title == "Laps: 1")
    _ = try await driver.send(.shown(resized.ack))
    let last = try await driver.send(.press(resized.items[2].target!))!
    precondition(last.items[0].title == "Laps: 0" && !last.items[2].enabled)
    let styled = WatchDriver(plan: URL(fileURLWithPath: CommandLine.arguments[2]), measure: measure)
    do {
      _ = try await styled.send(.size(size))
      preconditionFailure("The watch silently discarded the authored text colour")
    } catch let refusal as WatchRefusal {
      precondition(refusal.description.contains("unstyled"))
    }
    // An app that opens knows the time, so its first timer can end at a Unix time.
    let alarm = WatchDriver(
      plan: URL(fileURLWithPath: CommandLine.arguments[4]), measure: measure,
      clock: { elapsed }, date: date)
    _ = try await alarm.send(.size(size))
    var due = await alarm.due()
    precondition(due.wait == 30_000)
    // The phone switches the alarm off a second too late.
    elapsed += 31_000
    _ = try await alarm.send(.state(["on": "0"]))
    due = await alarm.due()
    precondition(due.wait == .infinity && due.haptics == [7])
    let workout = WatchDriver(
      plan: URL(fileURLWithPath: CommandLine.arguments[3]), measure: measure,
      clock: { elapsed }, date: date)
    var played: [WatchCue] = []
    var cues = WatchCues { played.append($0) }
    cues.active = true
    func send(_ event: WatchEvent) async throws -> WatchFrame? {
      guard let frame = try await workout.send(event) else { return nil }
      _ = try await workout.send(.shown(frame.ack))
      return frame
    }
    let first = try await send(.size(size))!
    precondition(first.items.map(\.title) == ["Set 1 · 8 reps", "Done", "Restart"])
    precondition(first.items[1].enabled && !first.items[2].enabled)
    elapsed += 5_000.1
    let resting = try await send(.press(first.items[1].target!))!
    precondition(resting.items.map(\.title) == ["Rest 60 s", "Skip rest", "Restart"])
    due = await workout.due()
    precondition(due.wait == 1000 && due.haptics.isEmpty)
    let second = try await send(.press(resting.items[1].target!))!
    precondition(second.items.map(\.title) == ["Set 2 · 12 reps", "Done", "Restart"])
    due = await workout.due()
    cues.add(due.haptics)
    precondition(due.wait == .infinity && played.isEmpty)
    let complete = try await send(.press(second.items[1].target!))!
    precondition(complete.items[0].title == "Complete" && !complete.items[1].enabled)
    let restarted = try await send(.press(complete.items[2].target!))!
    precondition(restarted.items[0].title == first.items[0].title)

    // The rest ends at its Unix time with one haptic.
    _ = try await send(.press(restarted.items[1].target!))!
    elapsed += 1_001
    let ticked = try await send(.wake)!
    precondition(ticked.items[0].title == "Rest 59 s")
    elapsed += 61_000
    wrong = -4_750
    let corrected = try await send(.wake)!
    precondition(corrected.items[0].title == "Rest 3 s")
    // The ticks keep their beat: 62,001 ms into the rest, the next one is due at 63,000.
    due = await workout.due()
    precondition(due.wait == 999 && due.haptics.isEmpty)
    // The corrected clock passed the end 250 ms ago. The first tick after it ends the rest.
    elapsed += 2_999
    // A late press on "Skip rest" finds the rest ended. It leaves the next set alone.
    let ended = try await send(.press(corrected.items[1].target!))!
    precondition(ended.items[0].title == "Set 2 · 12 reps")
    due = await workout.due()
    precondition(due.wait == .infinity)
    // The app is in the background. The watch plays the cue once, when the app is active again.
    cues.active = false
    cues.add(due.haptics)
    precondition(played.isEmpty)
    cues.active = true
    cues.add(await workout.due().haptics)
    precondition(played == [.success])
    _ = try await send(.press(ended.items[2].target!))!

    // The phone's routine shows at once. A workout under way keeps its own. The watch
    // ignores a value of another type and a state that its own actions write.
    let sent = try await send(.state(["routine": "[20,30]", "later": "1"]))!
    precondition(sent.items[0].title == "Set 1 · 20 reps")
    let skipped = try await send(.state(["routine": "\"20\"", "step": "1"]))
    precondition(skipped == nil)
    _ = try await send(.press(sent.items[1].target!))!
    // The device's clock goes back five seconds, so the rest goes on.
    elapsed += 60_100
    wrong -= 5_000
    let resumed = try await send(.state(["routine": "[5]"]))!
    precondition(resumed.items[0].title == "Rest 5 s")
    // It goes back once more, so this skip is early and plays nothing.
    elapsed += 5_000
    wrong -= 5_000
    let running = try await send(.press(resumed.items[1].target!))!
    precondition(running.items[0].title == "Set 2 · 30 reps")
    due = await workout.due()
    precondition(due.haptics.isEmpty)
    let renewed = try await send(.press(running.items[2].target!))!
    precondition(renewed.items[0].title == "Set 1 · 5 reps")
    print("watch counter, style refusal, offline workout, timed rest and phone state passed")
  }
}
