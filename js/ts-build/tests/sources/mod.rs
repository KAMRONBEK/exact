//! Where an import is found: beside its file, in a package, or in a mounted folder.

use super::*;

#[test]
fn hoisted_local_imports_follow_runtime_edges_and_ignore_installed_namesakes() {
    use exact_js_ts_build::{build_with_hoisted_packages, watch_hoisted_inputs};
    use std::fs;
    let Some(_) = resolve_tools_or_skip("hoisted_local_imports") else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().canonicalize().unwrap();
    let app = workspace.join("app");
    let module = app.join("modules/one");
    let installed = workspace.join("node_modules/local");
    fs::create_dir_all(&module).unwrap();
    fs::create_dir_all(&installed).unwrap();
    fs::write(
        installed.join("one.ts"),
        "export function read(){throw new Error('wrong')}",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.count","name":"Count"},"packages":["local/one"]}"#,
    )
    .unwrap();
    let declaration = module.join("module.contract");
    fs::write(
        &declaration,
        "type Code = { value: string }
module:
  async import(label: string) -> string
  async read(value: string) -> number
  async default() -> string
",
    )
    .unwrap();
    fs::write(
        app.join("helper.ts"),
        r#"
import {read, import as importWord, type Code} from "local/one";
export type Shared = Code;
export async function forwarded(label:string) {
  const value = await importWord({label});
  return read({value});
}
"#,
    )
    .unwrap();
    with_source(
        &app,
        r#"
import type { Shared } from "./helper";
export function countLetters(text:string) {
  const local: Shared = {value:text};
  return local.value.length;
}
"#,
        |req| {
            let bundle = build_with_hoisted_packages(&req).unwrap();
            assert_eq!(bundle.manifest.exports, ["countLetters"]);
            assert!(bundle
                .manifest
                .modules
                .iter()
                .all(|m| !m.path.contains("local/")));
            let inputs = watch_hoisted_inputs(&app, "app.ts");
            assert!(inputs.contains(&declaration));
            assert!(!inputs.contains(&installed.join("one.ts")));
        },
    );
    with_source(
        &app,
        r#"
import { forwarded } from "./helper";
export async function countLetters(text:string) {
  const top = Math.round(text.length);
  return top > 0 ? top : forwarded(text);
}
"#,
        |req| {
            let bundle = build_with_hoisted_packages(&req).unwrap();
            assert!(bundle
                .manifest
                .exports
                .iter()
                .any(|n| n == "__exactLocalPump"));
            assert!(bundle.bundle_mjs.contains("local/one#import"));
            assert!(bundle.bundle_mjs.contains("local/one#read"));
            assert!(!bundle.bundle_mjs.contains("local/one#default"));
            exact_js_ts_build::compile_to_ibc(&bundle).unwrap();
            let source = fs::read_to_string(&declaration).unwrap();
            fs::write(&declaration, source.replace("async read(", "read read(")).unwrap();
            let error = build_with_hoisted_packages(&req)
                .err()
                .expect("Contract-only read");
            assert!(error.message.contains("read"), "{error}");
            fs::remove_file(&declaration).unwrap();
            assert!(build_with_hoisted_packages(&req).is_err());
        },
    );
}

#[test]
fn kv_storage_example_app_ts_builds_and_compiles_to_confined_ibc() {
    use exact_js_ts_build::build_with_hoisted_packages;
    use std::fs;
    if resolve_tools_or_skip("kv_storage_example_app_ts").is_none() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().canonicalize().unwrap();
    let module_dir = app.join("modules/kv-storage");
    fs::create_dir_all(&module_dir).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.kv","name":"Kv"},"packages":["local/kv-storage"],"grants":["storage.files"]}"#,
    )
    .unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/schema/src/local/install/kv-storage");
    fs::copy(
        example.join("module.contract"),
        module_dir.join("module.contract"),
    )
    .unwrap();
    fs::copy(example.join("app.ts"), app.join("app.ts")).unwrap();
    let contract_path = app.join("app.contract");
    fs::copy(example.join("app.contract"), &contract_path).unwrap();
    let (dts, expected) = compile_contract_seam(&contract_path);
    let req = BuildRequest {
        app_dir: &app,
        entry_file: "app.ts",
        contract_dts: &dts,
        expected_sources: &expected,
        dep_root: None,
        grants: GrantedCapabilities::default(),
        mode: BuildMode::Release,
    };
    let bundle = build_with_hoisted_packages(&req).unwrap();
    assert!(bundle
        .manifest
        .exports
        .iter()
        .any(|n| n == "__exactLocalPump"));
    assert!(bundle.bundle_mjs.contains("local/kv-storage#getItem"));
    assert!(bundle.bundle_mjs.contains("local/kv-storage#setItem"));
    assert!(bundle.bundle_mjs.contains("local/kv-storage#removeItem"));
    assert!(bundle.bundle_mjs.contains("local/kv-storage#listKeys"));
    assert!(!bundle.bundle_mjs.contains("globalThis"));
    exact_js_ts_build::compile_to_ibc(&bundle).unwrap();
}

#[test]
fn standard_package_imports_are_typed_and_leave_types_out_of_the_bundle() {
    use exact_js_ts_build::build_with_hoisted_packages;
    use std::fs;
    if resolve_tools_or_skip("standard_package_imports").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // The toolchain's declaration wins over an installed copy.
    let installed = dir.path().join("node_modules/@exact/location");
    fs::create_dir_all(&installed).unwrap();
    fs::write(
        installed.join("index.ts"),
        "export function getCurrentPosition(){throw new Error('wrong')}",
    )
    .unwrap();
    let source = |body: &str| {
        format!(
            r#"
import {{ getCurrentPosition, type GeolocationResult }} from "@exact/location";
export async function countLetters(text: string): Promise<number> {{
  {body}
}}
"#
        )
    };
    let call = "const p: GeolocationResult = await getCurrentPosition();
  return p.status === \"located\" && p.coords ? p.coords.latitude : text.length;";
    with_source(dir.path(), &source(call), |req| {
        let bundle = build_with_hoisted_packages(&req).unwrap();
        assert!(bundle
            .bundle_mjs
            .contains("@exact/location#getCurrentPosition"));
        assert!(!bundle.bundle_mjs.contains("geolocationPermission"));
        exact_js_ts_build::compile_to_ibc(&bundle).unwrap();
    });
    let types = "const p: GeolocationResult | null = null; return p ? 1 : text.length;";
    with_source(dir.path(), &source(types), |req| {
        let bundle = build_with_hoisted_packages(&req).unwrap();
        assert_eq!(bundle.manifest.exports, ["countLetters"]);
    });
    let wrong = "return (await getCurrentPosition()).status === \"nearby\" ? 1 : text.length;";
    with_source(dir.path(), &source(wrong), |req| {
        let error = build_with_hoisted_packages(&req).unwrap_err().to_string();
        assert!(error.contains("TS2367"), "{error}");
    });
    // Only a Contract call can pass these options.
    let tap = r#"import { scheduleLocal } from "@exact/notifications";
export async function countLetters(text: string): Promise<number> {
  await scheduleLocal({ id: text, title: text, tapUrl: "/" });
  return text.length;
}
"#;
    for option in [
        "tapUrl: \"/\"",
        "at: 0",
        "daily: \"08:30\"",
        r#"actions: [{ action: "reply", title: "Reply", placeholder: "Where?", textInputButtonTitle: "Send" }]"#,
    ] {
        with_source(dir.path(), &tap.replace("tapUrl: \"/\"", option), |req| {
            let error = build_with_hoisted_packages(&req).unwrap_err().to_string();
            assert!(error.contains("TS2353"), "{error}");
        });
    }
    let copy = r#"import { writeHtml } from "@exact/clipboard";
export async function countLetters(text: string): Promise<number> {
  await writeHtml({ html: text, text, OPTION });
  return text.length;
}
"#;
    for option in ["sensitive: true", "expiresIn: 60000", "localOnly: true"] {
        with_source(dir.path(), &copy.replace("OPTION", option), |req| {
            let error = build_with_hoisted_packages(&req).unwrap_err().to_string();
            assert!(error.contains("TS2353"), "{error}");
        });
    }
    with_source(dir.path(), &copy.replace(", OPTION", ""), |req| {
        build_with_hoisted_packages(&req).unwrap();
    });
    with_source(dir.path(), &tap.replace(", tapUrl: \"/\"", ""), |req| {
        let bundle = build_with_hoisted_packages(&req).unwrap();
        assert!(bundle.bundle_mjs.contains("tapUrl"));
    });
}

/// A `typescript.sources` mount whose target is missing still names where the target will
/// appear, and `app.json` is watched, so creating or retargeting the mount rebuilds.
#[test]
fn watch_follows_a_missing_and_retargeted_source_mount() {
    use exact_js_ts_build::{build_with_hoisted_packages, watch_hoisted_inputs};
    use std::fs;
    let Some(_) = resolve_tools_or_skip("source_mount_watch") else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().canonicalize().unwrap();
    let app = workspace.join("app");
    let shared = workspace.join("shared");
    let other = workspace.join("other");
    fs::create_dir_all(&app).unwrap();
    let mount = |target: &str| {
        let json = format!(
            r#"{{"app":{{"id":"example.count","name":"Count"}},"typescript":{{"sources":{{"core":"{target}"}}}}}}"#
        );
        fs::write(app.join("app.json"), json).unwrap();
    };
    let value = |dir: &Path, word: &str| {
        fs::create_dir_all(dir).unwrap();
        let text = format!("export const word = \"{word}\";\n");
        fs::write(dir.join("value.ts"), text).unwrap();
    };
    mount("../shared");
    with_source(
        &app,
        r#"
import { word } from "./core/value";
export function countLetters(text: string) { return text.length + word.length }
"#,
        |req| {
            assert!(build_with_hoisted_packages(&req).is_err());
            let inputs = watch_hoisted_inputs(&app, "app.ts");
            assert!(inputs.contains(&app.join("app.json")));
            assert!(inputs.contains(&shared.join("value.ts")));

            value(&shared, "shared-word");
            let bundle = build_with_hoisted_packages(&req).unwrap();
            assert!(bundle.bundle_mjs.contains("shared-word"));

            value(&other, "other-word");
            mount("../other");
            let inputs = watch_hoisted_inputs(&app, "app.ts");
            assert!(inputs.contains(&other.join("value.ts")));
            assert!(!inputs.contains(&shared.join("value.ts")));
            let bundle = build_with_hoisted_packages(&req).unwrap();
            assert!(bundle.bundle_mjs.contains("other-word"));
        },
    );
}

#[test]
fn mounted_source_errors_name_the_authored_file() {
    let Some(tools) = resolve_tools_or_skip("mounted_source_errors") else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().canonicalize().unwrap();
    let app = workspace.join("app");
    let shared = workspace.join("shared");
    std::fs::create_dir(&app).unwrap();
    std::fs::create_dir(&shared).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"core":"../shared"}}}"#,
    )
    .unwrap();
    let file = shared.join("value.ts");
    with_source(
        &app,
        concat!(
            "import { value } from './core/value';\n",
            "export function countLetters(text: string) { return text.length + value; }\n",
        ),
        |req| {
            for (value, code) in [
                ("'bad'", "contract-ts-typecheck"),
                ("window.innerWidth", "contract-ts-admission"),
            ] {
                std::fs::write(&file, format!("export const value: number = {value};")).unwrap();
                let err = build(&tools, &req).unwrap_err();
                assert_eq!(err.code(), code);
                assert_eq!(err.location.unwrap().file, file);
                assert!(err.message.contains(file.to_str().unwrap()));
            }
        },
    );
}

#[test]
fn driver_and_web_sources_resolve_workspace_packages() {
    use std::fs;

    let Some(tools) = resolve_tools_or_skip("driver_and_web_sources_resolve_workspace_packages")
    else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let workspace = dir.as_path();
    let app = workspace.join("apps/demo");
    for (root, name, word) in [
        (workspace, "shared-word", "workspace-word"),
        (workspace, "suffix", "workspace-suffix"),
        (app.as_path(), "suffix", "app-suffix"),
    ] {
        let package = root.join("node_modules").join(name);
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join("index.ts"),
            format!("export const word = '{word}';\n"),
        )
        .unwrap();
    }
    with_source(
        &app,
        r#"
import { word } from "shared-word";
import { word as suffix } from "suffix";
export function countLetters(text: string) { return text.length + word.length + suffix.length }
"#,
        |req| {
            for (root, expected) in [(None, "app-suffix"), (Some(workspace), "workspace-suffix")] {
                let [module, ..] =
                    run_release_driver(&app, req.contract_dts, req.expected_sources, root);
                assert!(module.contains("workspace-word"), "{module}");
                assert!(module.contains(expected), "{module}");
            }

            let mut observed = std::collections::BTreeSet::new();
            let files = exact_js_ts_build::bundle_app_sources(
                &tools,
                &app,
                "org.exact.fixture",
                &Default::default(),
                &Default::default(),
                req.contract_dts,
                req.expected_sources,
                &[],
                &[],
                false,
                None,
                None,
                None,
                |path| {
                    observed.insert(path.to_owned());
                },
            )
            .unwrap();
            let index = std::str::from_utf8(&files["index.mjs"]).unwrap();
            assert!(
                index.contains("workspace-word") && index.contains("app-suffix"),
                "{index}"
            );
            assert!(observed.contains(&workspace.join("node_modules/shared-word/index.ts")));
            assert!(observed.contains(&app.join("node_modules/shared-word")));

            // An explicit root selects the workspace suffix even when the app has a copy.
            let suffix = "node_modules/suffix/index.ts";
            for root in [workspace, app.as_path()] {
                fs::write(root.join(suffix), "export const word: string = 42;").unwrap();
            }
            let explicit = BuildRequest {
                dep_root: Some(workspace),
                ..req
            };
            let err = exact_js_ts_build::bundle_local_esm(&tools, &explicit, &[], None, None)
                .unwrap_err();
            assert_eq!(err.code(), "contract-ts-typecheck", "{err}");
            assert_eq!(err.location.unwrap().file, workspace.join(suffix));
        },
    );
}

#[test]
fn a_swapped_id_is_refused_and_ids_add_nothing_to_the_bundle() {
    use exact_js_ts_build::build_with_hoisted_packages;
    use std::fs;
    if resolve_tools_or_skip("swapped_ids").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap();
    let module = app.join("modules/cards");
    fs::create_dir_all(&module).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.cards","name":"Cards"},"packages":["local/cards"]}"#,
    )
    .unwrap();
    let declare = |card: &str, deck: &str| {
        let source = format!(
            "type Moved = {{ card: {card}, deck: {deck}, rest: {card}[], last: {card}? }}
module:
  async move(card: {card}, destination: {deck}) -> Moved
"
        );
        fs::write(module.join("module.contract"), source).unwrap();
    };
    let build = |types: &str, card: &str, deck: &str, again: &str| {
        let source = format!(
            r#"
import {{ move{types} }} from "local/cards";
export async function countLetters(text: string): Promise<number> {{
  const moved = await move({{ card: text{card}, destination: "d1"{deck} }});
  const back = await move({again});
  return back.rest.length + (moved.last ?? moved.card).length;
}}
"#
        );
        let mut result = None;
        with_source(&app, &source, |req| {
            result = Some(build_with_hoisted_packages(&req).map(|bundle| bundle.bundle_mjs));
        });
        result.unwrap()
    };
    let again = "{ card: moved.rest[0], destination: moved.deck }";
    declare("string", "string");
    let plain = build("", "", "", again).unwrap();
    declare("Id<Card>", "Id<Deck>");
    let types = ", type ExactId_Card, type ExactId_Deck";
    let (card, deck) = (" as ExactId_Card", " as ExactId_Deck");
    assert_eq!(build(types, card, deck, again).unwrap(), plain);
    let swapped = "{ card: moved.deck, destination: moved.card }";
    for (deck, again) in [(deck, swapped), ("", again)] {
        let error = build(types, card, deck, again).unwrap_err();
        assert!(error.message.contains("ExactId_Deck"), "{error}");
    }
}

#[test]
fn web_uploads_follow_runtime_http_imports() {
    let Some(tools) = resolve_tools_or_skip("web_uploads") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let (types, sources) = compile_contract_seam(&corpus_dir("web-fixture").join("app.contract"));
    let bundle = |id: &str, import: &str, grants: &str| {
        let code = format!(
            "{import}\nexport const grants = {grants:?}\nexport function countLetters(text: string) {{ return text.length }}"
        );
        std::fs::write(app.path().join("app.ts"), code).unwrap();
        exact_js_ts_build::bundle_app_sources(
            &tools,
            app.path(),
            id,
            &Default::default(),
            &Default::default(),
            &types,
            &sources,
            &[],
            &[],
            false,
            None,
            None,
            None,
            |_| {},
        )
    };
    let wildcard = "net.fetch https://*.example.com";
    let plain = bundle("", "", wildcard).unwrap();
    for file in plain.values() {
        let text = std::str::from_utf8(file).unwrap();
        for marker in ["exactBodyFrom", "indexedDB", "net.fetch", "exact:app-files"] {
            assert!(!text.contains(marker), "{text}");
        }
    }
    let http = "import { fetch } from 'exact:http'";
    let error = bundle("", http, "").unwrap_err().to_string();
    assert!(
        error.contains("app.id") && error.contains("exact:http"),
        "{error}"
    );
    for grant in [wildcard, "net.fetch https:"] {
        let error = bundle("org.exact.test", http, grant)
            .unwrap_err()
            .to_string();
        assert!(error.contains("exact HTTP origin"), "{error}");
    }
    // Beside the file store, the sender is the one function that calls the browser's `fetch`.
    let functions = |import: &str, used: &str| {
        let code = format!("{import}\nObject.assign(globalThis, {{ used: [{used}] }});");
        let files = bundle("org.exact.test", &code, "net.fetch self").unwrap();
        let text = std::str::from_utf8(&files["index.mjs"]).unwrap();
        text.matches("async function").count()
    };
    let store = functions("", "import.meta.storage");
    assert_eq!(functions(http, "import.meta.storage, fetch"), store + 1);
    // Only an app that reads the progress gets the sender that counts bytes.
    let counts = |import: &str| {
        let code = format!("{import}\nObject.assign(globalThis, {{ used: [http] }});");
        let files = bundle("org.exact.test", &code, "net.fetch self").unwrap();
        String::from_utf8_lossy(&files["index.mjs"]).contains("XMLHttpRequest")
    };
    assert!(counts(
        "import { fetch as http, uploadProgress } from 'exact:http'"
    ));
    assert!(counts("import * as http from 'exact:http'"));
    let send = "import { fetch as http } from 'exact:http'";
    for typed in [
        send,
        "import { fetch as http, type uploadProgress } from 'exact:http'",
        &format!("{send}; export {{ fetch, type uploadProgress }} from 'exact:http'"),
        &format!("{send}; export type * from 'exact:http'"),
    ] {
        assert!(!counts(typed), "{typed}");
    }
    let typed = "import type { fetch } from 'exact:http'";
    assert_eq!(bundle("", typed, wildcard).unwrap(), plain);
}

#[test]
fn a_page_without_a_session_actor_refuses_the_convex_package() {
    let Some(tools) = resolve_tools_or_skip("convex_page") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(app.path().join("node_modules/convex")).unwrap();
    let code = "import { convex } from '@exact/convex'\nexport const { connection } = convex('https://a.example.test')";
    std::fs::write(app.path().join("app.ts"), code).unwrap();
    for factory in [None, Some(exact_js_ts_build::Factory::Login)] {
        let error = exact_js_ts_build::bundle_app_sources(
            &tools,
            app.path(),
            "org.exact.test",
            &Default::default(),
            &Default::default(),
            "",
            &[],
            &[],
            &[],
            false,
            factory,
            None,
            None,
            |_| {},
        )
        .unwrap_err();
        assert!(error.to_string().contains("`dataActor`"), "{error}");
    }
}

#[test]
fn a_rust_module_answers_the_sources_that_app_ts_leaves_out() {
    let Some(tools) = resolve_tools_or_skip("rust_module") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let (types, sources) = compile_contract_seam(&corpus_dir("web-fixture").join("app.contract"));
    let mut asked = Vec::new();
    let mut bundle = |code: &str, account: bool| {
        std::fs::write(app.path().join("app.ts"), code).unwrap();
        exact_js_ts_build::bundle_app_sources(
            &tools,
            app.path(),
            "org.exact.test",
            &Default::default(),
            &Default::default(),
            &types,
            &sources,
            &[],
            &[],
            false,
            account.then_some(exact_js_ts_build::Factory::Login),
            Some(&mut |names: &[String]| {
                asked.push(names.to_vec());
                Ok(exact_js_ts_build::RustModule {
                    types: serde_json::json!({"countLetters": [[2], 0]}),
                    wasm: b"module".to_vec(),
                    digest: "digest".into(),
                })
            }),
            None,
            |_| {},
        )
    };
    let exported = "export function countLetters(text: string) { return text.length }";
    let typescript = bundle(exported, false).unwrap();
    assert!(!typescript.contains_key("exact-rust.wasm"));
    assert!(!String::from_utf8_lossy(&typescript["index.mjs"]).contains("WebAssembly"));

    for account in [false, true] {
        let files = bundle("export const grants = 'net.fetch self'", account).unwrap();
        assert_eq!(files["exact-rust.wasm"], b"module");
        let index = std::str::from_utf8(&files["index.mjs"]).unwrap();
        assert!(index.contains("countLetters") && index.contains("exact-rust.wasm"));
        assert!(index.contains("sha256-digest"));
        assert!(!index.contains("__EXACT_"), "{index}");
        // Each login makes its own module, and signing out ends its work.
        assert_eq!(index.contains("export async function create("), account);
        assert_eq!(index.contains("throwIfAborted"), account);
    }
    // The build cannot see which names `export *` brings, so it does not guess the language.
    std::fs::write(app.path().join("sources.ts"), exported).unwrap();
    let error = bundle("export * from './sources'", false).unwrap_err();
    let remedy = "export { countLetters } from './sources'";
    assert!(error.to_string().contains(remedy), "{error}");
    let named = bundle(remedy, false).unwrap();
    assert!(!named.contains_key("exact-rust.wasm"));
    assert_eq!(asked, [["countLetters"], ["countLetters"]]);
}
