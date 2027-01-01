use super::*;

#[path = "list_recipe_tests.rs"]
mod lists;
#[path = "stream_recipe_tests.rs"]
mod streams;

#[test]
fn kept_folders_select_an_own_archive_and_clock() {
    for kept in [false, true] {
        let plan = contract::compile(&format!(
            "component App:\n  mutation bought as shape string{}\n  view:\n    text \"Ready\"\n",
            if kept { " keep 5m" } else { "" }
        ))
        .unwrap();
        let mut selected = Selected::of(&BuildAction::Link);
        selected
            .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let mut header = String::new();
        let mut registry = String::new();
        selected
            .register(
                &plan,
                None,
                false,
                false,
                false,
                false,
                &mut header,
                &mut registry,
            )
            .unwrap();
        assert_eq!(selected.config.kept_mutations, kept);
        assert_eq!(registry.contains("exact_kept_protect"), kept);
        assert_eq!(crate::selection::clock(&plan), kept);
        if kept {
            assert_eq!(selected.own, Some(Own::Core));
        }
        let archive = selected.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
        assert_eq!(archive.uses_no_std(), !kept);
        let args = core_archive_recipe("out", &archive, Some("links.rs"))
            .unwrap()
            .join(" ");
        assert_eq!(args.contains("exact_kept_mutations"), kept, "{args}");
    }
}

#[test]
fn a_collection_app_with_a_kept_mutation_stays_off_the_core() {
    let plan = contract::compile(
        "component App:\n  mutation bought as shape string keep 5m\n  view:\n    text \"Ready\"\n",
    )
    .unwrap();
    for origin in [false, true] {
        let mut selected = Selected::of(&BuildAction::Link);
        selected
            .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, origin))
            .unwrap();
        assert!(selected.config.kept_mutations);
        assert_eq!(selected.own.is_none(), origin);
    }
}

/// A start refuses a collection whose archive wakes and whose product links do not.
#[test]
fn a_collection_with_a_kept_mutation_links_the_wake_that_its_archive_has() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    for (kept, wakes) in [("", false), (" keep 5m", true)] {
        let text = format!(
            "type Note = {{ id: string }}\ncollection notes: Note key id origin:\n  order (id)\n\
             component App:\n  mutation bought as shape string{kept}\n  view:\n    \
             list virtualized=true height=200 estimated-item-height=48:\n      \
             for note in notes:\n        row height=48:\n          text note.id\n"
        );
        std::fs::write(&source, text).unwrap();
        let app = contract::compile_path_collection_mapped(&source).unwrap();
        let links = exact_engine_origin::ClockEntries::for_plan(&app.plan);
        assert_eq!(links.wake, wakes);
        assert_eq!(links.elapsed, wakes);
        assert_eq!(crate::selection::clock(app.plan.plan()), wakes);
    }
}

#[test]
fn open_find_admission_matches_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    for frame in [
        "",
        r#"      textarea id="chapter" bind=target aria-label="Note" -exact-find=true"#,
        r#"      iframe "data:text/html,Hello" id="chapter" sandbox="" height=300"#,
    ] {
        let source = format!(
            r#"component App:
  state target = "chapter"
  action search:
    openFind(target)
  view:
    column:
      button "Find" press=search
{frame}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut selected = Selected::of(&BuildAction::Link);
        selected
            .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let admitted = crate::admit_ios_plan(&plan, dir.path(), false).is_ok();
        let archive =
            selected.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        let linked = args
            .iter()
            .any(|arg| arg.contains("exact_document_commands"));
        assert_eq!(linked, !frame.is_empty());
        assert_eq!(admitted, linked);
        assert_eq!(selected.own == Some(Own::Core), linked);
        assert_eq!(selected.config.reader, frame.contains("iframe"));
    }
}

#[test]
fn shared_hosts_refuse_editor_find_by_name() {
    let source = r#"component App:
  action search:
    openFind("body")
  view:
    column:
      button "Find" press=search
      textarea id="body" aria-label="Body" -exact-find=true
"#;
    let plan = contract::compile(source).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.note","name":"Note"}}"#,
    )
    .unwrap();
    let refusal = resident::Resident::preflight("note", dir.path())
        .unwrap_err()
        .to_string();
    assert!(refusal.contains("openFind"), "{refusal}");
    let errors = crate::admit_ios_plan(&plan, dir.path(), true).unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("openFind")));
    for (canvas, origin) in [(true, false), (false, true)] {
        let (key, remedy) = sharing::command_refusal(&plan, canvas, origin).unwrap();
        assert_eq!(key, "command.openFind");
        assert!(remedy.contains("standalone"));
    }
    let mut phone = Selected::of(&BuildAction::PhoneHost);
    let error = phone
        .select_app_providers(&plan, &serde_json::Value::Null, true)
        .unwrap_err();
    assert!(error.contains("openFind"), "{error}");
}

#[test]
fn stock_materials_link_for_loaded_plans_not_per_app_hello() {
    let app = root().join("apps/hello");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    for (action, resident, linked) in [
        (BuildAction::LinkOwn(Own::Core), false, false),
        (BuildAction::LinkOwn(Own::DynamicCore), false, true),
        (BuildAction::ModuleHost(&app, false), false, true),
        (BuildAction::LinkOwn(Own::Core), true, true),
    ] {
        let own = Selected::of(&action);
        let mut sources = vec![];
        let hooks = swift_link::select_opt_in_hosts(
            &plan,
            &app,
            false,
            resident,
            own.is_dynamic_core(),
            &mut sources,
            &own,
        )
        .unwrap();
        assert_eq!(hooks.file_drops, linked);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("motion/FileDrop.swift")),
            linked
        );
        assert_eq!(hooks.material, linked);
        assert_eq!(hooks.progressive_blur, linked);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("glass/GlassHost.swift")),
            linked
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn recipe(
    directory: &str,
    target: &str,
    development: bool,
    catalogue: &str,
    piece: &str,
    images: bool,
    tier2: bool,
    links: Option<&str>,
) -> Vec<String> {
    recipe_with_options(
        directory,
        target,
        development,
        catalogue,
        piece,
        images,
        false,
        tier2,
        false,
        false,
        false,
        links,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn recipe_with_options(
    directory: &str,
    target: &str,
    development: bool,
    catalogue: &str,
    piece: &str,
    images: bool,
    worlds: bool,
    tier2: bool,
    gestures: bool,
    ibex_carrier: bool,
    tier2_stress_lab: bool,
    links: Option<&str>,
) -> Vec<String> {
    let mut selected = Selected::of(&BuildAction::LinkOwn(if tier2 {
        Own::Tier2
    } else {
        Own::Core
    }));
    selected.config.images = images;
    selected.config.worlds = worlds;
    selected.config.gestures = gestures;
    selected.config.ibex_carrier = ibex_carrier;
    selected.stress_lab = tier2_stress_lab;
    let plan = selected.ios_plan(development, (catalogue, target, piece), false);
    core_archive_recipe(directory, &plan, links).unwrap()
}

#[test]
fn every_actor_source_reaches_the_worker() {
    let mut selected = Selected::of(&BuildAction::Link);
    let recipe = |selected: &Selected| {
        let plan = selected.ios_plan(true, ("rust-native", "aarch64-apple-ios", "session"), false);
        core_archive_recipe("out", &plan, Some("links.rs")).unwrap()
    };
    assert!(!recipe(&selected)
        .iter()
        .any(|arg| arg.contains("DATA_ACTOR")));
    selected.config.data_actor = vec!["save".into(), "read".into()];
    let args = recipe(&selected);
    let names = args
        .iter()
        .find_map(|arg| arg.strip_prefix("env.EXACT_DATA_ACTOR.value="));
    assert_eq!(names, Some(r#""save\nread""#));
    let socket = |args: &[String]| args.iter().any(|arg| arg.contains("exact_app_socket"));
    assert!(!socket(&args));
    let module = exact_js_ibex_compile::compile_module("app.ts", "export function read() {}");
    let module = module
        .unwrap()
        .with_fetch_grants(&["net.websocket wss://a.example.test".into()]);
    // The host of an app without `dataActor` has no worker to give the transport to.
    assert!(!app_socket(Some(&module.bytes), &[]));
    selected.config.app_socket = app_socket(Some(&module.bytes), &selected.config.data_actor);
    assert!(socket(&recipe(&selected)));
}

#[path = "intersection_tests.rs"]
mod intersection;

#[test]
fn described_controls_select_the_hint_publisher() {
    for (element, enabled) in [
        (r#"button "Share""#, false),
        (r#"button "Share" title="Send""#, true),
        (r#"button "Share" aria-description="Send""#, true),
        (
            r#"input aria-label="Name" aria-description="Full name""#,
            true,
        ),
        (
            r#"text "Guide" href="/guide" aria-description="Opens guide""#,
            true,
        ),
        (
            r#"image "symbol:star" alt="Star" aria-description="Favorite""#,
            true,
        ),
        (
            r#"column role="img" aria-label="Chart" aria-description="Trend""#,
            true,
        ),
        (
            r#"column role="link" aria-label="Details" aria-description="Opens guide""#,
            true,
        ),
        (
            r#"input type="checkbox" switch aria-label="Daily reminder" aria-description="Uses the default time""#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {element}\n")).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::json!({}), true)
            .unwrap();
        let titled = element.contains("title=");
        for catalogue in ["rust", "rust-native", "rust-admission"] {
            let archive = own.ios_plan(false, (catalogue, "aarch64-apple-ios", "inputs"), true);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            let has = |flag: &str| args.iter().any(|arg| arg.contains(flag));
            let case = format!("{element} in {catalogue}");
            assert_eq!(has("exact_pointer_titles"), titled, "{case}");
            assert_eq!(has("exact_advisory"), enabled, "{case}");
        }
    }
}

#[test]
fn uikit_release_links_stacking_only_when_the_plan_needs_paint_order() {
    let badge = r#"      column height=40:
        text "Badge" position="absolute" top=0 left=0
"#;
    for (children, stacking) in [
        (badge.to_owned(), false),
        (format!("      box height=80\n{badge}"), true),
        ("      box height=80\n      box order=1\n".to_owned(), true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column position="relative":
{children}"#
        ))
        .unwrap();
        let selected = registered_product(&plan, Own::Core, false, false);
        for target in ["aarch64-apple-ios", "aarch64-apple-ios-sim"] {
            let archive = selected.ios_plan(false, ("rust", target, "session"), false);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains(NO_STD)),
                !stacking,
                "{target}"
            );
        }
        // UIKit reads the ranks in the appearance sources.
        assert!(!children.contains("order") || crate::selection::appearance(&plan));
    }
}

#[test]
fn slider_options_link_only_where_used_or_on_reload() {
    let dir = tempfile::tempdir().unwrap();
    let slider =
        |description| format!(r#"input type="range" value=50 aria-label="Volume" {description}"#);
    let group = r#"box role="group" tabindex=0 keydown=adjust aria-label="N" aria-valuenow=n"#;
    for (body, text, neutral, thumbless) in [
        (slider(""), false, false, false),
        (slider(r#"aria-valuetext="Half""#), true, false, false),
        (slider("-exact-enabled-max=75"), false, false, false),
        (slider("-exact-neutral-value=50"), false, true, false),
        (group.to_owned(), false, false, false),
        (group.replace("group", "spinbutton"), true, false, false),
        (
            slider(r#"appearance="-exact-thumbless""#),
            false,
            false,
            true,
        ),
    ] {
        let app = contract::compile(&format!(
            r#"component App:
  state n = 1
  action adjust(key: string):
    n = key == "ArrowUp" ? n + 1 : n - 1
  view:
    column:
      {body}
      box aria-valuetext="Other"
"#
        ))
        .unwrap();
        for reload in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            let hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut Vec::new(),
                &own,
            )
            .unwrap();
            let mut swift = String::new();
            hooks.emit(&mut swift);
            own.config.slider_text = hooks.slider_text;
            own.config.slider_neutral = hooks.slider_neutral;
            own.config.uikit.slider_thumbless = hooks.slider_thumbless;
            own.config.slider_limits = hooks.slider_limits;
            let mut header = String::new();
            if hooks.slider {
                crate::build::emit_slider_limits(
                    hooks.slider_limits,
                    false,
                    &mut header,
                    &mut swift,
                );
            }
            let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            // Only a slider has Swift code that asks. An own spinbutton needs the engine's part.
            let asks = reload || body.starts_with("input");
            for (name, cfg, written) in [
                ("Text", "exact_slider_text", text),
                ("Neutral", "exact_slider_neutral", neutral),
                ("Thumbless", "exact_slider_thumbless", thumbless),
                (
                    "Limits",
                    "exact_slider_limits",
                    body.contains("-exact-enabled-"),
                ),
            ] {
                let expected = reload || written;
                let hook = format!("linksSlider{name}() -> Bool {{ {expected} }}");
                if name == "Limits" {
                    assert_eq!(swift.contains("func sliderLimits("), asks, "{body}");
                    for code in [&header, &swift] {
                        assert_eq!(
                            code.contains("exact_snapshot_slider_limits"),
                            expected,
                            "{body}"
                        );
                    }
                } else {
                    assert_eq!(swift.contains(&hook), asks, "{body}");
                }
                assert_eq!(args.iter().any(|a| a.contains(cfg)), expected, "{body}");
            }
        }
    }
}

#[test]
fn the_page_of_a_select_links_only_where_used_or_on_reload() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    let asking = include_str!("../../tests/navigation/pushed_select.contract");
    for (source, asks, wheel) in [
        (asking.to_owned(), true, false),
        (
            include_str!("../../tests/select/wheel.contract").to_owned(),
            false,
            true,
        ),
        (
            asking.replace(r#" navigationPresentation="push""#, ""),
            false,
            false,
        ),
    ] {
        let mut session = contract::CompileSession::new();
        session.set_contract_overlay(&entry, source.as_str());
        let checked = session.check_target(&entry, Some("ios"), &mut Default::default());
        let Ok(contract::PortCompiled::Ordinary(app, _)) = checked else {
            panic!("the app compiles for iOS")
        };
        for reload in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            let mut sources = Vec::new();
            let hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut sources,
                &own,
            )
            .unwrap();
            own.config.select_controls(&hooks);
            let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            assert_eq!(
                sources.iter().any(|s| s.ends_with("WheelSelect.swift")),
                wheel || reload
            );
            assert_eq!(
                args.iter().any(|a| a.contains("exact_select_wheel")),
                wheel || reload
            );
            let expected = asks || reload;
            assert_eq!(
                sources
                    .iter()
                    .any(|s| s.ends_with("NavigationPicker.swift")),
                expected
            );
            assert_eq!(
                args.iter().any(|a| a.contains("exact_select_push")),
                expected
            );
        }
    }
}

#[test]
fn the_titles_a_button_names_select_their_layout_and_are_captured_with_its_own() {
    for (attributes, words) in [
        ("", ["Hide"].as_slice()),
        ("-exact-sizing-titles=[]", &["Hide"]),
        (
            r#"-exact-sizing-titles=["Reveal character\u00a0", `Hide`]"#,
            &["Hide", "Reveal", "character"],
        ),
    ] {
        let app = contract::compile(&format!(
            "component App:\n  view:\n    button \"Hide\" -exact-control-size=\"small\" {attributes}\n"
        ))
        .unwrap();
        let captured = words.iter().map(|&word| word.to_owned()).collect();
        assert_eq!(
            button_metrics::content(&app).titles,
            [((1, 2), captured)].into()
        );
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.config.sizing_titles = exact_core_plan::sizing_titles(&app);
        let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_sizing_titles")),
            words.len() > 1
        );
    }
}

#[test]
fn file_picker_links_only_its_own_listeners_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    for listener in [
        "",
        "cancel=reset",
        "accept=kinds",
        "error=failed",
        "cancel=reset error=failed",
        r#"accept="image/*""#,
        r#"webkitdirectory=true accept=(count == 0 ? "video/*" : ".zip")"#,
        r#"accept=(count == 0 ? "image/*" : ".zip")"#,
        r#"accept=(count == 0 ? ".zip" : ".csv")"#,
    ] {
        let app = contract::compile(&format!(
            r#"component App:
  state count = 0
  derive kinds = count == 0 ? "image/*" : ".zip"
  action reset:
    count = 0
  action failed(message: string):
    count = 1
  view:
    column:
      image "https://example.com/icon.png" error=failed
      input type="file" aria-label="Upload" {listener}
      dialog id="draft" aria-label="Draft" cancel=reset:
        text "Draft"
"#
        ))
        .unwrap();
        for reload in [false, true] {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            let mut sources = Vec::new();
            let hooks = swift_link::select_opt_in_hosts(
                &app,
                dir.path(),
                false,
                reload,
                false,
                &mut sources,
                &own,
            )
            .unwrap();
            assert!(hooks.file_picker);
            let mut swift = String::new();
            hooks.emit(&mut swift);
            own.config.select_controls(&hooks);
            let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            let photos = reload || listener.contains(r#""image/*""#);
            let folders = reload || listener.contains("webkitdirectory");
            for (flag, source, expected) in [
                ("exact_file_photos", "FilePhotos.swift", photos),
                ("exact_file_folders", "FileFolders.swift", folders),
            ] {
                assert_eq!(
                    args.iter().any(|a| a.contains(flag)),
                    expected,
                    "{listener} {flag}"
                );
                assert_eq!(
                    sources.iter().any(|p| p.ends_with(source)),
                    expected,
                    "{listener} {source}"
                );
            }
            for event in ["Cancel", "Error"] {
                let name = event.to_lowercase();
                let expected = reload || listener.contains(&name);
                assert!(swift.contains(&format!("linksFile{event}() -> Bool {{ {expected} }}")));
                assert_eq!(
                    args.iter()
                        .any(|a| a.contains(&format!("exact_file_{name}"))),
                    expected
                );
            }
        }
    }
}

#[test]
fn only_a_computed_delay_selects_the_delay_reader() {
    for simulator in [false, true] {
        assert!(archive_recipes(simulator)
            .iter()
            .all(|args| args.iter().any(|s| s.contains("exact_literal_timers"))));
    }
    for (timer, computed) in [
        ("after(250, stop)", false),
        ("after(ms, stop)", true),
        ("every(ms, stop)", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state ms = 250
  action stop:
    ms = 0
  task retry when ms > 0:
    {timer}
  view:
    text "Retry"
"#
        ))
        .unwrap();
        let mut selected = Selected::of(&BuildAction::Link);
        selected
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(selected.is_core(), computed);
        let product = selected.ios_plan(false, ("rust", "aarch64-apple-ios", "inputs"), false);
        let args = core_archive_recipe("out", &product, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|s| s.contains("exact_literal_timers")),
            !computed
        );
    }
}

#[test]
fn the_slot_parent_decides_whether_a_link_needs_inline_controls() {
    let calls = "      Panel():\n        text \"Other\" href=\"/\"\n".repeat(64);
    let source = format!(
        r#"component App:
  view:
    column:
      button "Save" -exact-control-size="small"
{calls}component Panel:
  slot
  view:
    column:
      children
"#
    );
    let mut plan = contract::compile(&source).unwrap();
    assert_eq!(plan.component_uses.len(), 64);
    assert_eq!(plan.component_use_frames.len(), 64);
    let titles = button_metrics::content(&plan).titles;
    assert_eq!(titles, [((1, 2), ["Save".to_owned()].into())].into());
    let inline = |plan: &exact_plan::Plan| {
        swift_link::text_sources(&mut Vec::new(), false, false, plan, None).0
    };
    assert!(!inline(&plan));
    // Contract only permits explicit runs in a paragraph. A decoded plan can use a slot.
    let parent = plan.component_slots[0].parent.unwrap();
    plan.nodes.to_mut()[parent.0 as usize].node_type = exact_schema::NodeType::Text as u8;
    assert!(inline(&exact_plan::Plan::decode(&plan.encode()).unwrap()));
}

#[test]
fn a_reloadable_host_links_symbols_and_hover_in_text_only_with_their_views() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    for linked in [false, true] {
        let hooks = swift_hooks::SwiftHooks {
            images: linked,
            hover: linked,
            ..Default::default()
        };
        let mut sources = Vec::new();
        swift_link::text_sources(&mut sources, true, true, &plan, Some(&hooks));
        for file in ["fonts/RunSymbol.swift", "hover/InlineHover.swift"] {
            assert_eq!(sources.iter().any(|s| s.ends_with(file)), linked, "{file}");
        }
    }
}

#[test]
fn shipping_apple_release_archives_merge_functions_without_outlining() {
    let own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    for (target, development, debug_info, merge) in [
        ("aarch64-apple-darwin", false, true, true),
        ("aarch64-apple-darwin", false, false, true),
        ("x86_64-apple-darwin", false, true, true),
        ("aarch64-apple-darwin", true, false, false),
        ("aarch64-apple-ios", false, false, true),
        ("aarch64-apple-ios", true, false, false),
        ("aarch64-apple-ios-sim", false, false, false),
    ] {
        let mut plan = own.ios_plan(development, ("rust-native", target, "inputs"), true);
        plan.appkit_host = target.ends_with("-darwin");
        plan.debug_info = debug_info;
        let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
        for (flag, expected) in [
            ("-Cpasses=mergefunc", merge),
            ("-Cllvm-args=-mergefunc-use-aliases", merge),
            ("-Cllvm-args=-tail-merge-size=2", false),
            ("-Cllvm-args=-enable-machine-outliner=always", false),
            ("-Cllvm-args=-machine-outliner-reruns=2", false),
        ] {
            let count = args
                .iter()
                .filter(|arg| arg.starts_with("build.rustflags="))
                .map(|arg| arg.matches(&format!("'{flag}'")).count())
                .sum::<usize>();
            assert_eq!(count, usize::from(expected), "{flag} in {args:?}");
        }
    }
}

#[test]
fn position_blocks_require_a_keyed_translation_and_a_release_uikit_reader() {
    let compile = |body: &str| {
        contract::compile(&format!(
            "component App:\n  state t = 0\n  view:\n    column:\n{body}\n"
        ))
        .unwrap()
    };
    let moving = compile("      for i in range(3) key=i:\n        box translate=`${t + i}px`");
    let outside = compile(
        "      box translate=`${t}px`\n      for i in range(3) key=i:\n        box width=i",
    );
    let fixed = compile("      for i in range(3) key=i:\n        box translate=\"2px\"");
    let mut enabled = Vec::new();
    for (name, plan) in [
        ("keyed", &moving),
        ("images", &moving),
        ("gestures", &moving),
        ("canvas", &moving),
        ("development", &moving),
        ("shared", &moving),
        ("mac", &moving),
        ("outside", &outside),
        ("fixed", &fixed),
    ] {
        let dev = matches!(name, "development" | "shared");
        let mut own = Selected::for_build(&BuildAction::LinkOwn(Own::Core), dev);
        own.configure_plan_providers(
            plan,
            &serde_json::json!({}),
            (name == "canvas", false, false),
        )
        .unwrap();
        own.config.gestures = name == "gestures";
        own.config.appkit_host = name == "mac";
        register(
            &mut own,
            plan,
            name == "images",
            true,
            name == "canvas",
            ("", ""),
        );
        let target = if name == "mac" {
            "aarch64-apple-darwin"
        } else {
            "aarch64-apple-ios"
        };
        let archive = own.ios_plan(dev, ("rust-native", target, "session"), true);
        let args =
            core_archive_recipe("out", &archive, (name != "shared").then_some("links.rs")).unwrap();
        if args.iter().any(|arg| arg.contains("exact_positions")) {
            enabled.push(name);
        }
    }
    assert_eq!(enabled, ["keyed", "images", "gestures"]);
}

#[test]
fn ios_dynamic_archives_link_gestures_with_and_without_app_modules() {
    for (action, expected) in [
        (
            BuildAction::ModuleHost(Path::new("kit"), false),
            "exact-apple-session/gestures,exact-apple-session/app-modules,exact-apple-session/ibex-carrier,clipboard-writer",
        ),
        (
            BuildAction::LinkOwn(Own::DynamicCore),
            "exact-apple-session/gestures,clipboard-writer",
        ),
    ] {
        let mut host = Selected::of(&action);
        host.config.uikit.sheet_return = host.module_host;
        host.config.app_http = host.module_host;
        host.config.app_upload = host.module_host;
        host.config.app_download = host.module_host;
        host.config.app_secrets = host.module_host;
        for piece in ["session", "inputs"] {
            let args = ios_dynamic_recipe(
                "out",
                "aarch64-apple-ios",
                ("rust-vectors-admission-images", piece),
                &host,
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_sheet_return")),
                host.config.uikit.sheet_return,
                "{piece}"
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_app_http")),
                host.config.app_http,
                "{piece}"
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_app_upload")),
                host.config.app_upload,
                "{piece}"
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_app_download")),
                host.config.app_download,
                "{piece}"
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_app_secrets")),
                host.config.app_secrets,
                "{piece}"
            );
            let features: Vec<_> = args
                .windows(2)
                .filter(|pair| pair[0] == "--features")
                .map(|pair| pair[1].as_str())
                .collect();
            assert_eq!(features, [expected], "{piece}");
        }
    }
}

#[test]
fn core_image_shims_wire_real_image_sizes_entry_for_plain_and_captured_sessions() {
    let plan = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    for own in [Own::Core, Own::Tier2, Own::DynamicCore] {
        let mut selected = Selected::of(&BuildAction::LinkOwn(own));
        let (header, registry) = register(&mut selected, &plan, true, false, false, ("", ""));
        assert!(registry.contains("exact_images_snapshot_source"));
        assert!(
            selected.config.images,
            "missing image entries for {}",
            own.suffix(false)
        );
        assert!(
            !registry.contains("func exact_images_sizes("),
            "CORE_IMAGE_SHIMS must not stub exact_images_sizes as a no-op closure"
        );

        let captured = Some(captured_inputs::CapturedInputs {
            clock: true,
            shown: true,
        });
        for (inputs, worker, prefix) in [
            (None, false, "exact_session"),
            (captured, false, "exact_clock_shown"),
            (captured, true, "exact_worker"),
        ] {
            let (mut h, mut r) = (header.clone(), registry.clone());
            selected.emit_image_sizes(inputs, worker, &mut h, &mut r);
            assert!(h.contains(&format!("bool {prefix}_image_sizes(")));
            assert!(r.contains(&format!("let exact_images_sizes = {prefix}_image_sizes\n")));
        }

        if own == Own::DynamicCore {
            let catalogue = swift_hooks::scene_catalogue(false, false, true, true, true);
            let args = ios_dynamic_recipe(
                "out",
                "aarch64-apple-ios",
                (&catalogue, "inputs"),
                &selected,
            );
            assert!(args.iter().any(|arg| arg.contains("exact_canvas_images")));
            assert!(!args.iter().any(|arg| arg.contains("exact_vectors")));
        }
        let (mut no_img_h, mut no_img_r) = (String::new(), String::new());
        register(&mut selected, &plan, false, false, false, ("", ""));
        selected.emit_image_sizes(captured, false, &mut no_img_h, &mut no_img_r);
        assert!(no_img_h.is_empty() && no_img_r.is_empty());
    }
}

#[test]
fn launch_requests_with_routed_false_omits_route_resolution() {
    let plain = contract::compile(
        "type Item = { id: string }\nsource load() -> Item[]:\n  url \"http://127.0.0.1:1/plain\"\ncomponent App:\n  resource items = load() as shape Item[] else empty()\n  view:\n    text \"Plain\"\n",
    )
    .unwrap()
    .encode();
    let shop = root().join("apps/shop/app.contract");
    let routed = contract::compile_path(&shop).unwrap().encode();
    assert_eq!(
        exact_loader::launch::requests_with::<false>(&plain, "exact3:///").len(),
        1
    );
    assert_eq!(
        exact_loader::launch::requests_with::<true>(&plain, "exact3:///").len(),
        1
    );
    assert!(
        exact_loader::launch::requests_with::<false>(&routed, "exact3:///").is_empty(),
        "ROUTED=false must not resolve routed plans"
    );
    assert_eq!(
        exact_loader::launch::requests_with::<true>(&routed, "exact3:///").len(),
        1
    );
}

#[test]
fn only_an_app_that_can_scroll_to_the_left_links_that_start() {
    use exact_core_plan::lists::scrolls_left;
    for (attrs, links) in [
        ("", false),
        (" direction=\"ltr\"", false),
        (" direction=\"rtl\"", true),
        (" direction=(turned ? \"rtl\" : \"ltr\")", true),
        (
            " display=\"flex\" flex-direction=\"column\" flex-wrap=\"wrap\"",
            false,
        ),
        (
            " display=\"flex\" flex-direction=\"column\" flex-wrap=\"wrap-reverse\"",
            true,
        ),
    ] {
        let source = format!(
            "component App:\n  state turned = false\n  view:\n    scroll height=40 overflow-x=\"auto\"{attrs}:\n      text \"One\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(scrolls_left(&plan), links, "{attrs}");
    }
}

#[test]
fn only_an_app_with_the_systems_gap_links_its_distances() {
    for (gap, links) in [("8", false), ("\"-exact-system\"", true)] {
        let source = format!(
            "component App:\n  view:\n    column gap={gap}:\n      text \"One\"\n      text \"Two\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut core = CoreArchivePlan::default();
        core.system_spacing = exact_core_plan::needs_system_spacing(&plan);
        assert_eq!(crate::selection::typography(&plan), links);
        let without = |args: &[String]| args.iter().any(|a| a.contains("exact_no_system_spacing"));
        assert_eq!(without(&native_archive_args(&plan, true)), !links);
        let session = SessionArchive::for_plan(&plan, false, None);
        assert_eq!(session.is_some_and(|archive| archive.system_spacing), links);
        let origin = crate::build::origin_product::target_flags(&core);
        assert_eq!(origin.contains(&"exact_no_system_spacing"), !links);
    }
}

#[test]
fn rust_queries_keep_the_features_of_the_captured_archive() {
    for (piece, package) in [
        ("session", "exact-apple-session"),
        ("inputs", "exact-apple-inputs"),
        ("shown", "exact-apple-shown"),
    ] {
        let target = ("rust-native", "aarch64-apple-ios", piece);
        let mut core =
            Selected::of(&BuildAction::LinkOwn(Own::Core)).ios_plan(false, target, false);
        core.clipboard_writer = true;
        // The worker is in the other two, and draws ahead with the uniform renderer.
        let has_worker = piece != "session";
        core.worker_haptics = has_worker;
        core.uniform = true;
        let features = |core: &CoreArchivePlan| {
            let args = core_archive_recipe("rust-core", core, Some("links.rs")).unwrap();
            let at = args.iter().position(|arg| arg == "--features").unwrap();
            args[at + 1]
                .split(',')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let own = features(&core);
        for name in ["worker-haptics", "uniform"] {
            assert_eq!(own.iter().any(|it| it == name), has_worker, "{own:?}");
        }
        core.queries = Some(Box::new(queries::Selection {
            sdk: "sdk".into(),
            data: "data".into(),
            package: "sample-data".into(),
            constructor: "sample_data::Queries".into(),
            stateful: false,
            queries: true,
            drawing: false,
            supply: exact_engine_carrier::Supply::Sdk,
            grants: String::new(),
        }));
        let with_queries = features(&core);
        for (name, is_in) in [
            ("clipboard-writer", true),
            ("worker-haptics", has_worker),
            ("uniform", has_worker),
        ] {
            let name = format!("{package}/{name}");
            assert_eq!(with_queries.contains(&name), is_in, "{with_queries:?}");
        }
        core.uniform = false;
        assert!(!features(&core).contains(&format!("{package}/uniform")));
    }
}

#[test]
fn field_defaults_select_a_per_app_reader_outside_the_shared_catalogue() {
    for simulator in [false, true] {
        assert!(archive_recipes(simulator).iter().all(|args| args
            .iter()
            .any(|s| s.contains("exact_no_field_defaults") && s.contains("exact_no_functions"))));
    }
    let plan = contract::compile_path(&crate::root().join("apps/notes/app.contract")).unwrap();
    for development in [false, true] {
        let mut selected = Selected::for_build(&BuildAction::Link, development);
        selected
            .configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let (dedicated, archive) = selected.select_session_archive(Some(&plan), false, false, None);
        assert!(!dedicated, "Notes exercises the general session");
        assert!(archive.unwrap().field_defaults);
    }
}

#[test]
fn live_options_link_only_for_changing_menus_or_reload() {
    let dir = tempfile::tempdir().unwrap();
    let lines = "option value=\"calm\":\n        text \"Calm\"\n        text \"Slow\"";
    let group = |options| format!("optgroup label=\"Quiet\":\n        {options}");
    for (body, live, groups, two) in [
        ("option \"Calm\"".into(), false, false, false),
        (
            "for m in [\"Calm\"] key=m:\n        option m".into(),
            true,
            false,
            false,
        ),
        (lines.into(), false, false, true),
        (group("option \"Calm\""), false, true, false),
        (
            group("for m in [\"Calm\"] key=m:\n          option m"),
            true,
            true,
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    select aria-label=\"Mood\":\n      {body}\n"
        ))
        .unwrap();
        let args = native_archive_args(&plan, true);
        assert_eq!(args.iter().any(|a| a.contains("exact_live_options")), live);
        for (resident, dynamic) in [(false, false), (true, false), (false, true)] {
            let hooks = swift_link::select_opt_in_hosts(
                &plan,
                dir.path(),
                false,
                resident,
                dynamic,
                &mut Vec::new(),
                &Selected::default(),
            )
            .unwrap();
            let mut swift = String::new();
            hooks.emit(&mut swift);
            for (name, used) in [
                ("LiveOptions", live),
                ("OptionGroups", groups),
                ("OptionLines", two),
            ] {
                let expected = used || resident || dynamic;
                let flag = format!("links{name}() -> Bool {{ {expected} }}");
                assert!(swift.contains(&flag), "{body}: {flag}");
            }
        }
    }
}

#[test]
fn updates_keep_the_whole_ibex_prelude() {
    use exact_plan::code_links::{header, NO_NORMALIZE, NO_URL};
    let module = exact_js_ibex_compile::compile_module("app.ts", "export const run = () => 1;");
    let ibc = module.unwrap().bytes;
    for updates in [false, true] {
        let mut links = header(false).to_string();
        select_code(&mut links, updates, Some(&ibc));
        assert_eq!(links.contains(NO_NORMALIZE), !updates);
        assert_eq!(links.contains(NO_URL), !updates);
    }
}

#[test]
fn only_a_drawing_with_clips_or_gradients_selects_their_readers() {
    for (source, draws, clips, gradients) in [
        (
            include_str!("../../../../apps/hello/app.contract"),
            false,
            false,
            false,
        ),
        (
            include_str!("../../../../apps/apple-vectors/app.contract"),
            true,
            false,
            false,
        ),
        (
            include_str!("../../../../vector/tests/clips/app.contract"),
            true,
            true,
            false,
        ),
        (
            include_str!("../../../../vector/tests/clips/masks.contract"),
            true,
            true,
            false,
        ),
        (
            include_str!("../../../../vector/tests/gradients/app.contract"),
            true,
            true,
            true,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut selected = Selected::of(&BuildAction::LinkOwn(Own::Core));
        selected
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(exact_apple_stamp::vectors::needed(&plan), draws);
        assert_eq!(selected.config.uikit.vector_clips, clips);
        assert_eq!(selected.config.uikit.vector_gradients, gradients);
        let catalogue = if draws { "rust-vectors" } else { "rust" };
        let product = selected.ios_plan(false, (catalogue, "aarch64-apple-ios", "inputs"), false);
        let args = core_archive_recipe("out", &product, Some("links.rs")).unwrap();
        for (cfg, linked) in [
            ("exact_vector_clips", clips),
            ("exact_vector_gradients", gradients),
        ] {
            assert_eq!(args.iter().any(|arg| arg.contains(cfg)), linked);
        }
    }
}

#[test]
fn popovers_link_text_layout_and_modal_state_independently() {
    for (tip, text, modal) in [
        (r#"text "More""#, false, false),
        (r#"text "More" id="tip" popover="auto""#, true, false),
        (r#"column id="tip" popover="auto""#, false, false),
        (
            r#"column id="tip" popover=("x" == "y" ? "auto" : "manual")"#,
            true,
            false,
        ),
        (r#"dialog id="tip""#, false, false),
        (r#"dialog id="tip" popover="manual""#, false, true),
    ] {
        let content = ":\n        text \"More\"";
        let child = if tip.starts_with("text") { "" } else { content };
        let source = format!("component App:\n  view:\n    column:\n      {tip}{child}\n");
        let plan = contract::compile(&source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        let has = |flag: &str| args.iter().any(|a| a.contains(flag));
        assert_eq!(has("exact_text_popover"), text, "{source}");
        assert_eq!(has("exact_popovers"), modal, "{source}");
    }
}

#[path = "text_recipe_tests.rs"]
mod text;

#[path = "viewport_recipe_tests.rs"]
mod viewport;

#[test]
fn resident_links_the_departure_reply() {
    let resident = prebuilt::Recipe::new(ResidentKind::Core);
    assert!(resident
        .rust_flags(true, None)
        .contains("exact_leave_reply"));
}

#[test]
fn only_editors_that_ask_link_the_departure_reply() {
    let source = include_str!("../../tests/navigation/departure/app.contract");
    let plain = source.replace(r#" -exact-confirm-leave=(draft != "")"#, "");
    for (app, expected) in [(source, true), (plain.as_str(), false)] {
        let plan = contract::compile(app).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        if expected {
            assert!(own.is_core());
        }
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "shown"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_leave_reply")),
            expected
        );
    }
}

#[test]
fn a_world_refuses_the_departure_prompt_at_check_and_build() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.json"), r#"{"app":{"id":"dev.exact.notes","name":"Notes"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
    let source = include_str!("../../tests/navigation/departure/app.contract")
        .replace("sidebar", "inset-grouped");
    let plan = contract::compile(&source).unwrap();
    let refusals = crate::admit::admit_ios_plan(&plan, app.path(), false).unwrap_err();
    let refusal = refusals
        .iter()
        .find(|e| e.message.contains("-exact-confirm-leave"))
        .unwrap();
    for (canvas, world, origin) in [
        (false, true, false),
        (true, false, false),
        (false, false, true),
    ] {
        let manifest = if world {
            serde_json::json!({"worlds": {"world": "exact-game-vector-swarm"}})
        } else {
            serde_json::Value::Null
        };
        let mut selected = Selected::of(&BuildAction::Link);
        selected.set_worlds(world);
        let error = selected
            .configure_plan_providers(&plan, &manifest, (canvas, false, origin))
            .unwrap_err();
        let remedy = refusal.guidance.as_ref().unwrap();
        assert_eq!(error.to_string(), format!("{} {remedy}", refusal.message));
    }
}

#[test]
fn only_paged_uikit_products_link_the_bundle_pointer() {
    let mut plan = contract::compile("component App\n  state n = 0\n  view\n    text n\n").unwrap();
    for (paged, updates) in [(false, false), (false, true), (true, false)] {
        if paged {
            let mut code = plan.code.to_vec();
            code.resize(320 * 1024, 0);
            plan.code = code.into();
        }
        for own in [Own::Core, Own::Tier2] {
            let mut selected = Selected::of(&BuildAction::LinkOwn(own));
            selected.config.uikit.delivery_check = updates;
            let (_, mut swift) = register(&mut selected, &plan, false, false, false, ("", ""));
            selected.select_plan_updates(updates, None, &mut swift);
            let paged = paged || updates;
            assert!(selected
                .links
                .as_ref()
                .unwrap()
                .starts_with(exact_plan::code_links::header(paged)));
            let archive = selected.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_bundled_plan")),
                paged
            );
            assert_eq!(swift.contains("@_cdecl(\"exact_mac_bundled_plan\")"), paged);
        }
    }
}

#[test]
fn only_large_ios_release_plans_build_the_reader_for_speed() {
    let mut plan = contract::compile("component App\n  state n = 0\n  view\n    text n\n").unwrap();
    let row = plan.bindings.iter().next().unwrap();
    for (rows, development, speed) in [
        (65535, false, false),
        (65536, false, true),
        (65536, true, false),
    ] {
        plan.bindings.to_mut().resize(rows, row);
        let mut selected = Selected::for_build(&BuildAction::LinkOwn(Own::Core), development);
        register(&mut selected, &plan, false, false, false, ("", ""));
        for target in ["aarch64-apple-ios", "aarch64-apple-ios-sim"] {
            let archive = selected.ios_plan(development, ("rust", target, "session"), false);
            let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.windows(2)
                    .any(|pair| pair
                        == ["--config", "profile.release.package.exact-plan.opt-level=3"]),
                speed
            );
        }
    }
}

#[test]
#[ignore = "checks the dynamic engine with real Cargo; run alone"]
pub(in crate::build) fn dynamic_recipe_compiles_the_engine_on_the_host() {
    let selected = Selected::of(&BuildAction::LinkOwn(Own::DynamicCore));
    let recipe = core_archive::ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-native", "session"),
        &selected,
    );
    let flags = recipe
        .iter()
        .find_map(|arg| arg.strip_prefix("build.rustflags=['"))
        .unwrap()
        .strip_suffix("']")
        .unwrap()
        .split("','")
        .collect::<Vec<_>>()
        .join(" ");
    let inherited = std::env::var("RUSTFLAGS").unwrap_or_default();
    let status = std::process::Command::new(env!("CARGO"))
        .current_dir(root())
        .args([
            "check",
            "--offline",
            "--locked",
            "-p",
            "exact-core-engine",
            "--lib",
        ])
        .env("RUSTFLAGS", format!("{inherited} {flags}"))
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("EXACT_CORE_LINKS")
        .env_remove("EXACT_ORIGIN_CODE")
        .status()
        .unwrap();
    assert!(status.success(), "dynamic recipe: {status}");
}

#[test]
fn native_measurement_selects_only_the_necessary_ios_archive_hooks() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let provider = root.join("modules/apple");
    std::fs::create_dir_all(&provider).unwrap();
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.wrap","name":"Wrap"},"modules":["wrap-field"]}"#,
    )
    .unwrap();
    let entry = root.join("app.contract");
    std::fs::write(
        &entry,
        "component App:\n  view:\n    wrap-field width=130\n",
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    for (source, measure) in [
        (
            "Field.factory(measureAtWidth: fit) { _, events in Field(events) }",
            true,
        ),
        ("Field.factory { _, events in Field(events) }", false),
    ] {
        std::fs::write(provider.join("Field.swift"), source).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        assert!(own.supports_worker());
        own.packages = native_views::local::ios(&plan, root).unwrap();
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        assert!(!own.supports_worker());
        let target = "aarch64-apple-ios";
        let archive = own.ios_plan(false, ("rust-native", target, "session"), false);
        for args in [
            core_archive_recipe("out", &archive, Some("links.rs")).unwrap(),
            core_archive::ios_dynamic_recipe("out", target, ("rust-typography", "inputs"), &own),
        ] {
            assert_eq!(
                args.join(" ").contains("exact_native_measure"),
                measure,
                "{source}"
            );
        }
    }
}

#[test]
fn capture_needs_hit_testing_without_key_or_press_fields() {
    let plan = contract::compile(
        r#"component App:
  state count = 0
  action hear:
    count = count + 1
  view:
    column pointerdowncapture=hear:
      text `${count}`
"#,
    )
    .unwrap();
    let own = registered_product(&plan, Own::Core, false, false);
    let archive = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
    let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
    assert!(!archive.uses_no_std());
    assert!(!args.iter().any(|arg| arg.contains("exact_event_facts")));
}
