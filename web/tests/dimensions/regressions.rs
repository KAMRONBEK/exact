use super::{fs, html, publish, Path, SHEET};

/// A length that nothing changes is written out in the document, and once more where a script
/// draws its element. A choice that cannot be reached is not in the page.
struct Written<'a> {
    source: &'a str,
    lengths: &'a [&'a str],
    unreached: &'a str,
    /// The largest release document, in bytes. `None` for a page that needs its script.
    raw: Option<usize>,
}

impl Written<'_> {
    fn failures(&self) -> Vec<String> {
        let mut failures = Vec::new();
        for development in [false, true] {
            let (dir, result) = publish(self.source, development);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let document = html(dir.path());
            let mut check = |holds: bool, what: &str| {
                if !holds {
                    failures.push(format!("{what}, development={development}"));
                }
            };
            // Development always sends the script.
            let scripted = development || self.raw.is_none();
            let (mut markup, mut script, mut rest) = (String::new(), String::new(), &document[..]);
            while let Some((before, after)) = rest.split_once("<script") {
                let (body, after) = after.split_once("</script>").expect("a closed script");
                markup.push_str(before);
                script.push_str(body);
                rest = after;
            }
            markup.push_str(rest);
            check(script.is_empty() != scripted, "script");
            for length in self.lengths {
                // A property name starts after a quote or a semicolon, so `min-width` is another.
                let declared = format!("{length};");
                let count = |part: &str| {
                    let found = part.match_indices(&declared);
                    found
                        .filter(|(at, _)| part[..*at].ends_with(['"', ';']))
                        .count()
                };
                let found = [count(&markup), count(&script)];
                check(
                    found == [1, usize::from(scripted)],
                    &format!("{length}: {found:?}"),
                );
            }
            check(!document.contains(self.unreached), self.unreached);
            if let (Some(raw), false) = (self.raw, development) {
                check(
                    document.len() <= raw,
                    &format!("{} of {raw} B", document.len()),
                );
            }
        }
        failures
    }
}

#[test]
fn seeded_lengths_that_nothing_changes_are_written_out() {
    let plain = Written {
        source: include_str!("plain-lengths.contract"),
        lengths: &["width:300px", "height:200px", "padding-left:8px"],
        unreached: "--exact-inset",
        raw: Some(419),
    };
    let number = Written {
        source: include_str!("child-number.contract"),
        lengths: &["width:12px"],
        raw: Some(310),
        ..plain
    };
    let choice = Written {
        source: include_str!("child-choice.contract"),
        lengths: &["width:60px"],
        unreached: "30px",
        raw: Some(310),
    };
    // The button changes a height, so this page activates.
    let row = Written {
        source: include_str!("loop-choice.contract"),
        lengths: &["width:12px", "width:30px"],
        unreached: "60px",
        raw: None,
    };
    for page in [&plain, &number, &choice, &row] {
        assert_eq!(page.failures(), Vec::<String>::new(), "{}", page.source);
    }
    let seed = |page: &Written, from: &str, to: &str| {
        assert_eq!(page.source.matches(from).count(), 1, "{from}");
        let source = page.source.replace(from, to);
        let failures = Written {
            source: &source,
            ..*page
        }
        .failures();
        assert!(!failures.is_empty(), "{to}");
        failures
    };
    seed(&plain, "\"8px\"", "\"9px\"");
    seed(&number, "box width=size", "box min-width=size");
    let grown = seed(&plain, "authored env(", "authored  env(");
    assert_eq!(grown, ["420 of 419 B, development=false"]);
    // Without the button nothing changes, and release omits the script.
    let button = "      button press=toggle:\n        text \"Toggle\"\n";
    let action = "  action toggle:\n    tall = !tall\n";
    let still = row.source.replace(action, "");
    let still = Written {
        source: &still,
        ..row
    };
    assert_eq!(seed(&still, button, "")[0], "script, development=false");
    // A handler that writes the state binds the length and activates the page.
    let written = r#"  action change:
    size = 20
  view:
    column:
      button press=change:
        text "Change"
      box width=size"#;
    seed(&number, "  view:\n    box width=size", written);
    seed(
        &row,
        "    tall = !tall\n",
        "    tall = !tall\n    size = 20\n",
    );
    seed(
        &row,
        "    tall = !tall\n",
        "    tall = !tall\n    wide = !wide\n",
    );
}

#[test]
fn window_and_screen_keep_their_css_fallbacks() {
    let source = r#"
component App
  view
    column padding-left="var(--exact-bar-inset-start, 3px)" padding-right="var(--exact-bar-inset-end, 5px)"
      height="var(--exact-window-content-safe-area-inset-top, 1px)" width="var(--exact-screen-safe-area-inset-right, 9px)"
"#;
    for development in [false, true] {
        let (dir, result) = publish(source, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let document = html(dir.path());
        for (name, fallback) in [
            ("window-content-safe-area-inset-top", 1),
            ("screen-safe-area-inset-right", 9),
            ("bar-inset-start", 3),
            ("bar-inset-end", 5),
        ] {
            assert!(document.contains(&format!("var(--exact-{name}, {fallback}px)")));
            assert!(!document.contains(&format!("--exact-{name}:")));
        }
    }
}

#[test]
fn responsive_font_sizes_are_css_in_both_publications() {
    let size = "min(1rem, clamp(12px, 3vw, 22px))";
    let source = format!("component App:\n  view:\n    text \"Diary\" font-size=\"{size}\"\n");
    for development in [false, true] {
        let (dir, result) = publish(&source, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let document = html(dir.path());
        assert!(
            document.contains(&format!("font-size:{size};")),
            "{document}"
        );
    }
}

#[test]
fn sheet_stops_publish_from_a_root_mounted_child() {
    let source = SHEET.replace(
        "component Sheet:\n",
        "component Root:\n  view:\n    Sheet()\n\ncomponent Sheet:\n",
    );
    for development in [false, true] {
        let (dir, result) = publish(&source, development);
        assert_eq!(
            result.exit_code, 0,
            "development={development}: {:?}",
            result.findings
        );
        let document = html(dir.path());
        assert!(document.contains("height:400px"), "{document}");
        assert!(document.contains("height:200px"), "{document}");
    }
}

#[test]
fn pixel_viewports_bound_the_cold_row_count() {
    for development in [false, true] {
        for (height, count) in [("64px", 3), ("1e24px", 10)] {
            let document = windowed_list(height, "32", development);
            assert_eq!(
                document.matches(" data-window-item=\"").count(),
                count,
                "{height}, development={development}: cold row count"
            );
        }
    }
}

#[test]
fn pixel_row_heights_set_the_cold_rail_and_window() {
    for development in [false, true] {
        let document = windowed_list("80px", r#""40px""#, development);
        let rail = "data-k=\"window-rail\" style=\"position:relative;overflow-anchor:none;flex:none;height:";
        let (_, style) = document.split_once(rail).expect("cold list rail");
        let height = style.split_once('"').unwrap().0;
        let count = document.matches(" data-window-item=\"").count();
        assert_eq!(
            (height, count),
            ("400px", 3),
            "development={development}: cold rail height and windowed row count"
        );
    }
}

fn windowed_list(port: &str, row: &str, development: bool) -> String {
    let source = format!(
        r#"component Dimensions:
  view:
    column testId="holder":
      list listStyle="none" virtualized=true height="{port}":
        for row in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] key=row:
          box testId="window-row" height={row}
"#
    );
    let (dir, result) = publish(&source, development);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    html(dir.path())
}

pub(super) fn option_lengths() -> impl Iterator<Item = (String, String)> {
    [
        ("arithmetic", "", "1 + 1"),
        ("writable", "", "count + 1"),
        ("derived", "  derive n = count + 1\n", "n"),
        ("interpolated", "  derive n = count + 1\n", "n"),
        ("trapping", "", "range(count)"),
    ]
    .into_iter()
    .flat_map(|(kind, derive, payload)| {
        [0, 1].map(move |selected| {
            let unit = if kind == "interpolated" { "" } else { "px" };
            let fallback = if kind == "trapping" { "90px" } else { "invalidpx" };
            let choice = format!(
                "match some({payload}) {{ case some(value) => count == 1 ? \"60{unit}\" : \"30{unit}\", case none => \"{fallback}\" }}"
            );
            let (declaration, width) = if kind == "trapping" {
                (String::new(), format!("({choice})"))
            } else {
                let width = if kind == "interpolated" {
                    "`${length}px`"
                } else {
                    "length"
                };
                (format!("{derive}  derive length = {choice}\n"), width.into())
            };
            let (refuse, button) = if kind == "trapping" {
                (
                    "  action refuse:\n    count = 0 - 1\n",
                    "      button press=refuse testId=\"refuse\":\n        text \"Refuse\"\n      text `${count}` testId=\"count\"\n",
                )
            } else {
                ("", "")
            };
            (
                format!("option-{kind}-{selected}"),
                format!(
                    r#"component Dimensions:
  state count = {selected}
{declaration}  action toggle:
    count = 1 - count
{refuse}  view:
    column testId="holder":
      button press=toggle testId="toggle":
        text "Toggle"
{button}      box testId="length" width={width}
"#
                ),
            )
        })
    })
}

#[test]
fn svg_pattern_lengths_reach_the_tile_attributes() {
    for (mode, development) in [("release", false), ("development", true)] {
        let (temp, result) = publish(include_str!("pattern.contract"), development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let page = fs::read_to_string(temp.path().join("site/index.html")).unwrap();
        let pattern = page
            .split_once("<pattern ")
            .unwrap()
            .1
            .split('>')
            .next()
            .unwrap();
        assert!(
            pattern.contains("width=\"18") && pattern.contains("height=\"18"),
            "{pattern}"
        );
        if let Some(out) = std::env::var_os("EXACT_DIMENSION_SHEET") {
            fs::write(Path::new(&out).join(format!("pattern-{mode}.html")), page).unwrap();
        }
    }
}

#[test]
fn inline_insets_follow_direction_and_keep_unsupported_window_fallbacks() {
    let source = r#"
component App
  view
    column direction="rtl" padding-top="var(--exact-safe-area-inset-start, 4px)" padding-bottom="var(--exact-layout-margins-inset-end, 5px)"
      column direction="ltr" height="var(--exact-window-content-safe-area-inset-end, 11px)" width="var(--exact-screen-safe-area-inset-start, 12px)"
"#;
    for development in [false, true] {
        let (dir, result) = publish(source, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let page = html(dir.path());
        for term in [
            "--exact-safe-area-inset-start:calc(",
            "--exact-layout-margins-inset-end:calc(",
            "--exact-inline-rtl:1",
            "--exact-inline-rtl:0",
            "var(--exact-window-content-safe-area-inset-end, 11px)",
            "var(--exact-screen-safe-area-inset-start, 12px)",
        ] {
            assert!(page.contains(term), "{term}");
        }
        for term in [
            "--exact-readable-content-inset-end:",
            "--exact-window-content-safe-area-inset-end:",
            "--exact-screen-safe-area-inset-start:",
        ] {
            assert!(!page.contains(term), "{term}");
        }
    }
}
