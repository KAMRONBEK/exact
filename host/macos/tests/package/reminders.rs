//! A saved notification can arrive while the collection is still opening.
use super::*;
use exact_module_schema::local::NOTIFICATIONS;

const ROOMS: &str =
    include_str!("../../../../modules/packages/notifications/tests/rooms/app.contract");

fn room_manifest() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../modules/packages/notifications/tests/rooms/app.json"
    ))
    .unwrap()
}

#[test]
#[ignore = "builds and launches a collection app with a notification center double"]
fn a_saved_room_reminder_opens_after_the_mac_host_starts() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let launch = app.join("modules/double/apple/launch");
    fs::create_dir_all(&launch).unwrap();
    fs::write(
        launch.join("Double.swift"),
        include_str!("ReminderDouble.swift"),
    )
    .unwrap();
    fs::write(app.join("app.contract"), ROOMS).unwrap();
    let mut manifest = room_manifest();
    manifest["launch"] = serde_json::json!(["double"]);
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();

    let built = build_app(&app, &release_in(dir.path().join("out"))).unwrap();
    let run = |steps: &str| {
        let probe = run_probe(
            Command::new(&built.executable)
                .env("REMINDER", dir.path().join("request"))
                .arg("--exact-origin-dir")
                .arg(dir.path().join("data")),
            &dir.path().join("probe.json"),
            Some(steps),
        );
        assert!(probe["script"]["reasons"].is_null(), "{probe}");
        assert!(probe_texts(&probe).contains(&"Room general"), "{probe}");
    };
    run("press:add;wait-for:remind-general:5000;press:remind-general;wait-for:opened-general:5000");
    run("wait-for:opened-general:5000");
}

#[test]
fn a_room_reminder_needs_its_grant_and_the_mac_provider() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    fs::write(&entry, ROOMS).unwrap();
    let mut manifest = room_manifest();
    let config = dir.path().join("app.json");
    fs::write(&config, manifest.to_string()).unwrap();
    let (plan, _) = exact_macos::build::compile_app_plan(dir.path()).unwrap();
    let local = format!("local/{NOTIFICATIONS}");
    assert!(plan.modules.iter().any(|m| plan.str(m.package) == local));
    let errors =
        exact_macos::admit::check_macos_product(&plan, dir.path(), None, true, true, false, false)
            .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("scheduleLocal") && e.message.contains("account")),
        "{errors:?}"
    );
    let ios = contract::compile_path_ported_for_target(&entry, "ios")
        .err()
        .unwrap();
    assert!(
        ios.iter()
            .any(|e| e.message.contains("scheduleLocal") && e.message.contains("collections")),
        "{ios:?}"
    );
    let listener = ROOMS
        .replace("use scheduleLocal", "use scheduleLocal, notificationclick, NotificationEvent")
        .replace("component App:", "component App:\n  state selected = \"\"\n  action receive(e: NotificationEvent):\n    selected = e.id")
        .replace("main width=", "main notificationclick=receive width=");
    for (event, remedy) in [
        ("notificationclick", "tapUrl"),
        ("notificationshow", "standalone app"),
    ] {
        fs::write(&entry, listener.replace("notificationclick", event)).unwrap();
        let error = exact_macos::build::compile_app_plan(dir.path())
            .err()
            .unwrap();
        assert!(
            error.contains(&format!("Remove {event} from the macOS collection"))
                && error.contains(remedy),
            "{error}"
        );
    }
    fs::write(&entry, ROOMS).unwrap();
    manifest["grants"] = serde_json::json!([]);
    fs::write(config, manifest.to_string()).unwrap();
    let error = exact_macos::build::compile_app_plan(dir.path())
        .err()
        .unwrap();
    assert!(error.contains("notifications.deliver"), "{error}");
}

#[test]
fn account_collection_refuses_reminders_and_spotlight_at_build() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../../apps/notes/release/app.json")).unwrap();
    let notes = include_str!("../../../../apps/notes/release/app.contract");
    let reminder = format!("use scheduleLocal from \"{NOTIFICATIONS}\"\n{notes}").replace(
        "  action signOut:",
        "  action signOut:\n    scheduleLocal(id=\"review\", title=\"Review\", daily=\"08:30\")",
    );
    for (source, package, grant, name) in [
        (notes, None, "app.spotlight", "app.spotlight"),
        (
            reminder.as_str(),
            Some(NOTIFICATIONS),
            "notifications.deliver",
            "scheduleLocal",
        ),
    ] {
        manifest["packages"] = serde_json::json!(package.as_slice());
        manifest["grants"] = serde_json::json!([grant]);
        fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
        fs::write(&entry, source).unwrap();
        let contract::PortCompiled::Collection(compiled) =
            contract::compile_path_ported_for_target(&entry, "macos").unwrap()
        else {
            panic!()
        };
        let error = exact_macos::admit::admit_collection(&compiled).unwrap_err();
        assert!(error.contains(name) && error.contains("account"), "{error}");
    }
}

#[test]
#[ignore = "opens two room windows through the Spotlight delegate"]
fn spotlight_reuses_the_window_of_a_collection_row() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let launch = app.join("modules/double/apple/launch");
    fs::create_dir_all(&launch).unwrap();
    fs::write(
        launch.join("Double.swift"),
        include_str!("SpotlightLaunch.swift"),
    )
    .unwrap();
    let library = app.join("modules/library");
    fs::create_dir_all(library.join("apple")).unwrap();
    fs::write(
        library.join("module.contract"),
        "module:\n  requires app.spotlight\n  async indexRoom(id: string, title: string) -> unit\n  async removeRoom(id: string) -> unit\n",
    )
    .unwrap();
    // Keep the test's items out of the system index.
    let provider =
        include_str!("RoomLibrary.swift").replace("CSSearchableIndex.default()", "TestIndex()");
    fs::write(
        library.join("apple/Library.swift"),
        provider
            + r#"
struct TestIndex {
  let directory = URL(fileURLWithPath: ProcessInfo.processInfo.environment["INDEX"]!)
  func indexSearchableItems(_ items: [CSSearchableItem]) async throws {
    for item in items {
      let file = directory.appendingPathComponent(item.uniqueIdentifier)
      try item.attributeSet.title!.write(to: file, atomically: true, encoding: .utf8)
    }
  }
  func deleteSearchableItems(withIdentifiers ids: [String]) async throws {
    for id in ids { try FileManager.default.removeItem(at: directory.appendingPathComponent(id)) }
  }
}
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("room-search.contract"),
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.roomsearch", "name": "Rooms"},
        "packages": ["local/library"],
        "grants": ["app.spotlight"],
        "launch": ["double"]
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let built = build_app(&app, &release_in(dir.path().join("out"))).unwrap();
    let log = dir.path().join("result");
    let mut cmd = Command::new(&built.executable);
    let index = dir.path().join("index");
    fs::create_dir(&index).unwrap();
    cmd.env("INDEX", index);
    cmd.args(["--exact-background", "--exact-origin-dir"])
        .arg(dir.path().join("data"))
        .stdout(fs::File::create(&log).unwrap());
    assert!(run_probe_command(&built.executable, &mut cmd).success());
    assert!(fs::read_to_string(log).unwrap().contains("reused"));
}
