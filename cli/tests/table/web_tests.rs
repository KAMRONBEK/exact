use super::{examples, run, Scratch};

#[test]
fn fullscreen_commands_and_changes_name_their_supported_hosts() {
    let app = br#"component App:
  state full = false
  action changed(active: bool):
    full = active
  action toggle:
    if full:
      exitFullscreen()
    else:
      requestFullscreen("player")
  view:
    column id="player" fullscreenchange=changed:
      button "Toggle" press=toggle
"#;
    let files: super::Files = &[
        ("app.contract", app),
        (
            "app.json",
            br#"{"app":{"id":"org.example.player","name":"Player"}}"#,
        ),
    ];
    for host in ["ios", "android", "linux", "macos", "web"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(
            out.exit_code == 0,
            host == "web",
            "{host}: {:?}",
            out.findings
        );
        for name in ["requestFullscreen", "exitFullscreen", "fullscreenchange"] {
            let supported = host == "web" || host == "macos" && name == "exitFullscreen";
            let refusal = out.findings.iter().find(|f| f.message.contains(name));
            assert_eq!(
                refusal.is_none(),
                supported,
                "{host}: {name} {:?}",
                out.findings
            );
            if let Some(f) = refusal {
                assert!(f.message.contains("Remove"), "{host}: {f:?}");
            }
        }
    }
}

#[test]
fn web_tests_preflight_the_whole_case_before_launch() {
    let suite = br#"test "point" on web
  tap "go"
  tap "go" at 3 5
  clock settle
test "fault"
  fail call "undeclared" as unavailable times 1
test "device" on ios
  back
"#;
    let (out, _) = run(
        "exact test web screen.test.contract",
        &[("app.contract", b"broken"), ("screen.test.contract", suite)],
    );
    assert_eq!(out.exit_code, 1, "{out:?}");
    assert_eq!(out.findings.len(), 3);
    for (i, (line, reason)) in [(3, "tap"), (6, "fail"), (7, "ios")]
        .into_iter()
        .enumerate()
    {
        let row = &out.result["tests"][i];
        let finding = &out.findings[i];
        assert_eq!(finding.id, "verify.incomplete");
        let range = finding.range.as_ref().unwrap();
        assert_eq!(range.file, "screen.test.contract");
        assert_eq!(range.line, line);
        let why = row["unknown"].as_str().unwrap();
        assert!(
            why.contains(reason) && why.contains(&format!(":{line}:")),
            "{why}"
        );
        assert!(finding.message.contains(why));
        assert_eq!(row["inputs"], serde_json::json!([]));
        assert!(row["checkpoint"].is_null());
    }
}

#[test]
fn burst_needs_the_hostless_reply_schedule() {
    let suite = br#"test "edit"
  burst
    tap "go"
    type "go" "next"
"#;
    let files: super::Files = &[("app.contract", b"broken"), ("app.test.contract", suite)];
    for command in [
        "exact test web",
        "exact check web app.test.contract",
        "exact check ios app.test.contract",
        "exact check windows app.test.contract",
    ] {
        let (out, _) = run(command, files);
        let refusal = out
            .findings
            .iter()
            .find(|f| f.message.contains("`burst`"))
            .unwrap_or_else(|| panic!("{command}: {out:?}"));
        assert!(refusal.message.contains("exact test"), "{refusal:?}");
        assert!(refusal.message.contains("macOS or Linux"), "{refusal:?}");
        assert_eq!(refusal.range.as_ref().unwrap().line, 2);
    }
}

#[test]
fn host_checks_report_a_burst_beside_an_unrelated_syntax_error() {
    let suite = br#"test "edit"
  burst
    tap "go"
test "invalid"
  notACommand "go"
"#;
    for host in ["web", "ios"] {
        let (out, _) = run(
            &format!("exact check {host} app.test.contract"),
            &[("app.test.contract", suite)],
        );
        assert_eq!(out.result["errors"], 2, "{out:?}");
        for (line, reason) in [(2, "do not support `burst`"), (5, "notACommand")] {
            assert!(
                out.findings.iter().any(|f| f.message.contains(reason)
                    && f.range.as_ref().is_some_and(|r| r.line == line)),
                "{out:?}"
            );
        }
    }
}

#[test]
fn only_an_explicit_web_host_selects_browser_tests() {
    let suite = b"test \"browser\" on web\n  back\n";
    for (line, root) in [("exact test", ""), ("exact test ./web", "web/")] {
        let (out, _) = run(
            line,
            &[
                (&format!("{root}app.contract"), b"broken"),
                (&format!("{root}app.test.contract"), suite),
            ],
        );
        assert_eq!(
            out.result["tests"][0]["unknown"],
            "requires a host from web"
        );
    }
    let (out, _) = run("exact test ios", &[]);
    assert_eq!(out.findings[0].id, "cli.host-unsupported");
}

#[test]
#[ignore = "uses a real browser and its same-origin history"]
fn standalone_web_tests_use_the_selected_root_and_browser_inputs() {
    let tests = examples::authored_tests();
    let file = format!(
        r#"use Badge from "../shared/Badge.contract"
routes nav:
  tab home "/":
    detail "/detail"
  tab other "/other"
component Card:
  state query = "start"
  action change(value: string):
    query = value
  action go:
    nav = push(nav, "/detail")
  view:
    column:
      Badge()
      input value=query input=change aria-label="Search" testId="search"
      text query testId="echo"
      text top(nav).name testId="title"
      button "Go" press=go testId="go"
{}
test "no previous entry"
  expect text "badge" == "Hello"
  back
"#,
        tests.opening
    );
    let (out, _) = run(
        "exact test web components/Card.contract",
        &[
            ("app.contract", b"broken"),
            ("components/Card.contract", file.as_bytes()),
            (
                "shared/Badge.contract",
                b"component Badge:\n  view:\n    text \"Hello\" testId=\"badge\"\n",
            ),
        ],
    );
    let rows = &out.result["tests"];
    assert_eq!(out.exit_code, 1, "{out:?}");
    assert_eq!(out.findings.len(), 1, "{out:?}");
    assert_eq!(
        rows[0]["inputs"],
        serde_json::json!(["open /", "type search", "press go", "back"])
    );
    assert_eq!(rows[1]["inputs"], serde_json::json!(["open /other"]));
    assert_eq!(rows[2]["inputs"], serde_json::json!(["open /"]));
    assert!(rows[2]["failures"][0]
        .as_str()
        .unwrap()
        .contains("browser history"));
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_launch_settings_and_storage_are_per_case() {
    let app = br#"type Screen = { width: number, height: number, prefersColorScheme: string, prefersReducedMotion: bool }
type Clock = { epochAtZero: number, utcOffset: number, timeZone: string, locale: string }
component App:
  resource screen = exactViewport() as shape Screen
  resource wall = exactTime() as shape Clock
  state draft = "new" persist
  action change:
    draft = "edited"
  view:
    column:
      text `${screen.width}x${screen.height} ${screen.prefersColorScheme} ${screen.prefersReducedMotion ? "still" : "moving"}` testId="size"
      text `${wall.epochAtZero} ${wall.utcOffset} ${wall.timeZone}` testId="clock"
      text `${wall.locale} ${t("greeting")}` testId="locale"
      text draft testId="draft"
      button "Edit" testId="edit" press=change
"#;
    let suite = r#"test "phone":
  size 390x844
  prefer prefers-color-scheme dark
  prefer prefers-reduced-motion reduce
  epoch "2026-03-08T06:59:59Z"
  time-zone "America/New_York"
  stored draft "saved"
  before data
  expect text "size" == "390x844 dark still"
  expect text "clock" == "1772953199000 -300 America/New_York"
  expect text "draft" == "saved"
  tap "edit"
  expect text "draft" == "edited"
test "fresh":
  expect text "draft" == "new"
test "language":
  locale "fr-FR"
  expect text "locale" == "fr-FR Bonjour"
test "wrong viewport":
  size 420x500
  prefer prefers-color-scheme light
  prefer prefers-reduced-motion no-preference
  expect text "size" == "390x844 dark still"
test "wrong clock":
  epoch 1
  expect text "clock" == "0 0 UTC"
test "wrong language":
  locale "de-DE"
  expect text "locale" == "fr-FR Bonjour"
test "wrong draft":
  stored draft "second"
  expect text "draft" == "saved"
test "invalid draft":
  stored draft 1
  expect text "draft" == "new"
test "zone spelling":
  time-zone "Asia/Kolkata"
  expect text "clock" == "0 330 Asia/Kolkata"
test "invalid zone":
  time-zone "Invalid/City"
  expect text "clock" == "0 0 UTC"
"#;
    let files: super::Files = &[
        (
            "app.json",
            br#"{"app":{"id":"example.test","name":"Test"}}"#,
        ),
        ("app.contract", app),
        ("app.test.contract", suite.as_bytes()),
        ("strings/en.json", br#"{"greeting":"Hello"}"#),
        ("strings/fr.json", br#"{"greeting":"Bonjour"}"#),
    ];
    for command in ["exact test web", "exact test"] {
        let (out, _) = run(command, files);
        assert_eq!(out.result["tests"].as_array().unwrap().len(), 10);
        let mut lines = Vec::new();
        for f in &out.findings {
            assert_eq!(f.id, "verify.false", "{command}: {f:?}");
            lines.push(f.range.as_ref().unwrap().line);
        }
        assert_eq!(
            lines,
            [23, 26, 29, 32, 34, 40],
            "{command}: {:?}",
            out.findings
        );
    }
}

#[test]
#[ignore = "browser paint and a real app module"]
fn seeded_web_dark_paint_and_before_data() {
    let app = br##"component App:
  resource greeting = load() as shape string else empty()
  state reference = false
  action compare:
    reference = true
  view:
    column:
      box width=40 height=40 testId="tile" background-color=(reference ? "#000000" : "light-dark(#ffffff, #000000)")
      button "Compare" testId="compare" press=compare
      text (pending(greeting) ? "waiting" : greeting) testId="status"
"##;
    let suite = br#"test "dark":
  prefer prefers-color-scheme dark
  before data
  expect text "status" == "waiting"
  remember screenshot "tile" at 4 4 size 8 8 as dark
  tap "compare"
  expect screenshot "tile" at 4 4 size 8 8 matches dark
test "light":
  prefer prefers-color-scheme light
  expect text "status" == "ready"
  remember screenshot "tile" at 4 4 size 8 8 as light
  tap "compare"
  expect screenshot "tile" at 4 4 size 8 8 matches light
"#;
    let (out, _) = run(
        "exact test web",
        &[
            (
                "app.json",
                br#"{"app":{"id":"example.test","name":"Test"}}"#,
            ),
            ("app.contract", app),
            (
                "app.ts",
                br#"export function load(): string { return "ready" }"#,
            ),
            ("app.test.contract", suite),
        ],
    );
    assert_eq!(out.findings.len(), 1, "{out:?}");
    assert_eq!(out.findings[0].range.as_ref().unwrap().line, 13);
    assert!(out.findings[0].message.contains("crop pixel"), "{out:?}");
}

#[test]
#[ignore = "real browser and translated route guard"]
fn seeded_web_language_is_there_for_the_first_guard() {
    let suite = br#"test "french":
  locale "fr-FR"
  expect text "route" == "home"
  expect text "greeting" == "Bonjour"
  expect text "resolved" == "fr"
test "base":
  at "/other"
  expect text "greeting" == "Hello"
"#;
    // With and without a clock, the page keeps the language in a different place.
    let clock = "  resource wall = exactTime() as shape Clock\n";
    let field = "wall.resolvedLocale";
    for (clock, field) in [(clock, field), ("", "t(\"tag\")")] {
        let app = format!(
            r#"type Clock = {{ resolvedLocale: string }}
routes nav:
  home "/":
    when t("greeting") == "Bonjour" else redirect other
  other "/other"
component App:
{clock}  view:
    column:
      text top(nav).name testId="route"
      text t("greeting") testId="greeting"
      text {field} testId="resolved"
"#
        );
        let files: super::Files = &[
            (
                "app.json",
                br#"{"app":{"id":"example.test","name":"Test"}}"#,
            ),
            ("app.contract", app.as_bytes()),
            ("app.test.contract", suite),
            ("strings/en.json", br#"{"greeting":"Hello","tag":"en"}"#),
            ("strings/fr.json", br#"{"greeting":"Bonjour","tag":"fr"}"#),
        ];
        for command in ["exact test", "exact test web"] {
            let (out, _) = run(command, files);
            assert_eq!(out.exit_code, 0, "{command} {field}: {:?}", out.findings);
        }
    }
}

#[test]
fn web_tests_refuse_every_other_step_before_launch() {
    use contract_syntax::Step;
    use std::collections::BTreeSet;

    // ExpectPerf must follow Perf. A refusal names the enclosing block.
    let refused = r#"tap "id" expect refusal
tap "id" drag 10 0
scroll "id"
tap "@browser" dismissed
expect sent save times == 0
expect state x == state y
prefer visibility-state hidden
stored secret "auth.token" "fixture-canary"
expect stored secret "auth.token" none
answer fetch "/a" with 200 {}
answer events "message" with [at 99 {}]
fail fetch "/a"
answer call "op" with 1
fail call "op" as unavailable times 1
fail call "op" as error "closed" times 1
defer send saved
release send saved
defer fetch "/a" method GET
release fetch "/a" method GET times 1
emit "id" done with 1
release emit first
pass fetch "/a"
request POST "/a" {}
fresh
seed 1
type "id" "x" expect refusal
type "id" key "Escape"
pick "id" cancel
authorize cancel
type "id" copy
clock settle
rotate portrait
fold 130
keyboard height 100
await keyboard overlap
resize 500x700
screenshot "file.png"
expect refusal "edit"
expect disabled "id"
expect focused "id"
expect layout "id" left == 0
expect name "id" == "A"
expect drag "id" has "text/plain" == "A"
reload
close
expect state x == 0
expect mediasession title == "Song"
expect mediasession has "play"
expect sound has "note"
expect wakelock held
tap midi "keys" 90 00 08
burst
    tap "id"
perf
    tap "id"
  expect perf built "id" <= 1
expect fetch "/a" method POST times == 1
expect request GET "/a"
expect no requests
expect no failures
type "id" "x" append
tap "id" modifiers "Shift"
tap "id" at 3 5
tap "id" dragenter text "A"
tap "id" drop text "A"
tap "id" hover
tap "id" dblclick
tap "id" contextmenu
tap "id" into "key"
tap "id" history -1
tap "id" pinch 2
tap "id" wheel 1 2
tap "id" mediasession "play"
"#;
    let mut suite = String::new();
    for (n, line) in refused.lines().enumerate() {
        if !line.starts_with(' ') {
            suite.push_str(&format!("test \"case {n}\"\n  "));
        }
        suite.push_str(line);
        suite.push('\n');
    }
    let tests = contract::tests(&suite).unwrap();
    let mut kinds = BTreeSet::from([
        "At",
        "Size",
        "Epoch",
        "TimeZone",
        "Locale",
        "Stored",
        "BeforeData",
        "Back",
        "ExpectText",
        "ExpectTree",
        "ScreenshotRegion",
        "Tap",
        "Type",
    ]);
    kinds.extend(tests.iter().flat_map(|t| t.steps.iter().map(Step::kind)));
    assert_eq!(kinds, Step::KINDS.iter().copied().collect());
    let (out, _) = run(
        "exact test web",
        &[
            ("app.contract", b"broken"),
            ("app.test.contract", suite.as_bytes()),
        ],
    );
    assert_eq!(out.findings.len(), tests.len());
    for (case, finding) in tests.iter().zip(out.findings) {
        assert_eq!(finding.id, "verify.incomplete");
        if let Some((word, _)) = case.steps[0].secret_step() {
            assert!(finding.message.contains(word));
            assert!(!finding.message.contains("fixture-canary"));
        }
        if matches!(
            case.steps[0],
            Step::DeferSend { .. }
                | Step::ReleaseSend { .. }
                | Step::DeferFetch { .. }
                | Step::ReleaseFetch { .. }
                | Step::Emit { .. }
                | Step::ReleaseEmit { .. }
                | Step::FailCall { .. }
        ) {
            assert!([
                "send saved",
                "fetch \"/a\" method GET",
                "emit \"id\" done with 1",
                "release emit first",
                "fail call",
            ]
            .iter()
            .any(|words| finding.message.contains(words)));
            assert!(finding.message.contains("`exact test` without a host"));
        }
        assert_eq!(
            finding.range.unwrap().line,
            case.steps[0].span().line as usize
        );
        assert!(
            finding.message.contains("web tests do not support"),
            "{}",
            finding.message
        );
    }
}

#[test]
fn the_grammar_reference_separates_the_steps_exact_test_cannot_run() {
    let examples = examples::authored_tests();
    let hostless = examples.hostless.len();
    let mut cases = examples.hostless;
    cases.extend(examples.unsupported);
    let suite = cases.concat();
    let app = br#"use Reading, handwriting-pad from "local/handwriting"
component App:
  state draft = "" persist
  resource meals = loadMeals() as shape string else empty()
  action ink(count: number):
    draft = `${count}`
  action recognize(result: Reading):
    draft = result.text
  view:
    column:
      text(meals)
      handwriting-pad(request=1, strokes=ink, recognized=recognize, testId="pad")
"#;
    let dir = Scratch::new(&[
        ("app.contract", app),
        (
            "app.json",
            include_bytes!("../../../session/tests/fixtures/handwriting/app.json"),
        ),
        (
            "modules/handwriting/module.contract",
            include_bytes!(
                "../../../session/tests/fixtures/handwriting/modules/handwriting/module.contract"
            ),
        ),
        (
            "app.ts",
            br#"export const grants = "secret.keep auth.token";"#,
        ),
        ("app.test.contract", suite.as_bytes()),
    ]);
    // A request example must never reach the developer's test server.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["test", "--json"])
        .current_dir(&dir.0)
        .env_remove("EXACT_TEST_SERVER")
        .env_remove("EXACT_TEST_PERSONAS")
        .output()
        .unwrap();
    let out: serde_json::Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"));
    let tests = out["result"]["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"));
    assert_eq!(tests.len(), cases.len());
    for (index, (source, test)) in cases.iter().zip(tests).enumerate() {
        // A supported step can still fail, for example when its target is absent.
        let refused = test["unknown"]
            .as_str()
            .is_some_and(|s| s.contains("requires a host"))
            || test["failures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f.as_str().unwrap().contains("the hostless test cannot"));
        assert_eq!(refused, index >= hostless, "{source}{test}");
    }
}

#[test]
fn screenshots_are_local_to_a_case_and_need_a_presenter() {
    let save = r#"remember screenshot "stage" at 96 88 size 120 40 as typed"#;
    let check = r#"expect screenshot "stage" at 96 88 size 120 40 matches typed"#;
    let case = format!("test \"put\"\n  {save}\n  {check} within 2\n");
    let (out, _) = run(
        "exact test",
        &[
            ("app.contract", b"broken"),
            ("app.test.contract", case.as_bytes()),
        ],
    );
    let row = &out.result["tests"][0];
    assert_eq!(out.findings[0].id, "verify.incomplete", "{out:?}");
    assert!(row["unknown"].as_str().unwrap().contains("exact test web"));
    assert_eq!(row["inputs"], serde_json::json!([]));
    let steps: serde_json::Value =
        serde_json::from_str(&contract::tests_json(&contract::tests(&case).unwrap())).unwrap();
    assert_eq!(
        steps[0]["steps"],
        serde_json::json!([
            {"op":"remember-screenshot","target":"stage","rect":[96,88,120,40],"name":"typed","line":2},
            {"op":"expect-screenshot","target":"stage","rect":[96,88,120,40],"name":"typed","within":2,"line":3}
        ])
    );
    for bad in [
        format!("{case}test \"next\"\n  {check}\n"),
        case.replace(check, save).replace(" within 2", ""),
        case.replace("96 88", "-1 88"),
        case.replace("120 40", "120 0"),
        case.replace("within 2", "within 256"),
        case.replace("within 2", "within 1.5"),
        case.replacen("120 40", "40 120", 1),
    ] {
        assert!(contract::tests(&bad).is_err(), "{bad}");
    }
}

#[test]
fn check_names_the_host_for_an_inline_screenshot_test() {
    let source = r#"component App:
  view:
    box testId="stage" width=20 height=20
test "read":
  remember screenshot "stage" at 0 0 size 1 1 as original
  expect screenshot "stage" at 0 0 size 1 1 matches original
"#;
    let manifest = br#"{"name":"Stage","app":{"id":"test.stage","name":"Stage"}}"#;
    let check = |host, text: &str| {
        run(
            host,
            &[("app.contract", text.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let out = check("exact check ios", source);
    assert_eq!(out.exit_code, 1, "{out:?}");
    assert!(out.findings[0].message.contains("exact test web"));
    assert_eq!(out.findings[0].range.as_ref().unwrap().line, 5);
    assert_eq!(check("exact check web", source).exit_code, 0);
    let app = Scratch::new(&[("app.contract", source.as_bytes()), ("app.json", manifest)]);
    for host in ["ios", "windows"] {
        let errors = contract::compile_path_ported_for_target(&app.0.join("app.contract"), host)
            .err()
            .expect("native publication must agree with admission");
        assert_eq!(errors[0].id, "screenshot-target");
    }
    let web = source.replace("\"read\":", "\"read\" on web:");
    assert_eq!(check("exact check ios", &web).exit_code, 0);
}

#[test]
fn widget_attributes_are_checked_by_host_and_named_in_refusals() {
    let check = |host: &str, app: &[u8]| {
        let manifest = br#"{"app":{"id":"org.example.widgets","name":"Widgets"}}"#;
        run(
            &format!("exact check {host}"),
            &[("app.contract", app), ("app.json", manifest)],
        )
        .0
    };
    let app = br#"component App:
  view:
    column:
      row role="tablist" aria-multiselectable=true aria-label="Views"
      table aria-rowcount=80 aria-colcount=5:
        tr aria-rowindex=2:
          td aria-colindex=2:
            text "Record"
      button "On" role="checkbox" aria-readonly=true
      button "Choice" role="radio" aria-setsize=-1 aria-posinset=2 aria-roledescription="dial"
"#;
    for host in ["web", "ios", "macos", "android"] {
        let out = check(host, app);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    for (role, name, value) in [
        ("listbox", "multiselectable", "false"),
        ("checkbox", "readonly", "true"),
        ("radio", "posinset", "3"),
        ("radio", "setsize", "-1"),
        ("table", "rowcount", "0"),
        ("table", "colcount", "1"),
        ("row", "rowindex", "2"),
        ("row", "colindex", "1"),
        ("group", "roledescription", r#""carousel""#),
    ] {
        let attr = format!("aria-{name}");
        let source = format!("component App:\n  view:\n    box role=\"{role}\" aria-label=\"Probe\" {attr}={value}\n");
        for host in ["linux", "windows"] {
            let out = check(host, source.as_bytes());
            assert_ne!(out.exit_code, 0, "{host} accepted {attr}");
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains(&attr) && f.message.contains("Remove")),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn fixed_position_is_web_only_and_outside_virtual_rows() {
    let manifest = br#"{"app":{"id":"org.example.page","name":"Page"}}"#;
    let check = |host: &str, app: &str| {
        run(
            &format!("exact check {host}"),
            &[("app.contract", app.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let page = "component App:\n  view:\n    box position=\"fixed\" bottom=16 right=16 width=48 height=48\n";
    let web = check("web", page);
    assert_eq!(web.exit_code, 0, "{:?}", web.findings);
    for host in ["ios", "android", "macos", "linux", "windows"] {
        let out = check(host, page);
        assert_ne!(out.exit_code, 0, "{host}");
        assert!(
            out.findings.iter().any(|f| f
                .message
                .contains(r#"`position="fixed"` is drawn on the web only"#)
                && f.message.contains("absolute")
                && f.range.is_some()),
            "{host}: {:?}",
            out.findings
        );
    }
    let choice = r#"component App:
  state pinned = false
  view:
    box position=(pinned ? "fixed" : "absolute") right=16
"#;
    let inactive = check("ios", choice);
    assert!(inactive
        .findings
        .iter()
        .any(|f| f.message.contains("drawn on the web only")));
    let list = r#"component App:
  view:
    list virtualized=true height=240:
      for i in range(100) key=i:
        column height=40:
          box position="fixed" top=0
"#;
    let guarded = r#"component App:
  state query = ""
  state pinned = "fixed"
  action search(s: string):
    query = s
  view:
    column:
      input aria-label="Search" value=query input=search
      list listStyle="none" virtualized=true height=240:
        for i in range(100) key=i:
          column height=40:
            box position=(query.isEmpty() ? pinned : "absolute") top=0
"#;
    let shared = r#"component App:
  view:
    list listStyle="none" virtualized=true height=240:
      for i in range(100) key=i:
        column height=40:
          Badge(label="First")
          Badge(label="Second")
          Badge(label="Third")
          Badge(label="Fourth")
          Badge(label="Fifth")
component Badge:
  props:
    label: string
  view:
    column:
      text label position="fixed" top=0
"#;
    assert_eq!(contract::compile(shared).unwrap().component_defs.len(), 1);
    for source in [list, guarded, shared] {
        let out = check("web", source);
        assert_ne!(out.exit_code, 0);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("Put the fixed box outside the `list`")),
            "{:?}",
            out.findings
        );
    }
    let native = check("ios", guarded);
    assert!(
        native
            .findings
            .iter()
            .any(|f| f.message.contains("drawn on the web only")),
        "{:?}",
        native.findings
    );
    let open = r#"component App:
  state place: string = "absolute"
  action set(s: string):
    place = s
  view:
    column:
      box position=place
      input aria-label="Position" value=place input=set
"#;
    let out = check("ios", open);
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("style-binding.computed")),
        "{:?}",
        out.findings
    );
    assert!(out
        .findings
        .iter()
        .all(|f| !f.message.contains("layout.position.fixed")));
}

#[test]
fn stored_secrets_check_names_and_require_the_hostless_driver() {
    let source = br#"test "workspace":
  stored secret "app.session" "fixture-canary"
  open "/"
  expect stored secret "app.session" none
"#;
    let files: super::Files = &[
        ("app.test.contract", source),
        (
            "app.ts",
            br#"export const grants = "secret.keep app.session";"#,
        ),
    ];
    let (checked, _) = run("exact check app.test.contract", files);
    assert_eq!(checked.result["ok"], true, "{checked:?}");
    let (unknown, _) = run("exact check app.test.contract", &files[..1]);
    let undeclared = unknown.findings.iter();
    let undeclared = undeclared.filter(|f| f.message.contains("secret.keep app.session"));
    assert_eq!(undeclared.count(), 2, "{unknown:?}");
    for host in ["ios", "android", "web"] {
        let (out, _) = run(&format!("exact check {host} app.test.contract"), files);
        for word in ["stored secret", "expect stored secret"] {
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains(&format!("`{word}`"))
                        && f.message.contains("exact test")),
                "{out:?}"
            );
        }
        assert!(!format!("{out:?}").contains("fixture-canary"));
    }
}

#[test]
fn check_accepts_a_test_file_beside_its_app() {
    let check = |suite: &[u8]| {
        run(
            "exact check app.test.contract",
            &[
                (
                    "app.contract",
                    b"component App\n  view\n    text \"Ready\" testId=\"status\"\n",
                ),
                ("app.test.contract", suite),
            ],
        )
        .0
    };
    let out = check(b"test \"ready\"\n  expect text \"status\" == \"Ready\"\n");
    assert_eq!(out.exit_code, 0, "{out:?}");
    assert_eq!(out.result["ok"], true);
    let property = check(b"always \"whole\":\n  expect state count whole\n");
    assert_eq!(property.exit_code, 0, "{property:?}");
    for empty in [&b""[..], b"// No tests yet.\n"] {
        let out = check(empty);
        assert_eq!(out.exit_code, 1, "{out:?}");
        assert!(out.findings[0].message.contains("a test or a property"));
    }
    let broken = check(b"test \"ready\"\n  tapp \"status\"\n");
    assert_eq!(broken.exit_code, 1);
    assert_eq!(broken.findings.len(), 1);
    assert!(broken.findings[0].message.contains("syntax-expected-step"));
}

#[test]
fn host_checks_and_the_browser_refuse_a_failed_call() {
    let suite = br#"test "payment"
  fail call "pay" as error "card_declined" times 1
  fail call "refund" as unavailable times 1
"#;
    let files: super::Files = &[("app.contract", b"broken"), ("app.test.contract", suite)];
    for host in ["ios", "android", "macos", "linux", "windows", "web"] {
        let (out, _) = run(&format!("exact check {host} app.test.contract"), files);
        assert_eq!(out.findings.len(), 2, "{out:?}");
        for (line, refusal) in (2..).zip(&out.findings) {
            assert_eq!(refusal.range.as_ref().unwrap().line, line);
            for expected in [host, "fail call", "exact test"] {
                assert!(refusal.message.contains(expected), "{out:?}");
            }
        }
    }
    let (out, _) = run("exact test web", files);
    let row = &out.result["tests"][0];
    assert!(
        row["unknown"].as_str().unwrap().contains("fail call"),
        "{out:?}"
    );
    assert_eq!(row["inputs"], serde_json::json!([]));
}
