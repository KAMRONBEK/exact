//! The reader of a publication accepts each policy that the build records for a canvas of
//! `web_drawers`.
use serde_json::json;
use std::fs;

const DRAWER: &str = r#"(module
    (@custom "exact.drawer.layout" "{\"version\":3,\"args\":[]}")
    (memory (export "memory") 1 1)
    (global (export "__heap_base") i32 (i32.const 8))
    (func (export "draw_layout") (result i32) i32.const 1826105702)
    (func (export "draw_run") (param i32 i32 i32) (result i32) i32.const 0))"#;

#[test]
fn a_publication_with_a_drawing_loads_with_its_recorded_policy() {
    let text = r#"text "Ready""#;
    let cases = [
        (
            "head",
            json!({"host":{"web":{"csp":{"img-src":["https://images.example"]}}}}),
            text,
        ),
        (
            "previews",
            json!({
                "host":{"web":{"csp":{"img-src":["https://images.example"]}}},
                "web_previews":{"paths":"https://stories.example","editor":"https://app.example"},
            }),
            r#"iframe src="/" title="Story" sandbox="allow-scripts allow-same-origin" width=100 height=100"#,
        ),
        (
            "reader",
            json!({"web_live_markdown":true}),
            "input value=note input=edit aria-label=\"Note\"\n      text note markup=\"markdown\"",
        ),
        (
            "server-driven",
            json!({}),
            "remote-surface:\n        text \"Slot\"",
        ),
    ];
    for (name, mut manifest, view) in cases {
        let source = format!(
            "component App:\n  state note = \"\"\n  action edit(value: string):\n    note = value\n  view:\n    column:\n      canvas surface=meter() height=80 aria-label=\"Meter\"\n      {view}\n"
        );
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        manifest["name"] = json!("Meter");
        manifest["app"] = json!({"id":"dev.exact.web.meter","name":"Meter"});
        manifest["web_drawers"] = json!({"meter":{"wasm":"meter.wasm","memory_pages":1}});
        fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let module = wat::parse_str(DRAWER).unwrap();
        fs::write(request.app.join("meter.wasm"), module).unwrap();
        let built = crate::build_unmeasured(&request);
        assert_eq!(built.exit_code, 0, "{name} {:?}", built.findings);
        fs::write(
            request.out.with_extension("json"),
            serde_json::to_vec(&built).unwrap(),
        )
        .unwrap();
        assert_eq!(
            name == "previews",
            built.result.get("web_previews").is_some()
        );
        let previews = match built.result["web_previews"]["paths"].as_str() {
            Some(origin) => json!({"previewOrigin": origin}),
            None => json!({}),
        };
        let run = crate::tests::bun::run(&format!(
            r#"import {{staticPublication}} from './serve/static-publication.mjs';
const serve = staticPublication({}, {previews});
const {{policy}} = (await serve('/')).found;
if (!/^script-src [^;]* 'wasm-unsafe-eval'.*; worker-src [^;]*blob:;/.test(policy)) throw Error(policy);"#,
            json!(request.out)
        ));
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{name} {error}");
        if name == "head" {
            let mut stale = serde_json::to_string(&built).unwrap();
            stale = stale
                .replace(" 'wasm-unsafe-eval'", "")
                .replace("; worker-src blob:", "");
            let mut envelope: serde_json::Value = serde_json::from_str(&stale).unwrap();
            for export in [false, true] {
                if export {
                    envelope["result"]["request_server"] = json!({"path":"private.json","places":"private.places","sha256":"0".repeat(64)});
                }
                fs::write(request.out.with_extension("json"), envelope.to_string()).unwrap();
                let run = crate::tests::bun::run(&format!(
                    r#"import {{staticPublication}} from './serve/static-publication.mjs';
try {{ staticPublication({}); }} catch (error) {{ console.error(error.message); process.exit(1); }}"#,
                    json!(request.out)
                ));
                let error = String::from_utf8_lossy(&run.stderr);
                assert!(!run.status.success());
                assert!(
                    error.contains("blocks web_drawers")
                        && error.contains("exact build web --release"),
                    "{error}"
                );
                for flag in [
                    "--request-server",
                    "--public-source",
                    "SHA-256",
                    "both private files",
                ] {
                    assert_eq!(error.contains(flag), export, "{error}");
                }
            }
        }
    }
}
