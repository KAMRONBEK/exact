import Darwin
import ExactAppModules
import ExactModules
import Foundation

final class FilesModule: ExactModule {
  private func source<T: Sendable>(
    _ path: String, _ call: CallContext,
    _ use: @escaping @Sendable (FileHandle) throws -> T
  ) async throws -> T {
    let context = self.context
    return try await work {
      if path.hasPrefix("app:/tmp/picked/") {
        return try await context.withFile(path, for: call) { url in
          let file = try FileHandle(forReadingFrom: url)
          defer { try? file.close() }
          return try use(file)
        }
      }
      guard path.hasPrefix("app:/data/") || path.hasPrefix("app:/cache/") else {
        throw CocoaError(.fileReadNoPermission)
      }
      let opened = try files().open(path)
      defer { try? opened.file.close() }
      guard opened.info.st_nlink <= 1 else { throw CocoaError(.fileReadNoPermission) }
      return try use(opened.file)
    }
  }

  func readFile(context: CallContext, args: LocalFiles_ReadFileArgs) async throws -> [UInt8] {
    guard let start = UInt64(exactly: args.start), let end = UInt64(exactly: args.end),
      end >= start, end < 1 << 53, end - start <= limit
    else { throw CocoaError(.fileReadTooLarge) }
    return try await source(args.path, context) { file in
      guard try file.seekToEnd() >= end else { throw CocoaError(.fileReadCorruptFile) }
      try file.seek(toOffset: start)
      let count = Int(end - start)
      let data = try file.read(upToCount: count) ?? Data()
      guard data.count == count else { throw CocoaError(.fileReadCorruptFile) }
      return Array(data)
    }
  }

  func fileSize(context: CallContext, args: LocalFiles_FileSizeArgs) async throws -> Double {
    try await source(args.path, context) { file in
      let size = try file.seekToEnd()
      guard size < 1 << 53 else { throw CocoaError(.fileReadTooLarge) }
      return Double(size)
    }
  }

  func atomicWriteFile(context: CallContext, args: LocalFiles_AtomicWriteFileArgs) async throws
    -> Bool
  {
    let (path, data) = (args.path, args.data)
    guard data.count <= limit else { throw CocoaError(.fileWriteOutOfSpace) }
    return try await work {
      try replace(path) { try $0.write(contentsOf: data) }
    }
  }

  func copyFile(context: CallContext, args: LocalFiles_CopyFileArgs) async throws -> Bool {
    let destination = args.destination
    return try await source(args.path, context) { input in
      try replace(destination) { output in
        while let chunk = try input.read(upToCount: 64 * 1024), !chunk.isEmpty {
          try Task.checkCancellation()
          try output.write(contentsOf: chunk)
        }
      }
    }
  }

  func mkdir(context: CallContext, args: LocalFiles_MkdirArgs) async throws -> Bool {
    let path = args.path
    return try await work {
      try parent(path) { dir, name in
        if mkdirat(dir, name, 0o700) == 0 { return true }
        let error = failure()
        if error.code == .EEXIST, try kind(dir, name) == S_IFDIR { return false }
        throw error
      }
    }
  }

  func rm(context: CallContext, args: LocalFiles_RmArgs) async throws -> Bool {
    let path = args.path
    let sdk = self.context
    return try await work {
      if path.hasPrefix("app:/tmp/picked/") {
        try await sdk.releasePickedFile(path, for: context)
        return true
      }
      return try parent(path) { dir, name in
        guard let type = try kind(dir, name) else { return false }
        guard unlinkat(dir, name, type == S_IFDIR ? AT_REMOVEDIR : 0) == 0 else { throw failure() }
        return true
      }
    }
  }
}

private let limit = 1 << 20

@concurrent private func work<T: Sendable>(_ body: @Sendable () async throws -> T) async throws -> T
{
  try Task.checkCancellation()
  return try await body()
}

private func files() -> ExactAppFiles {
  ExactAppFiles(
    home: NSHomeDirectory(), mac: (Bundle.main.bundleIdentifier ?? "", NSTemporaryDirectory()))
}

private func failure() -> POSIXError {
  POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
}

// Pin each directory before creating anything below it. Only the app root is implicit.
private func parent<T>(_ path: String, _ use: (Int32, String) throws -> T) throws -> T {
  guard path.hasPrefix("app:/data/") || path.hasPrefix("app:/cache/") else {
    throw CocoaError(.fileWriteNoPermission)
  }
  let root = try files().location(path)
  var dir = open(root.base, O_RDONLY | O_CLOEXEC | O_DIRECTORY)
  guard dir >= 0 else { throw failure() }
  defer { close(dir) }
  func enter(_ name: String) throws {
    let next = openat(dir, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
    guard next >= 0 else { throw failure() }
    close(dir)
    dir = next
  }
  for component in root.under.utf8.split(separator: UInt8(ascii: "/")) {
    let name = String(decoding: component, as: UTF8.self)
    if mkdirat(dir, name, 0o700) != 0 && errno != EEXIST { throw failure() }
    try enter(name)
  }
  for name in root.file.dropLast() { try enter(name) }
  return try use(dir, root.file.last!)
}

private func kind(_ dir: Int32, _ name: String) throws -> mode_t? {
  var info = stat()
  if fstatat(dir, name, &info, AT_SYMLINK_NOFOLLOW) != 0 {
    if errno == ENOENT { return nil }
    throw failure()
  }
  let type = info.st_mode & S_IFMT
  guard type == S_IFDIR || (type == S_IFREG && info.st_nlink == 1) else {
    throw CocoaError(.fileWriteNoPermission)
  }
  return type
}

private func replace(_ path: String, _ write: (FileHandle) throws -> Void) throws -> Bool {
  try parent(path) { dir, name in
    func checkDestination() throws {
      if try kind(dir, name) == S_IFDIR { throw POSIXError(.EISDIR) }
    }
    try checkDestination()
    let temp = "." + UUID().uuidString
    let fd = openat(dir, temp, O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0o600)
    guard fd >= 0 else { throw failure() }
    let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    do {
      try write(file)
      try file.close()
      try Task.checkCancellation()
      try checkDestination()
      guard renameat(dir, temp, dir, name) == 0 else { throw failure() }
      return true
    } catch {
      unlinkat(dir, temp, 0)
      throw error
    }
  }
}
