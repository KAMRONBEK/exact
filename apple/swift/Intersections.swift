import UIKit

extension Snapshot {
  // A display:none ancestor can be above the scroll clip or have no mounted view.
  func hidesIntersection(_ id: UInt32) -> Bool {
    var at = Int64(id)
    while let node = UInt32(exactly: at) {
      let row: ExactSceneAuthored? = self.row(node, .authored)
      if (row?.state ?? 0) & observerDisplayNoneMask != 0 { return true }
      at = parent(node)
    }
    return false
  }
}

private var intersectionKey: UnsafeRawPointer {
  UnsafeRawPointer(Unmanaged.passUnretained(GeometryObservers.self as AnyObject).toOpaque())
}

@MainActor func closeIntersections(_ host: SessionView) {
  objc_setAssociatedObject(host, intersectionKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

extension SessionView {
  var geometryObservers: GeometryObservers {
    if let observers = objc_getAssociatedObject(self, intersectionKey) as? GeometryObservers {
      return observers
    }
    let observers = GeometryObservers()
    objc_setAssociatedObject(self, intersectionKey, observers, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return observers
  }
}

struct PendingIntersections {
  let revision: Revision
  @MainActor func apply(_ host: SessionView, _ accepted: Bool) {
    host.geometryObservers.applied(host, revision, accepted)
  }
}

func pendingIntersections(_: SessionView, _ revision: Revision) -> PendingIntersections {
  PendingIntersections(revision: revision)
}

@MainActor func moveIntersections(_ host: SessionView, _ id: UInt32?) {
  let observers = objc_getAssociatedObject(host, intersectionKey) as? GeometryObservers
  observers?.moved(host, id)
}

@MainActor func postAppNativeEvent(
  _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ kind: UInt32,
  _ value: String, _ scene: Snapshot
) -> Bool {
  guard let authority = scene.authority else { return false }
  var target = target
  var queued = false
  let accepted = Array(value.utf8).withUnsafeBufferPointer {
    exact_session_native(
      session, &target, authority.raw, kind, 0, $0.baseAddress, $0.count, &queued)
  }
  var ran = false
  return accepted && (!queued || exact_session_run_shown(session, &ran))
}
