//! The CLI's diagnostic ids, run from their fixtures: each failing command
//! produces exactly the fixture's record, from a verb whose row lists it, in
//! an envelope its schema accepts; each repaired command passes. Run with
//! `EXACT_BLESS=1` to write the records the CLI now produces.

#[path = "support/android.rs"]
mod android;

use crate::support;

use std::collections::BTreeSet;
use std::process::Command;

use exact_diag::catalog::{Entry, ENTRIES};
use exact_diag::Diagnostic;
use exact_op::{Envelope, Verdict};
use serde_json::Value;
use support::{validate, Scratch};

fn run(line: &str, files: &[(&str, &[u8])]) -> Envelope {
    let scratch = Scratch::new(files);
    let args: Vec<String> = line.split_whitespace().skip(1).map(String::from).collect();
    // Replay compiler output on hosts without that compiler. The module tests
    // run the same bad call through the native tools.
    if let Some((_, log)) = files.iter().find(|(file, _)| *file == "compiler-output") {
        let (_, req) = exact_cli::parse::parse(&exact_cli::grammar(), &args, &scratch.0).unwrap();
        let log = std::str::from_utf8(log).unwrap();
        let finding = exact_cli::module_error(&scratch.0, log, &req.argv).unwrap();
        let receipt = exact_op::Receipt {
            tool: "exact".into(),
            version: exact_cli::VERSION.into(),
            input: req.input(),
            argv: req.argv,
            elapsed_ms: 0,
        };
        return Envelope::new(
            Some(&args[0]),
            exact_op::Outcome::refused(vec![finding]),
            receipt,
            false,
        );
    }
    let mut envelope = exact_cli::run(&args, &scratch.0);
    // A fix can name the app's folder, which differs in each run.
    let folder = scratch.0.to_string_lossy();
    for finding in &mut envelope.findings {
        let record = serde_json::to_string(finding).unwrap();
        *finding = serde_json::from_str(&record.replace(&*folder, "/app")).unwrap();
    }
    envelope
}

fn files(entry: &[exact_diag::catalog::FixtureFile]) -> Vec<(&'static str, &'static [u8])> {
    entry.iter().map(|f| (f.path, f.bytes)).collect()
}

fn input(entry: &Entry, path: &str) -> Option<&'static [u8]> {
    entry.input.iter().find(|f| f.path == path).map(|f| f.bytes)
}

/// A fixture's `argv`: raw bytes, one argument per line, which only a Unix
/// argument can carry. A Windows argument is UTF-16, refused the same way
/// when it holds an unpaired surrogate; this fixture is not run there.
#[cfg(unix)]
fn os_args(argv: &[u8]) -> Option<Vec<std::ffi::OsString>> {
    use std::os::unix::ffi::OsStringExt;
    let args = argv.split(|&b| b == b'\n').filter(|a| !a.is_empty());
    Some(
        args.map(|a| std::ffi::OsString::from_vec(a.to_vec()))
            .collect(),
    )
}

#[cfg(not(unix))]
fn os_args(_: &[u8]) -> Option<Vec<std::ffi::OsString>> {
    None
}

fn command(entry: &[exact_diag::catalog::FixtureFile]) -> Option<String> {
    entry
        .iter()
        .find(|f| f.path == "command")
        .map(|f| String::from_utf8_lossy(f.bytes).trim().to_string())
}

/// The schema an envelope answers to: its verb's, or for a command with no
/// verb, any verb's with its `verb` and `result` loosened.
fn schema_for(envelope: &Envelope) -> Value {
    match envelope.verb.as_deref().and_then(exact_cli::operation) {
        Some(op) => exact_cli::schema::output(op),
        None => {
            let mut schema = exact_cli::schema::output(exact_cli::operation("help").unwrap());
            schema["properties"]["verb"] = serde_json::json!({ "type": "null" });
            schema["properties"]["result"] = serde_json::json!({ "type": "null" });
            schema
        }
    }
}

/// The one finding of a command that needs the built binary, and where its envelope breaks its
/// schema.
fn built(
    command: &mut Command,
    verb: &str,
    id: &str,
    verdict: Verdict,
) -> (Diagnostic, Vec<String>) {
    let output = command.output().unwrap();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(verdict.exit_code()), "{json}");
    assert_eq!(json["verdict"], verdict.word());
    assert_eq!(json["findings"].as_array().unwrap().len(), 1, "{json}");
    let record: Diagnostic = serde_json::from_value(json["findings"][0].clone()).unwrap();
    assert_eq!(record.id, id);
    let op = exact_cli::operation(verb).unwrap();
    assert!(op.refusals.iter().any(|listed| listed.name == id));
    let errors = validate(&exact_cli::schema::output(op), &json);
    (record, errors)
}

fn check_entry(entry: &Entry, emitted: &mut BTreeSet<(String, String)>) -> Vec<String> {
    let name = entry.id.name;
    let mut failures = Vec::new();
    let commands = command(entry.input);
    let mut lines = commands.as_deref().unwrap_or_default().lines();
    let (record, envelope) = if let Some(line) = lines.next() {
        let envelope = run(line, &files(entry.input));
        if envelope.findings.len() != 1 {
            return vec![format!(
                "{name}: `{line}` gives {} findings, not one: {:?}",
                envelope.findings.len(),
                envelope.findings
            )];
        }
        (envelope.findings[0].clone(), Some(envelope))
    } else if let Some(argv) = input(entry, "argv") {
        let Some(args) = os_args(argv) else {
            return Vec::new();
        };
        let scratch = Scratch::new(&files(entry.input));
        let envelope = exact_cli::run_os(&args, &scratch.0);
        if envelope.findings.len() != 1 {
            return vec![format!(
                "{name}: `argv` gives {} findings, not one",
                envelope.findings.len()
            )];
        }
        (envelope.findings[0].clone(), Some(envelope))
    } else if let Some(panic) = input(entry, "panic") {
        let text = String::from_utf8_lossy(panic);
        let mut lines = text.lines();
        let message = lines.next().unwrap_or_default();
        (exact_cli::internal(message, lines.next()), None)
    } else if let Some(error) = input(entry, "output-error") {
        let text = String::from_utf8_lossy(error);
        let (stream, error) = text.trim().split_once('\n').unwrap_or(("stdout", ""));
        (exact_cli::output_failed(stream, error), None)
    } else if input(entry, "missing-sdk").is_some() || input(entry, "android-stderr").is_some() {
        let mut build = Command::new(env!("CARGO_BIN_EXE_exact"));
        build.args(["build", "android", "--json"]);
        let (scratch, verdict) = if let Some(stderr) = input(entry, "android-stderr") {
            let core = serde_json::json!({
                "version": 2, "commit": "a".repeat(40), "target": exact_toolchain::TARGET,
                "component": "core", "parts": {},
                "files": { (format!("bin/exact{}", std::env::consts::EXE_SUFFIX)):
                    {"sha256":"a".repeat(64), "bytes":1, "executable":true} }
            });
            let scratch = Scratch::new(&[
                ("manifest.json", core.to_string().as_bytes()),
                (
                    "app.contract",
                    b"component App:\n  view:\n    text \"Scan\"\n",
                ),
                (
                    "app.json",
                    br#"{"app":{"id":"dev.exact.scan","name":"Scan"}}"#,
                ),
                ("platforms/android-36/android.jar", b""),
                (
                    "android/hybrid/build.sh",
                    b"command -v java >/dev/null || exit 1\ncat android-stderr >&2\nexit 1\n",
                ),
            ]);
            let root = &scratch.0;
            build
                .current_dir(root)
                .env("EXACT_TOOLCHAIN_ROOT", root)
                .env("ANDROID_HOME", root);
            android::install(root, root);
            android::configure(&mut build, root);
            #[cfg(unix)]
            {
                for tool in ["sh", "cat"] {
                    std::os::unix::fs::symlink(format!("/bin/{tool}"), root.join("bin").join(tool))
                        .unwrap();
                }
            }
            let report = std::str::from_utf8(stderr)
                .unwrap()
                .strip_prefix("exact-android-tool: ")
                .unwrap()
                .repeat(10);
            let file = root.join("android-stderr");
            let rust = "error[E0599]: missing method\n --> modules/reader/app.rs:2:12\n";
            std::fs::write(
                &file,
                format!("warning: host\n{rust}exact-android-tool: {report}"),
            )
            .unwrap();
            let output = build.output().unwrap();
            let shown = String::from_utf8_lossy(&output.stderr);
            assert!(
                shown.contains(rust) && !shown.contains("warning: host"),
                "{shown}"
            );
            let long: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(long["findings"][0]["message"], report.trim_end());
            let error =
                "error[E0599]: no variant named `Image`\n  --> android/hybrid/src/lib.rs:872:15";
            let warning = "warning: unused dependency\n".repeat(30);
            std::fs::write(&file, format!("{warning}{error}\n\n{warning}")).unwrap();
            let failed: Value = serde_json::from_slice(&build.output().unwrap().stdout).unwrap();
            let message = failed["findings"][0]["message"].as_str().unwrap();
            assert!(message.ends_with(error), "{message}");
            std::fs::write(file, stderr).unwrap();
            (scratch, Verdict::Findings)
        } else {
            let scratch = Scratch::new(&[]);
            let path = std::str::from_utf8(input(entry, "missing-sdk").unwrap())
                .unwrap()
                .trim();
            build.env("ANDROID_HOME", scratch.0.join(path));
            (scratch, Verdict::Environment)
        };
        build.current_dir(&scratch.0);
        let (record, errors) = built(&mut build, "build", name, verdict);
        failures.extend(errors);
        emitted.insert(("build".into(), name.into()));
        (record, None)
    } else if let Some(host) = input(entry, "signing-unavailable") {
        let host = String::from_utf8_lossy(host).trim().to_string();
        let diag = exact_cli::build_signing_unavailable(&host);
        let (_, req) = exact_cli::parse::parse(
            &exact_cli::grammar(),
            &["build".to_string(), "ios".to_string()],
            std::path::Path::new("."),
        )
        .unwrap();
        let receipt = exact_op::Receipt {
            tool: "exact".into(),
            version: exact_cli::VERSION.into(),
            argv: req.argv.clone(),
            input: req.input(),
            elapsed_ms: 0,
        };
        let env = exact_op::Envelope::new(
            Some("build"),
            exact_op::Outcome::refused(vec![diag.clone()]),
            receipt,
            false,
        );
        (diag, Some(env))
    } else {
        return vec![format!(
            "{name}: the input has none of `command`, `argv`, `panic`, `output-error`"
        )];
    };
    let produced = serde_json::to_string_pretty(&record).unwrap() + "\n";
    if std::env::var_os("EXACT_BLESS").is_some() {
        let path = format!(
            "{}/../diag/fixtures/{name}/record.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::write(path, &produced).unwrap();
    } else if serde_json::from_str::<Value>(entry.record).ok()
        != serde_json::from_str::<Value>(&produced).ok()
    {
        failures.push(format!(
            "{name}: the CLI produces\n{produced}but record.json holds\n{}",
            entry.record
        ));
    }
    // These commands share the diagnostic, but require different repairs
    // from the attribute edit in the check.finding fixture.
    let extra = (name == "check.finding").then(|| [
        run("exact migrate --write", &[]),
        run("exact module inspect macos", &[
            ("app.json", br#"{"app":{"id":"com.example.probe","name":"Probe"},"packages":["local/probe"],"grants":["notifications.push"]}"#),
            ("app.contract", b"use probe-view from \"local/probe\"\ncomponent App:\n  view:\n    probe-view(width=350, height=140)\n"),
            ("modules/probe/module.contract", b"module:\n  requires notifications.push\n  view probe-view:\n    prop title: string = \"APNs\"\n"),
            ("modules/probe/macos/Probe.swift", b""),
        ]),
        run("exact swift macos --out host", &[("app.contract", b"component App:\n  view:\n    text \"Hi\"\n")]),
    ]);
    // These verbs start a session, which is a process of the built binary.
    if name == "check.finding" {
        let app = Scratch::new(&[
            (
                "app.contract",
                b"component App:\n  view:\n    text \"Hi\"\n",
            ),
            ("app.test.contract", b"test \"greets\":\n  tapp \"send\"\n"),
        ]);
        let exact = |verb: &str| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_exact"));
            command.current_dir(&app.0).args([verb, "--json"]);
            command
        };
        for verb in ["test", "verify"] {
            failures.extend(built(&mut exact(verb), verb, name, Verdict::Findings).1);
            emitted.insert((verb.into(), name.into()));
        }
        exact("close").output().unwrap();
    }
    // A fixture's files hold no link.
    #[cfg(unix)]
    let linked = (name == "fix.io-failed").then(|| {
        let source = b"component App:\n  view:\n      text \"Hi\"\n";
        let scratch = Scratch::new(&[("app.contract", source)]);
        let name = |name| scratch.0.join(name);
        std::fs::hard_link(name("app.contract"), name("other.contract")).unwrap();
        exact_cli::run(&["fmt".into()], &scratch.0)
    });
    #[cfg(not(unix))]
    let linked = None;
    for envelope in envelope
        .into_iter()
        .chain(linked)
        .chain(extra.into_iter().flatten())
        .chain(lines.map(|line| run(line, &files(entry.input))))
    {
        if envelope.findings.len() != 1 || envelope.findings[0].id != name {
            failures.push(format!(
                "{name}: {:?} gave {:?}",
                envelope.receipt.argv, envelope.findings
            ));
            continue;
        }
        let verb = envelope.verb.clone().unwrap_or_default();
        emitted.insert((verb.clone(), name.to_string()));
        let listed = exact_cli::help::parser_refusals().contains(&name)
            || exact_cli::operation(&verb)
                .is_some_and(|op| op.refusals.iter().any(|id| id.name == name));
        if !listed {
            failures.push(format!(
                "{name}: `{verb}` emits it, but neither its row nor the parser lists it"
            ));
        }
        let json = serde_json::to_value(&envelope).unwrap();
        for e in validate(&schema_for(&envelope), &json) {
            failures.push(format!("{name}: the envelope breaks its schema: {e}"));
        }
        if envelope.exit_code != envelope.verdict.exit_code() || envelope.verdict == Verdict::Pass {
            failures.push(format!(
                "{name}: verdict {:?} with exit {}",
                envelope.verdict, envelope.exit_code
            ));
        }
    }
    for line in command(entry.repaired).iter().flat_map(|c| c.lines()) {
        let fixed = run(line, &files(entry.repaired));
        if fixed.verdict != Verdict::Pass {
            failures.push(format!(
                "{name}: the repaired command `{line}` gives {:?}",
                fixed.verdict
            ));
        }
    }
    failures
}

#[test]
fn every_cli_id_is_produced_by_its_fixture() {
    let mut failures = Vec::new();
    let mut emitted = BTreeSet::new();
    let supported = |name: &str| match name {
        "build.android-refused" => !cfg!(windows), // Injects Unix shell builder stderr.
        // Windows refuses an iOS build before stamping it.
        "build.stamp-refused" => !cfg!(windows),
        "build.entitlements-conflict" => cfg!(target_os = "macos"),
        _ => true,
    };
    for entry in ENTRIES
        .iter()
        .filter(|e| e.layer == "cli" && supported(e.id.name))
    {
        failures.extend(check_entry(entry, &mut emitted));
    }
    // The session's ids, `verify`'s among them, are produced through the built binary by the
    // session's tests.
    for op in exact_cli::table::OPERATIONS {
        for id in op.refusals.iter().filter(|id| {
            supported(id.name)
                // Windows gives no link count, so `fmt` has no case to run there.
                && !(cfg!(windows) && op.verb == "fmt" && id.name == "fix.io-failed")
                && !["session.", "studio.", "verify."]
                    .iter()
                    .any(|p| id.name.starts_with(p))
        }) {
            if !emitted.contains(&(op.verb.to_string(), id.name.to_string())) {
                failures.push(format!(
                    "`{}` lists {} but no fixture of that verb emits it",
                    op.verb, id.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

fn explain(id: &str) -> Envelope {
    let args = ["explain", id].map(String::from);
    exact_cli::run(&args, std::path::Path::new("."))
}

fn compiler_ids() -> impl Iterator<Item = &'static str> {
    include_str!("../../contract/reference/DIAGNOSTICS.md")
        .lines()
        .filter_map(|line| line.strip_prefix("### `")?.strip_suffix('`'))
}

#[test]
fn explain_lists_each_id_once_in_text_and_json() {
    let list = run("exact explain", &[]);
    let expected: BTreeSet<_> = ENTRIES
        .iter()
        .map(|entry| entry.id.name)
        .chain(compiler_ids())
        .chain(web_ids())
        .collect();
    let entries = list.result["entries"].as_array().unwrap();
    assert_eq!(entries.len(), expected.len());
    let ids = entries.iter().map(|entry| entry["id"].as_str().unwrap());
    assert!(ids.clone().eq(list
        .text
        .lines()
        .map(|line| line.split_whitespace().next().unwrap())));
    assert_eq!(ids.collect::<BTreeSet<_>>(), expected);
}

#[test]
fn explain_reports_severity_only_for_examples() {
    let warning = explain("lower-header-no-bar");
    let entry = &warning.result["entries"][0];
    assert_eq!(entry["severity"], "warning");
    assert!(!warning.text.contains("Failing input"));
    assert!(entry.get("failing").is_none());
    assert!(entry["example"][0]["text"]
        .as_str()
        .unwrap()
        .contains("header"));
    let message = explain("warn-open-window-activation");
    let entry = &message.result["entries"][0];
    assert!(entry.get("severity").is_none());
    assert!(entry["messages"][0].is_string());
}

#[test]
fn explain_shows_the_provider_version_remedy_from_preflight() {
    let answer = explain("bake-implementation-mismatch");
    assert_eq!(answer.verdict, Verdict::Pass);
    assert!(answer.text.contains("write `…@<range>`"), "{}", answer.text);
}

#[test]
fn explain_answers_every_compiler_id_within_its_schema() {
    let schema = exact_cli::schema::output(exact_cli::operation("explain").unwrap());
    let mut answered = 0;
    for id in compiler_ids() {
        let envelope = explain(id);
        assert_eq!(envelope.verdict, Verdict::Pass, "{id}");
        let json = serde_json::to_value(&envelope).unwrap();
        let errors = validate(&schema, &json);
        assert!(errors.is_empty(), "{id}: {errors:?}");
        let shown = &json["result"]["entries"][0];
        assert_eq!(shown["id"], id);
        assert!(
            shown["messages"][0].is_string() || shown["note"].is_string(),
            "{id}"
        );
        let input = if shown["severity"] == "warning" {
            "example"
        } else {
            "failing"
        };
        if let Some(source) = shown[input][0]["text"].as_str() {
            assert!(!source.contains("```"), "{id}: {source}");
            let report = shown["messages"][0].as_str().unwrap();
            assert!(report.contains(&format!("[{id}]")), "{report}");
            assert!(shown["severity"].is_string(), "{id}");
        }
        answered += 1;
    }
    assert!(answered >= 1000, "{answered} compiler ids");
}

/// Each `"web.<id>"` in the source of the web build and of the tool that runs its Rust sources.
fn web_ids() -> BTreeSet<&'static str> {
    fn read(dir: &std::path::Path, ids: &mut BTreeSet<&'static str>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if path.is_dir() {
                read(&path, ids);
            } else if name.ends_with(".rs") && !name.contains("test") {
                let source: &'static str = std::fs::read_to_string(&path).unwrap().leak();
                let quoted = source.split('"').filter(|text| {
                    let id = text.strip_prefix("web.").unwrap_or_default();
                    let kebab = |c: char| c.is_ascii_lowercase() || c == '-';
                    !id.is_empty() && id.chars().all(kebab)
                });
                ids.extend(quoted);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut ids = BTreeSet::new();
    for dir in ["web/src", "toolchain/web-bake/src"] {
        read(&root.join(dir), &mut ids);
    }
    // A name that the build replaces with the ID of the cause.
    assert!(ids.remove("web.rust-bake"));
    ids
}

#[test]
fn explain_answers_every_id_of_the_web_build_within_its_schema() {
    let schema = exact_cli::schema::output(exact_cli::operation("explain").unwrap());
    let ids = web_ids();
    assert!(ids.len() >= 30, "{ids:?}");
    for id in ids {
        let envelope = explain(id);
        assert_eq!(
            envelope.verdict,
            Verdict::Pass,
            "{id} has no row in web/REFERENCE.md"
        );
        let json = serde_json::to_value(&envelope).unwrap();
        let errors = validate(&schema, &json);
        assert!(errors.is_empty(), "{id}: {errors:?}");
    }
    let kept = explain("web.kept-values-disabled");
    assert_eq!(kept.result["entries"][0]["severity"], "warning");
    assert!(
        kept.text
            .contains("\n\nA routed publication with a sensitive field"),
        "{}",
        kept.text
    );
    let usage = explain("web.usage");
    assert_eq!(usage.result["entries"][0]["class"], "usage");
    let causes = explain("web.environment").text;
    for cause in [
        "\n\ninputs: Supply",
        "\noutput: Move",
        "\n\nReference: web/REFERENCE.md#refusals\n",
    ] {
        assert!(causes.contains(cause), "{causes}");
    }
}

#[test]
fn explain_refuses_an_unknown_id_and_names_the_nearest() {
    for (id, expected, nearest) in [
        (
            "type-unknown-nam",
            "a diagnostic id",
            Some("type-unknown-name"),
        ),
        (
            "cli.unknown-verbb",
            "a diagnostic id",
            Some("cli.unknown-verb"),
        ),
        (
            "web.static-requird",
            "a diagnostic id",
            Some("web.static-required"),
        ),
        ("type-projection-fallback", "a diagnostic id", None),
    ] {
        let envelope = explain(id);
        assert_eq!(envelope.verdict, Verdict::Usage);
        let json = serde_json::to_value(&envelope).unwrap();
        let finding = &json["findings"][0];
        assert_eq!(finding["id"], "explain.unknown-id");
        let said = finding["expected"].as_str().unwrap();
        assert!(said.contains(expected), "{id}: {said}");
        let fixes = finding["fixes"].to_string();
        match nearest {
            Some(guess) => assert!(fixes.contains(guess), "{finding}"),
            None => assert!(!fixes.contains("Did you mean"), "{finding}"),
        }
    }
}
