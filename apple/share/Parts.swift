import UIKit

extension Controller {
  func takeParts(_ item: NSExtensionItem, _ group: String) -> Bool {
    let parts = Bundle.main.object(forInfoDictionaryKey: "ExactShareParts") as? [String] ?? []
    Task {
      let page = await SharePage(item, parts: parts)
      save(page?.record, group: group)
    }
    return true
  }

  func explain(_ alert: UIAlertController) {
    alert.title = "Nothing was saved"
    alert.message =
      "Share a web link without a password in it, or up to 64 KB of text. If the inbox is full, open the app first."
  }
}
