import Foundation
import UniformTypeIdentifiers

/// One shared text that also has an HTML version. It holds both strings of the request, so what a
/// receiver asks for later does not follow the page.
struct ShareExcerpt {
  private var html = ""

  mutating func read(_ kind: UInt32, _ argument: UInt32) {
    guard kind == 83, let scalar = Unicode.Scalar(argument) else { return }
    html.unicodeScalars.append(scalar)
  }

  func item(_ text: String) -> Any {
    guard !html.isEmpty else { return text }
    // The bytes below are UTF-8. A receiver takes the first declaration, whatever follows it.
    let page = "<meta charset=\"utf-8\">" + html
    let provider = NSItemProvider()
    // A receiver takes the first type that it knows.
    for (type, content) in [(UTType.html, page), (.utf8PlainText, text)] {
      provider.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) {
        $0(Data(content.utf8), nil)
        return nil
      }
    }
    return provider
  }
}
