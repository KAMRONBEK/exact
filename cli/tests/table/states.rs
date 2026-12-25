use super::{finding, finding_sites, run, Files};

/// One named style serves every target. The web draws the hover and focus looks, and the
/// other hosts show the resting style.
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

/// The guide's example. Linux refuses its press look.
#[test]
fn a_press_look_passes_the_check_of_the_web_and_the_apple_and_android_hosts() {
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
    for host in ["ios", "macos", "android", "web"] {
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
fn linux_names_the_request_that_a_translated_app_cannot_make() {
    let app = br#"{"app":{"id":"org.example.words","name":"Words"},"strings":{"base":"en"}}"#;
    let source = br#"app App uses [http("https://words.example")]
source headline() -> string:
  url "https://words.example/today"

component App:
  resource news = headline() as shape string
  view:
    column:
      text t("hello")
      text news
"#;
    let files: Files = &[
        ("app.contract", source),
        ("app.json", app),
        ("strings/en.json", br#"{"hello":"Hello"}"#),
        ("strings/de.json", br#"{"hello":"Hallo"}"#),
    ];
    let (check, _) = run("exact check linux", files);
    assert_eq!(check.exit_code, 1);
    assert_eq!(
        check.findings[0].message,
        "Linux does not combine `headline` with translations, `exactTime()` or a countdown. Leave one of them out on Linux."
    );
}
