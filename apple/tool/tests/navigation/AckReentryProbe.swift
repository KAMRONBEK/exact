import Foundation
import UIKit

typealias SceneAckHandler = @MainActor (CFRunLoopObserver?, CFRunLoopActivity) -> Void

struct ExactSceneHeader {
  var session: UInt64 = 1
  var revision: UInt64 = 0
  var generation: UInt64 = 1
  var whole: UInt32 = 0
}
struct ExactSceneAcknowledgement {
  var session: UInt64
  var revision: UInt64
  var generation: UInt64
}
struct ExactSceneTarget {
  var revision: UInt64
  var node: UInt32
  var generation: UInt32
}
struct CapturedPress {}
struct ExactSceneNode {
  var node: UInt32 = 0
  var generation: UInt32 = 1
  var flags: UInt32 = 0
}
enum SceneFlag { static let disabled: UInt32 = 1 << 1 }
final class Snapshot {
  var header = ExactSceneHeader()
  func node(_: UInt32) -> ExactSceneNode? { nil }
  func inert(_: UInt32) -> Bool { false }
}
final class Revision {
  let header: ExactSceneHeader
  init(_ raw: UnsafeMutableRawPointer) {
    let rev = UInt64(bitPattern: Int64(Int(bitPattern: raw)))
    self.header = ExactSceneHeader(session: 1, revision: rev, generation: 1, whole: 0)
  }
}

@MainActor private var nextRevisions: [UInt64] = []
@MainActor private var acknowledgedRevisions: [UInt64] = []
@MainActor private var refusedRevisions: [UInt64] = []

@MainActor func exact_session_take(_: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? {
  guard !nextRevisions.isEmpty else { return nil }
  return UnsafeMutableRawPointer(bitPattern: Int(nextRevisions.removeFirst()))
}
@MainActor func exact_session_acknowledge(
  _: UnsafeMutableRawPointer, _ ack: UnsafePointer<ExactSceneAcknowledgement>
) -> Bool {
  acknowledgedRevisions.append(ack.pointee.revision)
  return true
}
@MainActor func exact_session_refuse(
  _: UnsafeMutableRawPointer, _ ack: UnsafePointer<ExactSceneAcknowledgement>
) -> Bool {
  refusedRevisions.append(ack.pointee.revision)
  return false
}
func exact_session_run(_: UnsafeMutableRawPointer) -> Bool { true }
func exact_session_press(
  _: UnsafeMutableRawPointer, _: UnsafePointer<ExactSceneTarget>
) -> Bool { true }

@MainActor func setViewportAck(_ host: SessionView, _ handler: SceneAckHandler?) {
  host.acknowledgeViewport = handler
}
@MainActor func observeLaunchCommit(_: SessionView, _: UInt64) {}
@MainActor func settleBarSelection(_: SessionView, _: Bool) {}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer? = UnsafeMutableRawPointer(bitPattern: 1)
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var applyingRevision = false
  var publication: (sequence: UInt64, unapplied: Bool, failure: String?) = (0, false, nil)
  var failure: UILabel?
  var acknowledgement: CFRunLoopObserver?
  var acknowledgeViewport: SceneAckHandler?
  var viewport = CGSize(width: 390, height: 844)
  var placedViewport = CGSize(width: 390, height: 844)
  var shouldThrowOnApply = false
  var nextError = ""
  var onLayout: (() -> Void)?

  override func layoutIfNeeded() {
    super.layoutIfNeeded()
    let callback = onLayout
    onLayout = nil
    callback?()
  }

  func attachAcceptanceSuites() {}
  func loadVectorsIfNeeded() throws {}
  func seedCanvasRevision(_: inout Revision) {}
  func apply(_ revision: Revision) throws -> [UInt32] {
    if shouldThrowOnApply { throw NSError(domain: "simulated-apply-failure", code: 1) }
    snapshot?.header = revision.header
    return []
  }
  func syncTestIdentifiers(_: UnsafeMutableRawPointer) {}
  func captureViewportFrame(_: UInt64) {}
  func notifyLateScrollFrame() {}
  func notifyCanvasRefused(_: Error) {}
  func notifyCanvasImageMountAcknowledged() {}
  func followHref(_: UInt32) -> Bool { false }
  func drainWorldCommands() {}
  func drainWindowIntents() {}
  func sessionError() -> String { nextError }
  func refuse(_: String) {}
  func recordListCloseWake() {}
}

@main
@MainActor
struct AckReentryProbeMain {
  static func main() {
    func fail(_ msg: String) -> Never {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ msg: String) { if !ok { fail(msg) } }

    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    nextRevisions = [1, 2]

    // Take revision 1; its observer O1 sits in host.acknowledgement.
    host.take()
    guard let obs1 = host.acknowledgement, let ack1 = host.acknowledgeViewport else {
      fail("revision 1 did not install an acknowledgement observer")
    }
    check(host.snapshot?.header.revision == 1, "revision 1 not applied")
    check(acknowledgedRevisions.isEmpty, "revision 1 acknowledged early")

    // While rev 1 is held, rotating updates viewport without advancing placedViewport.
    host.viewport = CGSize(width: 844, height: 390)
    host.take()
    check(
      host.placedViewport == CGSize(width: 390, height: 844),
      "held revision advanced placedViewport")

    // When O1 runs, its layoutIfNeeded settles revision 1 and takes revision 2 (installing O2).
    // Returning to O1 must NOT acknowledge revision 2 prematurely.
    host.onLayout = {
      ack1(obs1, .beforeWaiting)
      host.take()
    }
    ack1(obs1, .beforeWaiting)
    check(host.snapshot?.header.revision == 2, "nested layout did not take revision 2")
    check(
      host.placedViewport == CGSize(width: 844, height: 390),
      "taking revision 2 did not advance placedViewport")
    check(
      acknowledgedRevisions == [1],
      "stale acknowledgement observer acknowledged revision 2 prematurely: \(acknowledgedRevisions)"
    )
    guard let obs2 = host.acknowledgement, let ack2 = host.acknowledgeViewport, obs2 !== obs1 else {
      fail("revision 2 lost its acknowledgement observer")
    }

    // Now finish revision 2 cleanly.
    ack2(obs2, .beforeWaiting)
    check(acknowledgedRevisions == [1, 2], "revision 2 was not acknowledged once")
    check(host.acknowledgement == nil, "revision 2 left observer installed")

    // An empty turn confirms the mounted scene fits the new viewport and advances placedViewport.
    host.viewport = CGSize(width: 669, height: 951)
    host.take()
    check(
      host.placedViewport == CGSize(width: 669, height: 951),
      "empty turn did not advance placedViewport")

    // A failed empty turn must leave placedViewport at the last known mounted size.
    host.viewport = CGSize(width: 500, height: 700)
    host.nextError = "simulated-empty-error"
    host.take()
    host.nextError = ""
    check(
      host.placedViewport == CGSize(width: 669, height: 951),
      "failed empty turn overwrote placedViewport")

    // A refused apply must restore placedViewport to the mounted scene's size.
    host.viewport = CGSize(width: 466, height: 678)
    host.shouldThrowOnApply = true
    nextRevisions = [3]
    host.take()
    check(refusedRevisions == [3], "throwing apply did not refuse revision 3")
    check(
      host.placedViewport == CGSize(width: 669, height: 951),
      "refused revision overwrote placedViewport")

    print("ACK_REENTRY_PASSED")
    exit(0)
  }
}
