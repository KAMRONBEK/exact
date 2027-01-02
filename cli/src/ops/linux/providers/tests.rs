use super::*;
use crate::ops::linux;

#[test]
fn an_app_links_the_search_for_nearby_services() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/local-network/tests");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in ["app.json", "app.contract"] {
        fs::copy(fixture.join("speakers").join(file), root.join(file)).unwrap();
    }
    let (app, plan, _) = linux::compile(root, false, None).unwrap();
    let recommended = linux::recommends(&app.images, &plan);
    assert_eq!(recommended, "Recommends: avahi-daemon\n");
    let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
    sources.main(b"");
    let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
    assert!(main.contains("Package::nearby_services(include_bytes!(\"nearby.json\"))"));
    assert!(sources.stage.files.contains_key(NEARBY));
    let source = "src/providers/nearby.rs";
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/linux");
    assert!(sdk.join(source).exists());
    let id = local::local_network::PACKAGE_ID;
    binds_installed_source(&mut sources, root, id, source);
}

/// The app of the guide, and one that also has reminders.
#[test]
fn an_app_links_the_login_item() {
    let guide = include_str!("../../../../../docs/site/pages/platforms/linux.md");
    let section = guide.split_once("\n## Open at login\n").unwrap().1;
    let example = section.split_once("```contract\n").unwrap().1;
    let menu = example.split_once("```").unwrap().0;
    let reminders = menu
        .replace(
            "component App:",
            "use cancelLocal from \"@exact/notifications\"\ncomponent App:",
        )
        .replace("    focus()", "    focus()\n    cancelLocal(id=\"one\")");
    let deliver = r#", "@exact/notifications"], "grants": ["notifications.deliver""#;
    for (source, packages, service) in [
        (menu, "", "desktop\""),
        (&*reminders, deliver, "\"notifications\""),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let manifest = format!(
            r#"{{"app":{{"id":"org.example.tray","name":"My \"tray\""}},"packages":["@exact/login-item"{packages}]}}"#
        );
        fs::write(root.join("app.json"), manifest).unwrap();
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = linux::compile(root, false, None).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        let (features, _) = linked(&sources, &app, &plan);
        assert!(features.contains(service), "{features}");
        assert!(features.contains("\"login-item") && features.contains("\"tray"));
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        let package = r#"Package::login_item(include_bytes!("login.json"), "org.example.tray", "My \"tray\"")?"#;
        assert!(main.contains(package), "{main}");
        if packages.is_empty() {
            let id = local::login_item::PACKAGE_ID;
            let host = root.join("linux-sdk/host/linux");
            let portal = host.join("src/portal.rs");
            fs::create_dir_all(host.join("src")).unwrap();
            fs::write(&portal, "").unwrap();
            binds_installed_source(&mut sources, root, id, "src/providers/login.rs");
            fs::write(&portal, "+portal").unwrap();
            sources.bind_standard(&host).unwrap();
            let release: local::Release =
                serde_json::from_slice(&sources.stage.files["src/release.json"]).unwrap();
            let digest = exact_module_schema::digest::sha256_hex(b"replacement+portal");
            assert_eq!(release.implementations[id], digest);
        }
    }
}

/// A device collection, alone and beside reminders or `app.ts`, and an account.
#[test]
fn a_collection_links_the_login_item() {
    let fixture = contract::root::checkout().join("modules/packages/login-item/tests/notes");
    let notes = contract::root::checkout().join("apps/notes/release");
    let read = |root: &Path, file: &str| fs::read_to_string(root.join(file)).unwrap();
    let device = read(&fixture, "app.contract");
    let import = "use cancelLocal from \"@exact/notifications\"\ntype Note";
    let reminders = device.replacen("type Note", import, 1).replacen(
        "    write notes",
        "    cancelLocal(id=\"one\")\n    write notes",
        1,
    );
    let commands = device.replacen("      button \"Add", "      button title=\"Tea\" \"Add", 1);
    let tea = "  resource tea = trimmed(\" Tea \") as shape string else empty()\n  action add:";
    let script = device
        .replacen("  action add:", tea, 1)
        .replacen("title=\"Tea\"", "title=tea", 1);
    let account = read(&notes, "app.contract")
        .replacen(
            "component ",
            "use loginItem, LoginItem from \"@exact/login-item\"\ncomponent ",
            1,
        )
        .replacen(
            "  action add:",
            "  resource login = loginItem() as shape LoginItem\n  action add:",
            1,
        );
    let own = read(&fixture, "app.json");
    let signs_in = read(&notes, "app.json");
    let login = local::login_item::PACKAGE_ID;
    let scripts = exact_js_ts_build::Tools::resolve().is_ok();
    for (source, manifest, more, features, lock) in [
        (
            &device,
            &own,
            "",
            r#"desktop", "origin"#,
            "origin-Provider.lock",
        ),
        (
            &commands,
            &own,
            "",
            r#"desktop", "commands", "origin"#,
            "commands-origin-Provider.lock",
        ),
        (
            &reminders,
            &own,
            local::NOTIFICATIONS,
            r#"desktop", "notifications", "origin"#,
            "origin-Provider.lock",
        ),
        (
            &script,
            &own,
            "app.ts",
            r#"desktop", "script", "origin"#,
            "script-origin-Provider.lock",
        ),
        (
            &account,
            &signs_in,
            "",
            r#"reads", "commands", "account"#,
            "commands-account-Provider.lock",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        manifest["packages"] = serde_json::json!([login]);
        if more == local::NOTIFICATIONS {
            manifest["packages"] = serde_json::json!([login, more]);
            manifest["grants"] = serde_json::json!(["notifications.deliver"]);
        }
        if more == "app.ts" {
            if !scripts {
                continue;
            }
            write("app.ts", "export const trimmed = (s: string) => s.trim();");
        }
        write("app.json", &manifest.to_string());
        write("app.contract", source);
        let (app, plan, _) = linux::compile(root, false, None).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::Providers);
        linux::tests::open(&app, &plan, root).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        let linked = linked(&sources, &app, &plan);
        assert_eq!(
            linked,
            (format!(r#"{features}", "login-item"#), lock.to_owned())
        );
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        assert!(main.contains("Package::login_item("), "{main}");
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |file: &str, text: &str| fs::write(root.join(file), text).unwrap();
    fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
    write("modules/meter/linux/lib.rs", "// boundary double");
    let module = "module:\n  async read(name: string) -> string\n";
    write("modules/meter/module.contract", module);
    for (source, manifest, kind) in [
        (device, own, "a collection"),
        (account, signs_in, "an account"),
    ] {
        let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        manifest["packages"] = serde_json::json!([login, "local/meter"]);
        write("app.json", &manifest.to_string());
        let source = source
            .replacen("component ", "use read from \"local/meter\"\ncomponent ", 1)
            .replacen(
                "  action add:\n",
                "  mutation reading as shape string\n  action add:\n    send reading = read(name=\"a\")\n",
                1,
            );
        write("app.contract", &source);
        let reason = linux::compile(root, false, None).err().unwrap();
        assert_eq!(reason, format!("To use the login item in an app with {kind} on Linux, omit other native modules and views."));
    }
}

#[test]
fn a_collection_links_the_login_item_with_compiled_code_and_refuses_network_requests() {
    let source = r#"use setLoginItem, LoginItem from "@exact/login-item"
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  mutation saved as shape LoginItem
  action enable:
    send saved = setLoginItem(enabled=true)
  view:
    column:
      button "Open at login" press=enable
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;
    let device = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    let compiled = source
        .replace(
            "  mutation saved",
            "  resource total = counted() as shape number\n  mutation saved",
        )
        .replace("\"Open at login\"", "`Open at login ${total}`");
    let rust = r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: counted);
impl App {
    async fn counted(&self) -> Result<f64, Error> { Ok(1.0) }
}
"#;
    let named = device.replace("}}", "},\"packages\":[\"@exact/login-item\"]}");
    for script in [false, true] {
        if script && exact_js_ts_build::Tools::resolve().is_err() {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("app.json"), &named).unwrap();
        fs::write(root.join("app.rs"), rust).unwrap();
        let mut source = compiled.clone();
        if script {
            fs::write(
                root.join("app.ts"),
                "export const trimmed = (s: string) => s.trim();",
            )
            .unwrap();
            source = source.replace(
                "  mutation saved",
                "  resource tidy = trimmed(\"Tea\") as shape string else empty()\n  mutation saved",
            );
        }
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = linux::compile(root, false, None)
            .unwrap_or_else(|reason| panic!("app.ts {script}: {reason}"));
        assert_eq!(app.app_code.as_ref().unwrap().sources, ["counted"]);
        linux::tests::open(&app, &plan, root).unwrap();
    }

    let fetch = source
        .replace(
            "component App:",
            "source count() -> number:\n  url \"https://example.org/count\"\ncomponent App:",
        )
        .replace(
            "  mutation saved",
            "  resource total = count() as shape number\n  mutation saved",
        );
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("app.json"), named).unwrap();
    fs::write(root.join("app.contract"), fetch).unwrap();
    assert_eq!(
        linux::compile(root, false, None).err().unwrap(),
        "To use the login item in an app with a collection on Linux, omit network requests and remote images."
    );
}

/// The status example of the guide (`modules/PACKAGES.md`) with and without its questions.
#[test]
fn only_an_app_that_asks_links_the_permission_read() {
    let fixture = contract::root::checkout().join("modules/packages/notifications/tests/status");
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    let posts = r#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="42", title="Cards ready")
  view:
    button "Remind" press=remind
"#;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    for (source, asks) in [(&*source, true), (posts, false)] {
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = linux::compile(root, false, None).unwrap();
        linux::tests::open(&app, &plan, root).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        let read = "reminders.with_permission(exact_linux::providers::allowed)";
        assert_eq!(main.contains(read), asks, "{main}");
        assert_eq!(main.contains("permission"), asks, "{main}");
        if asks {
            // The answer to a question is part of the release too.
            let host = root.join("linux-sdk/host/linux");
            let part = host.join("src/providers/reminders.rs");
            fs::create_dir_all(part.parent().unwrap()).unwrap();
            fs::write(host.join("src/providers/notifications.rs"), "").unwrap();
            let missing = sources.bind_standard(&host).unwrap_err();
            assert!(missing.contains(part.to_str().unwrap()), "{missing}");
        }
    }
}

#[test]
fn only_an_app_with_a_time_links_the_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let fixture = contract::root::checkout().join("modules/packages/notifications/tests/status");
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    let guide = include_str!("../../../../../docs/site/pages/platforms/linux.md");
    let section = guide.split("## Show a reminder").nth(1).unwrap();
    let example = section.split("```contract\n").nth(1).unwrap();
    let example = example.split("```").next().unwrap();
    let posts = |options: &str| {
        format!(
            r#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="42", title="Cards ready"{options})
  view:
    button "Remind" press=remind
"#
        )
    };
    let daily = posts(", daily=\"08:30\"");
    let once = posts(", at=1");
    for (source, timed) in [
        (&*posts(""), false),
        (&daily, true),
        (&once, true),
        (example, true),
    ] {
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = linux::compile(root, false, None).unwrap();
        linux::tests::open(&app, &plan, root).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        let clock = "exact_linux::providers::schedule::LocalTime";
        let times = format!("reminders.with_times((), {clock}),");
        assert_eq!(main.contains(&times), timed, "{main}");
        assert_eq!(main.contains("schedule"), timed, "{main}");
        if timed {
            // The schedule is part of the release too.
            let host = root.join("linux-sdk/host/linux");
            let part = host.join("src/providers/schedule.rs");
            fs::create_dir_all(part.parent().unwrap()).unwrap();
            fs::write(host.join("src/providers/notifications.rs"), "").unwrap();
            let missing = sources.bind_standard(&host).unwrap_err();
            assert!(missing.contains(part.to_str().unwrap()), "{missing}");
        }
    }
}

#[test]
fn a_refusal_names_the_package_of_an_app_that_only_asks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"use notificationStatus, NotificationStatus from "@exact/notifications"
component App:
  resource permission = notificationStatus() as shape NotificationStatus
  view:
    text permission.state
"#;
    fs::write(root.join("app.contract"), source).unwrap();
    for (key, setting) in [
        ("drawing", r#"{"drawers":["Chart"]}"#),
        ("updates", r#"{"mode":"nextLaunch"}"#),
    ] {
        let manifest = format!(
            r#"{{"app":{{"id":"org.example.notes","name":"Notes"}},"packages":["@exact/notifications"],"grants":["notifications.deliver"],"host":{{"linux":{{"{key}":{setting}}}}}}}"#
        );
        fs::write(root.join("app.json"), manifest).unwrap();
        let reason = linux::compile(root, false, None).err().expect(key);
        let remedy = format!("omit host.linux.{key} from app.json.");
        assert_eq!(
            reason,
            format!("To use @exact/notifications on Linux, {remedy}")
        );
    }
}

#[test]
fn a_window_with_reminders_links_the_browser_for_an_address() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("app.json"), r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#).unwrap();
    for (action, features, lock) in [
        ("", r#"desktop", "notifications"#, "Provider.lock"),
        (
            "\n    openURL(\"https://help.example/\")",
            r#"desktop", "commands", "notifications", "web-links"#,
            "commands-Provider.lock",
        ),
    ] {
        let source = format!("use cancelLocal from \"@exact/notifications\"\ncomponent Notes:\n  action clear:\n    cancelLocal(id=\"one\"){action}\n  view:\n    button \"Clear\" press=clear\n");
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = linux::compile(root, false, None).unwrap();
        let linked = services(&app, &plan, false);
        assert_eq!(linked, (features.to_owned(), lock.to_owned()));
    }
}

/// Alone, and beside a device or an account collection.
#[test]
fn an_app_with_packages_links_the_player_only_if_it_moves_something() {
    let fixture = contract::root::checkout().join("modules/packages/login-item/tests/notes");
    let notes = contract::root::checkout().join("apps/notes/release");
    let read = |root: &Path, file: &str| fs::read_to_string(root.join(file)).unwrap();
    let account = read(&notes, "app.contract").replacen(
        "  action add:",
        "  action add:\n    copyText(\"Tea\")",
        1,
    );
    let alone = "component App:\n  action share:\n    copyText(\"Tea\")\n  view:\n    column gap=8:\n      button \"Share\" press=share\n";
    let own = read(&fixture, "app.json");
    let clipboard = r#"{"app":{"id":"org.example.tea","name":"Tea"}}"#;
    let fade = " opacity=0.5 transition=\"opacity 1s\"";
    let swipe = " gesture=\"swipe(left, knee=56, commit=110)\" swipeleft=ACTION";
    for (source, manifest, takes_gestures) in [
        (alone.to_owned(), clipboard.to_owned(), true),
        (read(&fixture, "app.contract"), own, false),
        (account, read(&notes, "app.json"), false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        manifest["grants"] = serde_json::json!(["clipboard.write"]);
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let (head, view) = source.split_once("  view:\n").unwrap();
        let build = |moves: &str| {
            let view = view.replacen("column gap=8:", &format!("column gap=8{moves}:"), 1);
            let source = format!("{head}  view:\n{view}");
            fs::write(root.join("app.contract"), source).unwrap();
            linux::compile(root, false, None).map(|(app, plan, _)| {
                assert_eq!(app.provider(&plan), api::Provider::Providers);
                linux::tests::open(&app, &plan, root).unwrap();
                linked_for(root, &app, &plan).0.contains("\"package-motion")
            })
        };
        assert_eq!(build(""), Ok(false));
        assert_eq!(build(fade), Ok(true));
        match takes_gestures {
            true => assert_eq!(build(&swipe.replace("ACTION", "share")), Ok(true)),
            false => {
                let refused = build(&swipe.replace("ACTION", "add")).unwrap_err();
                assert!(refused.contains("takes no gesture"), "{refused}");
            }
        }
    }
}
