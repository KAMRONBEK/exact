//! Unsupported or failing build inputs fail before publishing output.

use super::diagnostics::{diagnostics, App};
use std::fs;

mod maps;
mod serving;
mod streams;

const BUNDLE: &str = "app.bundle.mjs";
const MANIFEST: &str = "app.bundle.json";
const TS_MAP: &str = "app.bundle.mjs.map";
const PLAIN: &[&str] = &["app.contract", "--json", "-o", "out.plan"];
const BUILD: &[&str] = &["app.contract", "--json", "-o", "out.plan", "--map"];
const MAP: &str = "out.plan.map.json";

#[test]
fn native_build_refuses_inline_screenshot_steps_before_writing_a_plan() {
    let app = App::new();
    let source = r#"component App:
  view:
    box testId="stage"
test "read":
  remember screenshot "stage" at 0 0 size 1 1 as original
"#;
    let mut args = PLAIN.to_vec();
    args.extend(["--target", "ios"]);
    app.write("app.contract", source);
    let errors = diagnostics(&app.run(&args), 1);
    assert_eq!(errors[0]["id"], "screenshot-target");
    assert_eq!(errors[0]["line"], 5);
    assert!(errors[0]["message"].as_str().unwrap().contains("on web"));
    assert!(!app.0.join("out.plan").exists());
    let web = source.replace("\"read\":", "\"read\" on web:");
    app.write("app.contract", &web);
    assert!(diagnostics(&app.run(&args), 0).is_empty());
    assert!(app.0.join("out.plan").is_file());
}

#[test]
fn typescript_requires_tools_and_names_the_entry_that_refuses_the_module() {
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../fixtures/typescript-unsupported/app.contract"),
    );
    app.write(
        "app.ts",
        include_str!("../fixtures/typescript-unsupported/app.ts"),
    );
    app.write("app.contract.d.ts", "original");
    let run = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .arg("build")
            .args(BUILD)
            .env("EXACT_TS_TOOLS_DIR", app.0.join("missing"))
            .current_dir(&app.0)
            .output()
            .unwrap()
    };
    let errors = diagnostics(&run(), 1);
    assert_eq!(errors[0]["id"], "contract-ts-tools-missing");
    let msg = errors[0]["message"].as_str().unwrap();
    let install = format!(
        "cargo install --locked --path js/ts-build --root \"{}\"",
        app.0.join("missing").display()
    );
    assert!(msg.ends_with(&install), "{msg}");
    assert!(!msg.contains("toolchain install"));
    // A widget whose kind happens to be "watch" is still a snapshot.
    app.write(
        "app.contract",
        r#"type Props = { value: string }
component App:
  view:
    text "hello"

component Card:
  props:
    value: string
  view:
    text value
"#,
    );
    for kind in ["watch", "widget"] {
        app.write(
            "app.json",
            &serde_json::json!({
                "app":{"id":"dev.exact.test","name":"Test"},
                "widgets":[{"kind":kind,"component":"Card","props":"Props","refresh":"read",
                    "families":["systemSmall"],"preview":{"value":"hello"}}]
            })
            .to_string(),
        );
        let output = app.run(&["app.contract", "--json", "--entry", kind, "-o", "out.plan"]);
        let errors = diagnostics(&output, 1);
        assert_eq!(
            errors[0]["id"], "contract-typescript-unsupported",
            "{errors:?}"
        );
        let message = errors[0]["message"].as_str().unwrap();
        assert!(message.contains(&format!("{kind} entry")), "{message}");
        assert!(!app.0.join("out.plan").exists());
    }
    assert_eq!(
        fs::read(app.0.join("app.contract.d.ts")).unwrap(),
        b"original"
    );

    fs::remove_file(app.0.join("app.ts")).unwrap();
    assert!(diagnostics(&run(), 0).is_empty());
    assert!(app.0.join("out.plan").is_file());
    for name in [BUNDLE, MANIFEST] {
        assert!(!app.0.join(name).exists());
    }
}

#[test]
fn activity_text_in_a_typescript_app_is_separate_from_its_native_inputs() {
    let app = App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"live_activities":[
          {"kind":"train","component":"Activity","state":"State","preview":{"items":[1]}}
        ]}"#,
    );
    app.write("app.ts", "export function heading() { return 'Trains'; }");
    let source = include_str!("../fixtures/termination/activity.txt")
        .replace("number[]", "number[3]")
        .replace(
            "  view:\n    text \"App\"",
            "  resource title = heading() as shape string\n  view:\n    text title",
        )
        .replace(
            "component Activity:",
            "component Activity:\n  fragment badge():\n    text \"Badge\"",
        )
        .replace(
            "text items.join(\",\")",
            r#"for item in items key=item:
        text "Train"
      empty:
        text "Empty"
      badge()
      badge()"#,
        );
    let output = app.0.join("train.plan");
    let run = |text: &str, code| {
        app.write("app.contract", text);
        let out = app.run(&[
            "app.contract",
            "--json",
            "--target",
            "ios",
            "--entry",
            "train",
            "-o",
            "train.plan",
        ]);
        diagnostics(&out, code)
    };
    let build = |text: &str| {
        run(text, 0);
        let bytes = fs::read(&output).unwrap();
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(contract::package_admission_path(&output)).unwrap())
                .unwrap();
        assert_eq!(record["digest"], contract::plan_digest(&bytes));
        (bytes, record["text_template"].as_str().unwrap().to_owned())
    };
    let (plan, template) = build(&source);
    let (edited, same) = build(
        &source
            .replace("Train", "Départ retardé")
            .replace("Empty", "No trains")
            .replace("Badge", "Platform"),
    );
    assert_ne!(plan, edited);
    assert_eq!(same, template);
    assert!(!app.0.join(BUNDLE).exists());
    for changed in [
        source.replace("heading()", "another()"),
        source.replace("text \"Minimal\"", "text \"Minimal\" font-size=16"),
        source.replace("number[3]", "number[4]"),
    ] {
        assert_ne!(build(&changed).1, template);
    }
    let errors = run(
        &source.replace(
            "component Activity:",
            "component Activity:\n  resource label = heading() as shape string",
        ),
        1,
    );
    assert!(
        errors.iter().any(|e| e["id"] == "snapshot-request"),
        "{errors:?}"
    );
}

#[test]
fn watch_entry_needs_no_phone_code_and_refuses_app_calls_before_publishing() {
    let app = App::new();
    let mut manifest = serde_json::json!({
        "app": {"id": "dev.exact.test", "name": "Test"},
        "watch": {"source": "wrist.contract", "component": "Wrist"}
    });
    app.write("app.json", &manifest.to_string());
    app.write(
        "app.contract",
        r#"component Phone:
  resource count = getCount() as shape number
  view:
    text `${count}`
"#,
    );
    let module = app.write("app.ts", "export function getCount() { return 5; }");
    let wrist = "use SetLabel from \"./set.contract\"\ncomponent Wrist:\n  view:\n    SetLabel()\n";
    app.write("wrist.contract", wrist);
    app.write(
        "set.contract",
        "component SetLabel:\n  view:\n    text \"Done\"\n",
    );
    let run = || {
        app.run(&[
            "app.contract",
            "--json",
            "--entry",
            "watch",
            "-o",
            "watch.plan",
        ])
    };
    let plan = app.0.join("watch.plan");
    let sidecar = contract::package_admission_path(&plan);
    let product = || [fs::read(&plan).unwrap(), fs::read(&sidecar).unwrap()];
    assert!(diagnostics(&run(), 0).is_empty());
    let before = product();
    assert!(!app.0.join("app.ibc").exists());
    assert!(!app.0.join(BUNDLE).exists());
    fs::remove_file(&module).unwrap();
    assert!(diagnostics(&run(), 0).is_empty());
    assert_eq!(product(), before);
    fs::write(module, "export function getCount() { return 8; }").unwrap();
    manifest["dataActor"] = serde_json::json!({"scope": "session-reset", "sources": ["getCount"]});
    app.write("app.json", &manifest.to_string());
    assert!(diagnostics(&run(), 0).is_empty());
    assert_eq!(product(), before);

    app.write(
        "set.contract",
        r#"component SetLabel:
  resource count = getCount() as shape number
  mutation saved as shape number
  action finish:
    send saved = saveCount(count)
  view:
    button press=finish:
      text `${count}`
"#,
    );
    let errors = diagnostics(&run(), 1);
    assert_eq!(errors.len(), 2, "{errors:?}");
    for (name, line) in [("getCount", 2), ("saveCount", 5)] {
        let error = errors.iter().find(|error| error["line"] == line).unwrap();
        assert_eq!(error["id"], "contract-typescript-unsupported");
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("watch entry") && message.contains(name),
            "{message}"
        );
        assert!(error["file"].as_str().unwrap().ends_with("set.contract"));
    }
    assert_eq!(product(), before);
}

#[test]
fn typescript_declared_grant_and_publication_are_checked_through_the_cli() {
    use sha2::{Digest, Sha256};

    if std::env::var_os("EXACT_TS_TOOLS_DIR").is_none() {
        eprintln!("SKIP: set EXACT_TS_TOOLS_DIR to the native TypeScript tool pack");
        return;
    }
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    let source =
        "export function countLetters(text: string): number { return Date.now() + text.length; }\n";
    app.write("app.ts", source);
    let refused = diagnostics(&app.run(BUILD), 1);
    assert_eq!(refused[0]["id"], "contract-ts-admission");
    assert!(refused[0]["message"].as_str().unwrap().contains("Date.now"));
    assert!(!app.0.join("out.plan").exists());

    app.write(
        "app.ts",
        &format!("export const grants = 'clock';\n{source}"),
    );
    assert!(diagnostics(&app.run(BUILD), 0).is_empty());
    let read = |file| fs::read(app.0.join(file)).unwrap();
    let files = ["out.plan", BUNDLE, MANIFEST, "app.ibc", TS_MAP];
    let before = files.map(read);
    let map: serde_json::Value = serde_json::from_slice(&before[4]).unwrap();
    assert_eq!(map["version"], 3);
    assert_eq!(map["sources"], serde_json::json!(["app.ts"]));
    assert!(map.get("sourcesContent").is_none());
    assert!(!map["mappings"].as_str().unwrap().is_empty());
    let manifest: serde_json::Value = serde_json::from_slice(&before[2]).unwrap();
    for (field, bytes) in [
        ("bundle_sha256", &before[1]),
        ("bytecode_sha256", &before[3]),
        ("source_map_sha256", &before[4]),
    ] {
        assert_eq!(manifest[field], format!("{:x}", Sha256::digest(bytes)));
    }

    app.write(
        "app.ts",
        "export function countLetters(text: number) { return text; }\n",
    );
    let refused = diagnostics(&app.run(BUILD), 1);
    assert_eq!(refused[0]["id"], "contract-ts-typecheck");
    assert_eq!(refused[0]["file"], "./app.ts");
    assert_eq!(refused[0]["line"], 1);
    assert_eq!(refused[0]["col"], 17);
    assert_eq!(files.map(read), before);

    app.write(
        "app.ts",
        "export function countLetters(text: string) { return text.length + 2; }\n",
    );
    let map = app.0.join(MAP);
    fs::rename(&map, app.0.join("previous-map.json")).unwrap();
    fs::create_dir(&map).unwrap();
    let refused = diagnostics(&app.run(BUILD), 1);
    assert_eq!(refused[0]["id"], "contract-output-write");
    assert_eq!(refused[0]["file"], MAP);
    assert_eq!(files.map(read), before);
    assert!(map.is_dir());

    fs::remove_dir(&map).unwrap();
    assert!(diagnostics(&app.run(BUILD), 0).is_empty());
    assert_ne!(read(BUNDLE), before[1]);
    assert!(map.is_file());
    let product = ["out.plan", BUNDLE, "app.ibc"];
    let mapped = product.map(read);
    assert!(diagnostics(&app.run(PLAIN), 0).is_empty());
    assert_eq!(product.map(read), mapped);
    assert!(!app.0.join(TS_MAP).exists());
    let plain: serde_json::Value = serde_json::from_slice(&read(MANIFEST)).unwrap();
    assert!(plain.get("source_map_sha256").is_none());
}

#[test]
fn a_typescript_package_in_contract_is_sent_to_app_ts() {
    let app = App::new();
    app.write(
        "app.contract",
        "use convex from \"@exact/convex\"\ncomponent App\n  view\n    text \"hello\"\n",
    );
    let errors = diagnostics(&app.run(&["app.contract", "--json", "-o", "out.plan"]), 1);
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("Import it in app.ts"), "{message}");
}

#[test]
fn a_missing_standard_module_has_a_named_refusal_and_a_fix() {
    let app = App::new();
    app.write(
        "app.contract",
        "use Missing from \"@exact/nonexistent\"\ncomponent App\n  view\n    text \"hello\"\n",
    );
    // A declared dependency must not suggest installing an absent standard module.
    for declared in [false, true] {
        if declared {
            app.write(
                "package.json",
                r#"{"dependencies":{"@exact/nonexistent":"workspace:*"}}"#,
            );
        }
        let errors = diagnostics(&app.run(&["app.contract", "--json", "-o", "out.plan"]), 1);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0]["id"], "contract-use-standard-unavailable");
        let message = errors[0]["message"].as_str().unwrap();
        assert!(
            message.contains("standard module `@exact/nonexistent` is not available in this tree"),
            "{message}"
        );
        assert!(message.contains("remove its import and uses"), "{message}");
        assert!(!app.0.join("out.plan").exists());
    }
}

#[cfg(unix)]
pub(super) fn install_driver(app: &App) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let tools = app.0.join("tools");
    let driver = tools.join("bin/exact-ts-build");
    fs::create_dir_all(driver.parent().unwrap()).unwrap();
    // Mock driver emits [bundle_mjs, manifest_json, hex("IBC0\x02\x00ok")].
    fs::write(
        &driver,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"Ok\":[\"export { countLetters };\\\\n\",\"{}\",\"4942433002006f6b\"]}'\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&driver).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&driver, perms).unwrap();
    tools
}

/// One helper refuses a field that it does not know. An older one ignores the functions of
/// `app.rs` and cannot find `exact:app`. Another was built with other packages.
#[cfg(unix)]
#[test]
fn an_outdated_typescript_helper_is_named() {
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    app.write("app.ts", "export {countLetters} from 'lookup'");
    app.write(
        "app.rs",
        "fn twice(x: f64) -> f64 { x * 2.0 }\nexact_app::export!(direct: twice);",
    );
    let tools = install_driver(&app);
    for reply in [
        "echo 'Error: unknown field `direct_hex`' >&2; exit 1",
        "echo 'Error: this program was built with another declaration of @exact/vision' >&2; exit 1",
        r#"echo '{"Err":{"code":"contract-ts-check","message":"Cannot find module '"'exact:app'"'"}}'"#,
    ] {
        fs::write(
            tools.join("bin/exact-ts-build"),
            format!("#!/bin/sh\ncat >/dev/null\n{reply}\n"),
        )
        .unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["build", "--target", "android"])
            .args(PLAIN)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap();
        let errors = diagnostics(&out, 1);
        let message = errors[0]["message"].as_str().unwrap();
        assert!(message.contains("exact-ts-build does not match"), "{message}");
        assert!(message.contains("cargo install"), "{message}");
    }
}

/// The helper holds its own copy of the package declarations, so it is told which ones this
/// build has. A package without calls has nothing to compare.
#[cfg(unix)]
#[test]
fn the_typescript_helper_gets_the_hash_of_each_listed_package() {
    use sha2::{Digest, Sha256};
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    let tools = install_driver(&app);
    fs::write(
        tools.join("bin/exact-ts-build"),
        "#!/bin/sh\ncat > \"$(dirname \"$0\")/request.json\"\nexit 1\n",
    )
    .unwrap();
    let vision = include_bytes!("../../../../modules/registry/declarations/vision.json");
    let hash = format!("{:x}", Sha256::digest(vision));
    for (packages, import, sent) in [
        (
            r#"["@exact/vision"]"#,
            "import {resizeImage} from '@exact/vision';",
            serde_json::json!({ "@exact/vision": hash }),
        ),
        ("[]", "", serde_json::Value::Null),
    ] {
        app.write(
            "app.ts",
            &format!("{import}export {{countLetters}} from 'lookup'"),
        );
        app.write(
            "app.json",
            &format!(r#"{{"app":{{"id":"org.example.a","name":"A"}},"packages":{packages}}}"#),
        );
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["build", "--target", "android"])
            .args(PLAIN)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap();
        let request = fs::read(tools.join("bin/request.json"))
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stdout)));
        let request: serde_json::Value = serde_json::from_slice(&request).unwrap();
        assert_eq!(request["packages"], sent, "{packages}");
        fs::remove_file(tools.join("bin/request.json")).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn stateless_bytecode_replaces_esm_only_on_supported_native_targets() {
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    app.write("app.ts", "export {countLetters} from 'lookup'");
    let tools = install_driver(&app);
    use sha2::{Digest, Sha256};
    let mut profiled = b"XSC1IBC0\x02\x00ok".to_vec();
    profiled.extend(Sha256::digest(&profiled));
    let hex = profiled
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    fs::write(
        tools.join("bin/exact-ts-build"),
        format!(
            r#"#!/bin/sh
case "$(cat)" in
  *'"stateless_native":true'*) echo '{{"Ok":[null,"{{}}","{hex}"]}}' ;;
  *) echo '{{"Err":{{"code":"contract-ts-admission","message":"[<dynamic>]"}}}}' ;;
esac
"#
        ),
    )
    .unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .arg("build")
            .args(PLAIN)
            .args(args)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap()
    };

    for target in ["ios", "android", "macos", "linux", "windows"] {
        let stale = app.write(BUNDLE, "stale");
        assert!(diagnostics(&run(&["--target", target]), 0).is_empty());
        assert!(!stale.exists(), "{target}");
        assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), profiled);
    }
    let previous = app.write(BUNDLE, "previous");
    for args in [
        &[][..],
        &["--target", "web"],
        &["--target", "tvos"],
        &["--target", "ios", "--map"],
    ] {
        let errors = diagnostics(&run(args), 1);
        assert_eq!(errors[0]["id"], "contract-ts-admission", "{args:?}");
        assert_eq!(fs::read(&previous).unwrap(), b"previous");
    }
    let driver = tools.join("bin/exact-ts-build");
    let respond = |parts: &str| {
        fs::write(
            &driver,
            format!("#!/bin/sh\ncat >/dev/null\necho '{{\"Ok\":{parts}}}'\n"),
        )
        .unwrap();
    };
    respond(r#"["","{}","4942433002006f6b"]"#);
    for target in ["web", "ios"] {
        app.write(BUNDLE, "previous");
        assert!(diagnostics(&run(&["--target", target]), 0).is_empty());
        assert_eq!(fs::read(&previous).unwrap(), b"");
    }
    app.write(BUNDLE, "previous");
    let corrupt = format!(r#"[null,"{{}}","{hex}00"]"#);
    for malformed in [
        &corrupt,
        r#"[null,"{}","4942433002006f6b"]"#,
        r#"[null,"{}","585343314942433002006f6b"]"#,
        r#"["","{}","585343314942433002006f6b"]"#,
    ] {
        respond(malformed);
        let errors = diagnostics(&run(&["--target", "ios"]), 1);
        assert_eq!(errors[0]["id"], "contract-ts-driver");
        assert_eq!(fs::read(&previous).unwrap(), b"previous");
        assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), b"IBC0\x02\x00ok");
    }
}

#[cfg(unix)]
#[test]
fn the_driver_learns_that_the_sources_share_an_actor() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"component App:
  resource answer = countLetters("abc") as shape number
  view:
    text `${answer}`
"#,
    );
    app.write("app.ts", "export {countLetters} from 'lookup'");
    let tools = install_driver(&app);
    fs::write(
        tools.join("bin/exact-ts-build"),
        r#"#!/bin/sh
case "$(cat)" in
  *'"actor":true'*'"actor_native":true'*'"stateless_native":false'*) why=confined ;;
  *'"actor":true'*'"actor_native":false'*'"stateless_native":false'*) why=actor ;;
  *'"actor":false'*'"actor_native":false'*) why=shared ;;
  *) why=unknown ;;
esac
echo '{"Err":{"code":"contract-ts-admission","message":"'$why'"}}'
"#,
    )
    .unwrap();
    let manifest = |actor: &str| {
        app.write(
            "app.json",
            &format!(r#"{{"app":{{"id":"example.words","name":"Words"}}{actor}}}"#),
        );
    };
    let actor = r#","dataActor":{"scope":"session-reset","sources":["countLetters"]}"#;
    let build = |map: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["build", "app.contract", "--json", "-o", "out.plan"])
            .args(["--target", "ios"])
            .args(map)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap()
    };
    manifest(actor);
    let errors = diagnostics(&build(&[]), 1);
    assert_eq!(errors[0]["message"], "confined", "{errors:?}");
    assert!(!app.0.join("app.ibc").exists());
    let run = |flags: &[&str]| build(&[&["--dev"][..], flags].concat());
    for (field, plain, mapped) in [(actor, "confined", "actor"), ("", "shared", "shared")] {
        manifest(field);
        for (map, expected) in [(&[][..], plain), (&["--map"], mapped)] {
            let errors = diagnostics(&run(map), 1);
            assert_eq!(errors[0]["message"], expected, "{errors:?}");
        }
    }

    use sha2::{Digest, Sha256};
    let mut bytes = b"XAC1IBC0\x02\x00ok".to_vec();
    bytes.extend(Sha256::digest(&bytes));
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let respond = |esm: &str, bytes: &str| {
        fs::write(
            tools.join("bin/exact-ts-build"),
            format!(
                r#"#!/bin/sh
cat >/dev/null
echo '{{"Ok":[{esm},"{{}}","{bytes}"]}}'
"#
            ),
        )
        .unwrap();
    };
    respond("null", &hex);
    assert_eq!(diagnostics(&run(&[]), 1)[0]["id"], "contract-ts-driver");
    manifest(actor);
    assert_eq!(
        diagnostics(&run(&["--map"]), 1)[0]["id"],
        "contract-ts-driver"
    );
    let stale = app.write(BUNDLE, "previous");
    assert!(diagnostics(&run(&[]), 0).is_empty());
    assert!(!stale.exists());
    assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), bytes);
    for (esm, bytes) in [(r#""""#, hex.clone()), ("null", format!("{hex}00"))] {
        respond(esm, &bytes);
        assert_eq!(diagnostics(&run(&[]), 1)[0]["id"], "contract-ts-driver");
    }
}

#[test]
fn a_release_refuses_cleartext_actor_sockets_before_calling_the_driver() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  resource a = count() as shape number\n  view:\n    text `${a}`\n",
    );
    app.write("app.json", r#"{"app":{"id":"example.words","name":"Words"},"dataActor":{"scope":"session-reset","sources":["count"]}}"#);
    app.write(
        "app.ts",
        r#"export const grants = "net.websocket ws://a.example.test"
export function count() { return new WebSocket("ws://a.example.test").readyState }"#,
    );
    for (target, flags, refused) in [
        ("macos", &[][..], true),
        ("android", &[], true),
        // A development APK may open `ws://`. Without a driver, this build stops after the rule.
        ("android", &["--dev"], false),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["build", "app.contract", "--json", "-o", "out.plan"])
            .args(["--target", target])
            .args(flags)
            .env("EXACT_TS_TOOLS_DIR", &app.0)
            .current_dir(&app.0)
            .output()
            .unwrap();
        let errors = diagnostics(&output, 1);
        assert_eq!(
            errors[0]["message"].as_str().unwrap().contains("wss://"),
            refused,
            "{target} {flags:?}: {errors:?}"
        );
        assert!(!app.0.join("app.ibc").exists());
    }
}

/// Development and release builds for Linux publish the confined bytecode of `dataActor`, and send
/// the names that its secrets may not take.
#[cfg(unix)]
#[test]
fn a_linux_build_confines_the_actor_and_reserves_its_secret_names() {
    use sha2::{Digest, Sha256};
    let app = App::new();
    app.write(
        "app.contract",
        r#"component App:
  resource answer = countLetters("abc") as shape number
  view:
    text `${answer}`
"#,
    );
    app.write("app.ts", "export {countLetters} from 'lookup'");
    app.write(
        "app.json",
        r#"{"app":{"id":"example.words","name":"Words"},"dataActor":{"scope":"session-reset","sources":["countLetters"]}}"#,
    );
    let tools = install_driver(&app);
    let mut bytes = b"XAC1IBC0\x02\x00ok".to_vec();
    bytes.extend(Sha256::digest(&bytes));
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    fs::write(
        tools.join("bin/exact-ts-build"),
        format!(
            r#"#!/bin/sh
case "$(cat)" in
  *'"actor":true,"actor_native":true'*'"reserved":{{"auth":null,"headers":[]}}'*)
    echo '{{"Ok":[null,"{{}}","{hex}"]}}' ;;
  *) echo '{{"Err":{{"code":"contract-ts-admission","message":"not confined"}}}}' ;;
esac
"#
        ),
    )
    .unwrap();
    for flags in [&["--dev"][..], &[]] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["build", "app.contract", "--json", "-o", "out.plan"])
            .args(["--target", "linux"])
            .args(flags)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap();
        assert!(diagnostics(&output, 0).is_empty());
        assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), bytes);
        fs::remove_file(app.0.join("app.ibc")).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn stateless_fetch_grant_warns_on_check_and_build() {
    let app = App::new();
    let tools = install_driver(&app);
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    app.write(
        "app.ts",
        r#"// net.fetch in a comment is not a grant.
export const grants = "clock\nnet.fetch https://api.example.test";
export function countLetters(text: string) { return text.length; }
"#,
    );
    for verb in ["check", "build"] {
        let run = |json: bool| {
            let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_contract"));
            cmd.args([verb, "app.contract"]).current_dir(&app.0);
            if verb == "build" {
                cmd.args(["--target", "ios", "-o", "out.plan"])
                    .env("EXACT_TS_TOOLS_DIR", &tools);
            }
            if json {
                cmd.arg("--json");
            }
            let output = cmd.output().unwrap();
            assert!(output.status.success(), "{output:?}");
            output
        };
        let output = run(true);
        assert!(output.stderr.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let warnings = report
            .get("diagnostics")
            .unwrap_or(&report)
            .as_array()
            .unwrap();
        assert_eq!(warnings.len(), 1, "{verb}: {report}");
        let w = &warnings[0];
        assert_eq!(w["id"], "grant-stateless-fetch");
        assert_eq!(w["severity"], "warning");
        assert!(w["file"].as_str().unwrap().ends_with("app.ts"));
        assert_eq!(w["line"], 2);
        let message = w["message"].as_str().unwrap();
        for phrase in ["net.fetch", "no effect", "stateless", "declare", "source"] {
            assert!(message.contains(phrase), "{message}");
        }
        let human = String::from_utf8(run(false).stderr).unwrap();
        assert_eq!(human.matches(message).count(), 1, "{human}");
    }
    assert!(app.0.join("app.ibc").is_file());
}

#[cfg(unix)]
#[test]
fn typescript_driver_publishes_and_rolls_back_app_ibc_atomically() {
    let app = App::new();
    app.write(
        "app.contract",
        include_str!("../../../../apps/web-fixture/data/app.contract"),
    );
    app.write(
        "app.ts",
        "export function countLetters(text: string): number { return text.length; }\n",
    );
    let tools = install_driver(&app);
    let driver = tools.join("bin/exact-ts-build");

    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .arg("build")
            .args(args)
            .env("EXACT_TS_TOOLS_DIR", &tools)
            .current_dir(&app.0)
            .output()
            .unwrap()
    };

    // older drivers can build without a map but must not silently omit one.
    assert!(diagnostics(&run(PLAIN), 0).is_empty());
    let missing = diagnostics(&run(BUILD), 1);
    assert_eq!(missing[0]["id"], "contract-ts-driver");
    assert!(missing[0]["message"]
        .as_str()
        .unwrap()
        .contains("source map"));
    assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), b"IBC0\x02\x00ok");

    use sha2::{Digest, Sha256};
    let bundle = "export { countLetters };\n";
    let map = r#"{"version":3,"sources":["app.ts"],"names":[],"mappings":"AAAA"}"#;
    let respond = |payload: &str, expected_map: &str| {
        let manifest = serde_json::json!({
            "bundle_sha256": format!("{:x}", Sha256::digest(bundle)),
            "bytecode_sha256": format!("{:x}", Sha256::digest(b"IBC0\x02\x00no")),
            "source_map_sha256": format!("{:x}", Sha256::digest(expected_map)),
        });
        let result = serde_json::json!({"Ok": [
            bundle, manifest.to_string(), "4942433002006e6f", payload
        ]});
        fs::write(
            &driver,
            format!("#!/bin/sh\ncat >/dev/null\nprintf '%s' '{result}'\n"),
        )
        .unwrap();
    };
    let embedded = map.replace(
        "\"sources\":",
        "\"sourcesContent\":[\"private\"],\"sources\":",
    );
    app.write(TS_MAP, "previous");
    for (payload, expected) in [
        ("not-a-map", "not-a-map"),
        (map, "different"),
        (&embedded, &embedded),
    ] {
        respond(payload, expected);
        let bad = diagnostics(&run(BUILD), 1);
        assert_eq!(bad[0]["id"], "contract-ts-driver");
        assert_eq!(fs::read(app.0.join(TS_MAP)).unwrap(), b"previous");
        assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), b"IBC0\x02\x00ok");
    }
    fs::remove_file(app.0.join(TS_MAP)).unwrap();
    respond(map, map);
    for name in [MAP, TS_MAP] {
        let map = app.0.join(name);
        fs::create_dir(&map).unwrap();
        let refused = diagnostics(&run(BUILD), 1);
        assert_eq!(refused[0]["id"], "contract-output-write");
        assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), b"IBC0\x02\x00ok");
        fs::remove_dir(&map).unwrap();
    }

    // Seed: a stale cached ts-tools driver emitting IBC v1 is refused before publication.
    fs::write(
        &driver,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"Ok\":[\"export { countLetters };\\\\n\",\"{}\",\"4942433001006f6b\"]}'\n",
    )
    .unwrap();
    let stale = diagnostics(&run(BUILD), 1);
    assert_eq!(stale[0]["id"], "contract-ts-driver");
    let msg = stale[0]["message"].as_str().unwrap_or("");
    assert!(
        msg.contains("IBC v1")
            && msg.contains("IBC v2")
            && msg.contains("EXACT_TS_TOOLS_DIR")
            && msg.contains("bin/exact-ts-build"),
        "{msg}"
    );
    assert_eq!(fs::read(app.0.join("app.ibc")).unwrap(), b"IBC0\x02\x00ok");
}

#[test]
fn barcode_scanner_needs_a_host_its_grant_and_known_formats() {
    let app = App::new();
    let manifest = |rest: &str| {
        app.write(
            "app.json",
            &format!(r#"{{"app":{{"id":"example.scan","name":"Scan"}}{rest}}}"#),
        );
    };
    let source = r#"use barcode-scanner, DetectedBarcode, ScannerRefusal from "@exact/barcode-scanner"
component App:
  state status = ""
  action found(code: DetectedBarcode):
    status = `${code.format} ${code.rawValue} ${code.boundingBox.x} ${code.cornerPoints.length}`
  action refuse(refusal: ScannerRefusal):
    status = refusal.message
  view:
    column:
      barcode-scanner formats=["qr_code"] torch=true detect=found unavailable=refuse height=120
      text status
"#;
    let build = || {
        app.run(&[
            "app.contract",
            "--target",
            "ios",
            "--json",
            "-o",
            "out.plan",
        ])
    };
    let package = r#","packages":["@exact/barcode-scanner"]"#;
    let grant = r#","grants":["media.camera"]"#;
    app.write("app.contract", source);
    manifest(&format!("{package}{grant}"));
    let errors = contract::preflight(&app.0, Some("android")).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, "manifest-android-permission-missing");
    let purpose = r#","permissions":{"android.permission.CAMERA":"Scan a ticket."}"#;
    manifest(&format!("{package}{grant}{purpose}"));
    contract::preflight(&app.0, Some("android")).unwrap();
    diagnostics(&build(), 0);
    let file = app.0.join("out.plan");
    let mut plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        contract::reached_module_slices(&plan),
        [("@exact/barcode-scanner".into(), "core".into())]
    );
    for target in ["ios", "macos", "android", "web"] {
        contract::check_plan_target(&plan, target, None, &file).unwrap();
        contract::preflight(&app.0, Some(target)).unwrap();
    }
    for target in ["linux", "windows", "tvos"] {
        let errors = contract::preflight(&app.0, Some(target)).unwrap_err();
        assert_eq!(errors.len(), 1, "{target}: {errors:?}");
        assert_eq!(errors[0].code, "contract-module-target-unsupported");
        assert!(
            errors[0].remedy.contains("barcode-scanner") && errors[0].remedy.contains("text field"),
            "{errors:?}"
        );
        assert_eq!(
            contract::check_plan_target(&plan, target, None, &file).unwrap_err()[0].id,
            "contract-module-target-unsupported"
        );
    }
    plan.views[0].extension = plan.views[0].tag;
    assert!(contract::check_plan_target(&plan, "ios", None, &file).is_err());

    app.write("app.contract", &source.replace("qr_code", "qrcode"));
    let refused = build();
    assert!(
        !refused.status.success() && String::from_utf8_lossy(&refused.stdout).contains("code_128"),
        "{refused:?}"
    );
    app.write(
        "app.contract",
        &source.replace("torch=true", r#"facing="left""#),
    );
    let refused = build();
    assert!(
        !refused.status.success()
            && String::from_utf8_lossy(&refused.stdout).contains("environment"),
        "{refused:?}"
    );
    app.write("app.contract", source);
    manifest(&format!("{package}{purpose}"));
    let errors = contract::preflight(&app.0, Some("ios")).unwrap_err();
    assert!(
        errors.iter().any(|e| e.remedy.contains("media.camera")),
        "{errors:?}"
    );

    // The list of formats alone asks for no camera.
    let names = r#"use getSupportedFormats, BarcodeFormat from "@exact/barcode-scanner"
fn reads(formats: BarcodeFormat[], wanted: BarcodeFormat) -> bool = formats.some(f => f == wanted)
component App:
  resource formats = getSupportedFormats() as shape BarcodeFormat[]
  view:
    text (reads(formats, "qr_code") ? "QR codes" : "No QR codes")
"#;
    app.write("app.contract", names);
    diagnostics(&build(), 0);
    let plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        contract::reached_module_slices(&plan),
        [("@exact/barcode-scanner".into(), "formats".into())]
    );
    for target in ["ios", "macos", "android", "web"] {
        contract::preflight(&app.0, Some(target)).unwrap();
    }

    manifest("");
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"No camera\"\n",
    );
    diagnostics(&build(), 0);
    let plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert!(contract::reached_module_slices(&plan).is_empty());
}

#[test]
fn a_viewfinder_shares_the_camera_slice_and_framing_is_web_only() {
    let app = App::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"example.scan","name":"Scan"},"packages":["@exact/media"],"grants":["media.camera"],"permissions":{"android.permission.CAMERA":"Photograph a card."},"apple":{"permissions":{"NSCameraUsageDescription":"Photograph a card."}}}"#,
    );
    let source = r#"use Viewfinder as camera-view, takePhoto from "@exact/media"
component Scan:
  state why = ""
  state near = 1
  mutation shot as shape string
  action snap:
    send shot = takePhoto()
  action failed(reason: string):
    why = reason
  view:
    column:
      camera-view facingMode="environment" src=(why == "zoom" ? "" : "object-fit") object-fit="cover" zoom=near unavailable=failed width="100%" height=300 aria-label="Camera"
      button "Take photo" press=snap
      text why
"#;
    let file = app.0.join("out.plan");
    let build = |text: &str| {
        app.write("app.contract", text);
        app.run(&[
            "app.contract",
            "--target",
            "web",
            "--json",
            "-o",
            "out.plan",
        ])
    };
    diagnostics(&build(source), 0);
    let plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        contract::reached_module_slices(&plan),
        [("@exact/media".into(), "camera".into())]
    );
    contract::preflight(&app.0, Some("web")).unwrap();
    contract::check_plan_target(&plan, "web", None, &file).unwrap();
    let shared = source.replace(r#" object-fit="cover" zoom=near"#, "");
    let reporting = shared
        .replace("takePhoto from", "CameraReport, takePhoto from")
        .replace("  action snap:", "  action report(info: CameraReport):\n    why = info.settings.facingMode ?? \"unknown\"\n  action snap:")
        .replace("camera-view facingMode", "camera-view settingschange=report facingMode");
    diagnostics(&build(&reporting), 0);
    let report = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    contract::check_plan_target(&report, "android", None, &file).unwrap();
    contract::check_plan_target(&report, "ios", None, &file).unwrap();
    diagnostics(
        &build(&shared.replace(
            "camera-view facingMode",
            "camera-view frameRate=60 facingMode",
        )),
        0,
    );
    let mac = contract::preflight(&app.0, Some("macos")).unwrap_err();
    assert!(
        mac.iter().any(|e| e.remedy.contains("frameRate")),
        "{mac:?}"
    );
    let rated = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    for target in ["android", "web", "ios"] {
        contract::check_plan_target(&rated, target, None, &file).unwrap();
    }
    {
        let errors = contract::check_plan_target(&rated, "macos", None, &file).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("frameRate")),
            "{errors:?}"
        );
    }
    diagnostics(&build(&shared), 0);
    let plain = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    for target in ["macos", "linux", "windows", "tvos"] {
        let errors = contract::preflight(&app.0, Some(target)).unwrap_err();
        assert_eq!(errors.len(), 1, "{target}: {errors:?}");
        assert_eq!(errors[0].code, "contract-module-target-unsupported");
        assert!(
            errors[0].remedy.contains("Viewfinder") && errors[0].remedy.contains("web"),
            "{target}: {errors:?}"
        );
        assert!(contract::check_plan_target(&plain, target, None, &file).is_err());
    }
    for target in ["ios", "android"] {
        contract::preflight(&app.0, Some(target)).unwrap();
        contract::check_plan_target(&plain, target, None, &file).unwrap();
        let errors = contract::check_plan_target(&plan, target, None, &file).unwrap_err();
        for prop in ["zoom", "object-fit"] {
            assert!(
                errors.iter().any(|e| e.message.contains(prop)),
                "{errors:?}"
            );
        }
    }
    for (remove, named) in [
        (r#" object-fit="cover""#, "zoom"),
        (" zoom=near", "object-fit"),
    ] {
        for target in ["ios", "android"] {
            app.write("app.contract", &source.replace(remove, ""));
            let errors = contract::CompileSession::new()
                .check_target(
                    &app.0.join("app.contract"),
                    Some(target),
                    &mut Default::default(),
                )
                .err()
                .unwrap();
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains(named) && e.message.contains("web")),
                "{errors:?}"
            );
        }
    }

    for (from, to, named) in [
        (r#""environment""#, r#""back""#, "user"),
        (r#""cover""#, r#""fill""#, "contain"),
        ("unavailable=failed", "error=failed", "error"),
        ("facingMode=", "facing=", "facingMode"),
    ] {
        let refused = build(&source.replace(from, to));
        assert!(
            !refused.status.success() && String::from_utf8_lossy(&refused.stdout).contains(named),
            "{to}: {refused:?}"
        );
    }

    app.write(
        "app.contract",
        &shared.replace("takePhoto", "takeStillPhoto"),
    );
    contract::preflight(&app.0, Some("android")).unwrap();
    for target in ["ios", "web", "macos"] {
        let errors = contract::preflight(&app.0, Some(target)).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.remedy.contains("takeStillPhoto")
                    && error.remedy.contains("takePhoto")),
            "{target}: {errors:?}"
        );
    }

    let still = source
        .replace("Viewfinder as camera-view, ", "")
        .lines()
        .filter(|line| !line.contains("camera-view"))
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    diagnostics(&build(&still), 0);
    let plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert!(plan.views.is_empty());
    assert_eq!(
        contract::reached_module_slices(&plan),
        [("@exact/media".into(), "camera".into())]
    );
    for target in ["ios", "android"] {
        let errors = contract::check_plan_target(&plan, target, None, &file).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("Viewfinder")));
    }
    app.write(
        "app.contract",
        &still.replace("takePhoto", "takeStillPhoto"),
    );
    diagnostics(&app.run(PLAIN), 0);
    let plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    let errors = contract::check_plan_target(&plan, "ios", None, &file).unwrap_err();
    let standalone = exact_module_schema::local::standalone_ios_refusals(&plan).collect::<Vec<_>>();
    assert!(
        standalone.is_empty()
            && errors.iter().all(|e| !e.message.contains("Viewfinder"))
            && errors
                .iter()
                .any(|e| e.message.contains("Android") && e.message.contains("takePhoto")),
        "{standalone:?} {errors:?}"
    );
}

#[test]
fn browser_panel_selects_only_the_appkit_slice_and_checks_saved_plans() {
    let app = App::new();
    let source = r#"use Browser as browser-tab from "@exact/webview"
component App:
  view:
    browser-tab src="http://127.0.0.1:8080/" height=120
"#;
    app.write(
        "app.json",
        r#"{"app":{"id":"example.panel","name":"Panel"},"packages":["@exact/webview"]}"#,
    );
    app.write("app.contract", source);
    let build = |target| {
        app.run(&[
            "app.contract",
            "--target",
            target,
            "--json",
            "-o",
            "out.plan",
        ])
    };
    diagnostics(&build("macos"), 0);
    let file = app.0.join("out.plan");
    let mut plan = exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        contract::reached_module_slices(&plan),
        [("@exact/webview".into(), "browser".into())]
    );
    contract::check_plan_target(&plan, "macos", None, &file).unwrap();
    for target in ["android", "ios", "web", "linux", "windows", "tvos"] {
        let errors = contract::preflight(&app.0, Some(target)).unwrap_err();
        assert_eq!(errors.len(), 1, "{target}: {errors:?}");
        assert_eq!(errors[0].code, "contract-module-target-unsupported");
        assert!(errors[0].remedy.contains("Browser") && errors[0].remedy.contains("macOS"));
        assert_eq!(
            contract::check_plan_target(&plan, target, None, &file).unwrap_err()[0].id,
            "contract-module-target-unsupported"
        );
    }
    plan.views[0].extension = plan.views[0].tag;
    assert!(contract::check_plan_target(&plan, "macos", None, &file).is_err());
    app.write(
        "app.json",
        r#"{"app":{"id":"example.panel","name":"Empty"}}"#,
    );
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"No tabs\"\n",
    );
    diagnostics(&build("macos"), 0);
    assert!(contract::reached_module_slices(
        &exact_plan::Plan::decode(&fs::read(&file).unwrap()).unwrap()
    )
    .is_empty());
}
