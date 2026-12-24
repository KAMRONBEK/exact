import UIKit

typealias HistoryPops = [ObjectIdentifier: HistoryPop]

// A history choice can remove several controllers before UIKit calls didShow.
// Carry the displayed visits across that interval, including a delayed or cancelled slide.
@MainActor
struct HistoryPop {
  private let shown: ExactSceneAcknowledgement
  private let outlet: UInt32
  private let source, destination: UInt64
  private weak var page: UIViewController?

  init?(
    _ host: SessionView, _ stack: (UInt32, [ExactSceneEntry]), _ page: UIViewController,
    _ change: UIViewControllerTransitionCoordinator?, _ animated: Bool
  ) {
    let (outlet, entries) = stack
    guard let header = host.snapshot?.header, let top = entries.last,
      let target = entries.dropLast().last(where: { host.controllers[$0.visit] === page }),
      target.visit != entries.dropLast().last?.visit,
      let from = host.controllers[top.visit],
      !animated
        || (change?.viewController(forKey: .from) === from
          && change?.viewController(forKey: .to) === page)
    else { return nil }
    shown = ExactSceneAcknowledgement(
      session: header.session, revision: header.revision, generation: header.generation)
    (self.outlet, source, destination, self.page) = (outlet, top.visit, target.visit, page)
  }

  // A duplicate didShow can precede the traversal's publication.
  static func isAncestor(
    _ host: SessionView, _ entries: [ExactSceneEntry], _ page: UIViewController
  )
    -> Bool
  {
    entries.dropLast(2).contains { host.controllers[$0.visit] === page }
  }

  private func reject(_ host: SessionView) {
    settleBarSelection(host, false)
    host.reconcileEntriesWithoutAnimation()
  }

  func finish(
    _ host: SessionView, _ current: UInt32, _ entries: [ExactSceneEntry],
    _ controller: UIViewController
  ) {
    guard let header = host.snapshot?.header,
      shown.session == header.session, shown.generation == header.generation,
      shown.revision == header.revision, current == outlet, entries.last?.visit == source,
      page === controller, host.controllers[destination] === controller,
      let target = entries.dropLast(2).lastIndex(where: { $0.visit == destination })
    else { return reject(host) }
    if entries[(target + 1)...].contains(where: { $0.backGuarded }) { return reject(host) }
    if host.interceptBack(outlet) { return }
    guard let session = host.session else { return reject(host) }
    guard exact_session_traverse(session, shown, outlet, source, destination) else {
      host.refuse(host.sessionError())
      return reject(host)
    }
    // Queue admission can succeed even when a newer edit prevents the traversal.
    host.runPosted { [weak host, weak nav = controller.navigationController] _ in
      guard let host, host.session == session, let nav, nav.topViewController === page,
        host.popStack(nav)?.1.last?.visit == source
      else { return }
      reject(host)
    }
  }
}
