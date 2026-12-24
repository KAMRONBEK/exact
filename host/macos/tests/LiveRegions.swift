enum SceneRole { case none, alert, status }
enum SceneKind: UInt8 { case text, field }
enum SceneTable { case authored }
struct ExactSceneAuthored { var state: UInt32 }
struct Revision {
  struct Header { var whole = 0 }
  struct Role { var node: UInt32 }
  var header = Header()
  var roles: [Role] = []
}
final class SessionView: NSView {
  var snapshot: Snapshot?
  var closed: UInt32?
  var modal: UInt32?
}
func isClosedAppDialog(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) -> Bool {
  host.closed == id
}
func macModalDialog(_ host: SessionView) -> UInt32? { host.modal }
final class Snapshot {
  struct Node {
    var kind = SceneKind.text.rawValue
    var text = "", role = SceneRole.none, state: UInt32 = 0
    var parent: Int64 = -1, generation: UInt32 = 1, hidden = false, absent = false
  }
  var nodes: [UInt32: Node] = [:]
  var scans = 0
  var all: [UInt32] {
    scans += 1
    return nodes.keys.sorted()
  }
  func node(_ id: UInt32) -> Node? { nodes[id] }
  func row<T>(_ id: UInt32, _: SceneTable) -> T? {
    ExactSceneAuthored(state: nodes[id]!.state) as? T
  }
  func role(_ id: UInt32) -> SceneRole { nodes[id]!.role }
  func text(_ id: UInt32) -> String { nodes[id]!.text }
  func parent(_ id: UInt32) -> Int64 { nodes[id]!.parent }
  func place(_ id: UInt32) -> Int? { -Int(id) }
  func children(_ id: UInt32) -> [UInt32] { nodes.keys.filter { parent($0) == id }.sorted() }
  func displayNone(_ id: UInt32) -> Bool { nodes[id]!.absent }
  func isAccessibilityHidden(_ id: UInt32) -> Bool { nodes[id]!.hidden }
}

MainActor.assumeIsolated {
  let host = SessionView()
  let scene = Snapshot()
  var regions = MacLiveRegions()
  var revision: Revision? = Revision()
  @MainActor func check(_ expected: [String], listening: Bool = true, line: Int = #line) {
    let changes = regions.announcements(host, scene, revision, listening: listening)
    let heard = changes.map { $0.0 + ($0.1 == .high ? "!" : "") }
    precondition(heard == expected, "line \(line) heard \(heard)")
    revision = Revision()
  }
  scene.nodes = [
    1: .init(), 2: .init(role: .status, parent: 1), 3: .init(text: "Draft", parent: 2),
    4: .init(text: "Hidden", parent: 2, hidden: true),
    6: .init(kind: SceneKind.field.rawValue, text: "Private", parent: 2),
  ]
  check([], listening: false)
  precondition(scene.scans == 0)
  check([])
  scene.nodes[3]!.text = "Saved"
  scene.nodes[5] = .init(text: "Offline", role: .alert, parent: 2)
  revision!.roles = [.init(node: 5)]
  check(["Offline!", "Saved"])
  check([])
  scene.nodes[5]!.state = macLivePoliteMask
  scene.nodes[5]!.text = "Online"
  check(["Online"])
  scene.nodes[5]!.state = macLiveOffMask
  scene.nodes[5]!.text = "Silent"
  scene.nodes[1]!.absent = true
  scene.nodes[3]!.text = "Not shown"
  check([])
  scene.nodes[1]!.absent = false
  scene.nodes[2]!.state = macLiveAssertiveMask
  check([])
  scene.nodes[2]!.hidden = true
  check([])
  scene.nodes[2]!.hidden = false
  check([])
  scene.nodes[3]!.text = "Kept"
  check(["Kept!"])
  scene.nodes[2]!.generation += 1
  scene.nodes[3]!.text = "New row"
  check([])
  scene.nodes[7] = .init(state: macLivePoliteMask, parent: 1)
  scene.nodes[8] = .init(text: "Ana: Hello", parent: 7)
  revision!.roles = [.init(node: 7)]
  check([])
  scene.nodes[9] = .init(text: "Ben: Lunch?", parent: 7)
  check(["Ben: Lunch?"])
  scene.nodes[8] = nil
  check([])
  scene.nodes[3]!.text = "Two"
  scene.nodes[10] = .init(text: "tasks", parent: 2)
  check(["Two tasks!"])
  scene.nodes[10]!.text = "notes"
  check(["Two notes!"])
  host.closed = 1
  scene.nodes[3]!.text = "Unseen"
  scene.nodes[11] = .init(text: "Unseen alert", role: .alert, parent: 1)
  revision!.roles = [.init(node: 11)]
  check([])
  scene.nodes[3]!.text = "Three"
  host.closed = nil
  revision = nil
  check(["Unseen alert!"])
  scene.nodes[3]!.text = "Four"
  check(["Four notes!"])
  scene.nodes[12] = .init(parent: 7)
  scene.nodes[13] = .init(text: "Rename", parent: 12)
  host.closed = 12
  check([])
  host.closed = nil
  check(["Rename"])
  scene.nodes[14] = .init(role: .status, parent: 12)
  scene.nodes[15] = .init(text: "Checking", parent: 14)
  revision!.roles = [.init(node: 14)]
  check([])
  host.modal = 12
  scene.nodes[3]!.text = "Behind"
  scene.nodes[15]!.text = "Taken"
  scene.nodes[16] = .init(text: "Late alert", role: .alert, parent: 1)
  revision!.roles = [.init(node: 16)]
  check(["Taken"])
  check([])
  host.modal = nil
  check(["Late alert!", "Behind notes!"])
  check([])
  precondition(scene.scans == 1)
  check([], listening: false)
  scene.nodes[3]!.text = "Unobserved"
  check([])
}
