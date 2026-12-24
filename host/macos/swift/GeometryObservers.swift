import AppKit

class SessionViewBase: NSView {
  let geometryObservers = GeometryObservers()

  override func setFrameSize(_ newSize: NSSize) {
    let previous = bounds.size
    super.setFrameSize(newSize)
    viewportChanged(from: previous)
  }

  override func setBoundsSize(_ newSize: NSSize) {
    let previous = bounds.size
    super.setBoundsSize(newSize)
    viewportChanged(from: previous)
  }

  private func viewportChanged(from previous: NSSize) {
    if previous != bounds.size, let host = self as? SessionView {
      geometryObservers.moved(host, nil)
    }
  }
}
