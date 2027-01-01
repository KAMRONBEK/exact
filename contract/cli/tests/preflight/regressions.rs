use super::*;

#[test]
fn frame_health_needs_a_passive_update_source() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    let mut manifest = json!({
        "app": {"id": "example.health", "name": "Health"},
        "host": {"ios": {"minimumOS": "18.0"}},
        "frame_health": {"mode": "core"}
    });
    app.manifest(&manifest);
    contract::preflight(&app.0, Some("ios")).unwrap();
    for host in ["macos", "web", "android", "linux", "windows"] {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert!(
            errors.iter().any(|e| e.pointer == "/frame_health/mode"
                && e.remedy.contains(host)
                && e.remedy.contains("off")),
            "{errors:?}"
        );
    }
    manifest["host"]["ios"]["minimumOS"] = json!("17.4");
    app.manifest(&manifest);
    let errors = contract::preflight(&app.0, Some("ios")).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.remedy.contains("host.ios.minimumOS") && e.remedy.contains("18.0")),
        "{errors:?}"
    );
    manifest["frame_health"]["mode"] = json!("off");
    app.manifest(&manifest);
    for host in ["ios", "web", "android", "macos"] {
        contract::preflight(&app.0, Some(host)).unwrap();
    }
}

#[test]
fn ios_refuses_launch_modules_before_selecting_a_host() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    let mut manifest = json!({
        "app": {"id": "example.launch", "name": "Launch"},
        "launch": ["catalog", "observe"],
        "moduleConfig": {"observe": {
            "projectId": "11111111-1111-4111-8111-111111111111",
            "endpoint": "http://127.0.0.1:58963", "dispatchInDebug": true,
            "sampleRate": 1, "redact": true
        }}
    });
    app.manifest(&manifest);
    let errors = contract::preflight(&app.0, Some("ios")).unwrap_err();
    assert_eq!(errors.len(), 2, "{errors:?}");
    for (index, name) in ["catalog", "observe"].into_iter().enumerate() {
        let error = &errors[index];
        assert_eq!(error.code, "contract-module-target-unsupported");
        assert_eq!(error.file, app.0.join("app.json"));
        assert_eq!(error.pointer, format!("/launch/{index}"));
        assert_eq!(error.name.as_deref(), Some(name));
        assert!(error.remedy.contains(&format!(
            "Move `{name}` from `launch` to `host.macos.launch`"
        )));
        assert!(!error.remedy.contains("127.0.0.1"));
    }
    contract::preflight(&app.0, Some("macos")).unwrap();
    let mut mac_only = manifest.clone();
    mac_only.as_object_mut().unwrap().remove("moduleConfig");
    mac_only["launch"] = json!([]);
    mac_only["host"] = json!({"macos": {"launch": ["mac-alerts"]}});
    app.manifest(&mac_only);
    contract::preflight(&app.0, Some("ios")).unwrap();
    app.manifest(&manifest);

    let path = app.0.join("app.contract");
    manifest["launch"] = json!(["observe"]);
    app.manifest(&manifest);
    let errors = contract::compile_path_ported_for_target(&path, "ios")
        .err()
        .unwrap();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("/launch/0") && errors[0].message.contains("observe"));

    manifest["launch"] = json!([]);
    app.manifest(&manifest);
    contract::compile_path_ported_for_target(&path, "ios").unwrap();
}

#[test]
fn manifest_patterns_accept_activity_labels_and_filter_protocol_urls() {
    let root = contract::root::sdk_root();
    let caltrain = contract::Manifest::read_diagnostics(&root.join("apps/caltrain")).unwrap();
    assert!(caltrain
        .live_activities()
        .unwrap()
        .iter()
        .any(|entry| { entry.title.is_some() && entry.description.is_some() }));

    let app = App::new();
    let mut manifest = json!({"app": {"id": "example.protocol", "name": "Protocol"},
        "protocol_handlers": [{"protocol": "web+example", "url": "/open?u=%s"}]});
    app.manifest(&manifest);
    contract::Manifest::read_diagnostics(&app.0).unwrap();
    for field in ["title", "description"] {
        let mut invalid = caltrain.json.clone();
        invalid["live_activities"][0][field] = json!("invalid\u{0085}");
        app.manifest(&invalid);
        let errors = contract::Manifest::read_diagnostics(&app.0).err().unwrap();
        assert!(
            errors.iter().any(|error| error.code == "manifest-value"
                && error.pointer == format!("/live_activities/0/{field}")),
            "{errors:?}"
        );
    }
    for (name, domain, pointer, character) in [
        (
            "\u{FEFF}Mail",
            "applinks:example.org",
            "/app/name",
            "U+FEFF",
        ),
        (
            "Mail",
            "applinks:exam\u{1}ple.org",
            "/host/ios/associatedDomains/1",
            "U+0001",
        ),
    ] {
        app.manifest(&json!({"app": {"id": "example.mail", "name": name},
            "host": {"ios": {"associatedDomains": ["webcredentials:example.org", domain]}}}));
        let errors = contract::Manifest::read_diagnostics(&app.0).err().unwrap();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].pointer, pointer);
        assert!(errors[0].remedy.contains(character), "{errors:?}");
    }
    for forbidden in ['#', '\u{2028}', '\u{2029}'] {
        manifest["protocol_handlers"][0]["url"] = json!(format!("/open?u=%s{forbidden}"));
        app.manifest(&manifest);
        let errors = contract::Manifest::read_diagnostics(&app.0).err().unwrap();
        assert!(
            errors.iter().any(|error| error.code == "manifest-value"
                && error.pointer == "/protocol_handlers/0/url"),
            "{errors:?}"
        );
    }
}

#[test]
fn alternate_build_entry_admits_its_sibling_data_module() {
    let app = App::new();
    app.write(
        "preview.contract",
        "component Preview\n  view\n    text \"Preview\"\n",
    );
    app.write("app.ts", "import { writeHtml } from '@exact/clipboard';\n");
    let mut manifest = json!({"app": {"id": "example.preview", "name": "Preview"},
        "packages": ["@exact/clipboard"]});
    app.manifest(&manifest);
    let args = ["build", "preview.contract", "--json"];
    let errors = app.run(&args, 1);
    assert!(
        errors
            .iter()
            .any(|error| error["code"] == "manifest-grant-missing"
                && error["name"] == "clipboard.write"),
        "{errors:?}"
    );
    manifest["grants"] = json!(["clipboard.write"]);
    app.manifest(&manifest);
    let admitted = contract::compile_path_for_build(
        &app.0.join("preview.contract"),
        Default::default(),
        Some("web"),
    )
    .unwrap();
    let plan = admitted.compiled.0.unwrap().0;
    assert!(plan
        .modules
        .iter()
        .any(|row| plan.str(row.declared) == "writeHtml"));
}

#[test]
fn typescript_import_types_do_not_require_a_runtime_package() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.manifest(&json!({"app": {"id": "example.types", "name": "Types"}}));
    app.write(
        "app.ts",
        r#"
type Clipboard = typeof import("@exact/clipboard")
interface Reader { found: Promise<import("@exact/clipboard").ReadResult> }
declare function accept(read: import("@exact/clipboard").ReadResult): void
const value = null as import("@exact/clipboard").ReadResult
"#,
    );
    assert!(app.run(PREFLIGHT, 0).is_empty());
    app.write(
        "app.ts",
        r#"const value = typeof import("@exact/clipboard")"#,
    );
    let errors = app.run(PREFLIGHT, 1);
    assert!(
        errors
            .iter()
            .any(|error| error["code"] == "manifest-package-unlisted"),
        "{errors:?}"
    );
}

#[cfg(unix)]
#[test]
fn saved_calls_recover_interface_and_legacy_grants_from_the_plan() {
    for (name, policy) in [
        (
            "takePhoto",
            json!({"operations": [{"name": "takePhoto", "grants": [
                {"kind": "capability", "name": "device.camera"}
            ]}]}),
        ),
        ("readCamera", json!({})),
    ] {
        let app = App::new();
        let mut declaration = json!({
            "kind": "interface", "name": "@exact/camera",
            "names": [{"send": name, "answers": null}]
        });
        if name == "readCamera" {
            declaration["names"][0]["grants"] = json!({"*": "device.camera"});
        }
        declaration
            .as_object_mut()
            .unwrap()
            .extend(policy.as_object().unwrap().clone());
        workspace_package(&app, "@exact/camera", &declaration);
        app.write(
            "app.contract",
            &RECORD
                .replace("startAudioRecording", name)
                .replace("@exact/media", "@exact/camera"),
        );
        let mut manifest = json!({"app": {"id": "example.saved", "name": "Saved"},
            "packages": ["@exact/camera"], "grants": ["device.camera"]});
        app.manifest(&manifest);
        app.run(BUILD, 0);
        let path = app.0.join("app.plan");
        let bytes = std::fs::read(&path).unwrap();
        let plan = exact_plan::Plan::decode(&bytes).unwrap();
        assert!(plan
            .modules
            .iter()
            .any(|row| plan.str(row.declared) == name));
        let sidecar = contract::package_admission_path(&path);
        let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
        assert_eq!(record["packages"][0]["operations"], json!([name]));
        record["packages"][0]["operations"] = json!([]);
        std::fs::write(&sidecar, record.to_string()).unwrap();
        let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
        replay().unwrap();
        manifest["grants"] = json!([]);
        app.manifest(&manifest);
        let error = replay().err().unwrap();
        assert!(
            error
                .iter()
                .any(|e| e.id == "manifest-grant-missing" && e.message.contains("device.camera")),
            "{name}: {error:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn carried_watch_keeps_the_grant_of_its_implementation_owner() {
    let app = App::new();
    for (name, declaration) in [
        (
            "instrument",
            json!({"kind":"interface", "name":"instrument", "names": []}),
        ),
        (
            "instrument-web",
            json!({"kind":"implementation", "implements":"instrument@1.x",
            "targets":["web"], "names":[{"send":"calibrate","answers":null}],
            "operations":[{"name":"calibrate","grants":[{"kind":"capability","name":"device.camera"}]}]}),
        ),
    ] {
        std::fs::create_dir_all(app.0.join("node_modules").join(name)).unwrap();
        app.write(
            &format!("node_modules/{name}/package.json"),
            &json!({
                "name": name, "version": "1.0.0", "exports": "./exact.json"
            })
            .to_string(),
        );
        app.write(
            &format!("node_modules/{name}/exact.json"),
            &declaration.to_string(),
        );
    }
    app.write(
        "package.json",
        r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
    );
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Ready\"\n",
    );
    app.write(
        "watch.contract",
        &RECORD
            .replace("startAudioRecording", "calibrate")
            .replace("@exact/media", "instrument-web"),
    );
    let mut manifest = json!({"app":{"id":"example.watch","name":"Watch"}, "grants":["device.camera"],
        "packages":["instrument","instrument-web"],
        "implementations":{"instrument":{"web":"instrument-web"}},
        "watch":{"source":"watch.contract","component":"App"}});
    app.manifest(&manifest);
    app.run(BUILD, 0);
    app.run(
        &[
            "build",
            "app.contract",
            "--entry",
            "watch",
            "-o",
            "watch.plan",
            "--json",
        ],
        0,
    );
    let primary = app.0.join("app.plan");
    let bytes = std::fs::read(&primary).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let watch = app.0.join("watch.plan");
    let sidecar = contract::package_admission_path(&watch);
    let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
    let row = record["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == "instrument-web")
        .unwrap();
    assert_eq!(row["operations"], json!(["calibrate"]));
    row["operations"] = json!([]);
    std::fs::write(sidecar, record.to_string()).unwrap();
    let carried = [("watch".into(), watch)];
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &carried);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let error = replay().err().unwrap();
    assert!(
        error
            .iter()
            .any(|e| e.id == "manifest-grant-missing" && e.message.contains("device.camera")),
        "{error:?}"
    );
}

#[test]
fn carried_event_and_route_sources_keep_their_grants() {
    for (name, source, grant) in [
        (
            "shutter",
            "use shutter from \"instrument-web\"\ncomponent Wrist\n  state fired = false\n  action opened\n    fired = true\n  view\n    column shutter=opened\n      text \"Ready\"\n",
            "device.camera",
        ),
        (
            "listPages",
            "use listPages from \"instrument-web\"\nroutes nav\n  home \"/\"\n  detail \"/detail/:id\" render=build pages=listPages()\ncomponent Wrist\n  view\n    text \"Ready\"\n",
            "camera.pages",
        ),
    ] {
        let app = App::new();
        for (package, declaration) in [
            ("instrument", json!({"kind":"interface","name":"instrument","names":[]})),
            ("instrument-web", json!({"kind":"implementation","implements":"instrument@1.x",
                "targets":["web"], "names":[
                    {"event":"shutter","on":"root","raised":"emit","hold":1},
                    {"source":"listPages","answers":"string[]"}
                ], "operations":[
                    {"name":"shutter","grants":[{"kind":"capability","name":"device.camera"}]},
                    {"name":"listPages","grants":[{"kind":"capability","name":"camera.pages"}]}
                ]})),
        ] {
            std::fs::create_dir_all(app.0.join("node_modules").join(package)).unwrap();
            app.write(&format!("node_modules/{package}/package.json"), &json!({
                "name":package,"version":"1.0.0","exports":"./exact.json"
            }).to_string());
            app.write(&format!("node_modules/{package}/exact.json"), &declaration.to_string());
        }
        app.write("package.json", r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#);
        app.write("app.contract", "component App\n  view\n    text \"App\"\n");
        app.write("watch.contract", source);
        let mut manifest = json!({"app":{"id":"example.carried","name":"Carried"},
            "packages":["instrument","instrument-web"],"grants":[grant],
            "implementations":{"instrument":{"web":"instrument-web"}},
            "watch":{"source":"watch.contract","component":"Wrist"}});
        app.manifest(&manifest);
        app.run(BUILD, 0);
        app.run(&["build", "app.contract", "--entry", "watch", "-o", "watch.plan", "--json"], 0);
        let primary = app.0.join("app.plan");
        let bytes = std::fs::read(&primary).unwrap();
        let plan = exact_plan::Plan::decode(&bytes).unwrap();
        let watch = app.0.join("watch.plan");
        let sidecar = contract::package_admission_path(&watch);
        let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
        let row = record["packages"].as_array_mut().unwrap().iter_mut()
            .find(|row| row["name"] == "instrument-web").unwrap();
        assert_eq!(row["operations"], json!([name]));
        row["operations"] = json!([]);
        std::fs::write(&sidecar, record.to_string()).unwrap();
        let carried = [("watch".into(), watch)];
        let replay = || contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &carried);
        replay().unwrap();
        if name == "shutter" {
            let mut missing_provider = record.clone();
            let provider = missing_provider["packages"].as_array_mut().unwrap().iter_mut()
                .find(|row| row["name"] == "instrument-web").unwrap();
            assert_eq!(provider["events"], json!([["instrument", "shutter"]]));
            provider["events"] = json!([]);
            std::fs::write(&sidecar, missing_provider.to_string()).unwrap();
            assert!(replay().unwrap_err().iter().any(|e| e.message.contains("compiled provider")));
            std::fs::write(&sidecar, record.to_string()).unwrap();
        }
        manifest["grants"] = json!([]);
        app.manifest(&manifest);
        let errors = replay().unwrap_err();
        assert!(errors.iter().any(|e| e.id == "manifest-grant-missing" && e.message.contains(grant)), "{errors:?}");
    }
}

#[test]
fn a_host_command_does_not_reach_a_same_named_module_operation() {
    let app = App::new();
    std::fs::create_dir_all(app.0.join("node_modules/instrument")).unwrap();
    app.write(
        "node_modules/instrument/package.json",
        r#"{"name":"instrument","exports":"./exact.json"}"#,
    );
    app.write(
        "node_modules/instrument/exact.json",
        &json!({
            "kind":"interface","name":"instrument","names":[
                {"send":"prepare","answers":null},
                {"source":"share","answers":"string","grants":["camera.share"]}
            ]
        })
        .to_string(),
    );
    app.write("app.contract", "use prepare from \"instrument\"\ncomponent App\n  action go\n    prepare()\n    share(text=\"Greeting\")\n  view\n    button \"Share\" press=go\n");
    app.manifest(&json!({"app":{"id":"example.share","name":"Share"},"packages":["instrument"]}));
    app.run(BUILD, 0);
    let primary = app.0.join("app.plan");
    let bytes = std::fs::read(&primary).unwrap();
    let mut plan = exact_plan::Plan::decode(&bytes).unwrap();
    contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &[]).unwrap();
    let host_share = plan
        .actions
        .iter()
        .find_map(|action| {
            exact_plan::bytecode::instructions(plan.code(action.body))
                .flatten()
                .find_map(|instruction| {
                    if instruction.op != exact_plan::Opcode::Command {
                        return None;
                    }
                    let name = exact_plan::StrId(instruction.args[0] as u32);
                    (plan.str(name) == "share").then_some(name)
                })
        })
        .unwrap();
    let share = plan
        .modules
        .iter()
        .find(|row| plan.str(row.declared) == "share")
        .unwrap();
    // Keep the host instruction and the unread module signature, with the
    // same string ID for both names in the replay fixture.
    plan.sources[share.source.0 as usize].name = host_share;
    let bytes = plan.encode();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let sidecar = contract::package_admission_path(&primary);
    let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
    record["digest"] = contract::plan_digest(&bytes).into();
    std::fs::write(&sidecar, record.to_string()).unwrap();
    std::fs::write(&primary, &bytes).unwrap();
    contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &[]).unwrap();
}

#[cfg(unix)]
#[test]
fn preflight_accepts_a_hoisted_declared_dependency_inside_its_workspace() {
    let repo = App::new();
    let nested = repo.0.join("apps/demo");
    let package = repo.0.join("node_modules/camera");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(&package).unwrap();
    repo.write(
        "package.json",
        r#"{"workspaces":["apps/*"],"dependencies":{"camera":"1.0.0"}}"#,
    );
    repo.write(
        "apps/demo/package.json",
        r#"{"name":"demo","dependencies":{"camera":"1.0.0"}}"#,
    );
    repo.write(
        "node_modules/camera/package.json",
        r#"{"name":"camera","exports":"./exact.json"}"#,
    );
    repo.write(
        "node_modules/camera/exact.json",
        r#"{"kind":"interface","name":"camera","names":[{"send":"readCamera","answers":null}]}"#,
    );
    repo.write(
        "apps/demo/app.contract",
        &RECORD
            .replace("startAudioRecording", "readCamera")
            .replace("@exact/media", "camera"),
    );
    repo.write(
        "apps/demo/app.json",
        r#"{"app":{"id":"example.demo","name":"Demo"},"packages":["camera"]}"#,
    );
    let preflight = || repo.run(&["preflight", "apps/demo", "--target", "web", "--json"], 0);
    assert!(preflight().is_empty());
    let path = nested.join("app.contract");
    let compiled =
        contract::compile_path_for_build(&path, Default::default(), Some("web")).unwrap();
    let plan = compiled.compiled.0.unwrap().0;
    assert!(plan
        .modules
        .iter()
        .any(|row| plan.str(row.declared) == "readCamera"));
    repo.write("apps/demo/package.json", r#"{"name":"demo"}"#);
    let errors = repo.run(&["preflight", "apps/demo", "--target", "web", "--json"], 1);
    assert!(
        errors.iter().any(|e| e["code"] == "contract-use-package"),
        "{errors:?}"
    );
    repo.write(
        "apps/demo/package.json",
        r#"{"name":"demo","dependencies":{"camera":"1.0.0"}}"#,
    );
    let outside = App::new();
    outside.write(
        "package.json",
        r#"{"name":"camera","exports":"./exact.json"}"#,
    );
    std::fs::rename(&package, repo.0.join("camera")).unwrap();
    std::os::unix::fs::symlink(&outside.0, package).unwrap();
    let errors = repo.run(&["preflight", "apps/demo", "--target", "web", "--json"], 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "contract-use-package-outside"),
        "{errors:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_linked_entry_admits_the_publishers_data_module() {
    let app = App::new();
    std::fs::create_dir(app.0.join("ui")).unwrap();
    std::fs::rename(app.0.join("app.contract"), app.0.join("ui/main.contract")).unwrap();
    app.write(
        "ui/main.contract",
        "component App\n  view\n    text \"Ready\"\n",
    );
    std::os::unix::fs::symlink("ui/main.contract", app.0.join("app.contract")).unwrap();
    app.write("app.ts", "import { writeHtml } from '@exact/clipboard';\n");
    let mut manifest =
        json!({"app":{"id":"example.link","name":"Link"}, "packages":["@exact/clipboard"]});
    app.manifest(&manifest);
    for args in [PREFLIGHT, BUILD] {
        let errors = app.run(args, 1);
        assert!(
            errors
                .iter()
                .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == "clipboard.write"),
            "{errors:?}"
        );
    }
    manifest["grants"] = json!(["clipboard.write"]);
    app.manifest(&manifest);
    let compiled = contract::compile_path_for_build(
        &app.0.join("app.contract"),
        Default::default(),
        Some("web"),
    )
    .unwrap();
    let plan = compiled.compiled.0.unwrap().0;
    assert!(plan
        .modules
        .iter()
        .any(|row| plan.str(row.declared) == "writeHtml"));
}

#[cfg(unix)]
#[test]
fn web_preflight_requires_an_env_mapping_without_resolving_its_value() {
    let app = App::new();
    workspace_package(
        &app,
        "camera",
        &json!({
            "kind":"interface", "name":"camera", "names":[{"send":"readCamera","answers":null}],
            "config":{"web":{"endpoint":{"type":"env","required":true}}}
        }),
    );
    app.write(
        "app.contract",
        &RECORD
            .replace("startAudioRecording", "readCamera")
            .replace("@exact/media", "camera"),
    );
    let mut manifest = json!({"app":{"id":"example.config","name":"Config"},
        "packages":{"camera":{"web":{}}}});
    app.manifest(&manifest);
    let target = ["preflight", ".", "--json", "--target", "web"];
    let error = app.run(&target, 1);
    assert!(
        error.iter().any(|e| e["code"] == "manifest-config-missing"
            && e["pointer"] == "/packages/camera/web/endpoint"),
        "{error:?}"
    );
    manifest["packages"]["camera"]["web"]["endpoint"] = json!({"env":"EXACT_FIXTURE_ENDPOINT"});
    app.manifest(&manifest);
    assert!(app.run(&target, 0).is_empty());
}

#[test]
fn ios_spoken_names_report_the_invalid_entry_or_the_array_limit() {
    let app = App::new();
    let name = json!({ "name": "Notebook" });
    let mut manifest = json!({ "name": "Notes", "app": { "id": "org.example.notes", "name": "Notes" },
        "host": { "ios": { "alternativeNames": [name, {"name": "Field Notes"}, {"name": "Notes"}] } } });
    app.manifest(&manifest);
    contract::Manifest::read_diagnostics(&app.0).unwrap();
    for (rows, suffix) in [
        (json!([name, name, name, name]), ""),
        (json!([{ "name": " " }]), "/0/name"),
        (
            json!([{ "name": "Notes", "pronunciationHint": "a\u{0}b" }]),
            "/0/pronunciationHint",
        ),
        (json!([{ "pronunciationHint": "notes" }]), "/0/name"),
    ] {
        manifest["host"]["ios"]["alternativeNames"] = rows;
        app.manifest(&manifest);
        let errors = contract::Manifest::read_diagnostics(&app.0).err().unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.pointer == format!("/host/ios/alternativeNames{suffix}")),
            "{errors:?}"
        );
    }
}

#[test]
fn declared_clipboard_writer_is_reached_by_the_host_command() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"app App uses [clipboard]
component App:
  action copy:
    copyText("hello")
  view:
    button "Copy" press=copy
"#,
    );
    let mut manifest =
        json!({"app":{"id":"example.copy","name":"Copy"},"packages":["@exact/clipboard"]});
    app.manifest(&manifest);
    let errors = app.run(PREFLIGHT, 1);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["code"], "manifest-grant-missing");
    manifest["grants"] = json!(["clipboard.write"]);
    app.manifest(&manifest);
    assert!(app.run(PREFLIGHT, 0).is_empty());
    let compiled = contract::compile_path_for_build(
        &app.0.join("app.contract"),
        contract_lower::Profile::Web,
        Some("web"),
    )
    .unwrap();
    let (plan, map) = compiled.compiled.0.unwrap();
    let (ordinary, _) = contract::compile_path_mapped(&app.0.join("app.contract")).unwrap();
    assert_eq!(ordinary.encode(), plan.encode());
    assert!(plan.modules.is_empty());
    let rows: Value = serde_json::from_str(&contract::saved_package_admission(
        &plan.encode(),
        &map.unwrap(),
        None,
        Default::default(),
    ))
    .unwrap();
    assert_eq!(rows["packages"][0]["name"], "@exact/clipboard");
    assert_eq!(rows["packages"][0]["operations"], json!(["writeText"]));
    let path = app.0.join("app.plan");
    let bytes = plan.encode();
    std::fs::write(&path, &bytes).unwrap();
    let mut saved = rows;
    saved["packages"][0]["operations"] = json!([]);
    std::fs::write(contract::package_admission_path(&path), saved.to_string()).unwrap();
    contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]).unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[])
        .err()
        .unwrap();
    assert!(
        errors.iter().any(|e| e.id == "manifest-grant-missing"),
        "{errors:?}"
    );
}

#[test]
fn declared_clipboard_writer_is_reached_by_copy_image() {
    let app = App::new();
    app.write(
        "app.contract",
        r##"component App:
  action copy:
    copyImage("#chart")
  view:
    button "Copy" id="chart" press=copy
"##,
    );
    app.manifest(&json!({"app":{"id":"example.copy","name":"Copy"},
        "packages":["@exact/clipboard"], "grants":["clipboard.write"]}));
    let issues = app.run(PREFLIGHT, 0);
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn an_import_alias_called_copy_text_keeps_its_declared_package() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"use dismiss as copyText from "@exact/keyboard"
component App:
  action close:
    copyText()
  view:
    button "Close" press=close
"#,
    );
    app.manifest(&json!({"app":{"id":"example.copy","name":"Copy"},
        "packages":{"@exact/keyboard":{},"@exact/clipboard":{}}}));
    let issues = app.run(PREFLIGHT, 1);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0]["code"], "manifest-package-unused");
    assert_eq!(issues[0]["name"], "@exact/clipboard");
}

#[test]
fn local_view_ignores_unrelated_dependencies_in_parent_and_app_package_json() {
    let parent = App::new();
    let probe = parent.0.join("probe");
    std::fs::create_dir_all(probe.join("modules/meter/web")).unwrap();
    parent.write(
        "package.json",
        r#"{"name":"parent","dependencies":{"tiny":"1.0.0"}}"#,
    );
    parent.write(
        "probe/app.json",
        r#"{"name":"Probe","app":{"id":"org.exact.probe","name":"Probe"},"packages":["local/meter"]}"#,
    );
    parent.write(
        "probe/app.contract",
        "use meter-view from \"local/meter\"\ncomponent App:\n  view:\n    meter-view label=\"One\" width=100 height=80\n",
    );
    parent.write(
        "probe/modules/meter/module.contract",
        "module:\n  view meter-view:\n    prop label: string\n",
    );
    parent.write(
        "probe/modules/meter/web/index.mjs",
        "export const roster={\"meter-view\":{view:class{constructor({element,props}){element.textContent=props.label}}}};\n",
    );
    let entry = probe.join("app.contract");

    // Standalone child app with no package.json must not consult parent's dependencies.
    let compiled =
        contract::compile_path_for_build(&entry, contract_lower::Profile::Web, Some("web"))
            .unwrap();
    let (plan, map) = compiled.compiled.0.unwrap();
    assert_eq!(plan.views.len(), 1);
    assert_eq!(plan.str(plan.views[0].tag), "local-s5-meter-meter-view");
    let pub_graph = map.unwrap().publication_graph();
    assert!(
        !pub_graph
            .consulted
            .iter()
            .any(|p| p.to_string_lossy().contains("tiny")),
        "unrelated parent dependency leaked into publication_graph.consulted: {:?}",
        pub_graph.consulted
    );
    let graph = contract::source_graph(&entry);
    assert!(graph.errors.is_empty(), "{:?}", graph.errors);
    assert!(
        !graph
            .consulted
            .iter()
            .any(|p| p.to_string_lossy().contains("tiny")),
        "unrelated parent dependency leaked into source_graph.consulted: {:?}",
        graph.consulted
    );

    // An uninstalled dependency in the app's own package.json keeps its watch sentinel inside the app.
    parent.write(
        "probe/package.json",
        r#"{"name":"probe","dependencies":{"tiny":"1.0.0"}}"#,
    );
    let compiled =
        contract::compile_path_for_build(&entry, contract_lower::Profile::Web, Some("web"))
            .unwrap();
    let (_, map) = compiled.compiled.0.unwrap();
    let pub_graph = map.unwrap().publication_graph();
    assert!(
        pub_graph
            .consulted
            .contains(&probe.join("node_modules/tiny/package.json")),
        "missing watch sentinel for app's own uninstalled dependency: {:?}",
        pub_graph.consulted
    );

    // An unadmitted non-Exact dependency hoisted in a parent workspace does not leak outside-app paths.
    std::fs::create_dir_all(parent.0.join("node_modules/tiny")).unwrap();
    parent.write(
        "package.json",
        r#"{"name":"parent","workspaces":["probe"],"dependencies":{"tiny":"1.0.0"}}"#,
    );
    parent.write(
        "node_modules/tiny/package.json",
        r#"{"name":"tiny","version":"1.0.0","main":"index.js"}"#,
    );
    let compiled =
        contract::compile_path_for_build(&entry, contract_lower::Profile::Web, Some("web"))
            .unwrap();
    let (_, map) = compiled.compiled.0.unwrap();
    let pub_graph = map.unwrap().publication_graph();
    assert!(
        pub_graph
            .consulted
            .contains(&probe.join("node_modules/tiny/package.json")),
        "missing in-app watch sentinel for hoisted JS dependency: {:?}",
        pub_graph.consulted
    );
    assert!(
        !pub_graph
            .consulted
            .contains(&parent.0.join("node_modules/tiny/package.json")),
        "unadmitted hoisted JS manifest leaked into consulted: {:?}",
        pub_graph.consulted
    );

    // A hoisted workspace view package is discovered only when declared in the app's own manifest.
    std::fs::create_dir_all(parent.0.join("node_modules/camera/web")).unwrap();
    parent.write(
        "package.json",
        r#"{"name":"parent","workspaces":["probe"],"dependencies":{"camera":"1.0.0","tiny":"1.0.0"}}"#,
    );
    parent.write(
        "node_modules/camera/package.json",
        r#"{"name":"camera","version":"1.0.0","exports":{".":"./exact.json","./web":"./web/exact.json"}}"#,
    );
    parent.write(
        "node_modules/camera/exact.json",
        r#"{"kind":"interface","name":"camera","version":"1.0.0","views":{"camera-preview":{}},"names":[]}"#,
    );
    parent.write(
        "node_modules/camera/web/exact.json",
        r#"{"kind":"implementation","implements":"camera@^1.0","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
    );
    parent.write(
        "node_modules/camera/web/index.js",
        "export const roster={\"camera-preview\":{view:class{constructor({element}){element.textContent=\"cam\"}}}};\n",
    );
    parent.write(
        "probe/app.json",
        r#"{"name":"Probe","app":{"id":"org.exact.probe","name":"Probe"},"packages":["camera"]}"#,
    );
    parent.write(
        "probe/app.contract",
        "component App:\n  view:\n    camera-preview width=100 height=80\n",
    );
    let denied =
        match contract::compile_path_for_build(&entry, contract_lower::Profile::Web, Some("web")) {
            Err(_) => true,
            Ok(advised) => advised.compiled.0.is_err(),
        };
    assert!(
        denied,
        "child app must not discover a view package declared only in its parent manifest"
    );

    parent.write(
        "probe/package.json",
        r#"{"name":"probe","dependencies":{"camera":"1.0.0"}}"#,
    );
    let compiled =
        contract::compile_path_for_build(&entry, contract_lower::Profile::Web, Some("web"))
            .unwrap();
    let (plan, map) = compiled.compiled.0.unwrap();
    assert_eq!(plan.views.len(), 1);
    assert_eq!(plan.str(plan.views[0].tag), "camera-preview");
    let pub_graph = map.unwrap().publication_graph();
    assert!(
        pub_graph
            .consulted
            .contains(&parent.0.join("node_modules/camera/package.json")),
        "{:?}",
        pub_graph.consulted
    );
    assert!(
        pub_graph.consulted.contains(&probe.join("package.json")),
        "{:?}",
        pub_graph.consulted
    );
}

#[test]
fn android_image_prop_shadows_file_data() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    app.write(
        "app.contract",
        r#"data icon: string = "assets/unused.svg"
component App:
  view:
    Badge(icon="assets/ok.png")
component Badge(icon: string):
  view:
    image icon alt=""
"#,
    );
    for command in [PREFLIGHT, BUILD] {
        app.run(&[command, &["--target", "android"]].concat(), 0);
    }
}

#[test]
fn android_image_helpers_cannot_capture_component_state() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    app.write(
        "icons.contract",
        r#"data badge: string = "assets/badge.png""#,
    );
    app.write(
        "app.contract",
        r#"use badge from "./icons.contract"
fn icon() -> string = badge
component App:
  state badge = "assets/unused.svg"
  view:
    image icon() alt=""
"#,
    );
    for command in [PREFLIGHT, BUILD] {
        app.run(&[command, &["--target", "android"]].concat(), 0);
    }
}

#[test]
fn android_preflight_checks_images_without_loading_the_design() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    std::fs::write(app.0.join("app.forma"), [0xff]).unwrap();
    let android = ["--target", "android"];
    let preflight = [PREFLIGHT, &android].concat();
    app.write("app.contract", "component App:\n  view:\n    text \"g\"\n");
    app.run(&preflight, 0);
    assert_eq!(
        app.run(&[BUILD, &android].concat(), 1)[0]["id"],
        "forma-unreadable"
    );
    app.write(
        "app.contract",
        r#"component App:
  view:
    Badge(ext="g")
component Badge(ext: string):
  view:
    image `assets/sign.sv${ext}` alt=""
"#,
    );
    let errors = app.run(&preflight, 1);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["id"], "android-svg-image");
    assert!(errors[0]["message"]
        .as_str()
        .unwrap()
        .contains("assets/sign.svg"));
}

#[test]
fn android_snapshot_roots_refuse_svg_even_when_the_app_bakes_it() {
    let app = App::new();
    std::fs::create_dir(app.0.join("assets")).unwrap();
    app.write(
        "assets/badge.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><rect width="9" height="9"/></svg>"#,
    );
    app.write(
        "card.contract",
        r#"type Props = { label: string }
component Card(label: string):
  view:
    image "assets/badge.svg" alt=label width=9 height=9
"#,
    );
    let widget = json!({"kind":"badge","component":"Badge","props":"Props","families":["systemSmall"],
        "refresh":"refreshCard","preview":{"label":"Badge"}});
    let activity =
        json!({"kind":"badge","component":"Badge","state":"Props","preview":{"label":"Badge"}});
    for (key, entry, view) in [
        ("widgets", &widget, r#"text "App""#),
        ("live_activities", &activity, r#"text "App""#),
        ("widgets", &widget, r#"Badge(label="App")"#),
    ] {
        app.write("app.contract", &format!(
            "use Card as Badge, Props from \"./card.contract\"\ncomponent App:\n  view:\n    {view}\n"
        ));
        app.manifest(&json!({"app":{"id":"example.images","name":"Images"}, (key):[entry]}));
        for command in [PREFLIGHT, BUILD] {
            let errors = app.run(&[command, &["--target", "android"]].concat(), 1);
            assert_eq!(errors.len(), 1, "{errors:?}");
            let error = &errors[0];
            assert_eq!(error["id"], "android-svg-image", "{error}");
            assert!(error["file"].as_str().unwrap().ends_with("card.contract"));
            assert_eq!(error["line"], 4);
            assert_eq!(error["col"], 11);
            assert!(error["message"].as_str().unwrap().contains("PNG"));
        }
    }
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    app.run(&[BUILD, &["--target", "android"]].concat(), 0);
    let map = std::fs::read(app.0.join("app.plan.map.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&map).unwrap()["svgImages"],
        json!(["assets/badge.svg"])
    );
}

#[test]
fn android_svg_viewport_uses_only_load_handlers_on_mounted_images() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    std::fs::create_dir(app.0.join("assets")).unwrap();
    app.write(
        "assets/plain.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="4100" height="9"/></svg>"#,
    );
    let image = r#"image "assets/plain.svg" alt="" width=9 height=9"#;
    let handler = r#"  state ready = false
  action loaded(e: ImageLoadEvent):
    ready = true
  view:"#;
    let check = |command: &[&str]| {
        let errors = app.run(&[command, &["--target", "android"]].concat(), 1);
        assert_eq!(errors[0]["id"], "android-svg-image", "{errors:?}");
        assert!(errors[0]["message"].as_str().unwrap().contains("4096"));
    };
    app.write("app.contract", &format!(
        "component App:\n  view:\n    {image}\ncomponent Unused:\n{handler}\n    {image} load=loaded\n"
    ));
    check(PREFLIGHT);
    check(BUILD);

    let frame = r#"iframe "https://example.com/" title="" width=9 height=9"#;
    app.write(
        "app.contract",
        &format!(
            "component App:\n{handler}\n    column:\n      {image}\n      {frame} load=loaded\n"
        ),
    );
    check(PREFLIGHT);

    app.write("app.contract", &format!(
        "component App:\n  view:\n    Badge()\ncomponent Badge:\n{handler}\n    {image} load=loaded\n"
    ));
    for command in [PREFLIGHT, BUILD] {
        app.run(&[command, &["--target", "android"]].concat(), 0);
    }
}

#[test]
fn android_svg_images_follow_arguments_defaults_and_imports() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    app.write(
        "app.contract",
        r#"use Badge from "./badge.contract"
use mark from "./mark.contract"
component App:
  view:
    column:
      Badge(icon="assets/work.svg")
      Badge()
      image mark() alt="Star" width=64 height=64
"#,
    );
    app.write(
        "badge.contract",
        r#"component Badge(icon: string = "assets/home.svg"):
  view:
    image icon alt="Badge" width=64 height=64
"#,
    );
    app.write(
        "mark.contract",
        r#"fn mark() -> string = "assets/star.svg"
"#,
    );
    let paths = [
        ("work", "app.contract", 6, 18),
        ("home", "badge.contract", 1, 32),
        ("star", "mark.contract", 1, 23),
    ];
    let android = ["--target", "android"];
    for command in [PREFLIGHT, BUILD] {
        let errors = app.run(&[command, &android].concat(), 1);
        assert_eq!(errors.len(), paths.len(), "{errors:?}");
        for (name, file, line, col) in paths {
            let path = format!("assets/{name}.svg");
            let error = errors
                .iter()
                .find(|error| error["message"].as_str().unwrap().contains(&path))
                .unwrap_or_else(|| panic!("{errors:?}"));
            assert_eq!(error["id"], "android-svg-image");
            assert!(error["file"].as_str().unwrap().ends_with(file), "{error}");
            assert_eq!(error["line"], line, "{error}");
            assert_eq!(error["col"], col, "{error}");
            assert_eq!(error["end_col"], col + path.len() + 2, "{error}");
        }
    }
    assert!(!app.0.join("app.plan").exists());
    std::fs::create_dir(app.0.join("assets")).unwrap();
    for (name, ..) in paths {
        app.write(&format!("assets/{name}.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="red"/></svg>"#);
    }
    for command in [PREFLIGHT, BUILD] {
        app.run(&[command, &android].concat(), 0);
    }
    let map = app.0.join("app.plan.map.json");
    assert!(map.is_file());
    app.write(
        "assets/home.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="4100" height="9"/></svg>"#,
    );
    for command in [PREFLIGHT, BUILD] {
        let errors = app.run(&[command, &android].concat(), 1);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["id"], "android-svg-image");
        assert!(errors[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("badge.contract"));
        assert!(errors[0]["message"].as_str().unwrap().contains("4096"));
    }
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Done\"\n",
    );
    app.run(&[BUILD, &android].concat(), 0);
    assert!(
        !map.exists(),
        "the previous plan's drawings must be retired"
    );
    let foreign = r#"{"svgImages":[],"digest":"unrelated"}"#;
    app.write("app.plan.map.json", foreign);
    app.run(&[BUILD, &android].concat(), 0);
    assert_eq!(std::fs::read_to_string(map).unwrap(), foreign);
}

#[test]
fn android_points_to_bundled_svg_images_before_packaging() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    let source = r#"use Logo from "./logo.contract"
component App:
  view:
    Logo()
"#;
    app.write("app.contract", source);
    let logo = r#"data home: string = "assets/home.svg"
fn at(x: string, y: string) -> string = "assets/badge.svg"
component Logo:
  state picked = ""
  action pick():
    picked = "assets/work.svg"
  state active = false
  view:
    column:
      Badge()
      image home alt=""
      image at("a", "b") alt=""
      image picked alt=""
      button "Work" press=pick
      image "assets/logo.svg" alt="" width=48 height=48
      image (active ? "./assets/one.SVG" : "assets/two.svg") alt="" width=48 height=48
component Badge:
  view:
    image home alt=""
"#;
    app.write("logo.contract", logo);
    let android = ["--target", "android"];
    for command in [PREFLIGHT, BUILD] {
        let errors = app.run(&[command, &android].concat(), 1);
        assert_eq!(errors.len(), 6, "{errors:?}");
        for path in [
            "assets/home.svg",
            "assets/badge.svg",
            "assets/work.svg",
            "assets/logo.svg",
            "./assets/one.SVG",
            "assets/two.svg",
        ] {
            assert!(
                errors.iter().any(|error| {
                    error["file"]
                        .as_str()
                        .is_some_and(|f| f.ends_with("logo.contract"))
                        && error["id"] == "android-svg-image"
                        && error["message"].as_str().is_some_and(|m| m.contains(path))
                }),
                "{errors:?}"
            );
        }
    }
    assert!(!app.0.join("app.plan").exists());
    app.run(&[BUILD, &["--target", "web"]].concat(), 0);
    app.run(BUILD, 0);
    let allowed = r##"component Logo:
  state name = "assets/brand.svg"
  view:
    column:
      image (name == "assets/logo.svg" ? "assets/logo.png" : "https://example.org/logo.svg") alt="" width=48 height=48
      svg width=16 height=16 viewBox="0 0 16 16":
        path d="M0 0 L8 8" stroke="#112233"
component Unused:
  view:
    image "assets/spare.svg"
"##;
    app.write("logo.contract", allowed);
    app.run(&[BUILD, &android].concat(), 0);
}

#[test]
fn ios_refuses_svg_data_urls_at_the_image_source() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"example.images","name":"Images"}}));
    app.write(
        "art.contract",
        r#"fn draw(item: string) -> string = `data:image/svg+xml,${encodeURIComponent(item)}`
fn choose(item: string) -> string = item == "" ? "assets/empty.png" : draw(item)
"#,
    );
    let source = |images: &str| {
        format!(
            r##"use choose as icon from "./art.contract"
component App:
  state item = "box"
  action change():
    item = "circle"
  view:
    column:
      button "Change" press=change()
{images}
      image (icon(item) == "" ? "assets/empty.png" : `https://example.org/${{item}}`) alt=""
      image "data:image/png;base64,AA==" alt=""
      svg width=80 height=80 viewBox="0 0 24 24":
        path d=(item == "box" ? "M2 2H22V22H2Z" : "") fill="#016645"
"##
        )
    };
    let images = r#"      image icon(item) alt="" width=80 height=80
      image "DATA:IMAGE/SVG+XML;charset=utf-8;base64,PHN2Zy8+" alt="" width=80 height=80
      image ("data:image/svg+xml," + item) alt="" width=80 height=80"#;
    app.write("app.contract", &source(images));
    let path = app.0.join("app.contract");
    contract::compile_path_ported(&path).unwrap();
    let errors = contract::compile_path_ported_for_target(&path, "ios")
        .err()
        .expect("iOS admitted SVG data URLs");
    assert_eq!(errors.len(), 3, "{errors:?}");
    for (line, error) in [9, 10, 11].into_iter().zip(errors) {
        assert_eq!(error.id, "ios-image-data-url");
        assert_eq!(error.file.as_deref(), Some(path.as_path()));
        assert_eq!(error.span.line, line);
        assert!(error.message.contains("inline `svg`"));
        assert!(!error.message.contains("PHN2Zy8+"));
    }
    app.write("app.contract", &source(""));
    contract::compile_path_ported_for_target(&path, "ios").unwrap();
}

#[test]
fn interestfor_admission_by_host() {
    let app = App::new();
    app.manifest(&json!({"app": {"id": "example.hint", "name": "Hint"}}));
    app.write(
        "app.contract",
        r#"component App:
  view:
    column:
      for label in ["Draft", "Report"] key=label:
        row:
          button label interestfor="tip" aria-describedby="tip"
          text ("Save " + label) id="tip" role="tooltip" popover="hint"
"#,
    );
    let path = app.0.join("app.contract");
    for target in ["web", "ios", "macos", "linux", "windows", "android"] {
        contract::compile_path_ported_for_target(&path, target).unwrap();
    }
    let target = "tvos";
    let errors = contract::compile_path_ported_for_target(&path, target)
        .err()
        .unwrap();
    assert!(
        errors.iter().any(
            |e| ["interestfor", target, "aria-describedby", "showPopover"]
                .iter()
                .all(|word| e.message.contains(word))
        ),
        "{errors:?}"
    );
}

#[test]
fn android_interestfor_hints_show_text_only() {
    let app = App::new();
    app.manifest(&json!({"app": {"id": "example.hint", "name": "Hint"}}));
    let hint = |content: &str| {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Help" interestfor="tip"
      box id="tip" popover="hint":
        {content}
"#
        );
        app.write("app.contract", &source);
        contract::compile_path_ported_for_target(&app.0.join("app.contract"), "android")
    };
    hint("p:\n          text \"Save \"\n          strong \"all\"").unwrap();
    for content in [
        r#"button "More""#,
        r#"text "More" contextPopover="choices"
      column id="choices" popover="auto" role="menu":
        button "More" role="menuitem""#,
    ] {
        let errors = hint(content).err().expect("accepted an interactive hint");
        assert!(
            errors
                .iter()
                .any(|e| e.span.line == 6 && e.message.contains("text only")),
            "{errors:?}"
        );
    }
}

#[test]
fn saved_web_plans_refuse_list_selection() {
    let app = App::new();
    let source = r#"component App:
  state selected: string[] = []
  view:
    column:
      image "https://cards.example/a" loading="only-if-cached" alt="One"
      image "https://cards.example/b" loading="only-if-cached" alt="Two"
      list virtualized=true bind=selected height=120:
        for id in ["a", "b"] key=id:
          button id height=40
"#;
    app.write("app.contract", source);
    app.manifest(&json!({"app":{"id":"example.selection","name":"Selection"}}));
    app.run(BUILD, 0);
    let path = app.0.join("app.plan");
    let bytes = std::fs::read(&path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let web = contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]).err();
    let errors = web.expect("admitted a saved plan with list selection");
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.message.contains("only-if-cached")
                && e.file.as_deref() == Some(path.as_path()))
            .count(),
        2,
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.message.contains("Remove `bind`")),
        "{errors:?}"
    );
}

#[test]
fn popover_offsets_require_a_host_that_measures_its_fields() {
    let app = App::new();
    app.manifest(&json!({"app": {"id": "example.range", "name": "Reading"}}));
    app.write(
        "app.contract",
        r#"component App:
  action point:
    showPopover("reading", source="sentence", selectionStart=1, selectionEnd=3)
  view:
    column:
      textarea id="sentence" aria-label="Sentence" value="a漢字"
      button "Point" press=point
      column id="reading" popover="auto":
        text "Reading"
"#,
    );
    let path = app.0.join("app.contract");
    for target in ["ios", "macos", "windows"] {
        contract::compile_path_ported_for_target(&path, target).unwrap();
    }
    for target in ["web", "linux", "android"] {
        let errors = contract::compile_path_ported_for_target(&path, target)
            .err()
            .unwrap();
        assert!(
            errors.iter().any(
                |e| e.message.contains("selectionStart") && e.message.contains("popovertarget")
            ),
            "{errors:?}"
        );
    }
    // Only Windows points at a caret.
    let page = std::fs::read_to_string(&path).unwrap();
    let caret = page.replace("selectionEnd=3", "selectionEnd=1");
    let caret = caret.replace("  action point:", "  state part = \"ing\"\n  action point:");
    for name in [
        r#""reading", source"#,
        r#"`read${part}`, source"#,
        r#"part == "ing" ? "reading" : "other", source"#,
    ] {
        app.write("app.contract", &caret.replace("\"reading\", source", name));
        contract::compile_path_ported_for_target(&path, "windows").unwrap();
        for target in ["ios", "macos"] {
            let errors = contract::compile_path_ported_for_target(&path, target)
                .err()
                .unwrap();
            let caret = |e: &contract::CompileError| {
                e.message.contains("cannot point at the caret") && e.span.line == 4
            };
            assert!(errors.iter().any(caret), "{name} {errors:?}");
        }
    }
}

#[test]
fn gles_fallback_needs_an_embedded_world_before_target_selection() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    let mut manifest = json!({
        "app": {"id":"example.game", "name":"Game"},
        "host": {"android":{"glesFallback":false}}
    });
    app.manifest(&manifest);
    contract::preflight(&app.0, None).unwrap();
    manifest["host"]["android"]["glesFallback"] = json!(true);
    app.manifest(&manifest);
    let errors = contract::preflight(&app.0, None).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.pointer == "/host/android/glesFallback"
                && error.remedy.contains("worlds.world")),
        "{errors:?}"
    );
    manifest["worlds"] = json!({"world":"chronobounce"});
    app.manifest(&manifest);
    contract::preflight(&app.0, None).unwrap();
}
