//! `exact check web` reads the selected entry, the unsaved buffers and the TypeScript exports.
use super::*;

#[test]
fn web_check_uses_the_selected_entry_and_unsaved_source() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let saved = "component App:\n  view:\n    text \"Hello\"\n";
    let refused = "component App:\n  view:\n    input type=\"file\" aria-label=\"Attach\"\n";
    std::fs::write(
        dir.join("app.json"),
        r#"{"name":"Editor","app":{"id":"org.example.editor","name":"Editor"}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("app.contract"), saved).unwrap();
    std::fs::write(dir.join("editor.contract"), refused).unwrap();
    let run = |args: &[&str], stdin: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .args(["check", "web", "--json"])
            .args(args)
            .current_dir(dir)
            .stdin(std::fs::File::open(dir.join(stdin)).unwrap())
            .output()
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.success(), envelope)
    };
    assert!(run(&[], "app.contract").0);
    let (ok, from_disk) = run(&["editor.contract"], "app.contract");
    assert!(!ok, "{from_disk}");
    assert!(
        from_disk["findings"].to_string().contains("picker"),
        "{from_disk}"
    );
    assert_eq!(from_disk["findings"][0]["range"]["file"], "editor.contract");
    let (ok, unsaved) = run(
        &["--stdin", "--stdin-as", "new.contract"],
        "editor.contract",
    );
    assert!(!ok, "{unsaved}");
    assert!(
        unsaved["findings"].to_string().contains("picker"),
        "{unsaved}"
    );
    assert!(
        run(
            &["--stdin", "--stdin-as", "editor.contract"],
            "app.contract"
        )
        .0
    );
    assert_eq!(unsaved["findings"][0]["range"]["file"], "new.contract");
    // Without --stdin, a saved file would be checked in place of the text on stdin.
    for args in [
        &["app.contract", "--stdin-as", "editor.contract"][..],
        &["editor.contract", "--stdin-as", "app.contract"],
        &["--stdin-as", "app.contract"],
    ] {
        let (ok, unread) = run(args, "editor.contract");
        assert!(!ok, "{unread}");
        assert_eq!(unread["findings"][0]["id"], "cli.argument-malformed");
        let message = unread["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("Add --stdin"), "{unread}");
    }
    let child = dir.join("sections");
    std::fs::create_dir(&child).unwrap();
    std::fs::write(
        child.join("attachment.contract"),
        refused.replace("App:", "Attachment:"),
    )
    .unwrap();
    std::fs::write(dir.join("composed.contract"), "use Attachment from \"./sections/attachment.contract\"\ncomponent App:\n  view:\n    Attachment()\n").unwrap();
    let (ok, imported) = run(&["composed.contract"], "app.contract");
    assert!(!ok, "{imported}");
    let range = &imported["findings"][0]["range"];
    assert_eq!(
        std::path::Path::new(range["file"].as_str().unwrap()),
        std::path::Path::new("sections/attachment.contract")
    );
    assert_eq!(range["line"], 3);
    assert!(!dir.join("new.contract").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("editor.contract")).unwrap(),
        refused
    );
}

#[test]
fn web_check_uses_the_entire_unsaved_buffer_set() {
    use serde_json::{json, Value};
    use std::{fs, io::Write, process::Stdio};
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"com.exact.reader","name":"Reader"}}"#,
    )
    .unwrap();
    let root = "use Reader from \"./reader.contract\"\ncomponent Workspace:\n  state opened = false\n  action select:\n    opened = true\n  action display:\n    showModal(\"reader\")\n  task reveal when opened:\n    after(1, display)\n  view:\n    column:\n      button \"Open\" press=select\n      Reader()\n";
    let child = "component Reader:\n  view:\n    dialog id=\"reader\" aria-label=\"Reader\":\n      text \"Hello\"\n";
    let guarded = "\ncomponent Reader:\n  view:\n    column:\n      if true:\n        dialog id=\"reader\" aria-label=\"Reader\":\n          text \"A page\"\n";
    fs::write(
        dir.path().join("app.contract"),
        "component App:\n  view:\n    text \"disk\"\n",
    )
    .unwrap();
    let buffers = json!({"buffers":[{"path":"app.contract","source":root},{"path":"reader.contract","source":guarded}]});
    let check = |input: Option<&Value>, args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_exact"));
        cmd.current_dir(dir.path())
            .args(["check", "web", "app.contract", "--json"])
            .args(args);
        if input.is_some() {
            cmd.arg("--overlays-stdin");
        }
        let mut process = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(input) = input {
            process
                .stdin
                .take()
                .unwrap()
                .write_all(input.to_string().as_bytes())
                .unwrap();
        }
        let out = process.wait_with_output().unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let held = check(Some(&buffers), &[]);
    assert_eq!(held["exit_code"], 1, "{held}");
    assert!(!dir.path().join("reader.contract").exists());
    assert_eq!(held["findings"][0]["id"], "web.static-required");
    assert!(held["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("target is conditional"));
    fs::write(dir.path().join("app.contract"), root).unwrap();
    fs::write(dir.path().join("reader.contract"), guarded).unwrap();
    let saved = check(None, &[]);
    for key in ["exit_code", "result", "findings", "next", "artifacts"] {
        assert_eq!(held[key], saved[key], "{key}");
    }
    let fixed = check(
        Some(&json!({"buffers":[{"path":"reader.contract","source":child}]})),
        &[],
    );
    assert_eq!(fixed["exit_code"], 0, "{fixed}");
    let duplicate = json!({"buffers":[{"path":"reader.contract","source":child},{"path":"./reader.contract","source":""}]});
    for invalid in [
        check(Some(&duplicate), &[]),
        check(Some(&buffers), &["--stdin"]),
        check(Some(&json!({"buffers":[{"source":child}]})), &[]),
    ] {
        assert_eq!(invalid["findings"][0]["id"], "cli.argument-malformed");
    }
}

#[test]
fn web_checks_the_saved_or_overlaid_contract_against_the_typescript_export() {
    use serde_json::{json, Value};
    use std::{fs, io::Write, process::Stdio};

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Notes","app":{"id":"org.example.notes","name":"Notes"}}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    let bad = r#"component App:
  state name = "Ada"
  resource greeting = greet(name) as shape string else empty()
  view:
    text greeting
"#;
    let good = bad.replace("greet(name)", r#"greet(name, "!")"#);
    fs::write(app.join("app.ts"), "export function greet(name: string, suffix: string) { return name + suffix.toUpperCase() }\n").unwrap();
    let run = |build: bool, overlay: Option<&str>, no_tools: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_exact"));
        cmd.current_dir(&app);
        if build {
            let out = if no_tools { "../unchecked" } else { "../site" };
            cmd.args(["--static-web", "build", ".", "--out", out, "--json"]);
        } else {
            cmd.args(["check", "web", "app.contract", "--json"]);
        }
        if no_tools {
            cmd.env("EXACT_TS_TOOLS_DIR", dir.path().join("absent"));
        }
        if overlay.is_some() {
            cmd.arg("--overlays-stdin");
        }
        let mut process = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(source) = overlay {
            let buffers = json!({"buffers":[{"path":"app.contract","source":source}]});
            process
                .stdin
                .take()
                .unwrap()
                .write_all(buffers.to_string().as_bytes())
                .unwrap();
        }
        let out = process.wait_with_output().unwrap();
        let result: Value =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{out:?}"));
        assert_eq!(out.status.code().unwrap(), result["exit_code"], "{result}");
        result
    };
    fs::write(&entry, bad).unwrap();
    if exact_js_ts_build::Tools::resolve().is_ok() {
        for refusal in [run(false, None, false), run(true, None, false)] {
            assert_eq!(refusal["exit_code"], 1, "{refusal}");
            let error = &refusal["findings"][0];
            assert_eq!(error["id"], "contract-ts-typecheck", "{error}");
            assert!(
                error["message"].as_str().unwrap().contains("TS2322"),
                "{error}"
            );
            assert_eq!(error["range"]["file"], "app.ts");
            assert_eq!(error["range"]["line"], 1);
            assert_eq!(error["range"]["column"], 17);
        }
        assert!(!dir.path().join("site").exists());
        assert_eq!(run(false, Some(&good), false)["exit_code"], 0);
        assert_eq!(fs::read_to_string(&entry).unwrap(), bad);
        fs::write(&entry, &good).unwrap();
        assert_eq!(
            run(false, Some(bad), false)["findings"][0]["id"],
            "contract-ts-typecheck"
        );
        assert_eq!(run(false, None, false)["exit_code"], 0);
        assert_eq!(run(true, None, false)["exit_code"], 0);
    }
    fs::write(&entry, &good).unwrap();
    for warning in [run(false, None, true), run(true, None, true)] {
        assert_eq!(warning["exit_code"], 0, "{warning}");
        assert_eq!(
            warning["findings"][0]["id"], "web.ts-check-skipped",
            "{warning}"
        );
        assert_eq!(warning["findings"][0]["severity"], "warning");
    }
}

#[test]
fn web_check_jobs_preserves_findings_and_requires_a_positive_web_limit() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.contract"),
        r#"component App:
  view:
    column:
      image "https://example.com/harbour.png" width=48 height=48
      dialog id="settings":
        h2 "Settings"
"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_exact"))
            .arg("check")
            .args(args)
            .arg("--json")
            .current_dir(dir.path())
            .output()
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        envelope["findings"].clone()
    };
    let findings = run(&["web"]);
    assert!(findings.as_array().unwrap().len() >= 2, "{findings}");
    for jobs in ["1", "2"] {
        assert_eq!(run(&["web", "app.contract", "--jobs", jobs]), findings);
    }
    for args in [["web", "--jobs", "0"], ["ios", "--jobs", "2"]] {
        let refused = run(&args);
        assert!(
            refused[0]["message"].as_str().unwrap().contains("--jobs"),
            "{refused}"
        );
    }
}

#[cfg(unix)]
#[test]
fn static_web_json_survives_a_non_utf8_argument() {
    use std::os::unix::ffi::OsStrExt;
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["--static-web", "build"])
        .arg(std::ffi::OsStr::from_bytes(b"bad\xff"))
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(result["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("not UTF-8"));
}
