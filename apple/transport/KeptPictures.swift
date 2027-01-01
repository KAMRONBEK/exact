import CryptoKit
import Foundation

/// One carrier observes one window. The folder and its eviction budget belong to the app.
public final class KeptPictures: @unchecked Sendable {
  public typealias Read =
    @convention(c) (
      UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, Bool, UInt64
    ) -> Void
  public typealias Source = (UnsafeMutableRawPointer, UnsafeMutableRawPointer, Read) -> Void

  private let sources: Set<Data>
  private let source: Source
  private let files: PictureFiles
  private let queue = DispatchQueue(label: "Exact saved pictures")
  private let lock = NSLock()
  private var id: Data?
  private var version: UInt64 = 0

  public init(sources: [String], root: URL? = nil, source: @escaping Source) {
    self.sources = Set(sources.map { Data($0.utf8) })
    self.source = source
    files = PictureFiles(root: root)
  }

  public func observe(_ account: Data, version worker: UInt64, clear: Bool) {
    let leaves = lock.withLock {
      guard clear || id != account || (worker != 0 && worker != version) else { return false }
      id = account
      version = worker == 0 ? version + 1 : worker
      return clear || account.isEmpty
    }
    // Even with no live resources, retire this generation before the next lookup.
    if leaves { queue.async { [files] in files.clear() } }
  }

  /// A refresh keeps the login revision. Another handle can end a login and
  /// start a new one for the same account between pumps, even between launches.
  func observeLogin(_ account: Data, version login: UInt64, clear signedOut: Bool) {
    var key: Data? = account
    if !account.isEmpty {
      withUnsafeBytes(of: login.littleEndian) { key?.append(contentsOf: $0) }
    } else if !signedOut {
      // A locked or unavailable credential store suspends access until it opens.
      key = nil
    }
    let leaves = lock.withLock {
      guard id != key else { return false }
      let changed = id?.isEmpty == false && key != nil
      id = key
      version += 1
      return signedOut || changed
    }
    if leaves { queue.async { [files] in files.clear() } }
  }

  private struct Description {
    var name = Data()
    var refresh = false
    var version: UInt64 = 0
  }

  private func describe(_ raw: UnsafeMutableRawPointer) -> Description {
    var info = Description()
    withUnsafeMutablePointer(to: &info) { pointer in
      source(raw, pointer) { context, bytes, count, refresh, version in
        context!.assumingMemoryBound(to: Description.self).pointee = Description(
          name: Data(bytes: bytes!, count: count), refresh: refresh, version: version)
      }
    }
    return info
  }

  func request(_ raw: UnsafeMutableRawPointer) -> Request? {
    let info = describe(raw)
    guard sources.contains(info.name) else { return nil }
    return lock.withLock {
      let generation = info.version == 0 ? version : info.version
      // Keep a stale worker request identifiable even after sign-out. A nil
      // request would let the carrier send it without checking its generation.
      guard let id, !id.isEmpty || generation != version else { return nil }
      return Request(self, raw, id, info.name, info.refresh, generation)
    }
  }

  /// Borrows the carrier request. Finish all lookups, saves and validity checks
  /// before calling exact_carrier_release or the account origin's answered callback.
  final class Request: @unchecked Sendable {
    private let owner: KeptPictures
    private let raw: UnsafeMutableRawPointer
    private let account: Data
    private let source: Data
    private let refresh: Bool
    private let version: UInt64
    private var path: URL?

    init(
      _ owner: KeptPictures, _ raw: UnsafeMutableRawPointer, _ account: Data, _ source: Data,
      _ refresh: Bool, _ version: UInt64
    ) {
      self.owner = owner
      self.raw = raw
      self.account = account
      self.source = source
      self.refresh = refresh
      self.version = version
    }

    var current: Bool {
      owner.lock.withLock { owner.version == version } && !owner.describe(raw).name.isEmpty
    }

    /// Account changes and admission to the network must take effect in one order.
    func resumeIfCurrent(_ task: URLSessionTask) -> Bool {
      guard !owner.describe(raw).name.isEmpty else { return false }
      return owner.lock.withLock {
        guard owner.version == version else { return false }
        task.resume()
        return true
      }
    }

    /// Both carriers call this off the presentation thread, before resuming the task.
    func lookup(_ url: String, live: () -> Bool = { true }, decode: (Data) -> Data?) -> Data? {
      guard live() else { return nil }
      var hash = SHA256()
      for part in [account, source, Data(url.utf8)] {
        withUnsafeBytes(of: UInt64(part.count).littleEndian) { hash.update(bufferPointer: $0) }
        hash.update(data: part)
      }
      let key = hash.finalize().map { String(format: "%02x", $0) }.joined()
      let data: Data? = owner.queue.sync {
        guard current else { return nil }
        return owner.files.locked { folder in
          guard live(), current else { return nil }
          let file = folder.appendingPathComponent(key)
          path = file
          if refresh {
            try owner.files.remove(file)
            return nil
          }
          return try owner.files.read(file)
        }
      }
      guard let data, live(), current else { return nil }
      return decode(data)
    }

    func save(_ bytes: Data, _ response: HTTPURLResponse) {
      guard let path, Self.permitted(response), current else { return }
      owner.queue.sync {
        owner.files.locked { folder in
          guard folder == path.deletingLastPathComponent(), current else { return }
          try owner.files.write(path, bytes)
        }
      }
    }

    static func permitted(_ response: HTTPURLResponse) -> Bool {
      func fields(_ header: String) -> [String] {
        response.value(forHTTPHeaderField: header)?.lowercased().components(separatedBy: ",")
          .map { $0.trimmingCharacters(in: .whitespaces) } ?? []
      }
      guard response.statusCode == 200,
        fields("Vary").allSatisfy({ $0.isEmpty || $0 == "accept-encoding" })
      else { return false }
      for field in fields("Cache-Control") {
        let parts = field.split(separator: "=", maxSplits: 1)
        switch parts.first?.trimmingCharacters(in: .whitespaces) {
        case "no-store", "no-cache": return false
        case "max-age":
          if parts.count == 2,
            let age = Int(parts[1].trimmingCharacters(in: CharacterSet(charactersIn: " \t\""))),
            age <= 0
          {
            return false
          }
        default: break
        }
      }
      return true
    }
  }
}

/// Lock the shared directory for each operation. A sign-out retires the whole generation
/// by rename. Even another window's pending response still names the retired directory.
private final class PictureFiles {
  private let manager = FileManager.default
  private let root: URL?
  private let limit = 128 << 20
  private let largest = 16 << 20
  private var indexed: URL?
  private var revision: URL?
  private var oldest: [(URL, Int)] = []
  private var size = 0

  init(root: URL?) {
    self.root =
      root
      ?? FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
      .appendingPathComponent(
        (Bundle.main.bundleIdentifier ?? "exact") + ".pictures", isDirectory: true)
  }

  func locked<T>(clearing: Bool = false, _ action: (URL) throws -> T?) -> T? {
    guard let root else { return nil }
    do {
      try manager.createDirectory(
        at: root, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
      let fd = open(root.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
      guard fd >= 0 else { throw POSIXError(.EACCES) }
      defer { close(fd) }
      var stat = stat()
      guard fstat(fd, &stat) == 0, stat.st_mode & 0o077 == 0, flock(fd, LOCK_EX) == 0 else {
        throw POSIXError(.EACCES)
      }
      var name: String?
      var stamp: URL?
      for entry in try manager.contentsOfDirectory(atPath: root.path) {
        if UUID(uuidString: entry) != nil {
          name = entry
        } else if entry.hasPrefix("index-") {
          stamp = root.appendingPathComponent(entry)
        } else if !clearing && entry.hasPrefix("retired-") {
          try? manager.removeItem(at: root.appendingPathComponent(entry))
        }
      }
      if clearing && name == nil { return nil }
      let folder = root.appendingPathComponent(name ?? UUID().uuidString, isDirectory: true)
      if name == nil { try manager.createDirectory(at: folder, withIntermediateDirectories: false) }
      let attributes = try manager.attributesOfItem(atPath: folder.path)
      guard attributes[.type] as? FileAttributeType == .typeDirectory else {
        throw POSIXError(.ENOTDIR)
      }
      if !clearing && (indexed != folder || revision != stamp) {
        revision = stamp
        try index(folder)
        indexed = folder
      }
      return try action(folder)
    } catch {
      indexed = nil
      NSLog("Cannot use pictureCache: %@", error.localizedDescription)
      return nil
    }
  }

  func clear() {
    let retired: URL? = locked(clearing: true) { folder in
      let retired = folder.deletingLastPathComponent().appendingPathComponent(
        "retired-" + folder.lastPathComponent)
      try manager.moveItem(at: folder, to: retired)
      indexed = nil
      oldest.removeAll()
      size = 0
      return retired
    }
    if let retired {
      try? manager.removeItem(at: retired)
    }
  }

  private func index(_ folder: URL) throws {
    var found: [(URL, Int, Date)] = []
    for name in try manager.contentsOfDirectory(atPath: folder.path) {
      let path = folder.appendingPathComponent(name)
      if name == "next" {
        try manager.removeItem(at: path)
      } else if name.utf8.count == 64
        && name.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) })
      {
        let row = try manager.attributesOfItem(atPath: path.path)
        guard row[.type] as? FileAttributeType == .typeRegular, let n = row[.size] as? Int,
          n > 32, n <= largest + 32, let date = row[.modificationDate] as? Date
        else {
          try manager.removeItem(at: path)
          continue
        }
        found.append((path, n - 32, date))
      }
    }
    oldest = found.sorted { $0.2 < $1.2 }.map { ($0.0, $0.1) }
    size = oldest.reduce(0) { $0 + $1.1 }
    try trim(4096, limit)
  }

  // A directory timestamp can cover several writes. Rename the revision before
  // changing any picture so even an interrupted write invalidates other indexes.
  private func changing() throws {
    guard let root else { throw POSIXError(.ENOENT) }
    let next = root.appendingPathComponent("index-" + UUID().uuidString)
    if let revision {
      try manager.moveItem(at: revision, to: next)
    } else {
      try Data().write(to: next, options: .withoutOverwriting)
    }
    revision = next
  }

  private func trim(_ count: Int, _ bytes: Int) throws {
    while oldest.count > count || size > bytes {
      try remove(oldest[0].0)
    }
  }

  func remove(_ file: URL) throws {
    if let i = oldest.firstIndex(where: { $0.0 == file }) {
      try changing()
      try manager.removeItem(at: file)
      size -= oldest.remove(at: i).1
    }
  }

  func read(_ file: URL) throws -> Data? {
    guard let row = oldest.first(where: { $0.0 == file }) else { return nil }
    let fd = open(file.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard fd >= 0 else { throw POSIXError(.ENOENT) }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    var info = stat()
    guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
      info.st_size == row.1 + 32,
      let data = try handle.read(upToCount: row.1 + 32), data.count == row.1 + 32,
      SHA256.hash(data: data.dropFirst(32)).elementsEqual(data.prefix(32))
    else {
      try remove(file)
      return nil
    }
    return Data(data.dropFirst(32))
  }

  func write(_ file: URL, _ bytes: Data) throws {
    guard !bytes.isEmpty, bytes.count <= largest else { return }
    let folder = file.deletingLastPathComponent()
    let next = folder.appendingPathComponent("next")
    try remove(file)
    try trim(4095, limit - bytes.count)
    try changing()
    do {
      try (Data(SHA256.hash(data: bytes)) + bytes).write(to: next, options: .withoutOverwriting)
      try manager.moveItem(at: next, to: file)
    } catch {
      try? manager.removeItem(at: next)
      throw error
    }
    oldest.append((file, bytes.count))
    size += bytes.count
  }
}
