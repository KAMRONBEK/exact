#if canImport(UIKit)
  // UIKit tracks the traits read in layoutSubviews, including those that a font reads
  // through UITraitCollection.current. Each cached offer needs its own set of reads.
  @MainActor final class NativeTraitReader: UIView {
    var measure: (() -> Void)?
    var changed = false

    override func layoutSubviews() {
      super.layoutSubviews()
      if let measure {
        traitCollection.performAsCurrent(measure)
        changed = false
      } else {
        changed = true
      }
    }
  }
#endif

@MainActor private final class NativeDestination {
  private static let token = NSObject()
  static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
  weak var view: SessionView?
  let raw: UnsafeMutableRawPointer

  #if canImport(UIKit)
    private var traits: UITraitCollection
    var opening = false
    private let readerHost = UIView()
    private var readers: [UInt64: NativeTraitReader] = [:]
  #else
    private var appearance: NSAppearance
  #endif

  init(_ view: SessionView, _ raw: UnsafeMutableRawPointer) {
    self.view = view
    self.raw = raw
    #if canImport(UIKit)
      traits = view.traitCollection
      if #available(iOS 17, *) {
        view.registerForTraitChanges([
          UITraitPreferredContentSizeCategory.self, UITraitLegibilityWeight.self,
          UITraitDisplayScale.self, UITraitLayoutDirection.self,
          UITraitHorizontalSizeClass.self, UITraitVerticalSizeClass.self,
        ]) { (view: SessionView, _: UITraitCollection) in view.setNeedsLayout() }
      }
    #else
      appearance = view.effectiveAppearance
    #endif
  }

  func measure(_ slot: UInt64, _ body: @escaping () -> Void) {
    guard let view else { return }
    #if canImport(UIKit)
      if #available(iOS 18, *) {
        let reader = readers[slot] ?? NativeTraitReader()
        if reader.superview == nil {
          if readerHost.superview == nil {
            readerHost.isHidden = true
            readerHost.isUserInteractionEnabled = false
            view.addSubview(readerHost)
            view.reordered(view)
          }
          readerHost.addSubview(reader)
          readers[slot] = reader
        }
        reader.measure = body
        reader.setNeedsLayout()
        reader.layoutIfNeeded()
        reader.measure = nil
      } else {
        view.traitCollection.performAsCurrent(body)
      }
    #else
      view.effectiveAppearance.performAsCurrentDrawingAppearance(body)
    #endif
  }

  func retire(_ slot: UInt64) {
    #if canImport(UIKit)
      readers.removeValue(forKey: slot)?.removeFromSuperview()
    #endif
  }

  #if canImport(UIKit)
    func dispose() {
      readerHost.removeFromSuperview()
      readers.removeAll()
    }
  #endif

  func changed(_ slot: UInt64) -> Bool {
    #if canImport(UIKit)
      if #available(iOS 18, *) { return readers[slot]?.changed ?? true }
    #endif
    return true
  }

  func refresh(_ view: SessionView) {
    guard view.session == raw else { return }
    #if canImport(UIKit)
      let next = view.traitCollection
      if opening {
        guard view.superview != nil else { return }
        opening = false
        traits = next
        view.open("/", launching: true)
        return
      }
      guard traits !== next else { return }
      guard
        traits.preferredContentSizeCategory != next.preferredContentSizeCategory
          || traits.legibilityWeight != next.legibilityWeight
          || traits.displayScale != next.displayScale
          || traits.layoutDirection != next.layoutDirection
          || traits.horizontalSizeClass != next.horizontalSizeClass
          || traits.verticalSizeClass != next.verticalSizeClass
      else { return }
      traits = next
      if #available(iOS 18, *) {
        for reader in readers.values { reader.layoutIfNeeded() }
        guard readers.values.contains(where: { $0.changed }) else { return }
      }
    #else
      guard appearance !== view.effectiveAppearance else { return }
      appearance = view.effectiveAppearance
    #endif
    let updated = updateNativeDestination(raw, nil)
    #if canImport(UIKit)
      // Hidden leaves may not receive another width during this refresh.
      for reader in readers.values { reader.changed = false }
    #endif
    if updated { view.take() }
  }
}

#if canImport(UIKit)
  @MainActor func defersNativeOpening(_: SessionView) -> Bool { true }

  @MainActor func disposeNativeDestination(_ view: SessionView) {
    (objc_getAssociatedObject(view, NativeDestination.key) as? NativeDestination)?.dispose()
    objc_setAssociatedObject(view, NativeDestination.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
#endif

@MainActor func refreshNativeDestination(_ view: SessionView) {
  (objc_getAssociatedObject(view, NativeDestination.key) as? NativeDestination)?.refresh(view)
}

@MainActor func attachNativeDestination(
  _ view: SessionView, _ raw: UnsafeMutableRawPointer, opening: Bool = false
) {
  if let old = objc_getAssociatedObject(view, NativeDestination.key) as? NativeDestination,
    old.raw == raw
  {
    #if canImport(UIKit)
      old.opening = false
    #endif
    return
  }
  let destination = NativeDestination(view, raw)
  #if canImport(UIKit)
    destination.opening = opening
  #endif
  objc_setAssociatedObject(
    view, NativeDestination.key, destination, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  var host = ExactNativeDestination(
    owner: Unmanaged.passRetained(destination).toOpaque(),
    fit: { owner, slot, tag, n, props, count, width, baseline in
      MainActor.assumeIsolated {
        let destination = Unmanaged<NativeDestination>.fromOpaque(owner!).takeUnretainedValue()
        var height: Float = 0
        destination.measure(slot) {
          height = exactMeasureNative(tag!, n, props!, count, width, baseline!)
        }
        return height
      }
    },
    changed: { owner, slot in
      MainActor.assumeIsolated {
        Unmanaged<NativeDestination>.fromOpaque(owner!).takeUnretainedValue().changed(slot)
      }
    },
    retire: { owner, slot in
      MainActor.assumeIsolated {
        Unmanaged<NativeDestination>.fromOpaque(owner!).takeUnretainedValue().retire(slot)
      }
    },
    release: { owner in Unmanaged<NativeDestination>.fromOpaque(owner!).release() })
  // The opening path takes its first revision once the host has installed its inputs.
  if updateNativeDestination(raw, &host), (view.snapshot?.header.revision ?? 0) > 0 { view.take() }
}
