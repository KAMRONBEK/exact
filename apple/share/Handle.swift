import UIKit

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
    let timeout = Task {
      do {
        try await Task.sleep(until: deadline.end, tolerance: .zero, clock: .continuous)
        deadline.finish(nil, deliver)
      } catch is CancellationError {}
    }
    Task {
      let reply = await Task.detached { Self.invoke(text, deadline) }.value
      timeout.cancel()
      deadline.finish(reply, deliver)
    }
    return true
  }

  private nonisolated static func invoke(
    _ text: String, _ deadline: ShareDeadline
  ) -> (Bool, String)? {
    guard let name = Bundle.main.object(forInfoDictionaryKey: "ExactShareHandler") as? String,
      let field = Bundle.main.object(forInfoDictionaryKey: "ExactShareField") as? String,
      let url = Bundle.main.url(forResource: "share", withExtension: "ibc"),
      let code = try? Data(contentsOf: url, options: .mappedIfSafe), !code.isEmpty
    else { return nil }
    var done = false
    let capacity = 1024
    var message = [UInt8](repeating: 0, count: capacity)
    var input = text
    guard let budget = deadline.budget() else { return nil }
    let length = code.withUnsafeBytes { bytes in
      input.withUTF8 { utf8 in
        exact_share_handle(
          bytes.bindMemory(to: UInt8.self).baseAddress, code.count, name, field, utf8.baseAddress,
          utf8.count, budget, &message, capacity, &done)
      }
    }
    guard length > 0 else { return nil }
    return (done, String(decoding: message.prefix(length), as: UTF8.self))
  }
}
