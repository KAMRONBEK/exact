//! The Swift delivery host over the C ABI, and mutations of it.

use super::*;

#[test]
fn swift_delivery_host_streams_bounded_update_refuses_redirects_and_rolls_back() {
    use std::ffi::{c_char, c_void, CString};
    use std::process::Command;

    extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    type SwiftDeliveryVerify = unsafe extern "C" fn(
        *const u8,
        usize,
        *const u8,
        usize,
        *const u8,
        usize,
        *const u8,
        usize,
        u64,
        *mut u8,
        usize,
    ) -> isize;

    let tmp = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let base_now = current_unix_secs() - 120;
    let cfg = make_config(
        tmp.path(),
        &tmp.path().join("embedded"),
        &keys,
        base_now,
        b"swift-v1",
    );
    let mut cfg: HostConfig = serde_json::from_slice(&cfg).unwrap();
    let script = b"embedded";
    fs::write(cfg.embedded_dir.join("app.ibc"), script).unwrap();
    cfg.embedded_assets.insert(
        "app.ibc".into(),
        Blob {
            sha256: sha256(script),
            bytes: script.len() as u64,
        },
    );
    let cfg = serde_json::to_vec(&cfg).unwrap();
    let v2 = build_signed_bundle(&keys, 2, base_now + 100, b"swift-v2");
    let v2_meta = SignedUpdateMetadata {
        root_chain: v2.root_chain.clone(),
        timestamp: v2.timestamp.clone(),
        targets: v2.targets.clone(),
        manifest: v2.manifest.clone(),
    };
    let mut routes = BTreeMap::new();
    routes.insert(
        "/metadata.json".to_string(),
        (200, serde_json::to_vec(&v2_meta).unwrap(), None),
    );
    for (digest, bytes) in &v2.blobs {
        routes.insert(format!("/blobs/{digest}"), (200, bytes.clone(), None));
    }
    routes.insert(
        "/redirect.json".to_string(),
        (302, Vec::new(), Some("/metadata.json".to_string())),
    );
    let mut bad = v2_meta.clone();
    bad.targets = flip_signature_nibble(&bad.targets);
    bad.timestamp = Some(build_timestamp(&keys, 2, base_now + 100, &bad.targets));
    routes.insert(
        "/bad.json".into(),
        (200, serde_json::to_vec(&bad).unwrap(), None),
    );
    for digest in v2.blobs.keys() {
        routes.insert(
            format!("/wrong/{digest}"),
            (200, b"swift-x2".to_vec(), None),
        );
    }
    let refused = build_signed_bundle(&keys, 10, base_now + 110, b"unsupported");
    let metadata = SignedUpdateMetadata {
        root_chain: refused.root_chain,
        timestamp: refused.timestamp,
        targets: refused.targets,
        manifest: refused.manifest,
    };
    routes.insert(
        "/refused.json".into(),
        (200, serde_json::to_vec(&metadata).unwrap(), None),
    );
    for (digest, bytes) in refused.blobs {
        routes.insert(format!("/blobs/{digest}"), (200, bytes, None));
    }
    let server = MockServer::start(routes);
    let meta_url = format!("{}/metadata.json", server.base_url);
    let redir_url = format!("{}/redirect.json", server.base_url);

    // Genuine Ed25519 signature nibble flip with intact key_id and valid matching timestamp.
    let signed_v3 = build_signed_bundle(&keys, 3, base_now + 110, b"swift-v3");
    let forged = forge_bundle_signature(&keys, &signed_v3, 3, base_now + 110);
    let forged_json = serde_json::to_vec(&forged).unwrap();

    let dir = tmp.path().join("swift-build");
    fs::create_dir_all(&dir).unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let header = manifest.join("include/exact_delivery.h");
    let harness = dir.join("Harness.swift");
    let signed_v4 = build_signed_bundle(&keys, 4, base_now + 110, b"swift-v4");
    let updates = [
        signed_v3,
        signed_v4,
        build_release(&keys, 5, base_now + 110, b"unlinked", Some(b"new")),
        build_release(&keys, 6, base_now + 110, b"linked", Some(b"good")),
        build_release(&keys, 7, base_now + 110, b"unlinked", Some(b"new")),
        build_release(&keys, 8, base_now + 110, b"new plan", Some(b"throws")),
        build_signed_bundle(&keys, 9, base_now + 110, b"without its file"),
        build_signed_bundle(&keys, 11, base_now + 110, b"unsupported"),
        build_release(&keys, 12, base_now + 110, b"new plan", Some(b"throws")),
        build_signed_bundle(&keys, 13, base_now + 110, b"missing script"),
        build_release(&keys, 14, base_now + 110, b"linked", Some(b"good")),
    ]
    .map(|update| {
        format!(
            "Data(#\"{}\"#.utf8)",
            serde_json::to_string(&update).unwrap()
        )
    });
    fs::write(
        &harness,
        SWIFT_HARNESS.replace("SIGNED_UPDATES", &format!("[{}]", updates.join(", ")))
            // The test view has no UIKit state and runs on the test thread.
            + &include_str!("../../swift/Pictures.swift").replace("MainActor.assumeIsolated", "onTestThread")
            + include_str!("../../../scene/MenuPicture.swift")
            + include_str!("../../swift/SessionCheck.swift")
            + include_str!("../../swift/StageCheck.swift"),
    )
    .unwrap();

    // A seed run names a mutated host (`seeded_swift_host_mutations_are_refused`).
    let swift_host = std::env::var_os(SWIFT_SEED)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| manifest.join("swift/DeliveryHost.swift"));
    // Fail at the C boundary after the store commits a real demotion.
    let source = fs::read_to_string(swift_host).unwrap();
    let swift_host = dir.join("DeliveryHost.swift");
    fs::write(
        &swift_host,
        source
            .replace("exact_delivery_report_unhealthy(", "reportWithReopenFault(")
            .replace("810...990", "1...1")
            .replace("timer.schedule(", "recordDeadline(")
            .replace("NWPathMonitor()", "TestPath()")
            .replace(
                "ProcessInfo.processInfo.isLowPowerModeEnabled",
                "path.lowPower",
            )
            + SCHEDULE_TEST,
    )
    .unwrap();
    let cache = manifest.join("../../target/swift-cache");
    let library = dir.join("delivery_host.dylib");
    let s = |p: &Path| p.display().to_string();
    let out = Command::new("xcrun")
        .args([
            "swiftc",
            "-emit-library",
            "-parse-as-library",
            "-module-name",
            "ExactDeliveryHostCheck",
            "-Xlinker",
            "-undefined",
            "-Xlinker",
            "dynamic_lookup",
        ])
        .args(if cfg!(feature = "refusals") {
            vec!["-D", "EXACT_UPDATE_REFUSALS"]
        } else {
            vec![]
        })
        .args(["-import-objc-header", &s(&header)])
        .args(["-module-cache-path", &s(&cache), "-o", &s(&library)])
        .args([s(&swift_host), s(&harness)])
        .arg(manifest.join("../image-pipeline/ImagePixels.swift"))
        .output()
        .expect("xcrun swiftc runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut reply = vec![0u8; 64];
    let n = unsafe {
        let handle = dlopen(CString::new(s(&library)).unwrap().as_ptr(), 2);
        assert!(!handle.is_null(), "Swift delivery dylib loads");
        let sym = dlsym(
            handle,
            CString::new("exact_swift_verify_delivery")
                .unwrap()
                .as_ptr(),
        );
        assert!(!sym.is_null(), "Swift delivery entrypoint resolves");
        let verify: SwiftDeliveryVerify = std::mem::transmute(sym);
        verify(
            cfg.as_ptr(),
            cfg.len(),
            meta_url.as_ptr(),
            meta_url.len(),
            redir_url.as_ptr(),
            redir_url.len(),
            forged_json.as_ptr(),
            forged_json.len(),
            base_now + 100,
            reply.as_mut_ptr(),
            reply.len(),
        )
    };
    server.shutdown();
    assert!(n > 0, "Swift DeliveryHost verification failed: {n}");
    assert_eq!(&reply[..n as usize], b"swift-v1");
}

const SWIFT_SEED: &str = "EXACT_DELIVERY_SWIFT_SEED";

/// Each mutation of the Swift host fails the harness above, run as a child so a trap ends only
/// the child: deinit waiting on its own queue, a followed redirect, and a refused plan read
/// that leaves its host attached.
#[test]
fn seeded_swift_host_mutations_are_refused() {
    use std::os::unix::process::ExitStatusExt;
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(manifest.join("swift/DeliveryHost.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let redirect = "    failure = Self.err(\"delivery fetch refused HTTP redirect (\\(response.statusCode))\")\n    completionHandler(nil)\n    task.cancel()\n";
    for (name, from, to, refused) in [
        (
            "keeps_reading_demoted_pictures",
            "guard let h = raw, exact_delivery_launch_sequence(h) == planFiles.sequence else {",
            "guard let h = raw else {",
            Some(-95),
        ),
        (
            "keeps_polling_when_blocked",
            "timer.schedule(deadline: .distantFuture)",
            "",
            Some(-87),
        ),
        (
            "deinit_waits_on_its_queue",
            "  deinit {\n    cancelGate.cancelAll()",
            "  deinit {\n    close()\n    cancelGate.cancelAll()",
            None,
        ),
        (
            "follows_redirects",
            redirect,
            "    completionHandler(request)\n",
            Some(-23),
        ),
        (
            "refused_plan_stays_attached",
            "      detach(from: owner)\n      return nil\n    }\n  }\n\n  public func statusJSON",
            "      return nil\n    }\n  }\n\n  public func statusJSON",
            Some(-6),
        ),
        (
            "origin_host_stays_with_the_startup",
            "    attach(nil, to: owner)\n    attach(host, to: view)\n",
            "    attach(host, to: view)\n",
            Some(-10),
        ),
        (
            "runs_a_plan_without_its_files",
            "host.planFilesRefusal(h) ?? deliverySessionRefusal(data)",
            "deliverySessionRefusal(data)",
            Some(-66),
        ),
        (
            "skips_loading_the_staged_script",
            r#"            ?? deliveryScriptRefusal(
              data,
              {
                files["app.ibc"] ?? (try? readAssets(h, ["app.ibc"]))?["app.ibc"]
              })
"#,
            "",
            Some(-67),
        ),
        (
            "skips_stage_admission",
            "deliveryAdmitsStage(h, sequence, mp)",
            "true",
            Some(-68),
        ),
        (
            "latches_first_pixel_on_failure",
            "        self.firstPixelRequested = false\n        self.reportError(Self.lastErr(h))\n",
            "        self.reportError(Self.lastErr(h))\n",
            Some(-52),
        ),
        (
            "skips_demotion_on_reopen_failure",
            "if demoted { onDemoted?(result) }",
            "if demoted && !result.isEmpty { onDemoted?(result) }",
            Some(-56),
        ),
    ] {
        assert_eq!(
            source.matches(from).count(),
            1,
            "{name}: anchor the seed once"
        );
        let path = tmp.path().join(format!("{name}.swift"));
        fs::write(&path, source.replacen(from, to, 1)).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "swift_host::swift_delivery_host_streams_bounded_update_refuses_redirects_and_rolls_back",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(SWIFT_SEED, &path)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(
            text.contains("running 1 test"),
            "{name}: run the harness\n{text}"
        );
        match refused {
            None => assert_eq!(out.status.signal(), Some(5), "{name}: trap\n{text}"),
            Some(code) => assert!(
                text.contains(&format!("verification failed: {code}")),
                "{name}: refuse with {code}\n{text}"
            ),
        }
    }
}

// Keep network and power changes local to this launch, even on an offline test machine.
const SCHEDULE_TEST: &str = r#"
private final class TestPath {
  enum Status { case satisfied, unsatisfied }
  var status = Status.unsatisfied
  var deadline: DispatchTime?
  var simulateTimer = false
  var lowPower = false
  var pathUpdateHandler: ((TestPath) -> Void)?
  func start(queue: DispatchQueue) { pathUpdateHandler?(self) }
  func cancel() {}
}

extension MacDeliverySchedule {
  private func recordDeadline(deadline: DispatchTime) {
    path.deadline = deadline
    if !path.simulateTimer { timer.schedule(deadline: deadline) }
  }

  static func verifySchedule() -> Bool {
    let queue = DispatchQueue(label: "Schedule test")
    let calls = Box()
    let schedule = queue.sync {
      let origin = URL(string: "https://updates")!
      let schedule = MacDeliverySchedule(queue: queue, origin: origin) { calls.sequence += 1 }
      schedule.path.simulateTimer = true
      return schedule
    }
    func network(_ status: TestPath.Status) {
      queue.sync {
        schedule.path.status = status
        schedule.path.pathUpdateHandler?(schedule.path)
      }
    }
    func power(_ low: Bool) {
      queue.sync { schedule.path.lowPower = low }
      NotificationCenter.default.post(name: .NSProcessInfoPowerStateDidChange, object: nil)
    }
    func wake() {
      NSWorkspace.shared.notificationCenter.post(name: NSWorkspace.didWakeNotification, object: nil)
    }
    func expect(_ count: UInt64, armed: Bool) -> Bool {
      queue.sync {
        guard let deadline = schedule.path.deadline else { return false }
        return calls.sequence == count && (deadline != .distantFuture) == armed
      }
    }
    network(.satisfied)
    guard expect(1, armed: true) else { return false }
    network(.unsatisfied)
    guard expect(1, armed: false) else { return false }
    wake()
    guard expect(1, armed: false) else { return false }
    network(.satisfied)
    guard expect(2, armed: true) else { return false }
    power(true)
    guard expect(2, armed: false) else { return false }
    wake()
    guard expect(2, armed: false) else { return false }
    power(false)
    power(false)
    guard expect(3, armed: true) else { return false }
    wake()
    return expect(4, armed: true)
  }
}
func verifySchedule() -> Bool { MacDeliverySchedule.verifySchedule() }
"#;

/// Drives the Swift host through the C ABI: forged and redirected updates refused, the
/// post-first-pixel origin check streaming v2, a failed plan read falling back, deinit on the
/// host's own queue, and two crash marks (one through a handle retained past close) rolling back.
const SWIFT_HARNESS: &str = r#"import Foundation

final class ImageLoader {}
final class SessionView: NSObject { let imageLoader = ImageLoader() }
func onTestThread<T>(_ body: () -> T) -> T { body() }

// A refused constructor returns a session carrying the diagnostic.
func createAppSession(_ bytes: UnsafePointer<UInt8>?, _ count: Int, _ id: UInt64,
  _ width: Float, _ height: Float, _ font: Float, _ open: Bool) -> Data? {
  precondition(!open)
  return Data(bytes: bytes!, count: count)
}
func exact_session_error(_ plan: Data, _ count: Int) -> String {
  plan == Data("unlinked".utf8) ? "evaluator.body-unlinked" : ""
}
func stringBytes(_ read: (Int) -> String) -> String { read(0) }
func exact_session_free(_ session: Data) {}
nonisolated(unsafe) var planFiles: [String] = []
var deliveryStageFiles: (script: Bool, vectors: Bool) {
  (planFiles.contains("app.ibc"), planFiles.contains("vectors.bin"))
}
func deliveryScriptRefusal(_ plan: Data, _ script: () -> Data?) -> String? {
  script() == Data("throws".utf8) ? "failed at load" : nil
}
func deliveryPlanFiles(_: DeliveryHost) -> [String] { planFiles }
func deliveryStageRefusal(_ plan: Data) -> String? {
  plan == Data("unsupported".utf8) ? "style.value-unlinked" : nil
}

final class Box: @unchecked Sendable {
  var sequence: UInt64 = 0
  var host: DeliveryHost?
}

func reportWithReopenFault(
  _ h: UnsafeMutableRawPointer, _ reason: UnsafePointer<UInt8>?, _ count: Int,
  _ time: UInt64, _ bytes: UnsafeMutablePointer<UnsafePointer<UInt8>?>, _ length: UnsafeMutablePointer<Int>
) -> Bool {
  let ok = exact_delivery_report_unhealthy(h, reason, count, time, bytes, length)
  let message = String(decoding: UnsafeBufferPointer(start: reason, count: count), as: UTF8.self)
  return ok && message != "failed reopen"
}

@_cdecl("exact_swift_verify_delivery")
public func exactSwiftVerifyDelivery(
  _ cfgPtr: UnsafePointer<UInt8>, _ cfgLen: Int,
  _ urlPtr: UnsafePointer<UInt8>, _ urlLen: Int,
  _ redirPtr: UnsafePointer<UInt8>, _ redirLen: Int,
  _ forgedPtr: UnsafePointer<UInt8>, _ forgedLen: Int,
  _ nowSec: UInt64,
  _ outPtr: UnsafeMutablePointer<UInt8>, _ outCap: Int
) -> Int {
  guard verifySchedule() else { return -87 }
  let cfg = Data(bytes: cfgPtr, count: cfgLen)
  let urlStr = String(decoding: UnsafeBufferPointer(start: urlPtr, count: urlLen), as: UTF8.self)
  let redirStr = String(decoding: UnsafeBufferPointer(start: redirPtr, count: redirLen), as: UTF8.self)
  let forged = Data(bytes: forgedPtr, count: forgedLen)
  guard let url = URL(string: urlStr), let redir = URL(string: redirStr),
    let host1 = try? DeliveryHost(configJSON: cfg, origin: url.deletingLastPathComponent().appendingPathComponent("live.json"))
  else { return -1 }
  do { try host1.applyUpdate(bundleJSON: forged, nowUnixSeconds: nowSec); host1.close(); return -2 } catch {
    if !error.localizedDescription.contains("InsufficientSignatures") { host1.close(); return -22 }
  }
  do { _ = try host1.fetchAndApplyUpdateSync(from: redir, nowUnixSeconds: nowSec); host1.close(); return -23 } catch {}
  #if EXACT_UPDATE_REFUSALS
    let base = url.deletingLastPathComponent()
    guard host1.refusal() == ("network", 0) else { return -81 }
    _ = try? host1.fetchAndApplyUpdateSync(from: base.appendingPathComponent("bad.json"), nowUnixSeconds: nowSec)
    guard host1.refusal() == ("signature", 0) else { return -82 }
    _ = try? host1.fetchAndApplyUpdateSync(from: url, blobsBaseURL: base.appendingPathComponent("wrong"), nowUnixSeconds: nowSec)
    guard host1.refusal() == ("content", 2) else { return -83 }
    _ = try? host1.fetchAndApplyUpdateSync(from: base.appendingPathComponent("absent"), nowUnixSeconds: nowSec)
    guard host1.refusal() == ("content", 2) else { return -84 }
  #endif
  // The origin publishes v2 after the initial check. Keep the same launch open.
  let missing = DispatchSemaphore(value: 0)
  let updated = DispatchSemaphore(value: 0)
  host1.onUpdate = { result in
    switch result {
    case .failure: missing.signal()
    case .success(2): updated.signal()
    default: break
    }
  }
  host1.notifyFirstPixelAndScheduleHealth()
  host1.notifyFirstPixelAndScheduleHealth()
  guard missing.wait(timeout: .now() + 20) == .success else { host1.close(); return -3 }
  guard updated.wait(timeout: .now() + 10) == .success else { host1.close(); return -86 }
  #if EXACT_UPDATE_REFUSALS
    guard host1.refusal() == ("", 0) else { return -85 }
  #endif
  host1.close()
  // An origin start reads the active release's plan from a file before any view exists, and
  // the view it mounts takes the host, reports first pixel and exits cleanly.
  let startup = NSObject()
  let mounted = SessionView()
  guard
    let originPlan = DeliveryHost.originPlanPath(
      attachedTo: startup, name: "app.plan", open: { try? DeliveryHost(configJSON: cfg) }),
    (try? String(contentsOfFile: originPlan, encoding: .utf8)) == "swift-v2",
    let started = DeliveryHost.attached(to: startup)
  else { return -9 }
  DeliveryHost.transfer(from: startup, to: mounted)
  guard DeliveryHost.attached(to: startup) == nil, DeliveryHost.attached(to: mounted) === started,
    (try? started.markFirstPixel(nowMs: 100)) != nil, (try? started.markCleanExit()) != nil
  else { return -10 }
  let loader = mounted.imageLoader
  guard let read = releasePictureReader(loader, "./assets/mark.png"),
    (try? read()?.0) == Data("swift-v2".utf8),
    (try? releaseIcon(mounted, "assets/mark.png")) == Data("swift-v2".utf8) else { return -90 }
  guard let icon = menuPicture(mounted, "assets/icon.png", pixels: 32),
    icon.width == 32, icon.height == 8,
    menuPicture(mounted, "./assets/icon.png", pixels: 32) == nil,
    menuPicture(mounted, "assets//icon.png", pixels: 32) == nil else { return -97 }
  guard releasePictureReader(loader, "assets/../app.plan") == nil,
    let relative = try? releasePictureReader(loader, ".//assets/./mark.png")?(),
    relative.0 == Data("swift-v2".utf8),
    let big = try? releasePictureReader(loader, "./assets//star.svg")?(),
    big.0 == Data("three".utf8), big.1 == 3,
    let small = try? releasePictureReader(loader, "assets/moon.svg")?(),
    small.0 == Data("one".utf8), small.1 == 1 else { return -91 }
  DeliveryHost.detach(from: loader)
  guard DeliveryHost.attached(to: mounted) == nil else { return -96 }
  // A refused plan read abandons, closes and detaches the view's host; the app runs its embedded plan.
  let view = NSObject()
  DeliveryHost.attach(try? DeliveryHost(configJSON: cfg), to: view)
  guard DeliveryHost.attached(to: view) != nil,
    DeliveryHost.loadPlan(attachedTo: view, name: "absent.plan") == nil,
    DeliveryHost.attached(to: view) == nil
  else { return -6 }
  // A transient failure in `notifyFirstPixelAndScheduleHealth` (e.g. while suspended) must NOT
  // latch `firstPixelRequested` forever: once resumed, a subsequent call marks first pixel.
  if let retryHost = try? DeliveryHost(configJSON: cfg) {
    let failed = DispatchSemaphore(value: 0)
    retryHost.onError = { _ in failed.signal() }
    guard (try? retryHost.suspend()) != nil else { retryHost.close(); return -49 }
    retryHost.notifyFirstPixelAndScheduleHealth()
    guard failed.wait(timeout: .now() + 5) == .success else { retryHost.close(); return -50 }
    retryHost.onError = nil
    guard (try? retryHost.resume()) != nil else { retryHost.close(); return -51 }
    retryHost.notifyFirstPixelAndScheduleHealth()
    guard let statusData = try? retryHost.statusJSON(),
      let statusObj = try? JSONSerialization.jsonObject(with: statusData) as? [String: Any],
      statusObj["first_pixel_ms"] is NSNumber
    else { retryHost.close(); return -52 }
    _ = try? retryHost.markCleanExit()
    retryHost.close()
  } else { return -53 }
  // Releasing the last reference from a block on the host's own queue must not wait on it.
  let released = DispatchSemaphore(value: 0)
  // Only `box` and that block hold the host, so the block's end runs deinit on the queue.
  let box = Box()
  box.host = try? DeliveryHost(configJSON: cfg)
  guard (try? box.host?.suspend()) != nil else { return -7 }
  box.host?.onError = { _ in
    box.host = nil
    released.signal()
  }
  box.host?.notifyFirstPixelAndScheduleHealth()
  guard released.wait(timeout: .now() + 5) == .success else { return -8 }
  Thread.sleep(forTimeInterval: 0.2)
  // Two post-first-pixel crashes, the second written after close through a retained handle.
  for attempt in 0..<2 {
    guard let h = try? DeliveryHost(configJSON: cfg),
      let asset = try? h.openAsset("app.plan"),
      String(decoding: asset, as: UTF8.self) == "swift-v2",
      (try? h.markFirstPixel(nowMs: 100)) != nil
    else { return -4 }
    if attempt == 0 {
      guard h.markCrashMarker(nowMs: 200), (try? h.abandon()) != nil else { h.close(); return -44 }
      h.close()
    } else {
      guard let handle = h.retainCrashMarker() else { h.close(); return -45 }
      h.close()
      let marked = DeliveryHost.markCrashMarker(handle, nowMs: 200)
      DeliveryHost.releaseCrashMarker(handle)
      guard marked else { return -46 }
    }
  }
  // Atomic pair read: missing `app.ibc` in the active generation fails closed, abandons, and detaches.
  if let missingIbcHost = try? DeliveryHost(configJSON: cfg) {
    let pairOwner = NSObject()
    DeliveryHost.attach(missingIbcHost, to: pairOwner)
    guard DeliveryHost.loadPlanAndAsset(attachedTo: pairOwner, planName: "app.plan", assetName: "missing.ibc") == nil,
      DeliveryHost.attached(to: pairOwner) == nil
    else { return -47 }
  } else { return -48 }
  guard let recovered = try? DeliveryHost(configJSON: cfg),
    let finalAsset = try? recovered.openAsset("app.plan"),
    finalAsset.count <= outCap
  else { return -5 }
  recovered.close()
  let updates: [Data] = SIGNED_UPDATES
  for (reason, update) in zip(["rollback", "failed reopen"], updates) {
    guard let host = try? DeliveryHost(configJSON: cfg),
      (try? host.applyUpdate(bundleJSON: update, nowUnixSeconds: nowSec + 10)) != nil
    else { return -54 }
    host.close()
    guard let release = try? DeliveryHost(configJSON: cfg) else { return -55 }
    defer { release.close() }
    let page = SessionView()
    DeliveryHost.attach(release, to: page)
    guard DeliveryHost.loadPlan(attachedTo: page, name: "app.plan") != nil,
      let picture = releasePictureReader(page.imageLoader, "assets/mark.png") else { return -92 }
    do {
      let file = try picture()
      let icon = try releaseIcon(page, "assets/mark.png")
      guard file?.0 == (reason == "rollback" ? nil : Data("swift-v4".utf8)),
        icon == file?.0 else { return -93 }
    } catch { return -94 }
    var demotions: [Data] = []
    release.onDemoted = { demotions.append($0) }
    guard (try? release.reportUnhealthy("too early", nowMs: 100)) == nil, demotions.isEmpty,
      (try? release.markFirstPixel(nowMs: 200)) != nil
    else { return -56 }
    let result = try? release.reportUnhealthy(reason, nowMs: 300)
    do { _ = try picture(); return -95 } catch {}
    do { _ = try releaseIcon(page, "assets/mark.png"); return -98 } catch {}
    if reason == "rollback" {
      guard let result, !result.isEmpty, demotions == [result] else { return -57 }
    } else {
      guard result == nil, demotions == [Data()] else { return -56 }
    }
  }
  // A constructor refusal must switch both files before either reaches a window.
  for (index, update) in updates[2..<6].enumerated() {
    guard let host = try? DeliveryHost(configJSON: cfg),
      (try? host.applyUpdate(bundleJSON: update, nowUnixSeconds: nowSec + 10)) != nil
    else { return -58 }
    host.close()
    let owner = NSObject()
    guard let candidate = try? DeliveryHost(configJSON: cfg) else { return -59 }
    DeliveryHost.attach(candidate, to: owner)
    defer { DeliveryHost.detach(from: owner) }
    if index == 0 {
      var pinned: Data?
      guard DeliveryHost.originPlanPath(attachedTo: owner, name: "app.plan", withScript: true,
        pinScript: { pinned = $0 }) == nil, pinned == nil,
        !candidate.runsStaged,
        DeliveryHost.loadPlan(attachedTo: owner, name: "app.plan") == finalAsset,
        DeliveryHost.attached(to: owner) === candidate
      else { return -63 }
      continue
    }
    if index == 3 {
      guard DeliveryHost.loadPlan(attachedTo: owner, name: "app.plan") == Data("linked".utf8)
      else { return -67 }
    }
    guard let pair = DeliveryHost.loadPlanAndAsset(
      attachedTo: owner, planName: "app.plan", assetName: "app.ibc"),
      pair.plan == Data("linked".utf8), pair.asset == Data("good".utf8)
    else { return -60 }
    if index == 1 {
      guard let path = DeliveryHost.originPlanPath(attachedTo: owner, name: "app.plan", withScript: true),
        (try? Data(contentsOf: URL(fileURLWithPath: path))) == pair.plan,
        (try? Data(contentsOf: URL(fileURLWithPath: path).deletingLastPathComponent()
          .appendingPathComponent("app.ibc"))) == pair.asset
      else { return -64 }
      guard (try? candidate.markFirstPixel(nowMs: 1)) != nil,
        (try? candidate.markHealthy(nowMs: 30001)) != nil else { return -61 }
    } else {
      guard (try? candidate.applyUpdate(bundleJSON: update, nowUnixSeconds: nowSec + 10)) == nil
      else { return -62 }
    }
  }
  // A release without a file that its plan points into gives way to one that has both.
  guard let host = try? DeliveryHost(configJSON: cfg),
    (try? host.applyUpdate(bundleJSON: updates[6], nowUnixSeconds: nowSec + 10)) != nil
  else { return -65 }
  host.close()
  planFiles = ["app.ibc"]
  let drawn = NSObject()
  DeliveryHost.attach(try? DeliveryHost(configJSON: cfg), to: drawn)
  defer { DeliveryHost.detach(from: drawn) }
  guard DeliveryHost.loadPlan(attachedTo: drawn, name: "app.plan") == Data("linked".utf8),
    DeliveryHost.planFile("app.ibc", attachedTo: drawn) == Data("good".utf8)
  else { return -66 }
  planFiles = []
  let refusedURL = url.deletingLastPathComponent().appendingPathComponent("refused.json")
  guard let check = try? DeliveryHost(configJSON: cfg) else { return -70 }
  defer { check.close() }
  do {
    _ = try check.fetchAndApplyUpdateSync(from: refusedURL, nowUnixSeconds: nowSec + 10)
    return -68
  } catch {
    guard error.localizedDescription.contains("cannot open the update plan") else { return -71 }
  }
  #if EXACT_UPDATE_REFUSALS
    guard check.refusal() == ("incompatible", 10) else { return -76 }
    _ = try? check.fetchAndApplyUpdateSync(from: refusedURL, nowUnixSeconds: nowSec + 10)
    guard check.refusal() == ("incompatible", 10) else { return -77 }
  #endif
  do {
    try check.applyUpdate(bundleJSON: updates[7], nowUnixSeconds: nowSec + 10)
    return -69
  } catch {
    guard error.localizedDescription.contains("cannot open the update plan") else { return -72 }
  }
  #if EXACT_UPDATE_REFUSALS
    guard check.refusal() == ("incompatible", 11) else { return -73 }
    try? check.applyUpdate(bundleJSON: updates[7], nowUnixSeconds: nowSec + 10)
    guard check.refusal() == ("incompatible", 11) else { return -74 }
  #endif
  planFiles = ["app.ibc"]
  for (offset, update) in updates[8...].enumerated() {
    if offset == 2 { planFiles.append("vectors.bin") }
    guard (try? check.applyUpdate(bundleJSON: update, nowUnixSeconds: nowSec + 10)) == nil
    else { return -78 }
    #if EXACT_UPDATE_REFUSALS
      guard check.refusal() == ("incompatible", UInt64(12 + offset)) else { return -79 }
    #endif
  }
  guard let kept = try? DeliveryHost(configJSON: cfg),
    (try? kept.openAsset("app.plan")) == Data("linked".utf8)
  else { return -75 }
  kept.close()
  finalAsset.copyBytes(to: outPtr, count: finalAsset.count)
  return finalAsset.count
}
"#;
