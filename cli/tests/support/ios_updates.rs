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
    let plan = contract::compile(
        "component App:\n  resource title = label() as shape string\n  view:\n    text title\n",
    )
    .unwrap()
    .encode();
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
        let pair = signed(
            &f,
            boot.to_string().as_bytes(),
            &assets(if linked { &kept } else { &plain }),
            &assets(bytes),
        );
        let out = check(&pair, None);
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

fn titled(call: &str) -> Vec<u8> {
    let source = format!(
        "component App:\n  resource title = {call}() as shape string else empty()\n  view:\n    text title"
    );
    contract::compile(&source).unwrap().encode()
}

fn module(functions: &[&str]) -> Vec<u8> {
    let source: String = functions
        .iter()
        .map(|name| format!("export function {name}() {{return 'Today'}}\n"))
        .collect();
    exact_js_ibex_compile::compile_module("app.ts", &source)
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
    let plain = contract::compile("component App:\n  view:\n    text \"Today\"\n")
        .unwrap()
        .encode();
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
        let out = check(&pair, Some(&raw));
        if reads && !brings {
            assert_eq!(out.verdict, Verdict::Findings, "{out:?}");
            assert!(out.findings[0].message.contains("app.ibc"), "{out:?}");
        } else {
            assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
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
fn a_style_refusal_keeps_the_http_note() {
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
    let plan = contract::compile(PANEL).unwrap().encode();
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
