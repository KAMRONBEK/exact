//! Functions from app.ts (LLP 1271.004 D5).
#![cfg(feature = "script")]
mod support;
use exact_windows_api::{admit, describe, encode, App, Art, Runner};
use exact_windows_app::check;
use std::path::Path;
use support::*;

const PAGE: &str = r#"component App:
  state n = 2
  resource total = price(n) as shape number else empty()
  action more:
    n = n + 1
  view:
    column align-items="start":
      button "More" press=more testId="more"
      if failed(total):
        text "Failed"
      else:
        if pending(total):
          text "Waiting"
        else:
          text `Total ${total}`
"#;

fn module(source: &str) -> Vec<u8> {
    let compiled = exact_js_ibex_compile::compile_module("app.ts", source);
    compiled.unwrap().bytes
}

fn app(module: Vec<u8>) -> App {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    App {
        script: true,
        module,
        ..describe(&root, false).unwrap()
    }
}

fn open(source: &str) -> Page {
    let plan = contract::compile(PAGE).unwrap();
    let root = Path::new(".");
    Page::open(|wake| launch(root, app(module(source)), plan, None, wake))
}

#[test]
fn seeded_a_page_shows_what_its_function_returns() {
    let mut page = open("export function price(n) { return n * 10 }");
    page.says("Total 20");
    click(&mut page.display, "more");
    page.says("Total 30");
}

/// The module writes a key that it computes, so its bytecode needs confinement.
#[test]
fn a_confined_module_starts_each_call_afresh() {
    let source = "let calls = 0; const seen = {};
export function price(n) { seen[n] = ++calls; return n * 100 + Object.keys(seen).length * 10 + calls }";
    let module = exact_js_ibex_compile::compile_module("app.ts", source).unwrap();
    let app = app(module.confined_stateless().bytes);
    let plan = contract::compile(PAGE).unwrap();
    let mut page = Page::open(|wake| launch(Path::new("."), app, plan, None, wake));
    page.says("Total 211");
    click(&mut page.display, "more");
    page.says("Total 311");
}

#[test]
fn seeded_a_failing_function_is_a_failure_the_page_can_show() {
    let source = "export function price(n) { if (n < 3) throw new Error('too few'); return n }";
    let mut page = open(source);
    page.says("Failed");
    click(&mut page.display, "more");
    page.says("Total 3");
}

#[test]
fn seeded_a_function_that_never_returns_is_stopped() {
    let source = "export function price(n) { while (n < 3) {} return n }";
    let mut page = open(source);
    page.says("Failed");
    click(&mut page.display, "more");
    page.says("Total 3");
}

#[test]
fn seeded_only_the_script_program_takes_functions_and_they_must_exist() {
    let plan = contract::compile(PAGE).unwrap();
    let good = app(module("export function price(n) { return n }"));
    assert_eq!(admit(&plan, &good).unwrap(), Runner::Script);
    let bare = App {
        script: false,
        ..good.clone()
    };
    let refusals = admit(&plan, &bare).unwrap_err();
    assert!(refusals[0].message.contains("Export `price` from app.ts"));

    let pack = |app: &App| encode(app, &plan, &Art::default()).unwrap();
    let load = |bytes: &[u8], runner| check(bytes, runner).err();
    assert_eq!(load(&pack(&good), Runner::Script), None);
    let error = load(&pack(&good), Runner::Standard).unwrap();
    assert!(error.contains("another version"), "{error}");
    let other = app(module("export function cost(n) { return n }"));
    assert!(load(&pack(&other), Runner::Script)
        .unwrap()
        .contains("price"));
}
