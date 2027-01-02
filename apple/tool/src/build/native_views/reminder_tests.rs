//! Local reminders, the number on the icon and push registration, together and apart.
use super::*;

#[test]
fn standalone_reminders_and_badges_link_only_the_calls_they_make() {
    check_reminder_providers(|host, pkg| {
        let calls = |name| pkg.operations.iter().any(|op| op.name == name);
        // Without `scheduleLocal`, nothing shows in front.
        assert_eq!(!pkg.start.is_empty(), calls("scheduleLocal"));
        let sources = &pkg.providers[0].sources;
        let links = |name| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(links("ExactNotifications.swift"), calls("scheduleLocal"));
        assert!(!links("ReminderShows.swift"));
        assert!(!links("NotificationActions.swift"));
        assert_eq!(links("CancelProvider.swift"), calls("cancelLocal"));
        assert_eq!(
            links("SettingsProvider.swift"),
            calls("notificationSettings")
        );
        assert_eq!(
            links("NotificationStatus.swift"),
            calls("notificationStatus")
        );
        assert_eq!(
            links("RequestPermission.swift"),
            calls("requestNotificationPermission")
        );
        let badge = calls("setAppBadge");
        assert_eq!(links("BadgeProvider.swift"), badge && host == "ios");
        assert_eq!(links("DockBadge.swift"), badge && host == "macos");
    });
}

#[test]
fn only_an_app_with_a_reminder_path_links_the_tap() {
    let route = root().join("modules/packages/notifications/tests/route");
    let app = tempfile::tempdir().unwrap();
    fs::copy(route.join("app.json"), app.path().join("app.json")).unwrap();
    let entry = app.path().join("app.contract");
    let source = fs::read_to_string(route.join("app.contract")).unwrap();
    let plain = source.replace(r#", tapUrl=path("batch", id)"#, "");
    assert_ne!(source, plain);
    for (source, launch, expected) in [
        (
            &source,
            "",
            &["ReminderTap.swift", "ReminderLaunch.swift"][..],
        ),
        // The launch method of `ModuleLaunch.swift` sets the delegate.
        (&source, "run", &["ReminderTap.swift"]),
        (&plain, "", &[]),
    ] {
        fs::write(&entry, source).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let mut packages = ios(&plan, app.path()).unwrap();
        // The interface that a reused host compiles against has no provider.
        assert_eq!(packages.can_register(), expected.is_empty());
        packages.launch = launch.into();
        let mut sources = Vec::new();
        let mut registry = String::new();
        packages.link_notifications(true, &plan, false, false, &mut registry, &mut sources);
        assert!(!registry.contains("Push"), "{registry}");
        let names: Vec<_> = sources.iter().filter_map(|p| p.file_name()).collect();
        assert_eq!(names, expected);
    }
}

#[test]
fn a_mac_app_with_a_reminder_path_compiles_the_tap_into_its_own_host() {
    let route = root().join("modules/packages/notifications/tests/route");
    let app = tempfile::tempdir().unwrap();
    fs::copy(route.join("app.json"), app.path().join("app.json")).unwrap();
    let entry = app.path().join("app.contract");
    let source = fs::read_to_string(route.join("app.contract")).unwrap();
    let plain = source.replace(r#", tapUrl=path("batch", id)"#, "");
    for (source, linked) in [(source, true), (plain, false)] {
        fs::write(&entry, source).unwrap();
        let packages = macos(&contract::compile_path(&entry).unwrap(), app.path()).unwrap();
        assert_eq!(packages.reminder_paths, linked);
        assert_eq!(packages.can_register(), !linked);
    }
}

/// Exercise each provider alone and in combination on the hosts that support it.
fn check_reminder_providers(check: impl Fn(&str, &Packages)) {
    let schedule = r#"scheduleLocal(id="review", title="Read", body="Chapter 3", at=due, requestPermission=true)"#;
    let cancel = r#"cancelLocal(id="review")"#;
    let (show, clear) = ("setAppBadge(count=3)", "clearAppBadge()");
    check_calls("notificationStatus", &["refresh permission"], &check);
    check_calls(
        "requestNotificationPermission",
        &["send answer = requestNotificationPermission()"],
        &check,
    );
    check_calls(
        "notificationSettings",
        &["send settings = notificationSettings()"],
        &check,
    );
    check_calls(
        "scheduleLocal, setAppBadge, clearAppBadge, notificationSettings",
        &[
            schedule,
            show,
            clear,
            "send settings = notificationSettings()",
        ],
        &check,
    );
    check_calls("scheduleLocal", &[schedule], &check);
    check_calls("scheduleLocal, cancelLocal", &[schedule, cancel], &check);
    check_calls("cancelLocal", &[cancel], &check);
    check_calls("setAppBadge, clearAppBadge", &[show, clear], &check);
    check_calls(
        "scheduleLocal, cancelLocal, setAppBadge, clearAppBadge",
        &[schedule, cancel, show, clear],
        &check,
    );
}

fn check_calls(names: &str, calls: &[&str], check: &impl Fn(&str, &Packages)) {
    use exact_pkg_notifications::PACKAGE_ID;
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let (shape, mutation) = if names == "notificationStatus" {
        (
            "NotificationStatus, ",
            "  resource permission = notificationStatus() as shape NotificationStatus\n",
        )
    } else if names == "requestNotificationPermission" {
        (
            "NotificationStatus, ",
            "  mutation answer as shape NotificationStatus\n",
        )
    } else if names.contains("notificationSettings") {
        (
            "NotificationSettings, ",
            "  mutation settings as shape NotificationSettings\n",
        )
    } else {
        ("", "")
    };
    fs::write(
        &entry,
        format!(
            r#"use {shape}{names} from "{PACKAGE_ID}"
component App:
{mutation}  state due = 1800000000000
  action remind:
    {}
  view:
    button "Notify" press=remind
"#,
            calls.join("\n    ")
        ),
    )
    .unwrap();
    let manifest = app.path().join("app.json");
    let granted = serde_json::json!({
        "app":{"name":"Read","id":"dev.exact.read"},
        "packages":[PACKAGE_ID],
        "grants":["notifications.deliver"]
    })
    .to_string();
    for host in ["ios", "macos"] {
        fs::write(&manifest, &granted).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, host).unwrap()
        else {
            panic!("expected an ordinary app")
        };
        let load = || {
            if host == "ios" {
                ios(&plan, app.path())
            } else {
                macos(&plan, app.path())
            }
        };
        let pkg = load().unwrap();
        assert!(pkg.calls && !pkg.temporary_files);
        let linked = pkg.operations.iter().map(|op| op.name.as_str());
        assert_eq!(linked.collect::<BTreeSet<_>>(), names.split(", ").collect());
        assert!(!pkg.push_notifications());
        check(host, &pkg);
        fs::write(&manifest, granted.replace("\"notifications.deliver\"", "")).unwrap();
        assert!(load().err().unwrap().contains("notifications.deliver"));
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "hourly: compiles both Swift providers with Xcode"]
fn standalone_reminders_and_badges_compile_for_both_apple_hosts() {
    check_reminder_providers(|host, pkg| {
        let (sdk_name, triple) = if host == "ios" {
            ("iphonesimulator", "arm64-apple-ios17.0-simulator")
        } else {
            ("macosx", "arm64-apple-macos14.0")
        };
        let sdk = std::process::Command::new("xcrun")
            .args(["--sdk", sdk_name, "--show-sdk-path"])
            .output()
            .unwrap();
        let sdk = String::from_utf8(sdk.stdout).unwrap();
        let out = tempfile::tempdir().unwrap();
        let ctx = Build {
            out: out.path(),
            cache: out.path(),
            resources: out.path(),
            sdk: sdk.trim(),
            sdk_name,
            triple,
            has_exact_modules: false,
        };
        pkg.attach(&ctx, &mut Vec::new()).unwrap();
    });
}

#[test]
fn apns_registration_needs_its_own_grant_and_can_share_local_reminders() {
    use exact_pkg_notifications::PACKAGE_ID;
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let manifest = app.path().join("app.json");
    for local in [false, true] {
        let (additional, schedule) = if local {
            (
                ", scheduleLocal",
                "    scheduleLocal(id=\"test\", title=\"Ready\")\n",
            )
        } else {
            ("", "")
        };
        let source = format!(
            r#"use PushSubscription, subscribePush, unsubscribePush{additional} from "{PACKAGE_ID}"
component App:
  mutation registered as shape PushSubscription
  action enable:
{schedule}    send registered = subscribePush()
  action disable:
    unsubscribePush()
  view:
    column:
      button "Enable" press=enable
      button "Disable" press=disable
"#
        );
        fs::write(&entry, source).unwrap();
        let mut grants = vec!["notifications.push"];
        if local {
            grants.push("notifications.deliver");
        }
        let mut json = serde_json::json!({
            "app":{"name":"Reader","id":"dev.exact.reader"},
            "packages":[PACKAGE_ID], "grants":grants
        });
        fs::write(&manifest, json.to_string()).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!()
        };
        let package = ios(&plan, app.path()).unwrap();
        assert!(package.push_notifications());
        let mut sources = Vec::new();
        let mut registry = String::new();
        package.link_notifications(true, &plan, false, false, &mut registry, &mut sources);
        assert!(sources.iter().any(|s| s.ends_with("ReminderTap.swift")));
        assert!(sources
            .iter()
            .any(|s| s.ends_with("PushPresentation.swift")));
        assert!(registry.contains("exactQuietPushWhenShown = false"));
        assert!(!registry.contains("view.modals"));
        registry.clear();
        package.link_notifications(true, &plan, false, true, &mut registry, &mut Vec::new());
        assert!(registry.contains("view.modals.group(of: controller)"));
        assert_eq!(package.operations.len(), if local { 4 } else { 3 });
        assert!(package
            .operations
            .iter()
            .any(|op| op.name == "pushSubscription"));
        assert!(package
            .operations
            .iter()
            .any(|op| op.name == "subscribePush"));
        json["grants"] = serde_json::json!(["notifications.deliver"]);
        fs::write(&manifest, json.to_string()).unwrap();
        assert!(ios(&plan, app.path())
            .err()
            .unwrap()
            .contains("notifications.push"));
    }
}

#[test]
fn reading_the_push_subscription_links_the_registration() {
    use exact_pkg_notifications::PACKAGE_ID;
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let source = format!(
        r#"use PushSubscription, pushSubscription from "{PACKAGE_ID}"
component App:
  resource current = pushSubscription() as shape PushSubscription?
  view:
    text "Settings"
"#
    );
    fs::write(&entry, source).unwrap();
    let json = serde_json::json!({
        "app":{"name":"Reader","id":"dev.exact.reader"},
        "packages":[PACKAGE_ID], "grants":["notifications.push"]
    });
    fs::write(app.path().join("app.json"), json.to_string()).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let package = ios(&plan, app.path()).unwrap();
    let mut sources = package.providers[0].sources.clone();
    package.link_notifications(true, &plan, false, false, &mut String::new(), &mut sources);
    for name in [
        "PushProvider.swift",
        "PushRequest.swift",
        "PushDelegate.swift",
    ] {
        assert!(sources.iter().any(|path| path.ends_with(name)), "{name}");
    }
}

#[test]
fn quiet_push_requires_routes_and_push_registration() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let manifest = app.path().join("app.json");
    let source = "component App:\n  view:\n    text \"Inbox\"\n";
    let routes = "routes nav:\n  home \"/\"\n";
    let mut json = serde_json::json!({
        "app":{"id":"dev.exact.reader","name":"Reader"},
        "quiet_push_when_shown":true
    });
    fs::write(&manifest, json.to_string()).unwrap();
    for (prefix, host, fix) in [
        ("", "ios", "Declare routes"),
        (routes, "ios", "subscribePush"),
        (routes, "android", "subscribePush"),
        (routes, "macos", "Only iOS"),
        (routes, "web", "Only iOS"),
    ] {
        fs::write(&entry, format!("{prefix}{source}")).unwrap();
        let errors = contract::compile_path_ported_for_target(&entry, host)
            .err()
            .unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("quiet_push_when_shown") && e.message.contains(fix)),
            "{errors:?}"
        );
    }
    json["quiet_push_when_shown"] = false.into();
    fs::write(&manifest, json.to_string()).unwrap();
    fs::write(&entry, source).unwrap();
    for host in ["android", "macos", "web", "ios", "linux", "windows"] {
        contract::compile_path_ported_for_target(&entry, host).unwrap();
    }
    let plan = contract::compile_path(&entry).unwrap();
    let package = ios(&plan, app.path()).unwrap();
    let mut registry = String::new();
    let mut sources = Vec::new();
    package.link_notifications(true, &plan, false, false, &mut registry, &mut sources);
    assert!(sources.is_empty() && registry.is_empty());
}

#[test]
fn reply_buttons_need_an_immediate_reminder_and_a_click_handler() {
    let app = root().join("modules/packages/notifications/tests/replies");
    let entry = app.join("app.contract");
    for host in ["ios", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, host).unwrap()
        else {
            panic!()
        };
        let packages = if host == "ios" {
            ios(&plan, &app)
        } else {
            macos(&plan, &app)
        }
        .unwrap();
        assert!(packages.providers[0]
            .sources
            .iter()
            .any(|p| p.ends_with("NotificationActions.swift")));
    }
    contract::compile_path_ported_for_target(&entry, "windows").unwrap();
    for (host, fix) in [
        ("web", "Remove actions"),
        ("android", "Remove actions"),
        ("linux", "Set `placeholder=none`"),
    ] {
        let errors = contract::compile_path_ported_for_target(&entry, host)
            .err()
            .unwrap();
        assert!(format!("{errors:?}").contains(fix), "{host}: {errors:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    fs::copy(app.join("app.json"), dir.path().join("app.json")).unwrap();
    let source = fs::read_to_string(entry).unwrap();
    let entry = dir.path().join("app.contract");
    let (_, actions) = source.split_once("actions=").unwrap();
    let (buttons, _) = actions.split_once(']').unwrap();
    let list = format!("{buttons}]");
    fs::write(&entry, source.replace(&list, &format!("some({list})"))).unwrap();
    for host in ["ios", "windows"] {
        contract::compile_path_ported_for_target(&entry, host).unwrap();
    }
    let nested = format!("some(some({list}))");
    for (from, to, fix) in [
        (list.as_str(), nested.as_str(), "type-option-option"),
        (" notificationclick=receive", "", "Bind notificationclick"),
        (
            r#"some("Where did you find it?")"#,
            "none",
            "textInputButtonTitle",
        ),
        (r#"some("Send")"#, r#"some(" ")"#, "textInputButtonTitle"),
        (r#"title="Reply""#, "title=heard", "literal fields"),
        (r#"action="reply""#, r#"action="""#, "distinct"),
        (
            r#"action="reply""#,
            r#"action="com.apple.UNNotificationDefaultActionIdentifier""#,
            "reserved",
        ),
        (
            r#"action="reply""#,
            r#"action="com.apple.UNNotificationDismissActionIdentifier""#,
            "reserved",
        ),
        ("actions=", "at=1000, actions=", "Omit at"),
        ("actions=", r#"daily="08:30", actions="#, "Omit at"),
        ("actions=", r#"tapUrl="/", actions="#, "Omit at"),
    ] {
        fs::write(&entry, source.replace(from, to)).unwrap();
        for host in ["ios", "windows"] {
            let errors = contract::compile_path_ported_for_target(&entry, host)
                .err()
                .unwrap();
            assert!(format!("{errors:?}").contains(fix), "{host}: {errors:?}");
        }
    }
}

#[test]
fn empty_reply_buttons_keep_the_plain_reminder_provider() {
    use exact_pkg_notifications::PACKAGE_ID;
    let app = root().join("modules/packages/notifications/tests/replies");
    let dir = tempfile::tempdir().unwrap();
    fs::copy(app.join("app.json"), dir.path().join("app.json")).unwrap();
    let entry = dir.path().join("app.contract");
    for actions in ["none", "[]", "some([])"] {
        fs::write(
            &entry,
            format!(
                r#"use scheduleLocal from "{PACKAGE_ID}"
component App:
  action post:
    scheduleLocal(id="gate", title="Visitor", actions={actions})
  view:
    button "Post" press=post
"#
            ),
        )
        .unwrap();
        for host in ["android", "linux", "windows", "web", "ios", "macos"] {
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(&entry, host).unwrap()
            else {
                panic!()
            };
            let packages = match host {
                "ios" => ios(&plan, dir.path()),
                "macos" => macos(&plan, dir.path()),
                _ => continue,
            }
            .unwrap();
            assert!(!packages.providers[0]
                .sources
                .iter()
                .any(|p| p.ends_with("NotificationActions.swift")));
        }
    }
}

#[test]
fn reply_buttons_accept_static_templates() {
    let app = root().join("modules/packages/notifications/tests/replies");
    let dir = tempfile::tempdir().unwrap();
    fs::copy(app.join("app.json"), dir.path().join("app.json")).unwrap();
    let entry = dir.path().join("app.contract");
    let source = fs::read_to_string(app.join("app.contract")).unwrap();
    let source = source.replace(r#""Reply""#, "`Reply`").replace(
        "  action post:",
        "  action post:\n    scheduleLocal(id=\"later\", title=\"Later\", at=1000, actions=[])",
    );
    fs::write(&entry, source).unwrap();
    contract::compile_path_ported_for_target(&entry, "ios").unwrap();
}

#[test]
fn reminder_click_links_the_delegate_without_a_route() {
    let app = root().join("modules/packages/notifications/tests/clicks");
    let entry = app.join("app.contract");
    for host in ["ios", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, host).unwrap()
        else {
            panic!()
        };
        let packages = if host == "ios" {
            ios(&plan, &app)
        } else {
            macos(&plan, &app)
        }
        .unwrap();
        assert!(packages.reminder_paths && !packages.can_register());
        let mut sources = vec![];
        packages.link_notifications(true, &plan, false, false, &mut String::new(), &mut sources);
        assert!(sources
            .iter()
            .any(|s| s.ends_with("NotificationClicks.swift")));
    }
    for host in ["linux", "windows"] {
        contract::compile_path_ported_for_target(&entry, host).unwrap();
    }
}

/// An app that registers for push without `notification_actions` compiles nothing of the buttons.
#[test]
fn only_declared_push_buttons_link_their_sender() {
    let fixture = root().join("modules/packages/notifications/tests");
    for (app, declared) in [("push-route", false), ("push-answer", true)] {
        let manifest = contract::Manifest::read(&fixture.join(app)).unwrap();
        let (mut registry, mut sources) = (String::new(), Vec::new());
        crate::build::push_answers::link(&manifest, "org.example", &mut registry, &mut sources)
            .unwrap();
        let names: Vec<_> = sources
            .iter()
            .filter_map(|s| s.file_name()?.to_str())
            .collect();
        if declared {
            assert_eq!(names, ["PushAnswer.swift", "Send.swift"]);
            let sender = "SealedRequest(origins: [\"http://127.0.0.1:8787\"], \
                          secrets: [\"session\"], service: \"org.example/exact.secrets\")";
            assert!(registry.contains(sender), "{registry}");
        } else {
            assert!(names.is_empty() && registry.is_empty());
        }
    }
}

#[test]
fn remote_notification_requires_the_grant_and_mode_for_a_root_wake() {
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    use exact_apple_stamp::SdkTarget;
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.json");
    let mut doc = serde_json::json!({"app":{"id":"org.example.sync","name":"Sync"},"grants":["notifications.push"]});
    let plain = contract::compile("component App:\n  view:\n    text \"Sync\"\n").unwrap();
    let entry = root().join("modules/packages/notifications/tests/wake/app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let [event] = plan.module_events.as_slice() else {
        panic!()
    };
    assert_eq!(
        (plan.str(event.raised), event.hold, event.budget),
        ("wake", 1, 25000)
    );
    for host in ["macos", "android", "web", "linux", "windows"] {
        let Err(error) = contract::compile_path_ported_for_target(&entry, host) else {
            panic!("pushmessage was accepted on {host}")
        };
        let message = format!("{error:?}");
        assert!(
            message.contains("pushmessage") && message.contains("button"),
            "{host}: {message}"
        );
    }
    let check = |plan: &Plan, doc: &serde_json::Value, enabled: bool| {
        fs::write(&path, doc.to_string()).unwrap();
        let packages = ios(plan, app.path()).unwrap();
        let mut plist = PlistOptions::minimal("org.example.sync", "Sync");
        packages.apply_plist(&mut plist);
        assert_eq!(
            render_info_plist(&plist).contains("remote-notification"),
            enabled
        );
        let signing = packages.ios_entitlements(
            &Default::default(),
            "org.example.sync",
            SdkTarget::Device,
            false,
            false,
        );
        assert_eq!(signing.plist(false).contains("aps-environment"), enabled);
    };
    check(&plain, &doc, false);
    doc["host"]["ios"]["backgroundModes"] = serde_json::json!(["remote-notification"]);
    check(&plain, &doc, true);
    check(&plan, &doc, true);
    let errors = crate::admit_ios_plan(&plan, app.path(), true).unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("pushmessage")));
    for missing in ["notifications.push", "remote-notification"] {
        let mut broken = doc.clone();
        if missing == "notifications.push" {
            broken["grants"] = serde_json::json!([]);
        } else {
            broken["host"]["ios"]["backgroundModes"] = serde_json::json!([]);
        }
        fs::write(&path, broken.to_string()).unwrap();
        let errors = ios(&plan, app.path()).err().unwrap();
        assert!(format!("{errors:?}").contains(missing), "{errors:?}");
        let errors = crate::admit_ios_plan(&plan, app.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains(missing)),
            "{errors:?}"
        );
    }
}

fn push_app() -> (tempfile::TempDir, String) {
    let fixture = root().join("modules/packages/notifications/tests/wake");
    let app = tempfile::tempdir().unwrap();
    fs::copy(fixture.join("app.json"), app.path().join("app.json")).unwrap();
    (
        app,
        fs::read_to_string(fixture.join("app.contract")).unwrap(),
    )
}

fn push_plan(app: &Path, source: &str) -> Plan {
    let entry = app.join("app.contract");
    fs::write(&entry, source).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    plan
}

#[test]
fn pushmessage_accepts_a_button_and_its_reply_before_the_first_window() {
    let fixture = root().join("modules/packages/notifications/tests/push-answer");
    let app = tempfile::tempdir().unwrap();
    let mut manifest = contract::Manifest::read(&fixture).unwrap().json;
    manifest["host"]["ios"]["backgroundModes"] = serde_json::json!(["remote-notification"]);
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    fs::copy(fixture.join("app.ts"), app.path().join("app.ts")).unwrap();
    let source = fs::read_to_string(fixture.join("app.contract"))
        .unwrap()
        .replace(
            "use PushSubscription",
            "use pushmessage, PushMessage, PushSubscription",
        )
        .replace(
            "component App:\n  view:\n    main ",
            r#"component App:
  state lastAnswer = ""
  action receive(e: PushMessage):
    lastAnswer = e.action + e.data
  view:
    main pushmessage=receive "#,
        )
        .replace("      outlet", "      text lastAnswer\n      outlet");
    let plan = push_plan(app.path(), &source);
    crate::admit_ios_plan(&plan, app.path(), false).unwrap();
    assert!(ios(&plan, app.path()).unwrap().push_wakes);
}

#[test]
fn pushmessage_explains_why_a_local_collection_cannot_wake() {
    let (app, source) = push_app();
    let source = source
        .replace(
            "component App:",
            r#"type Entry = {
  id: string,
  kind: string,
}

collection history: Entry key id origin:
  order (id)

component App:"#,
        )
        .replace(
            "      text seen",
            r#"      text seen
      list virtualized=true height=384 estimated-item-height=48:
        for entry in history:
          row height=48:
            text entry.kind"#,
        );
    let entry = app.path().join("app.contract");
    fs::write(&entry, source).unwrap();
    let errors = contract::compile_path_ported_for_target(&entry, "ios")
        .err()
        .unwrap();
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("pushmessage")
                && error.message.contains("HTTP")
                && error.message.contains("collection")),
        "{errors:?}"
    );
}

#[test]
fn pushmessage_needs_a_standalone_single_window_in_checks_and_builds() {
    use crate::build::{core_product::Selected, BuildAction};
    let (app, source) = push_app();
    let single = push_plan(app.path(), &source);
    let routes = "routes nav:\n  inbox \"/\"\n  visitor \"/visitor\" window=new\n  notfound\n";
    let multi = push_plan(
        app.path(),
        &source.replace("component App:", &format!("{routes}component App:")),
    );
    let errors = crate::admit_ios_plan(&multi, app.path(), false).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.message == local::PUSH_MESSAGE_REFUSAL));
    let configure = |plan: &Plan, canvas, world, origin| {
        let mut own = Selected::of(&BuildAction::Link);
        own.set_worlds(world);
        let manifest = if world {
            serde_json::json!({"worlds": {"world": "exact-game-vector-swarm"}})
        } else {
            serde_json::Value::Null
        };
        own.configure_plan_providers(plan, &manifest, (canvas, false, origin))
            .map(|()| own.config.uikit.push_wakes)
    };
    assert!(configure(&single, false, false, false).unwrap());
    for (plan, canvas, world, origin) in [
        (&multi, false, false, false),
        (&single, true, false, false),
        (&single, false, true, false),
        (&single, false, false, true),
    ] {
        let error = configure(plan, canvas, world, origin).unwrap_err();
        assert!(
            error.to_string().contains(local::PUSH_MESSAGE_REFUSAL),
            "{error}"
        );
    }
}

#[test]
fn pushmessage_allows_http_and_refuses_workers_in_each_reply_handler() {
    let (app, source) = push_app();
    fs::write(
        app.path().join("app.ts"),
        "export function save(id: string): string { return id; }",
    )
    .unwrap();
    let source = source
        .replace(
            "  view:",
            "  action manual:\n    send result = save(seen)\n  view:",
        )
        .replace(
            "      text seen",
            "      text seen\n      button \"Save\" press=manual",
        );
    let check =
        |source: &str| crate::admit_ios_plan(&push_plan(app.path(), source), app.path(), false);
    check(&source).unwrap();
    let errors = check(&source.replace("refresh(e.data)", "save(e.data)")).unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("pushmessage")
            && e.message.contains("save")
            && e.message.contains("HTTP")),
        "{errors:?}"
    );
    let follow = |handler: &str| source.replace("string queue", &format!("string queue{handler}"));
    check(&follow(" then done\n  action done:\n    seen = \"done\"")).unwrap();
    for (when, handler) in [
        ("then", " then done\n  action done:\n    "),
        ("on failed", "\n    on failed(e):\n      "),
    ] {
        for name in ["save", "refresh"] {
            let body =
                format!("{handler}send next = {name}(seen)\n  mutation next as shape string");
            if name == "refresh" {
                check(&follow(&body)).unwrap();
                continue;
            }
            let errors = check(&follow(&body)).unwrap_err();
            assert!(
                errors.iter().any(|e| e.message.contains("pushmessage")
                    && e.message.contains(when)
                    && e.message.contains(name)),
                "{errors:?}"
            );
        }
    }
}

#[test]
fn reminder_listener_requires_a_standalone_host() {
    let app = root().join("modules/packages/notifications/tests/shows");
    let output = tempfile::tempdir().unwrap();
    let ctx = Build {
        out: output.path(),
        cache: output.path(),
        resources: output.path(),
        sdk: "",
        sdk_name: "iphonesimulator",
        triple: "arm64-apple-ios17.0-simulator",
        has_exact_modules: false,
    };
    let contract::PortCompiled::Ordinary(mut plan, _) =
        contract::compile_path_ported_for_target(&app.join("app.contract"), "ios").unwrap()
    else {
        panic!()
    };
    for hears in [true, false] {
        let archive = crate::build::session_archive::SessionArchive::for_plan(&plan, false, None);
        assert_eq!(archive.is_some_and(|a| a.page), hears);
        for mut packages in [ios(&plan, &app).unwrap(), macos(&plan, &app).unwrap()] {
            assert_eq!(packages.can_register(), !hears);
            if hears {
                let reason = packages
                    .link_inputs(&app, output.path(), "iphonesimulator")
                    .unwrap()
                    .unwrap_err();
                let installed = packages.attach_installed(&ctx, output.path()).unwrap_err();
                assert!(
                    reason.contains("notificationshow") && installed.contains("notificationshow"),
                    "{reason} / {installed}"
                );
            }
            assert_eq!(
                packages.providers[0]
                    .sources
                    .iter()
                    .any(|p| p.ends_with("ReminderShows.swift")),
                hears
            );
            let mut sources = Vec::new();
            packages.add_host_sources(ctx.sdk_name, &mut sources);
            assert_eq!(
                sources
                    .iter()
                    .any(|p| p.ends_with("NotificationShows.swift")),
                hears
            );
        }
        plan.module_events.clear();
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "injects registration callbacks into an installed iOS simulator app"]
fn only_the_granted_module_receives_push_registration() -> crate::Result<()> {
    let app = root().join("apple/tool/tests/fixtures/push-registration");
    let product = crate::build::build_simulator_app("registration", &app.join("app.contract"))?;
    let mut device = crate::simulator::Simulator::fresh_named("w2-push-token-events")?;
    let result = (|| -> crate::Result<_> {
        device.install(&product)?;
        let pid = device.start(&product, &[])?;
        let other = device.tree(&product, "other.json", pid)?;
        let events = device.tree(&product, "registrations.json", pid)?;
        Ok((other, events))
    })();
    device.delete()?;
    let (other, events) = result?;
    assert_eq!(other, 0);
    assert_eq!(events, serde_json::json!([[1], [-1001], [2]]));
    Ok(())
}

#[test]
fn a_local_push_requirement_selects_only_registration_and_its_entitlement() {
    let fixture = root().join("apple/tool/tests/fixtures/push-registration");
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let entry = app.join("app.contract");
    crate::build::resident::copy(&fixture, app).unwrap();
    let declaration = app.join("modules/probe/module.contract");
    for selected in [true, false] {
        if !selected {
            let text = fs::read_to_string(&declaration).unwrap();
            fs::write(
                &declaration,
                text.replace("  requires notifications.push\n", ""),
            )
            .unwrap();
        }
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!()
        };
        if selected {
            let errors = crate::admit::check_ios_plan(&plan, app, true, false).unwrap_err();
            assert!(errors
                .iter()
                .any(|e| e.message.contains("requires notifications.push")));
        }
        let packages = ios(&plan, app).unwrap();
        let mut sources = vec![];
        let mut registry = String::new();
        packages.link_notifications(true, &plan, false, false, &mut registry, &mut sources);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("PushDelegate.swift")),
            selected
        );
        assert_eq!(sources.len(), usize::from(selected));
        assert_eq!(packages.can_reuse_host(), !selected);
        for (development, environment) in [(true, "development"), (false, "production")] {
            let entitlements = packages.ios_entitlements(
                &Default::default(),
                "org.example.registration",
                SdkTarget::Device,
                development,
                false,
            );
            assert_eq!(
                entitlements.aps_environment.as_deref(),
                selected.then_some(environment)
            );
        }
    }
}

#[test]
fn dynamic_buttons_without_a_click_handler_link_the_refusal() {
    let root = root().join("modules/packages/notifications/tests/compiled");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for file in ["app.json", "app.rs"] {
        fs::copy(root.join(file), app.join(file)).unwrap();
    }
    let entry = app.join("app.contract");
    fs::write(&entry, "component App:\n  resource result = postReminder() as shape string\n  view:\n    text result\n").unwrap();
    for target in ["ios", "macos"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, target).unwrap()
        else {
            panic!()
        };
        let packages = if target == "ios" {
            ios(&plan, app)
        } else {
            macos(&plan, app)
        }
        .unwrap();
        let sources = &packages.providers[0].sources;
        assert!(
            sources.iter().any(|p| p.ends_with("RefuseActions.swift")),
            "{sources:?}"
        );
        assert!(!sources
            .iter()
            .any(|p| p.ends_with("NotificationActions.swift")));
    }
}
