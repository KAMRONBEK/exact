import UIKit

struct Header {
  var session: UInt64 = 1
  var generation: UInt32 = 1
  var revision: UInt64 = 0
}
enum SceneTable: UInt32 { case node, site, cliprect, authored }
let observerDisplayNoneMask: UInt32 = 1
struct Revision {
  let header: Header
  let sites: [ExactSceneSite]
  var removals: [(table: UInt32, key: UInt64)] = []
}

final class Snapshot {
  struct Authority { let raw = OpaquePointer(bitPattern: 1)! }
  let authority: Authority? = Authority()
  var header = Header()
  var generations = [UInt32: UInt32]()
  var sites = [UInt32: ExactSceneSite]()
  var events = [String]()
  var reads = 0
  var refused = false
  var hidden: UInt32?
  func node(_ id: UInt32) -> ExactSceneTarget? {
    guard let gen = generations[id] else { return nil }
    return ExactSceneTarget(revision: header.revision, node: id, generation: gen)
  }
  func parent(_ id: UInt32) -> Int64 { id == 2 ? 1 : id == 1 ? 3 : -1 }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .authored && hidden == id {
      var state = ExactSceneAuthored()
      state.state = observerDisplayNoneMask
      return state as? T
    }
    if table != .site { return nil }
    reads += 1
    return sites[id] as? T
  }
}

func geometryCanDefer(_ scene: Snapshot) -> Bool { true }

func exact_session_native(
  _ session: UnsafeMutableRawPointer, _ target: inout ExactSceneTarget, _ authority: OpaquePointer,
  _ kind: UInt32, _ request: UInt64, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ queued: inout Bool
) -> Bool {
  let s = Unmanaged<Snapshot>.fromOpaque(session).takeUnretainedValue()
  precondition(kind == EXACT_GEOMETRY_INTERSECT && target.node == 2)
  precondition(target.generation == s.generations[2] && target.revision == s.header.revision)
  if s.refused {
    s.refused = false
    return false
  }
  queued = true
  let value = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
  s.events.append("\(target.generation):\(value)")
  return true
}

func exact_session_run_shown(_ session: UnsafeMutableRawPointer, _ ran: inout Bool) -> Bool { true }

final class SessionView: UIView {
  let scene = Snapshot()
  var acknowledgement: Bool?
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(scene).toOpaque() }
  var snapshot: Snapshot? { scene }
  var views = [UInt32: UIView]()
  let port = UIScrollView(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
  func sessionError() -> String { "" }
  func refuse(_ message: String) { fatalError(message) }
  func take() {}
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    (port, scene.hidden == nil ? CGRect(x: 0, y: 120, width: 80, height: 40) : .zero)
  }
  func apply(_ initial: Bool = false) {
    scene.header.revision += 1
    let change = Revision(header: scene.header, sites: initial ? Array(scene.sites.values) : [])
    pendingIntersections(self, change).apply(self, true)
  }
  func expect(_ expected: [String], line: UInt = #line) {
    let deadline = Date().addingTimeInterval(5)
    while geometryObservers.scheduled && Date() < deadline {
      RunLoop.main.run(mode: .default, before: deadline)
    }
    precondition(
      !geometryObservers.scheduled && scene.events == expected, "line \(line): \(scene.events)")
    scene.events.removeAll()
  }
  func scrollTo(_ offset: CGFloat) {
    port.contentOffset = CGPoint(x: 0, y: offset)
    moveIntersections(self, 1)
  }
}

@main struct Check {
  @MainActor static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
    host.addSubview(host.port)
    host.views[1] = host.port
    host.port.contentSize = CGSize(width: 100, height: 2000)
    let scene = host.scene
    scene.generations = [1: 1, 2: 1]
    var row = ExactSceneSite()
    row.node = 2
    row.intersect = 1
    row.margin.2 = 10
    row.margin_percent = 4
    scene.sites[2] = row
    host.apply(true)
    host.expect(["1:0,0.0"])
    host.scrollTo(10)
    host.expect(["1:1,0.0"])
    host.scrollTo(30)
    host.expect([])
    host.scrollTo(161)
    host.expect(["1:0,0.0"])
    host.scrollTo(30)
    scene.generations[2] = 2
    host.apply()
    host.expect(["2:1,0.5"])
    scene.reads = 0
    host.scrollTo(0)
    host.expect(["2:0,0.0"])
    let before = scene.reads
    for id in UInt32(3)...402 { scene.generations[id] = 1 }
    host.apply()
    host.expect([])
    scene.reads = 0
    host.scrollTo(30)
    host.expect(["2:1,0.5"])
    precondition(before == scene.reads && before == 1)
    scene.hidden = 3
    host.scrollTo(0)
    host.apply()
    host.expect(["2:0,0.0"])
    scene.hidden = nil
    host.scrollTo(30)
    host.apply()
    host.expect(["2:1,0.5"])
    scene.refused = true
    host.scrollTo(0)
    host.expect(["2:0,0.0"])
    host.scrollTo(30)
    scene.sites.removeAll()
    host.apply()
    host.expect([])
    precondition(!host.geometryObservers.hasListeners)
    scene.sites[2] = row
    host.views[1] = nil
    host.apply(true)
    host.expect(["2:1,1.0"])
    moveIntersections(host, nil)
    precondition(!host.geometryObservers.scheduled)
    host.bounds.size.height = 50
    moveIntersections(host, nil)
    host.expect(["2:0,0.0"])
    host.bounds.size.height = 200
    moveIntersections(host, nil)
    precondition(host.geometryObservers.scheduled)
    pendingIntersections(host, Revision(header: scene.header, sites: [])).apply(host, false)
    host.expect([])
    host.apply()
    weak var pending: GeometryObservers?
    pending = host.geometryObservers
    precondition(pending?.scheduled == true)
    closeIntersections(host)
    precondition(pending == nil)
    print("INTERSECTIONS_PASSED")
  }
}
