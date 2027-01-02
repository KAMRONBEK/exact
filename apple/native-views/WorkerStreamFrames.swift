@MainActor
func scheduleLibraryStreamFrame(
  _ pacer: AnyObject?, _ worker: UnsafeMutableRawPointer, _ flush: @escaping @MainActor () -> Bool
) {
  guard exact_mac_calls_has_pending_latest(worker) else { return }
  (pacer as? ExactStreamFramePacer)?.schedule(flush)
}

@MainActor
func pumpLibraryStreamFrame(_ worker: UnsafeMutableRawPointer, _ session: UnsafeMutableRawPointer)
  -> Bool
{
  exact_mac_calls_pump_frame(worker, session)
}

@MainActor
func hasPendingLibraryLatestStream(_ worker: UnsafeMutableRawPointer) -> Bool {
  exact_mac_calls_has_pending_latest(worker)
}
