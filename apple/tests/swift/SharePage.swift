import Foundation
import JavaScriptCore
import UniformTypeIdentifiers

let shareNames = ["link", "name", "body"]

@main struct SharePageTest {
  static let address = "https://example.org/a+b?x=1&y=%26z#part-2"
  static let all = ["url", "title", "text"]

  static func item(_ values: Any..., title: String? = nil) -> NSExtensionItem {
    let item = NSExtensionItem()
    if let title { item.attributedTitle = NSAttributedString(string: title) }
    item.attachments = values.map { value in
      switch value {
      case let url as URL: NSItemProvider(object: url as NSURL)
      case let page as [String: String]:
        NSItemProvider(
          item: [NSExtensionJavaScriptPreprocessingResultsKey: page] as NSDictionary,
          typeIdentifier: UTType.propertyList.identifier)
      case let text as String: NSItemProvider(object: text as NSString)
      default: fatalError()
      }
    }
    return item
  }

  @MainActor static func main() async throws {
    let link = URL(string: address)!
    let inbox = try ShareInbox.shared(shareGroup)
    try inbox.save("an older share")
    for shared in [
      item(link, title: "One + two & three"),
      item("Read this", link),
      item("Only text"),
    ] {
      let page = await SharePage(shared, parts: all)
      try inbox.save(page!.record)
    }
    let screen = ScreenController()
    let session = SessionView()
    screen.soleSession = session
    for _ in 0..<5 { await receiveSharedText(screen, foreground: true)?.value }
    for url in session.opened { print(url) }
    let left = try inbox.pending().count
    precondition(session.opened.count == 4 && left == 0, "each share opens once")

    func refuses(_ shared: NSExtensionItem, _ parts: [String] = all) async {
      let page = await SharePage(shared, parts: parts)
      precondition(page == nil, "\(page!)")
    }
    for address in [
      "file:///private/notes.txt", "ftp://example.org/notes.txt", "mailto:someone@example.org",
      "https://name@example.org/",
      "https://:word@example.org/",
    ] {
      await refuses(item(URL(string: address)!, "Read this"))
      await refuses(item(URL(string: address)!, "Read this", title: "Title"), ["title", "text"])
    }
    await refuses(item(title: "A title alone"))
    await refuses(item("Only text"), ["url", "title"])
    await refuses(item("one", "two"))

    let addressOnly = await SharePage(item(link, "Read this", title: "Title"), parts: ["url"])
    precondition(addressOnly?.record == "\0\(address)\0\0")
    let titled = await SharePage(item(link, title: "Title"), parts: ["title"])
    precondition(titled?.record == "\0\0Title\0")

    let own = "https://example.org/a?page=2"
    let canonical = "https://example.org/a"
    func page(_ canonical: String, _ url: String = own) -> [String: String] {
      ["title": "A page", "url": url, "canonical": canonical]
    }
    let other = "https://example.org/b"
    for (shared, address, title) in [
      ([page(canonical)], canonical, "A page"),
      ([page("")], own, "A page"),
      ([page("http://example.org/a")], own, "A page"),
      ([page("mailto:a@example.org")], own, "A page"),
      ([page(canonical), URL(string: own)!], canonical, "A page"),
      ([page(""), URL(string: canonical)!], canonical, ""),
      ([page(canonical), URL(string: canonical + "#end")!], canonical + "#end", "A page"),
      (
        [page("", "https://example.org/"), URL(string: "https://example.org")!],
        "https://example.org/", "A page"
      ),
      ([page(canonical), URL(string: other)!], other, ""),
    ] as [([Any], String, String)] {
      let item = Self.item(title: "The first page")
      item.attachments = shared.flatMap { Self.item($0).attachments! }
      item.attributedContentText = NSAttributedString(string: "A page")
      let record = await SharePage(item, parts: all)?.record
      precondition(record == "\0\(address)\0\(title)\0", "\(shared): \(record ?? "none")")
    }
    for canonical in ["", canonical] {
      let secret = item(page(canonical, "https://name:word@example.org/"), title: "Title")
      secret.attributedContentText = NSAttributedString(string: "A page")
      await refuses(secret)
      await refuses(secret, ["title", "text"])
    }
    let long = await SharePage(
      item(page("https://example.org/" + String(repeating: "a", count: 4077))), parts: all)
    precondition(long?.url == own, "a canonical address of 4,097 bytes")

    // Without a name for the address, it is the text.
    for shared in [item(page(canonical)), item(page(canonical), URL(string: canonical)!)] {
      shared.attributedContentText = NSAttributedString(string: "A page")
      let texts = await SharePage(shared, parts: ["title", "text"])
      precondition(texts?.record == "\0\0A page\0\(canonical)")
    }

    // A sender may offer an address as text too.
    let both = item(link, title: "Title")
    both.attachments![0].registerObject("Another spelling" as NSString, visibility: .all)
    let settled = await SharePage(both, parts: ["title", "text"])
    precondition(settled?.record == "\0\0Title\0\(address)")

    // What Safari would do with Page.js, in a document that has only these members.
    let safari = JSContext()!
    safari.evaluateScript(
      """
      var link = { href: '\(canonical)' };
      var document = {
        title: 'A page', querySelector: s => s == 'link[rel~=canonical]' ? link : null
      };
      var location = { href: '\(own)' };
      """)
    safari.evaluateScript(script)
    safari.evaluateScript("var got, extension = { completionFunction: r => got = r }")
    safari.evaluateScript("ExtensionPreprocessingJS.run(extension)")
    let results = safari.objectForKeyedSubscript("got")
    precondition(results?.toDictionary() as? [String: String] == page(canonical))

    let person = "\u{1F469}\u{200D}\u{1F680}"
    let edge = String(repeating: "a", count: 4095)
    precondition(SharePage.shortened(edge + person) == edge)
    precondition(SharePage.shortened(edge + "b" + person) == edge + "b")
    precondition(SharePage.shortened("a\0b") == "ab")
  }
}
