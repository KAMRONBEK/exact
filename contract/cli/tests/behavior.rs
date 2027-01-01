//! The captured corpus observations and typed refusals (LLP 1177 §3).
//! Kept separate from CLI integration tests so the gate can run them alone.

use crate::folder::Folder;
#[path = "support/core_runner.rs"]
pub(crate) mod exact_runner;

#[path = "it/corpus.rs"]
mod corpus;

#[path = "it/messages.rs"]
mod messages;

#[path = "it/rejects.rs"]
mod rejects;

#[path = "read_after_write.rs"]
mod read_after_write;

#[path = "control_names.rs"]
mod control_names;

#[path = "behavior/conditional_attribute_selection.rs"]
mod conditional_attribute_selection;

#[path = "../../tests/account.rs"]
mod account;

#[path = "behavior/action_bodies.rs"]
mod action_bodies;

#[path = "behavior/duo_lab.rs"]
mod duo_lab;

#[path = "behavior/route_detents.rs"]
mod route_detents;

#[test]
fn an_empty_path_segment_points_to_the_link_and_names_its_guard() {
    let reader = r#"routes nav:
  home "/"
  read "/read/:chapter" ?from: string = ""
component App:
  state next = ""
  action answer:
    next = "2"
  view:
    column:
      if top(nav).name == "read":
        link "Next" href=path("read", next)
        button "Answer" press=answer
"#;
    let check = |source: &str| {
        let (plan, warnings) = contract::compile_warned(source);
        plan.unwrap();
        warnings
    };
    let warnings = check(reader);
    let [warning] = warnings.as_slice() else {
        panic!("expected one path warning, got {warnings:?}");
    };
    assert!(warning.is_warning());
    assert_eq!(warning.id, "lower-empty-path-parameter");
    assert_eq!((warning.span.line, warning.span.col), (11, 39));
    assert!(warning.message.contains("`read`"));
    assert!(warning.message.contains(r#"`if next != "":`"#));

    let unconditional = reader.replace("      if top(nav).name == \"read\":\n", "");
    assert_eq!(check(&unconditional).len(), 1);
    for source in [
        reader.replace("link ", "if next != \"\":\n          link "),
        reader.replace("state next = \"\"", "state next = \"2\""),
        reader.replace("state next = \"\"", "state next: string = \"2\""),
        reader.replace("next)", "\"1\", from=next)"),
        format!("fn path(route: string, value: string) -> string = \"/\"\n{reader}"),
    ] {
        assert!(check(&source).is_empty(), "{source}");
    }

    let blocks: String = (0..contract_lower::MAX_WARNINGS)
        .map(|i| format!("        view class=Look{i}:\n          text \"Block\"\n"))
        .collect();
    let looks: String = (0..contract_lower::MAX_WARNINGS)
        .map(|i| format!("style Look{i}:\n  align-items=\"center\"\n"))
        .collect();
    let crowded = check(&format!("{looks}{reader}{blocks}"));
    // The one that did not fit is counted, by its id.
    let (left, crowded) = crowded.split_last().unwrap();
    assert_eq!(left.id, "lower-more-warnings");
    assert!(
        left.message
            .starts_with("1 more warning is not listed (1 `lower-flex-on-block`)"),
        "{left}"
    );
    assert_eq!(crowded.len(), contract_lower::MAX_WARNINGS);
    assert_eq!(crowded[0].id, warning.id);
    assert!(crowded[1..].iter().all(|w| w.id == "lower-flex-on-block"));
}

#[test]
fn empty_path_segments_survive_annotations_view_bindings_and_url_suffixes() {
    let (plan, warnings) = contract::compile_warned(
        r##"routes nav:
  home "/"
  item "/item/:id"
component App:
  state typed: string = ""
  state id = ""
  view:
    column:
      link "Typed" href=path("item", typed)
      link "Fragment" href=(path("item", id) + "#top")
      link "Query" href=(path("item", id) + "?from=1")
      with style(color="#6E6A63"):
        link "Styled" href=path("item", id)
      let label = "Next"
      link label href=path("item", id)
      if id != "":
        link label href=(path("item", id) + "#top")
"##,
    );
    plan.unwrap();
    assert!(warnings
        .iter()
        .all(|w| w.id == "lower-empty-path-parameter"));
    let lines: Vec<_> = warnings.iter().map(|w| w.span.line).collect();
    assert_eq!(lines, [9, 10, 11, 13, 15]);
}

#[test]
fn watch_buttons_can_disable_reset_at_zero() {
    let source = include_str!("../../../host/trials/watchos/Counter.contract");
    let counter = contract_syntax::parse(source).unwrap();
    contract::watch::check(&counter).unwrap();
}

#[test]
fn only_the_phone_calls_the_workouts_typescript_source() {
    let app = std::path::Path::new("../../host/trials/watchos/workout");
    let phone = contract::compile_path(&app.join("app.contract")).unwrap();
    assert_eq!(exact_core_plan::app_sources(&phone), ["totalReps"]);

    let (manifest, entries) =
        contract::snapshot::compile_entries_for_build(app, "watch", None).unwrap();
    let entries = entries.unwrap();
    let watch = &entries["watch"].plan;
    assert_eq!(watch.app_id, phone.app_id);
    assert!(!exact_core_plan::has_app_sources(watch));

    let mut entry = manifest.watch().unwrap().unwrap();
    entry.source = "app.contract".into();
    entry.component = "App".into();
    let errors = contract::compile_watch(app, &entry).unwrap_err();
    assert_eq!(errors[0].id, "contract-typescript-unsupported");
    assert!(errors[0].message.contains("totalReps"));
}

#[test]
fn conditional_description_uses_the_runner_region_links() {
    use exact_engine_api::{Engine, Viewport};
    let plan = contract::compile(
        r#"component App:
  state shown = true
  view:
    view font-size=16:
      view height=8
      if shown:
        dl:
          dt:
            text "Day"
          dd:
            text "24 h"
      view height=8
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 200.,
        height: 100.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    engine.open("/").unwrap();
    let scene = engine.take_revision().unwrap().unwrap();
    let list = scene.nodes.iter().find(|n| n.children_count == 2).unwrap();
    let detail = scene.children[list.children_offset as usize + 1];
    let row = scene.nodes.iter().find(|n| n.node == detail).unwrap();
    assert_eq!((list.y, row.x, row.width), (24., 40., 160.));
}

#[path = "it/app_json.rs"]
mod app_json;

#[test]
fn notification_targets_admit_only_bound_operations() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let mut admitted = Vec::new();
    for (imports, action) in [
        (
            "scheduleLocal",
            r#"  action notify:
    scheduleLocal(id="note", title="Review note", body="Chapter 3", requestPermission=true)"#,
        ),
        (
            "NotificationSettings, notificationSettings",
            "  mutation settings as shape NotificationSettings
  action notify:
    send settings = notificationSettings()",
        ),
        (
            "PushSubscription, subscribePush",
            "  mutation registered as shape PushSubscription
  action notify:
    send registered = subscribePush()",
        ),
        (
            "unsubscribePush",
            "  action notify:
    unsubscribePush()",
        ),
    ] {
        let source = format!(
            r#"use {imports} from "@exact/notifications"
component App:
{action}
  view:
    button "Notify" press=notify
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for target in ["web", "windows", "macos", "android", "linux"] {
            match contract::check_plan_target(&plan, target, Some(&map), path) {
                Ok(()) => admitted.push((target, imports)),
                Err(errors) => {
                    assert_eq!(errors.len(), 1, "{errors:?}");
                    let error = &errors[0];
                    assert_eq!(error.id, "contract-module-target-unsupported");
                    assert!(error.message.contains(target), "{error}");
                    let call = imports.rsplit(", ").next().unwrap();
                    let names = error
                        .message
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .collect::<Vec<_>>();
                    for operation in [
                        "scheduleLocal",
                        "cancelLocal",
                        "setAppBadge",
                        "subscribePush",
                        "unsubscribePush",
                        "notificationSettings",
                    ] {
                        assert_eq!(names.contains(&operation), call == operation, "{error}");
                    }
                }
            }
        }
    }
    assert_eq!(
        admitted,
        [
            ("web", "scheduleLocal"),
            ("windows", "scheduleLocal"),
            ("macos", "scheduleLocal"),
            ("android", "scheduleLocal"),
            ("linux", "scheduleLocal"),
            ("macos", "NotificationSettings, notificationSettings"),
            ("android", "NotificationSettings, notificationSettings"),
            ("web", "PushSubscription, subscribePush"),
            ("android", "PushSubscription, subscribePush"),
            ("web", "unsubscribePush"),
            ("android", "unsubscribePush"),
        ]
    );
}

#[test]
fn a_number_on_the_icon_needs_a_host_that_can_set_one() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let source = r#"use setAppBadge, clearAppBadge from "@exact/notifications"
component App:
  action show:
    setAppBadge(count=3)
  action clear:
    clearAppBadge()
  view:
    row:
      button "Show" press=show
      button "Clear" press=clear
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    for host in ["ios", "macos", "web", "linux", "windows"] {
        contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
    }
    let errors = contract::check_plan_target(&plan, "android", Some(&map), path).unwrap_err();
    let why = "launcher counts the notifications";
    assert!(errors[0].message.contains(why), "{errors:?}");
    let refused = |source: &str| {
        let compiled = contract::compile_path_source_mapped(path, source);
        compiled.err().expect("a refusal").message
    };
    let negative = refused(&source.replace("count=3", "count=-1"));
    assert!(negative.contains("count"), "{negative}");
    let unnamed = refused(source.split_once('\n').unwrap().1);
    let fix = "`use setAppBadge from \"@exact/notifications\"`";
    assert!(unnamed.contains(fix), "{unnamed}");
}

#[test]
fn notification_reads_and_requests_require_a_provider_on_the_target() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    for (imports, body, hosts) in [
        (
            "notificationStatus, NotificationStatus, requestNotificationPermission",
            r#"  resource current = notificationStatus() as shape NotificationStatus
  mutation answer as shape NotificationStatus
  action ask:
    send answer = requestNotificationPermission()
  view:
    button current.state press=ask"#,
            &["ios", "macos", "android", "linux", "web", "windows"][..],
        ),
        (
            "pushSubscription, PushSubscription",
            r#"  resource current = pushSubscription() as shape PushSubscription?
  view:
    text current?.token ?? "none""#,
            &["ios", "android", "web"][..],
        ),
    ] {
        let source = format!(
            r#"use {imports} from "@exact/notifications"
component App:
{body}
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for host in ["ios", "macos", "android", "linux", "web", "windows"] {
            let result = contract::check_plan_target(&plan, host, Some(&map), path);
            assert_eq!(result.is_ok(), hosts.contains(&host), "{host}: {result:?}");
        }
    }
}

#[test]
fn routed_reminders_require_a_host_that_delivers_clicks() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let source = r#"use scheduleLocal as post from "@exact/notifications"
component App:
  action remind(url: string):
    post(id="one", title="Review", tapUrl=url)
  view:
    button "Remind" press=remind("/notes/1")
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
    }
}

#[test]
fn a_reminder_click_runs_an_action_where_the_host_delivers_it() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let source = r#"use scheduleLocal, notificationclick, NotificationEvent from "@exact/notifications"
component App:
  state heard = ""
  action receive(e: NotificationEvent):
    heard = e.id
  action remind:
    scheduleLocal(id="gate", title="Visitor")
  view:
    column notificationclick=receive:
      text heard
      button "Remind" press=remind
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
    }
}

#[test]
fn reminders_at_a_set_time_need_a_host_that_keeps_them() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    for (option, value) in [("at", "due"), ("daily", "time")] {
        let source = format!(
            r#"use scheduleLocal as post from "@exact/notifications"
component App:
  state due = 1800000000000
  state time = "08:30"
  action remind:
    post(id="one", title="Review", {option}={value})
  view:
    button "Remind" press=remind
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for host in ["ios", "macos", "android", "linux", "windows"] {
            contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
        }
        let errors = contract::check_plan_target(&plan, "web", Some(&map), path).unwrap_err();
        let expected = format!("Remove `{option}` from scheduleLocal on web, or");
        assert!(errors[0].message.starts_with(&expected), "{errors:?}");
    }
}

#[test]
fn linux_takes_reminder_buttons_without_a_text_field() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let check = |placeholder: &str, send: &str, host: &str| {
        let source = format!(
            r#"use scheduleLocal, ReminderAction, notificationclick, NotificationEvent from "@exact/notifications"
component App:
  state heard = ""
  action receive(e: NotificationEvent):
    heard = e.action
  action remind:
    scheduleLocal(id="one", title="Review", actions=[ReminderAction(action="done", title="Done", placeholder={placeholder}, textInputButtonTitle={send})])
  view:
    column notificationclick=receive:
      button "Remind" press=remind
      text heard
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        contract::check_plan_target(&plan, host, Some(&map), path)
    };
    for host in ["ios", "macos", "linux", "windows"] {
        check("none", "none", host).unwrap();
    }
    let reply = ["some(\"Note\")", "some(\"Send\")"];
    for host in ["ios", "macos", "windows"] {
        check(reply[0], reply[1], host).unwrap();
    }
    for host in ["android", "web"] {
        let errors = check("none", "none", host).unwrap_err();
        let expected = format!("Remove actions from scheduleLocal on {host}.");
        assert!(errors[0].message.starts_with(&expected), "{errors:?}");
    }
    let errors = check(reply[0], reply[1], "linux").unwrap_err();
    assert!(
        errors[0].message.starts_with("Set `placeholder=none`"),
        "{errors:?}"
    );
}

#[test]
fn the_scene_runner_needs_a_presenter_for_computed_outlines() {
    let plan = contract::compile(
        r#"component App:
  state quiet = true
  action toggle:
    quiet = !quiet
  view:
    column:
      input aria-label="Title" testId="title" outline-style=(quiet ? "none" : none)
      button "Toggle" press=toggle testId="toggle"
"#,
    )
    .unwrap();
    let viewport = exact_engine_api::Viewport {
        width: 200.,
        height: 100.,
        font: 16.,
    };
    let error = exact_runner::from_plan_viewport(plan, 1, viewport)
        .err()
        .unwrap();
    assert!(error.contains("value.style.outline_style"), "{error}");
}

#[test]
fn a_native_share_checks_each_literal_against_the_manifest_read_grants() {
    let dir = Folder::new();
    let entry = dir.join("app.contract");
    let source = r##"type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  state path = "app:/data/words.csv"
  action send:
    if page.canShareFiles:
      share(files=["app:/data/words.csv"])
      share(text="Words", files=["#card", path, `app:/data/export/words.csv`])
  view:
    button "Share" id="card" press=send
"##;
    let direct = source
        .replace("    if page.canShareFiles:\n", "")
        .replace("      share(", "    share(");
    let check = |source: &str, grant: &str, host| {
        let json = serde_json::json!({
            "app": {"id": "org.example.words", "name": "Words"},
            "grants": ["storage.files", "media.microphone", grant]
        });
        std::fs::write(dir.join("app.json"), json.to_string()).unwrap();
        let (plan, map) = contract::compile_path_source_mapped(&entry, source).unwrap();
        contract::check_plan_target(&plan, host, Some(&map), &entry)
    };
    let read = "fs.read app:/data";
    for host in ["ios", "macos", "android"] {
        check(source, read, host).unwrap();
        check(&direct, read, host).unwrap();
        for other in [
            "fs.write app:/data",
            "fs.read app:/tmp",
            "fs.read app:/database",
        ] {
            let errors = check(&direct, other, host).unwrap_err();
            assert_eq!(errors.len(), 2, "{errors:?}");
        }
        assert_eq!(
            check(source, "fs.read app:/tmp", host).unwrap_err().len(),
            2
        );
        for forbidden in ["database", "cache", "data/../cache", "data/%2e%2e"] {
            let mixed = source.replace("data/export", forbidden);
            let errors = check(&mixed, read, host).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].id, "share-file-target");
            assert_eq!(errors[0].span.line, 8);
            assert!(errors[0].message.contains("fs.read"));
        }
    }
    let preview = r#"type Page = { canShareFiles: bool, platform: string }
component App:
  resource page = exactPage() as shape Page
  action open:
    showFile("app:/data/a.pdf")
    if page.canShareFiles:
      showFile("app:/cache/b.pdf")
  view:
    button "Open" press=open
"#;
    check(preview, read, "ios").unwrap();
    let sharing = preview.replace(
        r#"showFile("app:/data/a.pdf")"#,
        r#"share(files=["app:/data/words.csv"])"#,
    );
    let web = sharing.replace(
        "    share(",
        "    if page.platform == \"web\":\n      share(",
    );
    check(&web, read, "ios").unwrap();
    let errors = check(&sharing, read, "ios").unwrap_err();
    assert_eq!(errors[0].id, "command.showFile");
}

#[test]
fn windows_shares_saved_files_and_no_picture_of_an_element() {
    let dir = Folder::new();
    let entry = dir.join("app.contract");
    std::fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.words","name":"Words"},"grants":["fs.read app:/"]}"#,
    )
    .unwrap();
    let source = r##"type Page = { canShareFiles: bool, canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  state path = "app:/data/words.csv"
  action send:
    share(files=["app:/data/words.csv", path])
    if page.canSharePictures:
      share(files=["#card"])
  view:
    button "Share" id="card" press=send
"##;
    let check = |source: &str| {
        let (plan, map) = contract::compile_path_source_mapped(&entry, source).unwrap();
        contract::check_plan_target(&plan, "windows", Some(&map), &entry)
    };
    check(source).unwrap();
    for (from, to, line, word) in [
        (
            "words.csv\", path",
            "words.csv\", \"#card\"",
            6,
            "canSharePictures",
        ),
        ("[\"app:/data", "[\"app:/cache", 6, "`app:/data`"),
        (
            "page.canSharePictures",
            "!page.canSharePictures",
            8,
            "canSharePictures",
        ),
    ] {
        let errors = check(&source.replace(from, to)).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].id, "share-file-target");
        assert_eq!(errors[0].span.line, line);
        assert!(errors[0].message.contains(word), "{}", errors[0]);
    }
}

#[test]
fn a_grant_that_windows_cannot_share_leaves_can_share_files_false() {
    let dir = Folder::new();
    let entry = dir.join("app.contract");
    std::fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.words","name":"Words"},"grants":["fs.read app:/cache"]}"#,
    )
    .unwrap();
    let source = r#"type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  action send:
    if page.canShareFiles:
      share(files=["app:/cache/words.csv"])
  view:
    button "Share" press=send
"#;
    let check = |source: &str, host: &str| {
        let (plan, map) = contract::compile_path_source_mapped(&entry, source).unwrap();
        contract::check_plan_target(&plan, host, Some(&map), &entry)
    };
    for host in ["ios", "windows"] {
        check(source, host).unwrap();
    }
    let errors = check(&source.replace("if page", "if !page"), "windows").unwrap_err();
    assert_eq!(errors[0].id, "share-file-target");
}

#[test]
fn native_hosts_refuse_the_files_they_cannot_share_where_they_are_written() {
    let path = std::path::Path::new("app.contract");
    let source = r##"component App:
  state file = "app:/data/notes.txt"
  state cards = ["#card"]
  action send:
    share(text="Notes", files=["app:/data/notes.txt"])
    share(files=["#card", file, "app:/cache/export.txt"])
    share(files=[`app:/data/notes.txt`])
    share(files=cards)
  view:
    button "Share" id="card" press=send
"##;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let paths = ["\"app:/data/", "\"app:/cache/", "`app:/data/"];
    for host in ["ios", "macos", "android"] {
        let words = ["fs.read app:/data", "app.json", "`text=`"];
        let errors = session
            .check_target(path, Some(host), &mut Default::default())
            .err()
            .expect("a share with files that the host cannot read");
        let build = contract::check_plan_target(&plan, host, Some(&map), path).unwrap_err();
        assert_eq!(errors, build);
        assert_eq!(errors.len(), paths.len(), "{errors:?}");
        for ((error, start), line) in errors.iter().zip(paths).zip(5..) {
            assert_eq!(error.span.line, line);
            let text = source.lines().nth(line as usize - 1).unwrap();
            let entry = &text[error.span.col as usize - 1..error.span.end_col as usize - 1];
            assert!(entry.starts_with(start), "{entry}");
            for word in [host].iter().chain(&words) {
                assert!(error.message.contains(word), "{error}");
            }
        }
    }
    let fixed = source
        .replace(r#", files=["app:/data/notes.txt"]"#, "")
        .replace(r#", "app:/cache/export.txt""#, "")
        .replace("`app:/data/notes.txt`", "`${file}`");
    session.set_contract_overlay(path, fixed);
    for host in ["ios", "macos", "android"] {
        session
            .check_target(path, Some(host), &mut Default::default())
            .unwrap();
    }
    // Without an app read grant the native hosts leave the file branch off.
    for host in ["ios", "macos", "android"] {
        for (test, admitted) in [
            ("page.canShareFiles", true),
            (r#"page.platform == "web""#, true),
            ("!page.canShareFiles", false),
            ("page.canSharePictures", false),
        ] {
            let source = r##"type Page = { canShareFiles: bool, canSharePictures: bool, platform: string }
component App:
  view:
    column:
      Idle()
      Card()
component Idle:
  action unused:
    copyText("Hello")
  view:
    text "Idle"
component Card:
  resource page = exactPage() as shape Page
  action send:
    if TEST:
      share(files=["app:/data/notes.txt"])
    else:
      share(files=["#card"])
  view:
    button "Share" id="card" press=send
"##;
            session.set_contract_overlay(path, source.replace("TEST", test));
            let checked = session.check_target(path, Some(host), &mut Default::default());
            assert_eq!(checked.is_ok(), admitted, "{host} {test}");
        }
    }
}

#[test]
fn backdrop_requires_a_dialog_and_a_host_that_paints_it() {
    let path = std::path::Path::new("app.contract");
    let source = r#"style Editor:
  ::backdrop:
    background-color="light-dark(#00000066, #00000099)"
component App:
  view:
    dialog class=Editor aria-label="Editor":
      input aria-label="Draft"
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if host != "tvos" {
            built.unwrap();
            checked.unwrap();
            continue;
        }
        let errors = built.unwrap_err();
        assert_eq!(errors[0].span.line, 3, "{host}: {errors:?}");
        let message = &errors[0].message;
        assert!(message.contains(&format!(
            "`{host}` cannot paint a dialog's `::backdrop` yet"
        )));
        assert!(
            message.contains("target web, iOS, macOS, Android, Linux or Windows"),
            "{message}"
        );
        let checked = checked
            .err()
            .expect("native check must refuse the same declaration");
        assert_eq!(checked[0].span, errors[0].span);
        assert_eq!(checked[0].message, errors[0].message);
    }
    for bad in [
        source.replace("dialog", "view"),
        source.replace("background-color", "opacity"),
        source.replace("light-dark(#00000066, #00000099)", "missing.token"),
    ] {
        let error = contract::compile(&bad).unwrap_err();
        assert_eq!(error.span.line, 3, "{error}");
    }
    let slider = r##"component App:
  view:
    input type="range" aria-label="Gain":
      ::slider-track:
        background-color="#00000066"
"##;
    contract::compile(slider).unwrap();
    let error = contract::compile(&slider.replace("#00000066", "light-dark(#00000066, #00000099)"))
        .unwrap_err();
    assert_eq!(error.span.line, 5, "{error}");
}

#[test]
fn a_native_backdrop_takes_the_colours_that_the_host_reads() {
    let path = std::path::Path::new("app.contract");
    let refused = |color: &str, host: &str| {
        let source = format!("theme:\n  veil=\"light-dark(#00000066, #00000099)\"\n  vivid=\"oklch(0.7 0.2 30)\"\ncomponent App:\n  view:\n    dialog aria-label=\"Editor\":\n      ::backdrop:\n        background-color=\"{color}\"\n      text \"Draft\"\n");
        let (mut plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        // Forma reserves CSS names. A loaded plan can still give a token one.
        if color == "vivid" {
            let name = plan.strings.iter().position(|s| s == "vivid").unwrap();
            plan.strings.set(name, "red");
            assert_eq!(
                exact_core_plan::backdrops::backdrop_color(&plan, "red"),
                None
            );
            plan.strings.set(name, "vivid");
        }
        contract::check_plan_target(&plan, host, Some(&map), path).err()
    };
    for host in ["ios", "macos", "android", "linux", "windows"] {
        for color in ["veil", "#0006", "rgb(0 0 0 / 40%)", "light-dark(red, blue)"] {
            assert_eq!(refused(color, host), None, "{host} {color}");
        }
        for color in ["vivid", "oklch(0.7 0.2 30)", "Canvas"] {
            let errors = refused(color, host).expect(color);
            assert_eq!(errors[0].span.line, 8, "{errors:?}");
            let named = format!("`{host}` cannot read `{color}`");
            assert!(errors[0].message.contains(&named), "{errors:?}");
        }
    }
}

#[test]
fn platform_backdrops_keep_their_fallback_on_every_native_host() {
    let path = std::path::Path::new("app.contract");
    let platform = "-exact-platform-color(ios systemTealColor, macos controlAccentColor, web rgb(1, 2, 3), light-dark(#123456, #abcdef80))";
    for color in [platform, "veil"] {
        let source = format!(
            r#"theme:
  veil="{platform}"
component App:
  view:
    dialog aria-label="Editor" background-color="white":
      ::backdrop:
        background-color="{color}"
      text "Draft"
"#
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
        for target in ["ios", "macos", "android", "linux", "windows", "web"] {
            for sites in [Some(&map), None] {
                contract::check_plan_target(&saved, target, sites, path).unwrap();
            }
        }
        let data = format!(r#"{{"exact-backdrop-color":"{color}"}}"#);
        let backdrop = exact_core_plan::backdrops::backdrop(&saved, &data).unwrap();
        assert_eq!(backdrop.color, Some([0x123456ff, 0xabcdef80]));
        for (host, expected) in [("ios", "systemTealColor"), ("macos", "controlAccentColor")] {
            let (paint, name) =
                exact_core_plan::backdrops::named_backdrop(&saved, &data, host).unwrap();
            assert_eq!(paint, backdrop);
            assert_eq!(name.as_deref(), Some(expected));
        }
    }
}

#[test]
fn ios_notes_system_dimming_only_for_unpainted_backgrounds() {
    for (background, sheet) in [
        (r#""surface""#, false),
        (r##""light-dark(#0000, #111)""##, false),
        (r##"(dark ? "#111" : "#fff")"##, false),
        (r#""clear""#, true),
        (r##"(dark ? "#0000" : "clear")"##, true),
        (r##""light-dark(transparent, #0000)""##, true),
    ] {
        let source = format!(
            r##"theme:
  surface="light-dark(#fff, #111)"
  clear="transparent"
component App:
  state dark = false
  view:
    dialog aria-label="Editor" background-color={background}:
      ::backdrop:
        background-color="#0006"
      text "Draft"
"##
        );
        let (_, map) =
            contract::compile_path_source_mapped("app.contract".as_ref(), &source).unwrap();
        assert_eq!(
            map.backdrop_notes("ios").len(),
            usize::from(sheet),
            "{background}"
        );
    }
}

#[test]
fn each_backdrop_block_has_at_most_one_note() {
    let path = std::path::Path::new("app.contract");
    let notes = |attrs: &str, rows: &str, host: &str| {
        let source = format!("component App:\n  view:\n    dialog {attrs} aria-label=\"Editor\":\n      ::backdrop:\n{rows}      text \"Draft\"\n");
        let (_, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        let notes = map.backdrop_notes(host).into_iter();
        notes.map(|(at, text)| (at.line, text)).collect::<Vec<_>>()
    };
    let color = "        background-color=\"#0006\"\n";
    let both = &format!("{color}        backdrop-filter=\"blur(8px)\"\n");
    for (attrs, rows, host, line, word) in [
        ("", both.as_str(), "linux", 6, "does not blur"),
        ("background-color=\"#0000\"", both, "ios", 5, "page sheet"),
        (
            "background-color=\"white\" navigationDetent=\"medium\"",
            both,
            "ios",
            5,
            "page sheet",
        ),
        ("", both, "ios", 5, "page sheet"),
        ("", both, "macos", 5, "sheets"),
        ("popover=\"auto\"", both, "macos", 5, "popover"),
        ("role=\"alertdialog\"", both, "ios", 5, "alert"),
        ("popover=\"auto\"", both, "ios", 5, "popover"),
        ("role=\"alertdialog\"", both, "android", 5, "own dimming"),
        ("popover=\"auto\"", both, "android", 5, "popover"),
        ("popover=\"auto\"", both, "linux", 5, "does not blur"),
    ] {
        let found = notes(attrs, rows, host);
        assert_eq!(found.len(), 1, "{host} {attrs}: {found:?}");
        assert!(found[0].0 == line && found[0].1.contains(word), "{found:?}");
    }
    assert_eq!(notes("background-color=\"white\"", both, "ios"), []);
    for (rows, host) in [(color, "linux"), (both, "android"), (both, "web")] {
        assert_eq!(notes("", rows, host), [], "{host}");
    }
}

#[test]
fn native_preflight_sees_the_arm_that_the_plan_omits() {
    let path = std::path::Path::new("app.contract");
    let source = r#"component App
  view
    column
      Panel(shown=false)
component Panel(shown: bool)
  view
    if shown:
      input type="range" aria-label="Volume"
    else:
      text "Quiet"
"#;
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let contract::PortCompiled::Ordinary(plan, map) = session
        .check_target(path, Some("android"), &mut Default::default())
        .unwrap()
    else {
        panic!("expected an ordinary plan");
    };
    let has_input = |plan: &exact_plan::Plan, map: &contract::SourceMap| {
        (0..plan.nodes.len()).any(|i| map.node(i).is_some_and(|(_, (span, _))| span.line == 8))
    };
    assert!(has_input(&plan, &map));
    let (published, sites) = session.compile_path_mapped(path).unwrap();
    assert!(!has_input(&published, &sites));

    let dialog = source.replace(
        r#"input type="range" aria-label="Volume""#,
        "dialog aria-label=\"Edit\":\n        ::backdrop:\n          background-color=\"Canvas\"\n        text \"Edit\"",
    );
    session.set_contract_overlay(path, dialog);
    let errors = session
        .check_target(path, Some("windows"), &mut Default::default())
        .err()
        .expect("Windows cannot read Canvas as a backdrop colour");
    assert_eq!(errors[0].span.line, 10);
    assert!(errors[0].message.contains("::backdrop"));
}

#[test]
fn labelled_controls_follow_their_row_titles() {
    use exact_engine_api::{Engine, Event, Verdict, Viewport};
    use exact_scene::{Acknowledgement, Snapshot};

    let source = include_str!("../../../semantics/corpus/views/labelled-controls.contract");
    let plan = contract::compile(source).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let first = engine.take_revision().unwrap().unwrap();
    scene.apply(&first).unwrap();
    let tree = engine.style_snapshot().unwrap();
    let node = |id: &str| tree.find_by_test_id(id).unwrap();
    let check = |scene: &Snapshot, switch: &str, field: &str| {
        for (id, expected) in [
            ("switch", switch),
            ("menu", "Units"),
            ("edit", "Notifications"),
            ("field", field),
            ("slider", "Volume"),
        ] {
            assert_eq!(scene.name(node(id)).as_deref(), Some(expected), "{id}");
        }
    };
    check(&scene, "Reminders", "Name Profile");

    let h = first.header;
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    let edit = Event::Press { node: node("edit") };
    assert_eq!(engine.post(edit), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let update = engine.take_revision().unwrap().unwrap();
    scene.apply(&update).unwrap();
    check(&scene, "Daily reminders", "Name");
}

#[test]
fn textarea_keyboard_dismissal_is_for_ios_and_ignored_on_the_web() {
    let path = std::path::Path::new("app.contract");
    let source = r#"component App:
  state definition = "Acorn"
  view:
    scroll height=300 keyboardDismissMode="on-drag":
      input bind=definition aria-label="Word"
      textarea bind=definition keyboardDismissMode="interactive" aria-label="Definition"
"#;
    let compile = |source: &str| contract::compile_path_source_mapped(path, source).unwrap();
    let (plan, map) = compile(source);
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    // The drag of a scroller around a field needs no text view.
    let (scroller, _) = compile(&source.replace("keyboardDismissMode=\"interactive\" ", ""));
    for &host in contract::MODULE_TARGETS {
        contract::check_plan_target(&scroller, host, None, path).unwrap();
        let checked = session.check_target(path, Some(host), &mut Default::default());
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        for (result, line) in [(checked.map(drop), 6), (built, 6), (saved, 0)] {
            if matches!(host, "ios" | "web") {
                result.unwrap();
                continue;
            }
            let errors = result.unwrap_err();
            assert_eq!(errors.len(), 1, "{host}: {errors:?}");
            assert_eq!(errors[0].span.line, line, "{host}");
            for word in [host, "textarea", "keyboardDismissMode", "Omit", "blur()"] {
                assert!(errors[0].message.contains(word), "{}", errors[0]);
            }
        }
    }
}

#[test]
fn keyed_child_reads_follow_the_key_until_removal() {
    use exact_core_engine::CoreEngine;
    use exact_engine_api::{Answered, Engine, Question, Reply, Verdict, Viewport};

    let source = r#"source load() -> string:
  url "https://example.invalid/item"

component App:
  state ids = [1, 2]
  action swap:
    ids = [2, 1]
  action pop:
    ids = [2]
  action reopen:
    ids = [1, 2]
  view:
    column:
      for id in ids key=id:
        Item(id=id)
      button "Swap" press=swap testId="swap"
      button "Pop" press=pop testId="pop"
      button "Reopen" press=reopen testId="reopen"

component Item(id: number):
  resource name = load() as shape string
  action again:
    refresh name
  view:
    match name:
      case Ok(value):
        text value testId=`item-${id}`
      case Failed(error):
        button "Retry" press=again testId=`retry-${id}`
      case Pending:
        text name testId=`item-${id}`
"#;
    let plan = contract::compile(source).unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut engine = exact_runner::from_plan_viewport(plan, 1, viewport).unwrap();
    let text = |engine: &mut CoreEngine, id: &str| {
        let q = Question::Find { test_id: id.into() };
        let Answered::Node(Some(node)) = engine.sync(q).unwrap() else {
            panic!("missing {id}")
        };
        let Answered::Texts(words) = engine.sync(Question::Text { node }).unwrap() else {
            panic!("missing text for {id}")
        };
        words.join("")
    };
    let press = |engine: &mut CoreEngine, id| {
        engine
            .dispatch_test_id_event(id, exact_plan::EventKind::Press, None)
            .unwrap()
    };
    let reply = |value| Reply::Response {
        status: 200,
        headers: vec![],
        body: format!(r#""{value}""#).into_bytes(),
    };
    engine.open("/").unwrap();
    let work = engine.take_work();
    let [one, two] = work.as_slice() else {
        panic!("{work:?}")
    };
    assert_eq!(one.url, two.url);
    press(&mut engine, "swap");
    assert!(engine.take_work().is_empty());
    let failed = Reply::Response {
        status: 500,
        headers: vec![],
        body: vec![],
    };
    assert_eq!(engine.deliver(&one.capability, failed), Verdict::Accepted);
    assert_eq!(
        engine.deliver(&two.capability, reply("two")),
        Verdict::Accepted
    );
    press(&mut engine, "reopen");
    assert!(engine.take_work().is_empty());
    press(&mut engine, "retry-1");
    let retry = engine.take_work();
    let [again] = retry.as_slice() else {
        panic!("{retry:?}")
    };
    assert_eq!(text(&mut engine, "item-2"), "two");
    assert_eq!(text(&mut engine, "item-1"), "");
    press(&mut engine, "pop");
    assert_eq!(engine.take_cancelled(), [again.capability.ticket()]);
    press(&mut engine, "reopen");
    let fresh = engine.take_work();
    let [new] = fresh.as_slice() else {
        panic!("{fresh:?}")
    };
    assert_eq!(
        engine.deliver(&again.capability, reply("late")),
        Verdict::Cancelled
    );
    assert_eq!(text(&mut engine, "item-1"), "");
    assert_eq!(
        engine.deliver(&new.capability, reply("new")),
        Verdict::Accepted
    );
    assert_eq!(text(&mut engine, "item-1"), "new");
    assert_eq!(text(&mut engine, "item-2"), "two");
    press(&mut engine, "pop");
    press(&mut engine, "reopen");
    assert_eq!(engine.take_work().len(), 1);
    assert_eq!(text(&mut engine, "item-1"), "");
}

#[test]
fn cancel_local_requires_a_host_that_removes_reminders() {
    let path = std::path::Path::new("tests/fixtures/standard_modules/reminders.contract");
    let source = r#"use cancelLocal as dismiss from "@exact/notifications"
component App:
  action clear:
    dismiss(id="one")
  view:
    button "Clear" press=clear
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    for host in ["ios", "macos", "android", "linux"] {
        contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
    }
    let errors = contract::check_plan_target(&plan, "web", Some(&map), path).unwrap_err();
    assert!(errors[0].message.contains("cancelLocal"), "{errors:?}");
}

#[test]
fn supported_hosts_stack_the_two_texts_of_a_native_button() {
    let path = std::path::Path::new("grade.contract");
    let check = |button: &str| {
        let source = format!(
            "component App:\n  state next = \"10 minutes\"\n  action grade:\n    next = \"\"\n  view:\n{button}\ncomponent Line:\n  props:\n    value: string\n  view:\n    text value\n"
        );
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        let refusals = ["web", "ios", "macos", "android", "linux", "windows"].map(|host| {
            let errors = contract::check_plan_target(&plan, host, Some(&map), path)
                .err()
                .unwrap_or_default();
            assert!(errors
                .iter()
                .all(|e| e.message.contains("cannot stack them")));
            errors.len()
        });
        (exact_core_plan::button_subtitles(&plan), refusals)
    };
    let stacks = (true, [0, 0, 0, 1, 1, 0]);
    for button in [
        "    button press=grade flex-direction=\"column\":\n      text \"Good\"\n      text next\n",
        "    button press=grade flex-direction=(next == \"\" ? \"row\" : \"column\"):\n      text \"Good\"\n      if next != \"\":\n        text next\n",
        "    button press=grade flex-direction=\"column\":\n      Line(value=\"Good\")\n      Line(value=next)\n",
    ] {
        assert_eq!(check(button), stacks, "{button}");
    }
    for button in [
        "    button press=grade:\n      text \"Good\"\n      text next\n",
        "    button press=grade flex-direction=\"column\":\n      image \"symbol:close\"\n      text \"Good\"\n",
        "    button press=grade appearance=\"none\" flex-direction=\"column\":\n      text \"Good\"\n      text next\n",
    ] {
        assert_eq!(check(button), (false, [0; 6]), "{button}");
    }
    // What the hosts would stack in another way is no native button's face.
    for (direction, second, refused) in [
        (
            "(next == \"\" ? \"column\" : \"column-reverse\")",
            "",
            "`flex-direction` is `row` or `column`",
        ),
        (
            "\"column\"",
            " display=\"none\"",
            "`text` takes no `display`",
        ),
    ] {
        let source = format!(
            "component App:\n  state next = \"10 minutes\"\n  action grade:\n    next = \"\"\n  view:\n    button press=grade buttonStyle=\"bordered\" flex-direction={direction}:\n      text \"Good\"\n      text next{second}\n"
        );
        let error = contract::compile(&source).unwrap_err().to_string();
        assert!(error.contains(refused), "{error}");
    }
    let menu = "    column:\n      button \"More\" popovertarget=\"more\"\n      column id=\"more\" popover=\"auto\" role=\"menu\":\n        button press=grade flex-direction=\"column\":\n          text \"Good\"\n          text next\n";
    assert_eq!(
        check(&menu.replace(" role=\"menu\"", "")),
        stacks,
        "a panel"
    );
    assert_eq!(
        check(menu).1,
        [0; 6],
        "a menu shows it as the row's subtitle"
    );
}
