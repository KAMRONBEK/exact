//! `build --stdin`, `symbols --stdin` and `check --stdin` read an editor's
//! unsaved buffer as the named file's text: their output is what the same text
//! saved there gives.

use crate::folder::Folder;
use std::{
    io::{ErrorKind, Write},
    process::{Command, Output, Stdio},
};

fn run(dir: &Folder, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(args)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    match input.write_all(stdin.unwrap_or("").as_bytes()) {
        // A command that refuses its arguments exits without reading.
        Err(error) if error.kind() == ErrorKind::BrokenPipe => {}
        written => written.unwrap(),
    }
    drop(input);
    child.wait_with_output().unwrap()
}

#[test]
fn a_command_that_exits_without_reading_stdin_still_reports_its_refusal() {
    let dir = Folder::new();
    // More than a pipe holds, so the write cannot end before the command does.
    let text = "x".repeat(1 << 20);
    let refused = run(&dir, &["build", "--stdin", "--no-such-flag"], Some(&text));
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("[contract-build-usage]"), "{said}");
}

#[test]
fn unsaved_text_on_stdin_gives_what_the_same_text_saved_gives() {
    let dir = Folder::new();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let row = "component Row\n  props\n    label: string\n  view\n    text label\n";
    std::fs::write(dir.join("lib/row.contract"), row).unwrap();
    let saved = "component App\n  view\n    text \"saved\"\n";
    // One that uses its sibling and type-checks, and one with a refusal on its fourth line.
    let clean =
        "use Row from \"./lib/row.contract\"\ncomponent App\n  view\n    Row(label=\"hello\")\n";
    let refused =
        "use Row from \"./lib/row.contract\"\ncomponent App\n  view\n    Row(label=nope)\n";
    // The types app.ts imports stay the saved file's: unsaved text writes none
    // (a build of the saved file rewrites them).
    let declaration = dir.join("app.contract.d.ts");
    for (text, code) in [(clean, 0), (refused, 1)] {
        for args in [
            &["build", "app.contract", "--json"][..],
            // The text form quotes the refused line under its caret.
            &["build", "app.contract"],
            &["symbols", "app.contract"],
            &["symbols", "app.contract", "--name", "Row"],
            &["check", "app.contract", "--json"],
            &["check", "app.contract"],
        ] {
            std::fs::write(dir.join("app.contract"), saved).unwrap();
            // The text form says when it rewrote them, so it runs without them.
            let declared = args != ["build", "app.contract"];
            if declared {
                std::fs::write(&declaration, "// the saved file's\n").unwrap();
            } else if declaration.exists() {
                std::fs::remove_file(&declaration).unwrap();
            }
            let with_stdin = [args, &["--stdin"]].concat();
            let unsaved = run(&dir, &with_stdin, Some(text));
            assert_eq!(
                std::fs::read_to_string(dir.join("app.contract")).unwrap(),
                saved
            );
            if declared {
                assert_eq!(
                    std::fs::read_to_string(&declaration).unwrap(),
                    "// the saved file's\n"
                );
            }
            std::fs::write(dir.join("app.contract"), text).unwrap();
            let on_disk = run(&dir, args, None);
            assert_eq!(unsaved.status.code(), Some(code), "{args:?}: {unsaved:?}");
            assert_eq!(unsaved.status.code(), on_disk.status.code(), "{args:?}");
            assert_eq!(
                String::from_utf8_lossy(&unsaved.stdout),
                String::from_utf8_lossy(&on_disk.stdout),
                "{args:?}"
            );
            assert_eq!(
                String::from_utf8_lossy(&unsaved.stderr),
                String::from_utf8_lossy(&on_disk.stderr),
                "{args:?}"
            );
        }
        std::fs::write(dir.join("app.contract"), saved).unwrap();
        // The refusal names the path given and the unsaved text's range; the
        // sibling the text uses resolves beside that path.
        let built: serde_json::Value = serde_json::from_slice(
            &run(
                &dir,
                &["build", "app.contract", "--json", "--stdin"],
                Some(text),
            )
            .stdout,
        )
        .unwrap();
        let symbols: serde_json::Value = serde_json::from_slice(
            &run(&dir, &["symbols", "--stdin", "app.contract"], Some(text)).stdout,
        )
        .unwrap();
        let row = symbols["definitions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["kind"] == "component" && d["name"] == "Row")
            .expect("the used file's Row");
        assert!(row["file"].as_str().unwrap().ends_with("lib/row.contract"));
        if code == 0 {
            assert_eq!(built, serde_json::json!([]));
        } else {
            let at = |d: &serde_json::Value| {
                (
                    d["id"].clone(),
                    d["file"].clone(),
                    d["line"].clone(),
                    d["col"].clone(),
                    d["end_col"].clone(),
                )
            };
            let expected = (
                "type-unknown-name".into(),
                "app.contract".into(),
                4.into(),
                15.into(),
                19.into(),
            );
            assert_eq!(at(&built[0]), expected);
            assert_eq!(at(&symbols["errors"][0]), expected);
        }
    }
    // A buffer named for a file not saved yet quotes its own line too.
    let unsaved = run(
        &dir,
        &["check", "--stdin", "--stdin-as", "new.contract"],
        Some(refused),
    );
    assert!(
        String::from_utf8_lossy(&unsaved.stderr)
            .ends_with(" 4 |     Row(label=nope)\n   |               ^^^^\n"),
        "{unsaved:?}"
    );
    // `--stdin` as `--name`'s value is the name, a literal ID's spelling.
    let named = run(
        &dir,
        &["symbols", "app.contract", "--name", "--stdin"],
        None,
    );
    assert_eq!(named.status.code(), Some(0), "{named:?}");
    // Once only, and never with --entry, which compiles app.json's widget files.
    for args in [
        &["symbols", "app.contract", "--stdin", "--stdin"][..],
        &["build", "app.contract", "--stdin", "--stdin"],
        &[
            "build",
            "app.contract",
            "--stdin",
            "--entry",
            "card",
            "-o",
            "card.plan",
        ],
    ] {
        assert_eq!(
            run(&dir, args, Some(clean)).status.code(),
            Some(2),
            "{args:?}"
        );
    }
}

/// `build --stdin-as`: the unsaved text is a file the app uses, so the app is
/// built from disk with that one file as the editor holds it.
#[test]
fn unsaved_text_of_a_used_file_is_built_with_its_app() {
    let dir = Folder::new();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let row = "component Row\n  props\n    label: string\n  view\n    text label\n";
    std::fs::write(dir.join("lib/row.contract"), row).unwrap();
    let app =
        "use Row from \"./lib/row.contract\"\ncomponent App\n  view\n    Row(label=\"hello\")\n";
    std::fs::write(dir.join("app.contract"), app).unwrap();
    let build = |text: &str| {
        let args = [
            "build",
            "app.contract",
            "--json",
            "--errors-only",
            "--stdin-as",
            "lib/row.contract",
        ];
        let out = run(&dir, &args, Some(text));
        let errors: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (out.status.code(), errors)
    };
    // As saved, the app builds; with the row's unsaved text refused on its fifth line, the refusal is the row's.
    assert_eq!(build(row).0, Some(0));
    let (code, errors) = build(&row.replace("text label", "text nope"));
    assert_eq!(code, Some(1));
    let refusal = &errors.as_array().unwrap()[0];
    assert!(
        refusal["file"].as_str().unwrap().ends_with("row.contract") && refusal["line"] == 5,
        "{errors}"
    );
    // And an unsaved repair of a file refused on disk builds.
    std::fs::write(
        dir.join("lib/row.contract"),
        row.replace("text label", "text nope"),
    )
    .unwrap();
    assert_eq!(build(row).0, Some(0));
    // `--stdin` and `--stdin-as` are one or the other.
    let both = [
        "build",
        "app.contract",
        "--stdin",
        "--stdin-as",
        "lib/row.contract",
    ];
    assert_eq!(run(&dir, &both, Some(row)).status.code(), Some(2));
}

#[test]
fn action_signatures_follow_partial_and_forwarded_callbacks() {
    let dir = Folder::new();
    let src = r#"component App:
  state last = "π"
  action pick(k: string, e: MouseEvent):
    last = k
  action direct(e: MouseEvent):
    last = "direct"
  action clear():
    last = ""
  view:
    column:
      text last
      Wrap(go=pick("a"))
      Wrap(go=direct)
component Wrap(go: action):
  view:
    Leaf(go=go)
component Leaf:
  props:
    go: action
  view:
    button press=go appearance="none":
      text "Pick"
"#;
    let suggestions = |text: &str| {
        let out = run(
            &dir,
            &["check", "--stdin", "--json", "--action-signatures"],
            Some(text),
        );
        assert!(out.status.success(), "{out:?}");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        json["suggestions"].as_array().unwrap().clone()
    };
    let apply = |file: &serde_json::Value, source: &str| {
        assert_eq!(file["revision"], contract::edits::sha256_revision(source));
        let mut edited = source.to_string();
        for edit in file["replacements"].as_array().unwrap().iter().rev() {
            let start = edit["start"].as_u64().unwrap() as usize;
            let end = edit["end"].as_u64().unwrap() as usize;
            edited.replace_range(start..end, edit["text"].as_str().unwrap());
        }
        assert_eq!(
            edited,
            source.replace("go: action", "go: action(MouseEvent)")
        );
        edited
    };
    let (entry, body) = src.split_once("component Leaf").unwrap();
    let leaf = format!("component Leaf{body}");
    let path = dir.join("leaf.contract");
    std::fs::write(&path, &leaf).unwrap();
    let entry = format!("use Leaf from \"./leaf.contract\"\n{entry}");
    let imported = suggestions(&entry);
    assert_eq!(imported.len(), 1);
    let files = imported[0]["action"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["file"], "app.contract");
    assert!(files[1]["file"]
        .as_str()
        .unwrap()
        .ends_with("leaf.contract"));
    let edited_entry = apply(&files[0], &entry);
    std::fs::write(&path, apply(&files[1], &leaf)).unwrap();
    assert!(suggestions(&edited_entry).is_empty());

    let fixes = suggestions(src);
    assert_eq!(fixes.len(), 1);
    let edited = apply(&fixes[0]["action"]["files"][0], src);
    assert!(suggestions(&edited).is_empty());
    assert!(suggestions(&src.replace("go=direct", "go=clear")).is_empty());
    assert!(suggestions(&src.replace("press=go ", "")).is_empty());
}

#[test]
fn signature_suggestions_require_a_successful_json_check_without_fix() {
    let dir = Folder::new();
    for args in [
        &["check", "app.contract", "--action-signatures"][..],
        &[
            "check",
            "app.contract",
            "--action-signatures",
            "--json",
            "--fix",
        ],
    ] {
        let out = run(&dir, args, None);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--action-signatures"));
    }
    let out = run(
        &dir,
        &["check", "--stdin", "--json", "--action-signatures"],
        Some("component App:\n  view:\n    text missing\n"),
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["suggestions"], serde_json::json!([]));
}

#[test]
fn signature_edits_use_each_files_imports_and_keep_independent_edits() {
    let dir = Folder::new();
    let entry = r#"use Item from "./types.contract"
use Row from "./row.contract"
component App:
  state last = ""
  action choose(item: Item):
    last = item.id
  action pick(e: MouseEvent):
    last = "yes"
  view:
    column:
      text last
      Row(select=choose)
      Leaf(go=pick)
component Leaf(go: action):
  view:
    button "Pick" press=go
"#;
    std::fs::write(dir.join("types.contract"), "type Item = { id: string }\n").unwrap();
    let row = r#"use Item as LocalItem from "./types.contract"
component Row(select: action):
  view:
    button "Select" press=select(LocalItem(id="a"))
"#;
    let check = |entry: &str, row: &str| {
        std::fs::write(dir.join("row.contract"), row).unwrap();
        let out = run(
            &dir,
            &["check", "--stdin", "--json", "--action-signatures"],
            Some(entry),
        );
        assert!(out.status.success(), "{out:?}");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let files = json["suggestions"][0]["action"]["files"]
            .as_array()
            .expect("independent edit");
        assert_eq!(files[0]["replacements"][0]["text"], "action(MouseEvent)");
        files.clone()
    };
    let files = check(entry, row);
    assert_eq!(files[1]["replacements"][0]["text"], "action(LocalItem)");

    std::fs::write(dir.join("child.contract"), row.replace("Row(", "Child(")).unwrap();
    let wrapper = "use Child from \"./child.contract\"\ncomponent Row(select: action):\n  view:\n    Child(select=select)\n";
    for file in check(entry, wrapper) {
        assert!(!file["file"].as_str().unwrap().ends_with("row.contract"));
    }

    std::fs::write(dir.join("row.ios.contract"), row).unwrap();
    let platform = entry.replace("row.contract\"", "row.contract\" by platform");
    assert_eq!(check(&platform, row).len(), 1);
}
