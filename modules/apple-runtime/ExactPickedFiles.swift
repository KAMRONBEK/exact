import ExactModules
import Foundation
import ObjectiveC

// Registration belongs to the session, even when two windows share a container.
extension ExactSDKHost {
  private static let pickedKey = NSObject()

  // All paths from one selection share its directory until the last removal or session close.
  fileprivate final class Selection {
    let directory: URL
    let app: ExactAppFiles

    init(_ directory: URL) {
      self.directory = directory
      let tmp = directory.deletingLastPathComponent().deletingLastPathComponent()
      app = ExactAppFiles(home: tmp.deletingLastPathComponent().path, mac: nil)
    }

    deinit { try? FileManager.default.removeItem(at: directory) }
  }

  fileprivate final class Selections {
    var files: [String: Selection] = [:]
  }

  fileprivate var selections: Selections {
    let key = UnsafeRawPointer(Unmanaged.passUnretained(Self.pickedKey).toOpaque())
    if let selections = objc_getAssociatedObject(self, key) as? Selections { return selections }
    let selections = Selections()
    objc_setAssociatedObject(self, key, selections, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return selections
  }

  @_spi(Picker) public func registerPickedFiles(_ directory: URL, count: Int) {
    guard count > 0 else { return }
    let selection = Selection(directory)
    let selections = self.selections
    for index in 0..<count {
      selections.files["app:/tmp/picked/\(directory.lastPathComponent)/\(index)"] = selection
    }
  }
}

@MainActor func closePickedFiles(_ host: ExactSDKHost) {
  host.selections.files.removeAll()
}

extension ExactModuleContext {
  private func picked(_ path: String, _ call: CallContext, _ grant: String) throws -> ExactAppFiles
  {
    let host = try sdk(call, grant: grant)
    guard let files = host.selections.files[path] else { throw CocoaError(.fileReadNoSuchFile) }
    return files.app
  }

  nonisolated public func readFile(_ path: String, for call: CallContext) async throws -> Data {
    let bytes: Data
    if path.hasPrefix("app:/tmp/picked/") {
      let app = try await picked(path, call, "fs.read")
      do {
        bytes = try app.open(path).file.readToEnd() ?? Data()
      } catch {
        throw CocoaError(.fileReadNoSuchFile)
      }
    } else {
      bytes = try await files(call, "fs.read").readFile(path)
    }
    _ = try await sdk(call, grant: "fs.read")
    return bytes
  }

  nonisolated public func removeFile(_ path: String, for call: CallContext) async throws {
    guard path.hasPrefix("app:/tmp/picked/") else {
      return try await files(call, "fs.write").removeFile(path)
    }
    let app = try await picked(path, call, "fs.write")
    guard let opened = try? app.open(path), unlink(opened.path) == 0 else {
      throw CocoaError(.fileReadNoSuchFile)
    }
    try await forget(path, call)
  }

  private func forget(_ path: String, _ call: CallContext) throws {
    try sdk(call, grant: "fs.write").selections.files[path] = nil
  }

  /// The URL remains valid until the operation finishes, including cancellation cleanup.
  nonisolated public func withFile<Value: Sendable>(
    _ path: String, for call: CallContext, _ operation: @Sendable (URL) async throws -> Value
  ) async throws -> Value {
    let app = try await picked(path, call, "fs.read")
    guard let source = try? app.open(path).file else { throw CocoaError(.fileReadNoSuchFile) }
    let manager = FileManager.default
    let folder = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let url = folder.appendingPathComponent("file")
    do {
      try manager.createDirectory(
        at: folder, withIntermediateDirectories: false,
        attributes: [.posixPermissions: 0o700])
    } catch {
      throw CocoaError(.fileWriteUnknown)
    }
    defer { try? manager.removeItem(at: folder) }
    let fd = source.fileDescriptor
    try withExtendedLifetime(source) {
      if fclonefileat(fd, AT_FDCWD, url.path, 0) != 0 {
        let output = Darwin.open(url.path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o400)
        guard output >= 0 else { throw CocoaError(.fileWriteUnknown) }
        defer { Darwin.close(output) }
        guard fcopyfile(fd, output, nil, copyfile_flags_t(COPYFILE_DATA)) == 0 else {
          throw CocoaError(.fileWriteUnknown)
        }
      }
    }
    guard chmod(url.path, 0o400) == 0 else { throw CocoaError(.fileWriteUnknown) }
    _ = try await sdk(call, grant: "fs.read")
    let result = try await operation(url)
    try Task.checkCancellation()
    _ = try await sdk(call, grant: "fs.read")
    return result
  }
}
