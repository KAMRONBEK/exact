use super::*;
use exact_module_schema::local::{media, scanner, MAPS, NOTIFICATIONS};

/// Compiles an app for iOS. `leaf` is one line of its view and may press `go`.
fn compiled(
    app: &Path,
    package: &str,
    canvas: bool,
    (names, state, go, leaf): (&str, &str, &str, &str),
) -> exact_plan::Plan {
    let uses = if names.is_empty() {
        String::new()
    } else {
        format!("use {names} from \"{package}\"")
    };
    let mut source = format!(
        "{uses}\ncomponent App:\n  state done = false\n{state}  action go:\n    {go}\n  view:\n    column:\n      {leaf}\n"
    );
    if canvas {
        source.push_str("      canvas surface=rectangle() width=9 height=9\n");
    }
    compile(app, &source)
}

fn compile(app: &Path, source: &str) -> exact_plan::Plan {
    let entry = app.join("app.contract");
    fs::write(&entry, source).unwrap();
    match contract::compile_path_ported_for_target(&entry, "ios").unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        _ => panic!("expected an ordinary app"),
    }
}

#[test]
fn surfaces_and_worlds_link_the_same_providers_as_a_plain_app() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir_all(app.join("modules/ping/ios")).unwrap();
    fs::write(app.join("modules/ping/ios/Ping.swift"), "").unwrap();
    let interface = "module:\n  async read() -> string\n";
    fs::write(app.join("modules/ping/module.contract"), interface).unwrap();
    let button = r#"button "Go" press=go"#;
    let send = "  mutation reply as shape string\n";
    let set = "done = true";
    let push = "  mutation reply as shape PushSubscription\n";
    let level = "  resource level = audioLevel() as shape number\n";
    let map = r#"map center=MapCenter(latitude=1, longitude=2) zoom=12 width=9 height=9"#;
    let scanner = r#"barcode-scanner active=done formats=["qr_code"] width=9 height=9"#;
    for (package, call, app_text) in [
        (
            "local/ping",
            "`read`",
            ("read", send, "send reply = read()", button),
        ),
        (
            media::PACKAGE_ID,
            "`startAudioRecording`",
            ("startAudioRecording", "", "startAudioRecording()", button),
        ),
        (
            media::PACKAGE_ID,
            "`audioLevel`",
            ("audioLevel", level, set, "text `${level}`"),
        ),
        (
            NOTIFICATIONS,
            "`scheduleLocal`",
            (
                "scheduleLocal",
                "",
                "scheduleLocal(id=\"a\", title=\"Read\")",
                button,
            ),
        ),
        (
            NOTIFICATIONS,
            "`subscribePush`",
            (
                "subscribePush, PushSubscription",
                push,
                "send reply = subscribePush()",
                button,
            ),
        ),
        (
            NOTIFICATIONS,
            "`setAppBadge`",
            ("setAppBadge", "", "setAppBadge(count=2)", button),
        ),
        (MAPS, "the `map` view", ("Map, MapCenter", "", set, map)),
        (
            scanner::PACKAGE_ID,
            "the `barcode-scanner` view",
            ("barcode-scanner", "", set, scanner),
        ),
        ("", "", ("", "", set, button)),
    ] {
        let mut manifest = serde_json::json!({
            "app": {"id": "org.example.beside", "name": "Beside"},
            "packages": [package],
            "grants": ["media.microphone", "media.camera", "notifications.deliver", "notifications.push"],
            "apple": {"permissions": {"NSMicrophoneUsageDescription": "Notes", "NSCameraUsageDescription": "Scan"}},
        });
        if package.is_empty() {
            manifest["packages"] = serde_json::json!([]);
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let plain = compiled(app, package, false, app_text);
        let build = |plan: &exact_plan::Plan, manifest: &serde_json::Value, world, data| {
            let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
            own.set_worlds(world);
            own.select_plan_providers(plan, manifest, app, (data, false, false))?;
            let archive = own.ios_plan(false, ("core", "aarch64-apple-ios", "session"), false);
            assert_eq!(archive.worlds, world);
            Ok::<_, Failure>((
                archive.app_modules,
                archive.app_module_views,
                own.packages.receipt,
            ))
        };
        crate::admit_ios_plan(&plain, app, false).unwrap();
        let providers = build(&plain, &manifest, false, false).unwrap();
        assert_eq!(providers.0 || providers.1, !package.is_empty());
        let plan = compiled(app, package, true, app_text);
        for (drawing, value) in [
            ("surfaces", "meter_view::Meter"),
            ("worlds", "exact-game-vector-swarm"),
            ("data", ""),
        ] {
            let mut drawn = manifest.clone();
            let crate_file = app.join("data/Cargo.toml");
            let data = drawing == "data";
            if data {
                fs::create_dir_all(app.join("data")).unwrap();
                fs::write(&crate_file, "").unwrap();
            } else {
                drawn[drawing] = serde_json::json!({"rectangle": value});
            }
            fs::write(app.join("app.json"), drawn.to_string()).unwrap();
            let check = crate::admit_ios_plan(&plan, app, false);
            let selected = build(&plan, &drawn, !data, data);
            let case = format!("{package} {call} {drawing}");
            assert_eq!(
                check.is_ok(),
                selected.is_ok(),
                "{case}: {check:?} {selected:?}"
            );
            if !data {
                assert!(check.is_ok(), "{case}: {check:?}");
                assert_eq!(selected.unwrap(), providers, "{case}");
                if package == "local/ping" || package.is_empty() {
                    check_swift_link(app, drawing, !package.is_empty());
                }
                continue;
            }
            assert_eq!(check.is_ok(), package.is_empty(), "{case}: {check:?}");
            if let Err(refusals) = check {
                let [refusal] = &refusals[..] else {
                    panic!("{case}: {refusals:?}");
                };
                let what = format!("{call} from `{package}`");
                assert!(refusal.message.contains(&what), "{case}: {refusal:?}");
                assert_eq!(
                    refusal.guidance,
                    Some(format!(
                        "Remove {call} or each `canvas` that `data/` draws."
                    ))
                );
                assert_eq!(refusal.sites().count(), 1, "{case}: {refusal:?}");
            }
            fs::remove_file(crate_file).unwrap();
        }
    }
}

fn check_swift_link(app: &Path, drawing: &str, provider: bool) {
    for options in [Options::development(true), Options::release(true)] {
        let build = super::super::prebuilt_reader_tests::Linked::of(
            BuildAction::LinkOwn(Own::Core),
            options,
            &app.join("app.contract"),
            &Default::default(),
        )
        .unwrap();
        let links = fs::read_to_string(build.out.path().join("Links.swift")).unwrap();
        assert!(links.contains("WorldView.self"));
        assert_eq!(links.contains("SurfaceView.self"), drawing == "surfaces");
        assert_eq!(links.contains("pumpAppModules()"), provider);
    }
}

fn release(app: &Path) -> Result<super::super::prebuilt_reader_tests::Linked> {
    super::super::prebuilt_reader_tests::Linked::of(
        BuildAction::LinkOwn(Own::Core),
        Options::release(true),
        &app.join("app.contract"),
        &Default::default(),
    )
}

#[test]
fn a_surface_admits_tools_only_when_ios_turns_them_into_app_intents() {
    let app = tempfile::tempdir().unwrap();
    let app = app.path();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.pane", "name": "Pane"},
        "surfaces": {"pane": "pane_view::Pane"},
        "host": {"ios": {"minimumOS": "17.0"}},
        "intents": {"tools": {"addNote": {"title": "Add Note", "apple": {}, "doors": ["apple"]}}}
    });
    let write = |m: &serde_json::Value| fs::write(app.join("app.json"), m.to_string()).unwrap();
    write(&manifest);
    let plan = compile(
        app,
        r#"component App:
  state count = 0
  tool addNote writes additive "Add a note." = add
    returns count
  action add(title: string):
    count = count + 1
  view:
    column:
      text count.toString()
      canvas surface=pane() width=80 height=40
"#,
    );
    crate::admit_ios_plan(&plan, app, false).unwrap();
    release(app).unwrap();
    manifest.as_object_mut().unwrap().remove("intents");
    write(&manifest);
    let errors = crate::admit_ios_plan(&plan, app, false).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.key.as_deref() == Some("table.tools")),
        "{errors:?}"
    );
    let error = release(app).err().expect("a tool needs an App Intent");
    assert!(error.to_string().contains("table.tools"), "{error}");
}

#[test]
fn app_surfaces_keep_standalone_uikit_links() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let entry = app.join("app.contract");
    let source = r##"routes nav:
  home "/"
component App:
  state w = 0
  state played = false
  action copy:
    copyText("hello")
    copyImage("#label")
  action read:
    showFile("app:/data/plan.pdf")
  action resized(width: number, height: number):
    w = width
  action onPlay:
    played = true
  view:
    column resize=resized:
      canvas surface=pane() width=300 height=200
      text searchParam(top(nav), "text") id="label"
      button "Copy" press=copy
      button "Read" press=read
      video src="https://example.com/demo.mp4" play=onPlay width=160 height=90
"##;
    fs::write(&entry, source).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.pane", "name": "Pane"},
        "grants": ["clipboard.write", "fs.read app:/data"],
        "surfaces": {"pane": "pane_view::Pane"},
        "share_target": {"action": "/", "params": {"text": "text"}}
    });
    let write =
        |value: &serde_json::Value| fs::write(app.join("app.json"), value.to_string()).unwrap();
    write(&manifest);
    let (plan, _) = contract::compile_path_source_mapped(&entry, source).unwrap();
    crate::admit_ios_plan(&plan, app, false).unwrap();
    let build = release(app).unwrap();
    let links = fs::read_to_string(build.out.path().join("Links.swift")).unwrap();
    for symbol in [
        "SurfaceView.self",
        "takeClipboardWrites",
        "GeometryObservers",
        "let sharePrefix",
    ] {
        assert!(links.contains(symbol), "{symbol}");
    }
    manifest["worlds"] = serde_json::json!({"game": "exact-game-vector-swarm"});
    write(&manifest);
    let errors = crate::admit_ios_plan(&plan, app, false).unwrap_err();
    for key in [
        "command.copyImage",
        "command.showFile",
        "handlers.event.resize",
        "handlers.player-unlinked",
        "share_target",
    ] {
        assert!(
            errors.iter().any(|e| e.key.as_deref() == Some(key)),
            "{errors:?}"
        );
    }
    let error = release(app)
        .err()
        .expect("a game world must refuse the build");
    assert!(error.to_string().contains("share_target"), "{error}");
}

#[test]
fn a_surface_selects_the_apps_text_and_orientation_readers() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let source = include_str!("../../tests/appearance/SurfaceText.contract");
    let manifest = serde_json::json!({
        "app": {"id": "org.example.meter", "name": "Meter"},
        "surfaces": {"meter": "meter_view::Meter"}
    });
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let (plan, _) = contract::compile_path_source_mapped(&entry, source).unwrap();
    crate::admit_ios_plan(&plan, app.path(), false).unwrap();
    let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    own.set_worlds(true);
    own.select_plan_providers(&plan, &manifest, app.path(), (false, false, false))
        .unwrap();
    let archive = own.ios_plan(
        false,
        ("rust-native", "aarch64-apple-ios", "session"),
        false,
    );
    let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
    for flag in [
        "exact_core_product",
        "exact_apple_world",
        "exact_orientationlock",
        "exact_field_decorations",
        "exact_inline_atoms",
        "EXACT_CORE_LINKS",
    ] {
        assert!(args.iter().any(|arg| arg.contains(flag)), "{flag}");
    }
}

/// Whether the GPU session of an iOS app can run what its check accepts.
#[test]
fn a_surface_links_a_session_restart_and_vertical_text() {
    let app = tempfile::tempdir().unwrap();
    let app = app.path();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.meter", "name": "Meter"},
        "surfaces": {"rectangle": "meter_view::Meter"}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let archive = |go: &str, leaf: &str| {
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  state done = false
  action go:
    {go}
  view:
    column navigationKey="home":
      button "Go" press=go
      {leaf}
      canvas surface=rectangle() width=9 height=9
"#
        );
        let plan = compile(app, &source);
        crate::admit_ios_plan(&plan, app, false).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.set_worlds(true);
        own.select_plan_providers(&plan, &manifest, app, (false, false, false))
            .unwrap();
        let commands = sharing::select(&plan, false, false, false).unwrap();
        commands.configure_archive(&mut own.config);
        let links = own
            .config
            .emit_links(&plan, false, None, &mut Default::default())
            .unwrap();
        let recipe = own.ios_plan(
            false,
            ("rust-native", "aarch64-apple-ios", "session"),
            false,
        );
        let args = core_archive_recipe("out", &recipe, Some("links.rs")).unwrap();
        // The session takes vertical text from the generated links.
        let vertical = links.contains(".with_vertical_text()");
        let session = exact_core_link::drawing_window(exact_core_plan::StyleColumn::Ios, vertical);
        let host = exact_core_plan::AdmissionHost::UIKit;
        let missing = session.admit_on(host, &plan, |_, _| {}).unwrap().missing;
        assert!(missing.is_empty(), "{missing:?}");
        (args, vertical)
    };
    let restarts = |args: &[String]| args.iter().any(|arg| arg.contains("exact_restart_session"));
    let plain = r#"text "今日""#;
    archive(
        "done = true",
        r#"text "Badge" visibility=(done ? "hidden" : "visible")"#,
    );
    let columns = r#"text "今日" height=130 writing-mode="vertical-rl""#;
    let (args, vertical) = archive("done = true", plain);
    assert!(!restarts(&args) && !vertical);
    assert_eq!(archive("done = true", columns), (args, true));
    let (args, vertical) = archive(r#"restartSession(path("home"))"#, plain);
    assert!(restarts(&args) && !vertical);
}

#[test]
fn a_shader_canvas_keeps_the_apps_uikit_commands() {
    use exact_module_schema::local::shader::PACKAGE_ID;

    let app = tempfile::tempdir().unwrap();
    let app = app.path();
    fs::create_dir(app.join("assets")).unwrap();
    let shader = "@fragment fn fog() -> @location(0) vec4f { return vec4f(1); }\n";
    fs::write(app.join("assets/fog.wgsl"), shader).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.fog", "name": "Fog"},
        "packages": [PACKAGE_ID],
        "grants": ["clipboard.write"]
    });
    let write =
        |value: &serde_json::Value| fs::write(app.join("app.json"), value.to_string()).unwrap();
    write(&manifest);
    let source = format!(
        r#"use shader from "{PACKAGE_ID}"
component App:
  action copy:
    copyText("hello")
  view:
    column:
      button "Copy" press=copy
      canvas surface=shader(src="assets/fog.wgsl") width=80 height=40 aria-hidden=true
"#
    );
    let plan = compile(app, &source);
    crate::admit_ios_plan(&plan, app, false).unwrap();
    let built = release(app).unwrap();
    let links = fs::read_to_string(built.out.path().join("Links.swift")).unwrap();
    assert!(links.contains("takeClipboardWrites"));
    assert!(links.contains("SurfaceView.self"));

    // Compiled app code combines cleanly with a shader canvas and `export_draw!`.
    fs::write(
        app.join("app.c"),
        r#"#include "exact_types.h"
typedef struct { int unused; } Fog;
static void title(Fog *app, exact_call *call) {
    exact_answer_title(call, exact_str_lit("Fog"));
}
EXACT_EXPORT(Fog, title);
"#,
    )
    .unwrap();
    manifest["host"] = serde_json::json!({"ios": {"minimumOS": "17.0"}});
    write(&manifest);
    let check = || {
        crate::admit_ios_plan(&plan, app, false).unwrap();
        let built = release(app).unwrap();
        let links = fs::read_to_string(built.out.path().join("Links.swift")).unwrap();
        assert!(links.contains("SurfaceView.self"));
    };
    check();
    fs::create_dir_all(app.join("logic/src")).unwrap();
    fs::write(
        app.join("logic/src/lib.rs"),
        "exact_logic_abi::export_draw!(meter_view::Meter);",
    )
    .unwrap();
    check();
}

#[test]
fn a_construct_outside_the_gpu_session_is_refused_at_each_use() {
    let app = tempfile::tempdir().unwrap();
    let source = r#"component App:
  state open = true
  view:
    column:
      text "One" visibility=(open ? "visible" : "hidden")
      text "Two" visibility=(open ? "visible" : "hidden")
      text "今日" height=130 writing-mode="vertical-rl"
      text "Oops" filter="brightness(2)"
"#;
    let entry = app.path().join("app.contract");
    fs::write(&entry, source).unwrap();
    let (plan, map) = contract::compile_path_source_mapped(&entry, source).unwrap();
    // Seed the GPU session without the Apple visibility and vertical text readers.
    let links = exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Ios, true);
    let refusals = crate::admit::unlinked_drawing(&plan, links, false, true);
    // A missing reader can report a key alone. The source map then locates its uses.
    let writing = refusals
        .iter()
        .find(|r| r.key.as_deref() == Some("style.writing_mode"))
        .unwrap();
    let ranges = map.admission_key_ranges(&plan, "ios", writing.key.as_deref().unwrap());
    assert_eq!(ranges[0].line, 7, "{ranges:?}");
    let sites = refusals
        .iter()
        .filter(|r| r.key.as_deref() == Some("value.style.visibility"))
        .flat_map(|r| r.sites())
        .collect();
    let ranges = map.admission_ranges(&plan, &sites);
    assert_eq!(
        ranges.iter().map(|r| r.line).collect::<Vec<_>>(),
        [5, 6],
        "{refusals:?}"
    );
    assert!(
        !refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("value.style.filter")),
        "{refusals:?}"
    );
}
