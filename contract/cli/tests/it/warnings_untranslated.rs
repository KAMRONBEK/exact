//! `lower-text-untranslated`: words written in the view of an app that has tables of strings.

use crate::folder::Folder;

/// The source lines that the warning names in an app with one table for each of `languages`.
fn lines(view: &str, languages: &[&str]) -> Vec<u32> {
    let tables: Vec<_> = languages.iter().map(|l| (*l, TABLE)).collect();
    lines_with(view, &tables)
}

fn lines_with(view: &str, tables: &[(&str, &str)]) -> Vec<u32> {
    let folder = Folder::new();
    for (language, table) in tables {
        folder.write(&format!("strings/{language}.json"), table);
    }
    let source = format!("component App\n  state n = 1\n  view\n    column\n{view}");
    folder.write("app.contract", &source);
    let folder = folder.at("app.contract");
    let report =
        contract::CompileSession::new().check_path_source_for_target(&folder, &source, Some("web"));
    assert!(report.ok, "{source}\n{:?}", report.diagnostics);
    let found = report.diagnostics.iter();
    found
        .filter(|d| d.error.id == "lower-text-untranslated")
        .map(|d| d.error.span.line)
        .collect()
}

const TABLE: &str = r#"{"save": "Save"}"#;

const VIEW: &str = r#"      text "Welcome back"
      button "Delete"
      input placeholder="Your name" aria-label=t("save")
      text n > 1 ? "Many" : t("save")
      text `${n} unread`
      text t("save")
      text `${n}%`
      text "·"
      text "Exact" lang="en"
      image "symbol:star" alt=t("save")
"#;

#[test]
fn words_outside_the_tables_are_named_where_they_are_written() {
    assert_eq!(lines(VIEW, &["en", "de"]), [5, 6, 7, 8, 9]);
}

#[test]
fn joined_words_and_every_branch_are_named_in_source_order() {
    let view = r#"      text "Hello " + t("save")
      text `${n} ${n == 1 ? "item" : "items"}`
      if n > 1
        text "Many"
      else
        text "Few"
      select aria-label=t("save")
        option "Small" value="small"
      input type="range" min=0 max=9 value=n aria-label=t("save") aria-valuetext="three of nine"
      head title="Shop"
      head title=t("save") description=t("save")
      text `${n}${n > 1 ? "!" : "?"}`
      text t("save") + "!"
"#;
    assert_eq!(lines(view, &["en", "de"]), [5, 6, 6, 8, 10, 12, 13, 14]);
}

#[test]
fn a_picture_is_no_text_and_every_text_attribute_is_read() {
    let view = r#"      image "https://example.com/a.png" placeholder="assets/thumb.png" alt=t("save")
      select aria-label=t("save")
        optgroup label="Installed"
          option t("save") value="small"
      button t("save") id="tip" tip="Filter stations"
      button t("save") id="more" tip=t("save") tipMessage="Show nearby stations"
      text t("save") title="Saves the page"
"#;
    assert_eq!(lines(view, &["en", "de"]), [7, 9, 10, 11]);
}

/// The type pass leaves a component with eight calls unexpanded.
#[test]
fn words_passed_to_a_component_are_named_at_every_call_that_shows_them() {
    let view = |calls: usize, call: &str, body: &str| {
        let calls = call.repeat(calls);
        format!("{calls}\ncomponent Badge(label: string, kind: string)\n{body}\ncomponent Word(word: string)\n  view\n    text word\n")
    };
    let call = "      Badge(label=\"Draft\", kind=\"quiet\")\n";
    for calls in [1, 9] {
        let every: Vec<_> = (5..5 + calls as u32).collect();
        for body in [
            "  view\n    text label testId=kind\n",
            "  view\n    row\n      text `${label}: 1` testId=kind\n",
            "  view\n    row testId=kind\n      Word(word=label)\n",
            "  slot\n  view\n    row testId=kind\n      text label\n      children\n",
        ] {
            assert_eq!(
                lines(&view(calls, call, body), &["en", "de"]),
                every,
                "{body}"
            );
        }
        for body in [
            "  view\n    text t(\"save\") testId=label\n",
            "  view\n    text label lang=\"en\"\n",
            "  state names = [\"a\"]\n  view\n    column testId=label\n      for label in names key=label\n        text label\n",
        ] {
            assert_eq!(
                lines(&view(calls, call, body), &["en", "de"]),
                [0; 0],
                "{body}"
            );
        }
    }
}

#[test]
fn an_app_in_one_language_is_quiet() {
    assert_eq!(lines(VIEW, &["en"]), [0; 0]);
    assert_eq!(lines(VIEW, &["en", "en-GB"]), [0; 0]);
    assert_eq!(lines(VIEW, &["en", "zh-CN", "zh-TW"]).len(), 5);
    // An empty table chooses only how dates and numbers are written.
    assert_eq!(lines_with(VIEW, &[("en", TABLE), ("ja", "{}")]), [0; 0]);
}

#[test]
fn the_screen_for_an_unknown_address_is_named_by_the_route_it_lacks() {
    let check = |notfound: &str, shown: &str| {
        let folder = Folder::new();
        for language in ["en", "de"] {
            folder.write(&format!("strings/{language}.json"), TABLE);
        }
        let source = format!(
            r#"routes nav:
  home "/"
{notfound}component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      for entry in stack(nav) key=entry.id:
        if entry.name == "home":
          column navigationKey=`${{entry.id}}`:
            text t("save")
{shown}"#
        );
        folder.write("app.contract", &source);
        let path = folder.at("app.contract");
        let report = contract::CompileSession::new().check_path_source_for_target(
            &path,
            &source,
            Some("ios"),
        );
        assert!(report.ok, "{source}\n{:?}", report.diagnostics);
        let found = report.diagnostics.into_iter().map(|d| d.error);
        let found = found.filter(|e| e.id == "lower-text-untranslated");
        found.map(|e| (e.span.line, e.message)).collect::<Vec<_>>()
    };
    for (notfound, repair) in [
        ("", "Add `notfound` to `routes` and show a screen"),
        ("  notfound\n", ". Show a screen for `notfound`"),
    ] {
        let found = check(notfound, "");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].0 == 1 && found[0].1.contains(repair), "{found:?}");
    }
    let shown = r#"        if entry.name == "notfound":
          column navigationKey=`${entry.id}`:
            text t("save")
            link href="/":
              text t("save")
"#;
    assert_eq!(check("  notfound\n", shown), []);
}
