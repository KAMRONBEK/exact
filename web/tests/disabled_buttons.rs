//! The publications for disabled-buttons-browser.test.mjs.
use exact_static_web::{build, Build};
use std::{fs, path::Path};

const ALIKE: &str = include_str!("fixtures/buttons-dim-alike.contract");

fn publish(source: &str, development: bool) -> String {
    let temp = tempfile::tempdir().unwrap();
    let app = include_str!("../../apps/hello/app.json");
    fs::write(temp.path().join("app.json"), app).unwrap();
    fs::write(temp.path().join("app.contract"), source).unwrap();
    let out = temp.path().join("site");
    let result = build(&Build {
        app: temp.path().into(),
        out: out.clone(),
        development,
        fragment: None,
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    fs::read_to_string(out.join("index.html")).unwrap()
}

#[test]
fn disabled_button_publications() {
    for (name, source) in [
        ("each", include_str!("fixtures/disabled-buttons.contract")),
        ("alike", ALIKE),
    ] {
        for (mode, development) in [("release", false), ("development", true)] {
            let html = publish(source, development);
            if let Some(dest) = std::env::var_os("EXACT_DISABLED_BUTTONS") {
                let file = Path::new(&dest).join(format!("{name}-{mode}.html"));
                fs::write(file, html).unwrap();
            }
        }
    }
}

/// One rule dims every button of a page, unless a button that can be disabled has another look.
/// Then the rule names each of the buttons that dim.
#[test]
fn buttons_that_dim_alike_share_one_rule() {
    let rules = |source: &str| {
        let html = publish(source, false);
        let selectors: Vec<_> = html.split(":disabled{opacity:.45}").collect();
        let (_, dimmed) = selectors.split_last().unwrap();
        let mut named: Vec<_> = dimmed
            .iter()
            .map(|before| {
                let selector = before.rsplit(['}', '>']).next().unwrap();
                selector.matches("[data-exact-control=").count()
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
