//! The image pipeline: its priorities, its disk cache and its retries (LLPs 1240.003, 1240.005).
use super::*;

#[test]
fn apple_image_pipeline_concurrent_priority_lru_and_exic_invariants_hold_1240_003() {
    let loader = include_str!("../../swift/ImageLoader.swift");
    let view = include_str!("../../swift/ImageView.swift");
    let host = include_str!("../../swift/ImageHost.swift");
    let sched = include_str!("../../image-pipeline/ImageDecodeScheduler.swift");
    let disk = include_str!("../../image-pipeline/ImageDiskCache.swift");
    let raster = include_str!("../../row-raster/RowRasterHost.swift");

    // D1: bounded concurrent priority decode, viewport priority propagation, redirect refusal & ceiling.
    assert!(sched.contains("final class ImageDecodeScheduler"));
    assert!(sched.contains("attributes: .concurrent"));
    assert!(sched.contains("enum ImagePriority: Int"));
    assert!(sched.contains("willPerformHTTPRedirection"));
    assert!(sched.contains("completionHandler(nil)"));
    assert!(sched.contains("body-ceiling"));
    assert!(host.contains("view.setImagePriority("));
    assert!(view.contains("func setImagePriority("));

    // D2: true LRU touch-on-hit, memory warning purge, RowRasterHost coordination, self-describing .exic disk cache.
    let lookup = part(loader, "func lookupDecoded(", "\n  }");
    assert!(lookup.contains("decodedOrder.remove(at: idx)\n      decodedOrder.append(key)"));
    assert_eq!(loader.matches("lookupDecoded(cacheKey)").count(), 2);
    assert!(loader.contains("if let cached = lookupDecoded(cacheKey)"));
    assert!(loader.contains("if !appFile, let cached = lookupDecoded(cacheKey)"));
    assert!(loader.contains("didReceiveMemoryWarningNotification"));
    assert!(loader.contains("func setDecodedLimit("));
    assert!(loader.contains("func trimDecodedCache("));
    assert!(raster.contains("coordinateImageDecodedBudget("));
    assert!(raster.contains("trimImageDecodedCache("));
    assert!(disk.contains("EXIC"));
    assert!(disk.contains("mustRevalidate"));
    assert!(disk.contains("staleWhileRevalidate"));
    assert!(disk.contains("If-None-Match"));
}

#[test]
fn apple_off_main_lookup_scroll_priority_backoff_and_transport_invariants_hold_1240_005() {
    let loader = include_str!("../../swift/ImageLoader.swift");
    let host = include_str!("../../swift/ImageHost.swift");
    let reports = include_str!("../../swift/Reports.swift");
    let sched = include_str!("../../image-pipeline/ImageDecodeScheduler.swift");
    let disk = include_str!("../../image-pipeline/ImageDiskCache.swift");
    let carrier = include_str!("../../transport/Carrier.swift");
    let account = include_str!("../../account-origin/swift/AccountOriginHost.swift");

    // D1: zero synchronous disk lookup or directory creation on main thread.
    assert!(!loader.contains("diskCache.lookup("));
    assert!(disk.contains("func lookupAsync("));
    assert!(disk.contains("exact.image.lookup"));
    assert!(disk.contains("maxConcurrentLookups = 4"));
    assert!(!disk.contains("DispatchSemaphore"));
    assert!(sched.contains("func startLookupAndFetch("));
    assert!(sched.contains("flight.attachTaskIfLive("));

    // D2: quiet-band-safe scroll reprioritization, ImageDecodeScheduler.updatePriority, and bounded backoff.
    let scroll_rebalance = reports
        .find("rebalanceImagePriorities(self)")
        .expect("Reports.swift must rebalance image priorities during scroll");
    let enqueue_scroll = reports
        .find("enqueueScroll(scroll,")
        .expect("Reports.swift must call enqueueScroll");
    assert!(
        scroll_rebalance < enqueue_scroll,
        "rebalanceImagePriorities must fire before enqueueScroll's quiet-band early return"
    );
    assert!(host.contains("func scheduleImagePriorityRebalance()"));
    assert!(host.contains("guard !imageLoader.flights.isEmpty"));
    assert!(sched.contains("func updatePriority(_ id: UUID, to priority: ImagePriority)"));
    assert!(sched.contains("struct ImageFailureBackoff"));
    assert!(sched.contains("func classifyImagePriority("));
    assert!(loader.contains("willEnterForegroundNotification"));
    assert!(loader.contains("backoffEnabled: Bool = true"));

    // D3: EXLS preload foreground priority (0.7) and explicit request/resource timeouts.
    assert!(carrier.contains("task.priority = 0.7"));
    assert!(carrier.contains("timeoutIntervalForRequest = 30"));
    assert!(carrier.contains("timeoutIntervalForResource = 120"));
    assert!(account.contains("timeoutIntervalForRequest = 30"));
    assert!(account.contains("timeoutIntervalForResource = 120"));
    assert!(loader.contains("config.timeoutIntervalForRequest = 20"));
    assert!(loader.contains("config.timeoutIntervalForResource = 60"));
    assert!(loader.contains("config.httpMaximumConnectionsPerHost = 12"));

    assert!(sched.contains("func parseImageRetryAfterDelay("));
    assert!(sched.contains("func scheduleTransientRetryIfEligible("));
    assert!(loader.contains("scheduleTransientRetryIfEligible("));

    // EXLS cleartext URL admission parses URLComponents authority rather than textual prefixes,
    // and never expands NSAllowsLocalNetworking into arbitrary off-device HTTP permission.
    assert!(carrier.contains("static func isAllowedExlsURL("));
    assert!(carrier.contains("URLComponents(string: raw)"));
    assert!(!carrier.contains("url.hasPrefix(\"http://127.0.0.1\")"));
    assert!(!carrier.contains("url.hasPrefix(\"http://localhost\")"));
    assert!(!carrier.contains("url.hasPrefix(\"http://[::1]\")"));
    assert!(!carrier.contains("\"NSAllowsLocalNetworking\""));

    // Runtime Darwin host verification of ImageDiskCache.lookupAsync (!Thread.isMainThread),
    // ImageDecodeScheduler.updatePriority, classifyImagePriority, ImageFailureBackoff,
    // and URLCarrier.isAllowedExlsURL conformance cases.
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let out_dir = std::env::temp_dir().join(format!("exact-1240-005-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out_dir);
        fs::create_dir_all(&out_dir).unwrap();
        let harness = out_dir.join("main.swift");
        let bin = out_dir.join("check");
        // Compile standalone Darwin host binary exercising ImageDecodeScheduler, ImageFailureBackoff,
        // classifyImagePriority, and ImageDiskCache's lock-bounded off-main lookup queue directly.
        let exls_helper = carrier
            .split("    private static func isAllowedExlsURL(")
            .nth(1)
            .and_then(|rest| rest.split("    private static func decodeExls(").next())
            .expect("Carrier.swift must define isAllowedExlsURL before decodeExls");
        let exls_src = format!("import Foundation\nfunc isAllowedExlsURL({exls_helper}");
        // Stop before the UIKit extensions so the cache and scheduler run on macOS.
        let disk_core = disk
            .replace("import UIKit\n", "")
            .replace("private static func encodeExic", "static func encodeExic")
            .split("  static func decodeAsset(")
            .next()
            .unwrap()
            .to_owned()
            + "  static func decodeExic(_ raw: Data) -> CachedEntry? {\n"
            + disk
                .split("  static func decodeExic(_ raw: Data) -> CachedEntry? {\n")
                .nth(1)
                .unwrap()
            + r#"
extension ImageDiskCache {
  func withPausedWrites(_ body: () -> Void) {
    io.suspend()
    defer { io.resume() }
    body()
    lookupQueue.sync(flags: .barrier) {}
  }
}
"#;
        let sched_core = sched
            .split("extension ImageLoader.Flight {")
            .next()
            .unwrap();
        let main_src = r#"
import Foundation
import CoreGraphics

// 1. Verify ImageDiskCache.lookupAsync executes off the main thread (!Thread.isMainThread)
//    and respects the lock-bounded concurrency queue even under 20 concurrent lookups.
let base = FileManager.default.temporaryDirectory.appendingPathComponent("exic-check-\(UUID().uuidString)")
let cache = ImageDiskCache(partition: "test", maxBytes: 4 * 1024 * 1024, baseDirectory: base)
let url = URL(string: "https://cdn.example/hero.jpg")!
let interests = NearbyImageInterests()
var startedPhotos = [UUID]()
var attempted = [URL]()
var stopped = [UUID]()
var finishes = [() -> Void]()
func startPhoto(_ url: URL, _ done: @escaping () -> Void) -> UUID {
  let id = UUID()
  startedPhotos.append(id)
  attempted.append(url)
  finishes.append(done)
  return id
}
func stopPhoto(_ url: URL, _ ticket: UUID) { stopped.append(ticket) }
interests.replace([url, url], start: startPhoto, cancel: stopPhoto)
interests.replace([url], start: startPhoto, cancel: stopPhoto)
interests.replace([url], start: nil, cancel: stopPhoto)
precondition(startedPhotos.count == 1 && stopped.isEmpty)
interests.replace([], start: nil, cancel: stopPhoto)
precondition(stopped == startedPhotos && interests.isEmpty)
let other = url.appendingPathComponent("other")
interests.replace([url, other], start: startPhoto, cancel: stopPhoto)
precondition(attempted == [url, other])
finishes[0]()
precondition(!interests.isEmpty)
finishes[1]()
precondition(interests.isEmpty && stopped.count == 1)
let cached = url.appendingPathComponent("cached")
interests.replace([cached, cached], start: { image, done in
  attempted.append(image)
  done()
  return UUID()
}, cancel: stopPhoto)
precondition(interests.isEmpty && attempted == [url, other, cached])
let coldPhotos = (0..<12).map { url.appendingPathComponent("\($0)") }
interests.replace([other, cached] + coldPhotos, start: startPhoto, cancel: stopPhoto)
let firstTwelve = Array(([url, other, cached] + coldPhotos).prefix(12))
precondition(attempted == firstTwelve && !interests.exhausted, "wrong speculative limit")
interests.replace([], start: nil, cancel: stopPhoto)
precondition(interests.exhausted && stopped.count == 10)
interests.replace(coldPhotos, start: startPhoto, cancel: stopPhoto)
precondition(attempted == firstTwelve)
let fresh = NearbyImageInterests()
fresh.replace([url], start: startPhoto, cancel: stopPhoto)
precondition(attempted == firstTwelve + [url] && !fresh.exhausted)
precondition(ImagePriority.visible > .nearby && ImagePriority.nearby > .lookahead)
for active in 0...24 {
  for (priority, cap) in [(ImagePriority.visible, 24), (.nearby, 6), (.lookahead, 6), (.behind, 6), (.prefetch, 6)] {
    precondition(priority.canFetch(active: active, limit: 24, lookahead: 6) == (active < cap), "wrong fetch cap at \(active)")
  }
}
let next = "https://cdn.example/next.jpg"
precondition(nearbyImageURL(next, from: url)?.absoluteString == next)
for blocked in ["//cdn.example/next.jpg", "https://other.example/next.jpg",
                "http://cdn.example/next.jpg", "https://cdn.example:8181/next.jpg",
                "https://user@cdn.example/next.jpg", "https://cdn.example@other.example/file"] {
  precondition(nearbyImageURL(blocked, from: url) == nil, blocked)
}
let resp = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: ["Cache-Control": "max-age=60"])
cache.store(url, response: resp, data: Data("img-bytes".utf8))

let group = DispatchGroup()
let lock = NSLock()
var sawMain = false
var hits = 0
for i in 0..<20 {
  group.enter()
  let target = i % 2 == 0 ? url : URL(string: "https://cdn.example/miss-\(i).jpg")!
  cache.lookupAsync(target) { entry in
    lock.lock()
    if Thread.isMainThread { sawMain = true }
    if entry?.data == Data("img-bytes".utf8) { hits += 1 }
    lock.unlock()
    group.leave()
  }
}
precondition(group.wait(timeout: .now() + 5) == .success, "lookupAsync timed out")
precondition(!sawMain, "lookupAsync callback ran on main thread!")
precondition(hits == 10, "expected 10 cache hits, got \(hits)")
// Decode a slice with a nonzero start index. Its payload must still share the file's storage.
let headers = [("cAcHe-CoNtRoL", " \tMAX-age = \"60\", stale-while-revalidate=30"), ("Age", "70")]
func policy(_ extra: [(String, String)]) -> ImageDiskCache.EntryMeta? {
  ImageDiskCache.parseMeta(url: url.absoluteString, headers: headers + extra, byteLen: 1024, nowWallMs: 17)
}
let meta = policy([])!
precondition(meta.maxAgeMs == 0 && meta.swrMs == 20_000 && meta.policyMaxAgeMs == 60_000)
precondition(policy([("VARY", "Accept, \tCookie")]) == nil && policy([("Cache-Control", "no-store")]) == nil)
let huge = String(repeating: "9", count: 40)
precondition(policy([("Cache-Control", "max-age=\(huge)")])!.policyMaxAgeMs == .max)
precondition(policy([("Cache-Control", "max-age=\(huge)x")])!.policyMaxAgeMs == 60_000)
let body = Data(repeating: 0xa5, count: meta.byteLen)
var file = Data([0, 0]) + ImageDiskCache.encodeExic(meta: meta, body: body)
let slice = file.dropFirst(2)
let entry = ImageDiskCache.decodeExic(slice)!
precondition(entry.meta.staleRemainingMs == 20_000 && entry.data == body)
slice.withUnsafeBytes { source in
  entry.data.withUnsafeBytes { payload in
    precondition(payload.baseAddress == source.baseAddress! + source.count - body.count, "copied EXIC body")
  }
}
file[file.endIndex - body.count - 1] = 0xff
precondition(ImageDiskCache.decodeExic(file.dropFirst(2)) == nil, "accepted invalid UTF-8 in EXIC metadata")
let replacement = Data("new-bytes".utf8)
let unrelated = DispatchGroup()
cache.withPausedWrites {
  cache.store(url, response: resp, data: replacement)
  group.enter()
  cache.lookupAsync(url) { entry in
    precondition(entry?.data == replacement, "lookup overtook a pending write")
    group.leave()
  }
  unrelated.enter()
  cache.lookupAsync(other) { _ in unrelated.leave() }
  precondition(unrelated.wait(timeout: .now() + 5) == .success, "unrelated lookup waited for a write")
}
precondition(group.wait(timeout: .now() + 5) == .success, "lookup did not resume after write")
let small = ImageDiskCache(partition: "small", maxBytes: 1024, baseDirectory: base)
for i in 0..<2 {
  small.store(url.appendingPathComponent("\(i)"), response: resp, data: Data(count: 480))
}
precondition((480...1024).contains(small.currentDiskUsage()), "second image breached the disk budget")
try? FileManager.default.removeItem(at: base)

// 2. Verify ImageDecodeScheduler.updatePriority promotes a queued .lookahead job ahead of peers.
let scheduler = ImageDecodeScheduler(maxConcurrent: 1)
let gate = DispatchSemaphore(value: 0)
let started = DispatchSemaphore(value: 0)
let orderLock = NSLock()
var order: [String] = []
let done = DispatchGroup()

done.enter()
scheduler.enqueue(priority: .visible) {
  started.signal()
  _ = gate.wait(timeout: .now() + 5)
  orderLock.lock(); order.append("blocker"); orderLock.unlock()
  done.leave()
}
precondition(started.wait(timeout: .now() + 5) == .success)

done.enter()
let promotedId = scheduler.enqueue(priority: .lookahead) {
  orderLock.lock(); order.append("promoted"); orderLock.unlock()
  done.leave()
}
done.enter()
scheduler.enqueue(priority: .lookahead) {
  orderLock.lock(); order.append("peer"); orderLock.unlock()
  done.leave()
}
// Promote the earlier .lookahead job to .visible; LIFO would otherwise have run "peer" first.
scheduler.updatePriority(promotedId, to: .visible)
gate.signal()
precondition(done.wait(timeout: .now() + 5) == .success)
precondition(order == ["blocker", "promoted", "peer"], "unexpected priority order: \(order)")

// 3. Verify classifyImagePriority geometry bands.
let port = CGRect(x: 0, y: 0, width: 390, height: 844)
precondition(classifyImagePriority(frame: CGRect(x: 10, y: 100, width: 100, height: 100), contentRect: port, inWindow: true) == .visible)
precondition(classifyImagePriority(frame: CGRect(x: 10, y: 1000, width: 100, height: 100), contentRect: port, inWindow: true) == .lookahead)
precondition(classifyImagePriority(frame: CGRect(x: 10, y: 2000, width: 100, height: 100), contentRect: port, inWindow: true) == .behind)
precondition(classifyImagePriority(frame: CGRect(x: 10, y: 100, width: 100, height: 100), contentRect: port, inWindow: false) == .behind)

// 4. Verify ImageFailureBackoff schedule (2 -> 4 -> 8 -> 16 -> 30, 404 -> 30, clearAll).
var backoff = ImageFailureBackoff()
let bad = URL(string: "https://cdn.example/500.jpg")!
let gone = URL(string: "https://cdn.example/404.jpg")!
precondition(backoff.remainingSeconds(for: bad, now: 100) == nil)
backoff.recordFailure(for: bad, statusCode: 500, now: 100)
precondition(backoff.remainingSeconds(for: bad, now: 100) == 2.0)
backoff.recordFailure(for: bad, statusCode: 500, now: 103)
precondition(backoff.remainingSeconds(for: bad, now: 103) == 4.0)
backoff.recordFailure(for: bad, statusCode: 500, now: 108)
precondition(backoff.remainingSeconds(for: bad, now: 108) == 8.0)
backoff.recordFailure(for: bad, statusCode: 500, now: 117)
precondition(backoff.remainingSeconds(for: bad, now: 117) == 16.0)
backoff.recordFailure(for: bad, statusCode: 500, now: 134)
precondition(backoff.remainingSeconds(for: bad, now: 134) == 30.0)
backoff.recordFailure(for: gone, statusCode: 404, now: 200)
precondition(backoff.remainingSeconds(for: gone, now: 200) == 30.0)
backoff.clearAll()
precondition(backoff.remainingSeconds(for: bad, now: 135) == nil)
precondition(backoff.remainingSeconds(for: gone, now: 201) == nil)

// 5. Verify URLCarrier.isAllowedExlsURL conformance (loopback, prefix bypasses, nonlocal HTTP, HTTPS).
for u in [
  "https://api.example/items",
  "HTTPS://API.EXAMPLE:443/items",
  "http://127.0.0.1/a",
  "http://127.0.0.1:8080/a",
  "http://localhost/a",
  "http://LOCALHOST:3000/a",
  "http://localhost./a",
  "http://[::1]/a",
  "http://[::1]:8080/a",
  "http://127.0.0.1?q=1",
] {
  precondition(isAllowedExlsURL(u, allowArbitraryLoads: false), "expected allow: \(u)")
}
for u in [
  "http://127.0.0.1.evil.example/a",
  "http://localhost.evil.example/a",
  "http://localhost@evil.example/a",
  "http://127.0.0.1@evil.example/a",
  "http://[::1].evil.example/a",
  "http://[::1]@evil.example/a",
  "http://localhost:8080@evil.example/a",
  "http://127.0.0.1\\@evil.example/a",
  "http://api.example/a",
  "http://203.0.113.10:8080/a",
  "http://[::1]:99999/a",
  "http://localhost:abc/a",
  "http:///a",
  "https://user:pass@api.example/a",
  "file:///etc/passwd",
] {
  precondition(!isAllowedExlsURL(u, allowArbitraryLoads: false), "expected refuse: \(u)")
}
precondition(isAllowedExlsURL("http://api.example/a", allowArbitraryLoads: true))
precondition(!isAllowedExlsURL("http://localhost@evil.example/a", allowArbitraryLoads: true))
precondition(!isAllowedExlsURL("http://[::1].evil.example/a", allowArbitraryLoads: true))
print("OK_1240_005")
"#;
        fs::write(out_dir.join("Disk.swift"), disk_core).unwrap();
        fs::write(out_dir.join("Sched.swift"), sched_core).unwrap();
        fs::write(out_dir.join("Exls.swift"), exls_src).unwrap();
        fs::write(&harness, main_src).unwrap();
        let compile = Command::new("xcrun")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args([
                "swiftc",
                "image-pipeline/ExactAppFiles.swift",
                "image-pipeline/ImagePixels.swift",
                out_dir.join("Disk.swift").to_str().unwrap(),
                out_dir.join("Sched.swift").to_str().unwrap(),
                out_dir.join("Exls.swift").to_str().unwrap(),
                harness.to_str().unwrap(),
                "-o",
                bin.to_str().unwrap(),
            ])
            .output()
            .expect("invoke xcrun swiftc");
        assert!(
            compile.status.success(),
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&bin).output().expect("run 1240.005 binary");
        let _ = fs::remove_dir_all(&out_dir);
        assert!(
            run.status.success() && String::from_utf8_lossy(&run.stdout).contains("OK_1240_005"),
            "1240.005 runtime check failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn image_retry_after_parser_honors_delta_http_date_and_budget_cap() {
    use std::process::Command;
    let out_dir = std::env::temp_dir().join(format!("exact-retry-after-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();
    let sched_src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("image-pipeline/ImageDecodeScheduler.swift"),
    )
    .unwrap();
    let sched_core = sched_src
        .split("extension ImageLoader.Flight {")
        .next()
        .unwrap();
    let main_src = r#"
import Foundation

let refNow = Date(timeIntervalSince1970: 1_700_000_000)
precondition(parseImageRetryAfterDelay(header: nil, now: refNow) == 0.25)
precondition(parseImageRetryAfterDelay(header: "", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "   ", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "0", now: refNow) == 0.15)
precondition(parseImageRetryAfterDelay(header: " 1 ", now: refNow) == 1.0)
precondition(parseImageRetryAfterDelay(header: "0.5", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "-5", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "60", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "NaN", now: refNow) == nil)
precondition(parseImageRetryAfterDelay(header: "not-a-date", now: refNow) == nil)
let fmt = DateFormatter()
fmt.locale = Locale(identifier: "en_US_POSIX")
fmt.timeZone = TimeZone(secondsFromGMT: 0)
fmt.dateFormat = "EEE, dd MMM yyyy HH:mm:ss 'GMT'"
let soonHdr = fmt.string(from: refNow.addingTimeInterval(1.0))
let lateHdr = fmt.string(from: refNow.addingTimeInterval(60.0))
precondition(parseImageRetryAfterDelay(header: soonHdr, now: refNow) == 1.0)
precondition(parseImageRetryAfterDelay(header: lateHdr, now: refNow) == nil)
print("OK_RETRY_AFTER")
"#;
    let sched_file = out_dir.join("Sched.swift");
    let main_file = out_dir.join("main.swift");
    let bin = out_dir.join("check");
    fs::write(&sched_file, sched_core).unwrap();
    fs::write(&main_file, main_src).unwrap();
    let compile = Command::new("xcrun")
        .args([
            "swiftc",
            sched_file.to_str().unwrap(),
            main_file.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("invoke xcrun swiftc");
    assert!(
        compile.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin).output().expect("run retry-after check");
    let _ = fs::remove_dir_all(&out_dir);
    assert!(
        run.status.success() && String::from_utf8_lossy(&run.stdout).contains("OK_RETRY_AFTER"),
        "retry-after check failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
