use super::*;
use serde_json::json;

#[test]
fn unreadable_caltrain_fixture_is_internal() {
    let fixture = tempfile::tempdir().unwrap();
    fs::write(
        fixture.path().join("app.contract"),
        "data items: string[] from \"./missing.json\"\ncomponent App\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    let error = typecheck_caltrain(fixture.path(), &fixture.path().join("out")).unwrap_err();
    assert_eq!(error.class(), exact_diag::Class::Internal);
    assert!(error.to_string().contains("[data-unreadable]"), "{error}");
}

#[test]
fn canvas_choice_keys_need_a_control_or_a_reloadable_host() {
    for (item, keys) in [("text", false), ("button", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column role=\"listbox\":\n      {item} \"Tea\" role=\"option\"\n"
        )).unwrap();
        for resident in [false, true] {
            assert_eq!(
                Configuration::for_plan(&plan, resident).choice_keys,
                keys || resident
            );
        }
    }
}

#[test]
fn canvas_button_hints_follow_the_plan_or_reload_capability() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    for (attribute, hints) in [
        ("", false),
        (r#"aria-description="Sends a copy""#, true),
        (r#"aria-describedby="note""#, true),
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Share" {attribute}
      text "Sends a copy" id="note"
"#
        );
        fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&entry, "ios").unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected an ordinary plan");
        };
        let config = Configuration::for_plan(&plan, false);
        for [ibex_carrier, app_http, app_upload, app_download, app_secrets] in [
            [false; 5],
            [true, false, false, false, false],
            [true, true, false, false, false],
            [true, true, true, false, false],
            [true, true, true, true, false],
            [true, false, false, false, true],
        ] {
            let fixed = Host::Standalone {
                declares_activities: false,
                ibex_carrier,
                app_code: false,
                app_direct: false,
                app_http,
                app_upload,
                app_download,
                app_secrets,
            };
            let flags = config.rust_flags(fixed, false);
            assert_eq!(flags.contains("exact_advisory"), hints);
            assert!(!flags.contains("exact_access_focus"));
            assert!(!flags.contains("exact_popover_"));
            assert_eq!(flags.contains("exact_app_http"), app_http);
            assert_eq!(flags.contains("exact_app_upload"), app_upload);
            assert_eq!(flags.contains("exact_app_download"), app_download);
            assert_eq!(flags.contains("exact_app_secrets"), app_secrets);
            assert!(!flags.contains("exact_delivery_check"));
            let updates = Configuration {
                delivery_check: true,
                ..config
            };
            assert!(updates
                .rust_flags(fixed, false)
                .contains("exact_delivery_check"));
        }
        let flags = Configuration::for_plan(&plan, true)
            .rust_flags(Host::Resident(ResidentKind::Canvas), true);
        assert!(flags.contains("exact_advisory"));
        assert!(flags.contains("exact_popover_side"));
        assert!(flags.contains("exact_apple_backdrop"));
        assert!(!flags.contains("exact_app_http"));
    }
}

#[test]
fn a_canvas_app_reads_languages_when_it_declares_one_and_the_shared_host_always() {
    let source = "component App:\n  view:\n    column:\n      text \"One\"\n";
    for (source, declared) in [
        (source.to_owned(), false),
        (source.replace("\"One\"", "\"One\" lang=\"ja\""), true),
    ] {
        let plan = contract::compile(&source).unwrap();
        let fixed = Host::Standalone {
            declares_activities: false,
            ibex_carrier: false,
            app_code: false,
            app_direct: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        for (host, reads) in [
            (fixed, declared),
            (Host::Resident(ResidentKind::Canvas), true),
        ] {
            let resident = matches!(host, Host::Resident(_));
            let flags = Configuration::for_plan(&plan, resident).rust_flags(host, false);
            assert_eq!(flags.contains("exact_text_language"), reads, "{flags}");
        }
    }
    let shared = prebuilt::Recipe::new(ResidentKind::Core).rust_flags(true, None);
    assert!(shared.contains("exact_text_language"));
}

/// The Swift of the shared host always calls the reader of these limits, whatever the first app has.
#[test]
fn the_shared_library_exports_the_slider_limits() {
    let flags = |kind| prebuilt::Recipe::new(kind).rust_flags(true, None);
    assert!(flags(ResidentKind::Core).contains("exact_slider_limits"));
    assert!(!flags(ResidentKind::Canvas).contains("exact_slider_limits"));
}

#[test]
fn canvas_links_the_systems_distances_for_its_gap_or_an_edit() {
    for (gap, links) in [("8", false), ("\"-exact-system\"", true)] {
        let source =
            format!("component App:\n  view:\n    column gap={gap}:\n      text \"One\"\n");
        let plan = contract::compile(&source).unwrap();
        let fixed = Host::Standalone {
            declares_activities: false,
            ibex_carrier: false,
            app_code: false,
            app_direct: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        let config = Configuration::for_plan(&plan, false);
        for (host, development, links) in [
            (fixed, false, links),
            (fixed, true, true),
            (Host::Resident(ResidentKind::Canvas), false, true),
        ] {
            let flags = config.rust_flags(host, development);
            assert_eq!(!flags.contains("exact_no_system_spacing"), links, "{flags}");
        }
    }
}

#[test]
fn canvas_shim_selects_the_call_provider_for_each_host() {
    let app = root().join("apple/tool/tests/canvas/resident");
    let out = tempfile::tempdir().unwrap();
    let canvas: &[_] = &["canvas-draw"];
    let bundled: &[_] = &["canvas-draw", "ibex-carrier"];
    let remote: &[_] = &["canvas-draw", "app-calls"];
    let resident = Host::Resident(ResidentKind::CanvasCalls);
    for (host, session, development) in [
        (
            Host::Standalone {
                declares_activities: false,
                ibex_carrier: true,
                app_code: false,
                app_direct: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            bundled,
            None,
        ),
        (
            Host::Standalone {
                declares_activities: false,
                ibex_carrier: false,
                app_code: false,
                app_direct: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            canvas,
            None,
        ),
        (Host::Resident(ResidentKind::Canvas), canvas, Some(canvas)),
        (resident, canvas, Some(remote)),
    ] {
        let shim = Shim::write(&app, out.path(), host, false, None).unwrap();
        let manifest: toml::Value =
            toml::from_str(&fs::read_to_string(shim.manifest).unwrap()).unwrap();
        let deps = &manifest["dependencies"];
        assert_eq!(
            deps["exact-apple-session"]["features"],
            toml::Value::try_from(session).unwrap()
        );
        assert_eq!(
            deps.get("exact-apple-development")
                .map(|row| &row["features"]),
            development
                .map(|features| toml::Value::try_from(features).unwrap())
                .as_ref()
        );
    }
}

#[test]
fn a_refused_data_crate_is_a_finding_about_the_app() {
    let app = tempfile::tempdir().unwrap();
    fs::create_dir(app.path().join("data")).unwrap();
    let manifest = app.path().join("data/Cargo.toml");
    fs::write(manifest, "[package]\nname = \"empty-data\"\n").unwrap();
    let plan = contract::compile(include_str!("../../tests/canvas/resident/app.contract")).unwrap();
    let refusal = crate::selection::canvas(&plan, app.path(), None).unwrap_err();
    assert!(matches!(refusal, Failure::Check(_)), "{refusal}");
    assert!(refusal
        .to_string()
        .contains("implements DataSource 0 times"));
}

#[cfg(unix)]
#[test]
fn the_canvas_takes_the_apps_lock_configuration_and_state() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("app");
    resident::copy(&root().join("apple/tool/tests/canvas/workspace"), &app).unwrap();
    // A path in a manifest is relative to it.
    let edit = |file: &str, from: &str, to: &str| {
        let text = fs::read_to_string(app.join(file)).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        fs::write(app.join(file), text.replace(from, to)).unwrap();
    };
    edit("Cargo.toml", "../../../../..", root().to_str().unwrap());
    let host = Host::Resident(ResidentKind::Canvas);
    let target = scratch.path().join("target");
    let command = || -> Result<_> {
        let shim = Shim::write(&app, scratch.path(), host, false, None)?;
        let flags = "['--cfg','exact_canvas_draw']";
        let triple = catalogue::target(true);
        let mut args = cargo_args(&["build"], triple, &target, &shim.manifest, flags)?;
        let cargo = shim.cargo(&target, &mut args)?;
        Ok((shim, cargo, args))
    };

    let (shim, cargo, args) = command().unwrap();
    // A `--config` in `args` replaces each one before the subcommand.
    assert_eq!(cargo.get_args().count(), 0);
    let data = app.canonicalize().unwrap().join("data");
    assert_eq!(cargo.get_current_dir(), Some(data.as_path()));
    assert!(args.iter().any(|arg| arg == "--locked"), "{args:?}");
    assert!(!args.iter().any(|arg| arg == "--offline"), "{args:?}");
    let shim = shim.manifest.parent().unwrap();
    let read = |file: &str| fs::read_to_string(shim.join(file)).unwrap();
    assert!(read("Cargo.lock").contains("harbor.invalid"));
    assert!(read("link.rs").contains("app_data::feeds::Feeds"));

    // The app has a table for the target, so Cargo reads no `build.rustflags`.
    assert!(
        !args.iter().any(|arg| arg.starts_with("build.rustflags")),
        "{args:?}"
    );
    assert!(!read("release.toml").contains("rustflags"));
    let joined = args
        .iter()
        .filter_map(|arg| arg.strip_prefix("target."))
        .collect::<String>();
    for flag in ["--cfg harbor", "--cfg exact_canvas_draw", "=.=exact3"] {
        assert!(joined.contains(flag), "{flag}: {joined}");
    }

    fs::remove_file(app.join("Cargo.lock")).unwrap();
    let refusal = command().err().unwrap().to_string();
    let expected = "does not use tides 1.2.0. Run cargo generate-lockfile --manifest-path";
    assert!(refusal.contains(expected), "{refusal}");
}

#[test]
fn canvas_catalogs_select_the_reader_and_device_languages() {
    let source = include_str!("../../tests/canvas/resident/app.contract");
    let file = root().join("semantics/corpus/localized/texts.contract");
    let plain = contract::compile(source).unwrap();
    let translated = source.replace("text \"Change\"", "text t(\"plain\")");
    let translated = contract::compile_path_source(&file, &translated).unwrap();
    for (plan, localized) in [(plain, false), (translated, true)] {
        assert_eq!(plan.locale.is_some(), localized);
        for host in [
            Host::Standalone {
                declares_activities: false,
                ibex_carrier: false,
                app_code: false,
                app_direct: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            Host::Resident(ResidentKind::Canvas),
        ] {
            let resident = matches!(host, Host::Resident(_));
            let flags = Configuration::for_plan(&plan, resident).rust_flags(host, false);
            assert_eq!(flags.contains("exact_localized"), localized, "{flags}");
            assert_eq!(flags.contains("exact_wall_clock"), localized, "{flags}");
        }
    }
}

#[test]
fn resident_canvas_selects_wall_time_for_a_preview_with_a_countdown() {
    let source = include_str!("../../tests/canvas/resident/app.contract");
    let timed = source.replace(
        "text \"Change\"",
        r#"time datetime=5000 format="countdown""#,
    );
    for (input, reads_time) in [(source, false), (timed.as_str(), true)] {
        let plan = contract::compile(input).unwrap();
        let host = Host::Resident(ResidentKind::Canvas);
        let flags = Configuration::for_host(&plan, host).rust_flags(host, true);
        assert_eq!(flags.contains("exact_wall_clock"), reads_time);
    }
}

#[test]
fn canvas_clock_follows_the_plan_without_adding_an_archive() {
    for (source, clock) in [
        (
            include_str!("../../tests/canvas/retired-wake.contract"),
            true,
        ),
        (
            include_str!("../../tests/canvas/resident/app.contract"),
            false,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let selected = Configuration::for_plan(&plan, false);
        assert!(!selected.field_events);
        assert_eq!(selected.clock, clock);
    }
    for simulator in [false, true] {
        assert_eq!(super::super::archive_recipes(simulator).len(), 50);
    }
}

#[test]
fn canvas_input_only_registry_matches_the_product_capture_entries() {
    use super::super::captured_inputs::{emit_field_entries, FieldEntries};

    let plan = contract::compile(
        r#"component App
  state revealed = false
  state saved = ""
  action store(value: string)
    saved = value
  view
    column
      canvas surface=rectangle(2) width=12 height=12
      input type=(revealed ? "text" : "password") value=saved input=store aria-label="Editor"
"#,
    )
    .unwrap();
    assert!(crate::selection::native(&plan, "Canvas"));
    let selected = Configuration::for_plan(&plan, false);
    assert!(selected.secure_field && !selected.field_events);
    let (mut product_header, mut product_swift) = (String::new(), String::new());
    emit_field_entries(
        &mut Vec::new(),
        &mut product_header,
        &mut product_swift,
        FieldEntries {
            origin: None,
            canvas: true,
            selected: None,
            companion: false,
            submit: selected.field_submit,
            completion: true,
            commands: true,
            autofocus: true,
            number: false,
            next: false,
            prompt_return: false,
            image_queue_probe: false,
            secure: selected.secure_field,
            shown: selected.field_events,
        },
    );
    assert!(product_header.contains("exact_canvas_field_edit_queued"));
    assert!(!product_header.contains("field_completed"));
    assert!(!product_swift.contains("var capture = FieldCapture()"));
    let (registry_header, registry_swift) = crate::selection::swift(&plan.encode()).unwrap();
    for (output, registry, product) in [
        ("header", registry_header, product_header),
        ("Swift", registry_swift, product_swift),
    ] {
        assert!(!product.contains("text_with_capture"));
        assert_eq!(
            registry.contains("text_with_capture"),
            product.contains("text_with_capture"),
            "Canvas input-only registry {output} must agree with the product's capture entries"
        );
    }
}

#[test]
fn canvas_archive_must_be_reported_by_the_selected_manifest() {
    let record = |manifest: &str, crate_type: &str, output: &str| {
        json!({
            "reason": "compiler-artifact",
            "manifest_path": manifest,
            "target": {"crate_types": [crate_type]},
            "filenames": [output]
        })
    };
    let manifest = Path::new("canvas-link/Cargo.toml");
    let path = "cargo-products/selected.a";
    let dependency = record(
        "dependency/Cargo.toml",
        "staticlib",
        "cargo-products/dependency.a",
    );
    let wrong_type = record(manifest.to_str().unwrap(), "rlib", path);
    let selected = record(manifest.to_str().unwrap(), "staticlib", path);
    let without_product = format!("{dependency}\n{wrong_type}");
    assert!(product_archive(&without_product, manifest)
        .unwrap_err()
        .to_string()
        .contains("did not report the Canvas product archive"));
    assert_eq!(
        product_archive(&format!("{without_product}\n{selected}"), manifest).unwrap(),
        Path::new(path)
    );
    assert!(
        product_archive(&format!("{selected}\n{selected}"), manifest)
            .unwrap_err()
            .to_string()
            .contains("more than one Canvas product archive")
    );
}

#[test]
fn canvas_resident_defines_follow_plan_status_and_inert() {
    let stub = contract::compile_path(&root().join("apple/development/app.contract")).unwrap();
    assert!(!crate::selection::status_announcements(&stub));
    assert!(!prebuilt::authored_inert(&stub));

    for (name, source, want_status, want_inert) in [
        (
            "plain",
            "component App\n  view\n    canvas surface=tile width=40 height=40\n",
            false,
            false,
        ),
        (
            "status",
            "component App\n  view\n    column\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            false,
        ),
        (
            "inert",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n",
            false,
            true,
        ),
        (
            "both",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            true,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let config = Configuration::for_plan(&plan, true);
        assert_eq!(config.status_announcements, want_status, "{name}");
        assert_eq!(config.authored_inert, want_inert, "{name}");
        for (label, kind) in [
            ("canvas", ResidentKind::Canvas),
            ("canvas-calls", ResidentKind::CanvasCalls),
        ] {
            let defines = config.resident_swift_defines(kind);
            let has = |flag: &str| defines.windows(2).any(|pair| pair == ["-D", flag]);
            assert_eq!(has("STATUS_ANNOUNCEMENTS"), want_status, "{name} {label}");
            assert_eq!(has("AUTHORED_INERT"), want_inert, "{name} {label}");
        }
    }
}

#[cfg(unix)]
#[test]
fn canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured() {
    use std::{env, process::Command};

    const CHILD: &str = "EXACT_TEST_CANVAS_WRAPPER";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "build::canvas::tests::canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured",
            ])
            .env(CHILD, "1")
            .env("RUSTC_WORKSPACE_WRAPPER", "/usr/bin/env")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let workspace = env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("canvas-wrapper-{}", std::process::id()));
    fs::create_dir(&workspace).unwrap();
    let _cleanup = prebuilt::Building(workspace.clone());
    fs::create_dir_all(workspace.join("toolchain/device")).unwrap();
    let input = catalogue::REMAP_WRAPPER;
    fs::copy(root().join(input), workspace.join(input)).unwrap();
    let manifest = workspace.join("Cargo.toml");
    fs::write(&manifest, "[package]\nname = 'canvas-probe'\nversion = '0.0.0'\n[lib]\npath = 'lib.rs'\ncrate-type = ['staticlib']\n").unwrap();
    let source = workspace.join("wrapper-source.rs");
    fs::write(
        &source,
        r#"
#[no_mangle]
pub extern "C" fn canvas_source() -> *const u8 { file!().as_ptr() }
"#,
    )
    .unwrap();
    fs::write(workspace.join("lib.rs"), format!("include!({source:?});\n")).unwrap();
    let version = run("rustc", &strings(&["-vV"])).unwrap();
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    let wrapper = workspace.join(catalogue::REMAP_WRAPPER);
    let original = fs::read(&wrapper).unwrap();
    let configuration = Configuration::for_plan(
        &contract::compile("component App\n  view\n    text \"Canvas\"\n").unwrap(),
        true,
    );
    for kind in [ResidentKind::Canvas, ResidentKind::CanvasCalls] {
        fs::write(&wrapper, &original).unwrap();
        let target = workspace.join(kind.calls().to_string());
        let mut args = cargo_args(
            &["build", "--message-format=json-render-diagnostics"],
            host,
            &target,
            &manifest,
            &configuration.rust_flags(Host::Resident(kind), true),
        )
        .unwrap();
        if !kind.calls() {
            let mut seed = Command::new("cargo");
            seed.env_remove("RUSTC_WRAPPER");
            let refusal = catalogue::run_recipe_command(&workspace, seed, "cargo", &args)
                .unwrap_err()
                .to_string();
            assert!(
                refusal.contains("toolchain/device/remap-rustc /usr/bin/env ")
                    && (refusal.contains("env: illegal option -- p")
                        || refusal.contains("env: unrecognized option '--print'")),
                "{refusal}"
            );
        }
        let cargo = catalogue::device_cargo(&workspace, &target, &mut args).unwrap();
        fs::write(&wrapper, "#!/bin/sh\necho live wrapper >&2\nexit 73\n").unwrap();
        let output = catalogue::run_recipe_command(&workspace, cargo, "cargo", &args).unwrap();
        let archive = product_archive(&output, &manifest).unwrap();
        let bytes = fs::read(archive).unwrap();
        let remapped = b"exact3/wrapper-source.rs";
        assert!(bytes
            .windows(remapped.len())
            .any(|window| window == remapped));
    }
}

#[test]
fn resident_canvas_captures_presses_and_hover_without_a_reader_in_the_initial_plan() {
    let plan = contract::compile(include_str!("../../tests/canvas/resident/app.contract")).unwrap();
    let standalone = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: false,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    for host in [
        standalone,
        Host::Resident(ResidentKind::Canvas),
        Host::Resident(ResidentKind::CanvasCalls),
    ] {
        let resident = matches!(host, Host::Resident(_));
        let config = Configuration::for_plan(&plan, resident);
        let rust = config.rust_flags(host, true);
        let swift = config
            .swift_input_flags()
            .any(|flag| flag == "CANVAS_FIELD_EVENTS");
        assert_eq!(config.hover_look, resident);
        assert_eq!(rust.contains("exact_hover_pointer"), resident);
        assert_eq!(rust.contains("exact_pointer_events"), resident);
        assert_eq!(rust.contains("exact_pointer_samples"), resident);
        assert_eq!(rust.contains("exact_touch_facts"), resident);
        assert_eq!(rust.contains("exact_context_events"), resident);
        assert_eq!(config.hover, resident);
        if let Host::Resident(kind) = host {
            assert!(config
                .resident_swift_defines(kind)
                .iter()
                .any(|flag| flag == "HOVER"));
        }
        assert_eq!(rust.contains("exact_press_detail"), resident);
        assert_eq!(rust.contains("exact_canvas_field_events"), resident);
        assert_eq!(swift, resident);
    }
}

#[test]
fn a_development_host_takes_the_keys_of_the_apps_canvas() {
    for (attributes, chosen) in [
        ("", (false, false)),
        ("tabindex=0 keydown=hear", (true, false)),
        ("tabindex=0 keydown=hear inputmode=\"text\"", (true, true)),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state last = ""
  action hear(key: string):
    last = key
  view:
    canvas surface=rectangle(2) width=12 height=12 {attributes}
"#
        ))
        .unwrap();
        for resident in [false, true] {
            let config = Configuration::for_plan(&plan, resident);
            assert_eq!(
                (config.key_canvas, config.canvas_keyboard),
                chosen,
                "{attributes} {resident}"
            );
            assert_eq!(config.field_keys, chosen.0, "{attributes}");
        }
    }
}

#[test]
fn canvas_inline_cancel_and_composition_use_the_shown_native_entry() {
    for handler in [
        "value=text input=edit",
        "value=text compositionend=finish",
        r#"type="search" bind=text cancel=clear"#,
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state text = ""
  action edit(value: string, e: InputEvent):
    text = value
  action finish(value: string):
    text = value
  action clear:
    text = ""
  view:
    column:
      canvas surface=rectangle(2) width=12 height=12
      input {handler} aria-label="Word"
"#
        ))
        .unwrap();
        let config = Configuration::for_plan(&plan, false);
        assert!(
            config
                .swift_input_flags()
                .any(|f| f.contains("CANVAS_FIELD_EVENTS")),
            "{handler}"
        );
        assert!(config
            .rust_flags(
                Host::Standalone {
                    declares_activities: false,
                    ibex_carrier: false,
                    app_code: false,
                    app_direct: false,
                    app_http: false,
                    app_upload: false,
                    app_download: false,
                    app_secrets: false,
                },
                false
            )
            .contains("exact_canvas_field_events"));
    }
}

#[test]
fn popover_side_matches_the_resident_and_canvas_archive() {
    let plan = crate::build::scene_headers::panel(r#"position-anchor="--word""#);
    let fixed = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: false,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    let flags = Configuration::for_plan(&plan, false).rust_flags(fixed, false);
    assert!(flags.contains("exact_popover_side"), "{flags}");
    assert!(flags.contains("exact_popover_anchor"), "{flags}");
    assert!(!flags.contains("exact_popovers"));
    assert!(!flags.contains("exact_apple_backdrop"), "{flags}");
    let plan = contract::compile(include_str!("../../tests/alerts/backdrop.contract")).unwrap();
    let flags = Configuration::for_plan(&plan, false).rust_flags(fixed, false);
    assert!(flags.contains("exact_apple_backdrop"), "{flags}");
    let plan = contract::compile(include_str!(
        "../../tests/dialog_access/modal-popover.contract"
    ))
    .unwrap();
    let flags = Configuration::for_plan(&plan, false).rust_flags(fixed, false);
    assert!(flags.contains("exact_popovers"), "{flags}");
}

#[test]
fn canvas_focus_listener_selects_shown_input() {
    for (listener, cfg) in [
        ("accessibilityfocuschange=visit", "exact_access_focus"),
        ("focusin=enter", "exact_control_events"),
        ("keydown=hear", "exact_key_routes"),
        ("keycapture=hear", "exact_key_routes"),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state active = false
  action visit(within: bool):
    active = within
  action hear(key: string):
    preventDefault()
  action enter:
    active = true
  view:
    column {listener}:
      button "Open" press=enter
      canvas surface=rectangle(2) width=12 height=12
      text (active ? "On" : "Off")
"#
        ))
        .unwrap();
        let config = Configuration::for_plan(&plan, false);
        let flags = config.rust_flags(
            Host::Standalone {
                declares_activities: false,
                ibex_carrier: false,
                app_code: false,
                app_direct: false,
                app_http: false,
                app_upload: false,
                app_download: false,
                app_secrets: false,
            },
            false,
        );
        assert!(flags.contains(cfg), "{listener}");
        let mut hooks = crate::build::swift_hooks::SwiftHooks::default();
        hooks.canvas = true;
        hooks.field_keys = config.field_keys;
        hooks.select_event_fields(&plan, false);
        let mut header = String::new();
        hooks.link_control_focus(&mut Vec::new(), &mut header, &mut String::new());
        assert_eq!(
            header.contains("exact_session_take_key_decision("),
            cfg == "exact_key_routes"
        );
        assert_eq!(flags.contains("exact_key_routes"), config.field_keys);
        assert!(config.field_events);
    }
}

#[test]
fn canvas_activities_need_a_declaration() {
    let plan = contract::compile(
        r#"type Facts = { linked: bool }
component App:
  resource facts = exactActivities() as shape Facts
  view:
    text `${facts.linked}`
"#,
    )
    .unwrap();
    for declares_activities in [false, true] {
        let host = Host::Standalone {
            declares_activities,
            ibex_carrier: false,
            app_code: false,
            app_direct: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        let mut config = Configuration::for_host(&plan, host);
        config.widget_values = !declares_activities;
        assert_eq!(
            config
                .rust_flags(host, false)
                .contains("exact_widget_values"),
            !declares_activities
        );
        assert_eq!(config.activities, declares_activities);
        assert_eq!(
            config.rust_flags(host, false).contains("exact_activities"),
            declares_activities
        );
    }
}

/// Refuse an outer library that links the crate twice or leaves out one of its exports.
fn check_both(manifest: &str, link: &str, flags: &str) -> std::result::Result<(), &'static str> {
    let manifest: toml::Table = manifest.parse().unwrap();
    let data = |row: &&toml::Value| {
        let path = row.get("path").and_then(|path| path.as_str());
        path.is_some_and(|path| path.ends_with("/data"))
    };
    let dependencies = manifest["dependencies"].as_table().unwrap();
    if dependencies.values().filter(data).count() != 1 {
        return Err("one crate");
    }
    for (entry, missing) in [
        ("fn exact_host_canvas_session(", "the drawer"),
        ("fn exact_open_queries(", "the queries"),
    ] {
        if link.matches(entry).count() != 1 {
            return Err(missing);
        }
    }
    if !flags.contains("'exact_live_queries'") {
        return Err("the query flag");
    }
    Ok(())
}

#[test]
fn one_library_links_caltrain_drawer_with_compiled_app_code_without_live_queries() {
    let app = root().join("apps/caltrain");
    let plan = contract::compile_path_ported_for_target(&app.join("app.contract"), "ios");
    let contract::PortCompiled::Ordinary(plan, _) = plan.unwrap() else {
        panic!("expected an ordinary plan");
    };
    let manifest = contract::Manifest::read(&app).unwrap();
    assert!(queries::ios(&app, &manifest, &plan, false)
        .unwrap()
        .is_none());
    let plain_host = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: false,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    let app_code_host = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: true,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    let out = tempfile::tempdir().unwrap();
    let shim = Shim::write(&app, out.path(), app_code_host, true, None).unwrap();
    let link = fs::read_to_string(shim.manifest.with_file_name("link.rs")).unwrap();
    assert!(link.contains("fn exact_host_canvas_session("));
    assert!(!link.contains("fn exact_open_queries("));
    let config = Configuration::for_host(&plan, app_code_host);
    let plain = config.rust_flags(plain_host, false);
    assert!(!plain.contains("exact_live_queries"));
    assert!(!plain.contains("exact_app_library"));
    let with_code = config.rust_flags(app_code_host, false);
    assert!(with_code.contains("exact_app_library"));
    assert!(!with_code.contains("exact_live_queries"));
}

/// A crate that answers Caltrain's queries and draws its map.
pub(in crate::build) fn write_query_crate(app: &Path) {
    fs::create_dir_all(app.join("logic/src")).unwrap();
    fs::create_dir_all(app.join("data/src")).unwrap();
    fs::write(
        app.join("logic/Cargo.toml"),
        format!(
            "[package]\nname = \"caltrain-logic\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [lib]\ncrate-type = [\"cdylib\"]\n\
             [dependencies]\ncaltrain-data = {{ path = \"../data\" }}\n\
             exact-logic-abi = {{ path = {:?} }}\n",
            root().join("logic/abi")
        ),
    )
    .unwrap();
    fs::write(
        app.join("logic/src/lib.rs"),
        "exact_logic_abi::export!(caltrain_data::Caltrain, caltrain_data::Caltrain);\n\
         exact_logic_abi::export_draw!(caltrain_data::Caltrain);\n",
    )
    .unwrap();
    fs::write(
        app.join("data/Cargo.toml"),
        format!(
            "[package]\nname = \"caltrain-data\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
             [dependencies]\nexact-data-seam = {{ path = {:?} }}\n",
            root().join("data/seam")
        ),
    )
    .unwrap();
    fs::write(
        app.join("data/src/lib.rs"),
        "pub struct Caltrain;\nimpl DataSource for Caltrain {}\n",
    )
    .unwrap();
}

#[test]
fn one_library_links_the_crate_once_for_its_drawer_and_its_queries() {
    let app = root().join("apps/caltrain");
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().join("app");
    write_query_crate(&dir);
    let plan = contract::compile_path_ported_for_target(&app.join("app.contract"), "ios");
    let contract::PortCompiled::Ordinary(plan, _) = plan.unwrap() else {
        panic!("expected an ordinary plan");
    };
    let queries = queries::select(&dir, "caltrain-logic", false).unwrap();
    let host = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: false,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    let out = tempfile::tempdir().unwrap();
    let write = |queries| {
        let shim = Shim::write(&dir, out.path(), host, true, queries).unwrap();
        let link = shim.manifest.with_file_name("link.rs");
        (
            fs::read_to_string(shim.manifest).unwrap(),
            fs::read_to_string(link).unwrap(),
        )
    };
    let (manifest, drawing) = write(None);
    let (both, link) = write(Some(&queries));
    assert_eq!(both, manifest);
    // An app without queries keeps the library that only draws.
    assert_eq!(link.strip_prefix(&drawing), Some(&*queries::open(&queries)));
    let mut config = Configuration::for_host(&plan, host);
    let plain = config.rust_flags(host, false);
    assert!(!plain.contains("exact_live_queries"));
    config.live_queries = true;
    let flags = config.rust_flags(host, false);
    check_both(&both, &link, &flags).unwrap();
    assert_eq!(check_both(&both, &drawing, &flags), Err("the queries"));
    assert_eq!(
        check_both(&both, &queries::open(&queries), &flags),
        Err("the drawer")
    );
    assert_eq!(check_both(&both, &link, &plain), Err("the query flag"));
    let mut twice: toml::Table = both.parse().unwrap();
    let dependencies = twice["dependencies"].as_table_mut().unwrap();
    let copy = dependencies["app-data"].clone();
    dependencies.insert("second".into(), copy);
    assert_eq!(
        check_both(&twice.to_string(), &link, &flags),
        Err("one crate")
    );
    // Caltrain reads the date, so its library exports the refresh that the host calls.
    assert!(flags.contains("'exact_wall_clock'"));
    config.wall_clock = false;
    assert!(!config
        .rust_flags(host, false)
        .contains("'exact_wall_clock'"));
}

#[test]
fn canvas_keyboard_context_follows_the_plan_or_reload_capability() {
    for (attrs, selected) in [("", false), (r#"-exact-keyboard-context="word""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    input aria-label=\"Word\" {attrs}\n"
        ))
        .unwrap();
        for resident in [false, true] {
            let recipe = prebuilt::Recipe::new(ResidentKind::Canvas);
            let config = Configuration::for_plan(&plan, resident);
            let flags = recipe.rust_flags(resident, Some(config));
            assert_eq!(
                flags.contains("exact_keyboard_context"),
                resident || selected
            );
        }
    }
}

#[test]
fn canvas_links_the_pointer_readers_its_handlers_need() {
    let recipe = prebuilt::Recipe::new(ResidentKind::Canvas);
    for (handler, field, facts, samples) in [
        ("pointerdowncapture", "e.offsetX", true, false),
        ("pointerdown", "e.offsetX", false, false),
        ("pointerdown", "e.width", true, false),
        ("pointermove", "e.width + e.samples.length", true, true),
        ("contextmenu", "e.height", true, false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state n = 0
  action read(e: PointerEvent):
    n = {field}
  view:
    column {handler}=read:
      canvas surface=rectangle(36, "red") width=100 height=32
"#
        ))
        .unwrap();
        let flags = recipe.rust_flags(false, Some(Configuration::for_plan(&plan, false)));
        let menu = handler == "contextmenu";
        for (flag, needed) in [
            ("exact_touch_facts", facts),
            ("exact_pointer_events", !menu),
            ("exact_context_events", menu),
            ("exact_pointer_samples", samples),
            ("exact_canvas_field_events", true),
        ] {
            assert_eq!(flags.contains(flag), needed, "{handler} {flag}");
        }
    }
}

#[test]
fn an_app_that_draws_a_canvas_can_have_the_uniform_renderer() {
    let app = root().join("apps/caltrain");
    let mut manifest = contract::Manifest::read(&app).unwrap();
    manifest.json["renderer"] = "uniform".into();
    let action = BuildAction::LinkPath {
        core: true,
        out: None,
    };
    let options = Options::development(true);
    let (own, _) =
        account_origin::tests::admit_origin(&app, &manifest, action, options, false).unwrap();
    assert!(own.config.uniform);
    // The archive of such an app then has the lines of glyphs that the renderer draws.
    let host = Host::Resident(ResidentKind::Canvas);
    let text = |uniform| {
        let config = Configuration {
            uniform,
            ..Default::default()
        };
        config.rust_flags(host, true).contains("exact_tier2_text")
    };
    assert_eq!([false, true].map(text), [false, true]);
}
