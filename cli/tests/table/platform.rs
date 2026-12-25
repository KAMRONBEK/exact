//! An `if` on `exactPage().platform` in a build for one host (LLP 1258.003 D4).

use super::android::run_app;
use super::{finding, finding_sites};

const HOSTS: [&str; 4] = ["android", "ios", "macos", "web"];

/// The page's declaration and an app with `body` in its column.
fn app(declarations: &str, body: &str) -> String {
    let body: String = body.lines().map(|line| format!("      {line}\n")).collect();
    format!(
        "type Page = {{ platform: string }}

component App:
  resource page = exactPage() as shape Page
{declarations}  view:
    column:
{body}"
    )
}

/// A look that only the web draws, beside a control that Android cannot draw.
const GUARDED: &str = r#"if page.platform == "web":
  button "Web" appearance="none" class=Hot press=load
if page.platform == "ios":
  scroll height=120 refresh=load refreshing=busy:
    text "Pull"
text `${loads}`"#;

const GUARDED_NAMES: &str = "  state loads = 0
  state busy = false
  action load:
    loads = loads + 1
";

const HOT: &str = "
style Hot:
  color=\"#008800\"
  :hover:
    color=\"#00aa00\"
  :focus-visible:
    color=\"#00cc00\"
";

#[test]
fn a_host_admits_its_own_arms_and_no_others() {
    let guarded = app(GUARDED_NAMES, GUARDED) + HOT;
    let pull = "host.android.pull-to-refresh";
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
        "exact check ios",
        "exact check macos",
        "exact check web",
    ] {
        let out = run_app(command, &guarded);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
    // The same attributes where Android shows them are refused where they are written.
    let reachable = guarded.replace("== \"ios\"", "!= \"ios\"");
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, &reachable);
        assert_eq!(out.exit_code, 1, "{command}");
        assert_eq!(finding_sites(&out, pull)[0], ("app.contract", 14));
    }
    // A condition that can change keeps both arms, and so does the check without a host.
    let changing = guarded.replace("== \"ios\"", "== \"ios\" || busy");
    let out = run_app("exact check android", &changing);
    assert!(finding(&out, pull).is_some(), "{:?}", out.findings);
}

#[test]
fn a_fault_in_the_arm_of_another_host_is_refused_as_without_a_host() {
    let scroll = "scroll:\n    text \"Body\"";
    for (fault, id) in [
        ("text (", "syntax-"),
        ("text missing", "type-unknown-name"),
        ("text \"x\" class=Missing", "lower-unknown-class"),
        ("text \"x\" flex=page.platform", "lower-attr-type"),
        ("column \"bad\"", "lower-positional"),
        ("text \"one\" \"two\"", "lower-positional"),
        (scroll, "lower-scroll-unbounded"),
    ] {
        for arm in ["ios", "web"] {
            let source = app(
                "",
                &format!("if page.platform == \"{arm}\":\n  {fault}\nelse:\n  text \"Other\""),
            );
            let refused = |command: &str| {
                let out = run_app(command, &source);
                assert_eq!(out.exit_code, 1, "{command}: {source}");
                let found = out.findings.iter().map(|f| {
                    let at = f.range.as_ref().map(|r| (r.start, r.end));
                    (f.message.clone(), at)
                });
                found.collect::<Vec<_>>()
            };
            let whole = refused("exact check");
            assert!(whole[0].0.contains(&format!("[{id}")), "{whole:?}");
            for host in HOSTS {
                assert_eq!(refused(&format!("exact check {host}")), whole, "{source}");
            }
        }
    }
    let svg = "svg width=20 height=20:\n    line x1=1 y1=1 x2=10 y2=10 stroke=\"black\"";
    for arm in ["ios", "web"] {
        let source = app("", &format!("if page.platform == \"{arm}\":\n  {svg}"));
        for host in HOSTS {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_arm_that_is_left_out_still_settles_types() {
    let source = app(
        "  state query = none
  state notes = []
  state recent: string[3] = []
  state busy = false
  action search(value):
    query = some(value)
  action add(note):
    notes = [note]
  action keep(rows):
    recent = rows
  action load:
    busy = false
",
        "if page.platform == \"web\":
  input aria-label=\"Search\" change=search
  button \"Add\" press=add(\"a\")
  button \"Keep\" press=keep(recent)
if page.platform == \"ios\":
  scroll height=120 refresh=load refreshing=busy:
    text \"Pull\"",
    );
    // A routed root has the router before its own states.
    let routed = format!("routes nav:\n  home \"/\"\n\n{source}");
    for source in [source, routed] {
        for host in HOSTS {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}\n{source}", out.findings);
        }
    }
}

#[test]
fn a_local_id_can_belong_to_an_arm_that_is_left_out() {
    let field = app(
        &format!("  derive fieldID = localId(\"field\")\n{GUARDED_NAMES}"),
        &format!("{GUARDED}\nif page.platform == \"web\":\n  input id=fieldID aria-label=\"Name\""),
    ) + HOT;
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), &field);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_name_for_an_element_of_an_arm_that_is_left_out_keeps_both_arms() {
    let source = "routes nav:
  home \"/\"

type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for screen in stack(nav) key=screen.id:
        column navigationKey=screen.id.toString() navigationScroll=\"body\" height=\"100%\":
          header:
            h1 \"Home\"
          if page.platform == \"ios\":
            scroll id=\"body\" flex=1 min-height=0:
              text \"Rows\"
          else:
            text \"Rows\"
";
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn the_declared_platforms_include_the_target_even_if_no_read_is_left() {
    let source = app("", "if page.platform == \"web\":\n  text \"Web\"")
        .replace("platform: string", "platform: enum<\"web\", \"ios\">");
    for (host, code) in [("web", 0), ("ios", 0), ("android", 1)] {
        let out = run_app(&format!("exact check {host}"), &source);
        assert_eq!(out.exit_code, code, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_published_page_is_the_page_written_for_the_web() {
    let publish = |source: &str| {
        let dir = tempfile::tempdir().unwrap();
        let site = dir.path().join("site");
        let manifest = r#"{"app":{"id":"org.exact.test","name":"Test"}}"#;
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let built = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
            .args(["--static-web", "build"])
            .arg(dir.path())
            .arg("--out")
            .arg(&site)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let files = std::fs::read_dir(&site).unwrap().map(|entry| {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            (path.file_name().unwrap().to_owned(), bytes)
        });
        files.collect::<std::collections::BTreeMap<_, _>>()
    };
    let frame = "
component Frame:
  slot
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == \"web\":
        column testId=\"wide\":
          children
      else:
        row testId=\"narrow\":
          children

component Counter:
  state count = 0
  action add:
    count = count + 1
  view:
    button `Count ${count}` press=add
";
    let live = "
if page.onLine:
  text \"Online\"
Frame():
  Counter()";
    let guarded = app(GUARDED_NAMES, &(GUARDED.to_owned() + live)) + HOT + frame;
    let guarded = guarded.replace("{ platform: string }", "{ platform: string, onLine: bool }");
    let web = guarded
        .replace(
            "      if page.platform == \"web\":\n        button",
            "      button",
        )
        .replace("      if page.platform == \"ios\":\n", "")
        .replace(
            "        scroll height=120 refresh=load refreshing=busy:\n          text \"Pull\"\n",
            "",
        )
        .replace(
            "      if page.platform == \"web\":\n        column testId=\"wide\":\n          children\n      else:\n        row testId=\"narrow\":\n          children\n",
            "      column testId=\"wide\":\n        children\n",
        );
    assert!(!web.contains("page.platform"), "{web}");
    let (guarded, web) = (publish(&guarded), publish(&web));
    let html = String::from_utf8_lossy(&guarded[std::ffi::OsStr::new("index.html")]);
    assert!(html.contains("wide") && !html.contains("narrow"), "{html}");
    assert!(guarded == web, "{html}");
}
