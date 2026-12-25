import AppIntents
import ExactAppModules

#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

final class ProbeModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Probe.tag: Probe.factory { _, events in Probe(events: events) }]
  }
}

/// Asks every provider in the window for its selected entities.
final class Probe: LocalProbe_EntityProbe {
  private let anchor = ExactNativeView()
  override var view: ExactNativeView { anchor }

  override func perform(_ command: Command) throws {
    guard #available(iOS 18.4, macOS 15.4, *) else { throw CancellationError() }
    var root: ExactNativeView = anchor
    while let parent = root.superview { root = parent }
    try emitAnswered(selected(in: root).sorted().joined(separator: ","))
  }
}

@available(iOS 18.4, macOS 15.4, *)
@MainActor private func selected(in view: ExactNativeView) -> [String] {
  let own =
    view.appEntityUIElementProvider.map { provider in
      withSelectionRequest(view.bounds) { provider(view, $0) }
    } ?? []
  return own.filter(\.state.isSelected).map(\.identifier.identifier)
    + view.subviews.flatMap(selected)
}

/// AppIntents has no public initializer for the context it passes to a provider.
/// Clear its storage, then set the public fields at the offsets the system reports.
@available(iOS 18.4, macOS 15.4, *)
@MainActor private func withSelectionRequest<R>(
  _ bounds: CGRect, _ body: (AppEntityUIElementsContext) -> R
) -> R {
  typealias Context = AppEntityUIElementsContext
  let layout = MemoryLayout<Context>.self
  let raw = UnsafeMutableRawPointer.allocate(
    byteCount: layout.stride, alignment: layout.alignment)
  defer { raw.deallocate() }
  raw.initializeMemory(as: UInt8.self, repeating: 0, count: layout.stride)
  (raw + layout.offset(of: \.bounds)!).storeBytes(of: bounds, as: CGRect.self)
  (raw + layout.offset(of: \.requests)!).initializeMemory(
    as: Set<Context.ElementsRequest>.self, to: [.selected])
  let context = raw.assumingMemoryBound(to: Context.self)
  defer { context.deinitialize(count: 1) }
  return body(context.pointee)
}
