import Foundation

private final class AccountStreamFrames {
  let pacer: ExactStreamFramePacer

  @MainActor init(_ view: SessionView) {
    pacer = ExactStreamFramePacer(presenter: view)
  }

  deinit { cancelLibraryStreamFrame(pacer) }
}

@MainActor func scheduleAccountStreamFrame(_ view: SessionView?) {
  guard let view, let raw = view.session, exact_account_view_has_pending_latest(raw) else { return }
  let key = unsafeBitCast(AccountStreamFrames.self, to: UnsafeRawPointer.self)
  let frames: AccountStreamFrames
  if let existing = objc_getAssociatedObject(view, key) as? AccountStreamFrames {
    frames = existing
  } else {
    frames = AccountStreamFrames(view)
    objc_setAssociatedObject(view, key, frames, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  frames.pacer.schedule { [weak view] in
    guard let view, let session = view.session, session == raw else { return false }
    guard exact_account_view_calls_pump_frame(session) else { return false }
    view.take()
    return view.session == session && exact_account_view_has_pending_latest(session)
  }
}
