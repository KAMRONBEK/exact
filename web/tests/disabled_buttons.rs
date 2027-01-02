//! The publications for disabled-buttons-browser.test.mjs.
use exact_static_web::{build, Build};
use std::{fs, path::Path};

const ALIKE: &str = include_str!("fixtures/buttons-dim-alike.contract");
const CAPTIONS: &str = include_str!("fixtures/button-captions.contract");
const BAR_FIXED: &str = include_str!("fixtures/bar-fixed.contract");
const BAR_INK: &str = include_str!("fixtures/bar-ink.contract");
const INK: &str = "forma ink

axes
  tone = day | night

theme
  ink = #ff0000 scheme=fixed
    when tone=night: #00ff00
";

fn publish(source: &str, development: bool) -> String {
    publish_in(source, development, None)
}

fn publish_in(source: &str, development: bool, fragment: Option<&str>) -> String {
    let temp = tempfile::tempdir().unwrap();
    let app = include_str!("../../apps/hello/app.json");
    fs::write(temp.path().join("app.json"), app).unwrap();
    fs::write(temp.path().join("app.contract"), source).unwrap();
    if source == BAR_INK {
        fs::write(temp.path().join("app.forma"), INK).unwrap();
    }
    let out = temp.path().join("site");
    let result = build(&Build {
        app: temp.path().into(),
        out: out.clone(),
        development,
        fragment: fragment.map(str::to_owned),
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    fs::read_to_string(out.join("index.html")).unwrap()
}

#[test]
fn disabled_button_publications() {
    for (name, source) in [
        ("each", include_str!("fixtures/disabled-buttons.contract")),
        ("alike", ALIKE),
        ("bar", include_str!("fixtures/bar-actions.contract")),
        ("bar-fixed", BAR_FIXED),
        ("bar-ink", BAR_INK),
        ("captions", CAPTIONS),
    ] {
        for (mode, development) in [("release", false), ("development", true)] {
            let html = publish(source, development);
            assert_eq!(
                html.contains("data-exact-bar-action"),
                name.starts_with("bar"),
                "{name} {mode}"
            );
            if let Some(dest) = std::env::var_os("EXACT_DISABLED_BUTTONS") {
                let file = Path::new(&dest).join(format!("{name}-{mode}.html"));
                fs::write(file, html).unwrap();
            }
        }
    }
}

/// The page's own colors choose its scheme, and an embedded app follows the page around it.
#[test]
fn a_header_action_chooses_no_scheme() {
    for fragment in [None, Some("guest-app")] {
        let html = publish_in(BAR_FIXED, false, fragment);
        assert!(html.contains("data-exact-bar-action"), "{fragment:?}");
        assert!(!html.contains("color-scheme:"), "{fragment:?}");
    }
}

/// One rule dims every button of a page, unless a button that can be disabled has another look.
/// Then only buttons with the same paint share a selector.
#[test]
fn buttons_that_dim_alike_share_one_rule() {
    let rules = |source: &str| {
        let html = publish(source, false);
        let selectors: Vec<_> = html.split("{opacity:.45}").collect();
        let (_, dimmed) = selectors.split_last().unwrap();
        let mut named: Vec<_> = dimmed
            .iter()
            .map(|before| {
                let selector = before.rsplit(['}', '>']).next().unwrap();
                let Some((_, control)) = selector.split_once(":disabled[data-exact-control-")
                else {
                    return 0;
                };
                let number = control.split_once(']').unwrap().0;
                html.split(" data-exact-control-")
                    .skip(1)
                    .filter(|tail| tail.split_once([' ', '>']).unwrap().0 == number)
                    .count()
            })
            .collect();
        named.sort();
        (html.matches("button:disabled{").count(), named)
    };
    assert_eq!(rules(ALIKE), (1, vec![0]));
    let button = "      button \"Other\" press=send disabled=(name == \"\")";
    let hovered = "style Hovered:\n  background-color=\"#1f5fbf\"\n  :hover:\n    opacity=0.9\n\n";
    for (style, look, dimmed) in [
        ("", "", vec![3]),
        (
            "",
            " background-color=(name == \"\" ? \"#ccc\" : \"#1f5fbf\")",
            vec![3],
        ),
        (hovered, " class=Hovered", vec![1, 3]),
    ] {
        let source = format!("{style}{ALIKE}{button}{look}\n");
        assert_eq!(rules(&source), (0, dimmed), "{look}");
    }
}

/// Only a button with room around its caption says where the caption stands.
#[test]
fn a_button_without_room_keeps_its_box() {
    let html = publish(CAPTIONS, true);
    let boxed = |label: &str| {
        let button = html
            .split("<button")
            .find(|button| button.contains(&format!(">{label}<")))
            .unwrap();
        let tag = button.split('>').next().unwrap();
        let style = tag.split("style=\"").nth(1).unwrap_or_default();
        let shows: Vec<_> = style
            .split(['"', ';'])
            .filter(|css| {
                ["display:", "justify-content:", "align-items:"]
                    .iter()
                    .any(|p| css.starts_with(p))
            })
            .map(str::to_owned)
            .collect();
        shows.join(";")
    };
    for label in ["Hug", "Send", "Beside", "Postpone"] {
        assert_eq!(boxed(label), "display:flex", "{label}");
    }
    for label in [
        "Width",
        "Stretched",
        "Grows",
        "Tall row",
        "Square",
        "Cell",
        "End",
    ] {
        assert_eq!(boxed(label), "", "{label}");
    }
    let alone = "component App:\n  view:\n    button \"Alone\" width=300\n";
    assert!(publish(alone, true).contains("width:300px;display:block;"));
    assert_eq!(
        boxed("Folds"),
        "justify-content:end;align-items:center;display:flex"
    );
    for (label, css) in [
        ("Symbol", "justify-content:center;align-items:center"),
        ("Symbol end", "align-items:center;justify-content:end"),
        ("Above end", "justify-content:center;align-items:end"),
    ] {
        assert_eq!(boxed(label), format!("display:flex;{css}"), "{label}");
    }
}
