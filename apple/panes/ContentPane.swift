import UIKit

@inline(__always) func applyControllerMinimum(
  _: some UIView, _: UInt32, _: UIViewController
) -> Bool { false }

@MainActor class ContentPane: UIViewController {
  fileprivate static let panesKey = unsafeBitCast(ContentPane.self, to: UnsafeRawPointer.self)
  weak var host: SessionView?
  var root: UInt32, generation: UInt32
  private let mounted: @MainActor (SessionView, UInt32) -> UIView?
  private let makePaneView: @MainActor () -> UIView
  fileprivate let ownerReport = OwnerReport()

  init(
    _ host: SessionView, _ root: UInt32, _ generation: UInt32,
    makePaneView: @escaping @MainActor () -> UIView = { UIView() },
    mounted: @escaping @MainActor (SessionView, UInt32) -> UIView?
  ) {
    (self.makePaneView, self.mounted, self.host, self.root, self.generation) = (
      makePaneView, mounted, host, root, generation
    )
    super.init(nibName: nil, bundle: nil)
    let panes =
      objc_getAssociatedObject(host, Self.panesKey) as? NSHashTable<ContentPane> ?? .weakObjects()
    objc_setAssociatedObject(host, Self.panesKey, panes, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    panes.add(self)
  }

  required init?(coder: NSCoder) { nil }

  // Search mounts its view on demand and reports from its own layout.
  var isSearchResult: Bool { false }

  override func loadView() {
    view = makePaneView()
    view.backgroundColor = .systemBackground
    view.clipsToBounds = true
    if isSearchResult { view.isHidden = true }
    watchOwnerEdge(view) { [weak self] in self?.report() }
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    if !isSearchResult { report() }
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    report(layout: true)
  }

  // UIKit can move a bar after it has laid out the pane.
  override func viewSafeAreaInsetsDidChange() {
    super.viewSafeAreaInsetsDidChange()
    view.setNeedsLayout()
  }

  override func viewLayoutMarginsDidChange() {
    super.viewLayoutMarginsDidChange()
    view.setNeedsLayout()
  }

  // UIKit can change bounds and insets in the same layout pass.
  func report(layout: Bool = false) {
    guard let host, !isSearchResult || root != 0, let view = viewIfLoaded, view.window != nil
    else { return }
    ownerReport.schedule(on: host, for: view, layout: layout) { [weak self] in self?.deliver() }
  }

  func deliver(publish: @MainActor (SessionView) -> Void = { $0.take() }) {
    guard ownerReport.pending else { return }
    ownerReport.pending = false
    guard let host, let session = host.session, view.window != nil,
      host.snapshot?.node(root)?.generation == generation, mounted(host, root) === view
    else { return }
    ownerReport.report(
      view, in: host, rect: view.safeAreaLayoutGuide.layoutFrame, node: root,
      generation: generation, session: session, publish: publish)
  }

  func releaseOwner() {
    (ownerReport.lastLayout, ownerReport.keyboard) = (nil, 0)
    let id = ExactContentOwnerId(node: root, generation: generation)
    DispatchQueue.main.async { [weak host, mounted] in
      guard let host, let session = host.session,
        host.snapshot?.node(id.node)?.generation == id.generation,
        mounted(host, id.node) == nil
      else { return }
      if exact_session_update_owner(session, id, nil) > 0 { host.take() }
    }
  }
}

@MainActor func measureContentPanes(_ host: SessionView) -> Bool {
  guard
    let panes = objc_getAssociatedObject(host, ContentPane.panesKey) as? NSHashTable<ContentPane>
  else { return false }
  var changed = false
  for pane in panes.allObjects where !pane.isSearchResult || pane.root != 0 {
    guard let view = pane.viewIfLoaded, view.window != nil else { continue }
    view.layoutIfNeeded()
    if pane.ownerReport.keyboard != host.ownerKeyboardDepth(view) {
      pane.ownerReport.pending = true
    }
    pane.deliver { _ in changed = true }
  }
  return changed
}
