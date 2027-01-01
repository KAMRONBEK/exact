// watchOS has no display link. Coalesce latest-value samples on the main run loop.
import Foundation

@MainActor
public final class ExactTicket {
  private var work: Task<Void, Never>?

  init(_ delay: Duration, _ body: @escaping @MainActor () -> Void) {
    work = Task {
      try? await Task.sleep(for: delay)
      if !Task.isCancelled { body() }
    }
  }

  public func stop() { work?.cancel() }
  deinit { work?.cancel() }
}

@MainActor
public final class ExactModuleContext {
  #if WATCH_IMAGES
    let images = WatchImages()
  #endif
  public init() {}

  public func frames(_ body: @escaping @MainActor (Double) -> Void) -> ExactTicket {
    after(16) { body(ProcessInfo.processInfo.systemUptime * 1000) }
  }

  public func after(_ ms: Double, _ body: @escaping @MainActor () -> Void) -> ExactTicket {
    ExactTicket(.milliseconds(ms), body)
  }
}

@MainActor
open class ExactModule {
  public let context: ExactModuleContext
  public required init(context: ExactModuleContext) { self.context = context }
  open func destroy() {}
}
