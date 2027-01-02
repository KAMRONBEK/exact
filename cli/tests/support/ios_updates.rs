use super::super::run;
use super::{
    blob, encode_hex, ios_fixture, release_record, selected_build, Pair, Verdict, CHECK, STATE,
};

fn signed(
    f: &super::Fixture,
    bootstrap: &[u8],
    prior: &[(&str, &[u8])],
    next: &[(&str, &[u8])],
) -> Pair {
    Pair::signed(
        f,
        f.root.issued_at + 15,
        bootstrap.to_vec(),
        [(1, prior), (2, next)],
    )
}

fn check(pair: &Pair, record: Option<&[u8]>) -> exact_op::Envelope {
    let mut files = pair.inputs();
    let Some(raw) = record else {
        return run(CHECK, &files).0;
    };
    files.push(("App.app/App", b"release"));
    files.push(("linked-expressions.json", raw));
    run(&format!("{CHECK} {}", selected_build(raw)), &files).0
}

#[test]
fn ios_update_checks_the_store_required_by_the_bytecode() {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let source = r#"import { read } from "exact:secrets"
async function label() { return await read("example") }
export { label };"#;
    let range = source.find("export {").unwrap()..source.len();
    let bindings = [("label".to_string(), "label".to_string())];
    let input = BundleInput::admit(source, range.clone(), &bindings)
        .unwrap()
        .with_secrets();
    let kept = compile_bundle("app.mjs", &input, Some(range))
        .unwrap()
        .with_secret_grants(&["secret.keep example".into()])
        .bytes;
    let plain = module(&["label"]);
    let contract = titled_source("label");
    let plan = titled("label");
    let (mut f, bootstrap) = ios_fixture();
    for (linked, bytes) in [(false, &plain), (false, &kept), (true, &kept)] {
        let mut boot: serde_json::Value = serde_json::from_slice(&bootstrap).unwrap();
        if linked {
            f.envelope
                .linked_capabilities
                .insert("host.ios.v1.exact:secrets".into());
            boot["linked_capabilities"] = serde_json::json!(f.envelope.linked_capabilities);
        }
        let assets = |ibc| {
            [
                ("evolution.json", STATE),
                ("hello.plan", plan.as_slice()),
                ("app.ibc", ibc),
            ]
        };
        let boot = boot.to_string();
        let pair = signed(
            &f,
            boot.as_bytes(),
            &assets(if linked { &kept } else { &plain }),
            &assets(bytes),
        );
        let mut record = release_record(&plan, boot.as_bytes(), true);
        record.reads_script = true;
        record.compiled_sources = Some(vec![]);
        let raw = serde_json::to_vec(&record).unwrap();
        let verify = |file| {
            source_check(
                &raw,
                boot.as_bytes(),
                &[
                    ("app.contract", contract.as_bytes()),
                    (
                        "app.json",
                        br#"{"app":{"id":"org.example.test","name":"Test"}}"#,
                    ),
                    file,
                ],
            )
        };
        let mut checks = vec![check(&pair, None), verify(("app.ibc", bytes.as_slice()))];
        if bytes == &kept {
            checks.push(verify((
                "app.ts",
                br#"import { read } from "exact:secrets";
export const grants = "secret.keep example";
export async function label() { return (await read("example")) ?? ""; }"#,
            )));
        }
        for out in checks {
            if !linked && bytes == &kept {
                assert!(
                    out.findings
                        .iter()
                        .any(|d| d.message.contains("exact:secrets")),
                    "{out:?}"
                );
            } else {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            }
        }
    }
}

#[test]
fn ios_update_accepts_controls_in_the_recovery_plan_of_an_older_build() {
    let (f, bootstrap) = ios_fixture();
    let source = include_str!("../../../apple/tool/tests/delivery/search.contract")
        .replace("delete=go", "delete=go toggle=changed")
        .replace(
            "text \"Embedded\"",
            "text:\n          text \"Embedded\" role=\"button\" press=go",
        );
    let installed = contract::compile(&source).unwrap().encode();
    let record = release_record(&installed, &bootstrap, true);
    let mut old = serde_json::to_value(record).unwrap();
    old["links"]
        .as_object_mut()
        .unwrap()
        .remove("native_controls");
    old["links"]["any_expression"]["kinds"]
        .as_array_mut()
        .unwrap()
        .retain(|name| {
            !matches!(
                name.as_str(),
                Some("handlers.swipe-toggle" | "layout.run-control" | "node.TextInput.field")
            )
        });
    let raw = serde_json::to_vec(&old).unwrap();
    let no_swipe = contract::compile(&source.replace("delete=go toggle=changed", "delete=go"))
        .unwrap()
        .encode();
    for prior in [&installed, &no_swipe] {
        let pair = signed(
            &f,
            &bootstrap,
            &[("evolution.json", STATE), ("hello.plan", prior)],
            &[("evolution.json", STATE), ("hello.plan", &installed)],
        );
        let mut files = pair.inputs();
        files.push(("App.app/App", b"release"));
        files.push(("linked-expressions.json", &raw));
        files.push((
            "fleet.json",
            br#"[{"route":"ios","bootstrap":"delivery.json","recovery":"prior/update.json"}]"#,
        ));
        files.push((
            "set.json",
            br#"{"fleet":"fleet.json","changes":[{"route":"ios","candidate":"next/update.json"}],"exclude":[]}"#,
        ));
        for command in [
            CHECK,
            #[cfg(unix)]
            "exact push --set set.json --out origin --check",
        ] {
            let (out, _) = run(&format!("{command} {}", selected_build(&raw)), &files);
            if prior == &installed {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
                assert_eq!(out.result["ios_kinds"]["status"], "checked");
            } else {
                assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                assert!(out.findings[0].message.contains("not checked"), "{out:?}");
                assert_eq!(out.result["ios_kinds"]["status"], "not checked");
            }
        }
    }
}

#[test]
fn ios_preparation_requires_the_staged_plans_exports() {
    let plan = titled("heading");
    let (f, bootstrap) = ios_fixture();
    let record = serde_json::to_vec(&release_record(&plan, &bootstrap, false)).unwrap();
    let (good, other) = (module(&["heading"]), module(&["label"]));
    let prior = [
        ("evolution.json", STATE),
        ("hello.plan", &plan),
        ("app.ibc", &good),
    ];
    for bytes in [Some(&good), Some(&other), None] {
        let mut next = prior[..2].to_vec();
        if let Some(bytes) = bytes {
            next.push(("app.ibc", bytes));
        }
        let pair = signed(&f, &bootstrap, &prior, &next);
        for build in [None, Some(record.as_slice())] {
            let out = check(&pair, build);
            if bytes == Some(&good) {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            } else {
                assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                let why = &out.findings[0].message;
                assert!(why.contains("app.ibc") && why.contains("heading"), "{why}");
            }
        }
    }
}

/// The record that a build wrote before its linker named these readers.
fn record_without_reader_names(plan: &[u8], bootstrap: &[u8], any: bool) -> Vec<u8> {
    let mut old = serde_json::to_value(release_record(plan, bootstrap, any)).unwrap();
    old.as_object_mut().unwrap().remove("app_http");
    let links = old["links"].as_object_mut().unwrap();
    links.remove("readers");
    let later = [
        "block choices",
        "display scope",
        "display toggle",
        "optional display",
        "style guard calls",
    ]
    .map(|name| encode_hex(blob(name.as_bytes()).sha256));
    let styles = links["styles"].as_array_mut().unwrap();
    styles.retain(|key| !later.iter().any(|name| key == name));
    serde_json::to_vec(&old).unwrap()
}

const PANEL: &str = r#"component App:
  state shown = true
  view:
    view display=(shown ? "block" : "none"):
      text "Today"
"#;

#[test]
fn an_older_record_cannot_refuse_a_reader_that_it_could_not_name() {
    let (f, bootstrap) = ios_fixture();
    let moved = r#"component App:
  state shown = true
  view:
    view:
      text "Today" display=(shown ? "block" : "none")
"#;
    let wider = PANEL.replace(
        "view display",
        "view padding-top=\"calc(33.333% + 8px)\" display",
    );
    let compile = |source: &str| contract::compile(source).unwrap().encode();
    let installed = compile(PANEL);
    for any in [true, false] {
        let record = record_without_reader_names(&installed, &bootstrap, any);
        for (source, location, refusal) in [
            (PANEL, "View element 0, display", None),
            (
                moved,
                "Text element 1, display at offset 11",
                (!any).then_some("evaluator.body-unlinked"),
            ),
            (&wider, "View element 0, display", Some("padding-top")),
        ] {
            let next = compile(source);
            let pair = signed(
                &f,
                &bootstrap,
                &[("evolution.json", STATE), ("hello.plan", &installed)],
                &[("evolution.json", STATE), ("hello.plan", &next)],
            );
            let mut files = pair.inputs();
            files.push(("App.app/App", b"release"));
            files.push(("App.app/delivery.json", &bootstrap));
            files.push(("app.contract", source.as_bytes()));
            files.push(("linked-expressions.json", &record));
            files.push(("App.app/hello.plan", &installed));
            let build = selected_build(&record);
            let against = build.replace("--ios-build", "exact push ios --check --against");
            for command in [format!("{CHECK} {build}"), against] {
                let (out, _) = run(&command, &files);
                if let Some(property) = refusal {
                    assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                    let why = &out.findings[0].message;
                    assert!(why.contains(property), "{out:?}");
                    assert!(!why.contains("display at offset"), "{out:?}");
                } else {
                    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
                    assert_eq!(out.result["ios_styles"]["status"], "partial");
                }
                assert!(out.text.contains("new store build"), "{}", out.text);
                assert!(out.text.contains(location), "{}", out.text);
                let names = &out.result["ios_styles"]["unrecorded"];
                assert!(names[0].as_str().unwrap().contains(location), "{names}");
            }
        }
    }
}

#[test]
fn refused_push_describes_the_same_ios_notes() {
    let schema = exact_cli::schema::output(exact_cli::operation("push").unwrap());
    let results = &schema["properties"]["result"]["anyOf"];
    let accepted = &results[1]["properties"];
    let refused = &results[2]["properties"];
    assert_eq!(refused["ios_http"], accepted["ios_http"]);
    let styles =
        |fields: &serde_json::Value| fields["ios_styles"]["properties"]["unrecorded"].clone();
    assert_eq!(styles(refused), styles(accepted));
}

fn titled_source(call: &str) -> String {
    format!(
        "component App:\n  resource title = {call}() as shape string else empty()\n  view:\n    text title"
    )
}

fn titled(call: &str) -> Vec<u8> {
    contract::compile(&titled_source(call)).unwrap().encode()
}

fn script(functions: &[&str]) -> String {
    functions
        .iter()
        .map(|name| format!("export function {name}() {{return 'Today'}}\n"))
        .collect()
}

fn module(functions: &[&str]) -> Vec<u8> {
    exact_js_ibex_compile::compile_module("app.ts", &script(functions))
        .unwrap()
        .bytes
}

#[test]
fn ios_preparation_checks_exports_for_both_plan_names() {
    let (f, bootstrap) = ios_fixture();
    let (view, account) = (titled("label"), titled("heading"));
    let record = serde_json::to_vec(&release_record(&view, &bootstrap, false)).unwrap();
    let (label, both) = (module(&["label"]), module(&["label", "heading"]));
    let base = [("evolution.json", STATE), ("hello.plan", &view[..])];
    for (name, plan, code, pinned, refusal) in [
        ("origin.plan", &account[..], &label, false, Some("heading")),
        ("origin.plan", &account, &both, false, None),
        ("origin.plan", &account, &both, true, Some("origin.plan")),
        ("origin.plan", b"damaged", &both, false, Some("origin.plan")),
        ("extra.plan", &account, &both, false, Some("extra.plan")),
    ] {
        let mut prior = base.to_vec();
        prior.push(("app.ibc", &label));
        let mut next = base.to_vec();
        next.extend([("app.ibc", &code[..]), (name, plan)]);
        let pair = signed(&f, &bootstrap, &prior, &next);
        let out = check(&pair, pinned.then_some(&record));
        match refusal {
            Some(reason) => {
                assert_eq!(out.verdict, Verdict::Findings, "{name}: {out:?}");
                let why = &out.findings[0].message;
                assert!(why.contains(name) && why.contains(reason), "{why}");
            }
            None => assert_eq!(out.verdict, Verdict::Pass, "{name}: {out:?}"),
        }
    }
}

#[test]
fn a_build_that_reads_app_ibc_needs_it_after_the_last_call_is_gone() {
    let (f, bootstrap) = ios_fixture();
    let prior = titled("label");
    let source = "component App:\n  view:\n    text \"Today\"\n";
    let plain = contract::compile(source).unwrap().encode();
    let code = module(&["label"]);
    let mut record = release_record(&prior, &bootstrap, true);
    for (reads, brings) in [(true, false), (true, true), (false, false)] {
        record.reads_script = reads;
        let raw = serde_json::to_vec(&record).unwrap();
        let mut next = vec![("evolution.json", STATE), ("hello.plan", &plain[..])];
        if brings {
            next.push(("app.ibc", &code));
        }
        let first = [
            ("evolution.json", STATE),
            ("hello.plan", &prior[..]),
            ("app.ibc", &code),
        ];
        let pair = signed(&f, &bootstrap, &first, &next);
        let mut files = vec![("app.contract", source.as_bytes())];
        if brings {
            files.push(("app.ibc", &code));
        }
        let prepared = check(&pair, Some(&raw));
        let from_source = source_check(&raw, &bootstrap, &files);
        if reads && !brings {
            assert_eq!(from_source.verdict, Verdict::Findings, "{from_source:?}");
            assert_eq!(prepared.verdict, Verdict::Findings, "{prepared:?}");
            let why = &from_source.findings[0].message;
            assert!(why.contains("app.ibc beside app.contract"), "{why}");
            assert!(prepared.findings[0].message.ends_with(why), "{prepared:?}");
        } else {
            for out in [prepared, from_source] {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            }
        }
    }
}

fn http_module() -> Vec<u8> {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let source = r#"import { fetch } from "exact:http"
async function label() { return (await fetch("https://api.example.test", {})).text() }
export { label };"#;
    let range = source.find("export {").unwrap()..source.len();
    let bindings = [("label".to_string(), "label".to_string())];
    let input = BundleInput::admit(source, range.clone(), &bindings)
        .unwrap()
        .with_http();
    compile_bundle("app.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch https://api.example.test".into()])
        .bytes
}

#[test]
fn a_prepared_http_update_needs_the_installed_transport() {
    let http = http_module();
    let (f, bootstrap) = ios_fixture();
    let plan = titled("label");
    let plain = module(&["label"]);
    let assets = |code| {
        [
            ("evolution.json", STATE),
            ("hello.plan", &plan[..]),
            ("app.ibc", code),
        ]
    };
    let pair = signed(&f, &bootstrap, &assets(&plain), &assets(&http));
    assert_eq!(check(&pair, None).verdict, Verdict::Pass);
    let mut record = release_record(&plan, &bootstrap, true);
    record.reads_script = true;
    for linked in [Some(false), Some(true), None] {
        record.app_http = linked;
        let raw = serde_json::to_vec(&record).unwrap();
        let out = check(&pair, Some(&raw));
        if linked == Some(false) {
            assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
            assert!(out.findings[0].message.contains("exact:http"), "{out:?}");
        } else {
            assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            assert_eq!(
                out.text.contains("exact:http"),
                linked.is_none(),
                "{}",
                out.text
            );
            if linked.is_none() {
                assert_eq!(out.result["ios_http"]["status"], "not checked");
            }
        }
    }
}

#[test]
fn a_style_refusal_keeps_the_script_notes() {
    let (f, bootstrap) = ios_fixture();
    let plan = titled("label");
    let source = "component App:\n  resource title = label() as shape string else empty()\n  view:\n    text title padding-top=\"env(safe-area-inset-top)\"";
    let inset = contract::compile(source).unwrap().encode();
    let (plain, http) = (module(&["label"]), http_module());
    let assets = |plan, code| {
        [
            ("evolution.json", STATE),
            ("hello.plan", plan),
            ("app.ibc", code),
        ]
    };
    let pair = signed(
        &f,
        &bootstrap,
        &assets(&plan, &plain),
        &assets(&inset, &http),
    );
    let mut record = release_record(&plan, &bootstrap, false);
    record.app_http = None;
    let out = check(&pair, Some(&serde_json::to_vec(&record).unwrap()));
    assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
    assert!(out.findings[0].message.contains("padding-top"), "{out:?}");
    assert_eq!(out.result["ios_http"]["status"], "not checked", "{out:?}");
    assert!(out.text.contains("exact:http"), "{}", out.text);
    assert_eq!(out.result["ios_compiled"]["status"], "not checked");
}

/// A variant with live Rust queries and its own delivery file could ship before its build
/// refused the pair. Its releases have no `app.ibc`.
#[test]
fn the_release_in_the_app_shows_whether_linked_code_answers_the_plan() {
    let (f, bootstrap) = ios_fixture();
    let (plan, other) = (titled("label"), titled("heading"));
    let code = module(&["label"]);
    for (scripted, next, refusal) in [
        (false, &plan, None),
        (false, &other, Some("heading")),
        (true, &plan, Some("label")),
    ] {
        let mut prior = vec![("evolution.json", STATE), ("hello.plan", &plan[..])];
        if scripted {
            prior.push(("app.ibc", &code));
        }
        let update = [("evolution.json", STATE), ("hello.plan", &next[..])];
        let out = check(&signed(&f, &bootstrap, &prior, &update), None);
        let Some(name) = refusal else {
            assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            continue;
        };
        assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
        let why = &out.findings[0].message;
        assert!(why.contains(name) && why.contains("omits app.ibc"), "{why}");
    }
}

#[cfg(unix)]
#[test]
fn a_second_ios_route_keeps_the_first_routes_notes() {
    let (mut f, bootstrap) = ios_fixture();
    let plan = contract::compile(&PANEL.replace(
        "  view:",
        "  resource title = label() as shape string\n  view:",
    ))
    .unwrap()
    .encode();
    let record = record_without_reader_names(&plan, &bootstrap, true);
    let http = http_module();
    let assets = [
        ("evolution.json", STATE),
        ("hello.plan", &plan),
        ("app.ibc", &http),
    ];
    let ios = signed(&f, &bootstrap, &assets, &assets);
    f.root.channel = "preview".into();
    let mut other: serde_json::Value = serde_json::from_slice(&bootstrap).unwrap();
    other["origin"] = "https://updates.example/live/preview.json".into();
    other["channel"] = "preview".into();
    other["root_text"] = String::from_utf8(f.bootstrap().root_bytes).unwrap().into();
    let mut preview = signed(&f, other.to_string().as_bytes(), &assets, &assets);
    for (path, _) in &mut preview.files {
        *path = format!("preview/{path}");
    }
    let mut files = ios.inputs();
    files.extend(preview.inputs());
    files.push(("App.app/App", b"release"));
    files.push(("linked-expressions.json", &record));
    files.push(("fleet.json", br#"[
        {"route":"ios","bootstrap":"delivery.json","recovery":"prior/update.json"},
        {"route":"preview","bootstrap":"preview/delivery.json","recovery":"preview/prior/update.json"}
    ]"#));
    files.push((
        "set.json",
        br#"{"fleet":"fleet.json","changes":[
        {"route":"ios","candidate":"next/update.json"},
        {"route":"preview","candidate":"preview/next/update.json"}
    ],"exclude":[]}"#,
    ));
    let cmd = format!(
        "exact push --set set.json --out origin --check {}",
        selected_build(&record)
    );
    let (out, _) = run(&cmd, &files);
    let why = &out.findings[0].message;
    assert!(
        why.contains("route preview") && why.contains("Bootstrap digest mismatch"),
        "{why}"
    );
    assert_eq!(out.result["ios_http"]["routes"], serde_json::json!(["ios"]));
    assert_eq!(
        out.result["ios_compiled"]["routes"],
        serde_json::json!(["ios"])
    );
    let note = "route ios: View element 0, display";
    assert!(out.text.contains(note), "{out:?}");
    assert!(out.result["ios_styles"]["unrecorded"][0]
        .as_str()
        .unwrap()
        .contains(note));
}

#[test]
fn a_computed_picture_checks_the_candidate_bytes_when_the_name_has_no_extension() {
    let (f, bootstrap) = ios_fixture();
    let plan = contract::compile(
        r#"component App:
  state name = ""
  action edit(v: string):
    name = v
  view:
    column:
      input value=name input=edit aria-label="Image"
      image (name)
"#,
    )
    .unwrap()
    .encode();
    let prior = [("evolution.json", STATE), ("hello.plan", plan.as_slice())];
    for (bytes, picture) in [(b"notes".as_slice(), false), (b"\x89PNG\r\n\x1a\n", true)] {
        let next = [prior[0], prior[1], ("assets/cover", bytes)];
        let out = check(&signed(&f, &bootstrap, &prior, &next), None);
        if picture {
            assert!(
                out.findings
                    .iter()
                    .any(|d| d.message.contains("assets/cover")
                        && d.message.contains("host.ios.v1.pictures")),
                "{out:?}"
            );
        } else {
            assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
        }
    }
}

fn source_check(raw: &[u8], boot: &[u8], files: &[(&str, &[u8])]) -> exact_op::Envelope {
    let mut files = files.to_vec();
    files.extend([
        ("App.app/App", b"release".as_slice()),
        ("App.app/delivery.json", boot),
        ("linked-expressions.json", raw),
    ]);
    let pin = encode_hex(blob(raw).sha256);
    run(
        &format!("exact push ios --check --against {pin}:App.app/App"),
        &files,
    )
    .0
}

fn compiled_build(
    base: &[u8],
    app: &std::path::Path,
) -> (
    super::Fixture,
    String,
    exact_apple_tool::build::delivery::BuildRecord,
) {
    let (mut f, bootstrap) = ios_fixture();
    let mut boot: serde_json::Value = serde_json::from_slice(&bootstrap).unwrap();
    let digest = exact_library_build::delivery_digest(
        app,
        exact_library_build::Host::Ios,
        &exact_plan::Plan::decode(base).unwrap(),
        &serde_json::json!({}),
    )
    .unwrap()
    .unwrap();
    f.envelope
        .linked_capabilities
        .insert(format!("{}{digest}", exact_delivery::IOS_APP_CODE));
    boot["linked_capabilities"] = serde_json::json!(f.envelope.linked_capabilities);
    let boot = boot.to_string();
    let mut record = release_record(base, boot.as_bytes(), true);
    record.compiled_sources =
        Some(exact_library_build::sources(app, exact_library_build::Host::Ios).unwrap());
    (f, boot, record)
}

#[test]
fn a_compiled_only_build_checks_calls_even_when_the_update_includes_a_script() {
    let base = titled("label");
    let compiled = b"EXACT_EXPORT(App, label);";
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.c"), compiled).unwrap();
    let (f, boot, record) = compiled_build(&base, app.path());
    let raw = serde_json::to_vec(&record).unwrap();
    let prior = [("evolution.json", STATE), ("hello.plan", &base)];
    let bytes = module(&["heading"]);
    for name in ["label", "heading"] {
        let next = titled(name);
        let source = titled_source(name);
        let assets = [
            ("evolution.json", STATE),
            ("hello.plan", &next),
            ("app.ibc", &bytes),
        ];
        let prepared = check(&signed(&f, boot.as_bytes(), &prior, &assets), Some(&raw));
        let files = [
            ("app.contract", source.as_bytes()),
            ("app.c", compiled.as_slice()),
            ("app.ibc", &bytes),
        ];
        for out in [prepared, source_check(&raw, boot.as_bytes(), &files)] {
            if name == "label" {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            } else {
                assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                assert!(
                    out.findings[0]
                        .message
                        .contains("compiled function `heading`"),
                    "{out:?}"
                );
            }
        }
    }
}

const MIXED: &str = "component App:
  resource native = caption() as shape string
  resource title = label() as shape string
  view:
    column:
      text native
      text title
";

#[test]
fn a_mixed_update_must_answer_each_call_on_the_selected_build() {
    let source = MIXED;
    let plan = |s: &str| contract::compile(s).unwrap().encode();
    let base = plan(source);
    let compiled = b"EXACT_EXPORT(App, caption, unused);\n";
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.c"), compiled).unwrap();
    let (f, boot, mut record) = compiled_build(&base, app.path());
    record.reads_script = true;
    let raw = serde_json::to_vec(&record).unwrap();
    record.compiled_sources = None;
    let old = serde_json::to_vec(&record).unwrap();
    let code = module(&["label"]);
    let prior = [
        ("evolution.json", STATE),
        ("hello.plan", &base),
        ("app.ibc", &code),
    ];
    for (change, functions, library, accepted) in [
        ("label", &["label"][..], compiled.as_slice(), true),
        ("heading", &["label"][..], compiled, false),
        ("heading", &["heading", "label"][..], compiled, true),
        (
            "heading",
            &["label"][..],
            b"EXACT_EXPORT(App, caption, heading);",
            false,
        ),
    ] {
        let changed = source.replace("label", change);
        let next = plan(&changed);
        let bytes = module(functions);
        let assets = [
            ("evolution.json", STATE),
            ("hello.plan", &next),
            ("app.ibc", &bytes),
        ];
        let pair = signed(&f, boot.as_bytes(), &prior, &assets);
        let prepared = check(&pair, Some(&raw));
        let files = [
            ("app.contract", changed.as_bytes()),
            ("app.c", library),
            ("app.ibc", &bytes),
        ];
        let source = source_check(&raw, boot.as_bytes(), &files);
        // The TypeScript compiler rejects extra exports in source.
        let ts = script(&functions[..1]);
        let authored = source_check(
            &raw,
            boot.as_bytes(),
            &[files[0], files[1], ("app.ts", ts.as_bytes())],
        );
        for out in [prepared, source, authored] {
            if accepted {
                assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            } else {
                assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                assert!(out.findings[0].message.contains("heading"), "{out:?}");
            }
        }
        if !accepted && library == compiled {
            for older in [
                check(&pair, Some(&old)),
                source_check(&old, boot.as_bytes(), &files),
            ] {
                assert_eq!(older.verdict, Verdict::Pass, "{older:?}");
                assert_eq!(older.result["ios_compiled"]["status"], "not checked");
            }
        }
    }
}

#[test]
fn an_account_build_checks_the_plan_inside_the_signed_envelope() {
    use exact_apple_tool::build::delivery::{BuildRecord, LinkedValues};
    let (f, boot) = ios_fixture();
    let app = exact_apple_tool::root().join("contract/tests/fixtures/account");
    let manifest = std::fs::read(app.join("app.json")).unwrap();
    let source = std::fs::read_to_string(app.join("app.contract")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.json"), &manifest).unwrap();
    let entry = dir.path().join("app.contract");
    let compile = |text: &str| {
        std::fs::write(&entry, text).unwrap();
        let contract::PortCompiled::Collection(app) =
            contract::compile_path_ported_for_target(&entry, "ios").unwrap()
        else {
            panic!()
        };
        app
    };
    let source = source
        .replace("  view:", "  state count = 12345\n  view:")
        .replace(
            "    column:",
            r#"    column:
      text formatNumber(count, "decimal")"#,
        );
    let base = compile(&source);
    let records = [false, true].map(|any| {
        let links = LinkedValues::account(base.plan.plan(), any).unwrap();
        let mut record = BuildRecord::new(b"release", Some(&boot), links);
        record.compiled_sources = Some(vec![]);
        serde_json::to_vec(&record).unwrap()
    });
    let prior = [("evolution.json", STATE), ("origin.plan", &base.envelope)];
    for (element, missing) in [
        ("text \"Updated\"", None),
        (
            r#"text "123" -exact-content-transition="numeric""#,
            Some("archive.numerals"),
        ),
        (
            r#"text "Title" -exact-max-text-size="large""#,
            Some("archive.text-size-limit"),
        ),
        (
            r#"text "Tint" accent-color="red" color="AccentColor""#,
            Some("archive.accent-roles"),
        ),
        ("input aria-label=\"Name\"", Some("node.TextInput")),
        (r#"text formatDate(count, 0, "month")"#, Some("dates")),
        (r#"text formatNumber(count, "file")"#, Some("file-sizes")),
    ] {
        let candidate = source.replace("    column:", &format!("    column:\n      {element}"));
        let next = compile(&candidate);
        let assets = [("evolution.json", STATE), ("origin.plan", &next.envelope)];
        let pair = signed(&f, &boot, &prior, &assets);
        let both = |raw: &[u8]| {
            [
                check(&pair, Some(raw)),
                source_check(
                    raw,
                    &boot,
                    &[
                        ("app.contract", candidate.as_bytes()),
                        ("app.json", &manifest),
                    ],
                ),
            ]
        };
        if missing == Some("archive.numerals") {
            let mut old: serde_json::Value = serde_json::from_slice(&records[0]).unwrap();
            old["links"].as_object_mut().unwrap().remove("readers");
            for out in both(&serde_json::to_vec(&old).unwrap()) {
                assert_eq!(out.result["ios_kinds"]["status"], "not checked", "{out:?}");
                assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
                let why = &out.findings[0].message;
                assert!(
                    why.contains("not checked") && why.contains("archive.numerals"),
                    "{why}"
                );
                assert!(!why.contains("kind-unlinked"), "{why}");
            }
        }
        for (any, raw) in [false, true].into_iter().zip(&records) {
            for out in both(raw) {
                if let Some(kind) =
                    missing.filter(|kind| !any || !matches!(*kind, "dates" | "file-sizes"))
                {
                    assert_eq!(out.verdict, Verdict::Findings, "{kind}: {out:?}");
                    assert!(out.findings[0].message.contains(kind), "{out:?}");
                } else {
                    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
                    assert_eq!(
                        out.result["ios_expressions"]["scope"],
                        "origin.plan evaluator instructions"
                    );
                }
            }
        }
    }
}

#[test]
fn a_source_http_update_needs_the_installed_transport() {
    let (_, boot) = ios_fixture();
    let mut record = release_record(&titled("label"), &boot, true);
    record.compiled_sources = Some(vec![]);
    record.reads_script = true;
    let source = titled_source("label");
    let files = [
        ("app.contract", source.as_bytes()),
        ("app.json", br#"{"app":{"id":"org.example.test","name":"Test"}}"#),
        ("app.ts", br#"import { fetch } from "exact:http";
export const grants = "net.fetch https://api.example.test";
export async function label() { return String((await fetch("https://api.example.test", {})).status); }"#),
    ];
    for linked in [Some(true), Some(false), None] {
        record.app_http = linked;
        let out = source_check(&serde_json::to_vec(&record).unwrap(), &boot, &files);
        if linked == Some(false) {
            assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
            assert!(out.findings[0].message.contains("exact:http"), "{out:?}");
        } else {
            assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
            assert_eq!(
                out.result["ios_http"]["status"] == "not checked",
                linked.is_none()
            );
        }
    }
}

#[test]
fn both_push_checks_bind_direct_calls_even_after_removing_the_last_script_call() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = MIXED;
    let library = b"exact_app::export!(App: caption; cost);\nfn cost() -> f64 { 1.0 }\n";
    let ts = br#"import { cost } from "exact:app";
import { fetch } from "exact:http";
export const grants = "net.fetch https://api.example.test";
export async function label() { return String(cost() + (await fetch("https://api.example.test", {})).status); }"#;
    let entry = app.join("app.contract");
    std::fs::write(&entry, source).unwrap();
    std::fs::write(app.join("app.rs"), library).unwrap();
    std::fs::write(app.join("app.ts"), ts).unwrap();
    let contract::PortCompiled::Ordinary(plan, map) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    let bytes = exact_apple_tool::build::resolve_app_bytecode(app, &plan, &map, false, false)
        .unwrap()
        .unwrap();
    let base = plan.encode();
    let (f, boot, mut record) = compiled_build(&base, app);
    let boot = boot.as_bytes();
    record.reads_script = true;
    let cost = exact_library_build::direct::inspect(app, exact_library_build::Host::Ios)
        .unwrap()
        .functions[0]
        .digest();
    let prior = [
        ("evolution.json", STATE),
        ("hello.plan", &base),
        ("app.ibc", &bytes),
    ];
    let native = source
        .replace("  resource title = label() as shape string\n", "")
        .replace("      text title\n", "");
    let removed = source_check(
        &serde_json::to_vec(&record).unwrap(),
        boot,
        &[
            ("app.contract", native.as_bytes()),
            ("app.rs", library),
            ("app.ts", ts),
        ],
    );
    assert!(
        removed
            .findings
            .iter()
            .any(|f| f.message.contains("app.ibc")),
        "{removed:?}"
    );
    for (contract, file, body) in [
        (source, "app.ts", ts.as_slice()),
        (&native, "app.ibc", &bytes),
    ] {
        let next = contract::compile(contract).unwrap().encode();
        let assets = [
            ("evolution.json", STATE),
            ("hello.plan", &next),
            ("app.ibc", &bytes),
        ];
        let pair = signed(&f, boot, &prior, &assets);
        let files = [
            ("app.contract", contract.as_bytes()),
            ("app.rs", library.as_slice()),
            (file, body),
        ];
        for (signature, http, reason) in [
            (Some(cost.clone()), true, None),
            (None, true, Some("cost")),
            (Some("0".repeat(64)), true, Some("types")),
            (Some(cost.clone()), false, Some("exact:http")),
        ] {
            record.app_http = Some(http);
            record.direct_functions = signature.map(|digest| vec![("cost".into(), digest)]);
            let raw = serde_json::to_vec(&record).unwrap();
            for out in [check(&pair, Some(&raw)), source_check(&raw, boot, &files)] {
                if let Some(reason) = reason {
                    assert_eq!(out.verdict, Verdict::Findings, "{file}: {out:?}");
                    assert!(out.findings[0].message.contains(reason), "{file}: {out:?}");
                } else {
                    assert_eq!(out.verdict, Verdict::Pass, "{file}: {out:?}");
                }
            }
        }
    }

    // Even a plan without calls can ship a module that imports the library.
    record.compiled_sources = None;
    record.direct_functions = None;
    record.app_http = Some(true);
    let raw = serde_json::to_vec(&record).unwrap();
    let empty = "component App:\n  view:\n    column:\n      text \"Ready\"\n";
    let files = [
        ("app.contract", empty.as_bytes()),
        ("app.rs", library.as_slice()),
        ("app.ibc", &bytes),
    ];
    let next = contract::compile(empty).unwrap().encode();
    let assets = [prior[0], ("hello.plan", &next), prior[2]];
    let pair = signed(&f, boot, &prior, &assets);
    for out in [check(&pair, Some(&raw)), source_check(&raw, boot, &files)] {
        assert_eq!(
            out.result["ios_compiled"]["status"], "not checked",
            "{out:?}"
        );
    }
}

#[test]
fn an_older_binary_names_the_picture_it_cannot_replace() {
    let (f, bootstrap) = ios_fixture();
    let plan = contract::compile("component App:\n  view:\n    image \".//assets/mark.png\"\n")
        .unwrap()
        .encode();
    let prior = [("evolution.json", STATE), ("hello.plan", plan.as_slice())];
    let next = [
        prior[0],
        prior[1],
        ("assets/another.png", b"unrelated".as_slice()),
        ("assets/mark.png", b"blue".as_slice()),
    ];
    let mut pair = signed(&f, &bootstrap, &prior, &next);
    let (_, candidate) = pair
        .files
        .iter_mut()
        .find(|(name, _)| name == "next/manifest.json")
        .unwrap();
    let mut manifest: exact_delivery::BundleManifest = serde_json::from_slice(candidate).unwrap();
    manifest
        .linked_capabilities
        .insert("host.ios.v1.pictures".into());
    *candidate = serde_json::to_vec(&manifest).unwrap();
    let out = check(&pair, None);
    let reason = &out.findings[0].message;
    assert!(
        reason.contains("assets/mark.png") && reason.contains("host.ios.v1.pictures"),
        "{reason}"
    );
    assert!(!reason.contains("another.png"), "{reason}");
}

#[test]
fn a_source_check_compares_pictures_with_the_archived_app() {
    let (_, bootstrap) = ios_fixture();
    let source = "component App:\n  view:\n    image \"assets/mark.png\" alt=\"Before\"\n";
    let plan = contract::compile(source).unwrap().encode();
    let raw = serde_json::to_vec(&release_record(&plan, &bootstrap, true)).unwrap();
    let mark = include_bytes!("../../../apple/tool/tests/navigation/panes/assets/mark.png");
    let updated = source.replace("Before", "After");
    let check = |picture: &[u8]| {
        source_check(
            &raw,
            &bootstrap,
            &[
                ("app.contract", updated.as_bytes()),
                ("assets/mark.png", picture),
                ("App.app/assets/mark.png", mark),
                ("App.app/hello.plan", &plan),
            ],
        )
    };
    let out = check(mark);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let mut changed = *mark;
    changed[0] ^= 1;
    let out = check(&changed);
    assert_ne!(out.verdict, Verdict::Pass);
    let why = format!("{:?}", out.findings);
    assert!(
        why.contains("assets/mark.png") && why.contains("host.ios.v1.pictures"),
        "{why}"
    );
}

#[test]
fn an_unread_plan_keeps_every_picture_reader_it_lists() {
    let (f, bootstrap) = ios_fixture();
    let prior = [("evolution.json", STATE), ("hello.plan", b"old".as_slice())];
    let next = [
        prior[0],
        ("hello.plan", b"another format".as_slice()),
        ("assets/mark.png", b"blue".as_slice()),
    ];
    let mut pair = signed(&f, &bootstrap, &prior, &next);
    assert_eq!(check(&pair, None).verdict, Verdict::Pass);
    let (_, candidate) = pair
        .files
        .iter_mut()
        .find(|(name, _)| name == "next/manifest.json")
        .unwrap();
    let mut manifest: exact_delivery::BundleManifest = serde_json::from_slice(candidate).unwrap();
    let reader = exact_delivery::prepare::IOS_PICTURES;
    manifest.linked_capabilities.insert(reader.into());
    *candidate = serde_json::to_vec(&manifest).unwrap();
    let out = check(&pair, None);
    assert_ne!(out.verdict, Verdict::Pass, "{out:?}");
    assert!(out.findings[0].message.contains(reader), "{out:?}");
    assert!(out.result["manifest_sha256"].is_null(), "{out:?}");
}
