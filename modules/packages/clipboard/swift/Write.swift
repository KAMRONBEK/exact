import ExactModules
import Foundation
import UniformTypeIdentifiers

#if os(macOS)
  import AppKit
  typealias ClipboardBoard = NSPasteboard
#else
  import UIKit
  typealias ClipboardBoard = UIPasteboard
#endif

/// Refuses a text over 64 MiB, the limit on every host (`MAX_CLIPBOARD_BYTES` in
/// `src/sanitize.rs`). Each call asks before it copies or converts its texts.
nonisolated func exactClipboardCheckSize(_ texts: String?...) throws {
  guard texts.allSatisfy({ ($0?.utf8.count ?? 0) <= 64 << 20 }) else {
    throw ModuleCallError.custom(
      code: "PAYLOAD_TOO_LARGE", message: "A copy holds at most 64 MiB of text")
  }
}

extension ExactClipboardModule {
  static var appIsActive: Bool {
    #if os(macOS)
      NSApp?.isActive == true
    #else
      UIApplication.shared.applicationState == .active
    #endif
  }

  /// Replaces the clipboard with one item: the link, then the other forms, the richest first.
  /// `expiresIn` is in milliseconds. macOS has no pasteboard expiry.
  func write(
    link: URL? = nil, _ forms: KeyValuePairs<UTType, String>, for call: CallContext,
    expiresIn: Double? = nil, localOnly: Bool? = nil, sensitive: Bool? = nil,
    to board: ClipboardBoard = .general
  ) throws {
    try Task.checkCancellation()
    guard call.foreground, call.userActivation || Self.appIsActive else {
      throw ModuleCallError.declaredRefusal(reason: "A copy needs the app in front")
    }
    #if os(macOS)
      guard expiresIn == nil else {
        throw ModuleCallError.invalidArgument(
          field: "expiresIn", detail: "macOS has no pasteboard expiry")
      }
      let item = NSPasteboardItem()
      let taken =
        link.map { item.setString($0.absoluteString, forType: .URL) } != false
        && forms.allSatisfy { item.setString($1, forType: .init($0.identifier)) }
        && (sensitive != true
          || item.setString("", forType: .init("org.nspasteboard.ConcealedType")))
      // The board is cleared only once the item holds every form.
      if taken { board.prepareForNewContents(with: localOnly == true ? .currentHostOnly : []) }
      guard taken, board.writeObjects([item]) else {
        throw ModuleCallError.custom(
          code: "PASTEBOARD_WRITE_FAILED", message: "The pasteboard refused the copy")
      }
    #else
      var options: [UIPasteboard.OptionsKey: Any] = [
        .localOnly: localOnly == true || sensitive == true
      ]
      if let expiresIn {
        guard expiresIn > 0 else {
          throw ModuleCallError.invalidArgument(field: "expiresIn", detail: "Not above zero")
        }
        options[.expirationDate] = Date(timeIntervalSinceNow: expiresIn / 1000)
      }
      var item: [String: Any] = [:]
      if let link { item[UTType.url.identifier] = link }
      for (type, text) in forms { item[type.identifier] = text }
      board.setItems([item], options: options)
    #endif
    discardCopy()
  }
}

@MainActor func putPicture(_ data: Data, on board: ClipboardBoard, invalid: ModuleCallError) throws
{
  #if os(macOS)
    let item = NSPasteboardItem()
    guard item.setData(data, forType: .png) else { throw invalid }
    board.clearContents()
    guard board.writeObjects([item]) else {
      throw ModuleCallError.custom(
        code: "PASTEBOARD_WRITE_FAILED", message: "The pasteboard refused the picture")
    }
  #else
    board.setData(data, forPasteboardType: UTType.png.identifier)
  #endif
}
