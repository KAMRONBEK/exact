import UIKit

@inline(__always) private func releasePictureReader<T>(_ loader: T, _ name: String)
  -> (() throws -> (Data, CGFloat)?)?
{ nil }

final class LoadedImage {
  let image: UIImage
  let natural: CGSize
  let decodedOnMain = Thread.isMainThread
  /// For an `app:/` picture whose file nothing wrote to during the read.
  var file: AppImageFile?
  /// What it keeps in memory: its pixels, or the file of one that is not decoded.
  let bytes: Int
  init(
    _ cg: CGImage, natural: CGSize, mode: UIImage.RenderingMode, scale: CGFloat? = nil,
    bytes: Int? = nil
  ) {
    let scale = scale ?? CGFloat(cg.width) / natural.width
    image = UIImage(cgImage: cg, scale: scale, orientation: .up).withRenderingMode(mode)
    self.natural = natural
    self.bytes = bytes ?? cg.bytesPerRow * cg.height
  }
}

// URLSession + ImageDiskCache own encoded bytes; bounded concurrent priority scheduler owns decodes.
final class ImageLoader {
  var pictures = SourcePictures()
  struct Demand {
    let pixels: CGSize
    let fit: UInt32
    let scale: CGFloat
    var priority: ImagePriority
    let done: (Result<LoadedImage, Error>) -> Void
  }
  // A flight stays registered through its decodes and a same-turn gap between waiters.
  final class Flight {
    let lock = NSLock()
    var task: URLSessionDataTask?, cancelled = false, trackedPriority: ImagePriority = .visible
    var demands: [UUID: Demand] = [:], decodeJobId: UUID?
    var data: Data?, statusError: Error?, response: HTTPURLResponse?, decoding = false
    var redirected = false
    var fromDisk = false, cancellationPosted = false
    var revalidating: ImageDiskCache.CachedEntry?
    var retryCount = 0
    var inSession = false
    var noStore = false
    // Keep the gap visible until headers arrive, even if another view has joined.
    var detachedDemand: Demand?, visibleDeparture: Demand?
    var diskOnly = false
    var detached: Bool { detachedDemand != nil && demands.isEmpty }
  }
  let session: URLSession
  let diskCache: ImageDiskCache
  let delegate: ImageSessionDelegate
  let scheduler: ImageDecodeScheduler
  let backoffEnabled: Bool
  weak var landing: UIScrollView?
  var landingBounds = CGRect.zero
  var slowSite: (host: String?, deadline: TimeInterval)?
  let nearby = NearbyImageInterests()
  var lastLookahead: (list: UInt32, revision: UInt64, forward: Bool)?
  var flights: [URL: Flight] = [:]
  let fetchLock = NSLock()
  var activeNetworkFetches = 0
  var pendingNetworkFetches: [(URL, Flight, ImageDiskCache.CachedEntry?)] = []
  let maxConcurrentNetworkFetches = 24
  let maxConcurrentLookaheadFetches: Int
  private struct AssetFlight {
    let jobId: UUID
    var waiters:
      [UUID: (priority: CacheOnlyField<ImagePriority>, done: (Result<LoadedImage, Error>) -> Void)]
    var priority: ImagePriority? { waiters.values.lazy.compactMap(\.priority.value).max() }
  }
  private var assetFlights: [NSString: AssetFlight] = [:]
  var failureBackoff = ImageFailureBackoff()
  var priorityRebalancePending = false
  /// The views that wait for a picture, or ask for theirs once they are near.
  let waiting = NSHashTable<UIView>.weakObjects()
  private(set) var delivered: NSMutableSet?
  private var decoded: [NSString: (image: LoadedImage, source: PictureSource)] = [:]
  private var decodedOrder: [NSString] = []
  private(set) var decodedBytes = 0
  private var memoryObserver: NSObjectProtocol?
  private var foregroundObserver: NSObjectProtocol?
  private(set) var decodedLimit: Int
  private func remember(_ image: LoadedImage, _ key: NSString, source: String = "") {
    forget(key)
    guard image.bytes <= decodedLimit else { return }
    trimDecodedCache(to: decodedLimit - image.bytes)
    decoded[key] = (image, PictureSource(name: source))
    decodedOrder.append(key)
    decodedBytes += image.bytes
    pictures.onRelease(source, ObjectIdentifier(image)) { [weak self] in self?.forget(key) }
  }
  private func forget(_ key: NSString) {
    guard let old = decoded.removeValue(forKey: key) else { return }
    decodedBytes -= old.image.bytes
    pictures.onRelease(old.source.name, ObjectIdentifier(old.image), nil)
    if decodedOrder.first == key {
      decodedOrder.removeFirst()
    } else {
      decodedOrder.removeAll { $0 == key }
    }
  }
  func setDecodedLimit(_ bytes: Int) {
    dispatchPrecondition(condition: .onQueue(.main))
    decodedLimit = max(1, bytes)
    trimDecodedCache(to: decodedLimit)
  }
  func trimDecodedCache(to targetBytes: Int) {
    dispatchPrecondition(condition: .onQueue(.main))
    let limit = max(0, targetBytes)
    while decodedBytes > limit, let oldest = decodedOrder.first {
      forget(oldest)
    }
  }
  func lookupDecoded(_ key: NSString) -> LoadedImage? {
    guard let cached = decoded[key]?.image else { return nil }
    if let idx = decodedOrder.firstIndex(of: key), idx + 1 < decodedOrder.count {
      decodedOrder.remove(at: idx)
      decodedOrder.append(key)
    }
    return cached
  }
  /// The app can write to its own file or replace it, so the pixels of one count only while the
  /// file they were read from is still there, unchanged.
  func lookupAsset(_ key: NSString) -> LoadedImage? {
    guard let cached = lookupDecoded(key) else { return nil }
    if cached.file?.isCurrent != false { return cached }
    forget(key)
    return nil
  }
  // The cache and coalesced decodes share a key that distinguishes display scales.
  func remoteCacheKey(_ url: URL, _ pixels: CGSize, _ fit: UInt32, _ scale: CGFloat) -> NSString {
    return "\(url.absoluteString):\(pixels.width)x\(pixels.height):\(fit):\(scale)" as NSString
  }
  private func key(_ url: URL, _ demand: Demand) -> NSString {
    remoteCacheKey(url, demand.pixels, demand.fit, demand.scale)
  }
  #if DEVELOPMENT
    var beforeDecode: ((URL) -> Void)?
    private(set) var decodes = 0
    private(set) var requests = 0
    private(set) var requestCounts: [String: Int] = [:]
    private(set) var decodeMain = false
    private let statsLock = NSLock()
  #endif
  func recordNetworkRequest(_ url: URL) {
    #if DEVELOPMENT
      statsLock.lock()
      requests += 1
      requestCounts[url.absoluteString, default: 0] += 1
      statsLock.unlock()
    #endif
  }
  struct AssetThumbnail {
    let pixels: CGSize
    let fit: UInt32

    var bucket: CGFloat {
      let edge = max(pixels.width, pixels.height)
      if edge >= ImagePixels.whole.width { return ImagePixels.whole.width }
      return edge <= 128 ? 128 : edge <= 384 ? 384 : 768
    }

    func key(_ name: String) -> NSString {
      let style = UITraitCollection.current.userInterfaceStyle.rawValue
      // The short edge of a crop can vary within one thumbnail bucket.
      let size = fit == 3 ? "cover:\(pixels.width)x\(pixels.height)" : "\(Int(bucket))"
      return "asset:\(style):\(size):\(name)" as NSString
    }

    func limit(_ natural: CGSize) -> CGFloat {
      if fit == 3 {
        return min(768, ImagePixels.longestEdge(natural, pixels: pixels, fit: fit))
      }
      return min(bucket, max(natural.width, natural.height))
    }
  }

  init(
    decodedLimit: Int = 32 * 1024 * 1024,
    partition: String = "public",
    maxConcurrentDecodes: Int? = nil,
    backoffEnabled: Bool = true
  ) {
    precondition(decodedLimit > 0)
    self.decodedLimit =
      decodedLimit == 32 * 1024 * 1024 && UIScreen.main.bounds.width >= 700
      ? 48 * 1024 * 1024 : decodedLimit
    self.backoffEnabled = backoffEnabled
    self.diskCache = ImageDiskCache(partition: partition)
    self.scheduler = ImageDecodeScheduler(maxConcurrent: maxConcurrentDecodes)
    let del = ImageSessionDelegate(maxBytes: ImageDiskCache.encodedLimit)
    self.delegate = del
    let config = URLSessionConfiguration.ephemeral
    config.urlCache = nil
    config.httpCookieStorage = nil
    config.urlCredentialStorage = nil
    config.requestCachePolicy = .reloadIgnoringLocalCacheData
    config.timeoutIntervalForRequest = 20
    config.timeoutIntervalForResource = 60
    config.httpMaximumConnectionsPerHost = 12
    // Reserve a quarter of the connections for visible images.
    maxConcurrentLookaheadFetches = config.httpMaximumConnectionsPerHost * 3 / 4
    session = URLSession(configuration: config, delegate: del, delegateQueue: nil)
    memoryObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.didReceiveMemoryWarningNotification,
      object: nil, queue: .main
    ) { [weak self] _ in self?.trimDecodedCache(to: 0) }
    foregroundObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.willEnterForegroundNotification,
      object: nil, queue: .main
    ) { [weak self] _ in self?.failureBackoff.clearAll() }
  }
  deinit {
    for (image, source) in decoded.values {
      pictures.onRelease(source.name, ObjectIdentifier(image), nil)
    }
    memoryObserver.map(NotificationCenter.default.removeObserver)
    foregroundObserver.map(NotificationCenter.default.removeObserver)
    session.invalidateAndCancel()
  }
  @discardableResult func load(
    _ url: URL, pixels: CGSize, fit: UInt32, scale: CGFloat = 1,
    priority: ImagePriority = .visible, ticket: UUID = UUID(),
    done: @escaping (Result<LoadedImage, Error>) -> Void
  ) -> UUID {
    dispatchPrecondition(condition: .onQueue(.main))
    let demand = Demand(pixels: pixels, fit: fit, scale: scale, priority: priority, done: done)
    let cacheKey = key(url, demand)
    if let cached = lookupDecoded(cacheKey) {
      done(.success(cached))
      return ticket
    }
    if let flight = flights[url] {
      flight.demands[ticket] = demand
      refreshPriority(flight)
      decodeNext(url, flight)
      return ticket
    }
    if backoffEnabled,
      let wait = failureBackoff.remainingSeconds(
        for: url, now: ProcessInfo.processInfo.systemUptime)
    {
      DispatchQueue.main.async {
        done(.failure(NSError(domain: "image backoff (\(Int(ceil(wait)))s)", code: 503)))
      }
      return ticket
    }
    if priority >= .visible {
      evictDetachedFlightIfNeeded()
    }
    let flight = Flight()
    flight.trackedPriority = priority
    flight.inSession = delivered?.contains(url as NSURL) == true
    flight.demands[ticket] = demand
    flights[url] = flight
    beforeLookup(url)
    startLookupAndFetch(url, flight, inSession: flight.inSession)
    return ticket
  }
  private func beforeLookup(_ url: URL) {
    let _ = url
  }
  // One decode per key at a time: picks the highest-priority pending demand first (`LLP 1240.003` D1).
  func decodeNext(_ url: URL, _ flight: Flight) {
    guard flights[url] === flight, !flight.decoding, let data = flight.data else { return }
    let cacheOnly = flight.detached && flight.statusError == nil && !flight.fromDisk
    let fallback = cacheOnly ? flight.detachedDemand : nil
    flight.detachedDemand = nil
    guard !flight.demands.isEmpty || cacheOnly else {
      if !flight.cancellationPosted { flights.removeValue(forKey: url) }
      return
    }
    flight.decoding = true
    #if DEVELOPMENT
      beforeDecode?(url)
    #endif
    guard let first = flight.demands.values.max(by: { $0.priority < $1.priority }) ?? fallback
    else {
      flight.decoding = false
      return
    }
    let key = self.key(url, first)
    let statusError = flight.statusError
    let priority = first.priority
    let response = flight.response
    // The first address can lead to another picture next time (LLP 1240.003 D1).
    let store = !flight.fromDisk && !flight.noStore && !flight.redirected && statusError == nil
    let work = {
      // The uniform renderer's picture keeps its encoded bytes, so it is made of the stored ones.
      let keeps = store && first.pixels == ImagePixels.whole
      let bytes = keeps ? self.diskCache.keep(url, response: response, data: data) : data
      let result = Result {
        try ImageDiskCache.decodeRemote(
          bytes, pixels: first.pixels, fit: first.fit, scale: first.scale)
      }.mapError { statusError ?? $0 }
      switch result {
      case .success where store && !keeps:
        self.diskCache.store(url, response: response, data: data)
      case .failure where keeps: self.diskCache.remove(url)
      default: break
      }
      DispatchQueue.main.async {
        flight.decoding = false
        flight.decodeJobId = nil
        flight.cancellationPosted = false
        let tickets = flight.demands.compactMap { ticket, demand in
          self.key(url, demand) == key ? ticket : nil
        }
        if cacheOnly || !tickets.isEmpty {
          let accepted = result
          #if DEVELOPMENT
            if case .success(let image) = accepted {
              self.decodeMain = self.decodeMain || image.decodedOnMain
            }
          #endif
          if case .success(let loaded) = accepted {
            self.failureBackoff.clear(url)
            // A redirected picture leaves the old disk entry in place.
            if flight.redirected { self.delivered?.remove(url as NSURL) }
            // LLP 1240.003 D2: only an image that a visible view asked for counts as delivered.
            if !flight.noStore, !tickets.isEmpty || !flight.diskOnly {
              self.remember(loaded, key)
              if !flight.redirected, statusError == nil, (self.delivered?.count ?? 0) < 1024 {
                self.rememberDelivery(url)
              }
            }
          } else if let err = statusError {
            let code = (err as NSError).code
            guard
              !self.scheduleTransientRetryIfEligible(
                url, flight, statusCode: code, response: response)
            else { return }
            if self.backoffEnabled {
              self.failureBackoff.recordFailure(
                for: url, statusCode: (err as NSError).code,
                now: ProcessInfo.processInfo.systemUptime)
            }
          }
          for ticket in tickets {
            guard let demand = flight.demands.removeValue(forKey: ticket) else { continue }
            // A callback may request this URL again before decodeNext retires the flight.
            if flight.noStore && flight.demands.isEmpty { self.flights.removeValue(forKey: url) }
            demand.done(accepted)
          }
        }
        self.decodeNext(url, flight)
      }
    }
    #if DEVELOPMENT
      decodes += 1
    #endif
    flight.decodeJobId = scheduler.enqueue(priority: priority, work: work)
  }
  func cancel(_ url: URL, _ ticket: UUID) {
    dispatchPrecondition(condition: .onQueue(.main))
    guard let flight = flights[url], let demand = flight.demands.removeValue(forKey: ticket) else {
      return
    }
    if demand.priority == .visible {
      flight.visibleDeparture = demand
      if !flight.demands.isEmpty {
        DispatchQueue.main.async { [weak flight] in
          if flight?.cancellationPosted == false { flight?.visibleDeparture = nil }
        }
      }
    }
    guard flight.demands.isEmpty else { return refreshPriority(flight) }
    guard !flight.cancellationPosted else { return }
    flight.cancellationPosted = true
    DispatchQueue.main.async { [weak self, weak flight] in
      guard let self, let flight, self.flights[url] === flight else { return }
      flight.cancellationPosted = false
      let last = flight.visibleDeparture ?? demand
      flight.visibleDeparture = nil
      if flight.demands.isEmpty { self.releaseUnusedFlight(url, flight, keeping: last) }
    }
  }
  private func rememberDelivery(_ url: URL) {
    let delivered = delivered ?? NSMutableSet()
    delivered.add(url as NSURL)
    self.delivered = delivered
  }
  func updateAssetPriority(_ key: NSString, _ ticket: UUID, to priority: ImagePriority) {
    guard let old = assetFlights[key]?.waiters[ticket]?.priority.value, old != priority else {
      return
    }
    assetFlights[key]?.waiters[ticket]?.priority = CacheOnlyField(priority)
    refreshAssetPriority(key)
  }
  private func refreshAssetPriority(_ key: NSString) {
    if let flight = assetFlights[key], let priority = flight.priority {
      scheduler.updatePriority(flight.jobId, to: priority)
    }
  }
  // Share the decoded key, but keep local reads separate from network subscribers.
  func loadCachedRemote(
    _ url: URL, pixels: CGSize, fit: UInt32, scale: CGFloat, priority: ImagePriority,
    done: @escaping (Result<LoadedImage, Error>) -> Void
  ) -> (NSString, UUID)? {
    dispatchPrecondition(condition: .onQueue(.main))
    let key = remoteCacheKey(url, pixels, fit, scale)
    if let cached = lookupDecoded(key) {
      done(.success(cached))
      return nil
    }
    let ticket = UUID()
    let waiter = (CacheOnlyField(priority), done)
    if assetFlights[key] != nil {
      assetFlights[key]?.waiters[ticket] = waiter
      refreshAssetPriority(key)
      return (key, ticket)
    }
    assetFlights[key] = AssetFlight(jobId: ticket, waiters: [ticket: waiter])
    let inSession = delivered?.contains(url as NSURL) == true
    let finish: (Result<LoadedImage, Error>, Bool) -> Void = { [weak self] result, fresh in
      guard let self, self.assetFlights[key]?.jobId == ticket,
        let entry = self.assetFlights.removeValue(forKey: key)
      else { return }
      if fresh, case .success(let loaded) = result, self.lookupDecoded(key) == nil {
        self.remember(loaded, key)
        if (self.delivered?.count ?? 0) < 1024 { self.rememberDelivery(url) }
      }
      for waiter in entry.waiters.values { waiter.done(result) }
    }
    diskCache.lookupAsync(url) { [weak self] disk in
      guard let self else { return }
      // Stale pixels may satisfy this read. Promoting them would suppress ordinary revalidation.
      let hit = disk.flatMap { entry -> (data: Data, fresh: Bool)? in
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        switch self.diskCache.freshness(entry.meta, nowWallMs: now, inSessionDelivered: inSession) {
        case .fresh: return (entry.data, true)
        case .staleWhileRevalidate: return (entry.data, false)
        case .revalidate, .expired: return nil
        }
      }
      DispatchQueue.main.async {
        guard let flight = self.assetFlights[key], flight.jobId == ticket else { return }
        guard let hit else { return finish(.failure(URLError(.resourceUnavailable)), false) }
        self.scheduler.enqueue(id: ticket, priority: flight.priority ?? priority) {
          let result = Result {
            try ImageDiskCache.decodeRemote(hit.data, pixels: pixels, fit: fit, scale: scale)
          }
          DispatchQueue.main.async { finish(result, hit.fresh) }
        }
      }
    }
    return (key, ticket)
  }
  // UIKit permits off-main named asset lookup on iOS 9 and later. Immutable images are safe on any thread.
  // https://developer.apple.com/documentation/uikit/uiimage/init(named:)
  @discardableResult func loadAsset(
    _ name: String, pixels: CGSize, fit: UInt32 = 2, priority: ImagePriority = .visible,
    done: @escaping (Result<LoadedImage, Error>) -> Void
  ) -> (NSString, UUID)? {
    dispatchPrecondition(condition: .onQueue(.main))
    let thumbnail = AssetThumbnail(pixels: pixels, fit: fit)
    let cacheKey = thumbnail.key(name)
    let appFile = name.utf8.starts(with: "app:/".utf8)
    let pictures = self.pictures
    guard !pictures.expired(name) else {
      done(.failure(URLError(.resourceUnavailable)))
      return nil
    }
    if let cached = lookupAsset(cacheKey) {
      done(.success(cached))
      return nil
    }
    let ticket = UUID()
    // A replacement may arrive even while an earlier read of the same path is in flight.
    let flightKey = appFile ? ticket.uuidString as NSString : cacheKey
    if var existing = assetFlights[flightKey] {
      existing.waiters[ticket] = (CacheOnlyField(nil), done)
      assetFlights[flightKey] = existing
      scheduler.updatePriority(existing.jobId, to: priority)
      return (flightKey, ticket)
    }
    let release = releasePictureReader(self, name)
    let traits = UITraitCollection.current
    scheduler.enqueue(id: ticket, priority: priority) { [weak self] in
      let result: Result<LoadedImage, Error> = Result {
        let file = try release?()
        if let loaded = try ImageDiskCache.decodeAsset(
          name, appFile: appFile, thumbnail: thumbnail, picture: file?.0 ?? pictures.read(name),
          pictureScale: file?.1 ?? 1)
        {
          return loaded
        }
        guard let image = UIImage(named: name, in: .main, compatibleWith: traits) else {
          throw NSError(domain: "bundled image \(name) is missing", code: 1)
        }
        let natW = image.size.width * image.scale
        let natH = image.size.height * image.scale
        let target: CGSize
        if fit == 3 {
          // UIKit fits the source into a box in points.
          let edge = thumbnail.limit(CGSize(width: natW, height: natH)) / image.scale
          target = CGSize(width: edge, height: edge)
        } else {
          let scale = min(1, max(pixels.width / max(1, natW), pixels.height / max(1, natH)))
          target = CGSize(
            width: max(1, (natW * scale).rounded()),
            height: max(1, (natH * scale).rounded()))
        }
        guard let prepared = image.preparingThumbnail(of: target), let cg = prepared.cgImage else {
          throw NSError(domain: "bundled image \(name) is missing", code: 1)
        }
        return LoadedImage(cg, natural: image.size, mode: image.renderingMode)
      }
      DispatchQueue.main.async {
        guard let self else { return }
        let result = pictures.expired(name) ? .failure(URLError(.resourceUnavailable)) : result
        // An older read can end after a newer one. Its file is no longer the one at the path.
        if case .success(let loaded) = result, !appFile || loaded.file?.isCurrent == true {
          // Always cache completed bundled-asset decodes even if scrolling outpaced the waiter,
          // so subsequent rows referencing the same bundled JPEG hit cache immediately.
          self.remember(loaded, cacheKey, source: name)
        }
        // A cancelled decode can finish after a second request for the same key.
        guard self.assetFlights[flightKey]?.jobId == ticket,
          let entry = self.assetFlights.removeValue(forKey: flightKey)
        else { return }
        for waiter in entry.waiters.values { waiter.done(result) }
      }
    }
    assetFlights[flightKey] = AssetFlight(
      jobId: ticket, waiters: [ticket: (CacheOnlyField(nil), done)])
    return (flightKey, ticket)
  }
  func cancelAsset(_ key: NSString, _ ticket: UUID) {
    dispatchPrecondition(condition: .onQueue(.main))
    guard assetFlights[key]?.waiters.removeValue(forKey: ticket) != nil,
      let entry = assetFlights[key]
    else {
      return
    }
    if entry.waiters.isEmpty {
      assetFlights.removeValue(forKey: key)
      scheduler.cancel(entry.jobId)
    } else if entry.waiters.values.first?.priority.value != nil {
      refreshAssetPriority(key)
    }
  }
}
