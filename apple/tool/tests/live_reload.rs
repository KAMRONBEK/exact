use exact_apple_tool::root;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

struct ServerState {
    current_revision: String,
    unexpected: Vec<String>,
}

fn start_mock_dev_server() -> (u16, Arc<Mutex<ServerState>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(ServerState {
        current_revision: "rev-1".into(),
        unexpected: vec![],
    }));
    let shared = Arc::clone(&state);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.is_empty() {
                continue;
            }
            loop {
                let mut hdr = String::new();
                if reader.read_line(&mut hdr).is_err() || hdr.trim().is_empty() {
                    break;
                }
            }
            let target = line.split_whitespace().nth(1).unwrap_or("/");
            let path = target.split('?').next().unwrap_or("/");
            let rev = shared.lock().unwrap().current_revision.clone();
            let (status, content_type, body): (u16, &str, Vec<u8>) = match path {
                "/__exact_dev/ios/version" => (200, "text/plain", rev.into_bytes()),
                "/__exact_dev/ios/rev-1/manifest.json" => (
                    200,
                    "application/json",
                    br#"{"revision":"rev-1","plan":"/__exact_dev/ios/rev-1/ios.plan","sites":"/__exact_dev/ios/rev-1/ios.sites","ibc":"/__exact_dev/ios/rev-1/ios.ibc"}"#.to_vec(),
                ),
                "/__exact_dev/ios/rev-1/ios.sites" => (200, "application/octet-stream", b"XST\x01-sites-1".to_vec()),
                "/__exact_dev/ios/rev-1/ios.plan" => (200, "application/octet-stream", b"EXPL-plan-1".to_vec()),
                "/__exact_dev/ios/rev-1/ios.ibc" => (200, "application/octet-stream", b"IBC0-code-1".to_vec()),
                // Revision 2 serves manifest + plan 200 but drops bytecode with 404.
                "/__exact_dev/ios/rev-2/manifest.json" => (
                    200,
                    "application/json",
                    br#"{"revision":"rev-2","plan":"/__exact_dev/ios/rev-2/ios.plan","sites":"/__exact_dev/ios/rev-2/ios.sites","ibc":"/__exact_dev/ios/rev-2/ios.ibc"}"#.to_vec(),
                ),
                "/__exact_dev/ios/rev-2/ios.sites" => (200, "application/octet-stream", b"XST\x01-sites-2".to_vec()),
                "/__exact_dev/ios/rev-2/ios.plan" => (200, "application/octet-stream", b"EXPL-plan-2".to_vec()),
                "/__exact_dev/ios/rev-2/ios.ibc" => (404, "text/plain", b"Not Found".to_vec()),
                // Revision 3 delivers a complete paired plan + bytecode.
                "/__exact_dev/ios/rev-3/manifest.json" => (
                    200,
                    "application/json",
                    br#"{"revision":"rev-3","plan":"/__exact_dev/ios/rev-3/ios.plan","sites":"/__exact_dev/ios/rev-3/ios.sites","ibc":"/__exact_dev/ios/rev-3/ios.ibc"}"#.to_vec(),
                ),
                "/__exact_dev/ios/rev-3/ios.sites" => (200, "application/octet-stream", b"XST\x01-sites-3".to_vec()),
                "/__exact_dev/ios/rev-3/ios.plan" => (200, "application/octet-stream", b"EXPL-plan-3".to_vec()),
                "/__exact_dev/ios/rev-3/ios.ibc" => (200, "application/octet-stream", b"IBC0-code-3".to_vec()),
                "/__test/set/rev-2" => {
                    shared.lock().unwrap().current_revision = "rev-2".into();
                    (200, "text/plain", b"ok".to_vec())
                }
                "/__test/set/rev-3" => {
                    shared.lock().unwrap().current_revision = "rev-3".into();
                    (200, "text/plain", b"ok".to_vec())
                }
                _ => {
                    shared.lock().unwrap().unexpected.push(target.to_string());
                    (404, "text/plain", b"Not Found".to_vec())
                }
            };
            let mut out = stream;
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let _ = write!(
                out,
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = out.write_all(&body);
        }
    });
    (port, state)
}

/// Check the revision, page and transport after a refused replacement.
#[cfg(target_os = "macos")]
fn check_replacement(device: &exact_apple_tool::simulator::Simulator) {
    check_reload(device, false);
}

#[cfg(target_os = "macos")]
fn check_reload(device: &exact_apple_tool::simulator::Simulator, linked: bool) {
    let (port, state) = start_mock_dev_server();
    let dir = tempfile::tempdir().unwrap();
    let harness = dir.path().join("Harness.swift");
    std::fs::write(
        &harness,
        format!(
            r#"import Foundation
import UIKit

#if LINKED_LIVE
import CryptoKit
let approval = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
let status = approval.appendingPathExtension("status")
func reported(_ applied: String, _ refused: String? = nil) -> Bool {{
  guard let bytes = try? Data(contentsOf: status),
    let reply = try? JSONSerialization.jsonObject(with: bytes) as? [String: Any]
  else {{ return false }}
  return reply["applied"] as? String == applied && reply["refused"] as? String == refused
}}
func exact_session_url(_ session: UnsafeMutableRawPointer, _ output: Int) -> String {{ "/detail?q=1" }}
func stringBytes(_ fetch: (Int) -> String) -> String {{ fetch(0) }}
func approve(_ number: Int, mismatch: String = "") {{
  func hash(_ field: String, _ prefix: String) -> String {{
    let bytes = Data((prefix + String(number)).utf8)
    return field == mismatch ? "" : SHA256.hash(data: bytes).map {{ String(format: "%02x", $0) }}.joined()
  }}
  let fields = ["origin": "http://127.0.0.1:{port}", "plan": hash("plan", "EXPL-plan-"),
                "sites": hash("sites", "XST\u{{1}}-sites-"), "ibc": hash("ibc", "IBC0-code-")]
  try! JSONEncoder().encode(fields).write(to: approval, options: .atomic)
}}
#endif
func argument(_ name: String) -> String? {{
  #if LINKED_LIVE
  if name == "--live-revision" {{ return approval.path }}
  #endif
  return name == "--host-socket" ? "driver" : nil
}}

final class PollDelegate: NSObject, URLSessionDelegate {{
  let invalidation = AsyncStream<Void>.makeStream()
  func urlSession(_ session: URLSession, didBecomeInvalidWithError error: Error?) {{
    invalidation.continuation.finish()
  }}
}}

func exact_live_scroll_pairs(
  _ old: UnsafeMutableRawPointer, _ new: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer,
  _ visit: (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void
) {{
  visit(context, 7, 9)
  visit(context, 8, 10)
}}
func scrollsLeft(_ host: SessionView, _ id: UInt32) -> Bool {{ id == 8 || id == 10 }}

final class SessionView: UIView {{
  var views: [UInt32: UIView] = [:]
  var reportedOffset: CGPoint?
  func flushReports() {{ reportedOffset = (views[9] as? UIScrollView)?.contentOffset }}
  var session = UnsafeMutableRawPointer(bitPattern: 1)
  struct Refusal {{ let text: String? }}
  var failure: Refusal?
  var disposed = false
  var refusesOpen = false
  var interactiveLocation = ""
  var transport = NSObject()
  func openInteractive(_ path: String, staging: Bool = false) {{
    if staging {{ removeFromSuperview() }}
    for id: UInt32 in [7, 9, 10] {{
      let scroll = UIScrollView(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
      scroll.contentInsetAdjustmentBehavior = .never
      scroll.contentInset = UIEdgeInsets(top: 12, left: 8, bottom: 0, right: 0)
      scroll.contentSize = CGSize(width: 500, height: 300)
      scroll.contentOffset = CGPoint(x: -8, y: -12)
      views[id] = scroll
      if id == 10 {{ scroll.frame.size.height = 300 }}
      else {{ addSubview(scroll) }}
    }}
    if refusesOpen {{ failure = Refusal(text: "open refused") }}
    else {{ interactiveLocation = path }}
  }}
  func open(_ path: String, launching: Bool, staging: Bool = false) {{
    precondition(!launching, "replayed a cold launch during reload")
    precondition(superview != nil, "viewport measured offscreen")
    precondition(staging, "replacement presented before retirement")
    openInteractive(path, staging: staging)
  }}
  func dispose() {{ disposed = true }}
}}

class ScreenController: UIViewController {{
  var sessions: [SessionView] = []
  let location = "/"
  var launches = 0
  var refuse = true
  var candidate: SessionView?
  var launchTransports: [NSObject] = []

  override func viewDidLayoutSubviews() {{
    guard sessions.isEmpty, !view.bounds.isEmpty else {{ return }}
    launches += 1
    mountSessions(0..<1, location: location) {{ _ in view.bounds }}
    sessions.first?.openInteractive(location)
  }}

  func mountSessions(_ indices: Range<Int>, location: String, launch: Bool = true, frame: (Int) -> CGRect) {{
    for i in indices {{
      let next = SessionView(frame: frame(i))
      next.transport = launchTransports.removeLast()
      next.refusesOpen = refuse
      sessions.append(next)
      view.addSubview(next)
      #if LINKED_LIVE
      if launch {{ next.open(location, launching: true) }}
      #endif
      candidate = next
    }}
  }}
}}

@MainActor func prepareAppTransport(_ screen: ScreenController, restartingAt: String) {{
  screen.launchTransports = [NSObject()]
}}

@main
struct LiveReloadCheck {{
  @MainActor static func main() async {{
    let base = URL(string: "http://127.0.0.1:{port}")!
    let delegate = PollDelegate()
    let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
    let reloader = LiveDevReloader(session: session)
    for bad in ["../other", "a/b", "rev?query", "rev#fragment", "a%2fb"] {{
      _ = await reloader.fetchCompleteRevision(base: base, expectedRevision: bad)
    }}
    var commits: [LiveDevRevision] = []

    #if LINKED_LIVE
    defer {{
      try? FileManager.default.removeItem(at: approval)
      try? FileManager.default.removeItem(at: status)
    }}
    precondition(LiveDevReloader.serverBaseURL() == nil)
    approve(1)
    #endif
    // 1. Complete revision 1 commits both plan and bytecode.
    let ok1 = await reloader.pollOnce(base: base) {{ rev in
      commits.append(rev)
      return true
    }}
    precondition(ok1, "rev-1 should commit")
    precondition(commits.count == 1, "expected 1 commit after rev-1")
    precondition(reloader.currentRevision?.id == "rev-1")
    precondition(reloader.currentRevision?.plan == Data("EXPL-plan-1".utf8))
    precondition(reloader.currentRevision?.ibc == Data("IBC0-code-1".utf8))

    // 2. Switch server to rev-2 (plan 200, ibc 404). Must refuse and keep rev-1 intact.
    _ = try! await URLSession.shared.data(from: URL(string: "http://127.0.0.1:{port}/__test/set/rev-2")!)
    let ok2 = await reloader.pollOnce(base: base) {{ rev in
      commits.append(rev)
      return true
    }}
    precondition(!ok2, "rev-2 with missing ibc must be refused")
    precondition(commits.count == 1, "rev-2 must not invoke reload")
    precondition(reloader.currentRevision?.id == "rev-1", "rev-1 must stay active")
    precondition(reloader.currentRevision?.plan == Data("EXPL-plan-1".utf8))
    precondition(reloader.currentRevision?.ibc == Data("IBC0-code-1".utf8))

    #if LINKED_LIVE
    precondition(reported("rev-1", "rev-2"), "missing report of incomplete revision")
    #endif
    // 3. Switch server to rev-3 (complete pair). Must recover and commit rev-3.
    _ = try! await URLSession.shared.data(from: URL(string: "http://127.0.0.1:{port}/__test/set/rev-3")!)
    let screen = ScreenController()
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.addSubview(screen.view)
    defer {{ screen.view.removeFromSuperview() }}
    var failures: [String] = []
    func check(_ ok: Bool, _ message: String) {{
      if !ok {{ failures.append(message) }}
    }}
    precondition(LiveDevReloader.serverBaseURL() != nil, "missing stamped origin")
    startLiveDevReloader(screen)
    check(LiveDevReloader.attached(to: screen) == nil, "socket session started polling")
    stopLiveDevReloader(screen)

    let old = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 500))
    old.interactiveLocation = "/detail?q=1"
    let source = UIScrollView(frame: old.bounds)
    source.contentSize = CGSize(width: 800, height: 2400)
    source.contentInset.top = 20
    source.contentOffset = CGPoint(x: 90, y: 720)
    old.views[7] = source
    let rtl = UIScrollView(frame: old.bounds)
    rtl.contentSize = CGSize(width: 800, height: 900)
    rtl.contentInset.right = 20
    rtl.contentOffset = CGPoint(x: 450, y: 180)
    old.views[8] = rtl
    let transport = old.transport
    screen.sessions = [old]
    screen.view.addSubview(old)
    screen.view.bounds = .zero
    check(screen.reloadLiveDevSessions() != nil, "opened without a viewport")
    check(screen.launchTransports.isEmpty, "left a launch transport on the screen")
    screen.view.frame = old.frame
    #if LINKED_LIVE
    for field in ["plan", "sites", "ibc"] {{
      approve(3, mismatch: field)
      let loaded = await reloader.pollOnce(base: base) {{ _ in fatalError("accepted wrong " + field) }}
      precondition(!loaded && reloader.currentRevision?.id == "rev-1")
    }}
    approve(3)
    #endif
    let refused = await reloader.pollOnce(base: base) {{ _ in
      let refusal = screen.reloadLiveDevSessions()
      check(refusal == "open refused", "lost the reason of the refusal")
      return refusal == nil
    }}
    check(!refused && screen.sessions.first === old && !old.disposed, "lost previous session")
    check(old.superview === screen.view && old.transport === transport, "lost old transport or view")
    check(screen.candidate?.failure?.text == "open refused", "missed the refusal after allocation")
    check(screen.candidate?.disposed == true && screen.candidate?.superview == nil, "kept refused view")
    check(screen.launchTransports.isEmpty, "kept unused transport after refusal")
    check(source.contentOffset == CGPoint(x: 90, y: 720), "refused edit moved the old page")
    check(reloader.currentRevision?.id == "rev-1", "lost previous revision")
    #if LINKED_LIVE
    check(reported("rev-1", "rev-3"), "did not report the refused open")
    try! FileManager.default.removeItem(at: status)
    _ = await reloader.pollOnce(base: base) {{ _ in false }}
    check(!FileManager.default.fileExists(atPath: status.path), "reported every retry")
    #endif
    screen.refuse = false
    let ok3 = await reloader.pollOnce(base: base) {{ rev in
      commits.append(rev)
      return screen.reloadLiveDevSessions() == nil
    }}
    #if LINKED_LIVE
    check(reported("rev-3"), "did not report recovery on the same revision")
    #endif
    check(screen.launches == 0, "repeated launch work")
    check(screen.sessions.first?.interactiveLocation == "/detail?q=1", "lost current page")
    check(screen.sessions.first?.transport !== transport, "reused retired transport")
    check(old.disposed && old.superview == nil, "kept replaced session")
    check(screen.sessions.first?.superview === screen.view, "left the new session detached")
    let views = screen.sessions[0].views
    check((views[9] as? UIScrollView)?.contentOffset == CGPoint(x: 82, y: 200),
          "lost the scroller or failed to clamp to the shorter page")
    check((views[7] as? UIScrollView)?.contentOffset == CGPoint(x: -8, y: -12),
          "a new scroller inherited a reused node number")
    #if REPORTS
    check(screen.sessions[0].reportedOffset == CGPoint(x: 82, y: 200),
          "the virtual list still has its opening offset at commit")
    #endif
    // The sheet attaches after the replacement. Only its final height fits the saved offset.
    let sheet = views[10] as! UIScrollView
    sheet.frame.size.height = 100
    sheet.contentInset.top = 20
    screen.sessions[0].addSubview(sheet)
    await withCheckedContinuation {{ done in DispatchQueue.main.async {{ done.resume() }} }}
    check(sheet.contentOffset.x == 330, "lost the 70 points from the right edge")
    check(sheet.contentOffset.y == 160, "clamped the sheet before its first layout")
    precondition(failures.isEmpty, failures.joined(separator: ", "))
    precondition(ok3, "rev-3 should recover and commit")
    precondition(commits.count == 2, "expected 2 commits total after rev-3")
    precondition(reloader.currentRevision?.id == "rev-3")
    precondition(reloader.currentRevision?.plan == Data("EXPL-plan-3".utf8))
    precondition(reloader.currentRevision?.ibc == Data("IBC0-code-3".utf8))

    let repeated = LiveDevRevision(
      id: "rev-4", plan: Data("EXPL-plan-3".utf8), sites: commits[1].sites, ibc: commits[1].ibc)
    precondition(reloader.commit(repeated) {{ _ in fatalError("reopened the same page") }})
    precondition(reloader.currentRevision?.id == "rev-4")

    reloader.stop()
    for await _ in delegate.invalidation.stream {{}}
    print("LIVE_RELOAD_CHECK_PASS")
  }}
}}
"#,
        ),
    )
    .unwrap();

    let sdk = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --show-sdk-path");
    assert!(
        sdk.status.success(),
        "{}",
        String::from_utf8_lossy(&sdk.stderr)
    );
    let sdk_path = String::from_utf8(sdk.stdout).unwrap().trim().to_owned();

    let binary = dir.path().join("live_reload_check");
    let info = dir.path().join("Info.plist");
    std::fs::write(
        &info,
        format!(r#"<plist version="1.0"><dict><key>ExactLiveDevServer</key><string>http://127.0.0.1:{port}</string></dict></plist>"#),
    ).unwrap();
    let client = |file| root().join("apple/development").join(file);
    let cache = root().join("target/swift-cache");
    let s = |p: &Path| p.display().to_string();
    let mut compiler = Command::new("xcrun");
    compiler.args(["--sdk", "iphonesimulator", "swiftc"]);
    if linked {
        compiler.args(["-D", "LINKED_LIVE", "-D", "REPORTS"]);
    }
    let compile = compiler
        .args([
            "-parse-as-library",
            "-target",
            "arm64-apple-ios16.0-simulator",
            "-sdk",
            &sdk_path,
            "-module-cache-path",
            &s(&cache),
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__info_plist",
            "-Xlinker",
            &s(&info),
            "-o",
            &s(&binary),
            &s(&client("LiveReload.swift")),
            &s(&client("LiveServer.swift")),
            &s(&harness),
        ])
        .output()
        .expect("xcrun swiftc runs");
    assert!(
        compile.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let spawn = device.run_probe(&binary).unwrap();
    let unexpected = &state.lock().unwrap().unexpected;
    assert!(unexpected.is_empty(), "unexpected requests {unexpected:?}");
    let stdout = String::from_utf8_lossy(&spawn.stdout);
    let stderr = String::from_utf8_lossy(&spawn.stderr);
    assert!(
        spawn.status.success() && stdout.contains("LIVE_RELOAD_CHECK_PASS"),
        "simulator run failed:\nstdout: {stdout}\nstderr: {stderr}"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn linked_replacement_checks_each_digest_and_stages_the_first_frame() {
    let device = exact_apple_tool::simulator::Simulator::named("linked-replacement").unwrap();
    check_reload(&device, true);
}

/// Run the Swift probe and the stamped host on the same device. The host must post V0,
/// V1-r1 and V3-r3 once each, even with a duplicate, missing bytecode and a refused plan.
#[test]
#[cfg(target_os = "macos")]
#[ignore = "builds and launches the stamped resident iOS host on an isolated simulator"]
fn stamped_resident_host_live_reloads_refuses_partial_and_recovers() {
    use exact_apple_tool::{build::resident::Resident, simulator};
    use std::io::Read;
    use std::sync::mpsc;
    use std::time::Duration;

    fn app_contract(origin: &str, seed: &str) -> String {
        let start = if seed == "v0" { 2400 } else { 0 };
        let color = if seed == "v1" { "#00ff00" } else { "#ff0000" };
        format!(
            r##"type Saved = {{
  saved: string,
}}
api desk:
  url "{origin}"
  source save(word: string) -> Saved:
    post "/save"
    body json
routes nav:
  home "/" Home:
    sheet "/sheet" modal Sheet detents="medium large"
component App:
  resource loud = shout("{seed}") as shape string
  mutation saved as shape Saved
  task record when loud != "":
    after(1, keep)
  action keep:
    send saved = desk.save(loud)
  view:
    main width="100%" height="100%":
      outlet
component Home(visitId: string):
  view:
    text "Home"
component Sheet(visitId: string):
  view:
    column navigationKey=visitId navigationBar="auto" navigationScroll="feed" position="absolute" inset=0:
      header:
        h1 "Sheet {seed}"
      list id="feed" width="100%" height="100%" virtualized=true listStyle="none" estimated-item-height=48 scrollTop={start}:
        for i in range(100) key=i:
          view height=48 background-color=(i == 50 ? "{color}" : "#ffffff"):
            text `Row ${{i}}`
"##
        )
    }

    fn compile_pair(
        dir: &Path,
        origin: &str,
        seed: &str,
        suffix: &str,
    ) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("app.json"),
            r#"{"app":{"id":"org.example.livereload","name":"LiveReload"}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("app.contract"), app_contract(origin, seed)).unwrap();
        std::fs::write(
            dir.join("app.ts"),
            format!(
                "export const shout = (word: string): string => word.toUpperCase() + \"{suffix}\";\n"
            ),
        )
        .unwrap();
        let mut session = contract::CompileSession::new();
        let compiled = session
            .compile_path_ported_for_target(&dir.join("app.contract"), "ios")
            .unwrap();
        let contract::PortCompiled::Ordinary(plan, map) = compiled else {
            panic!("expected ordinary iOS plan");
        };
        let plan_bytes = plan.encode();
        let sites_bytes = map.development_table(&plan_bytes, dir).unwrap();
        let ibc_bytes =
            exact_apple_tool::build::resolve_app_bytecode(dir, &plan, &map, true, false)
                .unwrap()
                .expect("expected compiled app.ibc");
        (plan_bytes, sites_bytes, ibc_bytes)
    }

    struct LiveState {
        revision: String,
        pairs: [(Vec<u8>, Vec<u8>, Vec<u8>); 4],
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");

    let work = tempfile::Builder::new()
        .prefix("ios-live-reload-")
        .tempdir_in(root().join("target"))
        .unwrap();
    let work = work.path();
    let app_v0 = work.join("app-v0");
    let bundled = compile_pair(&app_v0, &origin, "v0", "");
    let rev1 = compile_pair(&work.join("app-v1"), &origin, "v1", "-r1");
    let rev2 = compile_pair(&work.join("app-v2"), &origin, "v2", "-r2");
    let rev3 = compile_pair(&work.join("app-v3"), &origin, "v3", "-r3");

    let state = Arc::new(Mutex::new(LiveState {
        revision: String::new(),
        pairs: [bundled, rev1, rev2, rev3],
    }));
    let (tx, rx) = mpsc::channel::<String>();
    let shared = Arc::clone(&state);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.is_empty() {
                continue;
            }
            let mut content_len = 0usize;
            loop {
                let mut hdr = String::new();
                if reader.read_line(&mut hdr).is_err() || hdr.trim().is_empty() {
                    break;
                }
                if let Some(v) = hdr.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut req_body = vec![0u8; content_len];
            if content_len > 0 {
                let _ = reader.read_exact(&mut req_body);
            }
            let target = line.split_whitespace().nth(1).unwrap_or("/");
            let path = target.split('?').next().unwrap_or("/");
            let (status, content_type, body): (u16, &str, Vec<u8>) = if path == "/save" {
                if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&req_body) {
                    if let Some(word) = json["word"].as_str() {
                        let _ = tx.send(word.to_owned());
                    }
                }
                (200, "application/json", br#"{"saved":"yes"}"#.to_vec())
            } else {
                let mut guard = shared.lock().unwrap();
                if path == "/__exact_dev/ios/version" {
                    if guard.revision == "refused" {
                        let _ = tx.send(format!("after refusal {target}"));
                        guard.revision = "rev-1".into();
                    } else if target.ends_with("?rev-0") && guard.revision == "rev-0" {
                        guard.revision = "rev-1".into();
                    }
                    (200, "text/plain", guard.revision.as_bytes().to_vec())
                } else {
                    let (prefix, file) = path.rsplit_once('/').unwrap();
                    let id = prefix.rsplit('/').next().unwrap();
                    let pair = match id {
                        "rev-0" => &guard.pairs[0],
                        "rev-1" => &guard.pairs[1],
                        "rev-2" | "bad" => &guard.pairs[2],
                        "rev-3" => &guard.pairs[3],
                        _ => continue,
                    };
                    let bytes = "application/octet-stream";
                    match file {
                        "manifest.json" => (
                            200,
                            "application/json",
                            serde_json::to_vec(&serde_json::json!({
                                "revision": id,
                                "plan": format!("{prefix}/ios.plan"),
                                "sites": format!("{prefix}/ios.sites"),
                                "ibc": format!("{prefix}/ios.ibc"),
                            }))
                            .unwrap(),
                        ),
                        "ios.plan" if id == "bad" => (200, bytes, b"EXPL".to_vec()),
                        "ios.plan" => (200, bytes, pair.0.clone()),
                        "ios.sites" => (200, bytes, pair.1.clone()),
                        "ios.ibc" if id == "rev-2" => {
                            guard.revision = "bad".into();
                            let _ = tx.send("missing bytecode".into());
                            (404, "text/plain", b"Not Found".to_vec())
                        }
                        "ios.ibc" if id == "bad" => {
                            let ibc = pair.2.clone();
                            guard.revision = "refused".into();
                            (200, bytes, ibc)
                        }
                        "ios.ibc" => (200, bytes, pair.2.clone()),
                        _ => (404, "text/plain", b"Not Found".to_vec()),
                    }
                }
            };
            let mut out = stream;
            let reason = if status == 200 { "OK" } else { "Not Found" };
            let _ = write!(
                out,
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = out.write_all(&body);
        }
    });

    std::env::set_var("EXACT_IOS_LIVE_SERVER", &origin);
    assert!(Resident::live_server(true, false).is_none());
    assert!(Resident::live_server(false, true).is_none());
    Resident::preflight_interactive("dev-interactive", &app_v0).unwrap();
    let publication = Resident::launch_live("dev-interactive", &work.join("out"), &app_v0).unwrap();
    std::env::remove_var("EXACT_IOS_LIVE_SERVER");

    let mut device =
        simulator::Simulator::fresh_named(&format!("ios-live-reload-host-{}", std::process::id()))
            .unwrap();
    check_replacement(&device);
    device.install(&publication).unwrap();
    device
        .start(&publication, &["--interactive", "--url", "exact3:///sheet"])
        .unwrap();

    let v0 = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("bundled v0 did not post");
    assert_eq!(v0, "V0");

    // The first poll finds the bundled revision. Opening it again would post V0 twice.
    state.lock().unwrap().revision = "rev-0".into();
    let v1 = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("rev-1 did not reload and post");
    assert_eq!(v1, "V1-r1");

    // A missing bytecode response must leave the running pair intact.
    state.lock().unwrap().revision = "rev-2".into();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(15)).unwrap(),
        "missing bytecode"
    );

    // EXPL passes the header check. The host must reject the truncated plan and keep rev-1.
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(15)).unwrap(),
        "after refusal /__exact_dev/ios/version?rev-1"
    );
    // Only rev-1 has a green sheet. An old presenter or a refusal label would cover it.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let shot = device
            .screenshot(work.join("sheet.png").to_str().unwrap())
            .unwrap();
        let mut reader = png::Decoder::new(BufReader::new(std::fs::File::open(shot).unwrap()))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let green = pixels[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .filter(|p| p[0] < 100 && p[1] > 200 && p[2] < 100)
            .take(10_000)
            .count();
        if green == 10_000 {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "rev-1 sheet is missing after refusal"
        );
    }
    state.lock().unwrap().revision = "rev-3".into();
    let v3 = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("rev-3 did not recover and post");
    assert_eq!(v3, "V3-r3");
}
