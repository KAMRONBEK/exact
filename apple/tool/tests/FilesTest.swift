import ExactModules
import Foundation

// Both kinds of source must finish the copy away from the window's thread.
func renameat(_ dir: Int32, _ from: String, _ target: Int32, _ to: String) -> Int32 {
  precondition(pthread_main_np() == 0, "Publishing on the main thread")
  return Darwin.renameat(dir, from, target, to)
}

struct LocalFiles_ReadFileArgs {
  let path: String
  let start, end: Double
}
struct LocalFiles_AtomicWriteFileArgs {
  let path: String
  let data: [UInt8]
}
struct LocalFiles_CopyFileArgs { let path, destination: String }
struct LocalFiles_FileSizeArgs { let path: String }
typealias LocalFiles_MkdirArgs = LocalFiles_FileSizeArgs
typealias LocalFiles_RmArgs = LocalFiles_FileSizeArgs

@main struct Test {
  @MainActor static func main() async throws {
    let module = FilesModule(context: ExactModuleContext())
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app, userActivation: false,
      foreground: true)
    let host = ExactSDKHost()
    host.begin(call) { true }
    host.bind(module.context, call, grants: ["fs.read"])
    defer { host.close() }
    let fm = FileManager.default
    let home = NSHomeDirectory()
    precondition(home == ProcessInfo.processInfo.environment["CFFIXED_USER_HOME"])
    let root = home + "/Library/Application Support/example.storage/data"
    let source = "app:/data/movie"
    let movie = URL(fileURLWithPath: root + "/movie")
    let bytes = [UInt8](repeating: 7, count: 1 << 20)
    func write(_ path: String, _ data: [UInt8]) async throws -> Bool {
      try await module.atomicWriteFile(context: call, args: .init(path: path, data: data))
    }
    func copy(_ destination: String) async throws -> Bool {
      try await module.copyFile(context: call, args: .init(path: source, destination: destination))
    }
    func read(_ path: String, _ start: Double, _ end: Double) async throws -> [UInt8] {
      try await module.readFile(context: call, args: .init(path: path, start: start, end: end))
    }

    let written = try await write(source, bytes)
    let full = try await read(source, 0, 1_048_576)
    precondition(written && full == bytes)
    let old = try FileHandle(forReadingFrom: movie)
    let replaced = try await write(source, [1, 2, 3])
    let prior = try old.readToEnd()
    try old.close()
    precondition(replaced && prior == Data(bytes))
    let oversized = try? await write(source, bytes + [9])
    let empty = try await read(source, 3, 3)
    let current = try await read(source, 0, 3)
    precondition(oversized == nil && empty.isEmpty && current == [1, 2, 3])
    for (start, end) in [(0.0, 1.5), (0, 4), (0, -1), (-1, 1), (2, 1), (0.5, 2)] {
      let invalid = try? await read(source, start, end)
      precondition(invalid == nil)
    }

    let sparse = try FileHandle(forWritingTo: movie)
    try sparse.truncate(atOffset: (1 << 53) + 3)
    try sparse.close()
    let size = try? await module.fileSize(context: call, args: .init(path: source))
    precondition(size == nil, "Rounded an unsafe file size")
    let offset = Double(1 << 53)
    let unsafe = try? await read(source, offset, offset)
    precondition(unsafe == nil, "Accepted an unsafe byte offset")

    let large = Data(bytes + [8, 9])
    try large.write(to: movie)
    let cache = "app:/cache/clip"
    let copied = try await copy(cache)
    let cached = try Data(
      contentsOf: URL(fileURLWithPath: home + "/Library/Caches/example.storage/cache/clip"))
    let tooLong = try? await read(cache, 0, 1_048_577)
    precondition(copied && cached == large && tooLong == nil)

    let tmp = URL(fileURLWithPath: home).appendingPathComponent("example.storage")
    let picks = try PickedFiles.copy([movie], under: tmp)
    let pick = picks.paths[0].path
    host.registerPickedFiles(picks.directory, paths: picks.paths)
    host.pickedFileArguments(try JSONEncoder().encode(["path": pick]), for: call)
    let pickedSize = try await module.fileSize(context: call, args: .init(path: pick))
    let tail = try await read(pick, 1_048_576, pickedSize)
    precondition(tail == [8, 9])
    _ = try await write(cache, [0])
    let saved = try await module.copyFile(
      context: call, args: .init(path: pick, destination: cache))
    let released = try await module.rm(context: call, args: .init(path: pick))
    let stale = try? await read(pick, 0, 1)
    let original = try Data(contentsOf: movie)
    let savedTail = try await read(cache, 1_048_576, pickedSize)
    precondition(saved && savedTail == tail && released && stale == nil && original == large)

    let folder = "app:/data/clips"
    let made = try await module.mkdir(context: call, args: .init(path: folder))
    precondition(made)
    let outside = home + "/outside"
    try Data([42]).write(to: URL(fileURLWithPath: outside))
    try fm.linkItem(atPath: outside, toPath: root + "/hard")
    try fm.createSymbolicLink(atPath: root + "/link", withDestinationPath: home)
    for path in [
      folder, "app:/data/hard", "app:/data/link", "app:/data/link/outside",
      "app:/data/../movie", "app:/data/./movie", "app:/tmp/x", "app:/data/%2e%2e/movie", outside,
    ] {
      let wrote = try? await write(path, [0])
      let copied = try? await copy(path)
      let opened = try? await read(path, 0, 1)
      precondition(wrote == nil && copied == nil && opened == nil, path)
      let accepted = try? replace(path) { _ in preconditionFailure("Started writing to \(path)") }
      precondition(accepted == nil)
    }
    let again = try await module.mkdir(context: call, args: .init(path: folder))
    precondition(!again)
    for path in [source, "app:/data/link", "app:/data/hard"] {
      let created = try? await module.mkdir(context: call, args: .init(path: path))
      precondition(created == nil)
    }
    // A link can appear while the copy is in progress.
    let raced = try? replace("app:/data/race") { _ in
      try fm.createSymbolicLink(atPath: root + "/race", withDestinationPath: outside)
    }
    let target = try fm.destinationOfSymbolicLink(atPath: root + "/race")
    precondition(raced == nil && target == outside)
    for path in ["app:/data/hard", "app:/data/link", "app:/data/link/outside"] {
      let removed = try? await module.rm(context: call, args: .init(path: path))
      precondition(removed == nil)
    }
    for path in [folder, cache] {
      for expected in [true, false] {
        let removed = try await module.rm(context: call, args: .init(path: path))
        precondition(removed == expected)
      }
    }
    let names = try fm.contentsOfDirectory(atPath: root)
    let retained = try Data(contentsOf: URL(fileURLWithPath: outside))
    precondition(names.sorted() == ["hard", "link", "movie", "race"] && retained == Data([42]))
  }
}
