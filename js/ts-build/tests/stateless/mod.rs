//! What the driver and the bytecode compiler admit in calls without state (LLP 1207 D3).

use super::{driver_output, resolve_tools_or_skip, run_driver};
use exact_js_ts_build::{BuildMode, BuildRequest};

#[test]
fn seeded_only_stateless_bytecode_admits_computed_keys() {
    use exact_js_ts_build::{app_bytecode, native_product, PublicEnv};
    use std::fs;
    if resolve_tools_or_skip("stateless keys").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let package = app.path().join("node_modules/lookup");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("index.ts"),
        r#"
        export function run(key: string) {
            const table: Record<string, number> = { [key]: 1 };
            table[key] += 2;
            return table[key];
        }
    "#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export {run} from './node_modules/lookup/index'",
    )
    .unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { run(key: string): number }",
        expected_sources: &["run".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    for actor in [false, true] {
        let refusal = native_product(&req, &PublicEnv::default(), actor).unwrap_err();
        assert!(refusal.message.contains("[<dynamic>]"), "{refusal}");
    }
    let env = PublicEnv::default();
    let compile = |release| {
        exact_js_ts_build::calls::compile(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            release,
            &env,
        )
    };
    let shared = [
        app_bytecode(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            req.mode,
        ),
        compile(true),
        compile(false),
        exact_js_ts_build::calls::compile_windows(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            true,
            &env,
        ),
    ];
    for result in shared {
        let refusal = result.unwrap_err();
        assert!(refusal.contains("[<dynamic>]"), "{refusal}");
    }
    let ibc = exact_js_ts_build::calls::compile_app(
        req.app_dir,
        req.contract_dts,
        req.expected_sources,
        true,
        &env,
        None,
    )
    .unwrap();
    assert!(ibc.starts_with(b"XSC1"));
    let [esm, manifest, hex] = driver_output(serde_json::json!({
        "app_dir": req.app_dir, "contract_dts": req.contract_dts,
        "sources": req.expected_sources, "dev": false,
        "skip_typecheck": false, "stateless_native": true
    }))
    .unwrap();
    assert!(esm.is_none());
    assert!(hex.unwrap().starts_with("58534331"));
    let manifest: serde_json::Value = serde_json::from_str(&manifest.unwrap()).unwrap();
    assert_eq!(manifest["runtime_keys"]["node_modules/lookup"], 3);
}

#[test]
fn seeded_view_comparison_keeps_shared_output() {
    if resolve_tools_or_skip("view comparison").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        r#"export function run(a: unknown) {
            return ArrayBuffer.isView(a) && a.constructor.name === "Uint8Array";
        }"#,
    )
    .unwrap();
    let mut request = serde_json::json!({
        "app_dir": app.path(), "sources": ["run"],
        "contract_dts": "export type TypeScriptSources = {run: typeof import('./app').run};",
        "dev": false, "skip_typecheck": false
    });
    let shared = run_driver(request.clone()).unwrap();
    assert!(shared[0].contains(".constructor.name"));
    assert!(shared[2].starts_with("49424330"));
    request["stateless_native"] = true.into();
    let native = run_driver(request).unwrap();
    assert_eq!(native, shared);
}

#[test]
fn spread_resolves_a_browser_name_across_package_boundaries() {
    use std::fs;
    if resolve_tools_or_skip("spread across origins").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let package = app.path().join("node_modules/slides");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("index.ts"),
        "export const frames = ['a', 'b'];",
    )
    .unwrap();
    let run = |binding: &str, stateless: bool| {
        fs::write(
            app.path().join("app.ts"),
            format!(
                "{binding}\nexport function run() {{ return [...frames].reverse().join(''); }}"
            ),
        )
        .unwrap();
        run_driver(serde_json::json!({
            "app_dir": app.path(), "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): string }",
            "dev": false, "skip_typecheck": false, "stateless_native": stateless
        }))
    };
    for stateless in [false, true] {
        let error = run("declare const frames: string[];", stateless).unwrap_err();
        assert_eq!(error["code"], "contract-ts-admission", "{error}");
        assert!(
            error["message"].as_str().unwrap().contains("`frames`"),
            "{error}"
        );
        let [esm, _, _] = run(
            "import {frames} from './node_modules/slides/index';",
            stateless,
        )
        .unwrap();
        assert!(esm.contains("...frames"), "{esm}");
    }
}
