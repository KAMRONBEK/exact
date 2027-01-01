//! What lowering adds to a page by itself. A host takes it, or names what the author wrote.
use super::{run, support::Scratch, Files};
use exact_schema::{MetricKind, METRICS};
use std::collections::BTreeSet;

/// The rows of a grouped list and the controls around one, each as its author writes it.
const PAGE: &str = include_str!("lowered.contract");
/// A grouped list that fills a route.
const ROUTE: &str = include_str!("lowered-route.contract");
const HOSTS: [&str; 6] = ["ios", "macos", "android", "web", "linux", "windows"];
const MANIFEST: &[u8] = br#"{"app":{"id":"example.lowered","name":"Lowered"}}"#;

/// The errors of `exact check` on a host.
fn refusals(host: &str, source: &str) -> Vec<String> {
    let files: Files = &[("app.contract", source.as_bytes()), ("app.json", MANIFEST)];
    let (out, _) = run(&format!("exact check {host}"), files);
    let errors = (out.findings.iter()).filter(|f| f.severity == exact_diag::Severity::Error);
    errors.map(|f| f.message.clone()).collect()
}

#[test]
fn every_host_takes_what_a_grouped_list_adds_to_its_rows() {
    for host in HOSTS {
        for page in [PAGE, ROUTE] {
            assert_eq!(refusals(host, page), [""; 0], "{host}");
        }
    }
}

/// The pages hold a row for each look that the grouped sheet names.
#[test]
fn the_pages_have_every_look_of_the_grouped_sheet() {
    let pages = [("page.contract", PAGE), ("route.contract", ROUTE)];
    let scratch = Scratch::new(&pages.map(|(name, source)| (name, source.as_bytes())));
    let mut shown = BTreeSet::new();
    for (host, (name, _)) in HOSTS.iter().flat_map(|h| pages.map(|page| (h, page))) {
        let path = scratch.0.join(name);
        let plan = match contract::compile_path_ported_for_target(&path, host) {
            Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
            Ok(_) => panic!("the page has no collection"),
            Err(errors) => panic!("{}", contract::format_compile_errors(&errors)),
        };
        shown.extend(plan.strings.iter().map(str::to_owned));
    }
    let named = |name: &str| shown.contains(&format!("-exact-{name}"));
    // The presenters read these two, and no row of the sheet names them.
    let read = ["grouped-separator-end", "grouped-symbol-lead"];
    // Only a row with `delete` has these. The test below shows it.
    let swiped = |name: &str| name.starts_with("grouped-swipe-");
    let sheet = METRICS.iter().filter(|m| m.kind == MetricKind::Style);
    let missing: Vec<_> = sheet
        .map(|m| m.name)
        .filter(|name| name.starts_with("grouped-") && !read.contains(name))
        .filter(|name| !swiped(name) && !named(name))
        .collect();
    assert_eq!(
        missing, [""; 0],
        "add a row that shows it to lowered.contract"
    );
}

/// `delete` becomes a scroll with a button, and `p` a role.
#[test]
fn a_host_names_the_word_that_it_refuses_as_it_is_written() {
    let delete = |row: &str| {
        format!("component App:\n  state shown = [\"A\", \"B\"]\n  action remove(name: string):\n    shown = shown.filter(s => s != name)\n  view:\n{row}")
    };
    let row = delete("    list listStyle=\"inset-grouped\":\n      section:\n        for name in shown key=name:\n          row delete=remove(name):\n            text name\n");
    let card = delete("    column:\n      for name in shown key=name:\n        column delete=remove(name):\n          text name\n");
    for source in [&row, &card] {
        for host in ["ios", "macos", "android"] {
            assert_eq!(refusals(host, source), [""; 0], "{host}");
        }
        for (host, system) in [("linux", "Linux"), ("windows", "Windows")] {
            let repair = format!("{system} draws no swipe for `delete`. Remove `delete` from the {system} entry and show a Delete button in its place.");
            assert_eq!(refusals(host, source), [repair], "{host}");
        }
        let web = refusals("web", source);
        assert!(web.iter().all(|m| m.contains("`delete`")), "{web:?}");
        assert!(!web.is_empty());
    }

    let paragraph = "component App:\n  view:\n    p \"Words\"\n";
    for (host, kit) in [("ios", "UIKit"), ("macos", "AppKit")] {
        let why = format!("{kit} cannot present the `paragraph` role implied by `p`.");
        let refused = refusals(host, paragraph);
        assert!(refused.iter().all(|m| m.starts_with(&why)), "{refused:?}");
        assert!(!refused.is_empty(), "{host}");
    }
    for host in ["android", "web", "linux", "windows"] {
        assert_eq!(refusals(host, paragraph), [""; 0], "{host}");
    }
}

#[test]
fn windows_names_a_control_size_that_its_author_wrote() {
    let sized = PAGE.replacen(
        "switch checked",
        "switch -exact-control-size=\"small\" checked",
        1,
    );
    assert_eq!(
        refusals("windows", &sized),
        ["Windows draws its controls at one size. Remove `-exact-control-size` from the Windows entry."]
    );
}
