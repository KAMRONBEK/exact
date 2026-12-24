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
