//! An app is copied from a presenter, or links one, with pull to refresh only if it uses it.
use super::super::{api, app_code::app_code_host, compile, feature, presenter};
use std::fs;

const REFRESH: (&str, &str) = (api::REFRESH, api::REFRESH_REPAIR);

/// The app with a plain scroller, with one that refreshes, and with one that only shows that the
/// app does.
const SCROLLERS: [(&str, bool); 3] = [
    ("", false),
    (" refresh=reload", true),
    (" refreshing=busy", true),
];

fn page(scroller: &str) -> String {
    format!("  state busy = false\n  action reload:\n    busy = !busy\n  view:\n    column:\n      button \"Reload\" press=reload\n      scroll height=200{scroller}:\n        text \"Row\"\n")
}

#[test]
fn seeded_an_app_asks_for_pull_to_refresh_only_when_it_uses_it() {
    assert_eq!(feature(&REFRESH), "gtk-refresh");
    let dir = tempfile::tempdir().unwrap();
    for (scroller, pulls) in SCROLLERS {
        let source = format!("component App:\n{}", page(scroller));
        fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(dir.path(), false, None).unwrap();
        // An app with signed updates opens in the update presenter, which has the same part.
        for signed in [false, true] {
            let (_, _, needs) = presenter(&app, &plan, signed);
            assert_eq!(needs.contains(&REFRESH), pulls, "{scroller} {signed}");
        }
    }
}

#[test]
fn seeded_app_code_links_pull_to_refresh_only_when_the_app_uses_it() {
    let dir = tempfile::tempdir().unwrap();
    let code = "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { exact_answer_greeting(c, exact_str_lit(\"C\")); }\nEXACT_EXPORT(App, greeting);\n";
    fs::write(dir.path().join("app.c"), code).unwrap();
    for (scroller, pulls) in SCROLLERS {
        let page = page(scroller).replace("text \"Row\"", "text words");
        let source =
            format!("component App:\n  resource words = greeting() as shape string\n{page}");
        fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(dir.path(), false, None).unwrap();
        let (features, _) = app_code_host(&app, &plan, false).unwrap();
        assert_eq!(features.contains(&"gtk-refresh"), pulls, "{features:?}");
    }
}
