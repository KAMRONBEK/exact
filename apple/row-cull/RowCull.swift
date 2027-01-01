import UIKit

// A layer keeps the identity of the list that hid it, even if the list goes away.
// A scene write takes visibility back until the next layout (LLP 1172.002 E6).
extension SceneBox {
  override var isHidden: Bool {
    get { super.isHidden && RowCull.owner(layer) == nil }
    set {
      RowCull.release(layer)
      super.isHidden = newValue
    }
  }
}
extension SceneControl {
  override var isHidden: Bool {
    get { super.isHidden && RowCull.owner(layer) == nil }
    set {
      RowCull.release(layer)
      super.isHidden = newValue
    }
  }
}

@MainActor final class RowCull {
  private static let token = NSObject()
  private static func key() -> UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
  }

  private weak var scroll: SceneScroll?
  private let hidden = NSHashTable<CALayer>.weakObjects()
  private var pictures = 0
  private var explained = false

  static func owner(_ object: NSObject) -> RowCull? {
    objc_getAssociatedObject(object, key()) as? RowCull
  }

  static func release(_ layer: CALayer) {
    guard let previous = owner(layer) else { return }
    previous.hidden.remove(layer)
    objc_setAssociatedObject(layer, key(), nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  private func show(_ layer: CALayer) {
    Self.release(layer)
    layer.isHidden = false
  }

  // A box without a view shares a parent with layers outside the picture.
  // Reveal just the part about to draw. A prior item can have triggered layout.
  static func showForPicture(_ layer: CALayer) {
    guard let list = owner(layer) else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    list.show(layer)
    CATransaction.commit()
    list.scroll?.setNeedsLayout()
  }

  private static func lists(_ host: SessionView) -> NSHashTable<RowCull>? {
    objc_getAssociatedObject(host, key()) as? NSHashTable<RowCull>
  }

  static func attached(_ scroll: SceneScroll) -> RowCull? {
    if let existing = owner(scroll) { return existing }
    guard let host = scroll.host else { return nil }
    let list = RowCull()
    list.scroll = scroll
    let active = lists(host) ?? NSHashTable<RowCull>.weakObjects()
    active.add(list)
    objc_setAssociatedObject(host, key(), active, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    objc_setAssociatedObject(scroll, key(), list, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return list
  }

  func layout(_ scroll: SceneScroll) {
    guard pictures == 0 else { return }
    let port = scroll.bounds
    let inset = scroll.adjustedContentInset
    let down = scroll.contentSize.height + inset.top + inset.bottom - port.height
    let across = scroll.contentSize.width + inset.left + inset.right - port.width
    guard down > 1 && down > across else {
      showAll()
      if rowCullDevelopment && !explained && !port.isEmpty && scroll.contentSize.height > 0 {
        explained = true
        let reason =
          down <= 1 ? "no vertical travel" : "sideways travel equals or exceeds vertical travel"
        NSLog(
          "Exact apple.cullRows skipped scroll %ld (%@). Check the list height and row widths.",
          scroll.tag, reason)
      }
      return
    }

    let band = port.insetBy(dx: 0, dy: -200)
    var kept = Set<ObjectIdentifier>()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    func walk(_ layer: CALayer, _ depth: Int) {
      for child in layer.sublayers ?? [] {
        let view = child.delegate as? UIView
        guard view == nil || view is SceneBox || view is SceneControl else { continue }
        // Children of a moving section are placed where it lands.
        guard child.animationKeys() == nil else { continue }
        let frame = child.convert(child.bounds, to: scroll.layer)
        let previous = child.isHidden ? Self.owner(child) : nil
        if frame.maxY < band.minY || frame.minY > band.maxY {
          guard previous != nil || !child.isHidden else { continue }
          if previous !== self {
            previous?.hidden.remove(child)
            hidden.add(child)
            objc_setAssociatedObject(child, Self.key(), self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            child.isHidden = true
          }
          kept.insert(ObjectIdentifier(child))
        } else {
          if previous != nil { show(child) }
          // A paint layer owns its decorations. Only views contain rows.
          if view != nil && frame.height > band.height, depth < 4 { walk(child, depth + 1) }
        }
      }
    }
    walk(scroll.layer, 0)
    for layer in hidden.allObjects where !kept.contains(ObjectIdentifier(layer)) {
      show(layer)
    }
  }

  private func showAll() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    for layer in hidden.allObjects { show(layer) }
    CATransaction.commit()
  }

  static func afterApply(_ host: SessionView) {
    for list in lists(host)?.allObjects ?? [] {
      if let scroll = list.scroll, scroll.window != nil {
        scroll.setNeedsLayout()
      } else {
        list.showAll()
      }
    }
  }

  // Drawing can lay out other lists in this window. Pause only ancestors and
  // descendants of the picture, including lists awaiting their first layout.
  static func pause(_ view: UIView) -> () -> Void {
    var paused: [RowCull] = []
    func include(_ view: UIView) {
      guard let scroll = view as? SceneScroll, let list = attached(scroll) else { return }
      paused.append(list)
      list.pictures += 1
      list.showAll()
    }
    var parent = view.superview
    while let ancestor = parent {
      include(ancestor)
      parent = ancestor.superview
    }
    func visit(_ view: UIView) {
      include(view)
      for child in view.subviews { visit(child) }
    }
    visit(view)
    return {
      for list in paused {
        list.pictures -= 1
        list.scroll?.setNeedsLayout()
      }
    }
  }
}
