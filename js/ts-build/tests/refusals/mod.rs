//! What the checker and the bundler refuse, and the place that each refusal names.

use super::*;

#[test]
fn corpus_refusal_missing_export() {
    let Some(tools) = resolve_tools_or_skip("corpus_refusal_missing_export") else {
        return;
    };
    let dir = corpus_dir("refusal-missing-export");
    let before: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let req = BuildRequest {
        app_dir: &dir,
        entry_file: "app.ts",
        contract_dts: &dts,
        expected_sources: &sources,
        dep_root: None,
        grants: GrantedCapabilities::default(),
        mode: BuildMode::Release,
    };
    let err = build(&tools, &req).unwrap_err();
    assert_eq!(err.code(), "contract-ts-typecheck");
    assert!(err.to_string().contains("greet"), "{err}");

    // Even if dev skips typecheck, bundling refuses the missing export by name.
    let dev = BuildRequest {
        mode: BuildMode::Development {
            skip_typecheck: true,
        },
        ..req
    };
    let err2 = build(&tools, &dev).unwrap_err();
    assert_eq!(err2.code(), "contract-ts-exports");
    assert!(err2.to_string().contains("greet"), "{err2}");

    let after: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(before, after, "refusal must emit nothing in app_dir");
}

#[test]
fn corpus_refusal_wrong_param_type() {
    let Some(tools) = resolve_tools_or_skip("corpus_refusal_wrong_param_type") else {
        return;
    };
    let dir = corpus_dir("refusal-wrong-param-type");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let request = BuildRequest {
        app_dir: &dir,
        entry_file: "app.ts",
        contract_dts: &dts,
        expected_sources: &sources,
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    for mode in [
        BuildMode::Release,
        BuildMode::Development {
            skip_typecheck: false,
        },
    ] {
        let err = build(
            &tools,
            &BuildRequest {
                mode,
                ..request.clone()
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), "contract-ts-typecheck");
        let location = err
            .location
            .as_ref()
            .expect("a mismatch points to the authored export");
        assert_eq!(location.file, dir.join("app.ts"));
        assert_eq!((location.line, location.col), (1, 17));
        let msg = err.to_string();
        assert!(msg.contains("string") && msg.contains("number"), "{msg}");
        assert!(!msg.contains("__exact_check.ts"), "{msg}");
    }
    let built = build(
        &tools,
        &BuildRequest {
            mode: BuildMode::Development {
                skip_typecheck: true,
            },
            ..request
        },
    )
    .expect("only explicit development skip accepts wrong parameter types");
    assert!(built.manifest.tools.checker.is_none());
    let json: serde_json::Value = serde_json::from_str(&built.manifest_json).unwrap();
    assert!(json["tools"]
        .get("checker")
        .is_some_and(serde_json::Value::is_null));
}

#[test]
fn corpus_refusal_misspelled_field_required_and_extra() {
    let Some(tools) = resolve_tools_or_skip("corpus_refusal_misspelled_field") else {
        return;
    };
    let dir = corpus_dir("refusal-misspelled-field");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let err = build(
        &tools,
        &BuildRequest {
            app_dir: &dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "contract-ts-typecheck");
    let msg = err.to_string();
    assert!(msg.contains("count"), "{msg}");

    // Also test an excess misspelled field when all required fields are present (LLP 1198.001 D2).
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("app.ts"),
        "export function loadItem(id: string) { return { id, count: 1, label: null, lable: \"x\" }; }\n",
    )
    .unwrap();
    let err_extra = build(
        &tools,
        &BuildRequest {
            app_dir: tmp.path(),
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .unwrap_err();
    assert_eq!(err_extra.code(), "contract-ts-typecheck");
    assert!(err_extra.to_string().contains("lable"), "{err_extra}");

    std::fs::write(
        tmp.path().join("app.ts"),
        "interface Item { id: string; count: number; label: null; lable: string }\n\
         export function loadItem(id: string): Item { return { id, count: 1, label: null, lable: 'x' }; }\n",
    )
    .unwrap();
    let err = build(
        &tools,
        &BuildRequest {
            app_dir: tmp.path(),
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect_err("a named interface cannot add fields to a Contract return");
    assert_eq!(err.code(), "contract-ts-typecheck");
    assert!(err.message.contains("lable"), "{err}");
}

#[test]
fn corpus_refusal_unguarded_global() {
    let Some(tools) = resolve_tools_or_skip("corpus_refusal_unguarded_global") else {
        return;
    };
    let dir = corpus_dir("refusal-unguarded-global");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let req = BuildRequest {
        app_dir: &dir,
        entry_file: "app.ts",
        contract_dts: &dts,
        expected_sources: &sources,
        dep_root: None,
        grants: GrantedCapabilities::default(),
        mode: BuildMode::Release,
    };
    // Stage 1 passes (valid TypeScript); Stage 2 admission refuses the unguarded global.
    let err = build(&tools, &req).unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
    let msg = err.to_string();
    assert!(msg.contains("window"), "{msg}");
}

#[test]
fn corpus_refusal_unexpected_extra_export() {
    let Some(tools) = resolve_tools_or_skip("corpus_refusal_unexpected_extra_export") else {
        return;
    };
    let src = corpus_dir("web-fixture");
    let (dts, sources) = compile_contract_seam(&src.join("app.contract"));
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("app.ts"),
        "export function countLetters(text: string): number { return text.length; }\nexport function extraHelper(): number { return 1; }\n",
    )
    .unwrap();
    let err = build(
        &tools,
        &BuildRequest {
            app_dir: tmp.path(),
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "contract-ts-exports");
    assert!(err.to_string().contains("extraHelper"), "{err}");
}

#[test]
fn corpus_refuses_additional_css_output() {
    let Some(tools) = resolve_tools_or_skip("additional_css_output") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let dependency = dir.path().join("node_modules/css-side-effect");
    std::fs::create_dir_all(&dependency).unwrap();
    std::fs::write(dependency.join("style.css"), "div { color: red }").unwrap();
    std::fs::write(
        dependency.join("index.ts"),
        "import './style.css'; export const offset = 1;",
    )
    .unwrap();
    std::fs::write(dir.path().join("styles.d.ts"), "declare module '*.css';\n").unwrap();
    with_source(
        dir.path(),
        concat!(
            "/// <reference path=\"./styles.d.ts\" />\n",
            "import { offset } from './node_modules/css-side-effect/index';\n",
            "export function countLetters(text: string) { return text.length + offset; }\n",
        ),
        |req| {
            let err = build(&tools, &req).unwrap_err();
            assert_eq!(err.code(), "contract-ts-bundle", "{err}");
            let named = [
                "app.bundle.css",
                "Multiple files share the same output path",
            ];
            assert!(named.iter().any(|said| err.message.contains(said)), "{err}");
        },
    );
}

#[test]
fn corpus_helper_diagnostic_names_authored_file() {
    let Some(tools) = resolve_tools_or_skip("helper_diagnostic") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("helper.ts"),
        "\nexport const bad: number = ;\n",
    )
    .unwrap();
    with_source(
        dir.path(),
        concat!(
            "import { bad } from './helper';\n",
            "export function countLetters(text: string) { return text.length + bad; }\n",
        ),
        |req| {
            let err = build(&tools, &req).unwrap_err();
            assert_eq!(err.code(), "contract-ts-typecheck");
            let location = err.location.expect("helper error has a location");
            assert_eq!(location.file, dir.path().join("helper.ts"));
            assert_eq!((location.line, location.col), (2, 28));
        },
    );
}

/// An app whose `app.ts` is `entry`, beside `words.ts`.
fn beside_words(
    dir: &std::path::Path,
    entry: &str,
    words: &str,
) -> Result<exact_js_ts_build::BuiltBundle, exact_js_ts_build::BuildError> {
    let tools = Tools::resolve().unwrap();
    std::fs::write(dir.join("app.ts"), entry).unwrap();
    std::fs::write(dir.join("words.ts"), words).unwrap();
    std::fs::write(
        dir.join("app.contract"),
        "component App:\n  resource said = read() as shape string\n  view:\n    text said\n",
    )
    .unwrap();
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    build(
        &tools,
        &BuildRequest {
            app_dir: dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
}

#[test]
fn an_import_suffix_changes_nothing_that_the_build_emits() {
    if resolve_tools_or_skip("an_import_suffix").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let built = |path: &str| {
        let entry = format!(
            "import {{ words }} from \"{path}\";\nexport function read(): string {{ return words(); }}\n"
        );
        let words = "export const words = (): string => \"Hi\";\n";
        beside_words(dir.path(), &entry, words)
            .unwrap()
            .bundle_mjs
            .to_string()
    };
    assert_eq!(built("./words"), built("./words.ts"));
}

#[test]
fn a_refusal_lists_types_exports_and_admission_together() {
    if resolve_tools_or_skip("a_refusal_lists").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let entry = "import { words } from \"./words\";
export function read(): string {
  const count: number = \"1\";
  return words() + count + window.name;
}
export function other(): string { return window.name; }
";
    let words = "export const words = (): string => new Function(\"return 1\")();\n";
    let error = beside_words(dir.path(), entry, words).err().unwrap();
    // The first reason keeps its code and place.
    assert_eq!(error.code(), "contract-ts-typecheck");
    let said = error.to_string();
    // Bun leaves out a `new` that changes nothing.
    let constructed = if bundles_with_bun() {
        "`Function` in app at words.ts:1:40"
    } else {
        "`new Function` in app at words.ts:1:36"
    };
    for reason in [
        "TS2322",
        "other (app.ts:6)",
        "`window` in app at app.ts:4:28",
        "Also at app.ts:6:42",
        constructed,
    ] {
        assert!(said.contains(reason), "{reason}: {said}");
    }
    assert_eq!(said.matches("`window`").count(), 1, "{said}");
}

/// Only a page calls these exports, so a native bundle holds neither them nor what they use.
#[test]
fn a_native_bundle_leaves_out_the_file_exports_of_the_web() {
    if resolve_tools_or_skip("a_native_bundle_leaves_out").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let entry = r#"import { words } from "./words";
const held = new Map<string, File>();
export function pickFiles(files: File[]) {
  return files.map(file => ({ path: URL.createObjectURL(file), name: file.name }));
}
export const saveFile = (path: string, name: string) => { document.title = name + held.get(path)?.size; };
function share(paths: string[]) { return paths.map(path => held.get(path)); }
export { share as shareFiles };
export function read(): string { return words(); }
"#;
    let words = "export const words = (): string => \"Hi\";\n";
    let built = |entry: &str| beside_words(dir.path(), entry, words);
    let shared = built(entry).unwrap();
    assert_eq!(shared.manifest.exports, ["read"]);
    let modules = shared.manifest.modules.iter();
    let mut modules: Vec<_> = modules.map(|module| &*module.path).collect();
    modules.sort_unstable();
    assert_eq!(modules, ["app.ts", "words.ts"]);
    for web in ["createObjectURL", "document", "held", "share"] {
        assert!(
            !shared.bundle_mjs.contains(web),
            "{web}: {}",
            &*shared.bundle_mjs
        );
    }

    let misspelled = entry.replace("const saveFile", "const saveFiles");
    let error = built(&misspelled).err().unwrap();
    assert_eq!(error.code(), "contract-ts-exports");
    let said = error.to_string();
    assert!(
        said.contains("undeclared export(s): saveFiles (app.ts:6)"),
        "{said}"
    );
    assert!(!said.contains("pickFiles"), "{said}");

    // What a resource runs is still judged.
    let called = entry.replace("return words()", r#"saveFile("a", "b"); return words()"#);
    let said = built(&called).err().unwrap().to_string();
    assert!(said.contains("`document` in app at app.ts:6:"), "{said}");
}

/// A native bundle pays nothing for a module or a store that only its web exports use.
#[test]
fn the_file_exports_of_the_web_can_use_modules_and_storage() {
    if resolve_tools_or_skip("the_file_exports_of_the_web").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let entry = r#"import { getCurrentPosition } from "@exact/location";
import { words } from "./words";
export async function saveFile(path: string, name: string) {
  const at = await getCurrentPosition();
  document.title = name + at.status + (await import.meta.storage.fs.readFile(path)).byteLength;
}
export function read(): string { return words(); }
"#;
    let words = "export const words = (): string => \"Hi\";\n";
    let shared = beside_words(dir.path(), entry, words).unwrap();
    assert_eq!(shared.manifest.exports, ["read"]);
    assert!(
        !shared.bundle_mjs.contains("invoke"),
        "{}",
        &*shared.bundle_mjs
    );

    let reads = entry.replace(
        "read(): string { return words(); }",
        "read(): string { return import.meta.storage.fs.directories.data; }",
    );
    let error = beside_words(dir.path(), &reads, words).err().unwrap();
    assert!(error.to_string().contains("`import.meta`"), "{error}");
}

/// An import that both the checker and the bundler cannot resolve is named once.
/// A bundler error that the checker did not report stays.
#[test]
fn seeded_a_type_error_keeps_the_bundle_errors_that_only_the_bundler_reports() {
    if resolve_tools_or_skip("a_type_error_keeps").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let said = |hidden: &str| {
        let entry = format!(
            "import * as path from \"node:path\";
export async function read(): Promise<string> {{
  const count: number = \"1\";
  // @ts-ignore
  const hidden = await import(\"{hidden}\");
  return path.sep + count + hidden;
}}
"
        );
        let error = beside_words(dir.path(), &entry, "").err().unwrap();
        assert_eq!(error.code(), "contract-ts-typecheck");
        error.to_string()
    };
    let unresolved = said("exact:fs");
    for reason in [
        "TS2322",
        "'node:path'",
        "[contract-ts-bundle]",
        "\"exact:fs\"",
    ] {
        assert!(unresolved.contains(reason), "{reason}: {unresolved}");
    }
    assert_eq!(
        unresolved.matches("Could not resolve").count(),
        1,
        "{unresolved}"
    );
    assert!(!unresolved.contains("errors"), "{unresolved}");

    // The checker names both imports, so the bundler adds nothing.
    let entry = "import * as path from \"node:path\";
export async function read() { return path.sep + (await import(\"exact:fs\")); }
";
    let named = beside_words(dir.path(), entry, "").err().unwrap();
    assert!(named.message.contains("'exact:fs'"), "{named}");
    assert!(!named.message.contains("Could not resolve"), "{named}");
}

/// A helper that is loaded only for its types can pass on the names of Contract types.
#[test]
fn contract_types_are_refused_as_values_only_in_a_module_that_runs() {
    if resolve_tools_or_skip("contract_types_are_refused").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let typed = "import type { Result } from './words';
export function read(): Result<'read'> { return 'a'; }
";
    for words in [
        "export { Result } from './app.contract.d.ts';",
        "import { Result } from './app.contract'; export { Result };",
    ] {
        if let Err(error) = beside_words(dir.path(), typed, words) {
            panic!("{words}: {error}");
        }
    }
    let runs = "import { word } from './words';
export function read() { return word(); }
";
    for taken in [
        "export { Result } from './app.contract';",
        "import { Result } from './app.contract'; export const other = String(Result);",
    ] {
        let words = format!("{taken} export function word() {{ return 'a'; }}");
        let error = beside_words(dir.path(), runs, &words).err().expect(taken);
        assert!(error.message.contains("provides only types"), "{error}");
        assert!(error.message.contains("words.ts:1:"), "{error}");
    }
}
