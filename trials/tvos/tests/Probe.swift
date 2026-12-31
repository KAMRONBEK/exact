import UIKit

let gameSurface = "world"

@MainActor
func makeWorld(_ frame: CGRect) -> WorldView {
  ProcessInfo.processInfo.arguments.contains("-frames")
    ? Probe(frame: frame) : WorldView(frame: frame)
}

@MainActor
final class Probe: WorldView {
  private var paused: UInt64?
  private var returning: UInt64?
  private var visiblePause: UInt64?

  // A real background transition can stop drawable delivery even if the host
  // forgets to suspend. Exercise the same notification with a visible layer.
  private func checkSuspension(_ scene: UIWindowScene) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while frameCount < 2 || scene.activationState != .foregroundActive {
      guard ContinuousClock.now < deadline else { return }
      try await Task.sleep(for: .milliseconds(16))
    }
    NotificationCenter.default.post(name: UIScene.didEnterBackgroundNotification, object: scene)
    defer {
      NotificationCenter.default.post(name: UIScene.willEnterForegroundNotification, object: scene)
      paused = nil
      returning = nil
    }
    try await Task.sleep(for: .milliseconds(600))
    if let paused { visiblePause = frameCount - paused }
    accessibilityIdentifier = "frames"
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard let scene = window?.windowScene else { return }
    Task { try await checkSuspension(scene) }
    isAccessibilityElement = true
    NotificationCenter.default.addObserver(
      self, selector: #selector(background), name: UIScene.didEnterBackgroundNotification,
      object: scene)
    NotificationCenter.default.addObserver(
      self, selector: #selector(foreground), name: UIScene.willEnterForegroundNotification,
      object: scene)
  }

  @objc private func background() {
    // Allow the frame already on the GPU to finish.
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
      self?.paused = self?.frameCount
    }
  }

  @objc private func foreground() {
    returning = frameCount
  }

  override var accessibilityValue: String? {
    get {
      let size = metalLayer.drawableSize
      return
        "\(Int(size.width)) \(Int(size.height)) \(frameCount) \(paused ?? 0) \(returning ?? 0) \(visiblePause ?? UInt64.max)"
    }
    set {}
  }
}
