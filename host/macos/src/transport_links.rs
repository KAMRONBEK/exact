use super::{optional, swift_sources, SelectedPlan};
use exact_apple_tool::build::{carrier_bindings, link_wall_clock, wall_clock};

pub(super) fn emit_transport_and_clock_links(
    selected: &SelectedPlan,
    header: &mut String,
    swift: &mut String,
) {
    if selected.transport && selected.captured.is_some() {
        let (declarations, aliases) = carrier_bindings(selected.session_prefix());
        header.push_str(&declarations);
        swift.push_str(&aliases);
    }
    if selected.archive_plan.origin_requests && !selected.header_origins.is_empty() {
        header.push_str("bool exact_origin_kept_write(void *, const void *);\n");
        header.push_str("const uint8_t *exact_origin_header_seal(void *, size_t *);\n");
        header.push_str("void *exact_header_open(const char *);\nconst uint8_t *exact_header_read(void *, const char *, size_t *);\nvoid exact_header_close(void *);\n");
        swift.push_str(include_str!("../../../apple/transport/HeaderSecrets.swift"));
        swift.push_str("\nfunc headerOrigins() -> [(String, String)] { [\n");
        for (name, origin) in &selected.header_origins {
            swift.push_str(&format!("  ({name:?}, {origin:?}),\n"));
        }
        swift.push_str("] }\n");
    }
    let worker = |call| optional(selected.worker_engine, call);
    let pictures = optional(selected.source_pictures, "linkSourcePictures(host, th)");
    let attach = worker("WorkerSessionHost.attach(to: host, session: session)");
    let detach = if selected.account.is_some() {
        "closeAuthHost(host)"
    } else {
        worker("WorkerSessionHost.detach(from: host)")
    };
    swift_sources!(swift; selected.transport => [&format!(r#"func attachAppTransport(_ host: SessionView, _ session: UnsafeMutableRawPointer) {{
  {attach}
  let th = MacTransportHost()
  {pictures}
  th.attach(session: session, host: host, persistKept: host.isPrimaryWindow)
  host.transportStorage = th
}}
func closeAppTransport(_ host: SessionView) {{
  (host.transportStorage as? MacTransportHost)?.close()
  host.transportStorage = nil
  {detach}
}}
"#)] else &format!(r#"@inline(__always) func attachAppTransport(_ host: SessionView, _ session: UnsafeMutableRawPointer) {{ {attach} }}
@inline(__always) func closeAppTransport(_ host: SessionView) {{ {detach} }}
"#));
    hooks! { swift, selected.transport;
        "pumpAppTransport(_ host: SessionView)" => "(host.transportStorage as? MacTransportHost)?.pump()";
        "appTransportProbeMetrics(_ host: SessionView) -> [String: Any]?" =>
            "(host.transportStorage as? MacTransportHost)?.probeMetrics()", "nil";
    }
    swift.push_str("func openAppSession(_ host: SessionView, _ session: UnsafeMutableRawPointer, _ url: String) -> Bool {\n");
    if selected.origin
        && selected.account.is_none()
        && selected.multi_window
        && selected.window_name
    {
        header.push_str("void exact_origin_view_unnamed(void *);\n");
        swift.push_str("  if !host.isPrimaryWindow { exact_origin_view_unnamed(session) }\n");
    }
    swift_sources!(swift; selected.transport => ["  if (host.transportStorage as? MacTransportHost)?.open(location: url) == true { return true }\n"]);
    swift.push_str("  return Array(url.utf8).withUnsafeBufferPointer { exact_session_open(session, $0.baseAddress, $0.count) }\n}\n");

    // The language list and regional settings can have different first choices.
    if selected.archive_plan.localized {
        swift.push_str(
            r#"@_cdecl("exact_mac_locale")
public func exactMacLocale(
  _ language: UnsafeMutablePointer<CChar>, _ format: UnsafeMutablePointer<CChar>, _ size: Int
) -> Bool {
  let current = Locale.current
  var components = Locale.Components(locale: current)
  if current.hourCycle != Locale(identifier: current.identifier).hourCycle {
    components.hourCycle = current.hourCycle
  }
  let tag = Locale.preferredLanguages.first ?? current.identifier(.bcp47)
  let regional = Locale(components: components).identifier(.bcp47)
  return strlcpy(language, tag, size) < size && strlcpy(format, regional, size) < size
}
"#,
        );
    }
    let observer = if selected.archive_plan.wall_clock {
        if selected.account.is_some() {
            wall_clock::account(header, swift);
        } else {
            link_wall_clock(header, swift, selected.worker_engine, selected.origin);
        }
        swift.push_str(include_str!("../swift/WallClock.swift"));
        if selected.archive_plan.localized
            || selected.account.as_ref().is_some_and(|a| a.observes_locale)
        {
            r#"observeWallClock(host)
  NotificationCenter.default.addObserver(
    host, selector: #selector(SessionView.wallClockChanged(_:)),
    name: NSLocale.currentLocaleDidChangeNotification, object: nil)"#
        } else {
            "observeWallClock(host)"
        }
    } else {
        ""
    };
    let mut observer = observer.to_owned();
    if selected.fades {
        if selected.animation_start {
            let prefix = selected.view_prefix();
            header.push_str(&format!("double {prefix}clock_origin(void *);\n"));
            swift.push_str(&format!("let macAnimationOrigin = {prefix}clock_origin\n"));
            swift.push_str(include_str!("../swift/AnimationStart.swift"));
            observer.push_str(
                r#"
  NSWorkspace.shared.notificationCenter.addObserver(
    host, selector: #selector(SessionView.resumeTimedAnimations),
    name: NSWorkspace.didWakeNotification, object: nil)"#,
            );
        } else {
            swift.push_str(
                r#"
struct MacAnimationStart {
  init(_: ExactSceneKeyframeAnim) {}
  var ms: UInt32? { nil }
  func elapsed(_: SessionView) -> Double? { nil }
}
"#,
            );
        }
    }
    let retire_observer = optional(
        selected.fades && selected.animation_start,
        r#"if host.retired {
    NSWorkspace.shared.notificationCenter.removeObserver(
      host, name: NSWorkspace.didWakeNotification, object: nil)
  }"#,
    );
    let frame_paced = selected.frame_timers;
    let resumed = optional(
        selected.archive_plan.kept_mutations,
        r#"if let wake = host.wakeStorage as? MacWakeHost {
    NotificationCenter.default.addObserver(
      wake, selector: #selector(MacWakeHost.woke),
      name: NSApplication.didBecomeActiveNotification, object: nil)
  }"#,
    );
    swift_sources!(swift; selected.clock => [&format!(r#"@MainActor func installAppClock(_ host: SessionView, _ session: UnsafeMutableRawPointer) {{
  {observer}
  _ = exact_session_live_clock(session, macHostNowMs)
  host.wakeStorage = MacWakeHost(framePaced: {frame_paced})
  {resumed}
}}
func rearmAppClock(_ host: SessionView) {{
  (host.wakeStorage as? MacWakeHost)?.rearm(host)
}}
@MainActor func cancelAppClock(_ host: SessionView) {{
  {retire_observer}
  (host.wakeStorage as? MacWakeHost)?.cancel()
  host.wakeStorage = nil
}}
"#)] else &format!(r#"@inline(__always) @MainActor func installAppClock(_ host: SessionView, _ session: UnsafeMutableRawPointer) {{ {observer} }}
@inline(__always) func rearmAppClock(_ host: SessionView) {{}}
@inline(__always) func cancelAppClock(_ host: SessionView) {{}}
"#));
    if selected.clock {
        swift_sources!(swift; selected.captured.is_some_and(|c| c.clock) => [r#"let queryAppDeadline = exact_session_deadline
let presentAppFrames = exact_session_present_frames
let releaseAppDeadlineArm = exact_armed_deadline_release
func postAppWake(_ session: UnsafeMutableRawPointer, _ token: OpaquePointer?, _ now: Double) -> Bool {
  guard let token else { return false }
  var ran = false
  _ = exact_session_wake(session, token, now, &ran)
  return ran
}
func sameAppDeadlineArm(_ lhs: OpaquePointer?, _ rhs: OpaquePointer?) -> Bool {
  guard let lhs, let rhs else { return lhs == nil && rhs == nil }
  return exact_armed_deadline_same(lhs, rhs)
}
"#] else r#"func queryAppDeadline(_ session: UnsafeMutableRawPointer, _ now: Double, _ at: UnsafeMutablePointer<Double>, _ leeway: UnsafeMutablePointer<Double>, _ token: UnsafeMutablePointer<OpaquePointer?>) -> Bool {
  token.pointee = nil
  return exact_session_deadline(session, now, at, leeway)
}
func postAppWake(_ session: UnsafeMutableRawPointer, _ token: OpaquePointer?, _ now: Double) -> Bool {
  exact_session_wake(session, now)
}
@inline(__always) func presentAppFrames(_ session: UnsafeMutableRawPointer, _ interval: Double) -> Bool { false }
@inline(__always) func releaseAppDeadlineArm(_ token: OpaquePointer) {}
@inline(__always) func sameAppDeadlineArm(_ lhs: OpaquePointer?, _ rhs: OpaquePointer?) -> Bool { true }
"#);
    }
}
