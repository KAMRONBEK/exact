import ExactModules
import Foundation

// Force the byte-copy path on the small pick without duplicating the large archive.
func fclonefileat(_ source: Int32, _ dir: Int32, _ path: String, _ flags: UInt32) -> Int32 {
  var info = stat()
  precondition(fstat(source, &info) == 0)
  if info.st_size == 22 { return -1 }
  return Darwin.fclonefileat(source, dir, path, flags)
}

@main
struct PickedFileTest {
  static func resident() -> UInt64 {
    var info = mach_task_basic_info()
    var count = mach_msg_type_number_t(MemoryLayout.size(ofValue: info) / 4)
    let status = withUnsafeMutablePointer(to: &info) {
      $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
        task_info(mach_task_self_, task_flavor_t(MACH_TASK_BASIC_INFO), $0, &count)
      }
    }
    precondition(status == KERN_SUCCESS)
    return info.resident_size
  }

  @MainActor static func main() async throws {
    let manager = FileManager.default
    let root = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? manager.removeItem(at: root) }
    let tmp = root.appendingPathComponent("tmp")
    try manager.createDirectory(at: tmp, withIntermediateDirectories: true)
    let source = tmp.appendingPathComponent("reader.zip")
    // One stored entry named x with 300 MiB of zeros, written as a sparse file.
    let header = Data(base64Encoded: "UEsDBBQAAAAAAAAAIQDECPttAADAEgAAwBIBAAAAeA==")!
    let directory = Data(
      base64Encoded: "UEsBAhQAFAAAAAAAAAAhAMQI+20AAMASAADAEgEAAAAAAAAAAAAAAAAAAAAAAHg=")!
    let end = Data(base64Encoded: "UEsFBgAAAAABAAEALwAAAB8AwBIAAA==")!
    let offset = UInt64(header.count) + 300 * 1024 * 1024
    try header.write(to: source)
    let writer = try FileHandle(forWritingTo: source)
    try writer.seek(toOffset: offset)
    try writer.write(contentsOf: directory + end)
    try writer.close()
    let files = try PickedFiles.copy([source, source], under: tmp)
    let fields = files.payload.components(separatedBy: "\0")
    let path = fields[0]
    let host = ExactSDKHost()
    let other = ExactSDKHost()
    let module = ExactModuleContext()
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app, userActivation: false,
      foreground: true)
    host.registerPickedFiles(files.directory, count: 2)
    func bind(_ service: ExactSDKHost, _ grants: Set<String>) {
      service.retire(1)
      service.begin(call) { true }
      service.bind(module, call, grants: grants)
    }
    func missing(_ name: String) async throws {
      do {
        try await module.withFile(name, for: call) { _ in preconditionFailure() }
      } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
        precondition(error.filePath == nil)
      }
    }
    bind(other, ["fs.read"])
    try await missing(path)
    bind(host, [])
    do {
      try await module.withFile(path, for: call) { _ in preconditionFailure() }
    } catch ModuleCallError.grantDenied(capability: "fs.read") {}
    bind(host, ["fs.read"])
    do {
      try await module.removeFile(path, for: call)
      preconditionFailure()
    } catch ModuleCallError.grantDenied(capability: "fs.write") {}
    for bad in ["app:/tmp/../data/x", "app:/data/x", "app:/tmp/reader.zip"] {
      try await missing(bad)
    }
    let link = files.directory.appendingPathComponent("1")
    try manager.removeItem(at: link)
    try manager.createSymbolicLink(at: link, withDestinationURL: source)
    try await missing(fields[4])
    let provider = DictionaryModule(context: module)
    var previous = provider.importProgress(context: call).makeAsyncIterator()
    _ = await previous.next()
    var updates = provider.importProgress(context: call).makeAsyncIterator()
    let timeout = Task {
      try await Task.sleep(for: .seconds(30))
      preconditionFailure("Dictionary import or progress stream stalled")
    }
    defer { timeout.cancel() }
    let more = await previous.next()
    precondition(more == nil)
    let initial = await updates.next()
    let before = resident()
    let result = try await provider.importDictionary(context: call, args: .init(path: path))
    let final = await updates.next()
    precondition(initial == 0 && final == 1 && result.count == 1)
    let (folders, started) = AsyncStream<URL>.makeStream()
    let cancelled = Task {
      defer { started.finish() }
      try await module.withFile(path, for: call) { url in
        started.yield(url.deletingLastPathComponent())
        let waiting = AsyncStream<Void> { _ in }
        for await _ in waiting {}
        precondition(Task.isCancelled && FileManager.default.fileExists(atPath: url.path))
        try Task.checkCancellation()
      }
    }
    var iterator = folders.makeAsyncIterator()
    let abandoned = await iterator.next()!
    host.retire(call.requestId)
    cancelled.cancel()
    do {
      try await cancelled.value
      preconditionFailure()
    } catch is CancellationError {}
    precondition(!manager.fileExists(atPath: abandoned.path))
    bind(host, ["fs.read", "fs.write"])
    let folder = try await module.withFile(path, for: call) { url in
      precondition(resident() < before + 32 * 1024 * 1024)
      precondition(!FileManager.default.isWritableFile(atPath: url.path))
      try await module.removeFile(path, for: call)
      let reader = try FileHandle(forReadingFrom: url)
      try reader.seek(toOffset: reader.seekToEnd() - 22)
      let trailer = try reader.read(upToCount: 22)
      precondition(trailer == end)
      try reader.seek(toOffset: offset)
      let entries = try reader.read(upToCount: directory.count)
      precondition(entries == directory)
      return url.deletingLastPathComponent()
    }
    precondition(!manager.fileExists(atPath: folder.path))
    print("Read 22 + 47 bytes. Resident before", before, "after", resident())
    precondition(resident() < before + 32 * 1024 * 1024)
    try await missing(path)
    precondition(manager.fileExists(atPath: files.directory.path))
    try end.write(to: source)
    let small = try PickedFiles.copy([source], under: tmp)
    host.registerPickedFiles(small.directory, count: -1)
    host.registerPickedFiles(small.directory, count: 1)
    let name = small.payload.components(separatedBy: "\0")[0]
    let data = try await module.readFile(name, for: call)
    precondition(data == end)
    try await module.withFile(name, for: call) { url in
      try await module.removeFile(name, for: call)
      let copied = try Data(contentsOf: url)
      precondition(copied == end && !FileManager.default.isWritableFile(atPath: url.path))
    }
    precondition(!manager.fileExists(atPath: small.directory.path), "Empty pick directory")
    let last = try PickedFiles.copy([source], under: tmp)
    host.registerPickedFiles(last.directory, count: 1)
    do {
      try await module.withFile(last.payload.components(separatedBy: "\0")[0], for: call) { url in
        await host.close()
        precondition(!FileManager.default.fileExists(atPath: last.directory.path), "Closed session")
        let copy = try Data(contentsOf: url)
        precondition(copy == end)
      }
      preconditionFailure()
    } catch ModuleCallError.cancelled {}
    precondition(!manager.fileExists(atPath: files.directory.path))
  }
}
