import CoreText
import SwiftUI
import UIKit
import WatchKit

#if WATCH_PUSH
  import WatchExactNotifications
#endif

@MainActor
private final class WatchModel: ObservableObject {
  @Published private(set) var frame: WatchFrame?
  @Published private(set) var failure: String?
  private let driver: WatchDriver
  #if WATCH_MODULES
    private let modules = WatchModules()
  #endif
  private var turn: Task<Bool, Never>?
  private var wake: Task<Void, Never>?
  #if WATCH_APP_STREAMS
    private var streamFrame: Task<Void, Never>?
  #endif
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

  /// The session opens at the screen's size, so the first `body` draws the first frame. The
  /// layout's size follows as a resize.
  #if WATCH_APP_SERVICES
    init(servicesDelegate: AnyObject? = nil) {
      let bounds = WKInterfaceDevice.current().screenBounds
      let size = WatchSize(
        width: Float(bounds.width), height: Float(bounds.height),
        font: Float(UIFontMetrics(forTextStyle: .body).scaledValue(for: 17)))
      driver = WatchDriver(
        plan: Bundle.main.bundleURL.appendingPathComponent("watch.plan"), measure: measureText,
        size: size, servicesDelegate: servicesDelegate)
      #if WATCH_APP_CODE
        driver.onWake { [weak self] in
          Task { @MainActor in self?.post(.library) }
        }
      #endif
      frame = driver.initial
    }
  #else
    init() {
      let bounds = WKInterfaceDevice.current().screenBounds
      let size = WatchSize(
        width: Float(bounds.width), height: Float(bounds.height),
        font: Float(UIFontMetrics(forTextStyle: .body).scaledValue(for: 17)))
      driver = WatchDriver(
        plan: Bundle.main.bundleURL.appendingPathComponent("watch.plan"), measure: measureText,
        size: size)
      #if WATCH_APP_CODE
        driver.onWake { [weak self] in
          Task { @MainActor in self?.post(.library) }
        }
      #endif
      frame = driver.initial
    }
  #endif

  func setActive(_ active: Bool) {
    cues.active = active
    if active && frame != nil { post(.wake) }
  }

  func post(_ event: WatchEvent) {
    _ = enqueue { driver in (try await driver.send(event), true) }
  }

  // Samples wait their turn with presses and wakes, including the turn that retires a stream.
  private func enqueue(
    _ send: @escaping @MainActor (WatchDriver) async throws -> (WatchFrame?, Bool)
  ) -> Task<Bool, Never> {
    let next = Task { [weak self, previous = turn] in
      _ = await previous?.value
      guard let self, failure == nil else { return false }
      do {
        let (update, accepted) = try await send(driver)
        if let update { frame = update }
        follow(await driver.due())
        #if WATCH_SYNC
          if phone == nil { listen() }
          phone?.send()
        #endif
        return accepted
      } catch {
        failure = String(describing: error)
        #if WATCH_MODULES
          modules.close()
        #endif
        return false
      }
    }
    turn = next
    return next
  }

  /// The continuous clock counts the time that the watch sleeps, so an overdue wake comes at once.
  private func follow(_ due: WatchDue) {
    #if WATCH_MODULES
      modules.run(due.requests) { [weak self] reply in
        await self?.enqueue { driver in try await driver.reply(reply) }.value ?? false
      }
    #endif
    #if WATCH_APP_STREAMS
      // watchOS has no CADisplayLink. Keep one deadline even if samples keep arriving.
      if due.hasLatest && streamFrame == nil {
        streamFrame = Task { [weak self] in
          try? await Task.sleep(for: .milliseconds(16))
          self?.streamFrame = nil
          self?.post(.streamFrame)
        }
      }
    #endif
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
      guard let info = Bundle.main.infoDictionary, let app = info["ExactApp"] as? String,
        let send = info["ExactSend"] as? [String], let receive = info["ExactReceive"] as? [String]
      else { return }
      phone = PhoneLink(app: app, send: send, receive: receive)
      phone?.receive = { [weak self] states in self?.post(.state(states)) }
    }
  #endif
}

private struct WatchContent: View {
  #if WATCH_APP_SERVICES
    @StateObject private var model: WatchModel
  #else
    @StateObject private var model = WatchModel()
  #endif
  @Environment(\.scenePhase) private var phase
  @ScaledMetric(relativeTo: .body) private var bodySize: CGFloat = 17

  #if WATCH_APP_SERVICES
    init(servicesDelegate: AnyObject? = nil) {
      _model = StateObject(wrappedValue: WatchModel(servicesDelegate: servicesDelegate))
    }
  #endif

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
                  .font(Font(watchFont(item.font, item.weight)))
                  .accessibilityLabel(Text(verbatim: item.name.isEmpty ? item.title : item.name))
                  .accessibilityHidden(item.hidden)
                  // watchOS sets a button's height and greatest width. Centre it in its box.
                  .frame(
                    width: item.frame.width, height: item.frame.height,
                    alignment: item.target == nil ? .leading : .center
                  )
                  .offset(x: item.frame.minX, y: item.frame.minY)
                  .zIndex(Double(item.rank))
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
      // The session holds back every later frame until this one is acknowledged, and the first
      // frame is there before the view appears.
      .onChange(of: model.frame?.ack.revision, initial: true) {
        if let frame = model.frame { model.post(.shown(frame.ack)) }
      }
    }
  }

  @ViewBuilder
  private func control(_ item: WatchItem) -> some View {
    if let symbol = item.symbol {
      Image(systemName: symbol).resizable().scaledToFit().foregroundColor(item.colour.map(color))
    } else if let progress = item.progress {
      ProgressView(value: progress).progressViewStyle(.linear)
    } else if let target = item.target {
      Button {
        model.post(.press(target))
      } label: {
        label(item).frame(maxWidth: .infinity)
      }
      .disabled(!item.enabled)
    } else {
      label(item)
    }
  }

  private func label(_ item: WatchItem) -> Text {
    let text = Text(verbatim: item.title)
    guard let rgba = item.colour else { return text }
    return text.foregroundColor(color(rgba))
  }

  private func color(_ rgba: UInt32) -> Color {
    Color(
      .sRGB, red: Double(rgba >> 24) / 255,
      green: Double(rgba >> 16 & 255) / 255, blue: Double(rgba >> 8 & 255) / 255,
      opacity: Double(rgba & 255) / 255)
  }
}

#if WATCH_APP_SERVICES || WATCH_APP_TRANSFERS || WATCH_PUSH
  final class WatchAppDelegate: NSObject, WKApplicationDelegate {
    #if WATCH_PUSH
      func didRegisterForRemoteNotifications(withDeviceToken token: Data) {
        exactWatchRegistration(.success(token))
      }

      func didFailToRegisterForRemoteNotificationsWithError(_ error: Error) {
        exactWatchRegistration(.failure(error))
      }
    #endif

    func handle(_ backgroundTasks: Set<WKRefreshBackgroundTask>) {
      for task in backgroundTasks {
        #if WATCH_APP_TRANSFERS
          if let transfer = task as? WKURLSessionRefreshBackgroundTask {
            transfer.expirationHandler = exactHandleLibraryTransferEvents(
              WKApplication.shared(), identifier: transfer.sessionIdentifier
            ) {
              transfer.expirationHandler = nil
              transfer.setTaskCompletedWithSnapshot(false)
            }
            continue
          }
        #endif
        #if WATCH_APP_BACKGROUND
          ExactLibraryServicesHost.handleWatchBackgroundTasks(
            [task], invoke: exactWatchRunBackground)
        #else
          task.setTaskCompletedWithSnapshot(false)
        #endif
      }
    }

    #if WATCH_APP_SERVICES
      private let lock = NSLock()
      private weak var servicesHost: ExactLibraryServicesHost?
    #endif
  }
#endif

#if WATCH_APP_SERVICES
  extension WatchAppDelegate: ExactWatchServicesDelegate {
    func attachServicesHost(_ host: ExactLibraryServicesHost) {
      lock.withLock { servicesHost = host }
    }

    func applicationDidBecomeActive() {
      lock.withLock { servicesHost }?.deliverLifeEvent(1, taskId: 0)
    }

    func applicationWillEnterForeground() {
      lock.withLock { servicesHost }?.deliverLifeEvent(1, taskId: 0)
    }

    func applicationDidEnterBackground() {
      lock.withLock { servicesHost }?.deliverLifeEvent(2, taskId: 0)
    }

  }
#endif

@main
struct WatchApp: App {
  #if WATCH_APP_SERVICES || WATCH_APP_TRANSFERS || WATCH_PUSH
    @WKApplicationDelegateAdaptor(WatchAppDelegate.self) private var delegate
  #endif

  var body: some Scene {
    #if WATCH_APP_SERVICES
      WindowGroup { WatchContent(servicesDelegate: delegate) }
    #else
      WindowGroup { WatchContent() }
    #endif
  }
}
