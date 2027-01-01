import CryptoKit
import Darwin
import Foundation
import ImageIO
import UIKit

/// Multi-session-safe persistent encoded image disk cache (`LLP 1240.003` D2, `P12`, `P13`).
///
/// Stores each image as one self-describing atomic file `<sha256(url)>.exic` with layout:
/// `[magic "EXIC" (4B) | version=1 (2B) | metaLen (4B) | metaUTF8 | encodedBytes]`.
/// Zero shared mutable index file prevents `--two` / multi-window corruption, supports >4 MiB
/// images (avoiding `URLCache`'s 5% single-entry cap), and strictly enforces RFC 9111
/// (`no-store`, `must-revalidate`, `no-cache`, `Vary: *`, `Age`, `ETag`/`304`,
/// `stale-while-revalidate`).
final class ImageDiskCache: @unchecked Sendable {
  static let encodedLimit = ImagePixels.encodedLimit

  struct EntryMeta {
    let url: String
    let etag: String?
    let lastModified: String?
    let storedAtWallMs: Int64
    let maxAgeMs: Int64
    let swrMs: Int64
    let mustRevalidate: Bool
    let noCache: Bool
    let immutable: Bool
    let byteLen: Int
    let policyMaxAgeMs: Int64
    let policySwrMs: Int64
    let staleRemainingMs: Int64

    init(
      url: String, etag: String?, lastModified: String?, storedAtWallMs: Int64,
      maxAgeMs: Int64, swrMs: Int64, mustRevalidate: Bool, noCache: Bool, immutable: Bool,
      byteLen: Int, policyMaxAgeMs: Int64? = nil, policySwrMs: Int64? = nil,
      staleRemainingMs: Int64? = nil
    ) {
      self.url = url
      self.etag = etag
      self.lastModified = lastModified
      self.storedAtWallMs = storedAtWallMs
      self.maxAgeMs = max(0, maxAgeMs)
      self.swrMs = max(0, swrMs)
      self.mustRevalidate = mustRevalidate
      self.noCache = noCache
      self.immutable = immutable
      self.byteLen = byteLen
      self.policyMaxAgeMs = max(0, policyMaxAgeMs ?? maxAgeMs)
      self.policySwrMs = max(0, policySwrMs ?? swrMs)
      if let staleRemainingMs {
        self.staleRemainingMs = max(0, staleRemainingMs)
      } else {
        self.staleRemainingMs =
          self.swrMs > 0 ? ImageDiskCache.saturatingAdd(self.maxAgeMs, self.swrMs) : 0
      }
    }
  }

  struct CachedEntry {
    let meta: EntryMeta
    let data: Data
  }

  enum Freshness {
    case fresh
    case staleWhileRevalidate
    case revalidate
    case expired
  }

  private let dir: URL
  private let maxBytes: Int64
  private let io = DispatchQueue(label: "exact.image.disk", qos: .utility)
  private let lookupQueue = DispatchQueue(
    label: "exact.image.lookup", qos: .userInitiated, attributes: .concurrent)
  private let lock = NSLock()
  private var bytesUntilSweep: Int64 = 0
  private var pendingWrites: [String: Int] = [:]
  private var activeLookups = 0
  private var pendingLookups: [(URL, (CachedEntry?) -> Void)?] = []
  private var lookupHead = 0
  private let maxConcurrentLookups = 4

  init(
    partition: String = "public",
    maxBytes: Int64 = 128 * 1024 * 1024,
    baseDirectory: URL? = nil
  ) {
    let safePart = Self.sanitizePartition(partition)
    let caches =
      baseDirectory
      ?? FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
      ?? FileManager.default.temporaryDirectory
    self.dir = caches.appendingPathComponent("exact-image-cache", isDirectory: true)
      .appendingPathComponent(safePart, isDirectory: true)
    self.maxBytes = max(1, maxBytes)
    let directory = self.dir
    io.async {
      try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }
  }

  /// Lock-bounded off-main disk lookup (`LLP 1240.005` D1, `P2`, `P6`).
  /// Caps concurrent disk reads at `maxConcurrentLookups` without blocking GCD threads on semaphores,
  /// and runs `completion` directly on `lookupQueue` so cache-miss callers can start `URLSessionDataTask`
  /// off-main without waiting on the main run loop.
  func lookupAsync(_ url: URL, completion: @escaping (CachedEntry?) -> Void) {
    lock.lock()
    // A decoded image can leave memory before its encoded bytes reach disk.
    // Wait for that URL's write without occupying a lookup slot.
    if pendingWrites[url.absoluteString] != nil {
      lock.unlock()
      io.async { self.lookupAsync(url, completion: completion) }
      return
    }
    pendingLookups.append((url, completion))
    lock.unlock()
    drainLookups()
  }

  private func drainLookups() {
    while true {
      lock.lock()
      guard activeLookups < maxConcurrentLookups, lookupHead < pendingLookups.count else {
        lock.unlock()
        return
      }
      // Only slots strictly before the head have been cleared.
      let (url, completion) = pendingLookups[lookupHead]!
      pendingLookups[lookupHead] = nil
      lookupHead += 1
      if lookupHead == pendingLookups.count {
        pendingLookups.removeAll(keepingCapacity: true)
        lookupHead = 0
      } else if lookupHead >= 64 && lookupHead * 2 >= pendingLookups.count {
        pendingLookups.removeFirst(lookupHead)
        lookupHead = 0
      }
      activeLookups += 1
      lock.unlock()
      lookupQueue.async { [weak self] in
        guard let self else {
          completion(nil)
          return
        }
        let entry = self.readEntry(url)
        completion(entry)
        self.lock.withLock { self.activeLookups -= 1 }
        self.drainLookups()
      }
    }
  }

  func lookup(_ url: URL) -> CachedEntry? {
    io.sync { readEntry(url) }
  }

  private func readEntry(_ url: URL) -> CachedEntry? {
    let file = entryURL(for: url.absoluteString)
    // A picture can keep its encoded bytes for as long as it is shown. Mapped, they are pages of the
    // file, which the system can read again, and not the app's own memory. That is safe because an
    // entry never changes (a newer one takes its name), and a mapping outlives the name.
    // `mappedIfSafe` reads a file that iOS closes while the device is locked, and one on a volume
    // that can go away.
    guard let raw = try? Data(contentsOf: file, options: .mappedIfSafe),
      let entry = Self.decodeExic(raw),
      entry.meta.url == url.absoluteString
    else { return nil }
    // Touch mtime lazily (at most once per 60 s) to minimize flash writes.
    var metadata = stat()
    if lstat(file.path, &metadata) == 0,
      Date().timeIntervalSince1970
        - (Double(metadata.st_mtimespec.tv_sec)
          + Double(metadata.st_mtimespec.tv_nsec) * 1e-9) > 60
    {
      io.async {
        try? FileManager.default.setAttributes(
          [.modificationDate: Date()], ofItemAtPath: file.path)
      }
    }
    return entry
  }

  func freshness(_ meta: EntryMeta, nowWallMs: Int64, inSessionDelivered: Bool) -> Freshness {
    if meta.immutable { return .fresh }
    let (rawDelta, overflow) = nowWallMs.subtractingReportingOverflow(meta.storedAtWallMs)
    // Clamp against backward wall-clock jumps so TTL never extends past maxAgeMs.
    let delta = overflow || rawDelta < 0 ? Int64.max : rawDelta
    if !meta.noCache {
      if delta < meta.maxAgeMs { return .fresh }
      if !meta.mustRevalidate {
        if inSessionDelivered { return .fresh }
        if delta < meta.staleRemainingMs { return .staleWhileRevalidate }
      }
    }
    return meta.etag != nil || meta.lastModified != nil ? .revalidate : .expired
  }

  func store(
    _ url: URL,
    response: HTTPURLResponse?,
    data: Data,
    nowWallMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
  ) {
    guard let meta = metadata(url, response, data.count, nowWallMs) else { return }
    enqueueWrite(meta, data)
  }

  private func metadata(_ url: URL, _ response: HTTPURLResponse?, _ count: Int, _ now: Int64)
    -> EntryMeta?
  {
    guard count > 0, count <= Self.encodedLimit else { return nil }
    let headers = Self.extractHeaders(response)
    return Self.parseMeta(
      url: url.absoluteString, headers: headers, byteLen: count, nowWallMs: now)
  }

  /// Stores a picture and gives its bytes as the entry's pages, or `data` when it was not stored.
  /// It waits for the write, so it is not for the main thread.
  func keep(_ url: URL, response: HTTPURLResponse?, data: Data) -> Data {
    let now = Int64(Date().timeIntervalSince1970 * 1000)
    guard let meta = metadata(url, response, data.count, now) else { return data }
    lock.withLock { pendingWrites[meta.url, default: 0] += 1 }
    return io.sync {
      defer { wrote(meta.url) }
      return writeAtomic(target: entryURL(for: meta.url), meta: meta, body: data, keep: true)
        ?? data
    }
  }

  private func enqueueWrite(_ meta: EntryMeta, _ data: Data) {
    lock.lock()
    pendingWrites[meta.url, default: 0] += 1
    io.async { [self] in
      writeAtomic(target: entryURL(for: meta.url), meta: meta, body: data)
      wrote(meta.url)
    }
    lock.unlock()
  }

  private func wrote(_ url: String) {
    lock.withLock {
      pendingWrites[url]? -= 1
      if pendingWrites[url] == 0 { pendingWrites.removeValue(forKey: url) }
    }
  }

  func refreshMetadata(
    _ url: URL,
    existing: CachedEntry,
    response: HTTPURLResponse?,
    nowWallMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
  ) {
    let headers = Self.extractHeaders(response)
    guard
      let merged = Self.parseMeta(
        url: url.absoluteString,
        headers: headers,
        byteLen: existing.data.count,
        nowWallMs: nowWallMs,
        prior: existing.meta)
    else {
      remove(url)
      return
    }
    enqueueWrite(merged, existing.data)
  }

  func remove(_ url: URL) {
    let target = entryURL(for: url.absoluteString)
    io.async { try? FileManager.default.removeItem(at: target) }
  }

  func currentDiskUsage() -> Int64 {
    io.sync { scan()?.total ?? 0 }
  }

  private func scan() -> (items: [(URL, Int64, Date)], total: Int64)? {
    guard
      let urls = try? FileManager.default.contentsOfDirectory(
        at: dir, includingPropertiesForKeys: [.fileSizeKey, .contentModificationDateKey])
    else { return nil }
    var items: [(URL, Int64, Date)] = []
    var total: Int64 = 0
    for u in urls where u.pathExtension == "exic" {
      let rv = try? u.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
      let sz = max(0, Int64(rv?.fileSize ?? 0))
      let dt = rv?.contentModificationDate ?? .distantPast
      items.append((u, sz, dt))
      total = Self.saturatingAdd(total, sz)
    }
    return (items, total)
  }

  @discardableResult
  private func writeAtomic(target: URL, meta: EntryMeta, body: Data, keep: Bool = false) -> Data? {
    var mapped: Data?
    let payload = Self.encodeExic(meta: meta, body: body)
    let tmp = dir.appendingPathComponent(UUID().uuidString + ".tmp", isDirectory: false)
    do {
      try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      try payload.write(to: tmp)
      // Map our own file before publishing it. Another session may replace it immediately.
      if keep, let bytes = try? Data(contentsOf: tmp, options: .mappedIfSafe),
        bytes.count == payload.count
      {
        mapped = bytes.suffix(body.count)
      }
      guard rename(tmp.path, target.path) == 0 else {
        try? FileManager.default.removeItem(at: tmp)
        return nil
      }
    } catch {
      try? FileManager.default.removeItem(at: tmp)
      return nil
    }

    charge(payload.count)
    return mapped
  }

  private func charge(_ count: Int) {
    // Charge replacements in full until the next scan reconciles the directory.
    bytesUntilSweep = max(0, bytesUntilSweep - Int64(count))
    guard bytesUntilSweep == 0 else { return }
    guard var (items, total) = scan() else { return }
    // Limit the gap between checks for writes by other sessions.
    defer { bytesUntilSweep = min(max(0, maxBytes - total), maxBytes / 8) }
    guard total > maxBytes else { return }
    let target = (maxBytes / 5) * 4 + ((maxBytes % 5) * 4) / 5
    items.sort { $0.2 != $1.2 ? $0.2 < $1.2 : $0.0.lastPathComponent < $1.0.lastPathComponent }
    for (u, sz, _) in items {
      guard total > target else { break }
      if (try? FileManager.default.removeItem(at: u)) != nil {
        total = max(0, total - sz)
      }
    }
  }

  private static let hexDigits: [UInt8] = Array("0123456789abcdef".utf8)

  private func entryURL(for urlString: String) -> URL {
    var copy = urlString
    let digest = copy.withUTF8 { SHA256.hash(data: UnsafeRawBufferPointer($0)) }
    let filename = String(unsafeUninitializedCapacity: 69) { out in
      var i = 0
      for b in digest {
        out[i] = Self.hexDigits[Int(b >> 4)]
        out[i + 1] = Self.hexDigits[Int(b & 0x0F)]
        i += 2
      }
      for byte in ".exic".utf8 {
        out[i] = byte
        i += 1
      }
      return i
    }
    return dir.appendingPathComponent(filename, isDirectory: false)
  }

  static func sanitizePartition(_ raw: String) -> String {
    let filtered = raw.lowercased().filter {
      ($0 >= "a" && $0 <= "z") || ($0 >= "0" && $0 <= "9") || $0 == "_" || $0 == "-"
    }
    let trimmed = String(filtered.prefix(64))
    return trimmed.isEmpty ? "public" : trimmed
  }

  private static func extractHeaders(_ response: HTTPURLResponse?) -> [(String, String)] {
    guard let fields = response?.allHeaderFields else { return [] }
    return fields.map { (String(describing: $0.key), String(describing: $0.value)) }
  }

  private typealias Bytes = UnsafeBufferPointer<UInt8>.SubSequence

  private static func trimmed(_ bytes: Bytes, quotes: Bool = false) -> Bytes {
    func skip(_ b: UInt8) -> Bool { b == 32 || b == 9 || (quotes && b == 34) }
    var part = bytes
    while let first = part.first, skip(first) { part.removeFirst() }
    while let last = part.last, skip(last) { part.removeLast() }
    return part
  }

  private static func matches(_ bytes: Bytes, _ lower: StaticString) -> Bool {
    guard bytes.count == lower.utf8CodeUnitCount else { return false }
    return lower.withUTF8Buffer { name in
      bytes.elementsEqual(name) { b, expected in
        (65...90).contains(b) ? b + 32 == expected : b == expected
      }
    }
  }

  private static func nextPart(_ bytes: inout Bytes) -> Bytes? {
    guard !bytes.isEmpty else { return nil }
    let end = bytes.firstIndex(of: UInt8(ascii: ",")) ?? bytes.endIndex
    let part = bytes[..<end]
    bytes = bytes[end...].dropFirst()
    return part
  }

  static func noStore(_ response: HTTPURLResponse) -> Bool {
    guard var value = response.value(forHTTPHeaderField: "Cache-Control") else { return false }
    return value.withUTF8 { noStore($0[...]) }
  }

  private static func noStore(_ bytes: Bytes) -> Bool {
    var parts = bytes
    while let part = nextPart(&parts) {
      if matches(trimmed(part), "no-store") { return true }
    }
    return false
  }

  private static func deltaMs(_ bytes: Bytes) -> Int64? {
    guard !bytes.isEmpty else { return nil }
    var seconds: UInt64 = 0
    for b in bytes {
      guard (48...57).contains(b) else { return nil }
      // Continue validating the digits after saturation.
      if seconds <= UInt64(Int64.max) / 1000 { seconds = seconds * 10 + UInt64(b - 48) }
    }
    return saturatingSecondsToMs(seconds)
  }

  static func parseMeta(
    url: String, headers: [(String, String)], byteLen: Int, nowWallMs: Int64,
    prior: EntryMeta? = nil
  ) -> EntryMeta? {
    var hasCacheControl = false
    var ccNoCache = false
    var ccMustRevalidate = false
    var ccImmutable = false
    var ccMaxAgeMs: Int64 = 0
    var ccSwrMs: Int64 = 0
    var ageMs: Int64 = 0
    var etag = prior?.etag
    var lastModified = prior?.lastModified

    for (rawName, rawVal) in headers {
      var name = rawName
      var value = rawVal
      let accepted = name.withUTF8 { key in
        value.withUTF8 { bytes in
          if matches(key[...], "vary") {
            var parts = bytes[...]
            while let part = nextPart(&parts) {
              let field = trimmed(part)
              if matches(field, "*") || matches(field, "authorization") || matches(field, "cookie")
              {
                return false
              }
            }
          } else if matches(key[...], "cache-control") {
            if noStore(bytes[...]) { return false }
            hasCacheControl = true
            var parts = bytes[...]
            while let part = nextPart(&parts) {
              let eq = part.firstIndex(of: UInt8(ascii: "=")) ?? part.endIndex
              let directive = trimmed(part[..<eq])
              if matches(directive, "no-cache") {
                ccNoCache = true
              } else if eq == part.endIndex {
                if matches(directive, "must-revalidate") { ccMustRevalidate = true }
                if matches(directive, "immutable") { ccImmutable = true }
              } else if let ms = deltaMs(trimmed(part[(eq + 1)...], quotes: true)) {
                if matches(directive, "max-age") { ccMaxAgeMs = ms }
                if matches(directive, "stale-while-revalidate") { ccSwrMs = ms }
              }
            }
          } else if matches(key[...], "age") {
            if let ms = deltaMs(trimmed(bytes[...])) { ageMs = ms }
          } else {
            let tag = matches(key[...], "etag")
            if tag || matches(key[...], "last-modified") {
              let part = trimmed(bytes[...])
              if !part.isEmpty {
                let text =
                  part.count == bytes.count ? rawVal : String(decoding: part, as: UTF8.self)
                if tag { etag = text } else { lastModified = text }
              }
            }
          }
          return true
        }
      }
      if !accepted { return nil }
    }
    // A 304 replaces supplied fields and preserves omitted ones (RFC 9111 §4.3.4).
    if let prior, !hasCacheControl {
      ccNoCache = prior.noCache
      ccMustRevalidate = prior.mustRevalidate
      ccImmutable = prior.immutable
      ccMaxAgeMs = prior.policyMaxAgeMs
      ccSwrMs = prior.policySwrMs
    }
    let effectiveMaxAge = saturatingSub(ccMaxAgeMs, ageMs)
    let staleRemaining =
      ccMustRevalidate || ccNoCache || ccSwrMs == 0
      ? 0 : saturatingSub(saturatingAdd(ccMaxAgeMs, ccSwrMs), ageMs)
    return EntryMeta(
      url: url,
      etag: etag,
      lastModified: lastModified,
      storedAtWallMs: nowWallMs,
      maxAgeMs: effectiveMaxAge,
      swrMs: saturatingSub(staleRemaining, effectiveMaxAge),
      mustRevalidate: ccMustRevalidate,
      noCache: ccNoCache,
      immutable: ccImmutable,
      byteLen: byteLen,
      policyMaxAgeMs: ccMaxAgeMs,
      policySwrMs: ccSwrMs,
      staleRemainingMs: staleRemaining)
  }

  private static func saturatingAdd(_ a: Int64, _ b: Int64) -> Int64 {
    let (sum, overflow) = a.addingReportingOverflow(b)
    if overflow { return b >= 0 ? Int64.max : Int64.min }
    return sum
  }

  private static func saturatingSub(_ a: Int64, _ b: Int64) -> Int64 {
    if a <= b { return 0 }
    let (diff, overflow) = a.subtractingReportingOverflow(b)
    return overflow ? Int64.max : max(0, diff)
  }

  private static func saturatingSecondsToMs(_ secs: UInt64) -> Int64 {
    let (ms, overflow) = secs.multipliedReportingOverflow(by: 1000)
    if overflow || ms > UInt64(Int64.max) { return Int64.max }
    return Int64(ms)
  }

  private static func encodeExic(meta: EntryMeta, body: Data) -> Data {
    let flags =
      "\(meta.mustRevalidate ? "1" : "0")\(meta.noCache ? "1" : "0")\(meta.immutable ? "1" : "0")"
    let metaStr =
      "\(meta.url)\n\(meta.etag ?? "")\n\(meta.lastModified ?? "")\n\(meta.storedAtWallMs)\n\(meta.maxAgeMs)\n\(meta.swrMs)\n\(flags)\n\(meta.policyMaxAgeMs)\n\(meta.policySwrMs)\n\(meta.staleRemainingMs)"
    let metaBytes = Data(metaStr.utf8)
    var out = Data(capacity: 10 + metaBytes.count + body.count)
    out.append(contentsOf: [0x45, 0x58, 0x49, 0x43])  // "EXIC"
    var ver: UInt16 = 1
    withUnsafeBytes(of: &ver) { out.append(contentsOf: $0) }
    var mlen = UInt32(metaBytes.count).littleEndian
    withUnsafeBytes(of: &mlen) { out.append(contentsOf: $0) }
    out.append(metaBytes)
    out.append(body)
    return out
  }

  // Only a bundle lookup can fall back to a named UIKit asset.
  static func decodeAsset(
    _ name: String, appFile: Bool, thumbnail: ImageLoader.AssetThumbnail, picture: Data? = nil,
    pictureScale: CGFloat = 1
  ) throws -> LoadedImage? {
    func decode(_ source: CGImageSource?, scale: CGFloat = 1) throws -> LoadedImage {
      let whole = thumbnail.bucket == ImagePixels.whole.width
      let file = whole ? ImagePixels.undecoded(source) : nil
      let (cg, size) =
        try file.map { ($0.image, $0.size) }
        ?? ImagePixels.decode(source, limit: thumbnail.limit)
      let natural = CGSize(width: size.width / scale, height: size.height / scale)
      return LoadedImage(cg, natural: natural, mode: .automatic, bytes: file?.bytes)
    }
    if let picture { return try decode(ImagePixels.source(picture), scale: pictureScale) }
    if appFile {
      let (data, file) = try ExactAppFiles(home: NSHomeDirectory(), mac: nil).imageBytes(
        name, limit: ImagePixels.encodedLimit)
      let image = try decode(ImagePixels.source(data))
      image.file = file
      return image
    }
    if let source = try imageDataURL(name, limit: encodedLimit) { return try decode(source) }
    // A computed source can supply a scheme absent from the plan.
    let scheme = name.utf8.drop(while: { $0 == UInt8(ascii: " ") }).prefix(5)
    if String(decoding: scheme, as: UTF8.self).lowercased() == "data:" {
      throw URLError(.unsupportedURL)
    }
    if name.suffix(4).lowercased() == ".svg" {
      for (suffix, scale) in [(".3x.png", 3), (".png", 1)] {
        if let url = Bundle.main.url(
          forResource: "ExactImages/\(name)\(suffix)", withExtension: nil)
        {
          return try decode(CGImageSourceCreateWithURL(url as CFURL, nil), scale: CGFloat(scale))
        }
      }
    }
    guard let url = Bundle.main.url(forResource: name, withExtension: nil) else { return nil }
    return try? decode(CGImageSourceCreateWithURL(url as CFURL, nil))
  }

  static func decodeRemote(_ data: Data, pixels: CGSize, fit: UInt32, scale: CGFloat) throws
    -> LoadedImage
  {
    let source = ImagePixels.source(data)
    if pixels == ImagePixels.whole, let file = ImagePixels.undecoded(source) {
      return LoadedImage(
        file.image, natural: file.size, mode: .alwaysOriginal, bytes: file.bytes)
    }
    let (cg, natural) = try ImagePixels.decode(source, pixels: pixels, fit: fit)
    if fit == 4, pixels != ImagePixels.whole {
      let safeScale = (scale.isFinite && scale > 0) ? scale : 1.0
      let boxW = max(1, pixels.width.isFinite ? pixels.width : 1)
      let boxH = max(1, pixels.height.isFinite ? pixels.height : 1)
      let cropW = min(natural.width, boxW)
      let cropH = min(natural.height, boxH)
      let rect = CGRect(
        x: (natural.width - cropW) / 2, y: (natural.height - cropH) / 2,
        width: cropW, height: cropH
      ).integral
      guard rect.width > 0, rect.height > 0, let crop = cg.cropping(to: rect),
        let context = CGContext(
          data: nil, width: max(1, Int(ceil(rect.width))),
          height: max(1, Int(ceil(rect.height))), bitsPerComponent: 8, bytesPerRow: 0,
          space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { throw NSError(domain: "image crop cannot be allocated", code: 1) }
      context.draw(crop, in: CGRect(x: 0, y: 0, width: context.width, height: context.height))
      guard let visible = context.makeImage() else {
        throw NSError(domain: "image crop cannot be retained", code: 1)
      }
      return LoadedImage(visible, natural: natural, mode: .alwaysOriginal, scale: safeScale)
    }
    return LoadedImage(cg, natural: natural, mode: .alwaysOriginal)
  }

  static func makeRequest(_ url: URL, revalidating: CachedEntry? = nil) -> URLRequest {
    var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
    request.setValue(
      "image/avif,image/webp,image/png,image/jpeg,*/*;q=0.8", forHTTPHeaderField: "Accept")
    if let rev = revalidating {
      if let etag = rev.meta.etag { request.setValue(etag, forHTTPHeaderField: "If-None-Match") }
      if let lm = rev.meta.lastModified {
        request.setValue(lm, forHTTPHeaderField: "If-Modified-Since")
      }
    }
    return request
  }

  static func decodeExic(_ raw: Data) -> CachedEntry? {
    guard raw.count >= 10, raw.starts(with: "EXIC".utf8) else { return nil }
    let length = raw.withUnsafeBytes { bytes -> Int in
      guard bytes.loadUnaligned(fromByteOffset: 4, as: UInt16.self).littleEndian == 1 else {
        return 0
      }
      return Int(UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: 6, as: UInt32.self)))
    }
    guard length > 0, length <= raw.count - 10,
      let text = String(data: raw.dropFirst(10).prefix(length), encoding: .utf8)
    else { return nil }
    let lines = text.split(separator: "\n", maxSplits: 10, omittingEmptySubsequences: false)
    guard lines.count >= 7, lines[6].utf8.count == 3,
      let storedAt = Int64(lines[3]), let maxAge = Int64(lines[4]), let swr = Int64(lines[5])
    else { return nil }
    let flags = Array(lines[6].utf8)
    guard flags.allSatisfy({ $0 == 48 || $0 == 49 }) else { return nil }
    let body = raw.dropFirst(10 + length)
    // Older entries omit the original policy and remaining stale window.
    let meta = EntryMeta(
      url: String(lines[0]), etag: lines[1].isEmpty ? nil : String(lines[1]),
      lastModified: lines[2].isEmpty ? nil : String(lines[2]),
      storedAtWallMs: storedAt, maxAgeMs: maxAge, swrMs: swr,
      mustRevalidate: flags[0] == 49, noCache: flags[1] == 49, immutable: flags[2] == 49,
      byteLen: body.count, policyMaxAgeMs: lines.count > 7 ? Int64(lines[7]) : nil,
      policySwrMs: lines.count > 8 ? Int64(lines[8]) : nil,
      staleRemainingMs: lines.count > 9 ? Int64(lines[9]) : nil)
    return CachedEntry(meta: meta, data: body)
  }
}
