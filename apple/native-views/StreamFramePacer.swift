// Display-frame pacing for compiled-code `latest-value` streams on Apple hosts (LLP 1279 step 5c).
// Links only when the app uses compiled streams (P9); zero process-wide mutable state (P12).
import Dispatch
import Foundation
import QuartzCore

#if os(iOS)
  import UIKit
#elseif os(macOS)
  import AppKit
#endif

private let hiddenFallbackDelay: DispatchTimeInterval = .milliseconds(50)

@MainActor
final class ExactStreamFramePacer: NSObject {
  private weak var presenter: AnyObject?
  private var displayLink: CADisplayLink?
  private var fallback: DispatchWorkItem?
  private var flush: (@MainActor () -> Bool)?
  private var observer: NSObjectProtocol?
  private var closed = false

  init(presenter: AnyObject?) {
    self.presenter = presenter
    super.init()
    installVisibilityObserver()
  }

  private func installVisibilityObserver() {
    #if os(iOS)
      observer = NotificationCenter.default.addObserver(
        forName: UIScene.didEnterBackgroundNotification, object: nil, queue: .main
      ) { [weak self] _ in
        MainActor.assumeIsolated { self?.visibilityChanged() }
      }
    #elseif os(macOS)
      observer = NotificationCenter.default.addObserver(
        forName: NSWindow.didChangeOcclusionStateNotification, object: nil, queue: .main
      ) { [weak self] _ in
        MainActor.assumeIsolated { self?.visibilityChanged() }
      }
    #endif
  }

  private func isVisible() -> Bool {
    #if os(iOS)
      guard let view = presenter as? UIView, let scene = view.window?.windowScene else {
        return false
      }
      return scene.activationState == .foregroundActive
    #elseif os(macOS)
      guard let view = presenter as? NSView, let window = view.window else { return false }
      return window.occlusionState.contains(.visible)
    #else
      return false
    #endif
  }

  private func visibilityChanged() {
    guard !closed, flush != nil else { return }
    if !isVisible(), displayLink != nil {
      invalidateLink()
      armFallback()
    } else if isVisible(), fallback != nil {
      fallback?.cancel()
      fallback = nil
      armDisplayLink()
    }
  }

  func schedule(_ flush: @escaping @MainActor () -> Bool) {
    guard !closed else { return }
    self.flush = flush
    guard displayLink == nil, fallback == nil else { return }
    if isVisible() {
      armDisplayLink()
    } else {
      armFallback()
    }
  }

  private func armDisplayLink() {
    #if os(iOS)
      let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
      // An iPhone presents above 60 Hz only for a link that asks for it.
      if let screen = (presenter as? UIView)?.window?.screen {
        let rate = Float(screen.maximumFramesPerSecond)
        link.preferredFrameRateRange = CAFrameRateRange(
          minimum: min(60, rate), maximum: rate, preferred: rate)
      }
      link.add(to: .main, forMode: .common)
      displayLink = link
    #elseif os(macOS)
      guard let view = presenter as? NSView, view.window != nil else {
        armFallback()
        return
      }
      let link = view.displayLink(target: self, selector: #selector(tick(_:)))
      link.add(to: .main, forMode: .common)
      displayLink = link
    #else
      armFallback()
    #endif
  }

  private func armFallback() {
    guard fallback == nil else { return }
    let work = DispatchWorkItem { [weak self] in
      MainActor.assumeIsolated { self?.fireFallback() }
    }
    fallback = work
    DispatchQueue.main.asyncAfter(deadline: .now() + hiddenFallbackDelay, execute: work)
  }

  @objc private func tick(_ link: CADisplayLink) {
    guard !closed, displayLink === link else {
      link.invalidate()
      return
    }
    guard let flush else {
      invalidateLink()
      return
    }
    let more = flush()
    if closed || !more {
      invalidateLink()
      self.flush = nil
    } else if !isVisible() {
      invalidateLink()
      armFallback()
    }
  }

  private func fireFallback() {
    fallback = nil
    guard !closed, let flush else { return }
    let more = flush()
    if closed || !more {
      self.flush = nil
    } else if isVisible() {
      armDisplayLink()
    } else {
      armFallback()
    }
  }

  private func invalidateLink() {
    displayLink?.invalidate()
    displayLink = nil
  }

  func cancel() {
    closed = true
    flush = nil
    invalidateLink()
    fallback?.cancel()
    fallback = nil
    if let observer {
      NotificationCenter.default.removeObserver(observer)
      self.observer = nil
    }
  }
}

func makeLibraryStreamPacer(_ presenter: AnyObject?) -> AnyObject? {
  MainActor.assumeIsolated { ExactStreamFramePacer(presenter: presenter) }
}

func cancelLibraryStreamFrame(_ pacer: AnyObject?) {
  guard let pacer = pacer as? ExactStreamFramePacer else { return }
  if Thread.isMainThread {
    MainActor.assumeIsolated { pacer.cancel() }
  } else {
    DispatchQueue.main.async { pacer.cancel() }
  }
}
