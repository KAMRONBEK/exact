import Dispatch
import ExactAppModules
import ExactModules
import Foundation

// Stand in for the system's path monitor. A path arrives only when the check sends it.
enum NWInterfaceType { case wifi, cellular, wiredEthernet, loopback, other }
enum NWPathStatus { case satisfied, unsatisfied, requiresConnection }

struct NWPath: Sendable {
  var status = NWPathStatus.satisfied
  var isConstrained = false
  func usesInterfaceType(_ type: NWInterfaceType) -> Bool { type == .wifi }
}

final class NWPathMonitor: @unchecked Sendable {
  nonisolated(unsafe) static var started: [NWPathMonitor] = []
  var pathUpdateHandler: (@Sendable (NWPath) -> Void)?
  var cancelled = false

  func start(queue _: DispatchQueue) { Self.started.append(self) }
  func cancel() { cancelled = true }
  func send(_ paths: NWPath...) { for path in paths { pathUpdateHandler?(path) } }
}

struct Sample: Codable, Equatable {
  var connection: String
  var revision: Int64
}

@MainActor func until(_ what: String, _ met: () -> Bool) async {
  let deadline = ContinuousClock.now + .seconds(30)
  while !met() {
    precondition(ContinuousClock.now < deadline, "waited for \(what)")
    await Task.yield()
  }
}

@MainActor final class Reader {
  var values: [Sample] = []
  private var offered: Int64 = 0
  private let latest: ExactLatestSamples<NetworkState>

  init(_ context: ExactModuleContext) { latest = ExactLatestSamples(context) }

  func start(_ changes: AsyncStream<NetworkState>) -> Task<Void, Never> {
    let feed = Task {
      for await change in changes {
        latest.offer(change)
        offered = change.revision
      }
      latest.finish(flushing: false)
    }
    return Task {
      await withTaskCancellationHandler {
        _ = try? await latest.deliver { data in
          self.values.append(try! JSONDecoder().decode(Sample.self, from: data))
          return true
        } encode: {
          try JSONEncoder().encode(
            Sample(connection: $0.connection.rawValue, revision: $0.revision))
        }
        await feed.value
      } onCancel: {
        feed.cancel()
      }
    }
  }

  /// Ends the frame in which change `revision` arrived, and returns its one value.
  func frame(through revision: Int64) async -> Sample {
    let count = values.count
    await until("change \(revision)") { offered >= revision }
    latest.flush()
    await until("a value") { values.count > count }
    precondition(values.count == count + 1, "a frame held more than one value")
    return values[count]
  }
}

@main struct Changes {
  @MainActor static func main() async throws {
    let context = ExactModuleContext()
    // The check, not the display, ends each frame.
    context.isLive = { false }
    let module = ExactDeviceModule(context: context)
    func changes(_ id: UInt64) -> AsyncStream<NetworkState> {
      module.networkChanges(
        context: CallContext(
          sessionId: 1, generation: 1, owner: 1, requestId: id, origin: .app,
          userActivation: false, foreground: true))
    }
    let wifi = NWPath()
    let lost = NWPath(status: .unsatisfied)

    let first = Reader(context)
    let reading = first.start(changes(1))
    let monitor = NWPathMonitor.started[0]
    monitor.send(wifi)
    let start = await first.frame(through: 1)
    precondition(start.connection == "wifi", "no first value")
    monitor.send(lost, wifi)
    let back = await first.frame(through: 3)
    precondition(back.connection == "wifi")
    precondition(
      back.revision > start.revision, "a reconnect inside one frame read as no change")

    // A second reader starts from the current state on the same monitor.
    let second = Reader(context)
    let joined = second.start(changes(2))
    let current = await second.frame(through: 3)
    precondition(current == back && NWPathMonitor.started.count == 1)

    reading.cancel()
    await reading.value
    monitor.send(lost)
    let offline = await second.frame(through: 4)
    precondition(offline.connection == "none", "one reader stopped the other")
    precondition(!monitor.cancelled && first.values.count == 2)

    joined.cancel()
    await joined.value
    await until("the monitor to stop") { monitor.cancelled }
    monitor.send(wifi, lost, wifi)

    // Paths may have changed with no reader, so the next one gets a new number.
    let third = Reader(context)
    let again = third.start(changes(3))
    precondition(NWPathMonitor.started.count == 2)
    NWPathMonitor.started[1].send(lost)
    let later = await third.frame(through: 5)
    precondition(later.connection == "none" && later.revision > offline.revision)
    precondition(second.values.count == 2, "a late path reached a reader that left")

    module.destroy()
    precondition(NWPathMonitor.started[1].cancelled, "the monitor outlived its module")
    await again.value
    context.close()
  }
}
