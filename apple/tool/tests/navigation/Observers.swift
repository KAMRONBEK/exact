import UIKit

struct ExactSceneEntry { let page: UIViewController }
@MainActor func routePresentationOwner(_: SessionView, _ entry: ExactSceneEntry, _: Bool)
  -> UIViewController?
{ entry.page }

struct Snapshot {
  var generations: [UInt32: UInt32] = [1: 1, 2: 1, 3: 1, 4: 1]
  func node<T: BinaryInteger>(_ id: T) -> (node: UInt32, generation: UInt32)? {
    guard let id = UInt32(exactly: id), let generation = generations[id] else { return nil }
    return (id, generation)
  }
  func parent(_ id: UInt32) -> Int64 { id == 1 ? -1 : Int64(id) - 1 }
  var inertNodes: Set<UInt32> = []
  var covered: Set<UInt32> = []
  var raw: Snapshot { self }
  func path(_ id: UInt32) -> [UInt32] { Array(sequence(first: id) { $0 > 1 ? $0 - 1 : nil }) }
  // The owner must not ask this. The answer includes the state the press committed.
  func inert(_ id: UInt32) -> Bool { !inertNodes.union(covered).isDisjoint(with: path(id)) }
}
func exact_snapshot_navigation_covered(_ scene: Snapshot, _ id: UInt32) -> Bool {
  !scene.covered.isDisjoint(with: scene.path(id))
}

final class SessionView: UIView {
  var snapshot: Snapshot? = Snapshot()
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  func project(_ controller: UIViewController) { projectNativeNavigationItem(self, controller) }
}
@inline(__always) private func projectNativeNavigationItem<T: UIView>(_: T, _: UIViewController) {}

class Observer: ExactModule, ExactNavigationItemObserver {
  var calls = 0
  var closed = false
  var onUpdate: (() -> Void)?
  override func destroy() { closed = true }
  func updateNavigationItem(for controller: UIViewController) {
    precondition(!closed)
    calls += 1
    controller.navigationItem.prompt = "seen"
    onUpdate?()
  }
}
final class Second: Observer {}

@main @MainActor struct Run {
  static func main() {
    let page = UIViewController()
    let source = SessionView()
    page.view = source
    precondition(source.presentationOrigin(3, 1)(true) === page, "missed the hosting controller")
    source.entryByNode[2] = ExactSceneEntry(page: page)
    precondition(source.presentationOrigin(3, 2)(true) == nil, "accepted a stale press")
    let tapped = source.presentationOrigin(3, 1)
    let hidden = source.presentationOrigin(3, 1)
    source.snapshot?.inertNodes = [3]
    precondition(tapped(true) === page, "refused a press that made its own screen inert")
    source.snapshot?.inertNodes = []
    source.snapshot?.covered = [3]
    precondition(source.presentationOrigin(4, 1)(true) === page, "refused a native bar button")
    source.snapshot?.covered = [2]
    precondition(hidden(true) == nil, "presented from a covered route")
    precondition(tapped(false) === page, "a later cover retired the picker")
    source.snapshot?.covered = []
    let resolve = source.presentationOrigin(3, 1)
    let delayed = source.presentationOrigin(3, 1)
    source.snapshot?.generations[3] = 2
    precondition(resolve(true) === page, "replacement button lost the picker")
    source.snapshot?.generations[3] = nil
    precondition(resolve(false) === page, "pinned the replacement button")
    source.snapshot?.generations[2] = 2
    precondition(resolve(false) == nil, "changed drafts after presentation")
    precondition(delayed(true) == nil, "fell back above the route root")

    let a = SessionView()
    let b = SessionView()
    let first = UIViewController()
    let second = UIViewController()
    a.project(first)
    precondition(AppModuleHost.attached(to: a) == nil)
    let host = AppModuleHost.owned(by: a)
    _ = host.module(ExactModule.self)
    let other = AppModuleHost.owned(by: b).module(Observer.self) as! Observer
    a.project(first)
    precondition(first.navigationItem.prompt == nil && other.calls == 0)
    let observer = host.module(Observer.self) as! Observer
    a.project(first)
    precondition(first.navigationItem.prompt == "seen" && observer.calls == 1 && other.calls == 0)
    let next = host.module(Second.self) as! Second
    observer.onUpdate = { AppModuleHost.detach(from: a) }
    next.onUpdate = observer.onUpdate
    a.project(first)
    precondition(observer.calls + next.calls == 2 && observer.closed && next.closed)
    a.project(first)
    precondition(AppModuleHost.attached(to: a) == nil)
    b.project(second)
    precondition(second.navigationItem.prompt == "seen" && other.calls == 1 && !other.closed)
    AppModuleHost.detach(from: b)
    precondition(other.closed)
  }
}
