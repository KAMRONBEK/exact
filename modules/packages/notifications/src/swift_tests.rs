//! Runs the iOS adapter's tap routing on macOS, where `UserNotifications` compiles too. A
//! notification center double stands in for the app's center, which a test process lacks.

use crate::schema;
use exact_module_schema::codegen::generate_swift6;
use std::path::{Path, PathBuf};
use std::process::Command;

const ADAPTER: &str = concat!(
    include_str!("../swift/NotificationPath.swift"),
    include_str!("../swift/ExactNotifications.swift"),
    include_str!("../swift/NotificationActions.swift")
);

const PROBE: &str = r#"
import ExactModules
import Foundation
import UserNotifications

final class Center: ExactNotificationCenter, NotificationCategories, @unchecked Sendable {
  weak var delegate: (any UNUserNotificationCenterDelegate)?
  var category = ""
  var categories = Set<UNNotificationCategory>()
  var writes = 0
  let lock = NSLock()
  var reading: (@Sendable () async -> Void)?
  func notificationCategories() async -> Set<UNNotificationCategory> {
    await reading?()
    return categories
  }
  func setNotificationCategories(_ value: Set<UNNotificationCategory>) {
    writes += 1
    categories = value
  }
  var permitted = false
  var asked: (@Sendable () -> Void)?
  var prompts = 0
  var lasting = false
  var scheduled: UNCalendarNotificationTrigger?
  var actionOwner: UInt64?
  var destination: String?
  var bodies: [String] = []
  func requestAuthorization(options: UNAuthorizationOptions) async throws -> Bool {
    precondition(options.contains(.alert))
    prompts += 1
    asked?()
    return permitted
  }
  func add(_ request: UNNotificationRequest) async throws {
    lock.withLock {
      lasting = [exactAppReminder("r1"), exactAppReminder("gate")].contains(request.identifier) && request.trigger == nil
      scheduled = request.trigger as? UNCalendarNotificationTrigger
      actionOwner = request.content.userInfo["exact.actionOwner"] as? UInt64
      destination = request.content.userInfo["exact.tapUrl"] as? String
      category = request.content.categoryIdentifier
      bodies.append(request.content.body)
    }
  }
  func removePendingNotificationRequests(withIdentifiers identifiers: [String]) {}
  func removeDeliveredNotifications(withIdentifiers identifiers: [String]) {}
}

final class Taps: @unchecked Sendable {
  let lock = NSLock()
  var taps: [ExactNotificationTap] = []
}

@main
struct Probe {
  @MainActor
  static func main() async {
    let center = Center()
    let taps = Taps()
    let session = ExactNotificationsSession(
      sessionId: 7, generation: 1, allowedSchemes: ["https"], allowedHosts: ["example.com"],
      center: center, onTap: { tap in taps.lock.withLock { taps.taps.append(tap) } })

    // The response arrives in the same main-actor turn that created the session.
    guard let router = center.delegate as? ExactNotificationsCenterRouter else {
      fatalError("no route was installed when the session was returned")
    }
    let url = "https://example.com/item/1"
    let routed = router.deliverTap(
      identifier: session.scopedIdentifier(for: "r1"),
      actionId: UNNotificationDefaultActionIdentifier,
      userInfo: ["exact.tapUrl": url])
    precondition(routed, "the tap was not routed to the session")
    let expected = ExactNotificationTap(
      notificationId: "r1", actionId: UNNotificationDefaultActionIdentifier, tapUrl: url)
    precondition(taps.lock.withLock { taps.taps } == [expected], "taps: \(taps.taps)")

    let call = CallContext(
      sessionId: 7, generation: 1, owner: 0, requestId: 1, origin: .userGesture,
      userActivation: true, foreground: true)
    let note = ExactNotifications_ScheduleLocalArgs(
      id: "r1", title: "Review", body: "Chapter 3", tapUrl: "/imports/42#top", requestPermission: true)
    do {
      try await session.scheduleLocal(context: call, args: note)
      fatalError("a denied reminder was accepted")
    } catch ModuleCallError.permissionDenied {
      precondition(center.bodies.isEmpty)
    } catch { fatalError("unexpected refusal") }
    center.permitted = true
    try! await session.scheduleLocal(context: call, args: note)
    precondition(center.prompts == 2 && center.bodies == ["Chapter 3"])

    precondition(center.lasting, "a routed reminder left with its session")
    precondition(center.destination == "/imports/42#top", "missing reminder path")
    for path in ["//evil.test", "/../x#a", "/%2e%2e/x", "/a%2fb", "https://example.com/x"] {
      let bad = ExactNotifications_ScheduleLocalArgs(
        id: "r2", title: "Review", tapUrl: path, requestPermission: true)
      do {
        try await session.scheduleLocal(context: call, args: bad)
        fatalError("accepted \(path)")
      } catch ModuleCallError.invalidArgument {
        precondition(center.prompts == 2)
      } catch { fatalError("unexpected refusal") }
    }

    // The caller leaves while the prompt is open.
    center.asked = { withUnsafeCurrentTask { $0?.cancel() } }
    let left = Task { try await session.scheduleLocal(context: call, args: note) }
    do {
      try await left.value
      fatalError("a cancelled reminder was accepted")
    } catch is CancellationError {
      precondition(center.bodies == ["Chapter 3"], "a cancelled reminder was posted")
    } catch { fatalError("unexpected refusal") }

    let approve = NotificationAction(action: "approve", title: "Approve", foreground: false)
    func answer(_ title: String, submit: String? = "Send") -> NotificationAction {
      NotificationAction(
        action: "reply", title: title, destructive: true, authenticationRequired: true,
        placeholder: "Where did you find it?", textInputButtonTitle: submit)
    }
    func post(_ actions: [NotificationAction]) async throws {
      let reminder = ExactLocalReminder(id: "visitor", title: "Visitor", body: "")
      try await session.scheduleLocal(reminder, actions: actions, context: call)
    }
    let plain = ExactNotificationsSession(
      sessionId: 8, generation: 1, allowedSchemes: [], allowedHosts: [], center: center)
    let second = CallContext(
      sessionId: 8, generation: 1, owner: 0, requestId: 2, origin: .userGesture,
      userActivation: true, foreground: true)
    let invalid: [(ExactReminderTime?, String?)] = [
      (nil, nil), (.at(Date().addingTimeInterval(60)), nil), (.daily(hour: 8, minute: 0), nil),
      (nil, "/imports/42"),
    ]
    for (time, path) in invalid {
      let reminder = ExactLocalReminder(id: "waiting", title: "Later", body: "", time: time, tapUrl: path)
      let (owner, context) = time == nil && path == nil ? (plain, second) : (session, call)
      do {
        try await owner.scheduleLocal(reminder, actions: [approve], context: context)
        fatalError("action without a lasting handler")
      } catch ModuleCallError.invalidArgument {
        precondition(center.writes == 0)
      } catch { fatalError("unexpected refusal") }
    }
    await plain.destroy().value
    let other = UNNotificationCategory(
      identifier: "other", actions: [], intentIdentifiers: [], options: [])
    center.categories.insert(other)
    for invalid in [
      [NotificationAction(action: "no", title: "No", textInputButtonTitle: "Send")],
      [approve, approve],
      [answer("Reply", submit: "")],
      [answer(" ")],
    ] {
      let before = router.claims
      do {
        try await post(invalid)
        fatalError("accepted invalid actions")
      } catch ModuleCallError.invalidArgument {
        precondition(router.claims == before, "invalid actions claimed an identifier")
        precondition(center.categories == [other] && center.bodies == ["Chapter 3"])
      } catch { fatalError("unexpected refusal") }
    }
    try! await post([approve, answer("Reply")])
    let first = center.category
    let actions = center.categories.first { $0.identifier == first }!.actions
    precondition(actions.map(\.identifier) == ["approve", "reply"] && actions[0].options.isEmpty)
    let input = actions[1] as! UNTextInputNotificationAction
    precondition(input.options == [.foreground, .destructive, .authenticationRequired])
    precondition(input.title == "Reply" && input.textInputButtonTitle == "Send", "wrong submit title")
    precondition(input.textInputPlaceholder == "Where did you find it?")
    try! await post([approve, answer("Reply")])
    precondition(first == center.category && center.writes == 1)
    try! await post([approve, answer("Answer")])
    precondition(first != center.category, "stale action title")
    try! await post([approve, answer("Reply", submit: "Post")])
    precondition(center.categories.contains(other) && center.categories.count == 4)
    let key = session.scopedIdentifier(for: "visitor")
    precondition(router.deliverTap(identifier: key, actionId: "approve", userInfo: [:]))
    precondition(router.deliverTap(identifier: key, actionId: "reply", userInfo: [:], reply: "Gate"))
    let pair = taps.lock.withLock { taps.taps.suffix(2) }
    precondition(pair.map(\.actionId) == ["approve", "reply"] && pair.last?.reply == "Gate")

    try! await post([answer("Reply", submit: nil)])
    let fallback = center.category
    let button = center.categories.first { $0.identifier == fallback }!.actions[0]
    precondition(
      (button as! UNTextInputNotificationAction).textInputButtonTitle == "Reply",
      "missing submit fallback")
    try! await post([answer("Reply", submit: nil)])
    precondition(center.category == fallback && center.writes == 4)
    try! await post([answer("Answer", submit: nil)])
    precondition(center.category != fallback && center.writes == 5)

    let peer = ExactNotificationsSession(
      sessionId: 8, generation: 1, allowedSchemes: [], allowedHosts: [], center: center,
      onTap: { _ in })
    let started = AsyncStream<Void>.makeStream()
    let resume = AsyncStream<Void>.makeStream()
    center.reading = {
      guard case .enqueued = started.continuation.yield() else {
        fatalError("overlapping category reads")
      }
      started.continuation.finish()
      for await _ in resume.stream { break }
    }
    let firstPost = Task { try await post([approve]) }
    for await _ in started.stream {}
    let reminder = ExactLocalReminder(id: "peer", title: "Peer", body: "", time: .daily(hour: 8, minute: 0))
    try! await peer.scheduleLocal(reminder, actions: [], context: second)
    precondition(center.category.isEmpty && center.writes == 5)
    let peerPost = Task {
      try await peer.scheduleLocal(
        ExactLocalReminder(id: "peer", title: "Peer", body: ""), actions: [answer("Peer")], context: second)
    }
    let deadline = ContinuousClock.now + .seconds(10)
    while !router.hasWaitingPost(for: session.categoryLock) {
      precondition(ContinuousClock.now < deadline, "category update never queued")
      try! await Task.sleep(for: .milliseconds(10))
    }
    center.reading = nil
    resume.continuation.finish()
    try! await firstPost.value
    try! await peerPost.value
    precondition(center.categories.count == 8 && center.writes == 7)
    await peer.destroy().value

    center.asked = nil
    func contract(
      _ placeholder: String?, ask: Bool, id: String = "reply", submit: String = "Send",
      path: String? = nil, at: Double? = nil, daily: String? = nil
    ) async throws {
      let reply = ReminderAction(
        action: id, title: "Reply", placeholder: placeholder, textInputButtonTitle: submit)
      let later = ReminderAction(
        action: "later", title: "Later", placeholder: nil, textInputButtonTitle: nil)
      let fallback = ReminderAction(
        action: "answer", title: "Answer", placeholder: "When?", textInputButtonTitle: nil)
      let args = ExactNotifications_ScheduleLocalArgs(
        id: "gate", title: "Visitor", tapUrl: path, requestPermission: ask,
        at: at, daily: daily, actions: [reply, later, fallback])
      try await session.scheduleLocal(context: call, args: args)
    }
    let before = center.prompts
    func refuses(_ attempt: () async throws -> Void) async {
      do {
        try await attempt()
        fatalError("accepted invalid reminder actions")
      } catch ModuleCallError.invalidArgument {
        precondition(center.prompts == before)
      } catch { fatalError("unexpected refusal") }
    }
    await refuses { try await contract(nil, ask: true) }
    await refuses { try await contract("Where?", ask: true, submit: " ") }
    for id in [UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier] {
      await refuses { try await contract("Where?", ask: true, id: id) }
    }
    await refuses { try await contract("Where?", ask: true, at: 2_000_000_000_000, daily: "08:30") }
    try! await contract("Where did you find it?", ask: false, path: "/imports/42", daily: "08:30")
    precondition(center.scheduled?.repeats == true && center.scheduled?.dateComponents.hour == 8)
    precondition(center.destination == "/imports/42" && !center.category.isEmpty)
    try! await contract("Where did you find it?", ask: false, path: "/imports/42", at: 2_000_000_000_000)
    precondition(center.destination == "/imports/42" && !center.category.isEmpty)
    for ask in [false, true] {
      try! await contract("Where did you find it?", ask: ask)
      precondition(center.actionOwner == 7, "missing scheduling session")
      precondition(center.lasting, "reply left with session")
      let posted = center.categories.first { $0.identifier == center.category }!
      precondition(posted.actions.map(\.identifier) == ["reply", "later", "answer"])
      let fallback = posted.actions[2] as! UNTextInputNotificationAction
      precondition(fallback.textInputButtonTitle == "Answer")
      let reply = posted.actions[0] as! UNTextInputNotificationAction
      precondition(reply.identifier == "reply" && reply.title == "Reply")
      precondition(reply.textInputPlaceholder == "Where did you find it?")
      precondition(reply.textInputButtonTitle == "Send")
    }
    precondition(center.prompts == before + 1 && center.writes == 8)

    // The last session out restores the prior delegate; its taps stop.
    await session.destroy().value
    precondition(center.delegate == nil, "the router outlived its last session")
    precondition(
      !router.deliverTap(
        identifier: session.scopedIdentifier(for: "r2"), actionId: "a", userInfo: [:]),
      "a destroyed session still received a tap")
    print("ok")
  }
}
"#;

fn run(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new("xcrun")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("xcrun is required on macOS to run the Swift adapter probe");
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{args:?} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

/// Compiles `adapter` with the generated interface and the runtime, runs the probe, and
/// returns its failure report.
fn run_probe(adapter: &str, tag: &str) -> Result<(), String> {
    let probe_adapter = format!(
        "{adapter}\nextension ExactNotificationsCenterRouter {{\n  var claims: UInt64 {{ lock.withLock {{ nextCall }} }}\n}}"
    );
    run_slice_probe("local", &probe_adapter, PROBE, tag)
}

pub(super) fn local_adapter(source: &str) -> String {
    source.replace(
        "import ExactAppModules",
        "@MainActor class ExactModule { func destroy() {} }",
    )
}

fn run_slice_probe(slice: &str, adapter: &str, probe: &str, tag: &str) -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let runtime = root.join("../../apple-runtime/ExactModules.swift");
    let tmp = std::env::temp_dir().join(format!("exact-notif-probe-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let stub = generate_swift6(&schema(), slice, "ExactModules").unwrap();
    std::fs::write(tmp.join("Stub.swift"), stub.content).unwrap();
    std::fs::write(tmp.join("Adapter.swift"), local_adapter(adapter)).unwrap();
    std::fs::write(tmp.join("Probe.swift"), probe).unwrap();
    let result = run(
        &tmp,
        &[
            "swiftc",
            "-swift-version",
            "6",
            "-warnings-as-errors",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-emit-module",
            "-module-name",
            "ExactModules",
            "-o",
            "libExactModules.a",
            runtime.to_str().unwrap(),
        ],
    )
    .and_then(|()| {
        run(
            &tmp,
            &[
                "swiftc",
                "-swift-version",
                "6",
                "-warnings-as-errors",
                "-parse-as-library",
                "-I",
                ".",
                "-L",
                ".",
                "-lExactModules",
                "Stub.swift",
                "Adapter.swift",
                "Probe.swift",
                "-o",
                "probe",
            ],
        )
    })
    .and_then(|()| {
        let out = Command::new(tmp.join("probe"))
            .arg("--exact-background")
            .output()
            .unwrap();
        if out.status.success() && out.stdout == b"ok\n" {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

#[test]
#[ignore = "hourly: compiles ExactNotifications.swift with swiftc"]
fn ios_tap_reaches_a_session_delivered_right_after_initialization() {
    assert_eq!(run_probe(ADAPTER, "real"), Ok(()));

    for (tag, original, replacement, expected) in [
        (
            "owner",
            r#"content.userInfo["exact.actionOwner"] = sessionId"#,
            "",
            "missing scheduling session",
        ),
        (
            "fallback",
            "textInputButtonTitle ?? title",
            r#"textInputButtonTitle ?? "Send""#,
            "missing submit fallback",
        ),
        (
            "concurrent",
            "try await acquire(categoryLock, request: request, call: call, context: context)",
            "",
            "overlapping category reads",
        ),
        (
            "routed-actions",
            "guard !reminder.lasting, hasTapHandler else",
            "guard reminder.time == nil, hasTapHandler else",
            "action without a lasting handler",
        ),
        (
            "unhandled",
            "guard !reminder.lasting, hasTapHandler else",
            "guard !reminder.lasting else",
            "action without a lasting handler",
        ),
    ] {
        let error = run_probe(&ADAPTER.replace(original, replacement), tag).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }

    let coupled = ADAPTER.replace(
        "textInputButtonTitle: textInputButtonTitle ?? title",
        "textInputButtonTitle: title",
    );
    let error = run_probe(&coupled, "coupled-title").unwrap_err();
    assert!(error.contains("wrong submit title"), "{error}");

    // Seeded: the join posted to a later main-actor turn misses the cold-launch tap.
    let anchor = "self.router = ExactNotificationsCenterRouter.attach(proxy, to: center)";
    assert_eq!(ADAPTER.matches(anchor).count(), 1);
    let deferred = ADAPTER.replace(
        anchor,
        "self.router = ExactNotificationsCenterRouter.attach(to: center)\n\
         Task { @MainActor in _ = ExactNotificationsCenterRouter.attach(proxy, to: center) }",
    );
    let err = run_probe(&deferred, "deferred").unwrap_err();
    assert!(
        err.contains("the tap was not routed to the session"),
        "{err}"
    );
}

const DOCK_PROBE: &str = r#"
import AppKit
import ExactModules

// Stands in for the generated base class.
@MainActor class ExactModule {
  func destroy() {}
}

@main
struct Probe {
  @MainActor
  static func main() async throws {
    let tile = NSApplication.shared.dockTile
    let module = ExactNotificationsModule()
    let call = CallContext(
      sessionId: 7, generation: 1, owner: 0, requestId: 1, origin: .userGesture,
      userActivation: true, foreground: true)
    try await module.setAppBadge(context: call, args: .init(count: 1234))
    precondition(tile.badgeLabel == Int64(1234).formatted(), "\(tile.badgeLabel ?? "none")")
    do {
      try await module.setAppBadge(context: call, args: .init(count: -1))
      fatalError("a negative number was accepted")
    } catch {}
    precondition(tile.badgeLabel != nil, "a refused number cleared the tile")
    try await module.setAppBadge(context: call, args: .init(count: 0))
    precondition(tile.badgeLabel == nil, "zero stayed on the tile")
    try await module.setAppBadge(context: call, args: .init(count: 2))
    try await module.clearAppBadge(context: call, args: .init())
    precondition(tile.badgeLabel == nil, "the number stayed on the tile")
    print("ok")
  }
}
"#;

#[test]
#[ignore = "hourly: compiles DockBadge.swift with swiftc"]
fn the_dock_tile_shows_and_clears_the_number() {
    let module = include_str!("../swift/PushOnly.swift");
    let badge = include_str!("../swift/DockBadge.swift");
    let adapter = format!("{badge}\n{module}").replace("import ExactAppModules\n", "");
    assert_eq!(
        run_slice_probe("badge", &adapter, DOCK_PROBE, "dock"),
        Ok(())
    );

    // Seeded: zero written as a number stays on the tile.
    let anchor = "args.count == 0 ? nil : args.count.formatted()";
    assert_eq!(adapter.matches(anchor).count(), 1);
    let seeded = adapter.replace(anchor, "args.count.formatted()");
    let err = run_slice_probe("badge", &seeded, DOCK_PROBE, "zero").unwrap_err();
    assert!(err.contains("zero stayed on the tile"), "{err}");
}

#[test]
#[ignore = "hourly: compiles SettingsProvider.swift with swiftc"]
fn settings_read_each_choice_again_without_writing() {
    // The double exposes only a read. A request for authorization or a write cannot compile.
    let adapter = include_str!("../swift/SettingsProvider.swift")
        .replace("import ExactAppModules\n", "")
        .replace("UNUserNotificationCenter.current()", "center");
    let probe = r#"
import ExactModules
import UserNotifications

@MainActor final class ExactNotificationsModule {
  let center = Center()
}

@MainActor final class Center {
  var authorizationStatus = UNAuthorizationStatus.notDetermined
  var alertSetting = UNNotificationSetting.notSupported
  var badgeSetting = UNNotificationSetting.disabled
  func notificationSettings() async -> Center { self }
}

@main struct Probe {
  @MainActor static func main() async throws {
    let module = ExactNotificationsModule()
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 0, requestId: 1, origin: .app,
      userActivation: false, foreground: true)
    func read() async throws -> NotificationSettings {
      try await module.notificationSettings(context: call, args: .init())
    }
    let fresh = try await read()
    precondition(fresh.authorizationStatus == "undetermined" && fresh.alertSetting == "notSupported")
    module.center.authorizationStatus = .authorized
    module.center.alertSetting = .enabled
    module.center.badgeSetting = .enabled
    let both = try await read()
    precondition(both.badgeSetting == "enabled")
    module.center.badgeSetting = .disabled
    let changed = try await read()
    precondition(changed.authorizationStatus == "authorized" && changed.alertSetting == "enabled")
    precondition(changed.badgeSetting == "disabled", "badge choice lost")
    print("ok")
  }
}
"#;
    run_slice_probe("settings", &adapter, probe, "settings").unwrap();
    let seeded = adapter.replace("settings.badgeSetting", "settings.alertSetting");
    let error = run_slice_probe("settings", &seeded, probe, "coupled").unwrap_err();
    assert!(error.contains("badge choice lost"), "{error}");
}

/// `ReminderTap.swift` and the router that hands it a response, without their platform.
fn tap_sources() -> String {
    let router = ADAPTER
        .replace("  import UIKit\n", "")
        .replace("#if os(iOS)", "#if true")
        // The stand-ins are internal.
        .replace("public ", "");
    let tap = include_str!("../swift/ReminderTap.swift")
        .replace("import ExactNotifications\nimport UIKit\n", "");
    format!("{router}\n{tap}")
}

#[test]
#[ignore = "hourly: compiles ReminderTap.swift with swiftc"]
fn a_reminder_opens_its_page_once_for_each_delivery() {
    let probe = include_str!("../tests/ReminderTapProbe.swift");
    let reminder = tap_sources();
    let local = probe.replace("subscribes = true", "subscribes = false");
    run_slice_probe("local", &reminder, &local, "reminder").unwrap();

    let request = include_str!("../swift/PushRequest.swift");
    let presentation = include_str!("../swift/PushPresentation.swift")
        .replace("import ExactNotifications\nimport UIKit\n", "");
    let sources = format!("{reminder}\n{request}\n{presentation}");
    for routes in [true, false] {
        let variant = probe
            .replace(
                "exactQuietPushWhenShown = true",
                "exactQuietPushWhenShown = false",
            )
            .replace(
                "exactPushRoutes = true",
                &format!("exactPushRoutes = {routes}"),
            );
        run_slice_probe("local", &sources, &variant, "default").unwrap();
        if routes {
            let seeded = sources.replace("guard exactQuietPushWhenShown, let", "guard let");
            let error = run_slice_probe("local", &seeded, &variant, "default-seed").unwrap_err();
            assert!(error.contains("wrong default presentation"), "{error}");
        }
    }
    run_slice_probe("local", &sources, probe, "tap").unwrap();

    let seeds = [
        (
            "reply: (response as? UNTextInputNotificationResponse)?.userText",
            "reply: nil",
            "reply lost",
        ),
        (
            "entry.route == fallback",
            "entry.route != fallback",
            "unknown route hidden",
        ),
        (
            "return target == PushLocation(current)",
            "return target.path == PushLocation(current)?.path",
            "different query hidden",
        ),
        (
            "pushPath(notification), !answered else",
            "pushPath(notification) else",
            "the outcome of a press hidden",
        ),
        (
            " || answerNotice(notification)\n",
            "\n",
            "the outcome of a press opened no page",
        ),
        (
            "UIApplication.shared.applicationState == .active,",
            "",
            "inactive app hid a push",
        ),
        (
            "completion(quietPush(path) ? [] : show)",
            "completion(quietPush(path) ? show : show)",
            "encoding",
        ),
        (
            "  UNUserNotificationCenter.current().delegate = app\n",
            "",
            "no delegate heard the tap",
        ),
        (
            "        waitingReminder = tap\n",
            "",
            "a tap before the first window was lost",
        ),
        (
            "  app?.waitingReminder = nil\n",
            "",
            "two windows took one tap",
        ),
        (
            "as? String != delivery else",
            "as? String != \"\" else",
            "one delivery opened twice",
        ),
        (
            "\\(notification.date.timeIntervalSinceReferenceDate):",
            "",
            "the connection lost its tap",
        ),
        (
            "guard actionIdentifier == UNNotificationDefaultActionIdentifier,\n",
            "guard ",
            "another action opened a page",
        ),
        (
            "      !(request.trigger is UNPushNotificationTrigger),\n",
            "",
            "a push opened a page",
        ),
        (
            "      request.identifier.hasPrefix(exactReminderPrefix),\n",
            "",
            "a foreign notification opened a page",
        ),
        (
            "|| response.exactReminderPath != nil",
            "|| request.content.userInfo[\"exact.tapUrl\"] != nil",
            "`onTap` missed a response",
        ),
        (
            "      screen.sessions.forEach { $0.syncWindowAuthFence() }\n",
            "",
            "opened before the account check",
        ),
    ];
    std::thread::scope(|scope| {
        for (index, (anchor, seeded, message)) in seeds.into_iter().enumerate() {
            let sources = &sources;
            scope.spawn(move || {
                assert_eq!(sources.matches(anchor).count(), 1, "{anchor}");
                let seeded = sources.replace(anchor, seeded);
                let tag = format!("tap-{index}");
                let error = run_slice_probe("local", &seeded, probe, &tag).unwrap_err();
                assert!(error.contains(message), "{anchor}: {error}");
            });
        }
    });
}

#[test]
#[ignore = "hourly: compiles PushAnswer.swift with swiftc"]
fn a_press_never_claims_an_outcome_the_server_did_not_give() {
    let probe = include_str!("../tests/PushAnswerProbe.swift");
    let clock = |source: &str| {
        source
            .replace("import UIKit", "")
            .replace("DispatchTime.now()", "testTime()")
    };
    let buttons = clock(include_str!("../swift/PushAnswer.swift"));
    let wake = clock(include_str!("../swift/PushWake.swift"));
    let source = format!("{buttons}\n{wake}");
    run_slice_probe("settings", &source, probe, "answer").unwrap();

    // Without the concrete overload a button still posts its notice, but no action runs.
    let missing = run_slice_probe("settings", &buttons, probe, "answer-no-wake").unwrap_err();
    assert!(missing.contains("lost the server reply"), "{missing}");
    let seeds = [
        (
            "data, deadline, task.finish",
            "data, testTime() + 25, task.finish",
            "reported success after the press deadline",
        ),
        (
            "testTime() < deadline",
            "true",
            "started a wake after the press deadline",
        ),
        (
            "if testTime() >= deadline",
            "if testTime() > deadline",
            "reported success after the press deadline",
        ),
        (
            "beginBackgroundTask { [weak self] in self?.finish() }",
            "beginBackgroundTask()",
            "kept an expired background task",
        ),
        (
            "String?.none",
            "String?.some(\"null\")",
            "delivered an unconfirmed answer",
        ),
        ("!text.contains(0), ", "", "confirmed a non-UTF-8 reply"),
        (
            "options: .authenticationRequired",
            "options: []",
            "answers while locked",
        ),
        (
            "guard 200..<300 ~= status || 400..<500 ~= status,",
            "guard",
            "claimed an outcome",
        ),
        (", !reply.body.isEmpty", "", "claimed an outcome"),
        (
            "    if status == 204 { return (nil, \"null\") }\n",
            "",
            "an empty answer shows a notice",
        ),
        (
            "identifier: id, content",
            "identifier: id + \"n\", content",
            "not the same notification",
        ),
        ("\"navigate\": path", "\"path\": path", "lost its page"),
    ];
    std::thread::scope(|scope| {
        for (index, (anchor, seeded, message)) in seeds.into_iter().enumerate() {
            let source = &source;
            scope.spawn(move || {
                assert_eq!(source.matches(anchor).count(), 1, "{anchor}");
                let seeded = source.replace(anchor, seeded);
                let tag = format!("answer-{index}");
                let error = run_slice_probe("settings", &seeded, probe, &tag).unwrap_err();
                assert!(error.contains(message), "{anchor}: {error}");
            });
        }
    });
}

#[test]
#[ignore = "hourly: compiles MacReminderTap.swift with swiftc"]
fn a_tap_opens_its_page_on_a_mac() {
    let (sources, probe) = mac_tap(false);
    run_slice_probe("local", &sources, &probe, "mac-tap").unwrap();
    let anchor = "      reminderDelegate = NSApp?.delegate as? UNUserNotificationCenterDelegate\n";
    assert_eq!(sources.matches(anchor).count(), 1);
    let error = run_slice_probe("local", &sources.replace(anchor, ""), &probe, "mac-lost");
    assert!(error.unwrap_err().contains("the tap opened no page"));
    let anchor = "contains(\"--exact-background\")";
    assert_eq!(sources.matches(anchor).count(), 1);
    let asks = sources.replace(anchor, "contains(\"--none\")");
    let error = run_slice_probe("local", &asks, &probe, "mac-asks").unwrap_err();
    assert!(
        error.contains("a hidden run asked for the permission"),
        "{error}"
    );
}

#[test]
#[ignore = "compiles the notification delegate with swiftc"]
fn clicks_wait_for_their_session_and_keep_repeated_answers() {
    let (doubles, _) = include_str!("../tests/ReminderTapProbe.swift")
        .split_once("  static func main() async {")
        .unwrap();
    let doubles = doubles
        .replace(
            "var session: String? = \"/imports/42?tab=cards\"",
            "var identity: UInt64 = 7\n  var answers: [[String: String]] = []",
        )
        .replace(
            "final class SessionView {",
            "final class SessionView: NSObject {",
        );
    let probe = format!("{doubles}}}\n{}", include_str!("../tests/ClickProbe.swift"))
        .replace("#if os(macOS)", "#if false");
    let clicks = include_str!("../swift/NotificationClicks.swift")
        .replace("import ExactNotifications", "")
        .replace("import UIKit", "")
        .replace("#if os(iOS)", "#if true")
        .replace("#if os(macOS)", "#if false");
    let sources = format!("{}\n{clicks}", tap_sources());
    run_slice_probe("local", &sources, &probe, "clicks").unwrap();
    click_seeds(
        &sources,
        &probe,
        "click-seed",
        &[
            (
                r#"owner = request.content.userInfo["exact.actionOwner"] as? UInt64"#,
                "owner = nil",
                "live owner missed reply",
            ),
            (
                "pending.append(click)",
                "if views.count > 0 { pending.append(click) }",
                "early answer lost",
            ),
            (
                "!= connection { return }",
                "!= connection { }",
                "duplicate delivery",
            ),
            (
                "reports.removeFirst()",
                "reports.removeAll()",
                "delivery paired twice",
            ),
            ("response.exactReminderPath == nil, ", "", "lost route"),
        ],
    );
}

fn click_seeds(sources: &str, probe: &str, tag: &str, seeds: &[(&str, &str, &str)]) {
    for &(anchor, replacement, error) in seeds {
        let seeded = sources.replace(anchor, replacement);
        let result = run_slice_probe("local", &seeded, probe, tag).unwrap_err();
        assert!(result.contains(error), "{result}");
    }
}

fn mac_notification_types() -> String {
    let doubles = include_str!("../tests/ReminderTapProbe.swift");
    let start = doubles.find("final class UNNotificationRequest").unwrap();
    let end = doubles.find("final class Taps").unwrap();
    doubles[start..end]
        .replace("let targetScene: UIScene?", "let targetScene: Never?")
        .replace("_ scene: UIScene?", "_ scene: Never?")
}

fn mac_tap(clicks: bool) -> (String, String) {
    let main = include_str!("../tests/MacReminderTapProbe.swift");
    let mut probe = if clicks {
        let (head, _) = main.split_once("  static func main() async {").unwrap();
        format!("{head}}}\n{}", include_str!("../tests/ClickProbe.swift"))
    } else {
        main.to_owned()
    };
    probe += &mac_notification_types();
    let router = ADAPTER.replace("public ", "");
    let tap = include_str!("../swift/MacReminderTap.swift").replace(
        "import AppKit\nimport ExactNotifications\nimport UserNotifications\n",
        "",
    );
    let sources = format!("{router}\n{tap}");
    (sources, probe)
}

#[test]
#[ignore = "compiles the Mac notification delegate with swiftc"]
fn mac_clicks_reopen_the_window_and_preserve_routes() {
    let (tap, probe) = mac_tap(true);
    let clicks =
        include_str!("../swift/NotificationClicks.swift").replace("import ExactNotifications", "");
    let sources = format!("{tap}\n{clicks}");
    run_slice_probe("local", &sources, &probe, "mac-clicks").unwrap();
    click_seeds(
        &sources,
        &probe,
        "mac-click-seed",
        &[
            (
                "UNUserNotificationCenter.current().delegate = app",
                "",
                "missing Mac delegate",
            ),
            ("click(self, false)", "_ = click", "missing Mac click"),
            (
                "showMacWindow(hidden)",
                "_ = hidden",
                "window stayed hidden",
            ),
        ],
    );
}

#[test]
#[ignore = "compiles the Mac reminder listener with swiftc"]
fn retiring_window_drops_shows_before_teardown() {
    let listener =
        include_str!("../swift/NotificationShows.swift").replace("import ExactNotifications", "");
    let shows = include_str!("../swift/ReminderShows.swift");
    let adapter = ADAPTER.replace("public ", "");
    let sources = format!("{adapter}\n{shows}\n{listener}");
    let probe =
        include_str!("../tests/MacReminderShowProbe.swift").to_owned() + &mac_notification_types();
    run_slice_probe("local", &sources, &probe, "mac-show").unwrap();
}

#[test]
#[ignore = "compiles the registration provider with swiftc"]
fn subscribe_push_answers_once_and_drops_late_callbacks() {
    let adapter = format!(
        "{}\n{}",
        include_str!("../swift/PushOnly.swift"),
        include_str!("../swift/PushProvider.swift")
            .replace("UNUserNotificationCenter.current()", "UIApplication.shared")
    )
    .replace("import ExactAppModules\n", "")
    .replace("import UIKit\n", "");
    let probe = r#"
import ExactModules
import Foundation
import UserNotifications

@MainActor public class ExactModule {
  func destroy() {}
}

@MainActor final class UIApplication {
  static let shared = UIApplication()
  let module = ExactNotificationsModule()
  var register: () -> Void = {}

  var prompts = 0
  var isRegisteredForRemoteNotifications = false
  func requestAuthorization(options: UNAuthorizationOptions) async throws -> Bool {
    prompts += 1
    return true
  }
  func registerForRemoteNotifications() { register() }
  func unregisterForRemoteNotifications() {}
}

@main struct Probe {
  @MainActor static func main() async throws {
    let app = UIApplication.shared
    let module = app.module
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 0, requestId: 1, origin: .app,
      userActivation: false, foreground: true)
    func subscribe() async throws -> PushSubscription {
      try await module.subscribePush(context: call, args: .init())
    }
    let missing = try await module.pushSubscription(context: call, args: .init())
    precondition(missing == nil && app.prompts == 0)
    app.register = {
      exactAnswerPush(module, .success(Data([1, 255])), "sandbox")
      exactAnswerPush(module, .failure(URLError(.timedOut)), "sandbox")
    }
    let first = try await subscribe()
    precondition(first.token == "01ff" && first.apnsEnvironment == "sandbox")
    app.isRegisteredForRemoteNotifications = true
    app.register = { exactAnswerPush(module, .success(Data([2])), "sandbox") }
    let current = try await module.pushSubscription(context: call, args: .init())
    precondition(current?.token == "02" && app.prompts == 1)
    exactAnswerPush(module, .success(Data([2])), "sandbox")
    app.register = { exactAnswerPush(module, .failure(URLError(.timedOut)), "sandbox") }
    do {
      _ = try await subscribe()
      fatalError("replayed an earlier token")
    } catch URLError.timedOut {}
    app.register = { module.destroy() }
    do {
      _ = try await subscribe()
      fatalError("answered after teardown")
    } catch is CancellationError {}
    app.register = {}
    print("ok")
  }
}
"#;
    run_slice_probe("push", &adapter, probe, "registration").unwrap();
}

#[test]
#[ignore = "compiles the authorization reader with swiftc"]
fn permission_reflects_changes_without_access_to_a_prompt() {
    let adapter = concat!(
        include_str!("../swift/Permission.swift"),
        include_str!("../swift/NotificationStatus.swift")
    )
    .replace("import ExactAppModules\n", "")
    .replace("UNUserNotificationCenter.current()", "self");
    let probe = r#"
import ExactModules
import UserNotifications

@MainActor final class ExactNotificationsModule {
  var authorizationStatus = UNAuthorizationStatus.notDetermined
  func notificationSettings() async -> ExactNotificationsModule { self }
}

@main struct Probe {
  @MainActor static func main() async throws {
    let module = ExactNotificationsModule()
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 0, requestId: 1, origin: .app,
      userActivation: false, foreground: true)
    let choices: [(UNAuthorizationStatus, String)] = [
      (.notDetermined, "prompt"), (.authorized, "granted"), (.denied, "denied"),
      (.provisional, "granted"),
    ]
    for (choice, state) in choices {
      module.authorizationStatus = choice
      let status = try await module.notificationStatus(context: call, args: .init())
      precondition(status.available && status.state == state, "wrong permission")
    }
    print("ok")
  }
}
"#;
    run_slice_probe("status", &adapter, probe, "permission").unwrap();
    let stale = adapter.replace(
        "await self.notificationSettings().authorizationStatus",
        "UNAuthorizationStatus.notDetermined",
    );
    let failure = run_slice_probe("status", &stale, probe, "stale-permission").unwrap_err();
    assert!(failure.contains("wrong permission"), "{failure}");
}

#[test]
#[ignore = "compiles the permission request with swiftc"]
fn only_a_foreground_press_asks_once_and_reads_the_answer() {
    let adapter = concat!(
        include_str!("../swift/Permission.swift"),
        include_str!("../swift/RequestPermission.swift")
    )
    .replace("import ExactAppModules\n", "")
    .replace("UNUserNotificationCenter.current()", "self")
    .replace("ProcessInfo.processInfo.arguments", "arguments");
    let probe = r#"
import ExactModules
import Foundation
import UserNotifications

@MainActor final class ExactNotificationsModule {
  var arguments = ProcessInfo.processInfo.arguments
  var authorizationStatus = UNAuthorizationStatus.notDetermined
  var prompts = 0
  func notificationSettings() async -> ExactNotificationsModule { self }
  func requestAuthorization(options: UNAuthorizationOptions) async throws -> Bool {
    precondition(options == [.alert, .sound, .badge])
    prompts += 1
    authorizationStatus = .authorized
    return true
  }
}

@main struct Probe {
  @MainActor static func main() async throws {
    let module = ExactNotificationsModule()
    func ask(_ press: Bool, _ foreground: Bool) async throws -> String {
      let call = CallContext(
        sessionId: 1, generation: 1, owner: 0, requestId: 1, origin: .app,
        userActivation: press, foreground: foreground)
      return try await module.requestNotificationPermission(context: call, args: .init()).state
    }
    for (press, foreground) in [(false, true), (true, false)] {
      do {
        _ = try await ask(press, foreground)
        fatalError("accepted without a foreground press")
      } catch ModuleCallError.grantDenied {}
    }
    do {
      _ = try await ask(true, true)
      fatalError("asked in a hidden run")
    } catch ModuleCallError.permissionDenied {}
    precondition(module.prompts == 0)
    module.arguments = []
    let first = try await ask(true, true)
    let again = try await ask(true, true)
    module.authorizationStatus = .denied
    let denied = try await ask(true, true)
    precondition(first == "granted" && again == first && denied == "denied", "wrong answer")
    precondition(module.prompts == 1, "asked again")
    print("ok")
  }
}
"#;
    run_slice_probe("permission", &adapter, probe, "request").unwrap();
    let stale = adapter.replace(
        "return notificationPermission(await center.notificationSettings().authorizationStatus)",
        "return notificationPermission(before)",
    );
    let failure = run_slice_probe("permission", &stale, probe, "stale-request").unwrap_err();
    assert!(failure.contains("wrong answer"), "{failure}");
}
