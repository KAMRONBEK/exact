use super::{finding, finding_sites, run, Files};

/// One named style serves every target. A host shows the resting style for the rows that it does
/// not draw.
const SHARED: &[u8] = br##"style Tool:
  padding=8  background-color="light-dark(#f1f3f5, #1c1f24)"
  :hover:
    background-color="light-dark(#e5e7eb, #2a2f36)"
    color="AccentColor"
    box-shadow="0 1px 2px #0003"
  :focus-visible:
    outline="2px solid AccentColor"
    scale=1.02

component App:
  state count = 0
  action cut:
    count = count + 1
  view:
    column:
      button class=Tool appearance="none" press=cut:
        text `Cut ${count}`
      box class=Tool:
        text "Rows"
"##;

const MANIFEST: &[u8] = br#"{"name":"Tools","app":{"id":"com.example.tools","name":"Tools"}}"#;

#[test]
fn hover_and_focus_looks_pass_the_check_of_every_host() {
    let files: Files = &[("app.contract", SHARED), ("app.json", MANIFEST)];
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (out, _) = run(&format!("exact check {host} --strict"), files);
        let found = finding(&out, "table.looks");
        assert!(found.is_none(), "{host}: {found:?}");
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

/// The guide's example.
#[test]
fn a_press_look_passes_the_check_of_every_host() {
    let app = br##"style Tool:
  padding=8  border-radius=8  background-color="light-dark(#f1f3f5, #1c1f24)"
  :hover:
    background-color="light-dark(#e5e7eb, #2a2f36)"
  :focus-visible:
    outline="2px solid AccentColor"
  :active:
    background-color="light-dark(#d1d5db, #374151)"

component App:
  state count = 0
  action cut:
    count = count + 1
  view:
    button class=Tool press=cut:
      text "Cut"
"##;
    let files: Files = &[("app.contract", app), ("app.json", MANIFEST)];
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (out, _) = run(&format!("exact check {host} --strict"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

/// The resting outline holds the same facts as the look's.
#[test]
fn a_resting_style_still_names_a_row_that_only_a_look_may_use() {
    let resting = br#"component App:
  view:
    column:
      box outline="2px solid AccentColor":
        :focus-visible:
          outline="2px solid AccentColor"
        text "Rows"
"#;
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", resting), ("app.json", MANIFEST)],
    );
    assert!(finding(&out, "table.looks").is_none());
    assert_eq!(
        finding_sites(&out, "style.outline_width"),
        [("app.contract", 4)]
    );
}

#[test]
fn a_refusal_names_what_the_app_wrote_and_what_to_write_instead() {
    let app = br#"component App:
  state hit = ""
  action find(e: PointerEvent):
    hit = elementFromPoint(e.clientX, e.clientY) ?? ""
  view:
    scroll height=200 overscroll-behavior-x="none" pointermove=find:
      text hit
"#;
    let files: Files = &[("app.contract", app), ("app.json", MANIFEST)];
    let (out, _) = run("exact check ios", files);
    for (key, starts, repair) in [
        (
            "stdlib.elementFromPoint",
            "The ios host does not take `elementFromPoint` (1 occurrence)",
            "`frame(id)`",
        ),
        (
            "style.overscroll_behavior_x",
            "The ios host does not take `overscroll-behavior-x` (1 occurrence)",
            "`by platform`",
        ),
    ] {
        let message = &finding(&out, key).unwrap().message;
        assert!(
            message.starts_with(starts) && message.contains(repair),
            "{message}"
        );
    }
}

#[test]
fn a_translated_app_reads_the_page_and_offers_a_choice_on_every_host() {
    let app = br#"{"app":{"id":"org.example.words","name":"Words"},"strings":{"base":"en"}}"#;
    let source = r#"type Page = { hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  state size = "small"
  action choose(value: string):
    size = value
  view:
    column:
      text t("hello")
      text (page.hasFocus ? "Active" : "Inactive")
      select value=size change=choose aria-label="Size":
        option "Small" value="small"
        option "Large" value="large"
"#;
    let files: Files = &[
        ("app.contract", source.as_bytes()),
        ("app.json", app),
        ("strings/en.json", br#"{"hello":"Hello"}"#),
        ("strings/de.json", br#"{"hello":"Hallo"}"#),
    ];
    for host in ["android", "ios", "linux", "macos", "web", "windows"] {
        let (check, _) = run(&format!("exact check {host}"), files);
        assert_eq!(check.exit_code, 0, "{host}: {:?}", check.findings);
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        let (plan, _) = run("exact build linux --release --plan", files);
        assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
        assert_eq!(plan.result["host"]["runner"], "exact-linux-timed-commands");
    }
}

#[test]
fn linux_names_the_request_that_an_app_with_its_version_cannot_make() {
    let app = br#"{"app":{"id":"org.example.words","name":"Words","version":"1.0.0"},"strings":{"base":"en"}}"#;
    let check = |version: &str| {
        let source = format!(
            r#"type Facts = {{ seq: number, version: string }}
app App uses [http("https://words.example")]
source headline() -> string:
  url "https://words.example/today"

component App:
  resource news = headline() as shape string
{version}
  view:
    column:
      text t("hello")
      text news
"#
        );
        let files: Files = &[
            ("app.contract", source.as_bytes()),
            ("app.json", app),
            ("strings/en.json", br#"{"hello":"Hello"}"#),
            ("strings/de.json", br#"{"hello":"Hallo"}"#),
        ];
        run("exact check linux", files).0
    };
    let translated = check("");
    assert_eq!(translated.exit_code, 0, "{:?}", translated.findings);
    let versioned = check("  resource release = exactDelivery() as shape Facts");
    assert_eq!(versioned.exit_code, 1);
    assert_eq!(
        versioned.findings[0].message,
        "Linux does not combine `headline` with `exactDelivery()` or `exactActivities()`. Leave one of them out on Linux."
    );
}

/// A value that a host can give is written once for all hosts.
#[test]
fn a_value_of_every_host_needs_no_branch() {
    let app = |body: &str| {
        format!(
            r#"component App:
  state on = false
  state level = 3
  state name = "a"
  state size = "shrink"
  action press:
    on = !on
  action slide(value: number):
    level = value
  view:
    column:
      {body}
"#
        )
    };
    let look = |scale: &str| {
        format!("button appearance=\"none\" press=press:\n        :active:\n          scale={scale}\n        text \"Go\"")
    };
    let mut cases = vec![
        look("0.9"),
        look("\"shrink\""),
        look("(on ? \"shrink\" : \"rest\")"),
        look("size"),
        "text \"**Plain**\" markup=\"none\"".into(),
        "textarea bind=name markup=\"none\" aria-label=\"Name\"".into(),
    ];
    for control in [
        "input type=\"range\" APPEARANCE min=0 max=9 value=level input=slide aria-label=\"Level\"",
        "input type=\"checkbox\" APPEARANCE checked=on aria-label=\"On\"",
        "progress APPEARANCE value=level max=9 aria-label=\"Level\"",
        "select APPEARANCE bind=name aria-label=\"Name\":\n        option \"A\" value=\"a\"",
    ] {
        cases.push(control.replace("APPEARANCE ", ""));
        cases.push(control.replace("APPEARANCE", "appearance=\"auto\""));
    }
    let design = b"forma tools\n\ntheme\n  rest = 1\n  shrink = 0.9\n";
    for body in cases {
        let app = app(&body);
        let files: Files = &[
            ("app.contract", app.as_bytes()),
            ("app.forma", design),
            ("app.json", MANIFEST),
        ];
        for host in ["ios", "macos", "android", "linux", "web", "windows"] {
            let (out, _) = run(&format!("exact check {host}"), files);
            assert_eq!(out.exit_code, 0, "{host}: {body}: {:?}", out.findings);
        }
    }
    // Only a press takes a number of the design as its `scale`.
    let app = app("text \"Go\" scale=size");
    let files: Files = &[
        ("app.contract", app.as_bytes()),
        ("app.forma", design),
        ("app.json", MANIFEST),
    ];
    let (out, _) = run("exact check web", files);
    assert_ne!(out.exit_code, 0, "{:?}", out.findings);
}
