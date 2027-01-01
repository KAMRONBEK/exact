//! The Swift account-origin host, compiled with `swiftc` beside a harness whose origin entries
//! are doubles, so nothing reads a Keychain or opens a partition: a prewarmed launch begins
//! nothing until the app is active, and one whose app is already active begins at once; every
//! activation after the first pumps again; protected data becoming available reaches the
//! origin, and stops reaching it once the host goes; many wakes before the main thread runs
//! make one pump; each new mount reaches the controller with a fresh view, a pump of the same
//! mount presents its update, and none mounts none; a refusal reaches the controller once; a
//! request leaves on an ephemeral session that keeps no cookie, credential or cached answer,
//! its headers crossing as encoded pairs, and comes back with its status, headers and body; a
//! token request answered with a redirect is not followed and its 307 comes back; a body past
//! the ceiling is cancelled and refused; a request the origin cancels stops and answers once,
//! refused; the plan's path is asked for once, as the origin begins, and never while the app
//! prewarms; a host that goes cancels its requests, which answer, a late wake reaches no host
//! and a token thread's late send is refused without touching the closed session; a change of
//! login hands the scene's delivery host back before the old view goes, so it closes only with
//! the scene; a sheet the origin asks for reaches the controller and its end comes back; and
//! the host frees its origin, releases its carrier once and lets its session's delegate go.
//! `scenes` checks the scenes of an app with several windows.
//! The harness runs as a process of its own, so a host that crashes is reported. Each seeded
//! mutation of the host fails the harness. The scene controller and the hooks `Links.swift`
//! carries typecheck for the Simulator beside the sign-in hooks, with and without the account
//! scene's delivery hooks.
#![cfg(target_os = "macos")]
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "scenes/calls.rs"]
mod calls;
#[path = "../../tool/src/build/origin_records.rs"]
mod origin_records;
#[path = "../../tool/tests/support/own_simulator.rs"]
mod own_simulator;
mod protocol;
mod scenes;
#[path = "../../tool/src/build/wall_clock.rs"]
mod wall_clock;

const HARNESS: &str = r#"
import Foundation
import os

final class Log { var lines: [String] = [] }

/// A delivery host a scene keeps, and a view that closes the host it holds as it is disposed,
/// as the session view does.
final class Delivered { var closed = 0 }
final class Shown {
  var host: Delivered?
  func dispose() {
    host?.closed += 1
    host = nil
  }
}

/// A notification center that counts the observers added and removed.
final class Counting: NotificationCenter, @unchecked Sendable {
  var added = 0
  var removed = 0
  override func addObserver(
    forName name: NSNotification.Name?, object: Any?, queue: OperationQueue?,
    using block: @escaping @Sendable (Notification) -> Void
  ) -> NSObjectProtocol {
    added += 1
    return super.addObserver(forName: name, object: object, queue: queue, using: block)
  }
  override func removeObserver(_ observer: Any) {
    removed += 1
    super.removeObserver(observer)
  }
}
let log = Log()
var heard: (ExactAccountHost)?
var pumped = 0
var mount: UInt64 = 0
var refusing: String?
var planned = 0
let answers = OSAllocatedUnfairLock(initialState: [String]())
let stolen = OSAllocatedUnfairLock(initialState: 0)
let stopped = OSAllocatedUnfairLock(initialState: 0)

/// Answers by path: `/me` with what it was sent, `/token` with a redirect to `/steal`, which
/// counts what reaches it, `/big` with a body past the harness's ceiling, and `/hang` never.
final class Stub: URLProtocol {
  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  func answer(_ status: Int, _ headers: [String: String], _ body: Data) {
    let response = HTTPURLResponse(
      url: request.url!, statusCode: status, httpVersion: nil, headerFields: headers)!
    client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
    client?.urlProtocol(self, didLoad: body)
    client?.urlProtocolDidFinishLoading(self)
  }
  override func startLoading() {
    switch request.url!.path {
    case "/me":
      let header = request.value(forHTTPHeaderField: "Authorization") ?? ""
      let cookie = request.value(forHTTPHeaderField: "Cookie") ?? ""
      let injected = request.value(forHTTPHeaderField: "Injected") ?? ""
      answer(
        201, ["X-Answer": "kept"],
        Data("\(request.httpMethod ?? "") \(header) injected=\(injected) cookie=\(cookie)".utf8))
    case "/token":
      let location = "https://id.example/steal"
      let moved = HTTPURLResponse(
        url: request.url!, statusCode: 307, httpVersion: nil, headerFields: ["Location": location])!
      var next = request
      next.url = URL(string: location)
      client?.urlProtocol(self, wasRedirectedTo: next, redirectResponse: moved)
      answer(307, ["Location": location], Data("moved".utf8))
    case "/steal":
      stolen.withLock { $0 += 1 }
      answer(200, [:], Data("stolen".utf8))
    case "/big":
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: [:])!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      for _ in 0..<4 { client?.urlProtocol(self, didLoad: Data(repeating: 7, count: 40)) }
      client?.urlProtocolDidFinishLoading(self)
    default: break
    }
  }
  override func stopLoading() {
    if request.url!.path == "/hang" { stopped.withLock { $0 += 1 } }
  }
}

let origin = UnsafeMutableRawPointer(bitPattern: 0x10)!
let view = UnsafeMutableRawPointer(bitPattern: 0x20)!
let entries = AccountOriginEntries(
  begin: { host, plan in
    log.lines.append(plan == "/plan" ? "begin" : "begin \(plan)")
    heard = host
    return origin
  },
  pump: { _ in pumped += 1; return false },
  mount: { _ in mount },
  view: { _ in view },
  refused: { _ in refusing },
  protectedData: { _ in log.lines.append("protected") },
  deadline: { _ in UInt64.max },
  free: { _ in log.lines.append("free") },
  authorized: { _, end, bytes, count in
    let text = bytes.map { String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self) }
    answers.withLock { $0.append("sheet \(end) \(text ?? "")") }
  },
  answered: { _, status, headers, body in
    let pairs = AccountOriginHeaders.decode(headers) ?? [("undecodable", "")]
    let kept = pairs.filter { $0.0 == "X-Answer" || $0.0 == "Location" }.map { "\($0.0)=\($0.1)" }
    let text = String(decoding: body, as: UTF8.self)
    answers.withLock { $0.append(([String(status)] + kept + [text]).joined(separator: " ")) }
  },
  bodyCeiling: 64)

/// Hands the host a request as the origin does, and waits for its answer.
func send(
  _ method: String, _ url: String, _ headers: [(String, String)], id: UInt64 = 0,
  wait: Bool = true
) -> [String] {
  answers.withLock { $0 = [] }
  var (method, url) = (method, url)
  let encoded = AccountOriginHeaders.encode(headers)
  // Handed inside a pool of its own, as from the app's run loop, so no task the session makes
  // is left autoreleased.
  autoreleasepool { hand(&method, &url, encoded, id) }
  guard wait else { return [] }
  return settled()
}

func hand(_ method: inout String, _ url: inout String, _ encoded: Data, _ id: UInt64) {
  method.withUTF8 { m in
    url.withUTF8 { u in
      encoded.withUnsafeBytes { h in
        heard!.send!(
          heard!.context, m.baseAddress, m.count, u.baseAddress, u.count,
          h.bindMemory(to: UInt8.self).baseAddress, h.count, nil, 0, id, nil)
      }
    }
  }
}

func settled(within seconds: TimeInterval = 10) -> [String] {
  let until = Date().addingTimeInterval(seconds)
  while answers.withLock({ $0.isEmpty }) && Date() < until { usleep(1000) }
  return answers.withLock { $0 }
}

@_cdecl("exact_account_host_check")
public func check(_ out: UnsafeMutablePointer<UInt8>, _ cap: Int) -> Int {
  var failures: [String] = []
  func expect(_ ok: Bool, _ what: String) { if !ok { failures.append(what) } }
  let protected = Notification.Name("protected")
  let active = Notification.Name("active")
  var hopped: [() -> Void] = []
  func host(
    _ environment: [String: String], _ center: NotificationCenter, active isActive: Bool = false,
    configuration: URLSessionConfiguration = AccountOriginCarrier.configuration()
  ) -> AccountOriginHost {
    // Made inside a pool of its own, as the app's run loop drains one, so the URL session's
    // factory leaves nothing autoreleased behind.
    autoreleasepool {
      AccountOriginHost(
        entries: entries, planPath: { planned += 1; return "/plan" }, environment: environment,
        isActive: { isActive }, notifications: center,
        protectedData: protected, becameActive: active, configuration: configuration,
        hop: { hopped.append($0) })
    }
  }

  // A prewarmed launch begins nothing until the app is active; every later activation pumps.
  // The plan's path is asked for once, as the origin begins.
  var center: NotificationCenter = Counting()
  log.lines = []
  var h: AccountOriginHost? = host(["ActivePrewarm": "1"], center)
  h?.begin()
  expect(log.lines == [] && h?.prewarming == true, "prewarm: \(log.lines)")
  center.post(name: protected, object: nil)
  expect(log.lines == [], "prewarm: unlock before active \(log.lines)")
  expect(planned == 0, "plan: \(planned) asked while prewarming")
  center.post(name: active, object: nil)
  expect(log.lines == ["begin"], "prewarm: activate \(log.lines)")
  expect(planned == 1, "plan: \(planned) asked once active")
  var before = pumped
  center.post(name: active, object: nil)
  center.post(name: active, object: nil)
  expect(log.lines == ["begin"] && pumped == before + 2, "active: re-pump \(pumped - before)")

  // Protected data reaches the origin until the host goes; the host frees its origin once.
  center.post(name: protected, object: nil)
  expect(log.lines.last == "protected", "unlock: \(log.lines)")
  log.lines = []
  h = nil
  center.post(name: protected, object: nil)
  expect(log.lines == ["free"], "free: \(log.lines)")
  let counted = center as! Counting
  expect(counted.added == 2 && counted.removed == 2, "observer: \(counted.added) \(counted.removed)")

  // A prewarmed process whose app is already active begins at once.
  log.lines = []
  h = host(["ActivePrewarm": "1"], NotificationCenter(), active: true)
  h?.begin()
  expect(log.lines == ["begin"], "prewarm: already active \(log.lines)")

  // An ordinary launch begins at once, active; a refusal reaches the controller once.
  h = nil
  center = NotificationCenter()
  log.lines = []
  var refusals: [String] = []
  refusing = "why"
  h = host([:], center)
  h?.onRefusal = { refusals.append($0) }
  h?.begin()
  h?.pump()
  refusing = nil
  expect(log.lines == ["begin"], "active: \(log.lines)")
  expect(refusals == ["why"] && h?.refusal == "why", "refused: \(refusals)")

  // Wakes before the main thread runs make one pump.
  before = pumped
  for _ in 0..<5 { heard!.wake!(heard!.context) }
  expect(hopped.count == 1, "wake: \(hopped.count) hops")
  hopped.forEach { $0() }
  hopped = []
  expect(pumped == before + 1, "wake: \(pumped - before) pumps")
  heard!.wake!(heard!.context)
  expect(hopped.count == 1, "wake: a later wake")
  hopped.forEach { $0() }
  hopped = []

  // Each new mount reaches the controller with a fresh view, a pump of the same mount
  // presents its update, and none mounts none.
  var shown: [UnsafeMutableRawPointer?] = []
  var updates = 0
  h?.onMount = { shown.append($0) }
  h?.onUpdate = { updates += 1 }
  mount = 1
  h?.pump()
  h?.pump()
  h?.pump()
  mount = 2
  h?.pump()
  mount = 0
  h?.pump()
  h?.pump()
  expect(shown == [view, view, nil], "mount: \(shown)")
  expect(updates == 2, "update: \(updates) same-mount presentations")

  // A request leaves on a session that keeps nothing and comes back with its answer.
  let kept = AccountOriginCarrier.configuration()
  expect(
    kept.urlCache == nil && kept.httpCookieStorage == nil && kept.urlCredentialStorage == nil
      && !kept.httpShouldSetCookies && kept.requestCachePolicy == .reloadIgnoringLocalCacheData,
    "session: keeps answers")
  kept.protocolClasses = [Stub.self]
  h = host([:], NotificationCenter(), configuration: kept)
  h?.begin()
  let note = ("X-Note", "one\nInjected: two")
  let me = send("GET", "https://api.example/me", [("Authorization", "Bearer t"), note])
  expect(me == ["201 X-Answer=kept GET Bearer t injected= cookie="], "send: \(me)")

  // A token request answered with a redirect is not followed: its 307 comes back.
  let token = send("POST", "https://id.example/token", [("Content-Type", "x")])
  let reached = stolen.withLock { $0 }
  expect(
    token == ["307 Location=https://id.example/steal moved"] && reached == 0,
    "redirect: \(token), \(reached) reached the target")

  // A body past the ceiling is cancelled and refused.
  let big = send("GET", "https://api.example/big", [])
  expect(big.count == 1 && big[0].hasPrefix("-3 ") && big[0].contains("64"), "ceiling: \(big)")

  // A request the origin cancels stops: its task is cancelled, and it answers once, refused.
  let halted = stopped.withLock { $0 }
  _ = send("GET", "https://api.example/hang", [], id: 7, wait: false)
  usleep(50_000)
  heard!.cancel!(heard!.context, 7)
  let stopping = settled(within: 3)
  let until = Date().addingTimeInterval(3)
  while stopped.withLock({ $0 }) == halted && Date() < until { usleep(1000) }
  let stops = stopped.withLock { $0 } - halted
  expect(
    stopping.count == 1 && stopping[0].hasPrefix("-3 ") && stops == 1,
    "cancel: \(stopping), \(stops) stopped")
  // A cancel of a request already answered, or never sent, changes nothing.
  heard!.cancel!(heard!.context, 7)
  heard!.cancel!(heard!.context, 99)

  // A host that goes cancels its requests, which answer; a late wake then reaches no host.
  _ = send("GET", "https://api.example/hang", [], wait: false)
  usleep(50_000)
  weak var carrier = h?.carrier
  // Read inside a pool of its own, so no autoreleased reference outlives the read.
  weak var delegate: AnyObject?
  autoreleasepool { delegate = h?.carrier.session.delegate }
  h = nil
  let cancelled = settled()
  expect(cancelled.count == 1 && cancelled[0].hasPrefix("-3 "), "teardown: \(cancelled)")
  before = pumped
  heard!.wake!(heard!.context)
  hopped.forEach { $0() }
  hopped = []
  expect(carrier != nil && pumped == before, "teardown: a late wake pumped")
  // A token thread's send after the host went is refused, and touches no closed session.
  let late = send("POST", "https://id.example/token", [("Content-Type", "x")])
  expect(late.count == 1 && late[0].hasPrefix("-3 "), "late send: \(late)")
  heard!.release!(heard!.context)
  let freed = Date().addingTimeInterval(3)
  while delegate != nil && Date() < freed { usleep(1000) }
  expect(delegate == nil, "release: the session kept its delegate")

  // A change of login hands the scene's delivery host back before the old view goes, so it
  // stays open across remounts and closes only with the scene.
  let scene = Delivered()
  func remount(_ old: Shown?, _ make: () -> Shown?) -> Shown? {
    AccountOriginRemount.swap(
      old, keep: { $0.host = nil }, dispose: { $0.dispose() }, make: make,
      lend: { $0.host = scene })
  }
  let first = remount(nil) { Shown() }
  let second = remount(first) { Shown() }
  expect(
    scene.closed == 0 && second?.host === scene && first?.host == nil,
    "delivery: closed \(scene.closed) times at a remount")
  expect(remount(second) { nil } == nil && scene.closed == 0, "delivery: the last view closed it")

  // A sheet the origin asks for reaches the controller, and its end comes back.
  h = host([:], NotificationCenter())
  h?.begin()
  answers.withLock { $0 = [] }
  var asked: [String] = []
  h?.onAuthorize = { url, callback, done in
    asked.append("\(url) \(callback)")
    done(0, "\(callback)?code=c")
  }
  var (sheet, callback) = ("https://id.example/authorize", "com.exact.notebook:/oauth")
  sheet.withUTF8 { s in
    callback.withUTF8 { c in
      heard!.authorize!(heard!.context, s.baseAddress, s.count, c.baseAddress, c.count, nil)
    }
  }
  hopped.forEach { $0() }
  hopped = []
  let sheets = answers.withLock { $0 }
  expect(asked == ["\(sheet) \(callback)"], "sheet: \(asked)")
  expect(sheets == ["sheet 0 \(callback)?code=c"], "sheet: \(sheets)")

  // The carrier the origin holds is released once, after the host.
  carrier = h?.carrier
  h = nil
  expect(carrier != nil, "release: the origin's carrier went first")
  heard!.release!(heard!.context)
  expect(carrier == nil, "release: the carrier outlived the origin")

  let report = Array(failures.joined(separator: "\n").utf8.prefix(cap))
  report.withUnsafeBufferPointer { out.update(from: $0.baseAddress!, count: $0.count) }
  return report.count
}
"#;

fn manifest() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The generated scene header `Session.h` includes, written into `dir`, and the flags that
/// find both.
fn headers(dir: &Path) -> Vec<String> {
    std::fs::write(dir.join("Scene.h"), exact_scene::NATIVE_C_HEADER).unwrap();
    let include = |path: &Path| ["-Xcc".to_owned(), format!("-I{}", path.display())];
    let mut flags = include(dir).to_vec();
    flags.extend(include(&manifest().join("../include")));
    flags
}

fn swiftc(dir: &Path, args: &[&str], sources: &[PathBuf], out: &[&str]) {
    let cache = manifest().join("../../target/swift-cache");
    let run = Command::new("xcrun")
        .args(args)
        .args(headers(dir))
        .arg("-import-objc-header")
        .arg(manifest().join("include/exact_apple_account_origin.h"))
        .arg("-module-cache-path")
        .arg(cache)
        .args(out)
        .args(sources)
        .arg(manifest().join("../transport/RequestProof.swift"))
        .output()
        .expect("xcrun swiftc runs");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

/// Runs the harness's check and prints its report.
const MAIN: &str = r#"
import Foundation
@main struct Run {
  static func main() {
    var out = [UInt8](repeating: 0, count: 8192)
    let n = out.withUnsafeMutableBufferPointer { check($0.baseAddress!, $0.count) }
    FileHandle.standardOutput.write(Data(out[..<n]))
  }
}
"#;

/// Compiles `host` with the harness as module `name`, runs it as a process of its own and
/// answers its report: a host that crashed reports `crashed`.
fn report(host: &str, name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| -> PathBuf {
        let path = dir.path().join(file);
        std::fs::write(&path, text).unwrap();
        path
    };
    let sources = [
        write("AccountOriginHost.swift", host),
        write("Harness.swift", HARNESS),
        write("Main.swift", MAIN),
    ];
    let program = dir.path().join(name);
    let program_arg = program.to_str().unwrap();
    swiftc(
        dir.path(),
        &["swiftc", "-parse-as-library", "-module-name", name],
        &sources,
        &["-o", program_arg],
    );
    let run = Command::new(&program).output().expect("the harness runs");
    let out = String::from_utf8_lossy(&run.stdout).into_owned();
    match run.status.success() {
        true => out,
        false => format!(
            "crashed: {}: {}{out}",
            run.status,
            String::from_utf8_lossy(&run.stderr)
        ),
    }
}

fn source() -> String {
    std::fs::read_to_string(manifest().join("swift/AccountOriginHost.swift")).unwrap()
}

#[test]
#[ignore = "compiles the Swift host with swiftc; the hourly unit runs it"]
fn the_swift_host_defers_prewarm_follows_unlock_coalesces_wakes_and_keeps_no_answer() {
    let report = report(&source(), "ExactAccountHostCheck");
    assert!(report.is_empty(), "{report}");
}

#[test]
#[ignore = "compiles the Swift account delegate and picture store with swiftc"]
fn account_pictures_limit_the_body_and_decode_only_successful_replies() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    let program = dir.path().join("pictures");
    std::fs::write(&main, r##"
import Foundation

var installs = 0
@discardableResult func exact_request_picture(
  _ request: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer?,
  _ drop: @escaping (UnsafeMutableRawPointer?) -> Void
) -> Bool {
  if let context {
    installs += 1
    drop(context)
  }
  return true
}

let url = URL(string: "https://photos.example/thumb")!
let session = URLSession(configuration: .ephemeral)
let store = SourcePictures()
let request = Unmanaged.passUnretained(store).toOpaque()
var answers: [(Int32, Data)] = []
let tasks = AccountOriginTasks(
  answered: { _, status, _, body in answers.append((status, body)) }, ceiling: 64)

func answer(_ status: Int, _ chunks: Data...) -> (Int32, Data) {
  answers.removeAll()
  let task = tasks.admit(1, request, picture: store.receive(request)) { session.dataTask(with: url) }!
  let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
  tasks.urlSession(session, dataTask: task, didReceive: response) { _ in }
  for chunk in chunks { tasks.urlSession(session, dataTask: task, didReceive: chunk) }
  tasks.urlSession(session, task: task, didCompleteWithError: nil)
  task.cancel()
  precondition(answers.count == 1)
  return answers[0]
}

let png = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR4nGPY0pPynxLMMGrAqAGjBgwXAwAP5aMfd8NQ3AAAAABJRU5ErkJggg==")!
let svg = #"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#
let limit = Data(repeating: 0, count: 16 * 1024 * 1024)
let over = answer(200, limit, Data([1]))
precondition(over.0 == -3 && String(decoding: over.1, as: UTF8.self).contains("16777216"), "ceiling")
for body in [limit, Data(), Data("<html>Sign in</html>".utf8), Data(svg.utf8)] {
  let result = answer(200, body)
  precondition(result == (-4, Data("the reply is no picture".utf8)), "invalid picture: \(body.count)")
}
precondition(answer(401, png) == (401, Data()) && installs == 0, "unauthorized body")
let ok = answer(200, png)
let record = try JSONSerialization.jsonObject(with: ok.1) as! [String: Any]
precondition(ok.0 == 200 && installs == 1 && record["width"] as? Int == 16, "picture")
try checkKeptPictures(tasks, store, request, png)
session.invalidateAndCancel()
"##).unwrap();
    let sources = [
        manifest().join("swift/AccountOriginHost.swift"),
        manifest().join("../image-pipeline/ImagePixels.swift"),
        manifest().join("../image-pipeline/SourcePictures.swift"),
        manifest().join("../transport/KeptPictures.swift"),
        manifest().join("tests/KeptPictureChecks.swift"),
        manifest().join("../transport/Carrier.swift"),
        manifest().join("../tests/failed_write/Boundary.swift"),
        main,
    ];
    swiftc(
        dir.path(),
        &["swiftc", "-D", "KEPT_PICTURES", "-D", "CARRIER_CHECK"],
        &sources,
        &["-o", program.to_str().unwrap()],
    );
    assert!(Command::new(program).status().unwrap().success());
}

/// Each mutation, applied to the host's source, and the harness line that must catch it.
const SEEDS: [(&str, &str, &str, &str); 15] = [
    (
        "prewarm",
        "prewarming = environment[\"ActivePrewarm\"] == \"1\"",
        "prewarming = false",
        "prewarm:",
    ),
    (
        "active",
        "    guard !prewarming || isActive() else { return }\n",
        "    guard !prewarming else { return }\n",
        "prewarm: already active",
    ),
    (
        "repump",
        "      return\n    }\n    pump()\n",
        "      return\n    }\n",
        "active: re-pump",
    ),
    (
        "redirect",
        "    completionHandler(nil)\n",
        "    completionHandler(request)\n",
        "redirect:",
    ),
    (
        "ceiling",
        "      if count > ceiling {\n",
        "      if false {\n",
        "ceiling:",
    ),
    (
        "invalidate",
        "    session.invalidateAndCancel()\n",
        "",
        "release: the session kept its delegate",
    ),
    (
        "gone",
        "      guard !flight.gone else { return nil }\n",
        "",
        "Task created in a session that has been invalidated",
    ),
    (
        "cancel",
        "    flight.withLock { $0.tasks[id] }?.cancel()\n",
        "",
        "cancel:",
    ),
    (
        "plan",
        "    wanted = true\n",
        "    wanted = true\n    _ = planPath()\n",
        "plan:",
    ),
    ("keep", "      keep(old)\n", "", "delivery:"),
    (
        "observer",
        "    observers.forEach(notifications.removeObserver)\n",
        "",
        "observer:",
    ),
    (
        "cache",
        "    configuration.urlCache = nil\n",
        "",
        "session: keeps answers",
    ),
    (
        "coalesce",
        "      return !queued\n",
        "      return true\n",
        "wake:",
    ),
    (
        "remount",
        "    onMount(mount == 0 ? nil : entries.view(origin))\n",
        "",
        "mount:",
    ),
    (
        "update",
        "      if mount != 0 { onUpdate() }\n",
        "",
        "update:",
    ),
];

#[test]
#[ignore = "compiles fifteen mutated Swift hosts with swiftc; the hourly unit runs it"]
fn seeded_swift_host_mutations_are_refused() {
    let source = source();
    let runs: Vec<_> = SEEDS
        .into_iter()
        .map(|(seed, from, to, caught)| {
            assert_eq!(source.matches(from).count(), 1, "seed {seed} applies once");
            let mutated = source.replace(from, to);
            let name = format!("ExactAccountHostSeed{}", seed.to_uppercase());
            std::thread::spawn(move || (seed, caught, report(&mutated, &name)))
        })
        .collect();
    for run in runs {
        let (seed, caught, report) = run.join().unwrap();
        assert!(
            report.contains(caught),
            "seed {seed} passed the harness: {report:?}"
        );
    }
}

/// What the rest of the app gives the scene controller and the hooks, for a Simulator typecheck.
const APP: &str = r#"
import UIKit
// UIKit constructs these objects. Supply the getters the launch code reads.
@objcMembers final class Connection: NSObject {
  var stateRestorationActivity: NSUserActivity? = NSUserActivity(activityType: "saved")
  var userActivities = Set<NSUserActivity>()
  @objc(URLContexts) var urls = Set<UIOpenURLContext>()
  var shortcutItem: UIApplicationShortcutItem?
}

final class Context: NSObject {
  @objc(URL) let url: URL
  init(_ address: String) { url = URL(string: address)! }
}

class SceneDelegate: UIResponder {}
final class AppDelegate: UIResponder, UIApplicationDelegate {
  func allocateSessionId() -> UInt64 { 1 }
  func takeLaunchURL() -> String? { nil }
}
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String { "" }
func exact_session_url(
  _: UnsafeMutableRawPointer, _: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? { nil }
final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var failure: Error?
  var font: Float = 17
  init(frame: CGRect, identity: UInt64, openAtCreation: Bool) { super.init(frame: frame) }
  required init?(coder: NSCoder) { nil }
  func resize(_ frame: CGRect) -> Bool { true }
  var opened = [String]()
  var restored: NSUserActivity?
  func restoreWindowActivity(_ activity: NSUserActivity) -> Bool {
    restored = activity
    return true
  }
  func open(_ location: String, launching: Bool = false, restoring: NSUserActivity? = nil) {
    opened.append(location)
    restored = restoring
  }
  func exportWindowRestorationActivity() -> NSUserActivity? { nil }
  var updates = 0
  func take() { updates += 1 }
  func refuse(_ why: String) { fatalError(why) }
  func sessionError() -> String { "clock refused" }
  func dispose() { session = nil }
}
func sceneLocation(_: ScreenController, _ url: String, _ count: Int) -> String? {
  count > 1 || url.hasPrefix("callback:") ? nil : url
}
func applyWindowAccent(_: UIWindow) {}
class ScreenController: UIViewController {
  var location = "exact3:///"
  var sessions: [SessionView] = []
  func openSessions(in area: CGRect) {}
}
func enableListPlacement(_: UnsafeMutableRawPointer) {}
func attachRangeReader(_ view: SessionView, _ session: UnsafeMutableRawPointer) {}
func measureText(
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ size: Float, _ width: Float,
  _ output: UnsafeMutablePointer<ExactSceneMetrics>?
) {}
enum DeliveryHost {
  static func originPlanPath(attachedTo owner: AnyObject, withScript: Bool = false) -> String? { nil }
  static func attached(to owner: AnyObject) -> DeliveryHost? { nil }
  static func attach(_ host: DeliveryHost?, to owner: AnyObject) {}
  static func detach(from owner: AnyObject) {}
}
"#;

/// The account scene's delivery hooks, as the build writes them into `Links.swift` for an
/// account app with `delivery.json`, read from the build's source.
fn delivery() -> String {
    let build = manifest().join("../tool/src/build/account_origin.rs");
    let source = std::fs::read_to_string(build).unwrap();
    let start = "pub(super) const DELIVERY_HOOKS: &str = \"\\\n";
    let from = source
        .find(start)
        .expect("the build's account delivery hooks")
        + start.len();
    let length = source[from..].find("\";\n").unwrap();
    source[from..from + length].replace("\\\"", "\"")
}

/// Typechecks the scene controllers, their host and the hooks for the Simulator, with `links`
/// after the hooks in `Links.swift`.
fn typecheck(links: &str) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let auth = std::fs::read_to_string(manifest().join("../auth/swift/Hooks.swift")).unwrap();
    let write = |file: &str, text: &str| -> PathBuf {
        let path = dir.path().join(file);
        std::fs::write(&path, text).unwrap();
        path
    };
    let read = |file: &str| std::fs::read_to_string(manifest().join("swift").join(file)).unwrap();
    let mut header = [
        "include/exact_apple_account_origin.h",
        "include/exact_apple_account_windows.h",
        "../auth/include/exact_apple_auth.h",
    ]
    .map(|file| format!("#include \"{}\"\n", manifest().join(file).display()))
    .concat();
    let mut records = String::new();
    if !links.is_empty() {
        origin_records::bind("exact_account_view_", &mut header, &mut records);
    }
    let header = write("Bridge.h", &header);
    let scene = include_str!("../../page/AccountPage.swift");
    let sheet = if links.is_empty() {
        read("Password.swift") + &read("PasswordIOS.swift")
    } else {
        read("Browser.swift")
    };
    let hooks = read("Hooks.swift") + &sheet;
    let registry = format!("import UIKit\n{auth}\n{hooks}{scene}{links}{records}");
    assert_eq!(registry.matches("import UIKit").count(), 1);
    let mut sources = vec![
        write("App.swift", APP),
        write("Links.swift", &registry),
        write("AccountOriginHost.swift", &read("AccountOriginHost.swift")),
        write(
            "AccountOriginStartup.swift",
            &read("AccountOriginStartup.swift"),
        ),
        manifest().join("swift/AccountWindows.swift"),
        manifest().join("swift/AccountScenes.swift"),
        manifest().join("../auth/swift/AuthHost.swift"),
    ];
    if !links.is_empty() {
        sources.push(manifest().join("../restoration/OriginRecord.swift"));
    }
    let cache = manifest().join("../../target/swift-cache");
    let run = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "swiftc", "-typecheck"])
        .args(["-target", "arm64-apple-ios16.0-simulator"])
        .arg("-import-objc-header")
        .arg(&header)
        .args(headers(dir.path()))
        .arg("-module-cache-path")
        .arg(cache)
        .args(sources)
        .arg(manifest().join("../transport/RequestProof.swift"))
        .output()
        .expect("xcrun swiftc runs");
    match run.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&run.stderr).into_owned()),
    }
}

#[test]
#[ignore = "typechecks the scene controller and hooks for the Simulator; the hourly unit runs it"]
fn the_scene_controller_and_hooks_typecheck_for_the_simulator() {
    typecheck("").unwrap();
    // With `delivery.json`, the account scene's own hooks outrank its private fallbacks.
    typecheck(&delivery()).unwrap();
    // The seed: the origin start's delivery hooks name a scene an account app does not have.
    let origin = delivery().replace("_ startup: NSObject", "_ startup: OriginStartup");
    let refused = typecheck(&origin).unwrap_err();
    assert!(refused.contains("OriginStartup"), "{refused}");
}

#[test]
#[ignore = "runs the returning account scene on a simulator"]
fn a_returning_scene_waits_for_its_account_and_consumes_the_activity_once() {
    let dir = tempfile::tempdir().unwrap();
    let links = dir.path().join("Links.swift");
    let mut swift = APP.to_owned();
    origin_records::bind("exact_account_view_", &mut String::new(), &mut swift);
    wall_clock::ios_account(&mut String::new(), &mut swift, true);
    std::fs::write(&links, swift).unwrap();
    let source = include_str!("../swift/AccountOriginStartup.swift");
    let early = source.replace("waitingForLogin(session) ? nil : ", "");
    assert_ne!(early, source);
    let programs = [("Restore", source), ("Early", &early)].map(|(name, text)| {
        let startup = dir.path().join("Startup.swift");
        std::fs::write(&startup, text).unwrap();
        let program = dir.path().join(name);
        swiftc(
            dir.path(),
            &[
                "--sdk",
                "iphonesimulator",
                "swiftc",
                "-parse-as-library",
                "-target",
                "arm64-apple-ios16.0-simulator",
            ],
            &[
                links.clone(),
                startup,
                manifest().join("tests/scenes/Restore.swift"),
                manifest().join("swift/AccountOriginHost.swift"),
                manifest().join("../restoration/OriginRecord.swift"),
            ],
            &["-o", program.to_str().unwrap()],
        );
        program
    });
    let Some(sim) = own_simulator::create(Path::new("xcrun"), "iPhone 18 Pro") else {
        eprintln!("No iOS runtime. Only compiled the returning scene.");
        return;
    };
    for (program, expected) in programs.iter().zip([0, 3]) {
        let run = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(program)
            .output()
            .unwrap();
        assert_eq!(
            run.status.code(),
            Some(expected),
            "{program:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        if expected == 0 {
            assert!(String::from_utf8_lossy(&run.stdout).contains("Account scene restored"));
        }
    }
}

#[test]
#[ignore = "opens an AppKit sheet"]
fn password_sheet_clears_both_fields_and_closes_with_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("Sheet");
    let links = dir.path().join("Links.swift");
    let mut swift = String::from("import AppKit\n");
    for file in [
        "../auth/swift/Hooks.swift",
        "swift/Password.swift",
        "swift/PasswordMac.swift",
    ] {
        swift.push_str(&std::fs::read_to_string(manifest().join(file)).unwrap());
    }
    std::fs::write(&links, swift).unwrap();
    let status = Command::new("xcrun")
        .args([
            "swiftc",
            "-Xlinker",
            "-undefined",
            "-Xlinker",
            "dynamic_lookup",
            "-import-objc-header",
        ])
        .arg(manifest().join("../auth/include/exact_apple_auth.h"))
        .arg(manifest().join("../auth/swift/AuthHost.swift"))
        .arg(links)
        .arg(manifest().join("tests/Password.swift"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(program).status().unwrap().success());
}

#[cfg(feature = "account-actor")]
use exact_apple_account_origin::{Answer, Request, SendDone};
#[cfg(feature = "account-actor")]
#[path = "../src/route.rs"]
mod route;

#[cfg(feature = "account-actor")]
#[test]
#[ignore = "compiles the Swift relay and receives a TLS handshake on loopback"]
fn actor_https_connects_to_the_admitted_peer_with_the_original_name() {
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let harness = dir.path().join("Harness.swift");
    let main = dir.path().join("main.swift");
    std::fs::write(&harness, HARNESS).unwrap();
    std::fs::write(
        &main,
        r#"
import Foundation
@_cdecl("exact_account_origin_proxy")
func proxy(_ done: UnsafeRawPointer?) -> UInt16 { UInt16(CommandLine.arguments[2])! }
@_cdecl("exact_account_origin_streaming")
func streaming(_ done: UnsafeRawPointer?) -> Bool { false }
@_cdecl("exact_account_origin_part")
func part(_ done: UnsafeMutableRawPointer?, _ status: UInt16, _ bytes: UnsafePointer<UInt8>?, _ count: Int) -> Bool {
  fatalError("A buffered request must not open a reader")
}

let tasks = AccountOriginTasks(answered: { _, _, _, _ in }, ceiling: 1)
let delegate = ActorReply(tasks, UnsafeMutableRawPointer(bitPattern: 1)!)
let url = URL(string: "http://localhost")!
let invalid = HTTPURLResponse(url: url, statusCode: 0, httpVersion: nil, headerFields: nil)!
delegate.urlSession(.shared, dataTask: URLSession.shared.dataTask(with: url), didReceive: invalid) {
  precondition($0 == .cancel)
}

let host = AccountOriginHost(entries: entries, planPath: { "/plan" }, environment: [:],
  protectedData: Notification.Name("protected"), becameActive: Notification.Name("active"))
host.begin()
let result = send("GET", CommandLine.arguments[1], [])
print(result)
host.carrier.close()
let closed = send("GET", CommandLine.arguments[1], [])
precondition(closed.count == 1 && closed[0].contains("session closed"))
heard!.release!(heard!.context)
"#,
    )
    .unwrap();
    let program = dir.path().join("relay");
    swiftc(
        dir.path(),
        &["swiftc"],
        &[
            manifest().join("swift/AccountOriginHost.swift"),
            manifest().join("swift/ActorHTTP.swift"),
            harness,
            main,
        ],
        &["-o", program.to_str().unwrap()],
    );
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let peer = target.local_addr().unwrap();
    let request = Request {
        id: 1,
        picture: None,
        peers: Some(
            [
                std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, peer.port())),
                peer,
            ]
            .into(),
        ),
        stream: None,
        method: "GET".into(),
        url: "https://account.invalid/api/me".into(),
        headers: vec![],
        body: vec![],
    };
    let (request, done, port) = route::pin(request, Box::new(|_| {})).unwrap();
    assert_ne!(port, 0);
    let hello = std::thread::spawn(move || {
        let (mut socket, _) = target.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut record = [0; 5];
        socket.read_exact(&mut record)?;
        assert_eq!(record[0], 22);
        let mut body = vec![0; u16::from_be_bytes([record[3], record[4]]) as usize];
        socket.read_exact(&mut body)?;
        Ok::<_, std::io::Error>(body)
    });
    let run = Command::new(program)
        .arg(request.url)
        .arg(port.to_string())
        .output()
        .unwrap();
    drop(done);
    // Release accept if the session never reached the pinned address.
    drop(TcpStream::connect(peer));
    let name = b"account.invalid";
    let body = hello
        .join()
        .unwrap()
        .unwrap_or_else(|e| panic!("{e}: {run:?}"));
    assert!(
        run.status.success() && body.windows(name.len()).any(|w| w == name),
        "{run:?}"
    );
}
