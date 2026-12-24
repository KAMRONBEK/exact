import UIKit

extension ShareExcerpt {
  /// UIKit offers both versions of an item only through a configuration of item providers.
  @MainActor func sheet(_ items: [Any], _ title: String) -> UIActivityViewController? {
    guard items.contains(where: { $0 is NSItemProvider }) else { return nil }
    return UIActivityViewController(activityItemsConfiguration: configuration(items, title))
  }

  @MainActor func configuration(_ items: [Any], _ title: String) -> UIActivityItemsConfiguration {
    let configuration = UIActivityItemsConfiguration(
      itemProviders: items.compactMap { item in
        switch item {
        case let provider as NSItemProvider: provider
        case let url as URL: NSItemProvider(object: url as NSURL)
        case let image as UIImage: NSItemProvider(object: image)
        default: nil
        }
      })
    if !title.isEmpty { configuration.metadataProvider = { $0 == .title ? title : nil } }
    return configuration
  }
}
