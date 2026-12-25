import UIKit

typealias ShareAnswer = (status: UInt16, body: Data)

/// The most bytes of one request, and of its answer.
let shareLimit = 64 << 10

extension Controller {
  func takeText(_ text: String, _ group: String) -> Bool {
    guard ShareInbox.accepts(text) else {
      refuse()
      return true
    }
    let deadline = ShareDeadline(self)
    func deliver(_ controller: Controller, _ reply: ShareDeadline.Reply?) {
      guard let reply else {
        return controller.saveDraft(text, group: group)
      }
      controller.spinner.stopAnimating()
      let alert = UIAlertController(
        title: reply.done ? "✓" : "Can't accept share", message: reply.line, preferredStyle: .alert)
      alert.addAction(
        UIAlertAction(title: "OK", style: .default) { [weak controller] _ in
          if reply.done {
            controller?.extensionContext?.completeRequest(returningItems: nil)
          } else {
            controller?.extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
          }
        })
      controller.present(alert, animated: false)
    }
    let work = Task.detached { await Self.reply(text, deadline) }
    let timeout = Task {
      do {
        try await Task.sleep(until: deadline.end, tolerance: .zero, clock: .continuous)
        work.cancel()
        deadline.finish(nil, deliver)
      } catch is CancellationError {}
    }
    Task {
      let reply = await work.value
      timeout.cancel()
      deadline.finish(reply, deliver)
    }
    return true
  }

  private nonisolated static func reply(
    _ text: String, _ deadline: ShareDeadline
  ) async -> ShareDeadline.Reply? {
    var call = invoke(text, nil, deadline)
    if let first = call, first.outcome == 2 {
      guard let answer = await send(first.bytes, deadline) else { return nil }
      call = invoke(text, answer, deadline)
    }
    guard let call, call.outcome < 2 else { return nil }
    return (call.outcome == 1, String(decoding: call.bytes, as: UTF8.self))
  }

  /// Send.swift supplies the concrete overload to an extension with a request.
  private nonisolated static func send<T>(_: T, _: ShareDeadline) async -> ShareAnswer? { nil }

  private nonisolated static func invoke(
    _ text: String, _ answer: ShareAnswer?, _ deadline: ShareDeadline
  ) -> (outcome: UInt8, bytes: Data)? {
    guard let name = Bundle.main.object(forInfoDictionaryKey: "ExactShareHandler") as? String,
      let field = Bundle.main.object(forInfoDictionaryKey: "ExactShareField") as? String,
      let url = Bundle.main.url(forResource: "share", withExtension: "ibc"),
      let code = try? Data(contentsOf: url, options: .mappedIfSafe), !code.isEmpty
    else { return nil }
    var outcome: UInt8 = 0
    var reply = [UInt8](repeating: 0, count: shareLimit)
    let body = [UInt8](answer?.body ?? Data())
    var input = text
    guard !Task.isCancelled, let budget = deadline.budget() else { return nil }
    let length = code.withUnsafeBytes { bytes in
      input.withUTF8 { utf8 in
        exact_share_handle(
          bytes.bindMemory(to: UInt8.self).baseAddress, code.count, name, field, utf8.baseAddress,
          utf8.count, budget, answer?.status ?? 0, body, body.count, &reply, shareLimit, &outcome)
      }
    }
    guard length > 0 else { return nil }
    return (outcome, Data(reply.prefix(length)))
  }
}
