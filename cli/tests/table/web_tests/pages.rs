//! What a browser test shows of the published page, and what it says of a wrong one.
use super::run;

const MANIFEST: &[u8] = br#"{"app":{"id":"example.test","name":"Test"}}"#;

/// Fills the canvas with one opaque red rectangle.
const RED: &str = r#"(module
  (@custom "exact.drawer.layout" "{\22version\22:3,\22args\22:[{\22Scalar\22:\22Number\22}]}")
  (memory (export "memory") 1 1)
  (global (export "__heap_base") i32 (i32.const 1024))
  (func (export "draw_layout") (result i32) i32.const 583116882)
  (func (export "draw_run") (param i32 i32 i32) (result i32)
    (f64.store offset=16 (local.get 2) (f64.const 1000))
    (f64.store offset=24 (local.get 2) (f64.const 1000))
    (i32.store offset=32 (local.get 2) (i32.const 0xff0000ff))
    (i32.store offset=36 (local.get 2) (i32.const 1))
    i32.const 1))"#;

#[test]
#[ignore = "reads the pixels of a real browser"]
fn a_drawing_fills_its_canvas() {
    let app = br##"component App:
  state x = 10
  action more:
    x = x + 1
  view:
    column:
      canvas surface=paint(x) width=40 height=40 testId="art"
      view width=40 height=40 background-color="#ff0000" testId="red"
      view width=40 height=40 background-color="#0000ff" testId="blue"
      button "More" press=more testId="more"
"##;
    let suite = br#"test "at once" on web:
  remember screenshot "red" at 10 10 size 20 20 as red
  expect screenshot "art" at 10 10 size 20 20 matches red within 0
test "after a change" on web:
  tap "more"
  remember screenshot "red" at 10 10 size 20 20 as red
  expect screenshot "art" at 10 10 size 20 20 matches red within 0
test "another colour" on web:
  remember screenshot "blue" at 10 10 size 20 20 as blue
  expect screenshot "art" at 10 10 size 20 20 matches blue within 0
"#;
    let drawer = wat::parse_str(RED).unwrap();
    let files: super::super::Files = &[
        (
            "app.json",
            br#"{"app":{"id":"example.test","name":"Test"},"web_drawers":{"paint":{"wasm":"drawers/paint.wasm","memory_pages":1}}}"#,
        ),
        ("app.contract", app),
        ("app.test.contract", suite),
        ("drawers/paint.wasm", &drawer),
    ];
    let (out, _) = run("exact test web", files);
    let [wrong] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert_eq!(wrong.range.as_ref().unwrap().line, 10, "{wrong:?}");
}

/// Each app has one feature that the web once refused.
#[test]
#[ignore = "launches a browser"]
fn an_app_that_the_web_publishes_reaches_its_first_step() {
    for view in [
        r#"text "10" testId="x" -exact-layout-transition="200ms ease""#,
        r#"scroll height=100 refresh=more:
        text "10" testId="x""#,
        r#"button "10" press=more testId="x""#,
    ] {
        let app = format!(
            "component App:\n  action more:\n    scrollBy(0, 100)\n  view:\n    column:\n      {view}\n"
        );
        let files: super::super::Files = &[
            ("app.json", MANIFEST),
            ("app.contract", app.as_bytes()),
            (
                "app.test.contract",
                b"test \"opens\":\n  expect text \"x\" == \"10\"\n",
            ),
        ];
        for command in ["exact check web", "exact test web"] {
            let (out, _) = run(command, files);
            assert_eq!(out.exit_code, 0, "{command}: {view}: {:?}", out.findings);
        }
    }
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn every_wrong_check_is_reported_as_without_a_browser() {
    let app = br#"component App:
  state x = 10
  action more:
    x = x + 1
  view:
    column:
      text x testId="x"
      button "More" press=more testId="more"
"#;
    let suite = r#"test "wrong":
  expect text "x" == "11" // wrong
  expect tree missing "x" // wrong
  expect tree has "mor" // wrong
  expect text "x" == "10"
  tap "more"
  expect text "mor" == "12" // wrong
  expect state x == 13 // wrong
  expect enabled "mor" // wrong
  expect name "more" == "Less" // wrong
  expect fetch "/a" times == 1 // wrong
  expect request GET "/a" // wrong
  expect text "x" == "11"
"#;
    let files: super::super::Files = &[
        ("app.json", MANIFEST),
        ("app.contract", app),
        ("app.test.contract", suite.as_bytes()),
    ];
    let [hostless, browser] = ["exact test", "exact test web"].map(|command| {
        let (out, _) = run(command, files);
        let lines: Vec<_> = (out.findings.iter())
            .map(|f| (f.id.as_str(), f.range.as_ref().unwrap().line))
            .collect();
        assert_eq!(lines, super::wrong_lines(suite), "{command}");
        out.result["tests"][0]["failures"].clone()
    });
    assert_eq!(hostless, browser);
    assert_eq!(browser[2], r#"expected tree to have "mor""#);
    assert_eq!(
        browser[3],
        r#"expected text "mor" to be "12", but no node has testId "mor" (did you mean "more"?)"#
    );
}

/// The web keeps the rows of such a list as a group of their own.
#[test]
#[ignore = "launches a browser"]
fn a_list_that_reads_the_viewport_leaves_every_text_readable() {
    let app = br#"type View = { width: number }
component App:
  state names = ["Ada", "Bo"]
  state draft = "note"
  resource view = exactViewport() as shape View
  view:
    column testId="all":
      column testId="people":
        for name in names key=name:
          column testId=name:
            for part in [name, "!"] key=part:
              text part font-size=(view.width >= 600 ? 20 : 14)
      column testId="form":
        for name in names key=name:
          input value=draft aria-label=name testId=`${name}-field` width=(view.width >= 600 ? 200 : 100)
      text "Hello" testId="hello"
"#;
    let suite = r#"test "beside, in and around the list" on web:
  size 800x600
  expect text "hello" == "Hello"
  expect text "Bo" == "Bo!"
  expect text "people" == "Ada!Bo!"
  expect text "Ada-field" == "note"
  resize 390x600
  expect text "people" == "Ada!Bo!"
  expect text "people" == "x" // wrong
test "a list of fields" on web:
  expect text "form" == "notenote"
"#;
    let files: super::super::Files = &[
        ("app.json", MANIFEST),
        ("app.contract", app),
        ("app.test.contract", suite.as_bytes()),
    ];
    let (out, _) = run("exact test web", files);
    let [wrong, field] = &out.findings[..] else {
        panic!("{:#?}", out.findings)
    };
    assert_eq!(wrong.range.as_ref().unwrap().line, 9, "{wrong:?}");
    assert!(
        field
            .message
            .contains("because it contains field `Ada-field`"),
        "{field:?}"
    );
}

/// Every control that runs an action refuses the same lines of it.
#[test]
fn an_error_of_one_place_is_reported_once() {
    let app = br#"component App:
  state on = false
  action trace:
    startTrace_EXPERIMENTAL("a")
    stopTrace_EXPERIMENTAL("a")
    on = true
  view:
    column:
      button "A" press=trace
      button "B" press=trace
      button "C" press=trace
"#;
    let files: super::super::Files = &[
        ("app.json", MANIFEST),
        ("app.contract", app),
        (
            "app.test.contract",
            b"test \"opens\" on web:\n  expect no requests\n",
        ),
    ];
    for command in ["exact check web", "exact test web"] {
        let (out, _) = run(command, files);
        let errors = out
            .findings
            .iter()
            .filter(|f| f.id == "web.static-required");
        let lines: Vec<_> = errors.map(|f| f.range.as_ref().unwrap().line).collect();
        assert_eq!(lines, [4, 5], "{command}: {:#?}", out.findings);
    }
}

#[test]
#[ignore = "starts the web helper with Bun"]
fn browser_sandbox_requires_explicit_consent() {
    use std::os::unix::fs::PermissionsExt;
    let app = super::Scratch::new(&[
        ("app.json", MANIFEST),
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Hi\" testId=\"hi\"\n",
        ),
        (
            "app.test.contract",
            b"test \"read\"\n  expect text \"hi\" == \"Hi\"\n",
        ),
        (
            "chrome",
            b"#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$CAPTURE\"\n",
        ),
    ]);
    let chrome = app.0.join("chrome");
    std::fs::set_permissions(&chrome, std::fs::Permissions::from_mode(0o700)).unwrap();
    for setting in [None, Some("0"), Some("1"), Some("yes")] {
        let capture = app.0.join(setting.unwrap_or("default"));
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_exact"));
        command
            .current_dir(&app.0)
            .args(["test", "web", "--json"])
            .env("CHROME", &chrome)
            .env("CAPTURE", &capture)
            .env_remove("CHROME_NO_SANDBOX");
        if let Some(value) = setting {
            command.env("CHROME_NO_SANDBOX", value);
        }
        let out = command.output().unwrap();
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        if setting == Some("yes") {
            assert!(!capture.exists());
            assert!(result["result"]["tests"][0]["unknown"]
                .as_str()
                .unwrap()
                .contains("CHROME_NO_SANDBOX"));
            continue;
        }
        let args = std::fs::read_to_string(capture).unwrap_or_else(|_| panic!("{result}"));
        let disabled = setting == Some("1");
        assert_eq!(
            args.lines().any(|s| s == "--no-sandbox"),
            disabled,
            "{args}"
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).contains("CHROME_NO_SANDBOX=1"),
            disabled
        );
    }
}
