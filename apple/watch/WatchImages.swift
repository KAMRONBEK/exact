import ExactModules
import Foundation

@MainActor
final class WatchImages {
  var selections = [String: URL]()

  isolated deinit {
    for directory in Set(selections.values) {
      try? FileManager.default.removeItem(at: directory)
    }
  }
}

extension ExactModuleContext {
  func permitsImage(_ path: String, for _: CallContext) throws -> Bool {
    try Task.checkCancellation()
    return watchImageFolders.contains { prefix in
      path.utf8.elementsEqual(prefix.utf8) || path.utf8.starts(with: (prefix + "/").utf8)
    }
  }

  func selectedImage(_ path: String, _: CallContext) throws -> ExactAppFiles? {
    try Task.checkCancellation()
    guard images.selections[path] != nil else { return nil }
    return ExactAppFiles(home: NSHomeDirectory(), mac: nil)
  }

  @_spi(Picker) public func registerPickedFiles(
    _ batch: URL, paths: [(String, String)], for _: CallContext
  ) throws {
    try Task.checkCancellation()
    for (path, _) in paths { images.selections[path] = batch }
  }
}
