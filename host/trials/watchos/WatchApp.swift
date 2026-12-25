import CoreText
import SwiftUI
import WatchKit

private func measureText(
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ size: Float, _ width: Float,
  _ out: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  let text = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
  let font = CTFontCreateUIFontForLanguage(.system, CGFloat(size), nil)!
  let run = NSAttributedString(
    string: text, attributes: [.init(kCTFontAttributeName as String): font])
  let framesetter = CTFramesetterCreateWithAttributedString(run)
  let measured = CTFramesetterSuggestFrameSizeWithConstraints(
    framesetter, CFRange(), nil, CGSize(width: CGFloat(width), height: .greatestFiniteMagnitude),
    nil)
  let height = ceil(measured.height)
  out?.pointee = ExactSceneMetrics(
    width: Float(ceil(measured.width)), height: Float(height),
    baseline: Float(min(height, CTFontGetAscent(font))))
}

@MainActor
private final class WatchModel: ObservableObject {
  @Published private(set) var frame: WatchFrame?
  @Published private(set) var failure: String?
  private let driver = WatchDriver(
    plan: Bundle.main.bundleURL.appendingPathComponent("watch.plan"), measure: measureText)
  private var turn: Task<Void, Never>?
  private var wake: Task<Void, Never>?
  private var cues = WatchCues { cue in
    let haptic: WKHapticType =
      switch cue {
      case .click: .click
      case .success: .success
      case .notification: .notification
      case .failure: .failure
      }
    WKInterfaceDevice.current().play(haptic)
  }

  func setActive(_ active: Bool) {
    cues.active = active
    if active && frame != nil { post(.wake) }
  }

  // Enqueue in callback order even if the actor has yet to open the plan.
  func post(_ event: WatchEvent) {
    turn = Task { [weak self, previous = turn] in
      await previous?.value
      guard let self, failure == nil else { return }
      do {
        if let update = try await driver.send(event) { frame = update }
        follow(await driver.due())
        #if WATCH_SYNC
          if phone == nil { listen() }
        #endif
      } catch {
        failure = String(describing: error)
      }
    }
  }

  /// The continuous clock counts the time that the watch sleeps, so an overdue wake comes at once.
  private func follow(_ due: WatchDue) {
    cues.add(due.haptics)
    wake?.cancel()
    wake = nil
    guard due.wait.isFinite else { return }
    wake = Task { [weak self] in
      try? await Task.sleep(for: .milliseconds(due.wait), clock: .continuous)
      if !Task.isCancelled { self?.post(.wake) }
    }
  }

  #if WATCH_SYNC
    private var phone: PhoneLink?

    /// The session opens first, so that a state has somewhere to land.
    private func listen() {
      guard Bundle.main.object(forInfoDictionaryKey: "WKCompanionAppBundleIdentifier") != nil
      else { return }
      phone = PhoneLink { [weak self] states in
        // The main queue keeps the order of the phone's updates.
        DispatchQueue.main.async { MainActor.assumeIsolated { self?.post(.state(states)) } }
      }
    }
  #endif
}

private struct WatchContent: View {
  @StateObject private var model = WatchModel()
  @Environment(\.scenePhase) private var phase
  @ScaledMetric(relativeTo: .body) private var bodySize: CGFloat = 17

  var body: some View {
    GeometryReader { geometry in
      let size = WatchSize(
        width: Float(geometry.size.width), height: Float(geometry.size.height),
        font: Float(bodySize))
      ZStack {
        if let failure = model.failure {
          ScrollView { Text(verbatim: failure) }
        } else if let frame = model.frame {
          ScrollView {
            ZStack(alignment: .topLeading) {
              ForEach(frame.items) { item in
                control(item)
                  .font(.system(size: item.font))
                  .accessibilityLabel(Text(verbatim: item.name.isEmpty ? item.title : item.name))
                  .accessibilityHidden(item.hidden)
                  // watchOS sets a button's height and greatest width. Centre it in its box.
                  .frame(
                    width: item.frame.width, height: item.frame.height,
                    alignment: item.target == nil ? .leading : .center
                  )
                  .offset(x: item.frame.minX, y: item.frame.minY)
              }
            }
            .frame(
              width: geometry.size.width, height: frame.items.map(\.frame.maxY).max() ?? 0,
              alignment: .topLeading)
          }
        } else {
          ProgressView()
        }
      }
      .onChange(of: size, initial: true) { _, next in
        if next.width > 0 && next.height > 0 { model.post(.size(next)) }
      }
      .onChange(of: phase, initial: true) { _, next in model.setActive(next == .active) }
      .onChange(of: model.frame?.ack.revision) {
        if let frame = model.frame { model.post(.shown(frame.ack)) }
      }
    }
  }

  @ViewBuilder
  private func control(_ item: WatchItem) -> some View {
    if let target = item.target {
      Button {
        model.post(.press(target))
      } label: {
        Text(verbatim: item.title).frame(maxWidth: .infinity)
      }
      .disabled(!item.enabled)
    } else {
      Text(verbatim: item.title)
    }
  }
}

@main
struct WatchApp: App {
  var body: some Scene {
    WindowGroup { WatchContent() }
  }
}
