import UIKit

extension SceneContent {
  /// A tab shown for the first time gets its bar after its page has a place. Under a bar as high as
  /// the last tab's, the document ends at its old size and no revision moves the page.
  func followOrigin(_ host: SessionView) {
    guard window != nil else { return }
    let id = UInt32(clamping: tag)
    let entry = host.entryByNode[id]
    let outlet = host.viewportOutlet
    let stack = outlet.flatMap { host.navigation[$0] }
    let ownsViewport = stack?.topViewController?.viewIfLoaded === self
    guard entry?.modal_group == 0 || ownsViewport else { return }
    let origin = entry.map(host.entryContent)?.origin ?? host.contentRect.origin
    guard origin != pageOrigin else { return }
    guard !host.applyingRevision else {
      return DispatchQueue.main.async { [weak self] in self?.setNeedsLayout() }
    }
    UIView.performWithoutAnimation {
      if entry != nil { host.framePage(id) }
      // The top visit can still be waiting for its node. Its bar already moves
      // the content beside the page and the retained pages underneath it.
      if ownsViewport, let outlet, let stack {
        for child in host.snapshot?.children(outlet) ?? [] where host.entryByNode[child] == nil {
          host.framePage(child)
        }
        for page in stack.viewControllers.dropLast() {
          guard let content = page.viewIfLoaded as? SceneContent, content.tag != 0 else { continue }
          host.framePage(UInt32(clamping: content.tag))
        }
      }
    }
    pageOrigin = origin
  }
}

extension SessionView {
  fileprivate func framePage(_ id: UInt32) {
    mount(id, ordering: false)
    if views[id] == nil { snapshot?.children(id).forEach(framePage) }
  }
}
