import UIKit
import UniformTypeIdentifiers

final class Controller: UIViewController {
  private var started = false
  let spinner = UIActivityIndicatorView(style: .large)

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard !started, let context = extensionContext else { return }
    started = true
    spinner.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
    spinner.autoresizingMask = [
      .flexibleLeftMargin, .flexibleRightMargin, .flexibleTopMargin, .flexibleBottomMargin,
    ]
    view.addSubview(spinner)
    spinner.startAnimating()
    guard context.inputItems.count == 1, let item = context.inputItems.first as? NSExtensionItem,
      let group = Bundle.main.object(forInfoDictionaryKey: "ExactShareGroup") as? String
    else { return refuse() }
    if takeParts(item, group) { return }
    let type = UTType.plainText.identifier
    let providers = (item.attachments ?? []).filter { $0.hasItemConformingToTypeIdentifier(type) }
    if providers.isEmpty {
      save(item.attributedContentText?.string, group: group)
    } else if providers.count == 1, let provider = providers.first {
      provider.loadItem(forTypeIdentifier: type) { [weak self] value, _ in
        let text = ShareInbox.text(value)
        Task { @MainActor in self?.save(text, group: group) }
      }
    } else {
      refuse()
    }
  }

  func save(_ text: String?, group: String) {
    guard let text else { return refuse() }
    if !takeText(text, group) { saveDraft(text, group: group) }
  }

  func saveDraft(_ text: String, group: String) {
    Task {
      do {
        try await Task.detached { try ShareInbox.shared(group).save(text) }.value
        spinner.stopAnimating()
        extensionContext?.completeRequest(returningItems: nil)
      } catch {
        refuse()
      }
    }
  }

  func refuse() {
    spinner.stopAnimating()
    let alert = UIAlertController(
      title: "Text wasn't saved",
      message:
        "Share up to 64 KB of text directly instead of a file. If the inbox is full, open the app first.",
      preferredStyle: .alert)
    explain(alert)
    alert.addAction(
      UIAlertAction(title: "OK", style: .default) { [weak self] _ in
        self?.extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
      })
    present(alert, animated: true)
  }
}

/// The selected extension supplies a concrete overload in Handle.swift or Parts.swift.
extension Controller {
  @inline(__always) fileprivate func takeText<T>(_: T, _: String) -> Bool { false }
  @inline(__always) fileprivate func takeParts<T>(_: T, _: String) -> Bool { false }
  @inline(__always) fileprivate func explain<T>(_: T) {}
}
