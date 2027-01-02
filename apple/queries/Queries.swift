import Foundation

extension SessionView: AppWorkerOwner {
  private var queryKey: UnsafeRawPointer {
    unsafeBitCast(AppWorker.self, to: UnsafeRawPointer.self)
  }

  fileprivate var queries: AppWorker? {
    get { objc_getAssociatedObject(self, queryKey) as? AppWorker }
    set {
      objc_setAssociatedObject(self, queryKey, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  var servicesPresenter: AnyObject? { self }

  func workerDidWake(_ wake: AppWorker.Wake, refused: Bool) {
    guard queries?.wake === wake else { return }
    if refused { return refuse("Cannot run the bundled app bytecode") }
    take()
  }
}

@MainActor func installQueriesWorker(
  _ view: SessionView, origin: UnsafeMutableRawPointer? = nil, code: Data = Data()
) {
  view.queries = AppWorker(owner: view, app: origin, plan: .init(start: nil, count: 0), ibc: code)
  if view.queries == nil {
    view.refuse("The app worker could not start. Reopen this screen.")
  }
}

@MainActor func installIbexCarrier(_ screen: ScreenController, _ view: SessionView) {
  installQueriesWorker(view)
}

@MainActor func closeIbexCarrierHost(_ view: SessionView) {
  view.queries = nil
}

@MainActor func pumpQueries(_ view: SessionView) -> Bool {
  guard let session = view.session, let worker = view.queries else { return false }
  if !exact_mac_calls_pump(worker.raw, session) {
    view.queries = nil
    view.refuse("The app worker stopped. Reopen this screen.")
    return false
  }
  worker.scheduleStreamFrame { [weak view] in
    guard let view, let session = view.session, let worker = view.queries else { return false }
    if !pumpLibraryStreamFrame(worker.raw, session) {
      view.queries = nil
      view.refuse("The app worker stopped. Reopen this screen.")
      return false
    }
    view.take()
    return view.queries.map { hasPendingLibraryLatestStream($0.raw) } ?? false
  }
  return false
}
