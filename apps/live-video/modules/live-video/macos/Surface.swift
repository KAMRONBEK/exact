import AVFoundation
import AppKit

final class VideoSurface: InputSurface {
  private let display = AVSampleBufferDisplayLayer()
  private var source: VideoSource?
  private var stream: VideoStream?
  private var consume: Task<Void, Never>?
  private var timeout: Timer?
  private var retry: Timer?
  private var paused = false
  private var stalledOnce = false
  var stallDeadline: Date? { timeout?.fireDate }
  var disconnected: (() -> Void)?
  var playing: ((CGSize) -> Void)?
  var stalled: ((String) -> Void)?

  override var isFlipped: Bool { true }

  override init(frame: NSRect) {
    super.init(frame: frame)
    wantsLayer = true
    layer?.backgroundColor = NSColor.black.cgColor
    display.videoGravity = .resizeAspect
    layer?.addSublayer(display)
    setAccessibilityElement(true)
    setAccessibilityRole(.image)
  }

  required init?(coder: NSCoder) { nil }

  func configure(source text: String, format: String, label: String, paused: Bool, rotation: Int64)
  {
    setAccessibilityLabel(label)
    let next = VideoSource(text, format: format)
    guard let next, [0, 90, 180, 270].contains(rotation) else {
      stop()
      stalled?("Supply an HTTPS or loopback video URL, mjpeg or avcc, and a quarter turn.")
      return
    }
    if source != next || self.paused != paused {
      disconnect()
      source = next
      self.paused = paused
      stalledOnce = false
    }
    self.rotation = Int(rotation)
    layoutPicture()
    reconcile()
  }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    NotificationCenter.default.removeObserver(
      self, name: NSWindow.didChangeOcclusionStateNotification, object: nil)
    NotificationCenter.default.removeObserver(
      self, name: NSWindow.didResignKeyNotification, object: nil)
    if let window {
      NotificationCenter.default.addObserver(
        self, selector: #selector(windowBlur(_:)),
        name: NSWindow.didResignKeyNotification, object: window)
      NotificationCenter.default.addObserver(
        self, selector: #selector(visibilityChanged(_:)),
        name: NSWindow.didChangeOcclusionStateNotification, object: window)
    }
    reconcile()
  }

  override func viewDidHide() {
    super.viewDidHide()
    disconnect()
  }

  override func viewDidUnhide() {
    super.viewDidUnhide()
    reconcile()
  }

  override func layout() {
    super.layout()
    layoutPicture()
    reconcile()
  }

  private func layoutPicture() {
    let swap = rotation % 180 != 0
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    display.bounds = swap ? CGRect(x: 0, y: 0, width: bounds.height, height: bounds.width) : bounds
    display.position = CGPoint(x: bounds.midX, y: bounds.midY)
    display.setAffineTransform(CGAffineTransform(rotationAngle: CGFloat(rotation) * .pi / 180))
    CATransaction.commit()
  }

  @objc private func windowBlur(_ note: Notification) { releaseInput() }

  @objc private func visibilityChanged(_ note: Notification) { reconcile() }

  private func reconcile() {
    guard let source, !paused, !isHiddenOrHasHiddenAncestor, !bounds.isEmpty,
      window?.occlusionState.contains(.visible) == true
    else {
      disconnect()
      return
    }
    guard stream == nil, retry == nil else { return }
    let next = VideoStream(source)
    stream = next
    armTimeout()
    consume = Task { [weak self, frames = next.frames] in
      for await frame in frames {
        guard !Task.isCancelled else { return }
        self?.present(frame)
      }
      if !Task.isCancelled { self?.lost("Stream interrupted") }
    }
  }

  private func present(_ frame: VideoFrame) {
    timeout?.fireDate = Date(timeIntervalSinceNow: 3)
    let renderer = display.sampleBufferRenderer
    if renderer.status == .failed { renderer.flush() }
    guard renderer.isReadyForMoreMediaData else { return }
    renderer.enqueue(frame.sample)
    if frame.size != videoSize {
      videoSize = frame.size
      stalledOnce = false
      playing?(videoSize)
    }
  }

  private func armTimeout() {
    let timer = Timer(timeInterval: 3, repeats: false) { [weak self] _ in
      MainActor.assumeIsolated { self?.lost("No video for three seconds") }
    }
    RunLoop.main.add(timer, forMode: .common)
    timeout = timer
  }

  private func lost(_ reason: String) {
    disconnect()
    let timer = Timer(timeInterval: 0.5, repeats: false) { [weak self] _ in
      MainActor.assumeIsolated {
        self?.retry = nil
        self?.reconcile()
      }
    }
    retry = timer
    RunLoop.main.add(timer, forMode: .common)
    if !stalledOnce {
      stalledOnce = true
      stalled?(reason)
    }
  }

  func stop() {
    source = nil
    disconnect()
  }

  private func disconnect() {
    retry?.invalidate()
    retry = nil
    guard stream != nil else { return }
    timeout?.invalidate()
    timeout = nil
    consume?.cancel()
    consume = nil
    stream = nil
    videoSize = .zero
    disconnected?()
    display.sampleBufferRenderer.flush(removingDisplayedImage: true)
  }
}
