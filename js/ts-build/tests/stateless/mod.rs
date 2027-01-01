//! Which native products may rely on Ibex confinement (LLP 1192.001 D2).

use super::{driver_output, resolve_tools_or_skip, run_driver};
use exact_js_ts_build::{BuildMode, BuildRequest};

#[test]
fn seeded_only_confined_bytecode_admits_computed_keys() {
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
    let refusal = app_bytecode(
        req.app_dir,
        req.contract_dts,
        req.expected_sources,
        req.mode,
    )
    .unwrap_err();
    assert!(refusal.contains("[<dynamic>]"), "{refusal}");
    let windows = |release| {
        exact_js_ts_build::calls::compile_windows(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            release,
            &env,
            |_| false,
        )
    };
    let device = |release, actor| {
        exact_js_ts_build::calls::compile_app(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            release,
            &env,
            actor,
        )
        .map_err(String::from)
    };
    let hostless = |kept, actor| {
        exact_js_ts_build::calls::compile_hostless(
            req.app_dir,
            req.contract_dts,
            req.expected_sources,
            &env,
            kept,
            actor,
        )
    };
    for release in [true, false] {
        let stateless = device(release, &[]).unwrap();
        assert!(stateless.starts_with(b"XSC1"));
        assert!(compile(release).unwrap() == stateless);
        assert!(windows(release).unwrap().starts_with(b"XSC1"));
    }
    let stateless = device(false, &[]).unwrap();
    let actor = device(false, req.expected_sources).unwrap();
    assert!(actor.starts_with(b"XAC1"));
    for kept in [None, Some(&Default::default())] {
        assert!(hostless(kept, &[]).unwrap() == stateless);
        assert!(hostless(kept, req.expected_sources).unwrap() == actor);
    }
    for (actor, magic) in [(false, "58534331"), (true, "58414331")] {
        let [esm, manifest, hex] = driver_output(serde_json::json!({
            "app_dir": req.app_dir, "contract_dts": req.contract_dts,
            "sources": req.expected_sources, "dev": false, "skip_typecheck": false,
            "stateless_native": !actor, "actor": actor, "actor_native": actor
        }))
        .unwrap();
        assert!(esm.is_none());
        assert!(hex.unwrap().starts_with(magic));
        let manifest: serde_json::Value = serde_json::from_str(&manifest.unwrap()).unwrap();
        assert_eq!(manifest["runtime_keys"]["node_modules/lookup"], 3);
    }
    fs::copy(package.join("index.ts"), app.path().join("app.ts")).unwrap();
    assert!(device(false, req.expected_sources)
        .unwrap()
        .starts_with(b"XAC1"));
    assert!(device(true, &[]).unwrap().starts_with(b"XSC1"));
    assert!(native_product(&req, &env, true).is_err());

    fs::write(
        app.path().join("app.ts"),
        "export function run(key: string) { return key.length }",
    )
    .unwrap();
    let raw = native_product(&req, &env, true).unwrap().2;
    assert!(raw.starts_with(b"IBC0"));
    assert!(device(true, req.expected_sources).unwrap() == raw);
}

#[test]
fn seeded_a_package_random_call_stays_in_the_stateless_artifact() {
    use std::fs;
    if resolve_tools_or_skip("package random call").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let package = app.path().join("node_modules/dice");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("index.ts"),
        "export function roll(): number { return Math.random(); }",
    )
    .unwrap();
    let build = |grants: &str, stateless: bool| {
        fs::write(
            app.path().join("app.ts"),
            format!("import {{roll}} from './node_modules/dice/index';\n{grants}\nexport function run() {{ return roll(); }}"),
        )
        .unwrap();
        driver_output(serde_json::json!({
            "app_dir": app.path(), "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): number }",
            "dev": false, "skip_typecheck": false, "stateless_native": stateless
        }))
        .unwrap()
    };
    let granted = "export const grants = 'crypto.random';";
    let [esm, manifest, hex] = build(granted, true);
    // Other hosts read the ESM and raw bytecode, and their admission refuses the call.
    assert!(esm.is_none(), "{esm:?}");
    assert!(hex.unwrap().starts_with("58534331"));
    let manifest: serde_json::Value = serde_json::from_str(&manifest.unwrap()).unwrap();
    assert_eq!(manifest["runtime_keys"]["node_modules/dice"], 1);
    for (grants, stateless) in [(granted, false), ("", true)] {
        let [esm, _, hex] = build(grants, stateless).map(Option::unwrap);
        assert!(esm.contains("may not read `Math.random`"), "{esm}");
        assert!(hex.starts_with("49424330"));
    }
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

#[test]
fn browser_exports_replace_only_an_unbundled_default() {
    use std::fs;
    if resolve_tools_or_skip("package conditions").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let pkg = app.path().join("node_modules/choice");
    fs::create_dir_all(&pkg).unwrap();
    fs::write(
        pkg.join("package.json"),
        r#"{"exports":{"browser":"./browser.ts","default":"./default.ts"}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.ts"),
        "import {value} from 'choice'; export function run(): string {return value}",
    )
    .unwrap();
    let build = |browser: &str, default: &str, stateless| {
        fs::write(pkg.join("browser.ts"), browser).unwrap();
        fs::write(pkg.join("default.ts"), default).unwrap();
        run_driver(serde_json::json!({
            "app_dir": app.path(), "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): string }",
            "dev": false, "skip_typecheck": false, "stateless_native": stateless
        }))
    };
    let portable = "export const value = 'portable'";
    let node = "// @ts-ignore\nimport {sep} from 'node:path'; export const value: string = sep";
    let dom = "export const value: string = (globalThis as any).window.name";

    // A default that bundles keeps its implementation.
    assert!(build(dom, portable, true).unwrap()[0].contains("portable"));

    // Bun has a copy of `path` for browsers and none of `child_process`.
    for module in ["node:path", "path", "child_process"] {
        let node = node.replace("node:path", module);
        let built = build(portable, &node, true).unwrap_or_else(|e| panic!("{module}: {e}"));
        assert!(built[0].contains("portable"), "{module}");
    }
    assert_eq!(
        build(portable, node, false).unwrap_err()["code"],
        "contract-ts-bundle"
    );

    let err = build(dom, node, true).unwrap_err();
    assert_eq!(err["code"], "contract-ts-admission", "{err}");
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("globalThis.window"),
        "{err}"
    );

    let err = build("export const value = 42", node, true).unwrap_err();
    assert_eq!(err["code"], "contract-ts-typecheck", "{err}");

    // If neither entry bundles, keep the default entry's error.
    let err = build(&node.replace("node:path", "child_process"), node, true).unwrap_err();
    assert_eq!(err["code"], "contract-ts-bundle", "{err}");
    assert!(
        err["message"].as_str().unwrap().contains("node:path"),
        "{err}"
    );
}

/// A file grant selects what the host links or refuses, so it travels only with a bundle that
/// names its option.
#[test]
fn a_file_grant_travels_with_a_bundle_that_names_its_option() {
    use exact_js_ts_build::build_with_default_tools;
    if resolve_tools_or_skip("file grant").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { send(path: string): number }",
        expected_sources: &["send".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let compiled = |statement: &str| {
        let source = format!(
            r#"export const grants = `fs.read app:/tmp
fs.write app:/data
net.fetch https://api.example.test`;
import {{ fetch }} from "exact:http";
export function send(path: string): number {{
    const url = "https://api.example.test/x";
    {statement}
}}"#,
        );
        std::fs::write(app.path().join("app.ts"), source).unwrap();
        let built = build_with_default_tools(&req).unwrap();
        exact_js_ts_build::compile_to_ibc(&built).unwrap()
    };
    let bytes = compiled(r#"return fetch(url, { method: "PUT", body: path }).status;"#);
    assert!(bytes.ends_with(b"net.fetch https://api.example.test"));
    let file = compiled(
        r#"// @ts-expect-error A range counts bytes.
    fetch(url, { method: "PUT", exactBodyFrom: { path, start: "5" } });
    return fetch(url, { method: "PUT", exactBodyFrom: { path, start: 5 } }).status;"#,
    );
    assert!(file.ends_with(b"net.fetch https://api.example.test\nfs.read app:/tmp"));
    let reply = compiled(
        r#"// @ts-expect-error The option is a path.
    fetch(url, { exactBodyTo: { path } });
    return fetch(url, { exactBodyTo: path }).exactBodyTo?.bytes ?? 0;"#,
    );
    assert!(reply.ends_with(b"net.fetch https://api.example.test\nfs.write app:/data"));
}

/// `contract build` runs this driver without `exact check` before it.
#[test]
fn seeded_the_driver_checks_a_session_actor() {
    use std::fs;
    if resolve_tools_or_skip("driver actor").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let build = |source: &str, actor: bool, map: bool| {
        fs::write(app.path().join("app.ts"), source).unwrap();
        driver_output(serde_json::json!({
            "app_dir": app.path(), "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): Promise<number> }",
            "dev": true, "skip_typecheck": true, "actor": actor, "source_map": map
        }))
        .map(|parts| parts.map(Option::unwrap))
    };
    let request = r#"import { fetch } from "exact:http";
export async function run() { return (await fetch("https://api.example.test", {})).status; }"#;
    let granted = format!("export const grants = 'net.fetch https://api.example.test';\n{request}");
    let global = "export async function run() { return fetch('https://api.example.test'); }";
    for map in [false, true] {
        for (source, why) in [
            (request, "dataActor needs valid `net.fetch` grants"),
            (global, "dataActor cannot use the global `fetch`"),
        ] {
            let refusal = build(source, true, map).unwrap_err();
            assert_eq!(refusal["code"], "contract-ts-admission");
            let message = refusal["message"].as_str().unwrap();
            assert!(message.contains(why), "{message}");
        }
    }
    assert!(build(&granted, true, false).unwrap()[0].contains("exact:http"));
    // Other sources keep the name, which no native realm defines.
    assert!(build(global, false, false).unwrap()[0].contains("fetch("));
}

/// The other functions of `app.ts` run without the host that keeps the timers.
#[test]
fn only_a_session_actor_binds_the_timer_globals() {
    if resolve_tools_or_skip("actor timers").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let build = |body: &str, actor: bool| {
        let source = format!(
            "let ticks: ReturnType<typeof setInterval> | undefined;\nexport async function run(): Promise<number> {{ {body} }}"
        );
        std::fs::write(app.path().join("app.ts"), source).unwrap();
        driver_output(serde_json::json!({
            "app_dir": app.path(), "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): Promise<number> }",
            "dev": true, "skip_typecheck": false, "actor": actor, "source_map": false
        }))
        .map(|parts| parts[0].clone().unwrap())
    };
    let timers = "clearInterval(ticks); ticks = setInterval(() => {}, 1000);
        await new Promise<void>(done => { const id = setTimeout(done, 5); if (!id) clearTimeout(id); });
        return typeof setTimeout === 'function' ? 1 : 0;";
    let bundle = build(timers, true).unwrap();
    assert!(bundle.contains("__exact_turn_host"), "{bundle}");
    assert!(!build("return 1;", true)
        .unwrap()
        .contains("__exact_turn_host"));
    let refusal = build(timers, false).unwrap_err();
    assert_eq!(refusal["code"], "contract-ts-admission", "{refusal}");
    let message = refusal["message"].as_str().unwrap();
    assert!(message.contains("setTimeout"), "{message}");
}

/// The lines of `net.websocket` select the transport that a host links.
#[test]
fn only_a_session_actor_opens_web_sockets() {
    use exact_js_ts_build::{native_product, PublicEnv};
    if resolve_tools_or_skip("actor sockets").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let socket = r#"
let socket: WebSocket | undefined;
export async function run(): Promise<number> {
  socket ??= new WebSocket("wss://a.example.test/live", ["v1"]);
  socket.onmessage = (event: MessageEvent) => { if (typeof event.data === "string") socket!.close(3000, "done"); };
  socket.addEventListener("close", (event: CloseEvent) => { if (event.wasClean) socket = undefined; });
  return socket.readyState;
}"#;
    let build = |grants: &str, source: &str, actor: bool| {
        let source = format!("export const grants = {grants:?};\n{source}");
        std::fs::write(app.path().join("app.ts"), source).unwrap();
        let request = BuildRequest {
            app_dir: app.path(),
            entry_file: "app.ts",
            contract_dts: "export interface TypeScriptSources { run(): Promise<number> }",
            expected_sources: &["run".into()],
            dep_root: None,
            grants: Default::default(),
            mode: BuildMode::Release,
        };
        native_product(&request, &PublicEnv::default(), actor)
    };
    let grants = "net.fetch https://a.example.test\nnet.websocket wss://a.example.test";
    // The bytecode ends with the grants that its host reads.
    let line = b"net.websocket wss://a.example.test";
    let sockets = |(_, _, code): (_, _, Vec<u8>)| code.windows(line.len()).any(|at| at == line);
    assert!(sockets(build(grants, socket, true).unwrap()));
    // Without the name, the module has neither the lines nor the class.
    let plain = "export async function run() { return 1; }";
    assert!(!sockets(build(grants, plain, true).unwrap()));
    // Another source keeps the name, which no native realm defines.
    let (bundle, manifest, code) = build(grants, socket, false).unwrap();
    assert!(!bundle.as_ref().unwrap().contains("__exact_turn_host"));
    assert!(!sockets((bundle, manifest, code)));
    let refusal = build("net.websocket feed", socket, true)
        .unwrap_err()
        .to_string();
    assert!(refusal.contains("net.websocket"), "{refusal}");
}

#[test]
fn seeded_lazy_app_dispatch_checks_the_loaded_module_in_confined_bytecode() {
    if resolve_tools_or_skip("app dispatcher").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("logic.ts"),
        r#"
        const labels: Record<string, string> = {fr: "Bonjour"};
        export function label(code: string) {
            if (typeof window === "undefined") return labels[code] ?? code;
            return window.location.origin + globalThis.document.cookie.split(";")[0];
        }
    "#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        r#"
        const call = <M extends Record<string, (...args: string[]) => string>, K extends keyof M>(
            load: () => Promise<M>, key: K
        ) => async (...args: Parameters<M[K]>) => (await load())[key](...args);
        export const run = call(() => import("./logic"), "label");
    "#,
    )
    .unwrap();
    let [esm, manifest, hex] = driver_output(serde_json::json!({
        "app_dir": app.path(), "sources": ["run"],
        "contract_dts": "export interface TypeScriptSources { run(code: string): Promise<string> }",
        "dev": false, "skip_typecheck": false, "stateless_native": true
    }))
    .unwrap();
    assert!(esm.is_none());
    assert!(hex.unwrap().starts_with("58534331"));
    let manifest: serde_json::Value = serde_json::from_str(&manifest.unwrap()).unwrap();
    assert!(manifest["runtime_keys"]["app"].as_u64().unwrap() >= 1);
}

#[cfg(unix)]
#[test]
fn seeded_mounted_package_keeps_its_exports() {
    use std::{fs, os::unix::fs::symlink};
    if resolve_tools_or_skip("mounted package exports").is_none() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let package = root.path().join("env");
    fs::create_dir_all(package.join(".generated")).unwrap();
    fs::create_dir_all(app.join("node_modules")).unwrap();
    symlink("../../env", app.join("node_modules/env")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"tables":"../env/.generated"}}}"#,
    )
    .unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"exports":{"./prices":"./.generated/table.ts"}}"#,
    )
    .unwrap();
    fs::write(
        package.join(".generated/table.ts"),
        "export const price = 19",
    )
    .unwrap();
    let build = |path: &str| {
        fs::write(
            app.join("app.ts"),
            format!("import {{price}} from '{path}'; export function run() {{ return price }}"),
        )
        .unwrap();
        run_driver(serde_json::json!({
            "app_dir": app, "sources": ["run"],
            "contract_dts": "export interface TypeScriptSources { run(): number }",
            "dev": true, "skip_typecheck": true, "stateless_native": true
        }))
    };
    let hidden = build("env/.generated/table").unwrap_err();
    assert_eq!(hidden["code"], "contract-ts-bundle", "{hidden}");
    assert!(
        hidden["message"]
            .as_str()
            .unwrap()
            .contains("env/.generated/table"),
        "{hidden}"
    );
    build("env/prices").unwrap();
}
