import Foundation
import UniformTypeIdentifiers

/// The parts of one share, for an app whose `share_target` names an address or a title.
struct SharePage {
  var url = ""
  var title = ""
  var text = ""

  /// Each part follows a NUL. Query.swift reads them.
  var record: String { "\0\(url)\0\(title)\0\(text)" }

  /// Nil when the share holds nothing that the app asked for, or a link that is no web address.
  init?(_ item: NSExtensionItem, parts: [String]) async {
    let takesURL = parts.contains("url")
    let providers = item.attachments ?? []
    func holds(_ provider: NSItemProvider, _ type: UTType) -> Bool {
      provider.hasItemConformingToTypeIdentifier(type.identifier)
    }
    func load(_ provider: NSItemProvider?, _ type: UTType) async -> NSSecureCoding? {
      try? await provider?.loadItem(forTypeIdentifier: type.identifier)
    }
    title = item.attributedTitle?.string ?? ""
    var link: String?
    if let provider = providers.first(where: { holds($0, .url) }) {
      link = Self.address(await load(provider, .url))
      if link == nil { return nil }
    }
    if let provider = providers.first(where: { holds($0, .propertyList) }),
      let results = await load(provider, .propertyList) as? NSDictionary,
      let page = results[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: String]
    {
      (link, title) = Self.settle(link, page)
      if link == nil { return nil }
    }
    if takesURL { url = link ?? "" }
    if parts.contains("text") {
      let texts = providers.filter { holds($0, .plainText) && !holds($0, .url) }
      guard texts.count < 2 else { return nil }
      if let provider = texts.first {
        guard let shared = ShareInbox.text(await load(provider, .plainText)) else { return nil }
        text = shared
      } else if url.isEmpty {
        text = link ?? item.attributedContentText?.string ?? ""
      }
    }
    title = parts.contains("title") ? Self.shortened(title) : ""
    // A title names a link or a text. It is a share of its own only for an app that takes no other.
    guard !url.isEmpty || !text.isEmpty || (parts == ["title"] && !title.isEmpty) else {
      return nil
    }
  }

  /// The address and title of a shared link, with what Page.js read in the page that held it.
  static func settle(_ link: String?, _ page: [String: String]) -> (String?, String) {
    guard let own = address(page["url"].flatMap(URL.init(string:))) else { return (link, "") }
    let title = page["title"] ?? ""
    var canonical = address(page["canonical"].flatMap(URL.init(string:)))
    let secure = [own, canonical].map { Self.place($0)?.scheme == "https" }
    if secure == [true, false] || (canonical?.utf8.count ?? 0) > 4096 { canonical = nil }
    guard let link else { return (canonical ?? own, title) }
    let place = Self.place(link)
    // The reader held down a link to another page, whose title is unknown.
    guard let place, place == Self.place(own) || place == Self.place(canonical) else {
      return (link, "")
    }
    let fragment = URL(string: link)?.fragment
    // A link to a part of the page keeps that part.
    if let fragment, fragment != URL(string: own)?.fragment { return (link, title) }
    return (canonical ?? own, title)
  }

  /// An address without its fragment, in the one spelling that a browser gives it.
  private static func place(_ address: String?) -> URLComponents? {
    guard var parts = address.flatMap(URLComponents.init(string:)) else { return nil }
    parts.fragment = nil
    parts.scheme = parts.scheme?.lowercased()
    parts.host = parts.host?.lowercased()
    if parts.path.isEmpty { parts.path = "/" }
    if parts.port == (parts.scheme == "https" ? 443 : 80) { parts.port = nil }
    return parts
  }

  /// An http or https address without a user name or password, spelled as it was shared.
  static func address(_ value: Any?) -> String? {
    let shared =
      value as? URL ?? (value as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) }
    guard let url = shared?.absoluteURL, let scheme = url.scheme?.lowercased(),
      ["http", "https"].contains(scheme), url.host != nil, url.user == nil, url.password == nil
    else { return nil }
    return url.absoluteString
  }

  /// At most 4,096 UTF-16 units, and no part of a character.
  static func shortened(_ title: String) -> String {
    var kept = ""
    var units = 0
    for character in title where character != "\0" {
      units += character.utf16.count
      if units > 4096 { break }
      kept.append(character)
    }
    return kept
  }
}
