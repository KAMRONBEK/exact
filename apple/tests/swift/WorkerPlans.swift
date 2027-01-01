import Foundation

func installIbexHTTP(_ worker: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? { worker }
func installLibraryHTTP(_ worker: UnsafeMutableRawPointer) -> Bool { true }
func installLibrarySockets(_ worker: UnsafeMutableRawPointer) -> Bool { true }
func makeLibraryStreamPacer(_ presenter: AnyObject?) -> AnyObject? { nil }
func scheduleLibraryStreamFrame(
  _ pacer: AnyObject?, _ worker: UnsafeMutableRawPointer, _ flush: @escaping @MainActor () -> Bool
) {}
func cancelLibraryStreamFrame(_ pacer: AnyObject?) {}
func pumpLibraryStreamFrame(
  _ worker: UnsafeMutableRawPointer, _ session: UnsafeMutableRawPointer
) -> Bool { true }
func hasPendingLibraryLatestStream(_ worker: UnsafeMutableRawPointer) -> Bool { false }
func installLibraryServices(_ worker: UnsafeMutableRawPointer, _ presenter: AnyObject?)
  -> AnyObject?
{ NSNull() }
func closeLibraryServices(_ services: AnyObject?) {}
func installIbexSockets(_ worker: UnsafeMutableRawPointer) {}
let hasAppCode = false
func installAppCode(_: UnsafeMutableRawPointer) -> Bool { true }

final class WindowKind { var origin = false }
let windowKind = WindowKind()
var macosUsesOrigin: Bool { windowKind.origin }

final class SessionView: NSObject {
  var appHandle: UnsafeMutableRawPointer?
  var callsStorage: AnyObject?
  var session: UnsafeMutableRawPointer?
  let isPrimaryWindow = true
  func transferIbexImports(_: UnsafeMutableRawPointer?) -> Bool { false }
  func dispatchIbexImports() {}
  func refuse(_: String) {}
  func presentRefusal(_: String) {}
  func take() {}
}

func macWorkspaceComposing(_: SessionView) -> Bool { false }
func macDeliveryRefused() {}
let pumpMacSessionCalls = exact_mac_calls_pump

func withDecodedPlanBytes<T>(_ plan: Data, _ body: (UnsafeBufferPointer<UInt8>) -> T) -> T {
  plan.withUnsafeBytes { body($0.bindMemory(to: UInt8.self)) }
}

// The startup double returns the app address for a shared plan or the first byte for a reload.
@MainActor func verifyWorkerPlans() -> Int {
  let app = UnsafeMutableRawPointer(bitPattern: 42)!
  let bytes = Data([1])
  let host = IbexCarrierHost(plan: bytes, ibc: bytes)
  host.useWindowPlan { app }
  guard host.withWorker(start: true, { $0.raw }) == app else { return -10 }
  host.reload(plan: Data([2]), ibc: bytes)
  guard host.withWorker(start: true, { $0.raw }) == UnsafeMutableRawPointer(bitPattern: 2)
  else { return -11 }
  host.close()
  guard host.withWorker(start: true, { $0.raw }) == nil else { return -12 }

  let view = SessionView()
  view.appHandle = app
  for plan in [Data(), Data("EXACTZ1\0".utf8)] {
    guard MacCalls.start(view, plan: plan, bytes: bytes, library: nil),
      (view.callsStorage as? MacCalls)?.raw == app
    else { return plan.isEmpty ? -13 : -14 }
  }
  view.appHandle = nil
  guard MacCalls.start(view, plan: bytes, bytes: bytes, library: nil),
    (view.callsStorage as? MacCalls)?.raw == UnsafeMutableRawPointer(bitPattern: 1)
  else { return -15 }
  // A collection window has no app address. Its session holds the decoded plan.
  windowKind.origin = true
  defer { windowKind.origin = false }
  view.session = app
  guard MacCalls.start(view, plan: bytes, bytes: bytes, library: nil),
    (view.callsStorage as? MacCalls)?.raw == app
  else { return -17 }

  // Demotion between registration and attachment can replace the bytecode.
  let demoted = IbexCarrierHost(plan: bytes, ibc: bytes)
  demoted.reload(plan: bytes, ibc: Data([2]))
  demoted.useWindowPlan { app }
  guard demoted.withWorker(start: true, { $0.raw }) == UnsafeMutableRawPointer(bitPattern: 1)
  else { return -16 }
  return 0
}
