//! Web provider selection and the grants an interface's calls carry.
use super::*;

pub(super) fn install(root: &std::path::Path, name: &str, version: &str, declaration: &Value) {
    let dir = root.join("node_modules").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": name, "version": version, "exports": "./exact.json"});
    std::fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("exact.json"), declaration.to_string()).unwrap();
}

const CALIBRATE: &str = "use calibrate from \"instrument\"\ncomponent App\n  action adjust\n    calibrate()\n  view\n    button \"Calibrate\" press=adjust\n";
const WEB: &[&str] = &["preflight", ".", "--json", "--target", "web"];

fn camera_provider(implements: &str) -> Value {
    json!({"kind":"implementation", "implements": implements, "targets":["web"],
        "names":[{"send":"calibrate","answers":null}],
        "operations":[{"name":"calibrate","grants":[{"kind":"capability","name":"device.camera"}]}]})
}

fn diagnosed(errors: &[contract::PreflightDiagnostic], code: &str, text: &str) -> bool {
    errors.iter().any(|e| {
        e.code == code
            && (e.remedy.contains(text) || e.name.as_deref().is_some_and(|n| n.contains(text)))
    })
}

fn refused(errors: &[contract::CompileError], id: &str, text: &str) -> bool {
    errors
        .iter()
        .any(|e| e.id == id && e.message.contains(text))
}

#[cfg(unix)]
#[test]
fn the_selected_web_providers_grants_apply_to_source_and_saved_admission() {
    let app = App::new();
    let interface = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &interface);
    install(
        &app.0,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@1.x"),
    );
    app.write(
        "package.json",
        r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
    );
    app.write("app.contract", CALIBRATE);
    let mut manifest = json!({"app":{"id":"example.provider","name":"Provider"},
        "packages":["instrument"]});
    app.manifest(&manifest);
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == "device.camera"),
        "{errors:?}"
    );
    let path = app.0.join("app.contract");
    let compile = || contract::compile_path_for_build(&path, Default::default(), Some("web"));
    let errors = compile().err().unwrap();
    assert!(
        diagnosed(&errors, "manifest-grant-missing", "device.camera"),
        "{errors:?}"
    );
    // Another target does not bind the web provider; no target binds it
    // unless the declared hosts leave web out.
    assert!(app
        .run(&["preflight", ".", "--json", "--target", "ios"], 0)
        .is_empty());
    for (host, status) in [
        (json!({}), 1),
        (json!({"web": {}}), 1),
        (json!({"ios": {}}), 0),
    ] {
        manifest["host"] = host;
        app.manifest(&manifest);
        let errors = app.run(PREFLIGHT, status);
        assert_eq!(
            status == 1,
            diagnosed_json(&errors, "device.camera"),
            "{errors:?}"
        );
    }
    manifest.as_object_mut().unwrap().remove("host");
    manifest["grants"] = json!(["device.camera"]);
    app.manifest(&manifest);
    assert!(app.run(WEB, 0).is_empty());
    compile().unwrap();
    app.run(BUILD, 0);
    let plan_path = app.0.join("app.plan");
    let bytes = std::fs::read(&plan_path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &plan_path, &app.0, None, &[]);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "manifest-grant-missing", "device.camera"),
        "{errors:?}"
    );
    // A record naming a declaration without the compiled call verifies nothing.
    manifest["grants"] = json!(["device.camera"]);
    app.manifest(&manifest);
    let other =
        json!({"kind":"interface","name":"instrument","names":[{"send":"other","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &other);
    let sidecar = contract::package_admission_path(&plan_path);
    let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
    let digest = std::fs::read(app.0.join("node_modules/instrument/exact.json")).unwrap();
    record["packages"][0]["digest"] = json!(contract::plan_digest(&digest));
    std::fs::write(&sidecar, record.to_string()).unwrap();
    let errors = replay().err().unwrap();
    assert!(
        refused(
            &errors,
            "contract-use-declaration",
            "declaration for `calibrate`"
        ),
        "{errors:?}"
    );
    // Nor does one declaring a source of the compiled send's name.
    let source = json!({"kind":"interface","name":"instrument",
        "names":[{"source":"calibrate","answers":"string"}]});
    install(&app.0, "instrument", "1.0.0", &source);
    let digest = std::fs::read(app.0.join("node_modules/instrument/exact.json")).unwrap();
    record["packages"][0]["digest"] = json!(contract::plan_digest(&digest));
    std::fs::write(&sidecar, record.to_string()).unwrap();
    let errors = replay().err().unwrap();
    assert!(
        refused(
            &errors,
            "contract-use-declaration",
            "declaration for `calibrate`"
        ),
        "{errors:?}"
    );
}

fn diagnosed_json(errors: &[Value], name: &str) -> bool {
    errors
        .iter()
        .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == name)
}

#[cfg(unix)]
#[test]
fn web_preflight_refuses_an_absent_or_mismatched_provider_as_publication_does() {
    let app = App::new();
    let interface = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &interface);
    app.write("package.json", r#"{"dependencies":{"instrument":"1.0.0"}}"#);
    app.write("app.contract", CALIBRATE);
    let mut manifest = json!({"app":{"id":"example.provider","name":"Provider"},
        "packages":["instrument"], "grants":["device.camera"],
        "implementations":{"instrument":{"web":"instrument-absent"}}});
    app.manifest(&manifest);
    let path = app.0.join("app.contract");
    let compile = || contract::compile_path_for_build(&path, Default::default(), Some("web"));
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-missing"
                && e["pointer"] == "/implementations/instrument/web"),
        "{errors:?}"
    );
    let errors = compile().err().unwrap();
    assert!(
        diagnosed(&errors, "bake-implementation-missing", "instrument-absent"),
        "{errors:?}"
    );
    manifest.as_object_mut().unwrap().remove("implementations");
    app.manifest(&manifest);
    install(
        &app.0,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@2.x"),
    );
    app.write(
        "package.json",
        r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
    );
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-mismatch"),
        "{errors:?}"
    );
    assert!(diagnosed(
        &compile().err().unwrap(),
        "bake-implementation-mismatch",
        "instrument@2.x"
    ));
    for range in [
        "instrument@1.x",
        "instrument@^1.0.0",
        "instrument@1",
        "instrument@>=1.0.0 <2",
        "instrument@1.0 - 1.0",
        "instrument@>= v1.0.0 < 2",
    ] {
        install(&app.0, "instrument-web", "1.0.0", &camera_provider(range));
        assert!(app.run(WEB, 0).is_empty(), "{range}");
    }
    for range in [
        "instrument@1.0.1",
        "instrument@1.1",
        "instrument@~0.9.0 || 2",
        "instrument@",
        "instrument",
    ] {
        install(&app.0, "instrument-web", "1.0.0", &camera_provider(range));
        let errors = app.run(WEB, 1);
        assert!(
            errors
                .iter()
                .any(|e| e["code"] == "bake-implementation-mismatch"),
            "{range}: {errors:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_workspace_member_cannot_select_a_provider_only_its_root_declares() {
    let repo = App::new();
    let member = repo.0.join("apps/demo");
    std::fs::create_dir_all(&member).unwrap();
    let interface = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    install(&repo.0, "instrument", "1.0.0", &interface);
    install(
        &repo.0,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@1.x"),
    );
    repo.write(
        "package.json",
        r#"{"workspaces":["apps/*"],"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
    );
    // The member declares the named provider in one of its lists, or none.
    let declares = |list: Option<&str>| {
        let mut manifest = json!({"name":"demo","dependencies":{"instrument":"1.0.0"}});
        if let Some(list) = list {
            manifest[list]["instrument-web"] = json!("1.0.0");
        }
        repo.write("apps/demo/package.json", &manifest.to_string());
    };
    repo.write("apps/demo/app.contract", CALIBRATE);
    repo.write(
        "apps/demo/app.json",
        r#"{"app":{"id":"example.demo","name":"Demo"},"packages":["instrument"],"grants":["device.camera"],
            "implementations":{"instrument":{"web":"instrument-web"}}}"#,
    );
    let preflight = ["preflight", "apps/demo", "--target", "web", "--json"];
    for list in [
        "optionalDependencies",
        "peerDependencies",
        "devDependencies",
    ] {
        declares(Some(list));
        assert!(repo.run(&preflight, 0).is_empty(), "{list}");
    }
    declares(Some("dependencies"));
    assert!(repo.run(&preflight, 0).is_empty());
    repo.run(
        &[
            "build",
            "apps/demo/app.contract",
            "--json",
            "-o",
            "apps/demo/app.plan",
        ],
        0,
    );
    let path = member.join("app.plan");
    let bytes = std::fs::read(&path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &member, None, &[]);
    replay().unwrap();
    declares(None);
    // An installation in the member's own directory is not a declaration.
    install(
        &member,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@1.x"),
    );
    let errors = repo.run(&preflight, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-missing"),
        "{errors:?}"
    );
    let errors = replay().err().unwrap();
    assert!(
        refused(
            &errors,
            "contract-use-declaration",
            "compiled web provider `instrument-web`"
        ),
        "{errors:?}"
    );
    // A TypeScript import of a package the member does not declare is refused
    // when the hoisted installation is an Exact declaration.
    std::fs::remove_dir_all(member.join("node_modules")).unwrap();
    repo.write(
        "apps/demo/app.ts",
        "import { calibrate } from 'instrument-web';\nexport const go = () => calibrate();\n",
    );
    let errors = repo.run(&preflight, 1);
    assert!(
        errors.iter().any(|e| e["code"] == "contract-use-package"
            && e["remedy"].as_str().unwrap().contains("instrument-web")),
        "{errors:?}"
    );
}

#[test]
fn a_root_handler_must_accept_the_full_event_list() {
    let app = App::new();
    install(
        &app.0,
        "instrument",
        "1.0.0",
        &json!({"kind":"interface","name":"instrument","names":[
            {"event":"picked","on":"root","raised":"emit","hold":1,"args":["string[4]"]}
        ]}),
    );
    app.write("package.json", r#"{"dependencies":{"instrument":"1.0.0"}}"#);
    app.manifest(&json!({"app":{"id":"example.events","name":"Events"},"packages":["instrument"]}));
    let path = app.0.join("app.contract");
    let source = r#"use picked from "instrument"
component App:
  state count = 0
  action pick(ids: string[]):
    count = ids.length
  view:
    column picked=pick:
      text count.toString()
"#;
    let compile = |ty: &str| contract::compile_path_source(&path, &source.replace("string[]", ty));
    for ty in ["string[5]", "string[]", "string[4]"] {
        assert_eq!(compile(ty).unwrap().module_events.len(), 1);
    }
    assert_eq!(
        compile("string[3]").unwrap_err().id,
        "contract-event-handler"
    );
}

#[cfg(unix)]
#[test]
fn saved_event_attribution_cannot_drop_the_compiling_providers_grant() {
    // The interface and its implementation both declare `shutter`; the app
    // hears the implementation's, which alone requires a grant.
    for hold in [1, 2] {
        let app = App::new();
        let event = |hold: u32| json!({"event":"shutter","on":"root","raised":"emit","hold":hold});
        install(
            &app.0,
            "instrument",
            "1.0.0",
            &json!({"kind":"interface","name":"instrument",
            "names":[event(hold)]}),
        );
        install(
            &app.0,
            "instrument-web",
            "1.0.0",
            &json!({"kind":"implementation",
            "implements":"instrument@1.x", "targets":["web"], "names":[event(1)],
            "operations":[{"name":"shutter","grants":[{"kind":"capability","name":"device.camera"}]}]}),
        );
        app.write(
            "package.json",
            r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
        );
        app.write("app.contract", "use shutter from \"instrument-web\"\ncomponent App\n  state fired = false\n  action opened\n    fired = true\n  view\n    column shutter=opened\n      text \"Ready\"\n");
        let mut manifest = json!({"app":{"id":"example.events","name":"Events"},
            "packages":["instrument","instrument-web"],"grants":["device.camera"],
            "implementations":{"instrument":{"web":"instrument-web"}}});
        app.manifest(&manifest);
        app.run(BUILD, 0);
        let path = app.0.join("app.plan");
        let bytes = std::fs::read(&path).unwrap();
        let plan = exact_plan::Plan::decode(&bytes).unwrap();
        let sidecar = contract::package_admission_path(&path);
        let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
        let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
        replay().unwrap();
        // Attribute the event and its operation to the interface, which has no grant.
        let rows = record["packages"].as_array_mut().unwrap();
        let mut names: Vec<_> = rows.iter().map(|row| row["name"].clone()).collect();
        names.sort_by_key(|name| name.to_string());
        assert_eq!(names, [json!("instrument"), json!("instrument-web")]);
        let at = |name: &str| rows.iter().position(|row| row["name"] == name).unwrap();
        let (interface, provider) = (at("instrument"), at("instrument-web"));
        assert_eq!(rows[provider]["events"], json!([["instrument", "shutter"]]));
        assert_eq!(rows[provider]["operations"], json!(["shutter"]));
        assert_eq!(rows[interface]["events"], json!(null));
        rows[provider]["events"] = json!([]);
        rows[provider]["operations"] = json!([]);
        rows[interface]["events"] = json!([["instrument", "shutter"]]);
        rows[interface]["operations"] = json!(["shutter"]);
        std::fs::write(&sidecar, record.to_string()).unwrap();
        let unverified = |errors: &[contract::CompileError]| {
            refused(
                errors,
                "contract-use-declaration",
                "`instrument`'s compiled event `shutter`",
            )
        };
        if hold == 1 {
            // Both entries compile to the plan's row, so both requirements apply.
            replay().unwrap();
        } else {
            let errors = replay().err().unwrap();
            assert!(unverified(&errors), "{errors:?}");
        }
        manifest["grants"] = json!([]);
        app.manifest(&manifest);
        let errors = replay().err().unwrap();
        if hold == 1 {
            assert!(
                refused(&errors, "manifest-grant-missing", "device.camera"),
                "{errors:?}"
            );
        } else {
            assert!(unverified(&errors), "{errors:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_unit_send_named_like_a_host_command_keeps_its_grant_in_saved_admission() {
    let app = App::new();
    install(
        &app.0,
        "instrument",
        "1.0.0",
        &json!({"kind":"interface","name":"instrument",
        "names":[{"send":"share","answers":null,"grants":["camera.share"]}]}),
    );
    app.write(
        "app.contract",
        "use share from \"instrument\"\ncomponent App\n  action go\n    share()\n  view\n    button \"Share\" press=go\n",
    );
    let mut manifest = json!({"app":{"id":"example.share","name":"Share"},
        "packages":["instrument"],"grants":["camera.share"]});
    app.manifest(&manifest);
    app.run(BUILD, 0);
    let path = app.0.join("app.plan");
    let bytes = std::fs::read(&path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let sidecar = contract::package_admission_path(&path);
    let mut record: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
    assert_eq!(record["packages"][0]["operations"], json!(["share"]));
    record["packages"][0]["operations"] = json!([]);
    std::fs::write(&sidecar, record.to_string()).unwrap();
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "manifest-grant-missing", "camera.share"),
        "{errors:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_nested_typescript_import_resolves_from_its_importer() {
    let app = App::new();
    let plain = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    let granted = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null,"grants":["device.camera"]}]});
    install(&app.0, "instrument", "1.0.0", &plain);
    std::fs::create_dir(app.0.join("sub")).unwrap();
    install(&app.0.join("sub"), "instrument", "1.0.0", &granted);
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Ready\"\n",
    );
    app.write(
        "app.ts",
        "import { measure } from './sub/data';\nexport const read = () => measure();\n",
    );
    app.write(
        "sub/data.ts",
        "import { calibrate } from 'instrument';\nexport const measure = () => calibrate();\n",
    );
    let mut manifest = json!({"app":{"id":"example.nested","name":"Nested"},
        "packages":["instrument"]});
    app.manifest(&manifest);
    let errors = app.run(PREFLIGHT, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == "device.camera"),
        "{errors:?}"
    );
    manifest["grants"] = json!(["device.camera"]);
    app.manifest(&manifest);
    // Compile in process: the CLI build of an app with a data module needs the TypeScript tools.
    let compiled =
        contract::compile_path_for_build(&app.0.join("app.contract"), Default::default(), None)
            .unwrap();
    let (plan, map) = compiled.compiled.0.unwrap();
    let path = app.0.join("app.plan");
    let bytes = plan.encode();
    let sidecar =
        contract::saved_package_admission(&bytes, map.as_ref().unwrap(), None, Default::default());
    std::fs::write(&path, &bytes).unwrap();
    std::fs::write(contract::package_admission_path(&path), &sidecar).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let record: Value = serde_json::from_str(&sidecar).unwrap();
    let nested = std::fs::read(app.0.join("sub/node_modules/instrument/exact.json")).unwrap();
    assert_eq!(
        record["packages"][0]["digest"],
        contract::plan_digest(&nested)
    );
    assert_eq!(record["packages"][0]["path"][0]["within"], "sub");
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "manifest-grant-missing", "device.camera"),
        "{errors:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_typescript_group_import_reaches_its_members_grants() {
    let app = App::new();
    install(
        &app.0,
        "instrument",
        "1.0.0",
        &json!({"kind":"interface","name":"instrument",
        "names":[{"send":"capture","answers":null,"grants":["camera.capture"]},
            {"source":"status","answers":"string","grants":["camera.status"]}],
        "groups":{"camera":["capture"],"lens":{"ready":{"over":"status","field":"ready"}}}}),
    );
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Ready\"\n",
    );
    app.write(
        "app.ts",
        "import { camera, lens } from 'instrument';\nexport const snap = () => lens.ready() && camera.capture();\n",
    );
    let mut manifest = json!({"app":{"id":"example.group","name":"Group"},
        "packages":["instrument"]});
    app.manifest(&manifest);
    let errors = app.run(PREFLIGHT, 1);
    for grant in ["camera.capture", "camera.status"] {
        assert!(
            errors
                .iter()
                .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == grant),
            "{grant}: {errors:?}"
        );
    }
    manifest["grants"] = json!(["camera.capture", "camera.status"]);
    app.manifest(&manifest);
    assert!(app.run(PREFLIGHT, 0).is_empty());
}

#[test]
fn an_entry_without_grants_inherits_its_interfaces_grants() {
    for (name, text, source, shape, grant) in [
        (
            "@fixture/location",
            // The semantics corpus's location interface: top-level grants, an entry without.
            r#"{"kind":"interface","name":"@fixture/location","version":"1.0.0","grants":["device.geolocation"],"shapes":{"GeolocationCoordinates":{"latitude":"number"},"GeolocationPosition":{"coords":"GeolocationCoordinates"}},"names":[{"source":"watchPosition","live":true,"request":"when-prompt","answers":"GeolocationPosition","substitute":{"default":{"error":"POSITION_UNAVAILABLE"}}}]}"#,
            "watchPosition",
            "GeolocationPosition",
            "device.geolocation",
        ),
        (
            "@fixture/camera",
            include_str!("../../../tests/reference/packages/camera/exact.json"),
            "picture",
            "CameraPicture",
            "device.camera",
        ),
    ] {
        let app = App::new();
        let mut declaration: Value = serde_json::from_str(text).unwrap();
        declaration["name"] = json!(name);
        install(&app.0, name, "1.0.0", &declaration);
        app.write(
            "package.json",
            &json!({"dependencies": {name: "1.0.0"}}).to_string(),
        );
        app.write(
            "app.contract",
            &format!("use {source}, {shape} from \"{name}\"\ncomponent App\n  resource value = {source}() as shape {shape} else empty()\n  view\n    text \"Ready\"\n"),
        );
        let mut manifest =
            json!({"app":{"id":"example.inherit","name":"Inherit"},"packages":[name]});
        app.manifest(&manifest);
        let errors = app.run(PREFLIGHT, 1);
        assert!(
            errors
                .iter()
                .any(|e| e["code"] == "manifest-grant-missing" && e["name"] == grant),
            "{name}: {errors:?}"
        );
        manifest["grants"] = json!([grant]);
        app.manifest(&manifest);
        assert!(app.run(PREFLIGHT, 0).is_empty(), "{name}");
        // An explicit empty list opts the entry out.
        for entry in declaration["names"].as_array_mut().unwrap() {
            if entry["source"] == source {
                entry["grants"] = json!([]);
            }
        }
        install(&app.0, name, "1.0.0", &declaration);
        manifest["grants"] = json!([]);
        app.manifest(&manifest);
        assert!(app.run(PREFLIGHT, 0).is_empty(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_module_without_operations_applies_its_target_requirements() {
    let app = App::new();
    workspace_package(
        &app,
        "@exact/maps",
        &json!({
            "kind": "module-schema",
            "schemaVersion": 1,
            "name": "@exact/maps",
            "operations": [],
            "shapes": {
                "Camera": {
                    "zoom": {"optional": false, "type": "number", "wire": {"kind": "float", "min": 0.0, "max": 24.0}}
                }
            },
            "slices": {"view": {"linkUnit": "fixture_maps_view", "grants": []}},
            "targetRefusals": {},
            "targetRequirements": {
                "android": {"requiredConfigKeys": ["styleUrl"]},
                "web": {"requiredConfigKeys": ["styleUrl"]}
            }
        }),
    );
    app.write(
        "app.contract",
        "use Camera from \"@exact/maps\"\ncomponent App\n  view\n    text \"Map\"\n",
    );
    let mut manifest =
        json!({"app":{"id":"example.maps","name":"Maps"},"packages":["@exact/maps"]});
    app.manifest(&manifest);
    for target in ["web", "android"] {
        let errors = app.run(&["preflight", ".", "--json", "--target", target], 1);
        assert!(
            errors.iter().any(|e| e["code"] == "manifest-config-missing"
                && e["pointer"] == "/config/@exact~1maps/styleUrl"),
            "{target}: {errors:?}"
        );
    }
    assert!(app
        .run(&["preflight", ".", "--json", "--target", "ios"], 0)
        .is_empty());
    manifest["config"] = json!({"@exact/maps": {"styleUrl": "https://example.com/style.json"}});
    app.manifest(&manifest);
    assert!(app.run(WEB, 0).is_empty());
}

#[cfg(unix)]
#[test]
fn a_carried_watch_and_a_shape_only_interface_bind_their_web_provider() {
    let app = App::new();
    let interface = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &interface);
    install(
        &app.0,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@1.x"),
    );
    app.write(
        "package.json",
        r#"{"dependencies":{"instrument":"1.0.0","instrument-web":"1.0.0"}}"#,
    );
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Ready\"\n",
    );
    app.write("watch.contract", CALIBRATE);
    let mut manifest = json!({"app":{"id":"example.wrist","name":"Wrist"},
        "packages":["instrument"],"grants":["device.camera"],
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
    let record: Value =
        serde_json::from_slice(&std::fs::read(contract::package_admission_path(&watch)).unwrap())
            .unwrap();
    assert_eq!(
        record["packages"][0]["web_provider"]["name"],
        "instrument-web"
    );
    let carried = [("watch".into(), watch)];
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &carried);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "manifest-grant-missing", "device.camera"),
        "{errors:?}"
    );
    // An interface the plan reaches only for a shape has no extension; the
    // provider its build recorded is still verified.
    manifest["grants"] = json!(["device.camera"]);
    manifest.as_object_mut().unwrap().remove("watch");
    app.manifest(&manifest);
    let shaped = json!({"kind":"interface","name":"instrument",
        "shapes":{"Reading":{"level":"number"}},"names":[{"send":"calibrate","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &shaped);
    app.write(
        "app.contract",
        "use Reading from \"instrument\"\ncomponent App\n  view\n    text \"Ready\"\n",
    );
    app.run(BUILD, 0);
    let bytes = std::fs::read(&primary).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    assert!(plan.package_extensions().is_empty());
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &primary, &app.0, None, &[]);
    replay().unwrap();
    install(
        &app.0,
        "instrument-web",
        "1.0.0",
        &camera_provider("instrument@1.0.0"),
    );
    let errors = replay().err().unwrap();
    assert!(
        refused(
            &errors,
            "contract-use-declaration",
            "compiled web provider `instrument-web`"
        ),
        "{errors:?}"
    );
    // A provider whose declared JavaScript is missing is refused though the
    // plan reaches no extension to load it for, at source and on replay.
    let mut missing = camera_provider("instrument@1.x");
    missing["sources"] = json!({"javascript": ["missing.js"]});
    install(&app.0, "instrument-web", "1.0.0", &missing);
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-missing"
                && e["remedy"].as_str().unwrap().contains("missing.js")),
        "{errors:?}"
    );
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "contract-use-declaration", "missing.js"),
        "{errors:?}"
    );
    std::fs::write(app.0.join("node_modules/instrument-web/missing.js"), "").unwrap();
    assert!(app.run(WEB, 0).is_empty());
}

#[cfg(unix)]
#[test]
fn zero_or_two_carried_web_implementations_are_refused() {
    let app = App::new();
    let interface = json!({"kind":"interface","name":"instrument",
        "names":[{"send":"calibrate","answers":null}]});
    install(&app.0, "instrument", "1.0.0", &interface);
    let root = app.0.join("node_modules/instrument");
    let exports = |subpaths: &[&str]| {
        let mut exports = json!({".": "./exact.json"});
        for subpath in subpaths {
            exports[format!("./{subpath}")] = json!(format!("./{subpath}/exact.json"));
            std::fs::create_dir_all(root.join(subpath)).unwrap();
            // Each subpath's implementation is for the target it begins with.
            let mut provider = camera_provider("instrument@1.x");
            provider["targets"] = json!([subpath.split('-').next().unwrap()]);
            std::fs::write(root.join(subpath).join("exact.json"), provider.to_string()).unwrap();
        }
        let manifest = json!({"name":"instrument","version":"1.0.0","exports":exports});
        std::fs::write(root.join("package.json"), manifest.to_string()).unwrap();
    };
    app.write("package.json", r#"{"dependencies":{"instrument":"1.0.0"}}"#);
    app.write("app.contract", CALIBRATE);
    app.manifest(&json!({"app":{"id":"example.carried","name":"Carried"},
        "packages":["instrument"],"grants":["device.camera"]}));
    // Carried implementations, none for web: the web has no provider.
    exports(&["ios"]);
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-missing"
                && e["remedy"]
                    .as_str()
                    .unwrap()
                    .contains("for ios, none for web")),
        "{errors:?}"
    );
    assert!(app
        .run(&["preflight", ".", "--json", "--target", "ios"], 0)
        .is_empty());
    exports(&["web", "web-other"]);
    let errors = app.run(WEB, 1);
    assert!(
        errors
            .iter()
            .any(|e| e["code"] == "bake-implementation-ambiguous"
                && e["remedy"]
                    .as_str()
                    .unwrap()
                    .contains("instrument/web-other")),
        "{errors:?}"
    );
    exports(&["web"]);
    assert!(app.run(WEB, 0).is_empty());
}

#[test]
fn recording_level_uses_the_audio_grant_and_names_supported_hosts() {
    let app = App::new();
    app.write(
        "app.contract",
        "use audioLevel from \"@exact/media\"\ncomponent App:\n  resource level = audioLevel() as shape number\n  view:\n    text `Level ${level}`\n",
    );
    let mut manifest = json!({
        "app": {"id": "example.voice", "name": "Voice"},
        "packages": ["@exact/media"]
    });
    app.manifest(&manifest);
    let errors = contract::preflight(&app.0, Some("web")).unwrap_err();
    assert!(errors.iter().any(|e| e.remedy.contains("media.microphone")));
    manifest["grants"] = json!(["media.microphone"]);
    app.manifest(&manifest);
    contract::preflight(&app.0, Some("web")).unwrap();
    app.write(
        "app.contract",
        r#"use audioLevel, startAudioRecording from "@exact/media"
component App:
  resource level = audioLevel() as shape number
  action record:
    startAudioRecording()
  view:
    button "Record" press=record
"#,
    );
    for host in ["linux", "windows", "tvos"] {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert!(
            errors.iter().any(|e| e.remedy.contains("audioLevel")
                && e.remedy.contains("Remove `@exact/media`")
                && e.remedy.contains("web")),
            "{errors:?}"
        );
    }
}

#[test]
fn the_level_of_a_playing_sound_needs_no_grant_and_names_its_hosts() {
    let app = App::new();
    app.manifest(&json!({
        "app": {"id": "example.voice", "name": "Voice"},
        "packages": ["@exact/media"]
    }));
    app.write(
        "app.contract",
        r#"use playbackLevel from "@exact/media"
component App:
  resource level = playbackLevel(id="note") as shape number
  view:
    audio "note.mp3" id="note" autoplay=true
      text `Level ${level}`
"#,
    );
    for host in ["web", "ios", "macos", "android"] {
        contract::preflight(&app.0, Some(host)).unwrap();
    }
    for host in ["linux", "windows", "tvos"] {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert_eq!(errors.len(), 1, "{host}: {errors:?}");
        let remedy = &errors[0].remedy;
        assert!(remedy.contains(host), "{remedy}");
        assert!(
            remedy.contains("Use playbackLevel only in a web, iOS, macOS or Android app."),
            "{remedy}"
        );
    }
}

#[test]
fn an_app_offers_a_widget_that_it_has_and_only_on_android() {
    let app = App::new();
    let source = |call: &str, open: &str| {
        let text = format!(
            r#"use requestPinWidget as offer, WidgetChoice from "@exact/device"
type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  mutation offered as shape bool
  state id = "oslo"
  action add:
    {open}send offered = offer({call})
  view:
    button "Add" press=add disabled=(id == "")
"#
        );
        app.write("app.contract", &text);
    };
    app.manifest(&json!({
        "app": {"id": "example.forecast", "name": "Forecast"},
        "packages": ["@exact/device"],
        "intents": {"entities": {"city": {"title": "City", "rows": "rows"}}},
        "widgets": [
            {"kind": "forecast", "families": ["systemSmall"], "component": "Card", "props": "Props",
                "refresh": "cards", "preview": {}, "configuration": {"title": "Forecast", "parameters": [
                    {"name": "city", "type": "entity", "title": "City", "entity": "city"},
                    {"name": "unit", "type": "enum", "title": "Unit", "values": [
                        {"value": "c", "title": "C"}, {"value": "f", "title": "F"}]}]}},
            {"kind": "lock", "families": ["accessoryCircular"], "component": "Card", "props": "Props",
                "refresh": "cards", "preview": {}},
            {"kind": "plain", "families": ["systemSmall"], "component": "Card", "props": "Props",
                "refresh": "cards", "preview": {}}]
    }));
    let choose = |name: &str, value: &str| {
        format!(r#"kind="forecast", configuration=[WidgetChoice(name={name}, value={value})]"#)
    };
    for call in [
        r#"kind="forecast""#.into(),
        r#"kind="plain""#.into(),
        choose(r#""city""#, "id"),
        // The app's rows are known only when it runs.
        choose(r#""city""#, r#""rome""#),
        choose(r#""unit""#, r#""f""#),
        choose("id", r#""f""#),
    ] {
        source(&call, "");
        assert_eq!(typescript::refusal(&app, "android"), None, "{call}");
    }
    for (call, id, edit) in [
        (
            "kind=id".into(),
            "contract-module-argument",
            "Write `kind` as text",
        ),
        (
            r#"kind="trains""#.into(),
            "contract-module-declared",
            "Add an entry with the kind `trains`",
        ),
        (
            r#"kind="lock""#.into(),
            "contract-module-declared",
            "the family `systemSmall`",
        ),
        (
            choose(r#""town""#, "id"),
            "contract-module-declared",
            "has no parameter `town`",
        ),
        // Computed choices are refused too, because this widget has none.
        (
            r#"kind="plain", configuration=[WidgetChoice(name=id, value=id)]"#.into(),
            "contract-module-declared",
            "The widget `plain` has no choices",
        ),
        (
            r#"kind="plain", configuration=[id].map(c => WidgetChoice(name="city", value=c))"#
                .into(),
            "contract-module-declared",
            "The widget `plain` has no choices",
        ),
        (
            choose(r#""unit""#, r#""k""#),
            "contract-module-declared",
            "`unit` of the widget `forecast` in app.json has no value `k`",
        ),
    ] {
        source(&call, "");
        let error = typescript::refusal(&app, "android").expect(&call);
        assert!(
            error.contains(id) && error.contains(edit),
            "{call}: {error}"
        );
    }
    for (host, instead) in [
        ("ios", "tell the person how to add it themselves"),
        ("macos", "tell the person how to add it themselves"),
        ("web", "An app has no widgets here"),
        ("linux", "An app has no widgets here"),
        ("windows", "An app has no widgets here"),
    ] {
        source(r#"kind="forecast""#, "");
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert_eq!(errors.len(), 1, "{host}: {errors:?}");
        let remedy = &errors[0].remedy;
        for part in [
            "requestPinWidget works on Android",
            instead,
            r#"page.platform == "android""#,
        ] {
            assert!(remedy.contains(part), "{host}: {remedy}");
        }
        source(
            r#"kind="forecast""#,
            "if page.platform == \"android\":\n      ",
        );
        contract::preflight(&app.0, Some(host)).expect(host);
    }
}

#[test]
fn a_search_names_a_service_type_that_the_app_grants() {
    let app = App::new();
    let page = |ty: &str| {
        app.write(
            "app.contract",
            &format!(
                r#"use nearbyServices, NearbyServices from "@exact/local-network"
component App:
  state kind = "_speaker._tcp"
  action other:
    kind = "_light._udp"
  resource nearby = nearbyServices(type={ty}) as shape NearbyServices
  view:
    button nearby.status press=other
"#
            ),
        )
    };
    let manifest = json!({
        "app": {"id": "example.speakers", "name": "Speakers"},
        "packages": ["@exact/local-network"],
        "grants": ["net.dns-sd _speaker._tcp"],
        "apple": {"permissions": {"NSLocalNetworkUsageDescription": "Finds your speakers."}},
        "permissions": {"android.permission.CHANGE_WIFI_MULTICAST_STATE": "Finds your speakers."}
    });
    page(r#""_speaker._tcp""#);
    app.manifest(&manifest);
    let refusal = |host, code: &str| {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert!(errors.iter().all(|e| e.code == code), "{errors:?}");
        errors
            .into_iter()
            .map(|e| e.remedy)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let compile = || {
        contract::compile_path_ported_for_target(&app.0.join("app.contract"), "android").map(drop)
    };
    for host in ["ios", "macos", "android", "linux"] {
        contract::preflight(&app.0, Some(host)).unwrap();
    }
    for (host, words) in [
        ("web", "A page cannot search the local network"),
        ("windows", "the device's address"),
        ("tvos", "the device's address"),
    ] {
        let remedy = refusal(host, "contract-module-target-unsupported");
        assert!(remedy.contains(words), "{remedy}");
    }

    let mut silent = manifest.clone();
    silent["apple"] = json!({});
    silent["permissions"] = json!({});
    app.manifest(&silent);
    refusal("ios", "manifest-usage-description-missing");
    refusal("android", "manifest-android-permission-missing");

    let mut other = manifest.clone();
    for grants in [
        json!([]),
        json!(["net.dns-sd _light._udp", "net.dns-sd speaker"]),
    ] {
        other["grants"] = grants;
        app.manifest(&other);
        let error = &compile().unwrap_err()[0];
        assert_eq!(error.id, "manifest-grant-missing");
        assert!(
            error.message.contains("`net.dns-sd _speaker._tcp`"),
            "{}",
            error.message
        );
    }
    app.manifest(&manifest);
    compile().unwrap();
    for ty in ["kind", r#""speaker""#, r#""_speaker._tcp.""#] {
        page(ty);
        assert_eq!(
            compile().unwrap_err()[0].id,
            "contract-module-literal",
            "{ty}"
        );
    }
}

#[test]
fn web_push_requires_a_public_key_and_grant_only_for_selected_calls() {
    let app = App::new();
    let pkg = "@exact/notifications";
    let mut manifest = json!({
        "app": {"id": "example.alerts", "name": "Alerts"},
        "packages": [pkg], "grants": ["notifications.push"],
        // Android has push too, and a check without a target covers every host.
        "permissions": {"android.permission.POST_NOTIFICATIONS": "Tells you about an alert."}
    });
    let check = |target| contract::preflight(&app.0, Some(target));
    app.write(
        "app.contract",
        r#"use unsubscribePush from "@exact/notifications"
component App:
  action stop:
    unsubscribePush()
  view:
    button "Stop" press=stop
"#,
    );
    app.manifest(&manifest);
    check("ios").unwrap();
    contract::preflight(&app.0, None).unwrap();
    for key in [Value::Null, json!("bad")] {
        if !key.is_null() {
            manifest["config"][pkg]["web.vapidPublicKey"] = key;
            app.manifest(&manifest);
        }
        let errors = check("web").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.remedy.contains("web.vapidPublicKey")),
            "{errors:?}"
        );
    }
    let errors = contract::preflight(&app.0, None).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.code == "manifest-value" && e.remedy.contains("web.vapidPublicKey")));
    app.write(
        "app.contract",
        r#"use PushEvent, pushEvents from "@exact/notifications"
component App:
  resource alert = pushEvents() as shape PushEvent
  view:
    text alert.title
"#,
    );
    manifest["config"] = json!({});
    app.manifest(&manifest);
    for target in ["web", "android"] {
        check(target).unwrap();
    }
    assert!(check("ios")
        .unwrap_err()
        .iter()
        .any(|e| e.remedy.contains("pushEvents")));
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    assert!(check("web")
        .unwrap_err()
        .iter()
        .any(|e| e.remedy.contains("notifications.push")));
}

#[test]
fn app_surfaces_pass_preflight_on_each_host() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    canvas surface=meter() width=9 height=9\n",
    );
    app.manifest(&json!({
        "app": {"id": "example.meter", "name": "Meter"},
        "surfaces": {"meter": "meter_view::Meter"}
    }));
    for host in ["ios", "macos", "linux", "web", "android", "windows"] {
        contract::preflight(&app.0, Some(host)).unwrap();
    }
}

#[cfg(unix)]
struct Beacons(App);

#[cfg(unix)]
impl Beacons {
    fn new() -> Self {
        let app = App::new();
        let read = |name: &str| json!([{"source":name,"answers":"string"}]);
        let heard = json!({"event":"rise","on":"root","raised":"emit","args":["string"],"hold":1});
        let mut dependencies = serde_json::Map::new();
        for (name, names, views) in [
            ("@vendor/beacon", read("sun"), json!({})),
            ("@acme/beacon", read("moon"), json!({})),
            ("@sound/beacon", json!([heard]), json!({})),
            ("beacon", json!([]), json!({"beacon-lamp": {}})),
            ("@vendor/clipboard", read("clip"), json!({})),
            ("@acme/lamp", read("glow"), json!({})),
        ] {
            let interface = json!({"kind":"interface","name":name,"names":names,"views":views,
                "shapes":{"Phase":{"lit":"bool"}}});
            install(&app.0, name, "1.0.0", &interface);
            dependencies.insert(name.into(), "1.0.0".into());
        }
        let package = json!({"dependencies": dependencies});
        app.write("package.json", &package.to_string());
        Self(app)
    }

    fn build(&self, target: &str, packages: [&str; 2], source: &str, status: i32) -> Vec<Value> {
        self.0.write("app.contract", source);
        let grants: &[&str] = match packages.contains(&"@exact/clipboard") {
            true => &["clipboard.read"],
            false => &[],
        };
        let app = json!({"id":"example.names","name":"Names"});
        let manifest = json!({"app":app,"packages":packages,"grants":grants});
        self.0.manifest(&manifest);
        let args = [BUILD, &["--target", target]].concat();
        self.0.run(&args, status)
    }
}

#[cfg(unix)]
#[test]
fn seeded_two_packages_of_one_short_name_are_refused_on_every_target() {
    let app = Beacons::new();
    let source = |used: &str, body: &str, root: &str| {
        format!("use sun from \"@vendor/beacon\"\n{used}component App\n  resource a = sun() as shape string\n{body}  view\n    {root}\n      text a\n")
    };
    let moon = "use moon from \"@acme/beacon\"\n";
    let night = "  resource b = moon() as shape string\n";
    let rise = "use rise from \"@sound/beacon\"\n";
    let rose = "  state last = \"\"\n  action rose(at: string)\n    last = at\n";
    let lamp = "column\n      beacon-lamp";
    let clips = "use clip from \"@vendor/clipboard\"\nuse readText, ClipboardText from \"@exact/clipboard\"\ncomponent App\n  resource a = clip() as shape string\n  mutation b as shape ClipboardText\n  action paste\n    send b = readText()\n  view\n    button \"Paste\" press=paste\n";
    let all = contract::MODULE_TARGETS;
    // The app calls, hears or places the second package. Three hosts read the clipboard.
    for (packages, text, line, targets) in [
        (
            ["@vendor/beacon", "@acme/beacon"],
            source(moon, night, "column"),
            2,
            all,
        ),
        (
            ["@vendor/beacon", "@sound/beacon"],
            source(rise, rose, "column rise=rose"),
            2,
            all,
        ),
        (["@vendor/beacon", "beacon"], source("", "", lamp), 6, all),
        (
            ["@vendor/clipboard", "@exact/clipboard"],
            clips.into(),
            2,
            &["web", "android", "linux"],
        ),
    ] {
        let [first, second] = packages;
        let name = first.rsplit('/').next().unwrap();
        let both = format!("`{first}` and `{second}` share the short name `{name}`");
        for target in targets {
            let errors = app.build(target, packages, &text, 1);
            let error = &errors[0];
            assert_eq!(error["id"], "bake-package-twice", "{target}: {errors:?}");
            let message = error["message"].as_str().unwrap();
            assert!(message.starts_with(&both), "{target}: {message}");
            assert_eq!(error["line"], line, "{target}: {errors:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn an_app_can_name_two_packages_of_one_short_name_and_link_one() {
    let app = Beacons::new();
    let arms = "use sun from \"@vendor/beacon\"\nuse moon from \"@acme/beacon\"\ntype Page = { platform: string }\ncomponent App\n  resource page = exactPage() as shape Page\n  view\n    column\n      if page.platform == \"web\"\n        Day()\n      else\n        Night()\ncomponent Day\n  resource a = sun() as shape string\n  view\n    text a\ncomponent Night\n  resource b = moon() as shape string\n  view\n    text b\n";
    let linked = |source: &str, target: &str| {
        app.build(target, ["@vendor/beacon", "@acme/beacon"], source, 0);
        let plan = std::fs::read(app.0 .0.join("app.plan")).unwrap();
        let plan = exact_plan::Plan::decode(&plan).unwrap();
        let modules = plan.modules.iter().map(|m| plan.str(m.package).to_owned());
        modules.collect::<Vec<_>>()
    };
    assert_eq!(linked(arms, "web"), ["@vendor/beacon"]);
    assert_eq!(linked(arms, "android"), ["@acme/beacon"]);
    // A shape alone calls nothing.
    let shape = "use sun from \"@vendor/beacon\"\nuse Phase from \"@acme/beacon\"\ncomponent App\n  state phases: Phase[] = []\n  resource a = sun() as shape string\n  view\n    text phases.length == 0 ? a : \"\"\n";
    assert_eq!(linked(shape, "web"), ["@vendor/beacon"]);
    let placed = "use Phase from \"@acme/beacon\"\ncomponent App\n  state phases: Phase[] = []\n  view\n    column\n      beacon-lamp\n      text phases.length == 0 ? \"off\" : \"on\"\n";
    app.build("web", ["beacon", "@acme/beacon"], placed, 0);
    let other = "use sun from \"@vendor/beacon\"\nuse glow from \"@acme/lamp\"\ncomponent App\n  resource a = sun() as shape string\n  resource b = glow() as shape string\n  view\n    text `${a}${b}`\n";
    app.build("web", ["@vendor/beacon", "@acme/lamp"], other, 0);
}

#[test]
fn a_saved_plan_with_a_viewfinder_is_admitted_and_needs_the_camera_grant() {
    let app = App::new();
    app.write(
        "app.contract",
        "use Viewfinder as camera-view from \"@exact/media\"\ncomponent App:\n  view:\n    camera-view width=320 height=320\n",
    );
    let mut manifest = json!({"app":{"id":"example.finder","name":"Finder"},
        "host":{"web":{}}, "packages":["@exact/media"], "grants":["media.camera"]});
    app.manifest(&manifest);
    app.run(BUILD, 0);
    let path = app.0.join("app.plan");
    let bytes = std::fs::read(&path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
    replay().unwrap();
    manifest["grants"] = json!([]);
    app.manifest(&manifest);
    let errors = replay().err().unwrap();
    assert!(
        refused(&errors, "manifest-grant-missing", "media.camera"),
        "{errors:?}"
    );
}

#[test]
fn language_model_checks_the_request_and_names_hosts_without_a_provider() {
    let app = App::new();
    let chat = include_str!("../../../../modules/packages/language-model/tests/chat/app.contract");
    app.manifest(&json!({"app":{"id":"dev.sample.prompt","name":"Prompt"},"packages": ["@exact/language-model"]}));
    app.write("app.contract", chat);
    for host in ["ios", "macos", "android"] {
        contract::compile_path_ported_for_target(&app.0.join("app.contract"), host).unwrap();
    }
    for host in ["web", "windows", "linux", "tvos"] {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert!(
            diagnosed(
                &errors,
                "contract-module-target-unsupported",
                "@exact/language-model"
            ),
            "{errors:?}"
        );
    }
    app.write("app.contract", &chat.replace("prompt=", "question="));
    assert!(contract::compile_path_ported_for_target(&app.0.join("app.contract"), "ios").is_err());
}

#[test]
fn language_model_reads_link_only_the_requested_adapter() {
    use exact_module_schema::{local::language_model, Target};
    let app = App::new();
    app.manifest(&json!({"app":{"id":"dev.sample.prompt","name":"Prompt"},"packages": [language_model::PACKAGE_ID]}));
    for (name, source, adapter) in [
        (
            "status",
            r#"use availability, LanguageModelAvailability from "@exact/language-model"
component App:
  resource status = availability() as shape LanguageModelAvailability
  view:
    text status.availability
"#,
            "Availability",
        ),
        (
            "prompt",
            r#"use promptStreaming, LanguageModelResponse from "@exact/language-model"
component App:
  state asking = false
  resource answer = promptStreaming(instructions="Be brief", prompt="Hello") when asking as shape LanguageModelResponse else empty()
  action ask:
    asking = true
  view:
    column:
      button "Ask" press=ask
      text answer.text
"#,
            "Prompt",
        ),
    ] {
        app.write("app.contract", source);
        for host in [Target::Ios, Target::Macos, Target::Android] {
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(
                    &app.0.join("app.contract"),
                    host.as_str(),
                )
                .unwrap()
            else {
                unreachable!()
            };
            let schema = language_model::linked(&plan, "local/@exact/language-model").unwrap();
            assert_eq!(schema.streams.is_empty(), name == "status");
            let [slice] = schema.slices.as_slice() else {
                panic!("expected only {name}")
            };
            assert_eq!(slice.name, name);
            let (dir, ext) = if host == Target::Android {
                ("android", "kt")
            } else {
                ("swift", "swift")
            };
            let files = slice.adapter_sources(host).unwrap();
            assert_eq!(
                files,
                [
                    format!("{dir}/Model.{ext}"),
                    format!("{dir}/{adapter}.{ext}")
                ]
            );
        }
    }
}

#[test]
fn language_model_download_is_android_only() {
    let app = App::new();
    app.manifest(&json!({"app":{"id":"dev.sample.prompt","name":"Prompt"},"packages": ["@exact/language-model"]}));
    app.write(
        "app.contract",
        r#"use availability, LanguageModelAvailability, downloadModel from "@exact/language-model"

component App:
  resource status = availability() as shape LanguageModelAvailability
  mutation downloaded as shape bool then recheck
    on failed(e):
      refresh status
  action install:
    send downloaded = downloadModel()
  action recheck:
    refresh status
  view:
    column:
      text status.availability
      if pending(downloaded):
        text "Downloading"
      elif status.availability == "downloadable":
        button "Download model" press=install
"#,
    );
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app.0.join("app.contract"), "android").unwrap()
    else {
        unreachable!()
    };
    assert!(plan.failure_action(0).is_some());
    for host in ["ios", "macos", "web", "windows", "linux", "tvos"] {
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert!(
            diagnosed(
                &errors,
                "contract-module-target-unsupported",
                "downloadModel"
            ),
            "{errors:?}"
        );
    }
}
