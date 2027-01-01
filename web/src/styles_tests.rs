//! The style table against the browser. Cases are generated from the table:
//! every printed row, at each representative value of its printer, authored in
//! a Contract fixture and lowered by the real build. The hourly comparison
//! (`web/tests/styles-browser.test.mjs`) sets each generated element beside a
//! literal reference rule in Chrome and compares the declared styles, tested
//! property, boxes and paint. This blocking slice holds the build's output to
//! the verdicts in `web/tests/styles-chrome.json`.

use super::styles::{disposition, Disposition, Printer, STYLES};
use exact_kernel_style::StyleId;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

/// One row at one value: the authored attribute and the literal CSS it means.
pub(crate) struct Case {
    pub style: StyleId,
    pub css: &'static str,
    pub authored: String,
    pub reference: String,
}

impl Case {
    pub fn key(&self) -> String {
        format!(
            "{}={}",
            self.style.name(),
            if self.authored.is_empty() {
                "<absent>"
            } else {
                &self.authored
            }
        )
    }
    /// Declarations both elements carry, so the row under test is observable.
    fn base(&self) -> Vec<(String, String)> {
        let mut base = vec![];
        if matches!(
            self.style,
            StyleId::X | StyleId::Y | StyleId::Rx | StyleId::Ry
        ) {
            return vec![
                ("width".into(), "50".into()),
                ("height".into(), "40".into()),
            ];
        }
        if (97..=140).contains(&(self.style as u16)) {
            return base;
        }
        if self.css != "display"
            && !self.css.starts_with("column-")
            && !matches!(self.style, StyleId::TextBoxTrim | StyleId::WritingMode)
        {
            base.push(("display".into(), "\"flex\"".into()));
        }
        if self.css != "position" {
            base.push(("position".into(), "\"relative\"".into()));
        }
        if let Some(side) = self
            .css
            .strip_prefix("border-")
            .and_then(|s| s.strip_suffix("-width"))
        {
            base.push((format!("border-{side}-style"), "\"solid\"".into()));
        }
        base
    }
}

fn quoted(values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|v| (format!("\"{v}\""), v.to_string()))
        .collect()
}

/// The representative values of a printer, as `(authored, reference CSS)`.
pub(crate) fn values(id: StyleId, printer: Printer) -> Vec<(String, String)> {
    let pairs = |p: &[(&str, &str)]| {
        p.iter()
            .map(|(a, r)| (a.to_string(), r.to_string()))
            .collect()
    };
    use StyleId::*;
    let maximum = matches!(id, MaxWidth | MaxHeight);
    match id {
        FontSmoothing => return quoted(&["auto", "antialiased"]),
        Fill | Stroke | StopColor | FloodColor | LightingColor => {
            return quoted(&["red", "#008000", "currentcolor", "none"])
        }
        PositionArea => return quoted(&["bottom span-right", "top span-all"]),
        PositionTryFallbacks => return quoted(&["flip-block", "flip-inline, flip-block"]),
        Animation => return quoted(&["none", "probe 1s linear paused"]),
        ClipPath => {
            return quoted(&[
                "none",
                "inset(50%)",
                "inset(2px 5% round 3px)",
                "ellipse(45% 30% at 50% 50%)",
                "circle(8px)",
                "circle(8px at center)",
                "polygon(0 0, 100% 0, 0 100%)",
                "path('M0 0 L10 0 L10 10 Z')",
            ])
        }
        Filter => return quoted(&["none", "blur(2px)", "contrast(1.5) saturate(0.5)"]),
        Scale => {
            return pairs(&[
                ("0", "0"),
                ("1", "1"),
                ("2.5", "2.5"),
                ("700", "700"),
                ("\"1 0.5\"", "1 0.5"),
                ("\"50% 2\"", "50% 2"),
            ])
        }
        Rotate => return quoted(&["none", "0deg", "45deg", "x 30deg", "1 2 3 20deg"]),
        BackdropFilter => return quoted(&["none", "blur(4px)", "saturate(1.5) blur(2px)"]),
        BackgroundImage | MaskImage => return pairs(&[
            (
                "\"linear-gradient(to right, white, black)\"",
                "linear-gradient(90deg, white 0%, black 100%)",
            ),
            (
                "\"radial-gradient(circle, white 1px, transparent 1px)\"",
                "radial-gradient(circle farthest-corner at 50% 50%, white 1px, transparent 1px)",
            ),
            (
                "\"repeating-linear-gradient(90deg, black 0px, transparent 18px)\"",
                "repeating-linear-gradient(90deg, black 0px, transparent 18px)",
            ),
        ]),
        AnimationTimeline => {
            return quoted(&["auto", "--feed", "scroll()", "scroll(root x)", "view()"])
        }
        AnimationRange => {
            return quoted(&["normal", "10% 50%", "10px 200px", "entry 10% exit 80%"])
        }
        TimelineScope => return quoted(&["none", "all", "--feed", "--a, --b"]),
        ScrollTimelineName | ViewTimelineName => return quoted(&["none", "--feed"]),
        ViewTimelineInset => return quoted(&["auto", "10px", "10% auto", "auto 20px"]),
        TextShadow => {
            return quoted(&[
                "none",
                "1px 2px 3px #555555",
                "0px 0px 4px red",
                "-1px 2px",
                "1px 2px 3px light-dark(#555555, #aaaaaa)",
            ])
        }
        FontVariationSettings => {
            return pairs(&[
                ("\"normal\"", "normal"),
                (r#""'wght' 500""#, r#""wght" 500"#),
                (r#""'a\"bc' 25""#, r#"'a"bc' 25"#),
                (r#""'wdth' 80, 'wght' 300""#, r#""wdth" 80, "wght" 300"#),
            ])
        }
        FontFeatureSettings => {
            return pairs(&[
                ("\"normal\"", "normal"),
                (r#""'liga' 0""#, r#""liga" 0"#),
                (r#""'tnum', 'smcp'""#, r#""tnum", "smcp""#),
            ])
        }
        BoxShadow => {
            return quoted(&[
                "none",
                "0px 2px 4px #555555",
                "-1px 3px 0px 2px light-dark(#555555, #aaaaaa)",
            ])
        }
        StrokeDasharray => return quoted(&["none", "2 4", "3 1 2"]),
        PaintOrder => return quoted(&["normal", "stroke fill", "markers stroke fill"]),
        MarkerStart | MarkerMid | MarkerEnd | SvgMask => return quoted(&["none", "url(#target)"]),
        AspectRatio => return quoted(&["auto", "2 / 1", "3 / 2"]),
        GridTemplateColumns | GridTemplateRows => {
            return quoted(&["none", "40px 1fr", "repeat(2, 30px)"])
        }
        GridColumn | GridRow => return quoted(&["auto", "1 / 3", "span 2"]),
        Transition => {
            return quoted(&[
                "none",
                "height 120ms ease",
                "opacity 80ms linear 40ms, height 120ms ease",
            ])
        }
        Transform => return quoted(&["none", "translate(10px, 5px)", "scale(2)"]),
        TransformOrigin | PerspectiveOrigin => return quoted(&["0px 0px", "50% 50%", "10px 20px"]),
        TextBoxEdge => return quoted(&["cap alphabetic", "ex alphabetic", "text"]),
        Opacity | FillOpacity | StrokeOpacity | StopOpacity | FloodOpacity => {
            return pairs(&[("0.25", "0.25"), ("0.75", "0.75"), ("1", "1")])
        }
        ColumnCount => return pairs(&[("\"auto\"", "auto"), ("2", "2"), ("3", "3")]),
        Widows | Orphans => return pairs(&[("2", "2"), ("3", "3")]),
        StrokeMiterlimit => return pairs(&[("0", "1"), ("1", "1"), ("4", "4")]),
        Perspective => return pairs(&[("0", "none"), ("100", "100px"), ("300", "300px")]),
        FontStretch => return pairs(&[("\"75%\"", "75%"), ("\"125%\"", "125%")]),
        Fit => return quoted(&["none", "shrink 90%", "shrink 62.5%"]),
        ContentVisibility => return quoted(&["visible", "auto"]),
        ContainIntrinsicHeight => return quoted(&["none", "auto 36px", "auto 36.5px"]),
        _ => {}
    }
    match printer {
        Printer::Keyword | Printer::Bits => quoted(id.enum_names()),
        Printer::Clamp => pairs(&[("0", "none"), ("2", "2"), ("3", "3")]),
        Printer::Percent => unreachable!(),
        Printer::Color if id == StyleId::AccentColor => {
            quoted(&["#ff0000", "rgb(0 128 0 / 50%)", "auto"])
        }
        Printer::Color => quoted(&[
            "#ff0000",
            "rgb(0 128 0 / 50%)",
            "light-dark(#fff4d6, #40351c)",
            "transparent",
            "currentcolor",
        ]),
        Printer::Number => pairs(&[("0", "0"), ("1", "1"), ("2.5", "2.5"), ("700", "700")]),
        Printer::Px => pairs(&[
            ("0", "0px"),
            ("3", "3px"),
            ("1.5", "1.5px"),
            ("\"1rem\"", "1rem"),
            ("\"2em\"", "2em"),
        ]),
        Printer::Length => pairs(&[
            ("12", "12px"),
            ("\"50%\"", "50%"),
            ("\"auto\"", if maximum { "none" } else { "auto" }),
            ("\"1.5rem\"", "1.5rem"),
            ("\"10vw\"", "10vw"),
        ]),
        Printer::LineHeight => pairs(&[
            ("1.5", "1.5"),
            ("\"20px\"", "20px"),
            ("\"normal\"", "normal"),
        ]),
        Printer::Text => quoted(&["squircle", "bevel round", "superellipse(3)"]),
        Printer::FontStack => quoted(&["Georgia, serif", "monospace", "system-ui"]),
    }
}

/// The rows that a constant page can show. A drag timeline needs a gesture and its script, so
/// `web/tests/drag-timeline-browser.test.mjs` compares it.
fn compared() -> impl Iterator<Item = &'static (StyleId, &'static str, Printer)> {
    STYLES
        .iter()
        .filter(|(id, ..)| *id != StyleId::DragTimeline)
}

pub(crate) fn cases() -> Vec<Case> {
    compared()
        .flat_map(|&(style, css, printer)| {
            values(style, printer)
                .into_iter()
                .chain(std::iter::once((String::new(), String::new())))
                .map(move |(authored, reference)| Case {
                    style,
                    css,
                    authored,
                    reference,
                })
        })
        .collect()
}

/// What the build did with one case.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    /// The case element's emitted `style` attribute.
    Generated(String),
    /// The web refused it, with the refusal.
    Refused(String),
    /// The compiler refused the authored value: not a question for the web.
    Unauthorable(String),
}

/// Every case through one build of one fixture; a refused case is set aside
/// and the rest built again, so one run reports every refusal.
pub(crate) fn lower(cases: &[Case]) -> (Vec<Outcome>, String) {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path();
    let hello = repository().join("apps/hello/app.json");
    std::fs::copy(hello, temp.join("app.json")).unwrap();
    let mut outcomes: Vec<Option<Outcome>> = cases.iter().map(|_| None).collect();
    let page = loop {
        let mut source = String::from(
            "keyframes probe:\n  to opacity=1\ncomponent Styles\n  view\n    column\n",
        );
        let mut lines = BTreeMap::new();
        for (index, case) in cases
            .iter()
            .enumerate()
            .filter(|(i, _)| outcomes[*i].is_none())
        {
            lines.insert(source.lines().count() + 1, index);
            let base: String = case
                .base()
                .iter()
                .map(|(n, v)| format!(" {n}={v}"))
                .collect();
            let name = match case.style {
                StyleId::LineClamp => "line-clamp",
                StyleId::TintColor => "-exact-tint-color",
                StyleId::PressHaptic => "-exact-press-haptic",
                _ => case.css,
            };
            let attr = if case.authored.is_empty() {
                String::new()
            } else {
                format!("{name}={}", case.authored)
            };
            if (97..=140).contains(&(case.style as u16))
                && !matches!(
                    case.style,
                    StyleId::Animation
                        | StyleId::PointerEvents
                        | StyleId::Visibility
                        | StyleId::TextTransform
                )
            {
                let tag = match case.style {
                    StyleId::X | StyleId::Y | StyleId::Rx | StyleId::Ry => {
                        "rect width=50 height=40"
                    }
                    StyleId::StopColor | StyleId::StopOpacity => "stop",
                    StyleId::TextAnchor | StyleId::DominantBaseline => "text \"Ag gA\"",
                    StyleId::MaskType => "mask",
                    StyleId::StrokeLinecap
                    | StyleId::StrokeLinejoin
                    | StyleId::StrokeMiterlimit
                    | StyleId::FillRule
                    | StyleId::ClipRule
                    | StyleId::PaintOrder
                    | StyleId::MarkerStart
                    | StyleId::MarkerMid
                    | StyleId::MarkerEnd => "path d=\"M20 70L60 10L100 70M30 60L60 30L90 60Z\"",
                    _ => "circle",
                };
                if matches!(case.style, StyleId::StopColor | StyleId::StopOpacity) {
                    source.push_str(&format!("      svg width=200 height=120\n        defs\n          linearGradient\n            {tag} {attr} testId=\"c{index}\"\n"));
                } else {
                    source.push_str(&format!("      svg width=200 height=120\n        {tag} {attr} testId=\"c{index}\"\n"));
                }
            } else {
                let tag = match case.style {
                    StyleId::FieldSizing | StyleId::CaretColor => "input aria-label=\"Field\"",
                    StyleId::Zoom => "iframe",
                    StyleId::PositionArea | StyleId::PositionTryFallbacks => {
                        "view popover=\"auto\""
                    }
                    StyleId::VerticalAlign | StyleId::BaselineShift => {
                        "image \"/image.svg\" alt=\"\""
                    }
                    StyleId::BorderSpacing => "table",
                    StyleId::TextBoxTrim | StyleId::WritingMode => "text \"Ag gA\"",
                    _ => "view",
                };
                source.push_str(&format!("      {tag}{base} {attr} testId=\"c{index}\"\n"));
                if tag == "view" {
                    // A text that wraps takes its size from a script. This page has only styles.
                    let line = if case.style == StyleId::Fit {
                        " white-space=\"nowrap\""
                    } else {
                        ""
                    };
                    source.push_str(&format!(
                        "        text \"Ag gA\"{line}\n        view width=10 height=10\n"
                    ));
                }
            }
        }
        std::fs::write(temp.join("app.contract"), &source).unwrap();
        let out = temp.join("site");
        let _ = std::fs::remove_dir_all(&out);
        if let Err(errors) = contract::compile_path_all(&temp.join("app.contract"), true) {
            for error in errors {
                let index = *lines
                    .range(..=error.span.line as usize)
                    .next_back()
                    .expect("a case owns the compiler error")
                    .1;
                outcomes[index] = Some(Outcome::Unauthorable(error.message));
            }
            continue;
        }
        let result = crate::build(&crate::tests::options(temp, &out));
        if result.exit_code == 0 {
            break std::fs::read_to_string(out.join("index.html")).unwrap();
        }
        for finding in &result.findings {
            let line = finding.range.as_ref().map(|r| r.line);
            let index = line
                .and_then(|line| lines.range(..=line).next_back())
                .map(|(_, i)| *i);
            let index =
                index.unwrap_or_else(|| panic!("a refusal outside every case: {finding:?}"));
            outcomes[index] = Some(if finding.id == "web.static-required" {
                Outcome::Refused(finding.message.clone())
            } else {
                Outcome::Unauthorable(finding.message.clone())
            });
        }
    };
    let outcomes = outcomes
        .into_iter()
        .enumerate()
        .map(|(index, outcome)| {
            outcome.unwrap_or_else(|| Outcome::Generated(style_of(&page, index)))
        })
        .collect();
    (outcomes, page)
}

fn style_of(page: &str, index: usize) -> String {
    let at = page
        .find(&format!("data-testid=\"c{index}\""))
        .expect("each case is emitted");
    let tag = &page[page[..at].rfind('<').unwrap()..at + page[at..].find('>').unwrap()];
    let attr = |name| {
        tag.split_once(name)
            .and_then(|(_, rest)| rest.split('"').next())
    };
    let mut css = String::new();
    if let Some(classes) = attr(" class=\"") {
        for class in classes.split_whitespace() {
            let rule = format!(".{class}{{");
            if let Some((_, body)) = page.split_once(&rule) {
                css.push_str(body.split_once('}').unwrap().0);
                if !css.ends_with(';') {
                    css.push(';');
                }
            }
        }
    }
    css.push_str(attr(" style=\"").unwrap_or(""));
    css.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The repository root; the census compiles this module from its own crate.
fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("apps/hello/app.json").is_file())
        .unwrap()
}

fn recorded() -> Value {
    let path = repository().join("web/tests/styles-chrome.json");
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(json!({"cases": {}}))
}

/// Why `outcome` does not hold to the browser's recorded verdict for `key`.
fn verdict(key: &str, outcome: &Outcome, recorded: &Value) -> Option<String> {
    let entry = &recorded["cases"][key];
    match outcome {
        Outcome::Unauthorable(_) => None,
        Outcome::Refused(why) => Some(format!("{key}: refused: {why}")),
        Outcome::Generated(css) if entry.is_null() => {
            Some(format!("{key}: `{css}` has no browser verdict"))
        }
        Outcome::Generated(css) if entry["generated"] != css.as_str() => Some(format!(
            "{key}: `{css}` is not the `{}` the browser compared",
            entry["generated"].as_str().unwrap_or("")
        )),
        Outcome::Generated(_) if entry["same"] != true => {
            Some(format!("{key}: the browser found {}", entry["differs"]))
        }
        Outcome::Generated(_) => None,
    }
}

#[test]
#[ignore = "hourly: every printed row holds to the browsers recorded verdict"]
fn every_printed_row_holds_to_the_browsers_recorded_verdict() {
    let cases = cases();
    let (outcomes, _) = lower(&cases);
    let recorded = recorded();
    let mut failures: Vec<_> = cases
        .iter()
        .zip(&outcomes)
        .filter_map(|(c, o)| verdict(&c.key(), o, &recorded))
        .collect();
    for &(id, _, _) in compared() {
        let accepted = cases
            .iter()
            .zip(&outcomes)
            .filter(|(c, o)| {
                c.style == id && !c.authored.is_empty() && matches!(o, Outcome::Generated(_))
            })
            .count();
        if accepted < 2 {
            failures.push(format!(
                "{}: {accepted} accepted values, expected at least two",
                id.name()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn four_edge_shorthands_keep_css_wide_keywords_separate_from_lengths() {
    let normalize = |body| crate::css_sheet::normalize_css("", body, &Default::default());
    let margins = "margin-top:revert-layer;margin-right:8px;margin-bottom:8px;margin-left:8px;";
    for edges in [
        margins,
        "padding-top:unset;padding-right:8px;padding-bottom:8px;padding-left:8px;",
        "border-top-left-radius:initial;border-top-right-radius:8px;\
         border-bottom-right-radius:8px;border-bottom-left-radius:8px;",
    ] {
        let mixed = normalize(edges);
        for edge in edges.split_inclusive(';') {
            assert!(mixed.contains(edge), "{edge} missing from {mixed}");
        }
    }
    assert_eq!(
        normalize(&margins.replace("8px", "revert-layer")),
        "margin:revert-layer;"
    );
}

#[test]
fn safari_selection_and_callout_choices_reach_the_page() {
    let page = |style: &str| {
        let source = format!(
            "component App\n  state on = false\n  action flip\n    on = !on\n  view\n    column{style}\n      text \"Hold\"\n      button \"Flip\" press=flip\n"
        );
        let (_fixture, request) = crate::regressions_tests::fixture(&source);
        let result = crate::build(&request);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        std::fs::read_to_string(request.out.join("index.html")).unwrap()
    };
    let constant = page(" user-select=\"none\"");
    assert!(constant.contains("user-select:none;-webkit-user-select:none"));
    let bound = page(" user-select=(on ? \"text\" : \"none\")");
    for choice in ["none", "text"] {
        assert!(
            bound.contains(&format!("-webkit-user-select:{choice}")),
            "{choice}: {bound}"
        );
    }
    let callout = page(r#" -webkit-touch-callout=(on ? "none" : "default")"#);
    for choice in ["none", "default"] {
        assert!(callout.contains(&format!("-webkit-touch-callout:{choice}")));
    }
    let plain = page("");
    assert!(!plain.contains("user-select"));
    assert!(!plain.contains("touch-callout"));
}

#[test]
fn every_row_the_web_does_not_print_says_why() {
    let silent: Vec<_> = StyleId::ALL.iter().filter(|id| matches!(disposition(**id), Disposition::Behaviour(w) | Disposition::NotYet(w) if w.trim().is_empty())).map(|id| id.name()).collect();
    assert!(silent.is_empty(), "not printed, and no reason: {silent:?}");
}

/// The retained seeds: each mutates a printed declaration as a wrong table row would,
/// and the recorded verdict refuses it. The browser comparison runs the same seeds.
pub(crate) const SEEDS: &[(&str, &str, &str, &str)] = &[
    (
        "vertical text runs horizontally",
        r#"writing_mode="vertical-rl""#,
        "writing-mode:vertical-rl",
        "writing-mode:horizontal-tb",
    ),
    (
        "lost percentage clip",
        "clip_path=\"inset(50%)\"",
        "clip-path:inset(50% 50% 50% 50% round 0px)",
        "clip-path:none",
    ),
    (
        "a paused animation runs",
        "animation=\"probe 1s linear paused\"",
        "paused probe",
        "running probe",
    ),
    (
        "the animation loses its scroll timeline",
        r#"animation_timeline="--feed""#,
        "animation-timeline:--feed;",
        "animation-timeline:auto;",
    ),
    (
        "the view timeline swaps its start and end insets",
        r#"view_timeline_inset="10% auto""#,
        "view-timeline-inset:10% auto;",
        "view-timeline-inset:auto 10%;",
    ),
    (
        "lost rotation axis",
        "rotate=\"x 30deg\"",
        "rotate:x 30deg",
        "rotate:30deg",
    ),
    (
        "none creates a stacking context",
        "rotate=\"none\"",
        "rotate:unset;",
        "rotate:0deg;",
    ),
    (
        "lost text shadow",
        r#"text_shadow="1px 2px 3px #555555""#,
        "1px 2px 3px #555555ff",
        "none",
    ),
    (
        "wrong variation axis",
        r#"font_variation_settings="'wght' 500""#,
        "wght",
        "wdth",
    ),
    (
        "enabled ligatures",
        r#"font_feature_settings="'liga' 0""#,
        r#""liga" 0"#,
        r#""liga" 1"#,
    ),
    (
        "lost foreground blur",
        "filter=\"blur(2px)\"",
        "blur(2px)",
        "blur(0px)",
    ),
    (
        "lost hard gradient edge",
        "background_image=\"radial-gradient(circle, white 1px, transparent 1px)\"",
        "#00000000 1px",
        "#00000000 8px",
    ),
    ("cx and cy swapped", "cx=12", "cx:12px;", "cy:12px;"),
    (
        "clamp without its box display",
        "line_clamp=2",
        "display:-webkit-box;",
        "",
    ),
    (
        "kernel keyword spelling",
        "text_box_edge=\"cap alphabetic\"",
        "text-box-edge:cap alphabetic",
        "text-box-edge:cap-alphabetic",
    ),
    (
        "a wrong CSS name",
        "background_color=\"#ff0000\"",
        "background-color:",
        "background-colour:",
    ),
    (
        "a dropped unit",
        "border_width_top=1.5",
        "border-top-width:1.5px",
        "border-top-width:1.5",
    ),
    (
        "two corners swapped",
        "border_radius_top_left=12",
        "border-top-left-radius:",
        "border-top-right-radius:",
    ),
    (
        "a keyword for the wrong property",
        "justify_content=\"center\"",
        "justify-content:center",
        "align-items:center",
    ),
];

#[test]
fn seeded_style_mutations_are_refused_by_the_recorded_verdict() {
    let recorded = recorded();
    for (seed, key, from, to) in SEEDS {
        let css = recorded["cases"][key]["generated"]
            .as_str()
            .unwrap_or_else(|| panic!("{seed}: {key} is recorded"));
        assert_eq!(
            css.matches(from).count(),
            1,
            "{seed}: exactly one anchor in `{css}`"
        );
        assert!(
            verdict(key, &Outcome::Generated(css.into()), &recorded).is_none(),
            "{seed}: unmutated passes"
        );
        let mutated = Outcome::Generated(seed_css(css, from, to).unwrap());
        assert!(
            verdict(key, &mutated, &recorded).is_some(),
            "{seed}: refused"
        );
    }
}

/// Writes the cases, their outcomes, the seeds and the emitted page for the
/// browser comparison to `$EXACT_STYLES_CASES`.
#[test]
#[ignore = "run by web/tests/styles-browser.test.mjs"]
fn styles_cases_for_the_browser() {
    let cases = cases();
    let (outcomes, page) = lower(&cases);
    let rows: Vec<_> = cases.iter().zip(&outcomes).enumerate().map(|(index, (case, outcome))| {
        let (generated, refused, unauthorable) = match outcome {
            Outcome::Generated(css) => (Some(css.as_str()), None, None),
            Outcome::Refused(why) => (None, Some(why.as_str()), None),
            Outcome::Unauthorable(why) => (None, None, Some(why.as_str())),
        };
        let base: String = case.base().iter().map(|(n, v)| format!("{n}:{};", if n == "width" || n == "height" { format!("{}px", v) } else { v.trim_matches('"').to_string() })).collect();
        let reference = if case.style == StyleId::LineClamp && !case.reference.is_empty() && case.reference != "none" {
            format!("{base}display:-webkit-box;-webkit-box-orient:vertical;overflow:hidden;-webkit-line-clamp:{};", case.reference)
        } else if case.reference.is_empty() { base.clone() } else { format!("{base}{}:{};", case.css, case.reference) };
        json!({"expected": case.reference, "absent": case.authored.is_empty(), "css": case.css, "base": base, "inherited": schema_inherits(case.style), "key": case.key(), "testid": format!("c{index}"), "style": case.style.name(), "reference": reference, "generated": generated, "refused": refused, "unauthorable": unauthorable})
    }).collect();
    let unprinted: Vec<_> = StyleId::ALL
        .iter()
        .filter_map(|id| match disposition(*id) {
            Disposition::Behaviour(why) => Some(json!({"style": id.name(), "behaviour": why})),
            Disposition::NotYet(why) => Some(json!({"style": id.name(), "not_yet": why})),
            Disposition::Attribute => Some(json!({"style": id.name(), "behaviour": "an attribute that a script of the page reads"})),
            Disposition::RemovalOrLayout | Disposition::AnimationStart => Some(json!({"style": id.name(), "behaviour": "checked outside the CSS printer"})),
            Disposition::MergedInto(owner) => Some(json!({"style": id.name(), "behaviour": format!("printed with {}", super::styles::css_name(owner))})),
            Disposition::Print(..) => None,
        })
        .collect();
    let seeds: Vec<_> = SEEDS
        .iter()
        .map(|(seed, key, from, to)| json!({"seed": seed, "key": key, "from": from, "to": to}))
        .collect();
    let path =
        std::env::var("EXACT_STYLES_CASES").expect("EXACT_STYLES_CASES names the output file");
    let out = json!({"cases": rows, "unprinted": unprinted, "seeds": seeds, "page": page});
    std::fs::write(path, serde_json::to_vec(&out).unwrap()).unwrap();
}

#[test]
fn census_style_rows_have_printers() {
    use StyleId::*;
    for id in [
        Cx,
        Cy,
        R,
        Fill,
        Stroke,
        StrokeWidth,
        StrokeLinecap,
        StrokeLinejoin,
        AspectRatio,
        TextDecorationLine,
        LineClamp,
        GridTemplateColumns,
        Opacity,
        PointerEvents,
        ScrollSnapAlign,
        ScrollSnapType,
        TextOverflow,
    ] {
        assert!(
            matches!(disposition(id), Disposition::Print(_)),
            "{} needs its browser-qualified printer",
            id.name()
        );
    }
}

fn schema_inherits(id: StyleId) -> bool {
    exact_kernel_style::StyleMask::INHERITED.has(id)
}

fn seed_css(css: &str, from: &str, to: &str) -> Result<String, &'static str> {
    if css.matches(from).count() != 1 {
        return Err("a seed requires exactly one anchor");
    }
    Ok(css.replacen(from, to, 1))
}

#[test]
fn style_seed_anchors_refuse_missing_and_duplicate_matches() {
    assert!(seed_css("", "cx:", "cy:").is_err());
    assert!(seed_css("cx:1px;cx:2px;", "cx:", "cy:").is_err());
    assert_eq!(seed_css("cx:1px;", "cx:", "cy:").unwrap(), "cy:1px;");
}

#[test]
#[ignore = "manual app census measurement"]
fn constant_style_census() {
    fn discover(dir: &Path, paths: &mut Vec<std::path::PathBuf>) {
        if dir.join("app.contract").is_file() {
            paths.push(dir.into());
        }
        let mut children: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_dir() && p.file_name().unwrap() != "target")
            .collect();
        children.sort();
        for child in children {
            discover(&child, paths);
        }
    }
    let mut paths = vec![];
    for name in ["hello", "notes", "caltrain", "forma-starter", "duo-lab"] {
        paths.push(repository().join(format!("apps/{name}")));
    }
    discover(&repository().join("apps/web-fixture"), &mut paths);
    assert!(paths.len() >= 17, "the census covers the workload floor");
    println!("census entries: {}", paths.len());
    let mut counts = BTreeMap::<String, usize>::new();
    let mut unknown = vec![];
    for app in paths {
        let (plan, _) = match contract::compile_path_all(&app.join("app.contract"), true) {
            Ok(compiled) => compiled,
            Err(errors) => {
                unknown.push((
                    app.strip_prefix(repository()).unwrap().to_path_buf(),
                    errors.len(),
                ));
                continue;
            }
        };
        for node in plan.nodes.iter() {
            for binding in node.bindings.iter().map(|b| plan.binding(b)) {
                if binding.kind != exact_plan::BindingKind::Style {
                    continue;
                }
                let id = StyleId::ALL
                    .iter()
                    .copied()
                    .find(|s| *s as u16 == binding.id)
                    .unwrap();
                if !matches!(disposition(id), Disposition::Print(_)) {
                    *counts.entry(id.name().into()).or_default() += 1;
                }
            }
        }
    }
    println!("compiler-blocked entries: {unknown:?}");
    println!(
        "style memberships: {counts:?}; total {}",
        counts.values().sum::<usize>()
    );
}

#[test]
fn guide_examples_publish_logical_insets_and_a_script_free_grid() {
    use std::fs;
    let guide = include_str!("../../contract/reference/docs/recipes/corner-overlay.md");
    let mut blocks = guide.split("```contract\n").skip(1);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let app = tempfile::tempdir().unwrap();
    fs::create_dir(app.path().join("assets")).unwrap();
    fs::copy(
        root.join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    fs::copy(
        root.join("apps/apple-images/assets/sample.png"),
        app.path().join("assets/profile.png"),
    )
    .unwrap();
    let mut publish = |name: &str| {
        let source = blocks.next().unwrap().split_once("```").unwrap().0;
        fs::write(app.path().join("app.contract"), source).unwrap();
        let out = app.path().join(name);
        let result = crate::build(&crate::tests::options(app.path(), &out));
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        fs::read_to_string(out.join("index.html")).unwrap()
    };

    let overlay = publish("corner");
    let first_paint = overlay.rsplit_once("<script").unwrap().0;
    let (_, actions) = first_paint
        .split_once("aria-label=\"Open profile\"")
        .unwrap();
    let badge = actions.split_once("aria-label=\"Open updates\"").unwrap().1;
    let badge = badge.split_once('>').unwrap().0;
    for declaration in ["position:absolute;", "top:0px;", "inset-inline-end:8px;"] {
        assert!(badge.contains(declaration), "{badge}");
    }

    let grid = publish("grid");
    assert!(!grid.contains("<script"));
    assert!(grid.contains("display:grid;"));
    assert_eq!(grid.matches("grid-row:1;").count(), 2);
    assert_eq!(grid.matches("grid-column:1;").count(), 2);
    assert!(blocks.next().is_none());
}

mod responsive {
    #[track_caller]
    fn release(source: &str, design: Option<&str>) -> String {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        if let Some(design) = design {
            std::fs::write(request.app.join("app.forma"), design).unwrap();
        }
        let mut site = crate::prepare(&request).unwrap();
        String::from_utf8(site.files.remove("index.html").unwrap()).unwrap()
    }

    #[test]
    fn a_page_whose_mode_can_change_compares_its_first_rows() {
        let design = "forma pins\naxes\n  density = compact | roomy\ntheme\n  \
            space = 4px\n    when density=roomy: 8px\n";
        let rows: String = (0..100).map(|i| format!("      text \"{i}\"\n")).collect();
        let pin = r#"-exact-mode=(on ? "density=roomy" : "density=compact")"#;
        for (press, pin, trusts) in [
            ("on = !on", r#"-exact-mode="density=roomy""#, true),
            (r#"setMode("density", "roomy")"#, "", false),
            ("on = !on", pin, false),
        ] {
            let source = format!(
                r#"component App:
  state on = false
  state count = 0
  action flip:
    {press}
  action add:
    count = count + 1
  view:
    column {pin}:
      button "Flip" press=flip
      button "Add" press=add
      text `${{count}}`
      if on:
        text "On"
      column gap="space":
        text "Inside"
{rows}"#
            );
            let html = release(&source, Some(design));
            assert_eq!(html.contains("coldPatch"), trusts, "{press} {pin}");
        }
    }

    #[test]
    fn authored_media_blocks_drop_the_resize_subscription() {
        let source = r#"
style Card:
  display="none"
  @media (min-width: 768px):
    display="grid"
  @media (min-width: 1024px):
    display="flex"
component App:
  view:
    column:
      box(class=Card):
        text "Responsive"
      text("Hello", opacity=1):
        @media (max-width: 767px):
          opacity=0.5
"#;
        let html = release(source, None);
        assert!(html.contains("@media (width <= 767px)"), "{html}");
        assert!(html.contains("display:grid!important"));
        assert!(html.contains("display:flex!important"));
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn media_scheme_resolves_the_accent_on_the_same_element() {
        let html = release(
            r#"type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    box color-scheme=(viewport.width >= 768 ? "dark" : "light")
"#,
            Some("forma plain\ntheme\n  AccentColor = light-dark(#654321, #cba987)\n"),
        );
        assert!(html.contains(crate::tint::AGAIN));
        assert!(html.contains("color-scheme:dark"));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn an_inherited_design_colour_is_read_again_in_another_mode_or_scheme() {
        let design = "forma ink\naxes\n  density = compact | roomy\ntheme\n  \
            ink = light-dark(#112233, #aabbcc)\n    when density=roomy: light-dark(#334455, #ccddee)\n";
        let text = |color: &str, boundary: &str| {
            let source = format!(
                "component App:\n  view:\n    column {color}:\n      \
                 column {boundary}:\n        text \"Ink\"\n"
            );
            let html = release(&source, Some(design));
            let (above, _) = html.rsplit_once("Ink<").unwrap();
            let boundary = above.rsplit("<div").nth(1).unwrap();
            boundary
                .split_once("color:")
                .map(|(_, css)| css.split(';').next().unwrap().to_owned())
        };
        let ink = r#"color="ink""#;
        let dark = r#"padding=4 color-scheme="dark""#;
        let roomy = r#"-exact-mode="density=roomy""#;
        let pair = |light, dark| Some(format!("light-dark(#{light}ff, #{dark}ff)"));
        assert_eq!(text(ink, dark), pair("112233", "aabbcc"));
        assert_eq!(text(ink, roomy), pair("334455", "ccddee"));
        // Without a design colour above it, a boundary sets no colour.
        for color in [r##"color="#445566""##, "padding=1"] {
            assert_eq!(text(color, dark), None);
            assert_eq!(text(color, roomy), None);
        }
    }

    #[test]
    fn only_the_route_with_paired_media_colors_selects_both_schemes() {
        let source = r#"routes nav:
  home "/" render=build
  ink "/ink" render=build
type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    column:
      if top(nav).name == "ink":
        text "Ink" color=(viewport.width >= 768 ? "light-dark(#f00, #0f0)" : "blue")
      else:
        text "Home"
"#;
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let scheme = "html{color-scheme:light dark}";
        let ink = std::str::from_utf8(&site.files["ink/index.html"]).unwrap();
        assert!(ink.contains(scheme) && ink.contains("color:light-dark("));
        assert!(!ink.contains("<script"));
        let home = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(!home.contains(scheme));
        assert!(!home.contains("data-exact-size"));
    }

    #[test]
    fn root_media_preserves_the_canvas_only_when_every_layout_covers_it() {
        let source = r##"type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    column background-color="#123456" display=(viewport.width >= 768 ? "grid" : "flex"):
      text viewport.width.toString()
"##;
        for text in ["viewport.width.toString()", r#""Title""#] {
            let source = source.replace("viewport.width.toString()", text);
            for (display, covers) in [("grid", true), ("none", false)] {
                let html = release(&source.replace("grid", display), None);
                assert!(html.contains("@media (width >= 768px)"));
                assert_eq!(html.contains("body{background-color:#123456ff}"), covers);
            }
        }
    }

    #[test]
    fn the_canvas_follows_the_roots_responsive_color_and_scheme() {
        for (property, marker) in [
            (
                r#"background-color=(viewport.width >= 768 ? "red" : "blue")"#,
                "--exact-ground",
            ),
            (
                r#"background-color="light-dark(#fff, #000)" color-scheme=(viewport.width >= 768 ? "dark" : "light")"#,
                "--exact-scheme",
            ),
        ] {
            let source = format!(
                r#"type Window = {{ width: number }}
component App:
  resource viewport = exactViewport() as shape Window
  view:
    column {property}:
      text viewport.width.toString()
"#
            );
            let html = release(&source, None);
            assert!(html.contains(marker), "{property}");
        }
    }

    #[test]
    fn grouped_rows_keep_live_visibility() {
        let source = r#"type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    list listStyle="inset-grouped":
      section:
        row display=(viewport.width >= 768 ? "flex" : "grid"):
          text "First"
        row display=(viewport.width >= 768 ? "none" : "flex"):
          text "Last"
"#;
        let html = release(source, None);
        assert!(html.contains("innerWidth"));
        assert!(!html.contains("data-exact-size"));
    }

    #[test]
    fn media_choices_cannot_supply_fixed_separator_offsets() {
        let source = r#"type Window = { width: number }
component App:
  resource viewport = exactViewport() as shape Window
  view:
    list listStyle="inset-grouped":
      section:
        row padding-bottom=(viewport.width >= 768 ? 16 : 4):
          image "symbol:add" alt=""
          text "First"
        row:
          text "Last"
"#;
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        crate::regressions_tests::refused(&request, "groupedListSeparatorPadding");
        let equal_gap = source
            .replace("padding-bottom", "column-gap")
            .replace("16 : 4", "8 : 8");
        std::fs::write(request.app.join("app.contract"), equal_gap).unwrap();
        crate::regressions_tests::refused(&request, "groupedListSeparatorGap");
    }

    #[test]
    fn responsive_ink_and_live_links_share_their_padding() {
        let mut source = String::from(
            r#"type Window = { pointer: string }
component App:
  resource viewport = exactViewport() as shape Window
  state active = false
  action toggle:
    active = !active
  view:
    column:
      button "Toggle" press=toggle
"#,
        );
        source.push_str(
            &r#"      text "Ink" padding=12 color=(viewport.pointer == "coarse" ? "red" : "blue")
      link href="https://example.com" padding=12 color=(active ? "red" : "blue"):
        text "Link"
"#
            .repeat(8),
        );
        let html = release(&source, None);
        assert_eq!(html.matches("padding:12px;").count(), 1, "{html}");
        assert!(!html.contains("style=\"\""));
        assert!(html.contains("style=\"color:"));
    }

    #[test]
    fn a_live_mode_shares_one_class_before_and_after_activation() {
        let source = format!(
            r#"type Window = {{ width: number, pointer: string }}
component App:
  resource viewport = exactViewport() as shape Window
  state on = false
  action flip:
    on = !on
  view:
    column:
      button "Flip" press=flip
      text viewport.width.toString()
      column -exact-mode=(on ? "density=roomy" : "density=compact"):
{}"#,
            "        column padding=12 color=\"ink\" opacity=(on ? 0.5 : 1)\n".repeat(8)
        );
        let design = "forma pins
axes
  density = compact | roomy | extra
theme
  ink = #111111
    when density=roomy: #999999
    when density=extra: #ffaa00
";
        let pointer = source.replace("on ? 0.5", r#"viewport.pointer == "coarse" ? 0.5"#);
        for case in [&source, &pointer] {
            let html = release(case, Some(design));
            assert!(html.contains("color:var(--exact-mode-"));
            assert_eq!(html.matches("padding:12px;").count(), 1);
            assert!(!html.contains("density=extra"));
        }
    }

    #[test]
    fn only_logical_insets_need_inline_direction() {
        for (inset, inline, copies) in [
            ("12", 0, 1),
            ("\"var(--exact-safe-area-inset-start, 4px)\"", 8, 8),
        ] {
            let row = format!(
                "      column direction=\"rtl\" padding-top={inset}:\n        text \"RTL\"\n"
            );
            let source = format!("component App:\n  view:\n    column:\n{}", row.repeat(8));
            let html = release(&source, None);
            let body = html.split_once("<body>").unwrap().1;
            assert_eq!(body.matches("direction:rtl;").count(), inline);
            assert_eq!(html.matches("direction:rtl;").count(), copies);
        }
    }

    const SCHEME: &str = "html{color-scheme:light dark}";

    #[test]
    fn the_page_of_one_mode_button_takes_the_scheme_of_a_later_value() {
        let source = "component App\n  action flip\n    setMode(\"density\", \"roomy\")\n  view\n    column color=\"ink\"\n      button \"Flip\" press=flip\n";
        let design = |roomy: &str| {
            format!("forma t\n\naxes\n  density = compact | roomy\n\ntheme\n  ink = #ff0000\n    when density=roomy: {roomy}\n")
        };
        let paired = release(source, Some(&design("light-dark(#ff0000, #0000ff)")));
        assert!(paired.contains(SCHEME), "{paired}");
        assert!(!release(source, Some(&design("#0000ff"))).contains(SCHEME));
    }

    #[test]
    fn a_platform_colour_with_a_pair_declares_the_scheme() {
        let page = |color: &str| {
            release(
                &format!("component App\n  view\n    column background-color=\"{color}\"\n      link \"Next\" href=\"https://example.org\"\n"),
                None,
            )
        };
        for paired in [
            "-exact-platform-color(ios systemBackgroundColor, light-dark(#fff, #123456))",
            "-exact-platform-color(web light-dark(white, black), #fff)",
            "-exact-secondary-background",
        ] {
            assert!(page(paired).contains(SCHEME), "{paired}");
        }
        for single in [
            "-exact-platform-color(ios systemBackgroundColor, #fff)",
            "-exact-platform-color(web white, light-dark(#fff, #123456))",
            "#fff",
        ] {
            assert!(!page(single).contains(SCHEME), "{single}");
        }
    }

    #[test]
    fn a_page_of_system_colours_alone_declares_the_scheme() {
        let page = |view: &str| {
            let app = "component App\n  state on = false\n  action flip\n    on = !on\n  view\n    column\n";
            let html = release(&format!("{app}      {view}\n"), None);
            html.contains(SCHEME)
        };
        let on_white = |view: &str| format!("column background-color=\"#fff\"\n        {view}");
        for view in [
            r#"text "A" background-color="Canvas" color="CanvasText""#,
            r#"text "A" background-color="AccentColor" color="AccentColorText""#,
            r#"text "A" color="-exact-link""#,
            r#"text "A" color="-exact-symbol""#,
            r#"text "A" color="-exact-platform-color(web CanvasText, #000)""#,
            r#"link "A" href="https://example.org" color="LinkText""#,
            r#"button "A" press=flip color=(on ? "CanvasText" : "GrayText")"#,
            "box backgroundMaterial=\"glass\"\n          text \"A\"",
        ] {
            assert!(page(view), "{view}");
            // White was chosen for a light page, whose ink a dark scheme would take away.
            assert!(!page(&on_white(view)), "{view}");
        }
        for view in [
            r#"text "A""#,
            r#"text "A" background-color="transparent""#,
            r#"link "A" href="https://example.org""#,
            "box backgroundMaterial=\"none\"\n          text \"A\"",
            r##"button "A" press=flip color=(on ? "CanvasText" : "#222")"##,
        ] {
            assert!(!page(view), "{view}");
        }
    }

    #[test]
    fn a_fragment_sets_its_ink_with_a_fixed_scheme_alone() {
        let fragment = |color: &str, style: &str| {
            let source = format!("component App\n  view\n    text \"A\" color=\"{color}\"\n");
            let (_temp, mut request) = crate::regressions_tests::fixture(&source);
            request.development = false;
            request.fragment = Some("mount".into());
            let manifest = request.app.join("app.json");
            let mut json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
            json["userInterfaceStyle"] = style.into();
            std::fs::write(manifest, json.to_string()).unwrap();
            let site = crate::prepare(&request).unwrap();
            let html = site
                .files
                .values()
                .map(|file| String::from_utf8_lossy(file));
            html.collect::<String>()
        };
        for style in ["light", "dark"] {
            let html = fragment("CanvasText", style);
            let ink = format!(";color-scheme:{style};color:CanvasText}}");
            assert!(html.contains(&ink), "{html}");
        }
        // The page around the fragment has the scheme that its system colours follow.
        assert!(!fragment("CanvasText", "automatic").contains("color-scheme"));
        let paired = fragment("light-dark(#000, #fff)", "automatic");
        assert!(paired.contains(";color-scheme:light dark}"), "{paired}");
    }

    #[test]
    fn a_link_with_a_row_or_a_role_takes_the_ink_around_it() {
        let page = |link: &str, live: &str| {
            release(
                &format!("component App\n  state on = false\n  action flip\n    on = !on\n  view\n    column color=\"#123456\"\n      {live}\n      link \"Go\" href=\"https://example.org\" {link}\n"),
                None,
            )
        };
        let live = "button (on ? \"On\" : \"Off\") press=flip";
        for live in ["text \"Fixed\"", live] {
            let html = page("role=\"button\"", live);
            let links = html.matches("color:inherit;").count();
            let plain = page("", live).matches("color:inherit;").count();
            assert!(links > plain, "{html}");
            for (link, count) in [
                ("role=\"link\"", plain),
                ("\n        row\n          text \"Row\"", links),
            ] {
                let html = page(link, live);
                assert_eq!(html.matches("color:inherit;").count(), count, "{html}");
            }
            assert!(
                !page("role=\"button\" color=\"#fff\"", live).contains("<a style=\"color:inherit")
            );
        }
    }
}

/// Only a hint whose colour differs between fields or turns costs a property, and only a turn
/// costs a script.
#[test]
fn a_hint_pays_for_the_colours_it_can_take() {
    let hint = |color: &str| {
        crate::expr_tests::build(&format!(
            r##"component App:
  view:
    column:
      for tone in ["#112233", "#445566"] key=tone:
        input placeholder="Example" aria-label=tone:
          ::placeholder:
            color={color}
"##
        ))
        .unwrap()
    };
    let fixed = hint("\"#385169\"");
    assert!(
        fixed.contains("::placeholder{color:#385169ff;opacity:1}"),
        "{fixed}"
    );
    assert!(!fixed.contains("--exact-placeholder"), "{fixed}");
    let rows = hint("tone");
    for css in [
        "::placeholder{color:var(--exact-placeholder,revert);opacity:1}",
        "--exact-placeholder:#112233ff",
        "--exact-placeholder:#445566ff",
    ] {
        assert!(rows.contains(css), "{css} in {rows}");
    }
    let cleared = hint("(tone == \"#112233\" ? \"unset\" : tone)");
    assert_eq!(
        cleared.matches("--exact-placeholder:").count(),
        1,
        "{cleared}"
    );
    for page in [fixed, rows, cleared] {
        assert!(!page.contains("<script"), "{page}");
    }
}

/// An action with two writes needs turns, which a look of a button or a hint selects by itself.
#[test]
fn a_look_that_follows_state_takes_two_writes() {
    for control in [
        "button \"Look\" press=check appearance=\"none\":\n        :active:",
        "input placeholder=\"Example\" aria-label=\"Name\":\n        ::placeholder:",
    ] {
        let page = crate::expr_tests::build(&format!(
            r##"component App:
  state invalid = false
  state count = 0
  action check:
    count = count + 1
    invalid = !invalid
  view:
    column:
      {control}
          color=(invalid ? "#BC002D" : "#385169")
      button "Check" press=check
"##
        ))
        .unwrap();
        assert!(page.contains("#bc002dff"), "{control}: {page}");
    }
}

/// `:active` takes the authored opacity and scale. A press eases, and the element's own
/// `transition` outranks that rule.
#[test]
fn a_press_changes_opacity_and_scale() {
    let page = crate::expr_tests::build(
        r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column:
      button press=flip padding=8 scale=2:
        :active:
          scale=1.5
          opacity=0.8
        text "Fixed"
      button press=flip padding=8 transition="scale 300ms linear":
        :active:
          scale=(on ? 0.5 : 0.9)
        text (on ? "On" : "Off")
"##,
    )
    .unwrap();
    for css in [
        "scale:1.5!important;opacity:0.8!important",
        "scale:0.5!important",
        "scale:0.9!important",
    ] {
        let (before, _) = page.split_once(&format!("{{{css}}}")).unwrap();
        let selector = before.rsplit(['}', '>']).next().unwrap();
        assert!(
            selector.starts_with(":active[data-exact-control-"),
            "{selector}"
        );
        assert!(
            selector.ends_with(":not(:disabled,[aria-disabled=true])"),
            "{selector}"
        );
    }
    assert!(page.contains("]){transition:scale .12s ease-out,opacity .12s ease-out}}"));
    assert!(page.contains("transition:scale 0.3s linear"), "{page}");
}

#[test]
fn small_capitals_print_and_the_native_type_options_are_refused_by_name() {
    let page = |style: &str| format!("component App:\n  view:\n    text \"Go\" {style}\n");
    let (_dir, request) = crate::regressions_tests::fixture(&page(""));
    let check = |style: &str| {
        crate::check_source(&request.app.join("app.contract"), &page(style))
            .iter()
            .map(|found| found.message.clone())
            .collect::<Vec<_>>()
    };
    let caps = check(r#"font-variant-caps="small-caps""#);
    assert!(caps.is_empty(), "{caps:?}");
    for (name, value) in [
        ("allows-tightening", "true"),
        ("symbol-variant", "fill"),
        ("max-text-size", "xxx-large"),
    ] {
        let found = check(&format!("-exact-{name}=\"{value}\""));
        assert!(found.iter().any(|said| said.contains(name)), "{found:?}");
    }
}

#[test]
fn touch_callout_inherits_until_a_child_restores_the_menu() {
    let source = r#"routes nav:
  home "/" render=build

component App:
  view:
    column testId="c0" -webkit-touch-callout="none":
      link "Hold" href="/" testId="c1"
      link "Menu" href="/" testId="c2" -webkit-touch-callout="default"
"#;
    let (_fixture, request) = crate::regressions_tests::fixture(source);
    let result = crate::build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let page = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(StyleId::TouchCallout.inherited());
    assert!(style_of(&page, 0).contains("-webkit-touch-callout:none"));
    assert!(!style_of(&page, 1).contains("touch-callout"));
    assert!(style_of(&page, 2).contains("-webkit-touch-callout:default"));
    assert!(contract::compile(&source.replace("default", "auto")).is_err());
}
