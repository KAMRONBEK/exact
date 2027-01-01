//! The Cargo features that a build chooses are those of the host, and bring each part of the app.
use super::super::{api, app_code::app_code_host, compile, feature, parts, Part};
use std::{collections::BTreeSet, fs};

const CODE: &str = "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { exact_answer_greeting(c, exact_str_lit(\"C\")); }\nEXACT_EXPORT(App, greeting);\n";

const APP: &str = "component App:
  resource words = greeting() as shape string
  view:
    column:
      text words
";

fn host() -> toml::Value {
    toml::from_str(include_str!("../../../../../host/linux/Cargo.toml")).unwrap()
}

/// `names` and every feature of the host that they bring.
fn closure(host: &toml::Value, names: &[&str]) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    let mut next: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    while let Some(name) = next.pop() {
        if name.contains(['/', ':']) || all.contains(&name) {
            continue;
        }
        let row = host["features"].get(&name);
        let row = row.unwrap_or_else(|| panic!("host/linux has no feature `{name}`"));
        next.extend(
            row.as_array()
                .unwrap()
                .iter()
                .map(|f| f.as_str().unwrap().into()),
        );
        all.insert(name);
    }
    all
}

/// The host has each feature that a build of its program `runner` with `needs` names.
pub(super) fn check(runner: &str, needs: &[Part]) {
    let host = host();
    let mut programs = host["bin"].as_array().unwrap().iter();
    // A build writes the program of a module, a drawing or a game itself.
    let Some(bin) = programs.find(|bin| bin["name"].as_str() == Some(runner)) else {
        return;
    };
    let row = bin["required-features"].as_array().unwrap().iter();
    closure(&host, &row.map(|f| f.as_str().unwrap()).collect::<Vec<_>>());
    closure(&host, &needs.iter().map(feature).collect::<Vec<_>>());
}

/// `APP` beside a collection, which admits `exactViewport()` beside compiled code.
fn turned() -> String {
    let rows = "type Note = { id: string }\ntype Turn = { orientationType: string }\ncollection list: Note key id origin:\n  order (id)\ncomponent App:\n  resource at = exactViewport() as shape Turn\n";
    let page = "      text at.orientationType\n      list virtualized=true height=200 estimated-item-height=48:\n        for n in list:\n          row height=48:\n            text n.id\n";
    APP.replace("component App:\n", rows) + page
}

#[test]
fn seeded_a_window_with_compiled_code_links_each_part_that_the_app_needs() {
    let host = host();
    let with = |extra| super::with(APP, extra);
    let apps = [
        (APP.to_owned(), None),
        (turned(), Some("orientation")),
        (with("sidebar"), Some("custom-sidebar")),
        (with("popover action"), Some("popover-commands")),
        (with("panel"), Some("context-menus")),
    ];
    for (source, wanted) in &apps {
        let dir = tempfile::tempdir().unwrap();
        let manifest = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
        fs::write(dir.path().join("app.json"), manifest).unwrap();
        fs::write(dir.path().join("app.c"), CODE).unwrap();
        fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(dir.path(), false, None).unwrap();
        // An app with a collection takes no signed updates.
        for signed in [false, true] {
            if signed && app.provider(&plan) != api::Provider::AppCode {
                continue;
            }
            let (names, _) = app_code_host(&app, &plan, signed).unwrap();
            let linked = closure(&host, &names);
            // The window of an app with signed updates draws the `aside` in the page.
            let drawn = |name: &str| signed && name == "custom-sidebar";
            for name in parts(&app, &plan).iter().map(feature).chain(*wanted) {
                assert_eq!(linked.contains(name), !drawn(name), "{name}: {names:?}");
            }
            if wanted.is_none() {
                let idle = ["custom-sidebar", "orientation", "popover-commands"];
                assert!(!idle.iter().any(|name| linked.contains(*name)), "{names:?}");
            }
        }
    }
}

#[test]
fn only_an_app_that_opens_an_address_asks_for_a_presenter_with_web_links() {
    let made = tempfile::tempdir().unwrap();
    let root = made.path();
    let manifest = r#"{"app":{"id":"org.example.help","name":"Help"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    for (action, wanted) in [
        ("openURL(\"https://help.example/\")", true),
        ("asked = true", false),
    ] {
        let source = format!("component App:\n  state asked = false\n  action help:\n    {action}\n  view:\n    button \"Help\" press=help aria-keyshortcuts=\"Control+H\"\n");
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(root, false, None).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::Commands, "{action}");
        let mut parts = parts(&app, &plan).into_iter();
        assert_eq!(
            parts.any(|(part, _)| part == api::LINKS),
            wanted,
            "{action}"
        );
    }
}
