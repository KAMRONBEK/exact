use crate::{build, Build};
use std::{fs, path::Path};

const RESOURCE: &str = "resource answer = countLetters(\"aaaaaabc\") as shape number";

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../apps/web-fixture/data"
    ))
}

fn publish(app: &Path, out: &Path, development: bool) -> exact_op::Envelope {
    build(&Build {
        app: app.into(),
        out: out.into(),
        development,
        fragment: None,
    })
}

fn copy_fixture(app: &Path, declaration: &str) {
    fs::create_dir(app).unwrap();
    for file in ["app.json", "app.ts"] {
        fs::copy(fixture().join(file), app.join(file)).unwrap();
    }
    let contract = fs::read_to_string(fixture().join("app.contract")).unwrap();
    assert_eq!(contract.matches(RESOURCE).count(), 1);
    fs::write(
        app.join("app.contract"),
        contract.replacen(RESOURCE, declaration, 1),
    )
    .unwrap();
}

fn refused(result: &exact_op::Envelope, id: &str, detail: &str, out: &Path) {
    assert_ne!(result.exit_code, 0, "unexpected publication");
    assert!(
        result.findings.iter().any(|finding| finding.id == id
            && finding.message.contains(detail)
            && finding.range.is_some()),
        "{:?}",
        result.findings
    );
    assert!(!out.exists(), "a refused build created its destination");
}

#[test]
#[ignore = "exports the source-free control for the main-thread trial"]
fn app_data_trial_control() {
    let control = std::path::PathBuf::from(std::env::var_os("EXACT_APP_DATA_TRIAL").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("control");
    copy_fixture(&app, "derive answer = 0");
    let result = publish(&app, &control, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let expected = ["404.html", "answer/index.html", "index.html"];
    let rows = result.result["files"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["file"].as_str().unwrap())
            .collect::<Vec<_>>(),
        expected
    );
    for file in expected {
        let html = fs::read_to_string(control.join(file)).unwrap();
        assert!(!html.contains("<script"), "{file}");
        let row = rows.iter().find(|row| row["file"] == file).unwrap();
        println!("{row}");
    }
}

#[test]
fn seeded_source_free_publication_has_no_app_source_refusal() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("control");
    copy_fixture(&app, "derive answer = 0");
    let out = temp.path().join("accepted");
    let result = publish(&app, &out, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert!(out.join("answer/index.html").is_file());
}

const SPECIALIZATION: &str = "App source countLetters cannot be specialised";
const CARRIER: &str = "App source countLetters needs a carrier";
const MODULE: &str = include_str!("../../apps/web-fixture/data/app.ts");

fn answer_is(html: &str, expected: u32) -> bool {
    html.contains(&format!("data-testid=\"data-answer\">{expected}</div>"))
}

#[test]
fn app_data_publication_specializes_equal_arguments() {
    let temp = tempfile::tempdir().unwrap();
    for (mode, development) in [("release", false), ("development", true)] {
        let control = temp.path().join(format!("source-free-{mode}"));
        let answer = if development { 6 } else { 0 };
        let constant = format!("derive answer = {answer}");
        // Keep the development reader's source offsets comparable.
        copy_fixture(
            &control,
            &format!("{constant:width$}", width = RESOURCE.len()),
        );
        let static_site = temp.path().join(format!("control-{mode}"));
        let source_free = publish(&control, &static_site, development);
        assert_eq!(source_free.exit_code, 0, "{:?}", source_free.findings);
        let out = temp.path().join(mode);
        let result = publish(fixture(), &out, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = fs::read_to_string(out.join("answer/index.html")).unwrap();
        assert!(answer_is(&html, 6), "{html}");
        let files = result.result["files"].as_array().unwrap();
        let mut expected = vec!["404.html", "answer/index.html", "index.html"];
        if development {
            expected.insert(3, "provenance.json");
        }
        assert_eq!(
            files
                .iter()
                .map(|file| file["file"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        for path in ["index.html", "404.html"] {
            let published = fs::read_to_string(out.join(path)).unwrap();
            let expected = fs::read_to_string(static_site.join(path)).unwrap();
            let difference = published
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b);
            assert!(
                difference.is_none() && published.len() == expected.len(),
                "{mode}/{path} differs at {difference:?}, {} vs {} bytes",
                published.len(),
                expected.len()
            );
        }
        if !development {
            assert!(!html.contains("<script"), "{html}");
            let limit: toml::Table =
                toml::from_str(include_str!("../ratchets/app_data.toml")).unwrap();
            let row = &limit["app_data"];
            for key in ["raw", "brotli"] {
                let total: u64 = files.iter().map(|file| file[key].as_u64().unwrap()).sum();
                assert!(
                    total <= row[key].as_integer().unwrap() as u64,
                    "{key}: {total}"
                );
            }
            assert_eq!(row["script"].as_integer(), Some(0));
            println!("APP_DATA_PUBLICATION {files:?}");
        }
    }
}

#[test]
fn app_data_refuses_ineligible_functions_and_carried_calls_by_name() {
    let temp = tempfile::tempdir().unwrap();
    for (index, module) in [
        format!("import './read-clock.ts';\n{MODULE}"),
        format!("const boot = Date.now();\n{MODULE}"),
        MODULE.replace("return total;", "return total + Date.now();"),
        MODULE.replace("return total;", "return total + Math.random();"),
        MODULE.replace("return total;", "return total + localStorage.length;"),
        MODULE.replace("return total;", "fetch('/rows'); return total;"),
        MODULE.replace(
            "return total;",
            "navigator.credentials.get({}); return total;",
        ),
        format!(
            "let last = 0;\n{}",
            MODULE.replace("return total;", "return last += total;")
        ),
        format!("/* {MODULE} */\nexport function countLetters() {{ return Date.now(); }}"),
    ]
    .into_iter()
    .enumerate()
    {
        let app = temp.path().join(format!("ineligible-{index}"));
        copy_fixture(&app, RESOURCE);
        fs::write(app.join("read-clock.ts"), "Date.now();").unwrap();
        fs::write(app.join("app.ts"), module).unwrap();
        for development in [false, true] {
            let out = temp.path().join("refused");
            refused(
                &publish(&app, &out, development),
                "web.static-required",
                SPECIALIZATION,
                &out,
            );
        }
    }
    for (index, declaration) in [
        r#"resource answer = countLetters(searchParam(top(nav), "q")) as shape number"#,
        "state text = \"aaaaaabc\"\n  action write(newText: string)\n    text = newText\n  resource answer = countLetters(text) as shape number",
        "action refreshAnswer\n    refresh answer\n  resource answer = countLetters(\"aaaaaabc\") as shape number",
    ].into_iter().enumerate() {
        let app = temp.path().join(format!("variable-{index}"));
        copy_fixture(&app, declaration);
        for development in [false, true] {
            let out = temp.path().join("refused");
            refused(&publish(&app, &out, development), "web.static-required", CARRIER, &out);
        }
    }
}

#[test]
fn seeded_app_data_bakes_the_module_answer_and_keeps_a_previous_publication() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("changed-module");
    copy_fixture(&app, RESOURCE);
    let initial_out = temp.path().join("initial");
    let original = publish(&app, &initial_out, false);
    assert_eq!(original.exit_code, 0, "{:?}", original.findings);
    let before = fs::read(initial_out.join("answer/index.html")).unwrap();
    assert_eq!(MODULE.matches("=== 97").count(), 1);
    fs::write(app.join("app.ts"), MODULE.replacen("=== 97", "=== 98", 1)).unwrap();
    let changed_out = temp.path().join("changed");
    let changed = publish(&app, &changed_out, false);
    assert_eq!(changed.exit_code, 0, "{:?}", changed.findings);
    let html = fs::read_to_string(changed_out.join("answer/index.html")).unwrap();
    assert!(answer_is(&html, 1));
    assert!(
        !answer_is(&html, 6),
        "wrong-answer seed escaped the publication assertion"
    );
    assert_ne!(
        original.receipt.input["inputs_sha256"],
        changed.receipt.input["inputs_sha256"]
    );
    fs::write(
        app.join("app.ts"),
        "export function countLetters() { return Date.now(); }",
    )
    .unwrap();
    assert_ne!(publish(&app, &initial_out, false).exit_code, 0);
    assert_eq!(
        fs::read(initial_out.join("answer/index.html")).unwrap(),
        before
    );
    fs::write(app.join("app.ts"), MODULE).unwrap();
    let aborted = publish(&app, &initial_out, false);
    assert!(aborted
        .findings
        .iter()
        .any(|d| d.message.contains("Output already exists")));
    assert_eq!(
        fs::read(initial_out.join("answer/index.html")).unwrap(),
        before
    );
}

#[test]
#[ignore = "exports the actual development and release documents for the browser check"]
fn app_data_browser_publications() {
    let root = std::path::PathBuf::from(std::env::var_os("EXACT_APP_DATA_PRODUCT").unwrap());
    for (mode, development) in [("release", false), ("development", true)] {
        let result = publish(fixture(), &root.join(mode), development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    }
}

#[test]
fn app_data_projects_settled_status_and_leaves_authored_text_alone() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("status");
    copy_fixture(&app, RESOURCE);
    let path = app.join("app.contract");
    let contract = fs::read_to_string(&path).unwrap();
    let at = "        link href=path(\"quiet\")";
    assert_eq!(contract.matches(at).count(), 1);
    let status = r#"        text "export function countLetters" testId="authored-module-text"
        text `${current(answer)}:${pending(answer)}:${failed(answer)}` testId="settled-status"
"#;
    fs::write(&path, contract.replacen(at, &format!("{status}{at}"), 1)).unwrap();
    for development in [false, true] {
        let out = temp.path().join(if development {
            "development"
        } else {
            "release"
        });
        let result = publish(&app, &out, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = fs::read_to_string(out.join("answer/index.html")).unwrap();
        assert!(html.contains("true:false:false"));
        assert!(html.contains("export function countLetters"));
    }
}

fn rust_fixture_source() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../apps/web-fixture/data-rust"
    ))
}

fn rust_fixture(app: &Path) {
    fs::create_dir(app).unwrap();
    for file in ["app.contract", "app.json", "app.rs"] {
        fs::copy(rust_fixture_source().join(file), app.join(file)).unwrap();
    }
}

#[test]
fn rust_app_data_publishes_the_typescript_content_in_both_modes() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("data");
    rust_fixture(&app);
    // Keep the app identity and source offsets equal for development HTML.
    for development in [false, true] {
        let mode = usize::from(development);
        let ts = temp.path().join(format!("ts-{mode}"));
        let rust = temp.path().join(format!("rust-{mode}"));
        let reference = publish(fixture(), &ts, development);
        assert_eq!(reference.exit_code, 0, "{:?}", reference.findings);
        let result = publish(&app, &rust, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        for file in ["index.html", "404.html", "answer/index.html"] {
            let expected = fs::read(ts.join(file)).unwrap();
            assert_eq!(fs::read(rust.join(file)).unwrap(), expected, "{file}");
        }
        if !development {
            assert!(!fs::read_to_string(rust.join("answer/index.html"))
                .unwrap()
                .contains("<script"));
        }
    }
}

fn replace_one(text: &str, anchor: &str, replacement: &str) -> String {
    assert_eq!(text.matches(anchor).count(), 1, "anchor {anchor:?}");
    text.replacen(anchor, replacement, 1)
}

#[test]
fn seeded_rust_app_data_refuses_requests_clock_history_and_type_mismatch() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("data");
    rust_fixture(&app);
    let source = app.join("app.rs");
    let entry = app.join("app.contract");
    let original_rust = fs::read_to_string(&source).unwrap();
    let original_contract = fs::read_to_string(&entry).unwrap();

    let request = r#"use exact_app::{http, Error};
exact_app::export!(Letters: makeRequest);
#[derive(Default)]
struct Letters;
impl Letters {
    async fn make_request(&self, _text: String) -> Result<f64, Error> {
        let _ = http::get("https://example.test/rows").send().await;
        Ok(0.0)
    }
}
"#;
    let clock = r#"use exact_app::Error;
exact_app::export!(Letters: readClock);
#[derive(Default)]
struct Letters;
impl Letters {
    async fn read_clock(&self, _text: String) -> Result<f64, Error> {
        let _ = std::time::SystemTime::now();
        Ok(0.0)
    }
}
"#;
    let counter = r#"use exact_app::Error;
use std::cell::Cell;
exact_app::export!(Letters: privateCounter);
#[derive(Default)]
struct Letters {
    seen: Cell<u32>,
}
impl Letters {
    async fn private_counter(&self, _text: String) -> Result<f64, Error> {
        let n = self.seen.get();
        self.seen.set(n + 1);
        Ok(f64::from(n))
    }
}
"#;
    for (name, rust, shape, reason) in [
        ("makeRequest", request, "number", "request"),
        ("readClock", clock, "number", "clock"),
        ("privateCounter", counter, "number", "state"),
    ] {
        fs::write(&source, rust).unwrap();
        let declaration = format!("resource answer = {name}(\"aaaaaabc\") as shape {shape}");
        fs::write(
            &entry,
            replace_one(&original_contract, RESOURCE, &declaration),
        )
        .unwrap();
        for development in [false, true] {
            let out = temp.path().join("refused");
            let result = publish(&app, &out, development);
            assert_ne!(result.exit_code, 0, "{name}");
            assert!(!out.exists(), "{name}");
            assert!(
                result
                    .findings
                    .iter()
                    .any(|d| d.message.to_ascii_lowercase().contains(reason)),
                "{name}: {:?}",
                result.findings
            );
        }
    }

    fs::write(&entry, &original_contract).unwrap();
    fs::write(&source, &original_rust).unwrap();
    let out = temp.path().join("kept");
    let original = publish(&app, &out, false);
    assert_eq!(original.exit_code, 0, "{:?}", original.findings);
    let files = ["answer/index.html", "index.html", "404.html"];
    let before = files.map(|name| fs::read(out.join(name)).unwrap());
    fs::write(
        &source,
        counter
            .replace("privateCounter", "countLetters")
            .replace("private_counter", "count_letters"),
    )
    .unwrap();
    let refused = publish(&app, &out, false);
    assert_ne!(refused.exit_code, 0);
    assert_eq!(files.map(|name| fs::read(out.join(name)).unwrap()), before);

    fs::write(&source, &original_rust).unwrap();
    let aborted = publish(&app, &out, false);
    assert!(aborted
        .findings
        .iter()
        .any(|d| d.message.contains("Output already exists")));
    assert_eq!(files.map(|name| fs::read(out.join(name)).unwrap()), before);
}

#[test]
#[ignore = "exports actual Rust publications for the browser check"]
fn rust_app_data_exports_browser_publications() {
    let root = std::path::PathBuf::from(std::env::var_os("EXACT_APP_DATA_PRODUCT").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("data");
    rust_fixture(&app);
    for (mode, development) in [("release", false), ("development", true)] {
        let result = publish(&app, &root.join(mode), development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    }
}

#[test]
fn seeded_literal_bake_matches_the_runner_plan_bytes() {
    let plan = contract::compile_path(&fixture().join("app.contract")).unwrap();
    let mut source = super::Count::read("countLetters", MODULE.as_bytes()).unwrap();
    let original = contract::bake(plan.clone(), source.clone()).unwrap();
    let replacement = super::seed_literals(plan, &mut source, vec![super::Value::str("aaaaaabc")])
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(replacement.encode(), original.encode());
    let wrong = super::Value::str("bbbb");
    let resource = &replacement.resources[0];
    assert_ne!(
        replacement.bytes(resource.initial_args),
        super::Value::list(vec![wrong]).to_bytes()
    );
}

#[test]
fn rust_app_data_second_export_matches_the_same_typescript_form() {
    let temp = tempfile::tempdir().unwrap();
    let ts = temp.path().join("ts");
    let rust = temp.path().join("wasm");
    let declaration = replace_one(RESOURCE, "countLetters", "countOtherLetters");
    copy_fixture(&ts, &declaration);
    let module = replace_one(MODULE, "countLetters", "countOtherLetters");
    fs::write(ts.join("app.ts"), replace_one(&module, "=== 97", "=== 98")).unwrap();
    rust_fixture(&rust);
    let entry = fs::read_to_string(rust.join("app.contract")).unwrap();
    fs::write(
        rust.join("app.contract"),
        replace_one(&entry, RESOURCE, &declaration),
    )
    .unwrap();
    for development in [false, true] {
        let directory = temp.path().join(usize::from(development).to_string());
        let left = directory.join("ts");
        let right = directory.join("rust");
        for (app, out) in [(&ts, &left), (&rust, &right)] {
            let result = publish(app, out, development);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        }
        let html = fs::read_to_string(left.join("answer/index.html")).unwrap();
        assert!(answer_is(&html, 1));
        assert_eq!(
            fs::read_to_string(right.join("answer/index.html")).unwrap(),
            html
        );
    }
}

#[test]
fn app_sources_bundle_app_ts_without_unused_exports() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    let entry = app.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    let api = r#"api demo:
  url "{env:TEST_API_BASE}"
  source ping() -> string:
    get "/ping"
"#;
    let source = format!("{api}{source}");
    fs::write(&entry, &source).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.exact.fixture.data","name":"Letter count"},"modules":["app-sources"],"env":["TEST_COUNT_LETTER","TEST_API_BASE","SHARE_BASE"]}"#,
    )
    .unwrap();
    fs::write(
        app.join(".env"),
        "TEST_COUNT_LETTER=a\nTEST_API_BASE=https://api.example",
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        r#"import { count } from './count'
export const unusedEntry = () => 'UNUSED_ENTRY_MARKER'
export async function countLetters(text: string) {
  const { letter } = await import('./letter')
  return count(text, letter())
}"#,
    )
    .unwrap();
    fs::write(
        app.join("count.ts"),
        r#"export const count = (text: string, letter: string) => text.split(letter).length - 1
export const unused = () => 'UNUSED_EXPORT_MARKER'"#,
    )
    .unwrap();
    fs::write(
        app.join("letter.ts"),
        "export const letter = () => import.meta.env.TEST_COUNT_LETTER ?? 'LAZY_CHUNK_MARKER'",
    )
    .unwrap();
    fs::write(app.join("share.ts"), "export * from './shared'").unwrap();
    let reader = app.join("shared.ts");
    let read = "export const base = import.meta.env.SHARE_BASE";
    fs::write(&reader, read).unwrap();
    let options = |name: &str| Build {
        app: app.clone(),
        out: temp.path().join(name),
        development: true,
        fragment: None,
    };
    let mut session = crate::DevSession::default();
    let mut rebuild = |name, builds| {
        let options = options(name);
        let (result, paths) = session.build_observed(&options);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert_eq!(session.bundle_builds(), builds);
        let index = crate::tests::addressed(&options.out, "exact-app-modules/*/index.mjs");
        let index = fs::read_to_string(index.unwrap()).unwrap();
        (paths, index)
    };
    let (paths, index) = rebuild("out", 1);
    let root = app.canonicalize().unwrap();
    for input in ["app.ts", "count.ts", "letter.ts", ".env", ".env.local"] {
        assert!(
            paths.contains(&root.join(input)),
            "missing watch for {input}"
        );
    }
    let entry_file =
        crate::tests::addressed(&temp.path().join("out"), "exact-app-modules/*/index.mjs");
    let modules = entry_file.unwrap().parent().unwrap().to_owned();
    assert!(index.contains("countLetters") && index.contains("import("));
    let mut chunks = 0;
    for file in fs::read_dir(&modules).unwrap() {
        let file = file.unwrap();
        let js = fs::read_to_string(file.path()).unwrap();
        assert!(!js.contains("UNUSED_"), "{js}");
        assert!(!js.contains("LAZY_CHUNK_MARKER"), "{js}");
        if file.file_name() != "index.mjs" {
            assert!(index.contains(file.file_name().to_str().unwrap()));
            chunks += 1;
        }
    }
    assert_eq!(chunks, 1);

    fs::write(
        &entry,
        replace_one(&source, r#"h1 "Quiet page""#, r#"h1 "Home""#),
    )
    .unwrap();
    let (again, reused) = rebuild("again", 1);
    assert_eq!(again, paths);
    assert_eq!(reused, index);

    // A replacement can preserve both length and write time (LLP 1199 D4).
    let count = app.join("count.ts");
    let stamp = fs::metadata(&count).unwrap().modified().unwrap();
    let replacement = temp.path().join("replacement");
    let edited = fs::read_to_string(&count).unwrap().replace("- 1", "- 2");
    fs::write(&replacement, edited).unwrap();
    fs::File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    fs::rename(replacement, &count).unwrap();
    let (_, changed) = rebuild("edited", 2);
    assert!(index.contains("-1") && changed.contains("-2"), "{changed}");

    fs::write(app.join(".env.local"), "TEST_COUNT_LETTER=b").unwrap();
    let (_, configured) = rebuild("configured", 3);
    assert_ne!(configured, changed, "the lazy chunk must change");

    // A change outside the browser bundle can leave a public setting unused.
    fs::write(&reader, "export const base = ''").unwrap();
    let (result, watched) = session.build_observed(&options("unused"));
    assert_ne!(result.exit_code, 0);
    assert!(
        result
            .findings
            .iter()
            .any(|d| d.message.contains("Remove unused SHARE_BASE")),
        "{:?}",
        result.findings
    );
    for input in ["share.ts", "shared.ts"] {
        assert!(
            paths.contains(&root.join(input)) && watched.contains(&root.join(input)),
            "{input}"
        );
    }
    fs::write(reader, read).unwrap();

    fs::write(&entry, replace_one(&source, "shape number", "shape string")).unwrap();
    let (result, _) = session.build_observed(&options("invalid"));
    assert_ne!(result.exit_code, 0);
    assert!(
        result
            .findings
            .iter()
            .any(|d| d.message.contains("contract-ts-typecheck")),
        "{:?}",
        result.findings
    );
}

#[test]
fn app_sources_watch_missing_packages_after_type_errors() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.exact.fixture.data","name":"Letter count"},"modules":["app-sources"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        "export { countLetters } from 'exact-fixture-letter-count'",
    )
    .unwrap();
    let options = Build {
        app: app.clone(),
        out: temp.path().join("out"),
        development: true,
        fragment: None,
    };
    let mut session = crate::DevSession::default();
    let (error, paths) = session.build_observed(&options);
    assert_ne!(error.exit_code, 0);
    assert!(
        error
            .findings
            .iter()
            .any(|d| d.message.contains("exact-fixture-letter-count")),
        "{:?}",
        error.findings
    );
    let package = app
        .canonicalize()
        .unwrap()
        .join("node_modules/exact-fixture-letter-count");
    assert!(paths.contains(&package), "missing watch for {package:?}");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("index.ts"),
        "export function countLetters() { return 3 }",
    )
    .unwrap();
    let (repaired, _) = session.build_observed(&options);
    assert_eq!(repaired.exit_code, 0, "{:?}", repaired.findings);
}

#[test]
fn rust_sources_watch_a_workspace_above_the_app() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let app = root.join("app");
    copy_fixture(&app, RESOURCE);
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.exact.fixture.data","name":"Letter count"},"modules":["app-sources"],"rust":{"module":{"package":"letters"}}}"#,
    )
    .unwrap();
    fs::write(app.join("app.ts"), "export {}").unwrap();
    fs::create_dir_all(app.join("logic/src")).unwrap();
    let write = |path: &str, text: &str| fs::write(root.join(path), text).unwrap();
    write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"app/logic\"]\nresolver = \"2\"\n",
    );
    write("app/logic/Cargo.toml", "[package]\nname = \"letters\"\n");
    write("app/logic/src/lib.rs", "compile_error!(\"not yet\");");
    let options = Build {
        app,
        out: root.join("out"),
        development: true,
        fragment: None,
    };
    let (error, paths) = crate::DevSession::default().build_observed(&options);
    let mut found = error.findings.iter();
    assert!(
        found.any(|d| d.message.contains("not yet")),
        "{:?}",
        error.findings
    );
    for file in ["Cargo.toml", "Cargo.lock"] {
        assert!(paths.contains(&root.join(file)), "missing watch for {file}");
    }
}

#[test]
fn a_preload_needs_an_app_ts_that_the_page_bundles() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    let out = temp.path().join("out");
    let publish_with = |modules: &str| {
        let manifest = format!(
            r#"{{"app":{{"id":"org.exact.fixture.data","name":"Letter count"}},{modules}"web_module_preload":["./letter"]}}"#
        );
        fs::write(app.join("app.json"), manifest).unwrap();
        publish(&app, &out, false)
    };
    let refused = |modules: &str| {
        let result = publish_with(modules);
        let message = &result.findings[0].message;
        let names = message.contains("web_module_preload") && message.contains("app-sources");
        assert!(result.exit_code != 0 && names, "{message}");
        assert!(!out.exists());
    };
    let trusted = r#""modules":["app-sources"],"#;
    refused("");
    let entry = app.join("modules/web/index.mjs");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "export const countLetters = () => 3").unwrap();
    refused(trusted);

    fs::remove_dir_all(app.join("modules")).unwrap();
    fs::write(app.join("letter.ts"), "export const letter = 'a'").unwrap();
    let source = "export async function countLetters(text: string) { return text.split((await import('./letter')).letter).length }";
    fs::write(app.join("app.ts"), source).unwrap();
    let result = publish_with(trusted);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
}

#[test]
fn seeded_app_sources_reject_unchecked_inputs_before_publication() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    let out = temp.path().join("out");
    let reject = |source: &str, env: &str, detail: &str| {
        fs::write(app.join("app.json"), format!(
            r#"{{"app":{{"id":"org.exact.fixture.data","name":"Letter count"}},"modules":["app-sources"],"env":{env}}}"#
        )).unwrap();
        fs::write(app.join("app.ts"), source).unwrap();
        let result = publish(&app, &out, false);
        assert_ne!(result.exit_code, 0, "published {source}");
        assert!(
            result.findings.iter().any(|d| d.message.contains(detail)),
            "{:?}",
            result.findings
        );
        assert!(!out.exists());
    };
    reject(
        "export function countLetters() { return 'wrong' }",
        "[]",
        "contract-ts-typecheck",
    );
    reject(
        "export function countLetters() { return 1 }",
        r#"["UNUSED"]"#,
        "UNUSED",
    );
    reject(
        "export function countLetters() { return Number(import.meta.env.UNKNOWN) }",
        "[]",
        "UNKNOWN",
    );
    let other = temp.path().join("other.js");
    fs::write(&other, "export function countLetters() { return 1 }").unwrap();
    reject(
        &format!(
            "// @ts-ignore\nexport {{ countLetters }} from {}",
            serde_json::json!(other)
        ),
        "[]",
        "outside the staged sources",
    );

    // An explicit web entry wins even when app.ts cannot be compiled.
    let dir = app.join("modules/web");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("index.js"), "export function pickFiles() {}").unwrap();
    fs::copy(fixture().join("app.ts"), app.join("app.ts")).unwrap();
    let result = publish(&app, &out, false);
    refused(&result, "web.static-required", "modules/web", &out);
    let fix = &result.findings[0].fixes[0].title;
    for step in [
        "implementation()",
        "modules/web/index.mjs",
        "move",
        "app.ts",
    ] {
        assert!(fix.contains(step), "{fix}");
    }
    let entry = "export function implementation() { return { countLetters() { return 1 } } }";
    fs::write(dir.join("index.mjs"), entry).unwrap();
    fs::write(app.join("app.ts"), "invalid TypeScript").unwrap();
    let result = publish(&app, &out, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert_eq!(
        fs::read_to_string(crate::tests::addressed(&out, "exact-app-modules/*/index.mjs").unwrap())
            .unwrap(),
        entry
    );
}

#[test]
fn entry_grants_cover_direct_clock_and_uuid_calls_in_imported_sources() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    let source = |grants: &str| {
        format!(
            r#"import {{ stamp }} from "./time"
export const grants = "{grants}"
export function countLetters(value: string) {{ return stamp() + value.length }}
"#
        )
    };
    let helper = "export function stamp() { return new Date(Date.now()).getTime() + crypto.randomUUID().length; }";
    fs::write(app.join("time.ts"), helper).unwrap();
    for grant in ["clock", "crypto.random"] {
        fs::write(app.join("app.ts"), source(grant)).unwrap();
        let out = temp.path().join("refused");
        refused(
            &publish(&app, &out, false),
            "web.static-required",
            SPECIALIZATION,
            &out,
        );
    }
    fs::write(app.join("app.ts"), source("clock\\ncrypto.random")).unwrap();
    for invalid in [
        "const c = crypto; return c.randomUUID().length",
        "return crypto.subtle",
        "return Date.now = () => 1",
    ] {
        fs::write(
            app.join("time.ts"),
            format!("export function stamp() {{ {invalid} }}"),
        )
        .unwrap();
        let out = temp.path().join("refused");
        refused(
            &publish(&app, &out, false),
            "web.static-required",
            SPECIALIZATION,
            &out,
        );
    }
    fs::write(app.join("time.ts"), helper).unwrap();
    let result = publish(&app, &temp.path().join("accepted"), false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
}

#[test]
fn a_read_of_the_environment_names_the_module_that_it_needs() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    for source in [
        "const env = import.meta.env;\nexport function countLetters(value: string) { return value.length }\n",
        "export function countLetters(value: string) { return (import.meta.env.TEST_COUNT_LETTER ?? value).length }\n",
    ] {
        fs::write(app.join("app.ts"), source).unwrap();
        let result = publish(&app, &temp.path().join("out"), false);
        let message = &result.findings[0].message;
        assert!(message.contains("`import.meta`") && message.contains("app-sources"), "{message}");
    }
}

#[test]
fn a_typescript_package_names_the_module_that_it_needs() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    copy_fixture(&app, RESOURCE);
    use exact_js_ts_build::CONVEX;
    let upload = format!("{CONVEX}/upload");
    for (import, package) in [
        ("import { convex } from", CONVEX),
        ("export type { Connection } from", CONVEX),
        ("import { convexUpload } from", &upload),
    ] {
        let source = format!(
            "{import} \"{package}\";
export function countLetters(value: string) {{ return value.length }}
"
        );
        fs::write(app.join("app.ts"), source).unwrap();
        let result = publish(&app, &temp.path().join("out"), false);
        let message = &result.findings[0].message;
        assert!(
            message.contains(CONVEX) && message.contains("app-sources"),
            "{message}"
        );
    }
}
