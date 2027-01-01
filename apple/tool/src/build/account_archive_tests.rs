use super::*;

#[path = "kept_recipe_tests.rs"]
mod kept_recipes;

#[test]
fn an_account_origin_carries_each_stream_format() {
    for (address, accept, format) in [
        ("https://feed.example", "", "0"),
        (
            "https://feed.example",
            "  header \"Accept\" \"application/x-ndjson\"\n",
            "1",
        ),
        ("wss://feed.example", "", "socket"),
    ] {
        let app = account_app_with(&[
            ("http://127.0.0.1:8787/api/me", address),
            (
                "  header \"Authorization\"",
                &format!("{accept}  header \"Authorization\""),
            ),
            (
                "  action signIn:",
                "  action record:\n    draft = profile.subject\n  action signIn:",
            ),
        ]);
        edit_manifest(
            app.path(),
            "event_streams",
            serde_json::json!({"profile":{"on_event":"record"}}),
        );
        if format == "socket" {
            edit_manifest(
                app.path(),
                "grants",
                serde_json::json!(["net.websocket wss://feed.example"]),
            );
        }
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let action = BuildAction::LinkPath {
            core: true,
            out: None,
        };
        let (own, admitted) =
            admit(app.path(), &manifest, action, Options::release(false)).unwrap();
        let origin = admitted.origin.unwrap();
        assert!(!own.is_core() && origin.account.is_some());
        assert_eq!(
            origin.account_streams,
            format!("profile record - - 60000 0 {format}")
        );
    }
}

#[test]
fn account_archive_folders_distinguish_stream_rows_and_readers_on_both_hosts() {
    let app = account_app(true);
    let dir = app.path();
    let (_, origin) = origin::compile_for_build(
        None,
        &dir.join("app.contract"),
        origin::Target::Standalone(dir, false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let mut origin = origin.unwrap();
    let mut folders = |(rows, modes, dials): (&str, bool, bool)| {
        origin.archive.code.theme_modes = modes;
        origin.archive.code.dials = dials;
        origin.account_streams = rows.into();
        let archive =
            origin_product::account_archive("rust", origin.archive, &origin, &Default::default());
        let (_, args) = delivery::archive_command(
            catalogue::target(true),
            "account-origin",
            Some(archive),
            false,
        )
        .unwrap();
        let at = args.iter().position(|s| s == "--target-dir").unwrap();
        let ios = PathBuf::from(&args[at + 1]);
        let plan = CoreArchivePlan {
            piece: "account-origin".into(),
            catalogue: "rust".into(),
            event_streams: rows.into(),
            ..Default::default()
        };
        let mac = origin_product::target_directory(
            dir,
            origin.archive,
            false,
            &plan,
            &origin_product::target_flags(&plan),
        );
        [ios, mac]
    };
    let choices = [
        ("", false, false),
        ("", true, false),
        ("", false, true),
        ("", true, true),
        ("profile record - - 60000 0 0", false, false),
        ("profile record - - 60000 1 0", false, false),
        ("profile record - - 60000 0 socket", false, false),
    ];
    let paths = choices.map(&mut folders);
    assert_eq!(paths, choices.map(folders));
    let distinct = [0, 1].map(|host| {
        paths
            .iter()
            .map(|pair| &pair[host])
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    });
    assert_eq!(distinct, [choices.len(); 2], "{paths:?}");
}

#[test]
fn password_products_select_a_native_sheet_and_no_callback_scheme() {
    let app = account_app(true);
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["auth"] = serde_json::from_str(include_str!(
        "../../../../contract/tests/fixtures/account/password-auth.json"
    ))
    .unwrap();
    manifest["auth"]["tokenRequest"] = serde_json::json!({
        "format":"json", "usernameField":"email", "subjectField":"user.id", "headers":{"apikey":"public-key"}
    });
    fs::write(&path, manifest.to_string()).unwrap();
    let plan = collection(app.path()).unwrap();
    let (_, origin) = origin::compile_for_build(
        None,
        &app.path().join("app.contract"),
        origin::Target::Standalone(app.path(), false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let mut args = Vec::new();
    link(&mut args, true, origin.as_ref(), true).unwrap();
    assert_eq!(args, ["-framework", "Security"]);
    for (ios, field) in [
        (true, "isSecureTextEntry = true"),
        (false, "NSSecureTextField"),
    ] {
        let account = select_for(app.path(), &plan, ios).unwrap().unwrap();
        assert_eq!(account.callback_scheme(), None);
        let (line, grant) = account.record.split_once('\n').unwrap();
        assert_eq!(grant, "auth.access_token");
        let json = line.strip_prefix("password ").unwrap();
        let config: exact_auth_oauth::AuthConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.grant, exact_auth_oauth::Grant::Password);
        assert_eq!(
            serde_json::to_value(config.token_request).unwrap(),
            manifest["auth"]["tokenRequest"]
        );
        let swift = hooks(&account.record, false, &mut String::new(), ios);
        assert!(swift.contains(field));
        assert!(!swift.contains("startAuthSignIn("));
    }
}

#[test]
fn route_motion_and_restoration_select_both_origin_archives_and_their_cache_folders() {
    let (_, _, origin) = account_build();
    let out = tempfile::tempdir().unwrap();
    let target = catalogue::target(true);
    for enabled in [false, true] {
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.route_motion = enabled;
        hooks.owner.insets.opening_display = enabled;
        hooks.state_only_scene = !enabled;
        let (_, ordinary) = origin_product::command(
            out.path(),
            (target, false),
            ("rust-native", "shown"),
            (false, origin.archive, &hooks),
        )
        .unwrap();
        let archive =
            origin_product::account_archive("rust-native", origin.archive, &origin, &hooks);
        let (_, account) =
            delivery::archive_command(target, "account-origin", Some(archive), false).unwrap();
        assert_eq!(
            account
                .iter()
                .any(|arg| arg.contains("exact_account_display")),
            enabled
        );
        for args in [ordinary, account] {
            let at = args.iter().position(|arg| arg == "--target-dir").unwrap();
            let folder = Path::new(&args[at + 1])
                .file_name()
                .unwrap()
                .to_str()
                .unwrap();
            assert_eq!(folder.contains("-route-motion"), enabled);
            assert_eq!(folder.contains("-restore"), !enabled);
            assert_eq!(
                args.iter()
                    .any(|arg| arg.contains("exact_restoration_state")),
                !enabled
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_route_motion")),
                enabled
            );
        }
    }
}

#[test]
fn account_actor_archives_distinguish_source_lists() {
    let app = account_app(true);
    let (_, origin) = origin::compile_for_build(
        None,
        &app.path().join("app.contract"),
        origin::Target::Standalone(app.path(), false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let mut origin = origin.unwrap();
    let mut command = |name: &str, app_socket: bool| {
        origin.account_actor = vec!["visit".into(), name.into()];
        let hooks = swift_hooks::SwiftHooks {
            app_socket,
            ..Default::default()
        };
        let archive = origin_product::account_archive("rust", origin.archive, &origin, &hooks);
        let (_, args) = delivery::archive_command(
            catalogue::target(true),
            "account-origin",
            Some(archive),
            true,
        )
        .unwrap();
        let at = args.iter().position(|s| s == "--target-dir").unwrap();
        let plan = CoreArchivePlan {
            piece: "account-origin".into(),
            data_actor: origin.account_actor.clone(),
            app_socket,
            ..Default::default()
        };
        let mac = origin_product::target_directory(app.path(), origin.archive, false, &plan, &[]);
        (args[at + 1].clone(), args, mac)
    };
    let first = command("add", false);
    let second = command("remove", false);
    let socket = command("add", true);
    assert_ne!(first.0, socket.0);
    assert_ne!(first.2, socket.2);
    assert!(socket.1.iter().any(|arg| arg == "account-sockets"));
    assert!(!first.1.iter().any(|arg| arg == "account-sockets"));
    assert_ne!(first.0, second.0);
    assert_ne!(first.2, second.2);
    for (args, name) in [(first.1, "add"), (second.1, "remove")] {
        assert!(args.contains(&format!("env.EXACT_DATA_ACTOR.value=\"visit\\n{name}\"")));
        assert!(args.contains(&"env.EXACT_DATA_ACTOR.force=true".into()));
    }
}

#[test]
fn choice_readers_have_matching_session_and_collection_archives() {
    use crate::build::{
        prebuilt::{Recipe, ResidentKind},
        session_archive::SessionArchive,
    };
    let (_, _, origin) = account_build();
    let out = tempfile::tempdir().unwrap();
    let target = catalogue::target(true);
    for (view, needs_keys) in [
        ("button \"Tea\"", false),
        ("column role=\"listbox\":\n      text \"Tea\"", false),
        (
            "column role=\"listbox\":\n      text \"Tea\" role=\"option\"",
            false,
        ),
        (
            "column role=\"listbox\":\n      button \"Tea\" role=\"option\"",
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.select_event_fields(&plan, false);
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        assert_eq!(hooks.choice_keys, needs_keys, "Swift reader for {view}");
        assert_eq!(archive.choice_keys, needs_keys, "session reader for {view}");
        let (_, _, session) = archive.recipe("out", target, "rust-native", "session");
        let (_, local) = origin_product::command(
            out.path(),
            (target, false),
            ("rust-native", "shown"),
            (false, origin.archive, &hooks),
        )
        .unwrap();
        let account =
            origin_product::account_archive("rust-native", origin.archive, &origin, &hooks);
        let (_, remote) =
            delivery::archive_command(target, "account-origin", Some(account), false).unwrap();
        for (kind, args) in [("session", session), ("local", local), ("account", remote)] {
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_choice_keys")),
                needs_keys,
                "{kind} archive for {view}"
            );
        }
    }
    assert!(Recipe::new(ResidentKind::Core)
        .rust_flags(true, None)
        .contains("exact_choice_keys"));
}

#[test]
fn ios_collections_link_the_destination_only_for_measuring_views() {
    let account = account_app_with(&[(
        "      button \"Sign in\"",
        "      wrap-field width=130\n      button \"Sign in\"",
    )]);
    let local = tempfile::tempdir().unwrap();
    fs::write(
        local.path().join("app.json"),
        r#"{"app":{"id":"test.wrap","name":"Wrap"}}"#,
    )
    .unwrap();
    fs::write(
        local.path().join("app.contract"),
        r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  view:
    column:
      wrap-field width=130
      list virtualized=true height=240 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.id
"#,
    )
    .unwrap();
    let target = catalogue::target(true);
    let mut missing = Vec::new();
    for dir in [local.path(), account.path()] {
        edit_manifest(dir, "modules", serde_json::json!(["wrap-field"]));
        let manifest = contract::Manifest::read(dir).unwrap();
        let modules = dir.join("modules/apple");
        fs::create_dir_all(&modules).unwrap();
        for measure in [false, true] {
            let fit = if measure { "(measureAtWidth: fit)" } else { "" };
            fs::write(
                modules.join("Field.swift"),
                format!("Field.factory{fit} {{ _, events in Field(events) }}"),
            )
            .unwrap();
            let action = BuildAction::LinkPath {
                core: true,
                out: None,
            };
            let (own, admitted) = admit(dir, &manifest, action, Options::release(true)).unwrap();
            let origin = admitted.origin.unwrap();
            let ((plan, _), _, _) = admitted.compiled.unwrap();
            let mut hooks = swift_hooks::SwiftHooks::default();
            hooks.select_plan_readers(&plan, &own, false);
            let mut header = String::new();
            own.link_measurements(
                false,
                Some(&origin),
                None,
                false,
                &mut Vec::new(),
                &mut header,
                &mut String::new(),
            );
            let symbol = format!("{}native_destination", origin.view_prefix());
            assert_eq!(header.contains(&symbol), measure);
            let (_, args) = if origin.account.is_some() {
                let archive =
                    origin_product::account_archive("rust-native", origin.archive, &origin, &hooks);
                delivery::archive_command(target, "account-origin", Some(archive), false).unwrap()
            } else {
                origin_product::command(
                    dir,
                    (target, false),
                    ("rust-native", "shown"),
                    (false, origin.archive, &hooks),
                )
                .unwrap()
            };
            let folder = &args[args.iter().position(|arg| arg == "--target-dir").unwrap() + 1];
            if args.iter().any(|arg| arg.contains("exact_native_measure")) != measure
                || folder.contains("-native-measure") != measure
            {
                missing.push(symbol);
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
