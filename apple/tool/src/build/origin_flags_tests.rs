use super::*;

fn collection_plan(piece: &str, appkit_host: bool) -> CoreArchivePlan {
    CoreArchivePlan {
        piece: piece.into(),
        appkit_host,
        catalogue: "rust-native".into(),
        ..Default::default()
    }
}

#[test]
fn collection_archives_link_the_margin_reader_only_when_requested() {
    for piece in ["origin", "account-origin"] {
        let mut plan = collection_plan(piece, true);
        for enabled in [false, true] {
            plan.mac_margins = enabled;
            let flags = origin_product::target_flags(&plan);
            assert_eq!(flags.contains(&"exact_mac_margins"), enabled, "{piece}");
        }
    }
}

#[test]
fn only_an_account_that_reads_time_uses_the_session_clock_for_collections() {
    for piece in ["origin", "account-origin"] {
        let mut plan = collection_plan(piece, true);
        for enabled in [false, true] {
            plan.wall_clock = enabled;
            let flags = origin_product::target_flags(&plan);
            assert_eq!(
                flags.contains(&"exact_wall_clock"),
                enabled && piece == "account-origin"
            );
        }
    }
}

#[test]
fn collections_select_settings_and_restoration_independently() {
    for piece in ["origin", "account-origin"] {
        let mut plan = collection_plan(piece, false);
        for kept in [true, false] {
            plan.restoration_state = !kept;
            plan.root_settings = kept;
            let flags = origin_product::target_flags(&plan);
            assert_eq!(flags.contains(&"exact_restoration_state"), !kept, "{piece}");
            assert_eq!(flags.contains(&"exact_root_settings"), kept, "{piece}");
        }
    }
}

#[test]
fn a_collection_links_script_parts_only_beside_its_script() {
    let mut plan = collection_plan("origin", true);
    // The Mac selection leaves `app_direct` on until the build finds compiled app code.
    plan.app_direct = true;
    plan.ibex_carrier = true;
    assert!(!origin_product::target_flags(&plan).contains(&"exact_app_direct"));
    plan.ibex_carrier = false;
    plan.app_code = true;
    (plan.app_upload, plan.app_download) = (true, true);
    let flags = origin_product::target_flags(&plan);
    assert!(flags.contains(&"exact_app_library"));
    for flag in ["direct", "upload", "download"] {
        let flag = format!("exact_app_{flag}");
        assert!(!flags.contains(&flag.as_str()), "{flag}");
    }
}

#[test]
fn a_mac_app_with_a_collection_gets_the_parts_its_plan_selects() {
    let parts: [(fn(&mut CoreArchivePlan), &str); 32] = [
        (|p| p.data_actor.push("read".into()), "exact_data_actor"),
        (|p| p.script_streams = true, "exact_data_actor"),
        (|p| p.app_socket = true, "exact_app_socket"),
        (
            |p| {
                p.ibex_carrier = true;
                p.app_http = true;
            },
            "exact_app_http",
        ),
        (
            |p| (p.ibex_carrier, p.app_code, p.app_direct) = (true, true, true),
            "exact_app_direct",
        ),
        (
            |p| (p.ibex_carrier, p.app_upload) = (true, true),
            "exact_app_upload",
        ),
        (
            |p| (p.ibex_carrier, p.app_download) = (true, true),
            "exact_app_download",
        ),
        (|p| p.app_secrets = true, "exact_app_secrets"),
        (|p| p.development = true, "exact_names_issuers"),
        (|p| p.restoration_state = true, "exact_restoration_state"),
        (|p| p.uikit.widget_values = true, "exact_widget_values"),
        (|p| p.mac_access_sets = true, "exact_access_sets"),
        (|p| p.mac_table = true, "exact_mac_table"),
        (|p| p.mac_type_select = true, "exact_mac_type_select"),
        (|p| p.mac_key_groups = true, "exact_mac_key_groups"),
        (|p| p.font_smoothing = true, "exact_font_smoothing"),
        (|p| p.mac_swipes = true, "exact_mac_swipes"),
        (|p| p.mac_focus = true, "exact_mac_focus"),
        (|p| p.mac_characters = true, "exact_mac_characters"),
        (|p| p.select_control = true, "exact_select_control"),
        (|p| p.slider_limits = true, "exact_slider_limits"),
        (|p| p.suggestions = true, "exact_suggestions"),
        (|p| p.box_edges = true, "exact_box_edges"),
        (|p| p.scroll_clip = true, "exact_scroll_clip"),
        (|p| p.hover_look = true, "exact_hover_look"),
        (|p| p.scroll_zoom = true, "exact_scroll_zoom"),
        (|p| p.image_fade = true, "exact_image_fade"),
        (|p| p.list_selection = true, "exact_list_selection"),
        (|p| p.list_primary = true, "exact_list_primary"),
        (|p| p.bundle_version = true, "exact_bundle_version"),
        (|p| p.mac_relaunch = true, "exact_mac_relaunch"),
        (
            |p| (p.mac_updates, p.mac_relaunch) = (true, true),
            "exact_restoration_state",
        ),
    ];
    for (select, flag) in parts {
        let mut plan = collection_plan("origin", true);
        assert!(!origin_product::target_flags(&plan).contains(&flag));
        select(&mut plan);
        assert!(
            origin_product::target_flags(&plan).contains(&flag),
            "{flag}"
        );
    }
}

#[test]
fn mac_collection_update_readers_follow_the_declared_evaluator() {
    use crate::selection::OriginArchive;
    let source = root().join("apple/tool/tests/origin/default-order/app.contract");
    let app = contract::compile_path_collection_mapped(&source).unwrap();
    let mut plan = collection_plan("origin", true);
    plan.mac_updates = true;
    plan.ibex_carrier = true;
    let fixed = OriginArchive::for_target(&app.envelope, &plan).unwrap();
    plan.any_expression = true;
    let any = OriginArchive::for_target(&app.envelope, &plan).unwrap();
    assert_eq!(any.code, fixed.code.with_any_expression());
    let flags = origin_product::target_flags(&plan);
    let directory = |archive| {
        origin_product::target_directory(Path::new("work"), archive, false, &plan, &flags)
    };
    assert_ne!(directory(fixed), directory(any));
    assert!(flags.contains(&"exact_update_script"));
    plan.mac_updates = false;
    assert!(!origin_product::target_flags(&plan).contains(&"exact_update_script"));
}

#[test]
fn local_collection_checks_the_stream_provider_without_a_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let page = app.join("app.contract");
    fs::write(
        &page,
        r#"use titles from "local/recorder"
type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource title = titles() as shape string else empty()
  view:
    column:
      text title
      list virtualized=true height=180 estimated-item-height=40:
        for note in notes:
          row height=40:
            text note.id
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["local/recorder"]}"#,
    )
    .unwrap();
    let module = app.join("modules/recorder");
    fs::create_dir_all(&module).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  stream titles: string lossless(2)\n",
    )
    .unwrap();
    let compiled = contract::compile_path_collection_mapped(&page).unwrap();
    let check =
        || crate::admit::check_ios_product(compiled.plan.plan(), app, true, false, true, false);
    let errors = check().unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("recorder")),
        "{errors:?}"
    );
    fs::create_dir(module.join("ios")).unwrap();
    fs::write(module.join("ios/Recorder.swift"), "").unwrap();
    check().unwrap();
}

#[test]
fn local_collection_worker_loads_bytecode_only_for_script_streams() {
    let out = tempfile::tempdir().unwrap();
    let source = root().join("apple/tool/tests/origin/default-order/app.contract");
    let app = contract::compile_path_collection_mapped(&source).unwrap();
    let archive = crate::selection::OriginArchive::for_envelope(&app.envelope).unwrap();
    for (script, compiled, streams) in [
        (false, false, false),
        (false, true, false),
        (false, true, true),
        (true, false, false),
        (true, true, false),
    ] {
        let mut hooks = swift_hooks::SwiftHooks {
            local_collection: true,
            collection_script: script,
            app_code: compiled,
            ..Default::default()
        };
        hooks.app_services.streams = streams;
        let (_, args) = origin_product::command(
            out.path(),
            (catalogue::target(true), false),
            ("rust-native", "shown"),
            (false, archive, &hooks),
        )
        .unwrap();
        assert_eq!(
            (
                args.iter()
                    .any(|a| a.contains("'--cfg','exact_data_actor'")),
                args.iter().any(|a| a.contains("-script-streams")),
                args.windows(2)
                    .any(|a| a == ["--features", "script-streams"])
            ),
            (script, script, script)
        );
        let worker = script || compiled;
        assert_eq!(hooks.worker_links(), (worker, worker));
        let mut swift = String::new();
        hooks.emit(&mut swift);
        assert_eq!(
            swift.contains("installQueriesWorker(view, origin: view.session"),
            script || streams
        );
        assert_eq!(swift.contains("origin: view.session, code: code"), script);
    }
}
