import Foundation
import UniformTypeIdentifiers

// The document picker hands us temporary copies. Finish the entire selection
// before exposing any of it to Contract. Never put a provider URL in an event.
struct PickedFiles: Sendable {
  let directory: URL
  let payload: String

  #if DEVELOPMENT
    @MainActor private static let warnings = NSObject()
  #endif

  @MainActor static func types(_ accept: String, owner: AnyObject? = nil) -> [UTType] {
    let types: [UTType] = accept.split(separator: ",").compactMap { part in
      let token = part.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      switch token {
      case "*/*": return .data
      case "image/*": return .image
      case "video/*": return .movie
      case "audio/*": return .audio
      default:
        guard !token.isEmpty else { return nil }
        let type =
          token.hasPrefix(".")
          ? UTType(filenameExtension: String(token.dropFirst())) : UTType(mimeType: token)
        // An unknown tag can produce a dynamic identifier instead of nil.
        if let type, !type.isDynamic { return type }
        #if DEVELOPMENT
          if let owner {
            let key = UnsafeRawPointer(Unmanaged.passUnretained(warnings).toOpaque())
            let seen = objc_getAssociatedObject(owner, key) as? NSMutableSet ?? NSMutableSet()
            if !seen.contains(token) {
              seen.add(token)
              objc_setAssociatedObject(owner, key, seen, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
              print("Ignoring unknown file input accept type \(token)")
            }
          }
        #endif
        return nil
      }
    }
    return types.isEmpty ? [.data] : types
  }

  static func copy(_ urls: [URL], under root: URL) throws -> Self {
    guard !urls.isEmpty else { throw CocoaError(.fileReadUnknown) }
    let manager = FileManager.default
    let key = UUID().uuidString
    let directory = root.appendingPathComponent("picked").appendingPathComponent(key)
    try manager.createDirectory(at: directory, withIntermediateDirectories: true)
    do {
      var fields: [String] = []
      for (index, url) in urls.enumerated() {
        let attributes = try url.resourceValues(forKeys: [
          .isRegularFileKey, .isSymbolicLinkKey, .contentTypeKey,
        ])
        guard attributes.isRegularFile == true, attributes.isSymbolicLink != true else {
          throw CocoaError(.fileReadUnsupportedScheme)
        }
        let destination = directory.appendingPathComponent(String(index))
        try manager.copyItem(at: url, to: destination)
        let stored = try destination.resourceValues(forKeys: [.fileSizeKey])
        guard let size = stored.fileSize else { throw CocoaError(.fileReadUnknown) }
        let mime = attributes.contentType?.preferredMIMEType ?? "application/octet-stream"
        fields += ["app:/tmp/picked/\(key)/\(index)", url.lastPathComponent, mime, String(size)]
      }
      return Self(directory: directory, payload: fields.joined(separator: "\0"))
    } catch {
      try? manager.removeItem(at: directory)
      throw error
    }
  }
}
