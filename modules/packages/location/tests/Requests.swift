import CoreLocation
import ExactAppModules
import ExactModules

// Stand in for the person and the sensors. Each manager answers only when the check says so.
@MainActor protocol CLLocationManagerDelegate: AnyObject {
  func locationManagerDidChangeAuthorization(_ manager: CLLocationManager)
  func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation])
  func locationManager(_ manager: CLLocationManager, didFailWithError error: Error)
}

@MainActor final class CLLocationManager {
  static var status = CLAuthorizationStatus.notDetermined
  static var running: [CLLocationManager] = []
  static var prompts = 0
  weak var delegate: CLLocationManagerDelegate?
  var desiredAccuracy = 0.0
  var authorizationStatus: CLAuthorizationStatus { Self.status }

  func requestWhenInUseAuthorization() { Self.prompts += 1 }
  func requestLocation() { Self.running.append(self) }
  func stopUpdatingLocation() { Self.running.removeAll { $0 === self } }
  func answer(_ latitude: Double) {
    delegate?.locationManager(
      self, didUpdateLocations: [CLLocation(latitude: latitude, longitude: -122.25)])
  }
}

@MainActor var deadlines: [CheckedContinuation<Void, Never>] = []

extension Task where Success == Never, Failure == Never {
  @MainActor static func sleep(for limit: Duration) async throws {
    precondition(limit == .seconds(15))
    await withCheckedContinuation { deadlines.append($0) }
  }
}

@main struct Requests {
  @MainActor static func main() async throws {
    let module = ExactLocationModule(context: ExactModuleContext())
    var last: UInt64 = 0
    func ask() -> Task<GeolocationResult, any Error> {
      last += 1
      let call = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: last, origin: .app,
        userActivation: true, foreground: true)
      return Task { try await module.getCurrentPosition(context: call, args: .init()) }
    }
    func settle() async { for _ in 0..<20 { await Task.yield() } }

    let prompted = ask()
    await settle()
    precondition(CLLocationManager.prompts == 1 && CLLocationManager.running.isEmpty)
    prompted.cancel()
    await settle()
    CLLocationManager.status = .authorizedAlways
    let slow = ask()
    await settle()
    let old = CLLocationManager.running[0]
    precondition(CLLocationManager.running.count == 1 && deadlines.count == 1)
    deadlines.removeFirst().resume()
    let timedOut = try await slow.value
    precondition(timedOut.status == .timeout && timedOut.coords == nil)
    precondition(CLLocationManager.running.isEmpty, "the request outlived its deadline")

    let first = ask()
    let second = ask()
    await settle()
    old.answer(1)
    await settle()
    precondition(CLLocationManager.running.count == 1, "an old answer settled a new call")
    first.cancel()
    await settle()
    precondition(CLLocationManager.running.count == 1, "one caller stopped the other")
    CLLocationManager.running[0].answer(37.5)
    let found = try await second.value
    precondition(found.status == .located && found.coords?.latitude == 37.5)

    let left = ask()
    await settle()
    left.cancel()
    await settle()
    precondition(CLLocationManager.running.isEmpty, "a cancelled call kept the request")
    for cancelled in [prompted, first, left] {
      do {
        _ = try await cancelled.value
        fatalError("a cancelled call returned a position")
      } catch is CancellationError {}
    }
    for waiting in deadlines { waiting.resume() }
  }
}
