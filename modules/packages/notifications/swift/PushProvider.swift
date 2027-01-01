import ExactAppModules
import ExactModules
import UserNotifications

#if os(watchOS)
  import WatchKit

  private let registrationResult = Notification.Name("ExactWatchRegistration")

  @MainActor public func exactWatchRegistration(_ result: Result<Data, Error>) {
    let environment = Bundle.main.object(forInfoDictionaryKey: "ExactWatchAPNs") as? String
    NotificationCenter.default.post(
      name: registrationResult, object: result.map { ($0, environment ?? "production") })
  }

  @MainActor private var application: WKApplication { WKApplication.shared() }
#else
  import UIKit
  @MainActor private var application: UIApplication { UIApplication.shared }
#endif

@MainActor
private final class Registration {
  private var pending: CheckedContinuation<PushSubscription, Error>?
  private var timeout: Task<Void, Never>?
  private var cancelled = false

  func begin(ask: Bool) async throws -> PushSubscription {
    if ask {
      guard
        try await UNUserNotificationCenter.current().requestAuthorization(options: [
          .alert, .sound, .badge,
        ])
      else {
        throw ModuleCallError.permissionDenied(detail: "Notifications are off.")
      }
    }
    try Task.checkCancellation()
    guard !cancelled else { throw CancellationError() }
    return try await withCheckedThrowingContinuation { continuation in
      pending = continuation
      timeout = Task { [weak self] in
        do { try await Task.sleep(for: .seconds(30)) } catch { return }
        self?.finish(.failure(URLError(.timedOut)))
      }
      #if os(watchOS)
        NotificationCenter.default.addObserver(
          self, selector: #selector(registered), name: registrationResult, object: nil)
      #endif
      application.registerForRemoteNotifications()
    }
  }

  #if os(watchOS)
    @objc private func registered(_ note: Notification) {
      answer(note.object as? Result<(Data, String), Error>)
    }
  #endif

  func answer(_ result: Result<(Data, String), Error>?) {
    guard let result else { return cancel() }
    guard pending != nil else { return }
    finish(
      result.flatMap { token, environment in
        guard !token.isEmpty else { return .failure(URLError(.badServerResponse)) }
        let hex = token.map { String(format: "%02x", $0) }.joined()
        return .success(
          PushSubscription(token: hex, apnsEnvironment: environment, provider: "apns"))
      })
  }

  func cancel() {
    cancelled = true
    finish(.failure(CancellationError()))
  }

  private func finish(_ result: Result<PushSubscription, Error>) {
    #if os(watchOS)
      NotificationCenter.default.removeObserver(self, name: registrationResult, object: nil)
    #endif
    timeout?.cancel()
    timeout = nil
    pending?.resume(with: result)
    pending = nil
  }
}

@MainActor public func exactAnswerPush(
  _ module: ExactModule, _ result: Result<Data, Error>, _ environment: String
) {
  (module as? ExactNotificationsModule)?.pushReply?(result.map { ($0, environment) })
}

extension ExactNotificationsModule {
  func subscribePush(
    context call: CallContext, args: ExactNotifications_SubscribePushArgs
  ) async throws -> PushSubscription {
    try await token(ask: true)
  }

  func pushSubscription(
    context call: CallContext, args: ExactNotifications_PushSubscriptionArgs
  ) async throws -> PushSubscription? {
    // APNs supplies the current token only through the registration callback.
    guard application.isRegisteredForRemoteNotifications else { return nil }
    return try await token(ask: false)
  }

  private func token(ask: Bool) async throws -> PushSubscription {
    guard pushReply == nil else { throw ModuleCallError.busy(resource: "push-registration") }
    let registration = Registration()
    pushReply = registration.answer
    defer { pushReply = nil }
    return try await withTaskCancellationHandler {
      try await registration.begin(ask: ask)
    } onCancel: {
      Task { @MainActor in registration.cancel() }
    }
  }

  func unsubscribePush(
    context call: CallContext, args: ExactNotifications_UnsubscribePushArgs
  ) async throws {
    pushReply?(nil)
    application.unregisterForRemoteNotifications()
  }
}
