import AppKit
import CoreGraphics
import CryptoKit
import Foundation
import ImageIO
import QuartzCore
import UniformTypeIdentifiers

// Each loader owns one session. Its delegate limits encoded bytes before decode (LLP 1240.003).
final class MacImageSessionDelegate: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  private let lock = NSLock()
  typealias Completion = (Data?, HTTPURLResponse?, Error?, Bool) -> Void

  private struct Transfer {
    let done: Completion
    var data = Data()
    var response: HTTPURLResponse?
    var refusal: Error?
    var hops = 0
  }
  private var transfers: [Int: Transfer] = [:]

  func register(_ task: URLSessionDataTask, done: @escaping Completion) {
    lock.withLock { transfers[task.taskIdentifier] = Transfer(done: done) }
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    let next = lock.withLock { () -> URLRequest? in
      guard var transfer = transfers[task.taskIdentifier] else { return nil }
      defer { transfers[task.taskIdentifier] = transfer }
      transfer.hops += 1
      let next = ImagePixels.redirect(request, hop: transfer.hops)
      if next == nil {
        transfer.refusal = NSError(
          domain: "redirect-admission: image redirect refused", code: response.statusCode)
      }
      return next
    }
    completionHandler(next)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    let (id, expected) = (dataTask.taskIdentifier, response.expectedContentLength)
    lock.withLock {
      transfers[id]?.response = response as? HTTPURLResponse
      if expected > 0 { transfers[id]?.data.reserveCapacity(min(Int(expected), 512 << 10)) }
    }
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let id = dataTask.taskIdentifier
    let cancel = lock.withLock { () -> Bool in
      if transfers[id]?.refusal != nil { return false }
      let next = (transfers[id]?.data.count ?? 0) + data.count
      if next > ImagePixels.encodedLimit {
        transfers[id]?.refusal = NSError(
          domain: "body-ceiling: image response \(next) exceeds \(ImagePixels.encodedLimit)",
          code: 413)
        transfers[id]?.data = Data()
        return true
      }
      transfers[id]?.data.append(data)
      return false
    }
    if cancel { dataTask.cancel() }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    let transfer = lock.withLock {
      defer { if transfers.isEmpty { compactMacDict(&transfers, floor: 32) } }
      return transfers.removeValue(forKey: task.taskIdentifier)
    }
    guard let transfer else { return }
    let failure = transfer.refusal ?? error
    transfer.done(
      failure == nil ? transfer.data : nil, transfer.response, failure, transfer.hops > 0)
  }
}

private func fittedSize(_ natural: CGSize, in box: CGSize, fit: UInt32) -> CGSize {
  let (x, y) = (box.width / natural.width, box.height / natural.height)
  let factor: CGFloat
  switch fit {
  case 2: factor = min(x, y)
  case 3: factor = max(x, y)
  case 4: factor = 1
  case 5: factor = min(1, x, y)
  default: return box
  }
  return CGSize(width: natural.width * factor, height: natural.height * factor)
}

final class MacLoadedImage {
  var original = MacImageOriginal()
  /// For an `app:/` picture whose file nothing wrote to during the read.
  var file: AppImageFile?
  let cgImage: CGImage
  let natural: CGSize
  let decodedOnMain = Thread.isMainThread
  let vector: Bool

  func atScale(_ scale: CGFloat) -> MacLoadedImage {
    guard scale != 1 else { return self }
    let size = CGSize(width: natural.width / scale, height: natural.height / scale)
    return MacLoadedImage(cgImage: cgImage, natural: size, bytes: bytes)
  }

  /// What it keeps in memory: its pixels, or the file of one that is not decoded.
  let bytes: Int
  init(cgImage: CGImage, natural: CGSize, vector: Bool = false, bytes: Int? = nil) {
    self.vector = vector
    self.cgImage = cgImage
    self.natural = natural
    self.bytes = bytes ?? cgImage.bytesPerRow * cgImage.height
  }
}

@inline(__always) private func macReleasePicture(_: some StringProtocol)
  -> (() throws -> (Data, CGFloat)?)?
{ nil }

final class MacImageLoader {
  var pictures = SourcePictures()
  private struct CacheKey: Hashable {
    enum Kind { case remote, bundled, dataURL }

    let source: String
    let kind: Kind
    let pixels: CGSize
    let fit: UInt32

    init(_ source: String, _ pixels: CGSize, _ fit: UInt32, bundled: Bool = false) {
      if bundled, source.utf8.count > 1024, imageDataHeader(source) != nil {
        kind = .dataURL
        self.source = Data(MacImageLoader.digest(source)).base64EncodedString()
      } else {
        kind = bundled ? .bundled : .remote
        self.source = source
      }
      self.fit = fit
      self.pixels = CGSize(width: ceil(pixels.width), height: ceil(pixels.height))
    }

    static func == (a: Self, b: Self) -> Bool {
      a.kind == b.kind && a.fit == b.fit && a.pixels == b.pixels
        && a.source.utf8.elementsEqual(b.source.utf8)
    }
  }

  private final class Flight {
    typealias Waiter = (
      pixels: CGSize, key: CacheKey, done: (Result<MacLoadedImage, Error>) -> Void
    )
    let lock = NSLock()
    var task: URLSessionDataTask?, data: Data?, diskFile: URL?
    var pendingMeta: DiskMeta?
    var cancelled = false, decoding = false
    var waiters: [UUID: Waiter] = [:]

    func start(_ task: URLSessionDataTask) {
      let stopped = lock.withLock { () -> Bool in
        if cancelled { return true }
        self.task = task
        return false
      }
      if stopped { task.cancel() } else { task.resume() }
    }

    func finishGroup(matching key: CacheKey) -> [Waiter] {
      lock.withLock {
        decoding = false
        return waiters.compactMap { $0.value.key == key ? $0.key : nil }.compactMap {
          waiters.removeValue(forKey: $0)
        }
      }
    }
  }

  private struct DiskMeta {
    let url: String
    let storedAtWallMs, maxAgeMs: Int64
    let noCache, mustRevalidate, immutable: Bool
  }

  private let decodeQueue = DispatchQueue(
    label: "exact.macos.image.decode", qos: .userInitiated, attributes: .concurrent)
  private let diskQueue = DispatchQueue(label: "exact.macos.image.disk", qos: .utility)
  // Only the serial disk queue resolves the cache path or starts HTTP.
  private lazy var cacheDir: URL = {
    let caches =
      FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
      ?? FileManager.default.temporaryDirectory
    let bundlePart = MacImageLoader.sanitizeCachePart(Bundle.main.bundleIdentifier ?? "exact-macos")
    return
      caches
      .appendingPathComponent("exact-macos-image-cache", isDirectory: true)
      .appendingPathComponent(bundlePart, isDirectory: true)
  }()
  private var createdCacheDir: URL?
  private lazy var delegate = MacImageSessionDelegate()
  private var session: URLSession?
  private let diskLimitBytes: Int64 = 128 * 1024 * 1024
  private var diskSpaceLeft: Int64 = 0
  private var bytesUntilScan: Int64 = 0
  // Share decoded pixels across policies, but never let a local read join a transfer.
  private struct Request: Hashable {
    let url: URL
    let kind: CacheOnlyField<UInt32>
  }
  private var flights: [Request: Flight] = [:]
  // The dictionary owns the entries. Reordering a hit never scans other images.
  private final class Entry {
    let key: CacheKey
    let image: MacLoadedImage
    unowned var older: Entry?
    unowned var newer: Entry?

    init(_ key: CacheKey, _ image: MacLoadedImage) {
      self.key = key
      self.image = image
    }
  }

  private var decoded: [CacheKey: Entry] = [:]
  private var oldest, newest: Entry?
  private(set) var decodedBytes = 0
  private let decodedLimit: Int
  private let pressure: DispatchSourceMemoryPressure
  var originOverride = ""

  init(decodedLimit: Int = 48 * 1024 * 1024) {
    self.decodedLimit = max(1, decodedLimit)
    pressure = DispatchSource.makeMemoryPressureSource(
      eventMask: [.warning, .critical], queue: .main)
    pressure.setEventHandler { [weak self] in
      guard let self else { return }
      self.trimForPressure(self.pressure.data)
    }
    pressure.resume()
  }

  func trimForPressure(_ event: DispatchSource.MemoryPressureEvent) {
    let critical = event.contains(.critical)
    trimDecoded(to: critical ? 0 : decodedLimit / 4)
    if critical { releaseMacAllocatorPages() }
  }

  private func remoteSession() -> URLSession {
    if let session { return session }
    let cfg = URLSessionConfiguration.ephemeral
    (cfg.urlCache, cfg.httpCookieStorage, cfg.urlCredentialStorage) = (nil, nil, nil)
    cfg.requestCachePolicy = .reloadIgnoringLocalCacheData
    (
      cfg.timeoutIntervalForRequest, cfg.timeoutIntervalForResource,
      cfg.httpMaximumConnectionsPerHost
    ) = (20, 60, 12)
    let session = URLSession(configuration: cfg, delegate: delegate, delegateQueue: nil)
    self.session = session
    return session
  }

  deinit {
    pressure.cancel()
    session?.invalidateAndCancel()
  }

  private static func sanitizeCachePart(_ raw: String) -> String {
    let clean = raw.lowercased().filter {
      ($0 >= "a" && $0 <= "z") || ($0 >= "0" && $0 <= "9") || $0 == "." || $0 == "-" || $0 == "_"
    }
    return clean.isEmpty ? "exact-macos" : clean
  }

  private func unlink(_ entry: Entry) {
    let (older, newer) = (entry.older, entry.newer)
    if let older { older.newer = newer } else { oldest = newer }
    if let newer { newer.older = older } else { newest = older }
    (entry.older, entry.newer) = (nil, nil)
  }

  private func append(_ entry: Entry) {
    (entry.older, entry.newer) = (newest, nil)
    newest?.newer = entry
    newest = entry
    if oldest == nil { oldest = entry }
  }

  private func cachedImage(_ key: CacheKey) -> MacLoadedImage? {
    guard let entry = decoded[key] else { return nil }
    if entry !== newest {
      unlink(entry)
      append(entry)
    }
    return entry.image
  }

  private func evict(_ entry: Entry) {
    unlink(entry)
    decoded.removeValue(forKey: entry.key)
    decodedBytes -= entry.image.bytes
    if entry.key.kind == .bundled { pictures.onRelease(entry.key.source, entry.key, nil) }
  }

  private func remember(_ img: MacLoadedImage, _ key: CacheKey) {
    if let old = decoded[key] { evict(old) }
    let bytes = img.bytes
    guard bytes <= decodedLimit else { return }
    while decodedBytes > decodedLimit - bytes, let oldest { evict(oldest) }
    let entry = Entry(key, img)
    decoded[key] = entry
    append(entry)
    decodedBytes += bytes
    if key.kind == .bundled {
      pictures.onRelease(key.source, key) { [weak self] in
        if let entry = self?.decoded[key] { self?.evict(entry) }
      }
    }
  }

  private static let hexDigits: [UInt8] = Array("0123456789abcdef".utf8)

  private static func digest(_ source: String) -> SHA256.Digest {
    var raw = source
    return raw.withUTF8 { SHA256.hash(data: UnsafeRawBufferPointer($0)) }
  }

  private func diskFile(for url: URL) -> URL {
    let digest = Self.digest(url.absoluteString)
    let file = String(unsafeUninitializedCapacity: 69) { dst in
      let hex = Self.hexDigits
      var i = 0
      for b in digest {
        (dst[i], dst[i + 1]) = (hex[Int(b >> 4)], hex[Int(b & 0xF)])
        i += 2
      }
      for byte in ".exic".utf8 {
        dst[i] = byte
        i += 1
      }
      return i
    }
    return cacheDir.appendingPathComponent(file)
  }

  private func trimDecoded(to cap: Int) {
    while decodedBytes > cap, let oldest { evict(oldest) }
    compactMacDict(&decoded, floor: 64)
  }

  func trimForIdle() {
    trimDecoded(to: min(decodedLimit, 4 << 20))
    compactMacDict(&flights, floor: 32)
    compactMacDict(&assetWaiters, floor: 32)
  }

  private static func parseDiskMeta(
    url: String, response: HTTPURLResponse?, nowWallMs: Int64
  ) -> DiskMeta? {
    guard let response else { return nil }
    func trim(_ token: Substring, quotes: Bool = false) -> Substring {
      func keep(_ c: Character) -> Bool { !c.isWhitespace && (!quotes || c != "\"") }
      guard let start = token.firstIndex(where: keep), let end = token.lastIndex(where: keep)
      else { return "" }
      return token[start...end]
    }
    func milliseconds(_ seconds: UInt64) -> Int64 {
      let (ms, overflow) = seconds.multipliedReportingOverflow(by: 1000)
      return overflow ? Int64.max : Int64(clamping: ms)
    }
    func field(_ name: String) -> String {
      response.value(forHTTPHeaderField: name)?.lowercased() ?? ""
    }
    for token in field("Vary").split(separator: ",") {
      let key = trim(token)
      if key == "*" || key == "authorization" || key == "cookie" { return nil }
    }
    var noCache = false
    var mustRevalidate = false
    var immutable = false
    var maxAgeMs: Int64 = 0
    for part in field("Cache-Control").split(separator: ",") {
      let directive = trim(part)
      switch directive {
      case "no-store": return nil
      case "no-cache": noCache = true
      case "must-revalidate": mustRevalidate = true
      case "immutable": immutable = true
      default:
        guard let eq = directive.firstIndex(of: "=") else { continue }
        let key = trim(directive[..<eq])
        if key == "no-cache" { noCache = true }
        if key == "max-age", let seconds = UInt64(trim(directive[eq...].dropFirst(), quotes: true))
        {
          maxAgeMs = milliseconds(seconds)
        }
      }
    }
    let ageMs = milliseconds(UInt64(trim(field("Age")[...])) ?? 0)
    let effectiveMaxAge = max(0, maxAgeMs - ageMs)
    if !immutable && (noCache || effectiveMaxAge <= 0) { return nil }
    return DiskMeta(
      url: url, storedAtWallMs: nowWallMs, maxAgeMs: effectiveMaxAge,
      noCache: noCache, mustRevalidate: mustRevalidate, immutable: immutable)
  }

  private static let exicHeader: [UInt8] = [0x45, 0x58, 0x49, 0x43, 1, 0]

  private static func encodeExic(meta: DiskMeta, body: Data) -> Data {
    let flags =
      "\(meta.mustRevalidate ? "1" : "0")\(meta.noCache ? "1" : "0")\(meta.immutable ? "1" : "0")"
    let metaBytes = Data("\(meta.url)\n\(meta.storedAtWallMs)\n\(meta.maxAgeMs)\n\(flags)".utf8)
    var out = Data(capacity: 10 + metaBytes.count + body.count)
    out.append(contentsOf: exicHeader)
    var mlen = UInt32(metaBytes.count).littleEndian
    withUnsafeBytes(of: &mlen) { out.append(contentsOf: $0) }
    out.append(metaBytes)
    out.append(body)
    return out
  }

  private static func decodeFreshExic(_ raw: Data, expectedURL: String, nowWallMs: Int64) -> Data? {
    guard raw.count >= 10, raw.starts(with: exicHeader) else { return nil }
    let length = raw.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 6, as: UInt32.self) }
    let start = raw.startIndex + 10
    let end = start + Int(UInt32(littleEndian: length))
    guard end < raw.endIndex, let meta = String(data: raw[start..<end], encoding: .utf8),
      case let lines = meta.split(separator: "\n", omittingEmptySubsequences: false),
      lines.count >= 4, lines[0] == expectedURL, lines[3].count >= 3,
      let storedAt = Int64(lines[1]), let maxAge = Int64(lines[2])
    else { return nil }
    let flags = lines[3].dropFirst()
    if flags.dropFirst().first != "1" {
      if flags.first == "1" || maxAge <= 0 { return nil }
      let (delta, overflow) = nowWallMs.subtractingReportingOverflow(storedAt)
      if overflow || delta < 0 || delta >= maxAge { return nil }
    }
    return raw[end...]
  }

  private func ensureCacheDir() throws {
    guard createdCacheDir != cacheDir else { return }
    try FileManager.default.createDirectory(at: cacheDir, withIntermediateDirectories: true)
    createdCacheDir = cacheDir
  }

  /// Writes `encoded` atomically to `file` on `diskQueue` and returns a mapped slice of the trailing
  /// `keepBytes` bytes when `keepBytes > 0`. Must run on `diskQueue`.
  @discardableResult
  private func writeToDisk(_ encoded: Data, to file: URL, keepBytes: Int = 0) -> Data? {
    let size = Int64(encoded.count)
    var growth = size
    // Only look up a replacement's old size if it could save a scan.
    if size < bytesUntilScan && size > diskSpaceLeft {
      let old = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize
      growth = max(0, size - Int64(old ?? 0))
    }
    let tmp = cacheDir.appendingPathComponent(UUID().uuidString + ".tmp", isDirectory: false)
    var mapped: Data?
    do {
      try ensureCacheDir()
      try encoded.write(to: tmp)
      // Map our own file before publishing it so another window replacing `file` cannot invalidate
      // the slice, and so we avoid reopening, re-parsing, and byte-comparing the written file.
      if keepBytes > 0, let bytes = try? Data(contentsOf: tmp, options: .mappedIfSafe),
        bytes.count == encoded.count
      {
        mapped = bytes.suffix(keepBytes)
      }
      guard rename(tmp.path, file.path) == 0 else {
        try? FileManager.default.removeItem(at: tmp)
        return nil
      }
    } catch {
      createdCacheDir = nil
      try? FileManager.default.removeItem(at: tmp)
      return nil
    }
    diskSpaceLeft -= growth
    bytesUntilScan -= size
    if diskSpaceLeft < 0 || bytesUntilScan <= 0 {
      evictDiskCacheIfNeeded()
    }
    return mapped
  }

  private func persist(_ encoded: Data, to file: URL) {
    diskQueue.async {
      self.writeToDisk(encoded, to: file)
    }
  }

  private func evictDiskCacheIfNeeded() {
    guard
      let urls = try? FileManager.default.contentsOfDirectory(
        at: cacheDir, includingPropertiesForKeys: [.fileSizeKey, .contentModificationDateKey])
    else { return }
    var items: [(URL, Int64, Date)] = []
    var total: Int64 = 0
    for u in urls where u.pathExtension == "exic" {
      autoreleasepool {
        let rv = try? u.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
        let sz = max(0, Int64(rv?.fileSize ?? 0))
        items.append((u, sz, rv?.contentModificationDate ?? .distantPast))
        let (next, ov) = total.addingReportingOverflow(sz)
        total = ov ? Int64.max : next
      }
    }
    // Other windows write here too. Count even same-size replacements toward the next scan.
    bytesUntilScan = 16 << 20
    defer { diskSpaceLeft = diskLimitBytes - total }
    guard total > diskLimitBytes else { return }
    let target = (diskLimitBytes / 5) * 4
    items.sort { $0.2 != $1.2 ? $0.2 < $1.2 : $0.0.lastPathComponent < $1.0.lastPathComponent }
    for (u, sz, _) in items {
      guard total > target else { break }
      if (try? FileManager.default.removeItem(at: u)) != nil { total = max(0, total - sz) }
    }
  }

  private func rewriteURL(_ url: URL) -> URL {
    guard !originOverride.isEmpty, let base = URL(string: originOverride),
      var next = URLComponents(url: url, resolvingAgainstBaseURL: false)
    else { return url }
    (next.scheme, next.host, next.port) = (base.scheme, base.host, base.port)
    return next.url ?? url
  }

  static func decodeCGImage(_ source: CGImageSource?, pixels: CGSize, fit: UInt32) throws
    -> MacLoadedImage
  {
    try autoreleasepool {
      if pixels == ImagePixels.whole, let file = ImagePixels.undecoded(source) {
        return MacLoadedImage(cgImage: file.image, natural: file.size, bytes: file.bytes)
      }
      let (cg, natural) = try ImagePixels.decode(
        source, pixels: pixels, fit: fit, allowFullImage: true)
      return MacLoadedImage(cgImage: cg, natural: natural)
    }
  }

  private static func diskHit(_ file: URL, _ url: URL) -> Data? {
    guard let raw = try? Data(contentsOf: file, options: .mappedIfSafe) else { return nil }
    return decodeFreshExic(
      raw, expectedURL: url.absoluteString, nowWallMs: Int64(Date().timeIntervalSince1970 * 1000))
  }

  // At its natural size a drawing takes two pixels a point, enough for a Retina display.
  // A bitmap of 40 MiB at most stays in the decoded cache.
  static func vectorSize(_ natural: CGSize, pixels: CGSize, fit: UInt32) -> CGSize {
    let fits = natural.width <= pixels.width && natural.height <= pixels.height
    let size =
      fit == 4 || (fit == 5 && fits)
      ? CGSize(width: natural.width * 2, height: natural.height * 2)
      : fittedSize(natural, in: pixels, fit: fit)
    let area = size.width * size.height
    let scale = min(1, 4096 / max(size.width, size.height), (10 * 1024 * 1024 / area).squareRoot())
    return CGSize(
      width: max(1, ceil(size.width * scale)), height: max(1, ceil(size.height * scale)))
  }

  private static func decodeRemote(_ data: Data, pixels: CGSize, fit: UInt32) throws
    -> MacLoadedImage
  {
    let source = ImagePixels.source(data)
    guard source.flatMap(CGImageSourceGetType) == nil,
      let svg = NSImageRep.class(forType: UTType.svg.identifier),
      NSImageRep.class(for: data) === svg
    else { return try decodeCGImage(source, pixels: pixels, fit: fit) }

    return try autoreleasepool {
      guard let image = NSImage(data: data), image.isValid else {
        throw CocoaError(.fileReadCorruptFile)
      }
      let natural = macSVGSize(data, image.size)
      guard natural.width > 0, natural.height > 0, max(natural.width, natural.height).isFinite
      else { throw CocoaError(.fileReadCorruptFile) }
      let size = vectorSize(natural, pixels: pixels, fit: fit)
      guard let space = CGColorSpace(name: CGColorSpace.sRGB),
        let bitmap = macDrawBitmap(
          size, 1, space,
          draw: { _ in
            image.draw(
              in: NSRect(origin: .zero, size: size), from: .zero, operation: .copy, fraction: 1)
          })
      else { throw CocoaError(.fileReadCorruptFile) }
      return MacLoadedImage(cgImage: bitmap, natural: natural, vector: true)
    }
  }

  @discardableResult
  func loadRemote(
    _ rawURL: URL, kind: UInt32 = 0, pixels: CGSize, fit: UInt32,
    done: @escaping (Result<MacLoadedImage, Error>) -> Void
  ) -> UUID {
    let url = rewriteURL(rawURL)
    let request = Request(url: url, kind: CacheOnlyField(kind))
    let key = CacheKey(url.absoluteString, pixels, fit)
    let ticket = UUID()
    if let cached = cachedImage(key) {
      done(.success(cached))
      return ticket
    }
    if let existing = flights[request] {
      let readyData = existing.lock.withLock { () -> Data? in
        existing.waiters[ticket] = (pixels, key, done)
        return existing.data
      }
      if readyData != nil { decodeNextWaiterGroup(request, flight: existing) }
      return ticket
    }
    let flight = Flight()
    flight.waiters[ticket] = (pixels, key, done)
    flights[request] = flight
    diskQueue.async { [weak self, weak flight] in
      guard let self, let flight else { return }
      let file = self.diskFile(for: url)
      if let bytes = Self.diskHit(file, url) {
        return self.decodeAndFinish(request, flight: flight, data: bytes)
      }
      if cacheOnlyImage(request.kind.value ?? 0) {
        return self.fail(request, flight, URLError(.resourceUnavailable))
      }
      var req = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
      req.setValue(
        "image/avif,image/webp,image/png,image/jpeg,*/*;q=0.8", forHTTPHeaderField: "Accept")
      let task = self.remoteSession().dataTask(with: req)
      self.delegate.register(task) { [weak self, weak flight] data, resp, err, redirected in
        guard let self, let flight else { return }
        let code = resp?.statusCode ?? 0
        if err == nil, let data, !data.isEmpty, (200..<300).contains(code) {
          // Defer EXIC disk persistence until decoding succeeds so corrupt HTTP 200 bytes
          // can never poison `ImageDiskCache` across relaunches (`LLP 1240.003`, `Wave 6b Bug #1`).
          // The first address can lead to another picture next time (LLP 1240.003 D1).
          let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
          if !redirected,
            let meta = Self.parseDiskMeta(
              url: url.absoluteString, response: resp, nowWallMs: nowMs)
          {
            flight.lock.withLock { (flight.pendingMeta, flight.diskFile) = (meta, file) }
          }
          self.decodeAndFinish(request, flight: flight, data: data)
        } else {
          self.fail(request, flight, err ?? NSError(domain: "image HTTP \(code)", code: code))
        }
      }
      flight.start(task)
    }
    return ticket
  }

  private func fail(_ request: Request, _ flight: Flight, _ error: Error) {
    DispatchQueue.main.async {
      guard self.flights[request] === flight else { return }
      self.flights.removeValue(forKey: request)
      let waiters = flight.lock.withLock {
        defer { flight.waiters.removeAll() }
        return flight.waiters.values
      }
      for waiter in waiters { waiter.done(.failure(error)) }
    }
  }

  private func decodeAndFinish(_ request: Request, flight: Flight, data: Data) {
    flight.lock.withLock { flight.data = data }
    DispatchQueue.main.async { [weak self, weak flight] in
      guard let self, let flight else { return }
      self.decodeNextWaiterGroup(request, flight: flight)
    }
  }

  // Recheck the live waiters after delivery. A callback can request
  // another size using the same bytes before it returns.
  private func decodeNextWaiterGroup(_ request: Request, flight: Flight) {
    guard flights[request] === flight else { return }
    let work = flight.lock.withLock { () -> (Data, Flight.Waiter?)? in
      guard !flight.decoding, let data = flight.data else { return nil }
      let first = flight.waiters.values.first
      flight.decoding = first != nil
      return (data, first)
    }
    guard let (data, maybeFirst) = work else { return }
    guard let first = maybeFirst else {
      flights.removeValue(forKey: request)
      return
    }
    let targetKey = first.key
    if let cached = cachedImage(targetKey) {
      for w in flight.finishGroup(matching: targetKey) { w.done(.success(cached)) }
      return decodeNextWaiterGroup(request, flight: flight)
    }
    decodeQueue.async { [weak self, weak flight] in
      guard let self, let flight else { return }
      /// Stores the picture when it is new, and gives its file (plus mapped body when `keep` is true).
      func store(keep: Bool) -> (URL, Data?)? {
        let (meta, file) = flight.lock.withLock { () -> (DiskMeta?, URL?) in
          defer { (flight.pendingMeta, flight.diskFile) = (nil, nil) }
          return (flight.pendingMeta, flight.diskFile)
        }
        guard let meta, let file else { return nil }
        let encoded = Self.encodeExic(meta: meta, body: data)
        if keep {
          let mapped = self.diskQueue.sync {
            self.writeToDisk(encoded, to: file, keepBytes: data.count)
          }
          return (file, mapped)
        }
        self.persist(encoded, to: file)
        return (file, nil)
      }
      // The uniform renderer's picture keeps its encoded bytes, so it is made of the stored ones.
      let stored = first.pixels == ImagePixels.whole ? store(keep: true) : nil
      let bytes = stored?.1 ?? data
      let result = Result {
        try Self.decodeRemote(bytes, pixels: first.pixels, fit: targetKey.fit)
      }
      switch (result, stored?.0) {
      case (.success, nil): _ = store(keep: false)
      case (.failure, let file?):
        self.diskQueue.async { try? FileManager.default.removeItem(at: file) }
      default: break
      }
      DispatchQueue.main.async {
        let callbacks = flight.finishGroup(matching: targetKey)
        if !callbacks.isEmpty, case .success(let loaded) = result {
          self.remember(loaded, targetKey)
        }
        for w in callbacks { w.done(result) }
        self.decodeNextWaiterGroup(request, flight: flight)
      }
    }
  }

  func cancel(_ rawURL: URL, _ ticket: UUID, kind: UInt32) {
    let request = Request(url: rewriteURL(rawURL), kind: CacheOnlyField(kind))
    guard let flight = flights[request] else { return }
    let (empty, task) = flight.lock.withLock { () -> (Bool, URLSessionDataTask?) in
      flight.waiters.removeValue(forKey: ticket)
      let empty = flight.waiters.isEmpty
      if empty { flight.cancelled = true }
      return (empty, empty ? flight.task : nil)
    }
    if empty {
      flights.removeValue(forKey: request)
      task?.cancel()
    }
  }

  private var assetWaiters: [CacheKey: [(Result<MacLoadedImage, Error>) -> Void]] = [:]
  private lazy var appFiles = ExactAppFiles(
    home: NSHomeDirectory(), mac: (ExactAppFiles.macImageID(), NSTemporaryDirectory()))

  var hasPendingLoads: Bool { !flights.isEmpty || !assetWaiters.isEmpty }

  func loadBundledAsset(
    _ relPath: String, pixels: CGSize, fit: UInt32 = 0,
    done: @escaping (Result<MacLoadedImage, Error>) -> Void
  ) {
    let appFile = relPath.utf8.starts(with: "app:/".utf8)
    let pictures = self.pictures
    guard !pictures.expired(relPath) else { return done(.failure(URLError(.resourceUnavailable))) }
    let kept = CacheKey(relPath, pixels, fit, bundled: true)
    // The app can write to its own file or replace it. The pixels of one count only while the
    // file they were read from is still there, unchanged.
    if let cached = cachedImage(kept) {
      if cached.file?.isCurrent != false { return done(.success(cached)) }
      if let old = decoded[kept] { evict(old) }
    }
    // A file can change while another request for the same path is in flight.
    let key = appFile ? CacheKey("app:/\(UUID())", pixels, fit, bundled: true) : kept
    assetWaiters[key, default: []].append(done)
    guard assetWaiters[key]?.count == 1 else { return }
    let release = macReleasePicture(relPath)
    let queue = appFile ? diskQueue : decodeQueue
    queue.async { [weak self] in
      guard let self else { return }
      let result = Result {
        let source: CGImageSource?
        var (original, file) = (MacImageOriginal(), nil as AppImageFile?)
        if let (bytes, scale) = try release?() {
          let image = try Self.decodeCGImage(ImagePixels.source(bytes), pixels: pixels, fit: fit)
          return image.atScale(scale)
        }
        if let data = pictures.read(relPath) {
          source = ImagePixels.source(data)
        } else if appFile {
          let (bytes, read) = try self.appFiles.imageBytes(relPath, limit: ImagePixels.encodedLimit)
          file = read
          original.keep(self.appFiles, relPath, read)
          source = ImagePixels.source(bytes)
        } else {
          guard let dir = Bundle.main.resourceURL else { throw CocoaError(.fileNoSuchFile) }
          let svg = relPath.suffix(4).lowercased() == ".svg"
          for (kind, scale) in [("3x.png", 3.0), ("png", 1.0)] where svg {
            let drawn = dir.appendingPathComponent("ExactImages/\(relPath).\(kind)")
            guard let data = try? Data(contentsOf: drawn, options: .mappedIfSafe) else { continue }
            let image = try Self.decodeCGImage(ImagePixels.source(data), pixels: pixels, fit: fit)
            return image.atScale(scale)
          }
          source =
            try imageDataURL(relPath, limit: ImagePixels.encodedLimit)
            ?? ImagePixels.source(
              Data(contentsOf: dir.appendingPathComponent(relPath), options: .mappedIfSafe))
        }
        let loaded = try Self.decodeCGImage(source, pixels: pixels, fit: fit)
        (loaded.original, loaded.file) = (original, file)
        return loaded
      }
      DispatchQueue.main.async {
        let waiters = self.assetWaiters.removeValue(forKey: key) ?? []
        let result = pictures.expired(relPath) ? .failure(URLError(.resourceUnavailable)) : result
        // No later view could use the pixels of a file that has changed since its read.
        if case .success(let img) = result, !appFile || img.file?.isCurrent == true {
          self.remember(img, kept)
        }
        for waiter in waiters { waiter(result) }
      }
    }
  }
}

@inline(__always) private func scaledSymbol<T>(_ font: T, _: UInt32) -> T { font }

@inline(__always) private func updateBorrowedPicture<T>(_: T) {}

/// Native macOS layer-backed image view supporting remote HTTP(S), bundled `Resources/assets/`,
/// SF Symbols (`symbol:sf/<name>`), all 5 `object-fit` modes, tinting, and `RowRecycle`.
final class SceneImageView: SceneIdentifiedView, MacBorderSurface {
  var edgeLayers: MacBorderLayers?
  var nodeId: UInt32
  var incarnation: UInt64 = 1
  private(set) weak var loader: MacImageLoader?
  private var interest: (URL, UUID)?
  private struct RasterTarget: Equatable { let pixels: CGSize, fit: UInt32 }
  private var rasterTarget: RasterTarget?
  private var displayScale: CGFloat = 1, requestedPointSize: CGFloat = 0
  private var layerScale: CGFloat = 1
  private var layerGravity: CALayerContentsGravity = .resize
  private var loadingRaster = false, needsMeasurement = false
  private var source = "", axLabel = ""
  private var kind: UInt32 = 0, fit: UInt32 = 0, imageGeneration: UInt32 = 0
  private(set) var natural = CGSize.zero
  var waitsForPicture: Bool { loadingRaster }
  var photoSource: String { source }
  var loadedKind: UInt32 { kind }
  var photoSize: CGSize {
    guard natural.width > 0, natural.height > 0 else { return bounds.size }
    return fittedSize(natural, in: bounds.size, fit: fit)
  }
  /// The fit that the displayed bitmap of an SVG was drawn for.
  private var vectorFit: UInt32?
  private(set) var currentImage: CGImage? {
    didSet { if currentImage !== oldValue { renderedTint = nil } }
  }
  private var renderedTint: CGColor?, tintColor: NSColor?, symbolAppearance: NSAppearance?
  var symbolPaintConfiguration: NSImage.SymbolConfiguration?
  private var requestedWeight = NSFont.Weight.regular
  private struct SymbolDrawing: Equatable {
    let size: CGSize
    // The variable value uses 30 bits. The remaining two hold the optical scale.
    let fit, symbolKey: UInt32
    var value: UInt32 { symbolKey & 0x3fff_ffff }
    var symbolScale: UInt32 { symbolKey >> 30 }
    let pointSize, scale: CGFloat
    let weight: NSFont.Weight
    let appearance: NSAppearance
    let tint: NSColor?
    let paint: NSImage.SymbolConfiguration?
    let direction: NSUserInterfaceLayoutDirection
  }
  private var symbolDrawing: SymbolDrawing?
  private var lastSymbolBounds: CGSize { symbolDrawing?.size ?? .zero }
  var axHidden = false
  let imageLayer = CALayer()
  var hasPicture: Bool { currentImage != nil || imageLayer.isHidden }
  var edgeBindings: [NSLayoutConstraint] = []
  private var backdrop: NSView?
  var imageEdges: UInt32 = 0 { didSet { if oldValue != imageEdges { remountEdges() } } }
  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
    updateDisplayScale()
    if imageEdges != 0 && (window == nil || backdrop == nil) { remountEdges() }
  }
  override func viewDidMoveToSuperview() {
    super.viewDidMoveToSuperview()
    if imageEdges != 0 { remountEdges() }
  }
  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
    updateDisplayScale()
  }
  override func viewDidEndLiveResize() {
    super.viewDidEndLiveResize()
    loadRaster()
  }
  deinit {
    guard let loader, let (url, ticket) = interest else { return }
    let cancel = { [kind] in loader.cancel(url, ticket, kind: kind) }
    if Thread.isMainThread { cancel() } else { DispatchQueue.main.async(execute: cancel) }
  }
  // Non-interactive images pass clicks through to enclosing buttons (`apps/shop`, `apps/apple-images`).
  override func hitTest(_ point: NSPoint) -> NSView? { padHit(point) }
  private func remountEdges() {
    // Offset anchors can outlive the old backdrop during a navigation transition.
    NSLayoutConstraint.deactivate(edgeBindings)
    edgeBindings = []
    imageLayer.removeFromSuperlayer()
    backdrop?.removeFromSuperview()
    let pair = mountImageEdges(self, imageEdges)
    backdrop = pair?.0
    (pair?.1.layer ?? layer)?.insertSublayer(imageLayer, at: 0)
    updateClip()
  }
  private func updateClip() {
    guard let layer else { return }
    let clips = ((fit == 3 || fit == 4) && backdrop == nil) || layer.cornerRadius > 0
    if layer.masksToBounds != clips { layer.masksToBounds = clips }
  }

  private var onNatural: ((CGSize?) -> Void)?

  private static let noLayerActions: [String: CAAction] = [
    "position": NSNull(), "bounds": NSNull(), "contents": NSNull(), "contentsGravity": NSNull(),
    "contentsScale": NSNull(),
  ]
  private static let srgbSpace = CGColorSpace(name: CGColorSpace.sRGB)

  private static let darkSymbolInk = NSColor(srgbRed: 0.92, green: 0.93, blue: 0.96, alpha: 1)
  private static let lightSymbolInk = NSColor(srgbRed: 0.12, green: 0.13, blue: 0.16, alpha: 1)
  init(nodeId: UInt32, frame: NSRect = .zero) {
    self.nodeId = nodeId
    super.init(frame: frame, autoresizes: true)
    imageLayer.actions = Self.noLayerActions
    // The view is flipped. CGImages need an upright sublayer.
    imageLayer.isGeometryFlipped = false
    layer?.cornerCurve = .continuous
    layer?.addSublayer(imageLayer)
  }

  private var original = MacImageOriginal()

  func originalImageData() -> Data? {
    guard kind == 1, currentImage != nil, rasterTarget != nil else { return nil }
    return original.read(source)
  }

  private func clearImage() {
    original = MacImageOriginal()
    incarnation &+= 1
    if let (url, ticket) = interest { loader?.cancel(url, ticket, kind: kind) }
    (interest, rasterTarget, symbolDrawing, currentImage) = (nil, nil, nil, nil)
    (loadingRaster, needsMeasurement, vectorFit) = (false, false, nil)
    (natural, imageLayer.contents) = (.zero, nil)
    updateBorrowedPicture(self)
  }

  func resetForRecycle(newId: UInt32, bundledSource: @autoclosure () -> String? = nil) {
    clearArrival(self)
    clearReplacingSymbol()
    (imageEdges, nodeId) = (0, newId)
    // A finished bundled raster is immutable, unlike a file the app wrote. The new row still
    // owns a fresh size report, even if both nodes had the same generation.
    if kind == 1, !loadingRaster, currentImage != nil, renderedTint == nil,
      !source.utf8.starts(with: "app:/".utf8),
      let next = bundledSource(), source.utf8.elementsEqual(next.utf8)
    {
      incarnation &+= 1
      (rasterTarget, needsMeasurement) = (nil, true)
    } else {
      clearImage()
      (source, kind, fit) = ("", 0, 0)
    }
    (tintColor, symbolPaintConfiguration, symbolAppearance, onNatural) = (nil, nil, nil, nil)
    (requestedPointSize, requestedWeight, axHidden) = (0, .regular, false)
    if !axLabel.isEmpty {
      axLabel = ""
      setAccessibilityLabel(nil)
    }
    if !axIdentifier.isEmpty { setAccessibilityIdentifier("") }
    if appearance != nil { appearance = nil }
    applyBoxChrome(nil, dark: false)
  }

  func configure(
    source: String, kind: UInt32, fit: UInt32, tint: NSColor?, drawing: NSAppearance? = nil,
    generation: UInt32 = 0, label: String, symbolPointSize: CGFloat? = nil,
    symbolWeight: NSFont.Weight = .regular, symbolValue: UInt32 = 0, symbolScale: UInt32 = 0,
    replace: Bool = false,
    hintSize: CGSize = .zero, scale: CGFloat, held: MacLoadedImage? = nil, loader: MacImageLoader,
    onNatural: ((CGSize?) -> Void)?
  ) {
    (self.onNatural, self.tintColor, symbolAppearance) = (
      onNatural, tint, kind == 2 ? drawing : nil
    )
    if imageGeneration != generation {
      (imageGeneration, needsMeasurement) = (generation, true)
      if currentImage == nil && !loadingRaster { rasterTarget = nil }
    }
    if !axLabel.utf8.elementsEqual(label.utf8) {
      axLabel = label
      setAccessibilityLabel(label.isEmpty ? nil : label)
      setAccessibilityRole(.image)
    }
    // Canonically equivalent spellings can identify different image resources.
    let changed =
      self.kind != kind || self.loader !== loader || !self.source.utf8.elementsEqual(source.utf8)
    if self.fit != fit {
      self.fit = fit
      updateClip()
    }
    if changed {
      clearImage()
      (self.loader, self.source, self.kind) = (loader, source, kind)
    }
    if !replace || kind != 2 || source.isEmpty { clearReplacingSymbol() }
    if source.isEmpty {
      if changed { onNatural?(nil) }
      return
    }
    displayScale = scale
    if kind == 2 {
      (requestedPointSize, requestedWeight) = (
        symbolPointSize ?? NSFont.systemFontSize, symbolWeight
      )
      return renderSymbol(
        source, tint: tint, hintSize: hintSize, symbolKey: symbolValue | symbolScale << 30,
        replace: replace)
    }
    if !changed { displayImage(natural) } else if let held { show(held, fit: 4) }
    // The scene configures a recycled view before placing its new frame.
    sizeRaster(
      CGSize(
        width: hintSize.width > 0 ? hintSize.width : bounds.width,
        height: hintSize.height > 0 ? hintSize.height : bounds.height))
  }

  private func sizeRaster(_ size: CGSize) {
    let pixels = CGSize(
      width: ceil(max(64, size.width > 0 ? size.width : 256) * displayScale),
      height: ceil(max(64, size.height > 0 ? size.height : 256) * displayScale))
    // The uniform renderer resamples the whole picture, whatever its fit is.
    let target =
      macosIsUniform
      ? RasterTarget(pixels: ImagePixels.whole, fit: 4) : RasterTarget(pixels: pixels, fit: fit)
    defer {
      if currentImage == nil { awaitPicture(self, target.pixels, target.fit, displayScale) }
    }
    guard target != rasterTarget else { return }
    rasterTarget = target
    loadRaster()
  }

  private func loadRaster() {
    guard !loadingRaster, let target = rasterTarget, let loader else { return }
    if let currentImage {
      let (width, height) = (CGFloat(currentImage.width), CGFloat(currentImage.height))
      let small: Bool
      if let vectorFit {
        let size = MacImageLoader.vectorSize(natural, pixels: target.pixels, fit: target.fit)
        // A filled bitmap has the shape of its box, which is wrong for any other fit.
        small = width < size.width || height < size.height || (vectorFit < 2 && target.fit > 1)
      } else {
        let edge = ImagePixels.longestEdge(natural, pixels: target.pixels, fit: target.fit)
        small = max(width, height) < edge
      }
      guard !inLiveResize, small else { return }
    }
    let expected = incarnation
    loadingRaster = true
    let finish: (Result<MacLoadedImage, Error>) -> Void = { [weak self] result in
      guard let self, self.incarnation == expected else { return }
      (self.interest, self.loadingRaster) = (nil, false)
      updateBorrowedPicture(self)
      switch result {
      case .success(let loaded):
        pictureArrived(self)
        self.show(loaded, fit: target.fit)
        // Collapse intervening resizes into at most one follow-up request.
        if self.incarnation == expected && self.rasterTarget != target { self.loadRaster() }
      case .failure:
        if cacheOnlyImage(self.kind) {
          self.currentImage = nil
          self.displayImage(.zero)
        }
        if self.currentImage == nil { self.onNatural?(nil) }
      }
    }
    if kind == 0 || cacheOnlyImage(kind), let url = URL(string: source) {
      let ticket = loader.loadRemote(
        url, kind: kind, pixels: target.pixels, fit: target.fit, done: finish)
      if incarnation == expected && loadingRaster && rasterTarget == target {
        interest = (url, ticket)
      }
    } else if kind == 1 {
      loader.loadBundledAsset(source, pixels: target.pixels, fit: target.fit, done: finish)
    } else {
      loadingRaster = false
      if currentImage == nil { onNatural?(nil) }
    }
  }

  private func show(_ loaded: MacLoadedImage, fit: UInt32) {
    vectorFit = loaded.vector ? fit : nil
    original = loaded.original
    currentImage = loaded.cgImage
    displayImage(loaded.natural)
  }

  private func updateDisplayScale() {
    guard let window, !source.isEmpty else { return }
    let scale = macRasterScale(self, window.backingScaleFactor)
    guard displayScale != scale else { return }
    (displayScale, needsLayout) = (scale, true)
  }

  private func clearReplacingSymbol() {
    if imageLayer.isHidden {
      imageLayer.isHidden = false
      _ = macReplacingSymbol(self, nil, nil, nil, 0, 0, nil)
    }
  }

  private func renderSymbol(
    _ name: String, tint: NSColor?, hintSize: CGSize, symbolKey: UInt32, replace: Bool
  ) {
    let pointSize = requestedPointSize
    let drawing = symbolAppearance ?? effectiveAppearance
    // The scene hint can differ from the placed frame by a fraction of a pixel.
    let placed = superview != nil && bounds.width > 1 && bounds.height > 1
    let size = placed || hintSize.width <= 1 || hintSize.height <= 1 ? bounds.size : hintSize
    let next = SymbolDrawing(
      size: size, fit: fit, symbolKey: symbolKey, pointSize: pointSize,
      scale: displayScale, weight: requestedWeight,
      appearance: drawing, tint: tint, paint: symbolPaintConfiguration,
      direction: userInterfaceLayoutDirection)
    if symbolDrawing == next && hasPicture && replace == imageLayer.isHidden
      && !(replace && needsMeasurement) && natural != .zero
    {
      return displayImage(natural)
    }
    drawing.performAsCurrentDrawingAppearance {
      // Opaque template ink preserves the entire mask. Recolor it without
      // keeping another bitmap or asking AppKit to draw the symbol again.
      if !replace, let previous = symbolDrawing, previous.paint == nil, next.paint == nil,
        previous.size == size, previous.fit == fit, previous.pointSize == pointSize,
        previous.weight == requestedWeight, previous.scale == displayScale,
        previous.direction == next.direction, previous.symbolKey == next.symbolKey,
        previous.tint?.cgColor.alpha == 1, let tint, let image = currentImage, natural != .zero
      {
        let result = tintedRasterImage(image, tint: tint.cgColor)
        if result !== image {
          (symbolDrawing, currentImage) = (next, result)
          return displayImage(natural)
        }
      }
      drawSymbol(name, next, replace: replace)
    }
  }

  private func drawSymbol(_ name: String, _ drawing: SymbolDrawing, replace: Bool) {
    let symbolName = name.hasPrefix("sf/") ? String(name.dropFirst(3)) : name
    // Feeding the placed frame into AppKit's measurement can make the next frame grow.
    var cfg = NSImage.SymbolConfiguration(pointSize: drawing.pointSize, weight: drawing.weight)
    if let paint = drawing.paint { cfg = cfg.applying(paint) }
    cfg = scaledSymbol(cfg, drawing.symbolScale)
    let icon = macTemplateIcon(name, drawing.pointSize)
    var resolved = symbolName
    let img =
      icon
      ?? symbolNamed(symbolName) { candidate in
        resolved = candidate
        return macSymbol(candidate, drawing.value, axLabel)?
          .withSymbolConfiguration(cfg)
      }
    guard let img else {
      clearReplacingSymbol()
      if currentImage == nil { onNatural?(nil) }
      return
    }
    let refSize = drawing.size
    let targetSize = refSize.width > 1 && refSize.height > 1 ? refSize : img.size
    // Untinted template SF Symbols default to adaptive light/dark foreground ink instead of
    // hard black so they remain legible in dark mode (`Wave 3b Bug #6`).
    let effectiveTint =
      drawing.tint
      ?? (drawing.appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        ? Self.darkSymbolInk : Self.lightSymbolInk)
    let tint = icon != nil || symbolIsTemplate(drawing.paint) ? effectiveTint : nil
    if replace, icon == nil,
      macReplacingSymbol(
        self, nil, img, resolved, nodeId, imageGeneration, tint, value: drawing.value)
    {
      imageLayer.isHidden = true
      currentImage = nil
    } else {
      clearReplacingSymbol()
      guard let cg = symbolBitmap(img, size: targetSize, tint: tint) else {
        // Keep the previous pixels visible but retry even if placement is unchanged.
        symbolDrawing = nil
        return
      }
      currentImage = cg
    }
    let previous = symbolDrawing
    symbolDrawing = drawing
    if previous?.pointSize == drawing.pointSize, previous?.weight == drawing.weight,
      previous?.symbolScale == drawing.symbolScale, previous?.value != drawing.value,
      natural != .zero
    {
      return displayImage(natural)
    }
    // Symbols of one font share its line height, so labels below a row of them line up.
    let font = NSFont.systemFont(ofSize: drawing.pointSize, weight: drawing.weight)
    let line = icon == nil ? (font.ascender - font.descender).rounded() : 0
    displayImage(CGSize(width: img.size.width, height: max(img.size.height, line)))
  }

  // The symbol bitmap already fills the layer. Fit the glyph inside it before
  // rasterizing, so a crop only allocates pixels for the visible box.
  func symbolRect(_ natural: CGSize, in box: CGRect) -> CGRect {
    guard natural.width > 0, natural.height > 0 else { return box }
    let size = fittedSize(natural, in: box.size, fit: [2, 3, 4, 5].contains(fit) ? fit : 2)
    return CGRect(
      origin: CGPoint(x: box.midX - size.width / 2, y: box.midY - size.height / 2), size: size)
  }

  // AppKit can choose a single-resolution bitmap when drawing without a context.
  private func symbolBitmap(_ image: NSImage, size: CGSize, tint: NSColor?) -> CGImage? {
    guard let space = Self.srgbSpace else { return nil }
    return macDrawBitmap(size, displayScale, space) { context in
      let rect = NSRect(origin: .zero, size: size)
      image.draw(
        in: symbolRect(image.size, in: rect), from: .zero, operation: .sourceOver, fraction: 1,
        respectFlipped: false,
        hints: [.userInterfaceLayoutDirection: userInterfaceLayoutDirection.rawValue])
      if let tint {
        context.setBlendMode(.sourceIn)
        context.setFillColor(tint.cgColor)
        context.fill(rect)
      }
    }
  }

  override func layout() {
    if edgeBindings.contains(where: { !$0.isActive }) { remountEdges() }
    super.layout()
    updateDisplayScale()
    edgeLayers?.layout(self)
    if kind == 2 && !source.isEmpty && bounds.width > 1 && bounds.height > 1
      && (bounds.size != lastSymbolBounds || displayScale != symbolDrawing?.scale)
    {
      return renderSymbol(
        source, tint: tintColor, hintSize: bounds.size, symbolKey: symbolDrawing?.symbolKey ?? 0,
        replace: imageLayer.isHidden)
    }
    if rasterTarget != nil && bounds.width > 0 && bounds.height > 0 { sizeRaster(bounds.size) }
    applyImageLayer()
    updateBorrowedPicture(self)
  }

  func applyBoxChrome(_ paint: ExactScenePaint?, dark: Bool) {
    if macosIsUniform { return }
    applySurfacePaint(paint, dark: dark, curve: .circular)
    updateClip()
  }

  private func tintedRasterImage(_ cg: CGImage, tint: CGColor) -> CGImage {
    let (w, h) = (cg.width, cg.height)
    guard w > 0, h > 0, let cs = Self.srgbSpace, let ctx = macBitmapContext(w, h, 1, cs)
    else { return cg }
    let rect = CGRect(x: 0, y: 0, width: w, height: h)
    ctx.draw(cg, in: rect)
    ctx.setBlendMode(.sourceIn)
    ctx.setFillColor(tint)
    ctx.fill(rect)
    return ctx.makeImage() ?? cg
  }

  // Core retires the size on a generation change. Keep valid pixels, but
  // wait for a successful drawing before reporting a replacement's size.
  private func displayImage(_ size: CGSize) {
    if natural != size { (natural, needsMeasurement) = (size, true) }
    applyImageLayer()
    if needsMeasurement, let onNatural, size.width > 0, size.height > 0 {
      needsMeasurement = false
      onNatural(size)
    }
  }

  /// Gives the uniform renderer the decoded picture. A view that is on no page needs to be told whose
  /// it is.
  func givePicture(to host: SessionView? = nil) {
    let shown = currentImage.map { (source, $0) } ?? standIn(self).map { ($0.2, $0.0) }
    guard kind != 2, let (name, image) = shown else { return }
    let above = sequence(first: self as NSView, next: \.superview)
    guard let host = host ?? above.first(where: { $0 is SessionView }) as? SessionView
    else { return Self.unplaced.add(self) }
    giveMacUniform(host, name, image)
  }

  /// Views that had a picture for the uniform renderer while they were on no page.
  private static let unplaced = NSHashTable<SceneImageView>.weakObjects()

  /// Gives the pictures of a page's views that had them before they were on it.
  static func givePictures(to host: SessionView) {
    guard unplaced.count > 0 else { return }
    for view in unplaced.allObjects where host.views[view.nodeId] === view {
      unplaced.remove(view)
      view.givePicture(to: host)
    }
  }

  func applyImageLayer() {
    // A symbol is AppKit's own drawing.
    if macosIsUniform && kind != 2 { return givePicture() }
    let preview = standIn(self)
    let currentImage = self.currentImage ?? preview?.0
    let natural = preview?.1 ?? self.natural
    if imageLayer.frame != bounds { imageLayer.frame = bounds }
    // The layer already holds the tinted pixels. Layout only changes how they fit.
    if let cg = currentImage, kind != 2, let tint = tintColor?.cgColor {
      if renderedTint != tint || imageLayer.contents == nil {
        let result = tintedRasterImage(cg, tint: tint)
        imageLayer.contents = result
        renderedTint = result === cg ? nil : tint
      }
    } else {
      renderedTint = nil
      if imageLayer.contents as AnyObject? !== currentImage { imageLayer.contents = currentImage }
    }
    let usesCenter =
      fit == 4
      || (fit == 5 && natural.width <= bounds.width && natural.height <= bounds.height)
    // At natural size each raster pixel occupies one point, including on Retina.
    var nextScale = usesCenter && kind != 2 ? 1.0 : displayScale
    if usesCenter, kind != 2, let cg = currentImage, natural.width > 0, natural.height > 0 {
      nextScale = CGFloat(max(cg.width, cg.height)) / max(natural.width, natural.height)
    }
    if layerScale != nextScale {
      imageLayer.contentsScale = nextScale
      layerScale = nextScale
    }
    let gravity: CALayerContentsGravity =
      switch fit {
      case 2, 5: usesCenter ? .center : .resizeAspect
      case 3: .resizeAspectFill
      case 4: .center
      default: .resize
      }
    if layerGravity != gravity {
      imageLayer.contentsGravity = gravity
      layerGravity = gravity
    }
  }

  override func isAccessibilityElement() -> Bool { !axHidden && !axLabel.isEmpty }
  override func accessibilityRole() -> NSAccessibility.Role? { .image }
  override func accessibilityLabel() -> String? { axLabel.isEmpty ? nil : axLabel }
}

@MainActor @inline(__always)
func mountImageEdges<T: NSView>(_: T, _: UInt32) -> (NSView, NSView)? { nil }

@inline(__always) private func macSVGSize<T>(_: T, _ measured: CGSize) -> CGSize { measured }

@inline(__always) private func symbolIsTemplate<T>(_ paint: T?) -> Bool { paint == nil }
private func variableSymbol<T>(_: String, _: T, _: String?) -> NSImage? { nil }

func macSymbol(_ name: String, _ value: UInt32, _ label: String?) -> NSImage? {
  variableSymbol(name, value, label)
    ?? NSImage(systemSymbolName: name, accessibilityDescription: label)
}

@MainActor @inline(__always) func macReplacingSymbol<T: NSView>(
  _: T, _: NSButtonCell?, _: NSImage?, _: String?, _: UInt32, _: UInt32, _: NSColor?,
  value: UInt32 = 0
) -> Bool { false }

@inline(__always) private func standIn<T>(_: T) -> (CGImage, CGSize, String)? { nil }
@inline(__always) private func clearArrival<T>(_: T) {}
@inline(__always) private func awaitPicture<T>(_: T, _: CGSize, _: UInt32, _: CGFloat) {}
@inline(__always) private func pictureArrived<T>(_: T) {}
