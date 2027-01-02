//! A state that nothing writes keeps the value it starts with. Where a component works that value
//! out from an argument, a style that reads it has the same alternatives in every build.
use crate::regressions_tests::{fixture, refused};
use std::path::Path;

/// The smallest page: nothing but a state in an arm, which starts from a prop.
const SMALLEST: &str = r#"routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  view:
    main:
      if top(nav).name == "home":
        Mark(size=3)
      else:
        text "shop page"
component Mark(size: number):
  view:
    svg viewBox="0 0 24 24" width=24 height=24:
      if true:
        Dot(size=size)
component Dot(size: number):
  state ink = size > 2 ? "red" : "blue"
  view:
    circle cx=12 cy=12 r=size fill=ink testId="dot"
"#;

/// The same state for a text, an image, a box and the rows of a list.
const KINDS: &str = r#"routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  view:
    main:
      if top(nav).name == "home":
        Kinds(size=3)
      else:
        Kinds(size=1)
component Kinds(size: number):
  state ink = size > 2 ? "red" : "blue"
  view:
    column:
      if true:
        text "Word" color=ink testId="text"
        image "data:image/gif;base64,R0lGODlhAQABAAAAACw=" alt="Dot" border-width=1 border-style="solid" border-color=ink testId="image"
        view height=10 background-color=ink testId="box"
      for n in [3, 1] key=n:
        Row(size=n)
component Row(size: number):
  state ink = size > 2 ? "red" : "blue"
  view:
    text `${size}` color=ink testId="row"
"#;

/// A page whose argument changes while the state lives. `colors` are those of one release.
fn moves(routed: bool, [large, small]: [&str; 2]) -> String {
    let (routes, actions, place) = if routed {
        (
            "routes nav:\n  home \"/\" render=build\n  shop \"/shop\" render=build\n",
            "  action leave:\n    nav = push(nav, \"/shop\")\n",
            r#"for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          Dot(size=size)
        if visit.name == "shop":
          text "shop""#,
        )
    } else {
        (
            "",
            "  state shown = true\n  action leave:\n    shown = !shown\n",
            "if shown:\n        Dot(size=size)",
        )
    };
    format!(
        r#"{routes}component App:
  state size = 3
  action less:
    size = size - 1
{actions}  view:
    main:
      button "Less" press=less testId="less"
      button "Leave" press=leave testId="leave"
      {place}
component Dot(size: number):
  state ink = size > 2 ? "{large}" : "{small}"
  view:
    text `${{size}}` color=ink testId="dot"
"#
    )
}

/// Publishes the pages that `web/tests/baked-guards-browser.test.mjs` opens.
pub(super) fn publish(root: &Path) {
    let first = ["red", "blue"];
    let pages = [
        ("smallest", SMALLEST.to_owned()),
        ("kinds", KINDS.to_owned()),
        ("local", moves(false, first)),
        ("routed", moves(true, first)),
        ("next-release", moves(true, ["green", "orange"])),
    ];
    for (name, source) in pages {
        for (mode, development) in [("release", false), ("development", true)] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            request.out = root.join(name).join(mode);
            let built = crate::build(&request);
            assert!(built.findings.is_empty(), "{name} {mode}: {built:?}");
        }
    }
}

#[test]
fn a_style_takes_the_values_that_a_state_starts_with() {
    let temp = tempfile::tempdir().unwrap();
    publish(temp.path());
}

/// The build cannot name the values of a state that an action writes, or that starts from text
/// it does not know.
#[test]
fn a_style_refuses_a_state_without_known_start_values() {
    let written = KINDS.replace(
        "  view:\n    text `${size}` color=ink testId=\"row\"",
        "  action next:\n    ink = \"green\"\n  view:\n    button \"Next\" press=next color=ink",
    );
    assert_ne!(written, KINDS);
    let unknown = KINDS
        .replace(
            "component App:\n",
            "component App:\n  state typed = \"red\"\n  action edit(text: string):\n    typed = text\n",
        )
        .replace(
            "    main:\n",
            "    main:\n      input value=typed input=edit aria-label=\"Ink\"\n",
        )
        .replace("size=3", "size=3, name=typed")
        .replace("size=1", "size=1, name=typed")
        .replace("Kinds(size: number)", "Kinds(size: number, name: string)")
        .replacen("size > 2 ? \"red\" : \"blue\"", "name", 1);
    for source in [written, unknown] {
        for development in [false, true] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            refused(&request, "finite constant alternatives");
        }
    }
}

/// A component compiled once reads its arguments from its frame, also where a state starts from
/// them. A state can start from another such state.
#[test]
fn a_framed_component_and_a_chain_of_states_keep_their_start_values() {
    for states in [
        "state ink = size > 2 ? \"red\" : \"blue\"",
        "state first = size > 2 ? \"red\" : \"blue\"\n  state ink = first",
    ] {
        let source = format!(
            r#"component App:
  view:
    column:
      Badge(size=1)
      Badge(size=3)
component Badge(size: number):
  state open = false
  {states}
  action toggle:
    open = !open
  view:
    button (open ? "Hide" : "Show") press=toggle color=ink
"#
        );
        assert_eq!(contract::compile(&source).unwrap().component_defs.len(), 1);
        for development in [false, true] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            let built = crate::build(&request);
            let found = &built.findings;
            assert!(found.is_empty(), "{development} {source}: {found:#?}");
        }
    }
}

/// Only a style, a role or a material prints the strings that a state can have. A label costs
/// nothing.
#[test]
fn a_release_checks_a_restored_string_only_if_a_style_reads_it() {
    let source = r#"routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  action leave:
    nav = push(nav, "/shop")
  view:
    main:
      button "Leave" press=leave
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          Note()
        if visit.name == "shop":
          text "shop"
component Note:
  state label = "blue"
  view:
    column:
      text label
      READER
component Word(ink: string):
  state open = false
  action toggle:
    open = !open
  view:
    button (open ? "Hide" : "Show") press=toggle color=ink
"#;
    let readers = [
        ("text \"x\" aria-label=label", false),
        ("text \"x\" color=label", true),
        (
            "text \"x\" role=(label == \"blue\" ? \"note\" : \"alert\")",
            true,
        ),
        (
            "for ink in [label] key=ink:\n        text \"x\" color=ink",
            true,
        ),
        ("Word(ink=label)\n      Word(ink=\"red\")", true),
    ];
    for (reader, checked) in readers {
        let (_temp, mut request) = fixture(&source.replace("READER", reader));
        request.development = false;
        let built = crate::build(&request);
        assert!(built.findings.is_empty(), "{reader}: {:#?}", built.findings);
        let page = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(
            page.contains("routeOwn="),
            "{reader}: no state of a visit is kept"
        );
        assert_eq!(
            page.contains("[\"blue\"].includes(row["),
            checked,
            "{reader}"
        );
    }
}
