//! What preflight requires of members reached through imports.
use super::*;

#[cfg(unix)]
#[test]
fn a_sibling_package_must_match_its_file_or_link_declaration() {
    let app = App::new();
    let library = App::new();
    let outside = App::new();
    let name = "fixture-library";
    let manifest = json!({"name": name, "exports": "./index.contract"}).to_string();
    library.write("package.json", &manifest);
    outside.write("package.json", &manifest);
    std::fs::create_dir_all(library.0.join("node_modules/fixture-label")).unwrap();
    library.write(
        "node_modules/fixture-label/package.json",
        r#"{"name":"fixture-label","exports":"./index.contract"}"#,
    );
    library.write(
        "node_modules/fixture-label/index.contract",
        "component Label\n  view\n    text \"Library\"\n",
    );
    app.write(
        "app.contract",
        &format!("use Card from \"{name}\"\ncomponent App\n  view\n    Card()\n"),
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"}}));
    std::fs::create_dir(app.0.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&library.0, app.0.join("node_modules").join(name)).unwrap();
    let label = library.0.join("label.contract");
    std::os::unix::fs::symlink(outside.0.join("app.contract"), label).unwrap();
    for scheme in ["file", "link"] {
        let declare = |target: &App| {
            let sibling = target.0.file_name().unwrap().to_str().unwrap();
            let dependency = format!("{scheme}:../{sibling}");
            app.write(
                "package.json",
                &json!({"dependencies": {(name): dependency}}).to_string(),
            );
        };
        library.write(
            "index.contract",
            "use Label from \"fixture-label\"\ncomponent Card\n  view\n    Label()\n",
        );
        declare(&outside);
        assert!(app
            .run(PREFLIGHT, 1)
            .iter()
            .any(|row| row["code"] == "contract-use-package-outside"));

        declare(&library);
        assert!(app.run(BUILD, 0).is_empty());
        let bytes = std::fs::read(app.0.join("app.plan")).unwrap();
        let plan = exact_plan::Plan::decode(&bytes).unwrap();
        assert!(plan.strings.iter().any(|text| text == "Library"));

        library.write(
            "index.contract",
            "use Label from \"./label.contract\"\ncomponent Card\n  view\n    Label()\n",
        );
        assert!(app
            .run(PREFLIGHT, 1)
            .iter()
            .any(|row| row["code"] == "contract-use-path"));
    }
}

fn require_microphone(app: &App) {
    for args in [PREFLIGHT, BUILD] {
        let errors = app.run(args, 1);
        assert!(
            errors.iter().any(|r| r["name"] == "media.microphone"),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|r| r["name"] == "NSMicrophoneUsageDescription"),
            "{errors:?}"
        );
    }
}

#[test]
fn reached_members_use_the_members_files_import_aliases() {
    let app = App::new();
    app.write("app.contract", "component App\n  members \"./recorder.contract\"\n  view\n    button \"Record\" press=record\n");
    app.write("recorder.contract", "use startAudioRecording as begin from \"@exact/media\"\nmembers App\n  action record\n    begin()\n");
    let mut manifest = json!({"app": {"id": "example.hello", "name": "Hello"},
        "host": {"ios": {}}, "packages": ["@exact/media"]});
    app.manifest(&manifest);
    require_microphone(&app);
    manifest["grants"] = json!(["media.microphone"]);
    manifest["apple"]["permissions"]["NSMicrophoneUsageDescription"] = json!("Record a note.");
    app.manifest(&manifest);
    app.run(BUILD, 0);
}

#[test]
fn named_snapshot_roots_resolve_imported_components() {
    let app = App::new();
    app.write("app.contract", "use Card as Recording from \"./recorder.contract\"\ncomponent App\n  view\n    text \"Hello\"\n");
    app.write(
        "recorder.contract",
        &RECORD.replace("component App", "component Card"),
    );
    for (key, entry) in [
        (
            "widgets",
            json!({"kind": "recorder", "component": "Recording", "families": ["systemSmall"], "props": "Props", "refresh": "refreshCard", "preview": {}}),
        ),
        (
            "live_activities",
            json!({"kind": "recorder", "component": "Recording", "state": "Status", "preview": {}}),
        ),
    ] {
        app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
            "host": {"ios": {}}, "packages": ["@exact/media"], (key): [entry]}));
        require_microphone(&app);
    }
}

#[test]
fn widget_build_lowers_the_imported_component_and_props_aliases() {
    let app = App::new();
    app.write("app.contract", "use Card as Recording, CardProps as Props from \"./card.contract\"\ncomponent App\n  view\n    text \"Hello\"\n");
    app.write("card.contract", "type CardProps = {\n  label: string,\n}\ncomponent Card:\n  props:\n    label: string\n  view:\n    text label\n");
    app.manifest(&json!({"app": {"id": "example.widget", "name": "Widget"},
        "widgets": [{"kind": "recorder", "title": "Recorder", "description": "A card",
            "component": "Recording", "props": "Props", "families": ["systemSmall"],
            "refresh": "refreshCard", "preview": {"label": "Card"}}]}));
    app.run(
        &[
            "build",
            "app.contract",
            "--entry",
            "recorder",
            "--json",
            "-o",
            "widget.plan",
        ],
        0,
    );
    let bytes = std::fs::read(app.0.join("widget.plan")).unwrap();
    let plan = exact_plan::Plan::decode_snapshot(&bytes, "recorder").unwrap();
    assert_eq!(plan.snapshot_entry, "recorder");
}

#[test]
fn local_widget_declarations_match_the_saved_record() {
    let app = App::new();
    app.write("app.contract", "type Props = {\n  label: string,\n}\ncomponent App:\n  view:\n    text \"Hello\"\ncomponent Card:\n  props:\n    label: string\n  view:\n    text label\n");
    app.write("app.contract.d.ts", "stale");
    app.manifest(&json!({"app": {"id": "example.widget", "name": "Widget"},
        "widgets": [{"kind": "status", "title": "Status", "description": "A card",
            "component": "Card", "props": "Props", "families": ["systemSmall"],
            "refresh": "refreshStatus", "preview": {"label": "Ready"}}]}));
    app.run(BUILD, 0);
    let sidecar = contract::package_admission_path(&app.0.join("app.plan"));
    let record: Value = serde_json::from_slice(&std::fs::read(sidecar).unwrap()).unwrap();
    let declarations = std::fs::read_to_string(app.0.join("app.contract.d.ts")).unwrap();
    assert!(declarations.contains("refreshStatus"));
    assert_eq!(record["declarations"], declarations);
}

#[test]
fn live_activity_build_lowers_imported_component_and_state_aliases() {
    let app = App::new();
    app.write(
        "app.contract",
        &format!(
            "use Card as Recording, CardState as Status from \"./recorder.contract\"\n{RECORD}"
        ),
    );
    app.write(
        "recorder.contract",
        r#"type CardState = {
  label: string,
}
component Card:
  props:
    label: string
  view:
    view slot="lockScreen":
      text label
    view slot="compactLeading":
      text label
    view slot="compactTrailing":
      text label
    view slot="minimal":
      text label
    view slot="expanded":
      view slot="leading":
        text label
      view slot="trailing":
        text label
      view slot="center":
        text label
      view slot="bottom":
        text label
"#,
    );
    app.manifest(
        &json!({"app": {"id": "example.activity", "name": "Activity"},
        "packages": ["@exact/media"], "grants": ["media.microphone"],
        "host": {"ios": {}},
        "apple": {"permissions": {"NSMicrophoneUsageDescription": "Record an audio note."}},
        "live_activities": [{"kind": "recorder", "component": "Recording",
            "state": "Status", "preview": {"label": "Recording"}}]}),
    );
    app.run(
        &[
            "build",
            "app.contract",
            "--entry",
            "recorder",
            "--json",
            "-o",
            "activity.plan",
        ],
        0,
    );
    let bytes = std::fs::read(app.0.join("activity.plan")).unwrap();
    let plan = exact_plan::Plan::decode_snapshot(&bytes, "recorder").unwrap();
    assert_eq!(plan.activity_slots.len(), 8);
}

#[test]
fn watch_pages_require_the_route_sources_grant_and_permission() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.write("watch.contract", "use queryLibrary from \"@exact/photos\"\nroutes nav\n  home \"/\"\n  photo \"/photos/:id\" render=build pages=queryLibrary()\ncomponent Wrist\n  view\n    text \"Photos\"\n");
    let manifest = json!({"app": {"id": "example.hello", "name": "Hello"},
        "host": {"ios": {}}, "packages": ["@exact/photos"],
        "watch": {"source": "watch.contract", "component": "Wrist"}});
    app.manifest(&manifest);
    for args in [PREFLIGHT, BUILD] {
        let errors = app.run(args, 1);
        for name in ["photos.library", "NSPhotoLibraryUsageDescription"] {
            assert!(errors.iter().any(|r| r["name"] == name), "{errors:?}");
        }
    }
}

#[test]
fn the_page_and_the_shell_of_a_route_require_what_they_call() {
    let app = App::new();
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "host": {"ios": {}}, "packages": ["@exact/photos"]}));
    let calls = "  resource library = queryLibrary(first=10, after=\"\") as shape PhotoLibrary\n  view:\n    column:\n      text (failed(library) ? \"No photos\" : \"Photos\")\n";
    let plain = "  view:\n    column:\n      text \"Plain\"\n";
    let source = |page: &str, shell: &str| {
        format!("use queryLibrary, PhotoLibrary from \"@exact/photos\"\n\nroutes nav shell=Shell:\n  home \"/\" Home\n  photos \"/photos\" Photos\n\ncomponent App:\n  view:\n    column:\n      outlet\n\ncomponent Home:\n{plain}\ncomponent Photos:\n{page}\ncomponent Shell:\n{shell}      outlet\n")
    };
    for (page, shell) in [(calls, plain), (plain, calls)] {
        app.write("app.contract", &source(page, shell));
        let errors = app.run(PREFLIGHT, 1);
        for name in ["photos.library", "NSPhotoLibraryUsageDescription"] {
            assert!(errors.iter().any(|r| r["name"] == name), "{errors:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_reached_imported_component_can_place_a_workspace_view() {
    let app = App::new();
    workspace_package(
        &app,
        "@example/camera",
        &json!({
            "kind": "interface", "name": "@example/camera",
            "views": {"camera-preview": {"events": [
                {"event": "ready", "args": []}, {"event": "focus", "args": ["string"]}
            ]}},
            "names": [{"send": "capture", "answers": null, "grants": ["device.camera"]}]
        }),
    );
    app.write(
        "app.contract",
        "use Card from \"./card.contract\"\ncomponent App\n  view\n    Card()\n",
    );
    // The built-in focus handler still infers the type of n.
    app.write(
        "card.contract",
        r#"style preview(size: number):
  ready=show(3)  height=size
component Card:
  state count = 0
  action show(n):
    count = n
  view:
    column:
      camera-preview style=preview(60) focus=show(4)
      text "{count}"
"#,
    );
    app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
        "packages": ["@example/camera"], "grants": ["device.camera"]}));
    app.run(PREFLIGHT, 0);
    app.run(BUILD, 0);
    let plan = exact_plan::Plan::decode(&std::fs::read(app.0.join("app.plan")).unwrap()).unwrap();
    assert_eq!(plan.views.len(), 1);
    assert_eq!(plan.str(plan.views[0].tag), "camera-preview");
    assert!(plan
        .handlers
        .iter()
        .any(|h| plan.view_event_name(h) == Some("ready")));
}

#[cfg(unix)]
#[test]
fn a_malformed_implicit_import_preserves_the_next_view_package() {
    let app = App::new();
    workspace_package(
        &app,
        "@fixture/camera",
        &json!({
            "kind": "interface", "name": "@fixture/camera",
            "views": {"camera-preview": {}}, "names": [],
            "config": {"web": {"lens": {"type": "string", "required": true}}}
        }),
    );
    let bad = app.0.join("node_modules/bad");
    std::fs::create_dir(&bad).unwrap();
    app.write(
        "node_modules/bad/package.json",
        r#"{"name":"bad","exports":"./exact.json"}"#,
    );
    app.write("node_modules/bad/exact.json", "{");
    app.write("app.ts", "import { ignored } from 'bad';\n");
    app.write(
        "app.contract",
        "component App\n  view\n    camera-preview\n",
    );
    let mut manifest = json!({"app": {"id": "example.recovery", "name": "Recovery"},
        "packages": ["@fixture/camera"]});
    app.manifest(&manifest);
    for args in [PREFLIGHT, BUILD] {
        let errors = app.run(args, 1);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(
            errors
                .iter()
                .any(|error| error["id"] == "contract-use-declaration"
                    && error["message"]
                        .as_str()
                        .unwrap()
                        .contains("bad/exact.json: not JSON")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|error| error["id"] == "manifest-config-missing" && error["name"] == "lens"),
            "{errors:?}"
        );
    }
    std::fs::remove_file(app.0.join("app.ts")).unwrap();
    manifest["packages"] = json!({"@fixture/camera": {"web": {"lens": "wide"}}});
    app.manifest(&manifest);
    app.run(PREFLIGHT, 0);
    app.run(BUILD, 0);
}

#[test]
fn a_press_only_import_keeps_its_typescript_position() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    app.write("app.ts", "import './clip';\n");
    app.write(
        "clip.ts",
        "// clipboard\n\n  import { readText } from '@exact/clipboard';\n",
    );
    app.manifest(&json!({"app": {"id": "example.clip", "name": "Clip"},
        "packages": ["@exact/clipboard"], "grants": ["clipboard.read"]}));
    let errors = app.run(PREFLIGHT, 1);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let error = &errors[0];
    assert_eq!(error["id"], "contract-ts-press");
    assert!(error["file"].as_str().unwrap().ends_with("clip.ts"));
    assert_eq!(
        (&error["line"], &error["col"], &error["end_col"]),
        (&json!(3), &json!(3), &json!(47)),
        "{error}"
    );
}

#[test]
fn a_package_imported_only_by_typescript_counts_in_the_roster() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.write("app.ts", "import './clipboard';\n");
    for (name, reexport) in [
        ("writeHtml", false),
        (r"write\u0048tml", false),
        (r#""write\u0048tml""#, false),
        (r"write\u{48}tml", false),
        (r#""write\x48tml""#, false),
        (r#""write\u0048tml""#, true),
    ] {
        let source = if reexport {
            format!("export {{ {name} }} from '@exact/clipboard';\n")
        } else {
            format!("import {{ {name} as write, type writeText }} from '@exact/clipboard';\nexport {{ write }};\n")
        };
        app.write("clipboard.ts", &source);
        app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
            "packages": ["@exact/clipboard"]}));
        for args in [PREFLIGHT, BUILD] {
            let errors = app.run(args, 1);
            assert_eq!(errors.len(), 1, "{name}: {errors:?}");
            assert_eq!(errors[0]["name"], "clipboard.write", "{name}: {errors:?}");
        }
        app.manifest(&json!({"app": {"id": "example.hello", "name": "Hello"},
            "packages": ["@exact/clipboard"], "grants": ["clipboard.write"]}));
        app.run(PREFLIGHT, 0);
        let (plan, _) = contract::compile_path_all(&app.0.join("app.contract"), true).unwrap();
        assert_eq!(
            plan.modules
                .iter()
                .map(|row| plan.str(row.declared))
                .collect::<Vec<_>>(),
            ["writeHtml"]
        );
    }
    std::fs::remove_file(app.0.join("clipboard.ts")).unwrap();
    let errors = app.run(PREFLIGHT, 1);
    assert!(
        errors
            .iter()
            .any(|r| r["code"] == "manifest-package-unused"),
        "{errors:?}"
    );
}

#[test]
fn a_typescript_only_recording_import_requires_the_microphone_and_usage_description() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.write(
        "app.ts",
        "export { startAudioRecording as record } from '@exact/media';\n",
    );
    let mut manifest = json!({"app": {"id": "example.record", "name": "Record"},
        "host": {"ios": {}}, "packages": ["@exact/media"]});
    app.manifest(&manifest);
    require_microphone(&app);
    manifest["grants"] = json!(["media.microphone"]);
    manifest["apple"]["permissions"]["NSMicrophoneUsageDescription"] = json!("Record a note.");
    app.manifest(&manifest);
    app.run(PREFLIGHT, 0);
}

/// A package that a store calls is used, and needs what it needs for the members by hand.
#[test]
fn a_store_uses_the_packages_that_its_members_call() {
    let app = App::new();
    let import = |names: &str| format!("use {names} from \"@exact/clipboard\"\n");
    let copy = "  action copy\n    writeText(\"x\")\n";
    let built_in = "  action copy\n    copyText(\"x\")\n";
    let read = "  resource held = readText() as shape string else empty()\n  action copy\n    refresh held\n";
    let screen = |owned: &str, press: &str| {
        format!("component App\n{owned}  view\n    button \"Copy\" press={press}\n")
    };
    let own = "  store desk = Desk()\n";
    for (import, members, by_import) in [
        (import("writeText"), copy, true),
        (import("readText"), read, true),
        (String::new(), built_in, false),
    ] {
        let by_hand = [(
            "app.contract",
            format!("{import}{}", screen(members, "copy")),
        )];
        let below = format!(
            "{import}{}\nstore Desk\n{members}",
            screen(own, "desk.copy")
        );
        let above = format!(
            "{import}store Desk\n{members}\n{}",
            screen(own, "desk.copy")
        );
        let part = [
            (
                "app.contract",
                format!(
                    "use Desk from \"./desk.contract\"\n{}",
                    screen(own, "desk.copy")
                ),
            ),
            (
                "desk.contract",
                "store Desk\n  members \"./copy.contract\"\n".into(),
            ),
            ("copy.contract", format!("{import}members Desk\n{members}")),
        ];
        let forms: [&[(&str, String)]; 4] = [
            &by_hand,
            &[("app.contract", below)],
            &[("app.contract", above)],
            &part,
        ];
        for grants in [json!([]), json!(["clipboard.write", "clipboard.read"])] {
            let granted = grants != json!([]);
            let mut manifest =
                json!({"app": {"id": "example.hello", "name": "Hello"}, "host": {"ios": {}}});
            if by_import {
                manifest["packages"] = json!(["@exact/clipboard"]);
                manifest["grants"] = grants;
            }
            app.manifest(&manifest);
            let mut expected = None;
            for files in forms {
                for (name, text) in files {
                    app.write(name, text);
                }
                let output = Command::new(env!("CARGO_BIN_EXE_contract"))
                    .current_dir(&app.0)
                    .env("PATH", "")
                    .args(PREFLIGHT)
                    .output()
                    .unwrap();
                let rows: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
                let said: Vec<_> = (rows.iter())
                    .map(|row| [&row["code"], &row["name"], &row["message"]].map(Value::to_string))
                    .collect();
                if expected.is_none() && by_import && !granted {
                    assert!(
                        said.iter().any(|row| row[1].contains("clipboard.")),
                        "{said:?}"
                    );
                }
                assert_eq!(
                    *expected.get_or_insert(said.clone()),
                    said,
                    "{granted} {files:?}"
                );
            }
        }
    }
}
