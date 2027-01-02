//! A program compiled for one host, without the arms that `exactPage().platform` never shows there
//! (LLP 1258.003 D4). `cli/tests/table/platform.rs` has the hosts' own findings.

use crate::folder::Folder;
use exact_plan::Plan;

const APP: &str = "app App uses [http(\"https://one.example\"), http(\"https://two.example\")]
type Page = { platform: string }

api demo:
  url \"{env:TEST_API_BASE}\"
  source ping() -> string:
    get \"/ping\"

component App:
  resource page = exactPage() as shape Page
  resource pong = demo.ping()
  view:
    column:
      if page.platform == \"web\":
        text \"Web\"
      else:
        text \"Other\"
";

fn texts(plan: &Plan) -> Vec<&str> {
    let texts = plan.strings.iter();
    texts
        .filter(|text| ["Web", "Other"].contains(text))
        .collect()
}

/// `exact check` for a host compiles twice: here for no host, then its admission for the host.
#[test]
fn a_check_leaves_the_compile_for_its_host_to_the_admission() {
    let source = "type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state all = false
  action toggle:
    all = !all
  view:
    column:
      if page.platform == \"android\":
        input id=\"q\" type=\"search\" aria-label=\"Find\"
        button \"All\" aria-pressed=all aria-controls=\"q\" toolbarPlacement=\"search\" press=toggle
";
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let report = session.check_path_source_for_target(path, source, Some("android"));
    assert!(report.ok, "{:?}", report.diagnostics);
    let admitted = session.check_target(path, Some("android"), &mut Default::default());
    let errors = admitted.err().expect("Android has no search placement");
    assert_eq!((errors.len(), errors[0].span.line), (1, 12), "{errors:?}");
}

#[test]
fn an_admission_reuses_only_the_program_that_was_just_checked() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, APP).unwrap();
    let manifest = r#"{"app":{"id":"org.example.arms","name":"Arms"},"env":["TEST_API_BASE"]}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    let api = |origin: &str| std::fs::write(dir.join(".env"), format!("TEST_API_BASE={origin}"));
    api("https://one.example").unwrap();
    let mut session = contract::CompileSession::new();
    let admit = |session: &mut contract::CompileSession| match session.check_target(
        &path,
        Some("ios"),
        &mut Default::default(),
    ) {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => Ok(plan),
        Ok(_) => panic!("no collection"),
        Err(errors) => Err(errors[0].id.to_string()),
    };
    let faulty = APP.replace("\"Web\"\n      else", "missing\n      else");
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    let plan = admit(&mut session).unwrap();
    assert_eq!(texts(&plan), ["Other"]);
    // Nothing reads the platform any more, and the plan still belongs to its host.
    assert_eq!(plan.page_platform(), Some("ios"));
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    api("https://two.example").unwrap();
    let plan = admit(&mut session).unwrap();
    assert_eq!(plan.str(plan.fetches[0].origin), "https://two.example");
    assert!(
        session
            .check_path_source_for_target(&path, APP, Some("ios"))
            .ok
    );
    session.set_contract_overlay(&path, faulty);
    assert_eq!(admit(&mut session).unwrap_err(), "type-unknown-name");
}

/// The arm that is left out has the only write that settles the type of `chosen`. The whole program
/// settles it only with the app's texts, which `t` needs.
#[test]
fn a_verified_program_takes_its_types_from_an_arm_left_out_of_a_localized_app() {
    let dir = Folder::new();
    std::fs::create_dir_all(dir.join("strings")).unwrap();
    let entry = dir.join("app.contract");
    let source = r#"type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state chosen = none
  action pick:
    chosen = some("one")
  view:
    column:
      text t("title")
      if chosen != none:
        text "Chosen"
      if page.platform == "macos":
        button "Pick" press=pick
"#;
    std::fs::write(&entry, source).unwrap();
    std::fs::write(dir.join("strings/en.json"), r#"{"title":"Notes"}"#).unwrap();
    let mut session = contract::CompileSession::for_target(None);
    session.compile_path(&entry).unwrap();
    let (file, _) = contract::load_program_for_verification(&mut session, &entry).unwrap();
    let chosen = &file.components[0].states[0].expr;
    assert!(
        matches!(chosen, contract_syntax::Expr::Typed(_, ty, _) if ty.to_string() == "option<string>"),
        "{chosen:?}"
    );
}

#[test]
fn a_helper_selects_only_for_a_known_device() {
    let dir = Folder::new();
    std::fs::write(
        dir.join("helpers.contract"),
        r#"type Page = { platform: string }
fn web(p: Page) -> bool = p.platform == "web"
fn onWeb(p: Page) -> bool = web(p)
"#,
    )
    .unwrap();
    let source = r#"use Page, onWeb as isWeb from "./helpers.contract"
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if isWeb(page):
        text "Web"
      else:
        text "Other"
"#;
    let path = dir.join("app.contract");
    let mut session = contract::CompileSession::new();
    std::fs::write(&path, source).unwrap();
    for (target, expected) in [("ios", "Other"), ("web", "Web")] {
        let contract::PortCompiled::Ordinary(plan, _) = session
            .check_target(&path, Some(target), &mut Default::default())
            .unwrap()
        else {
            panic!("expected an ordinary plan")
        };
        assert_eq!(texts(&plan), [expected]);
    }
    std::fs::write(&path, source.replace("isWeb(page)", "onWeb(page)")).unwrap();
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "contract-use-missing", "{error}");
}

#[test]
fn an_unused_component_leaves_no_device_read() {
    for (view, used) in [("text \"Home\"", false), ("Details()", true)] {
        let plan = contract::compile(&format!(
            r#"type Page = {{ platform: string }}
component App:
  view:
    {view}
component Details:
  resource device = exactPage() as shape Page
  view:
    text device.platform
"#
        ))
        .unwrap();
        assert_eq!(plan.strings.iter().any(|s| s == "device@Details"), used);
    }
}

const HOSTS: [&str; 6] = ["web", "ios", "macos", "android", "linux", "windows"];

/// The errors of `exact check` for `host`, as line and message.
fn refused(source: &str, host: Option<&str>) -> Vec<(u32, String)> {
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    let report = session.check_path_source_for_target(path, source, host);
    let mut errors: Vec<_> = (report.diagnostics.into_iter())
        .map(|d| d.error)
        .filter(|e| !e.is_warning())
        .collect();
    if errors.is_empty() {
        let admitted = session.check_target(path, host, &mut Default::default());
        errors = admitted.err().unwrap_or_default();
    }
    let line = |e: contract::CompileError| (e.span.line, e.message);
    errors.into_iter().map(line).collect()
}

/// A filter whose Apple arm requires the platform's picker. The requirement is in line 13.
const FILTER: &str = r#"type Page = { platform: string }
fn apple(p: Page) -> bool = p.platform == "ios" || p.platform == "macos"
component App:
  state latest = false
  resource page = exactPage() as shape Page
  derive native = apple(page)
  action choose(value: bool):
    latest = value
  view:
    column:
      if page.platform == "ios" || page.platform == "macos":
        // A plain row of two buttons.
        row role="radiogroup" aria-label="Filter" requires="segmented-control":
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
      else:
        row role="radiogroup" aria-label="Filter" padding=3 border-radius=18:
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
"#;
const APPLE: &str = r#"if page.platform == "ios" || page.platform == "macos":"#;

#[test]
fn a_required_segmented_control_says_nothing_where_its_arm_never_runs() {
    let branch = |from: &str| FILTER.replace(APPLE, from);
    for source in [
        FILTER.to_owned(),
        branch("if native:"),
        branch("if apple(page):"),
        branch(
            r#"if page.platform != "web" && page.platform != "android" && page.platform != "linux" && page.platform != "windows":"#,
        ),
    ] {
        for host in HOSTS.map(Some).into_iter().chain([None]) {
            assert_eq!(refused(&source, host), [], "{host:?}: {source}");
        }
        for wrong in ["border-width=1", r#"-exact-control-size="large""#] {
            let broken = source.replacen(
                "aria-checked=latest",
                &format!("{wrong} aria-checked=latest"),
                1,
            );
            for host in ["ios", "macos"] {
                let errors = refused(&broken, Some(host));
                assert_eq!((errors.len(), errors[0].0), (1, 15), "{host}: {errors:?}");
                assert!(errors[0].1.contains("segmented-control"), "{errors:?}");
            }
            assert_eq!(refused(&broken, Some("web")), []);
        }
    }
    let other = branch(r#"if page.platform != "web":"#);
    let matched = branch("match page.platform:\n       case \"ios\" | \"macos\":")
        .replace("      else:", "       case _:");
    for source in [other, matched] {
        for host in ["web", "ios"] {
            assert_eq!(refused(&source, Some(host)), [], "{host}: {source}");
        }
    }
}

#[test]
fn a_required_segmented_control_is_refused_where_its_row_can_run() {
    let other = FILTER.replace(APPLE, r#"if page.platform != "web":"#);
    let runtime = FILTER.replace(APPLE, "if latest:");
    // The arm of another row does not excuse this one.
    let bare = FILTER.replace(
        &format!("      {APPLE}"),
        "      if page.platform == \"ios\":\n        text \"iOS\"\n      if true:",
    );
    for (source, line, hosts) in [
        (other, 13, &["android", "linux", "windows"][..]),
        (runtime, 13, &["web", "android", "linux", "windows"]),
        (bare, 15, &["web", "android", "linux", "windows"]),
    ] {
        for host in hosts {
            let errors = refused(&source, Some(host));
            assert_eq!((errors.len(), errors[0].0), (1, line), "{host}: {errors:?}");
            let message = &errors[0].1;
            assert!(
                message.contains(&format!("`{host}` has no native")) && message.contains(APPLE)
            );
        }
    }
}

/// UIKit draws the divider and AppKit the symbol. Neither takes the other's.
#[test]
fn an_arm_for_one_apple_host_is_not_judged_for_the_other() {
    let divider = "          box position=\"absolute\" pointer-events=\"none\" width=1 height=20\n          button \"Latest\"";
    let ios = FILTER
        .replace(APPLE, r#"if page.platform == "ios":"#)
        .replacen("          button \"Latest\"", divider, 1);
    let symbol = "button aria-label=\"Featured\" role=\"radio\" aria-checked=(!latest) press=choose(false):\n            image \"symbol:star\"";
    let plain = r#"button "Featured" role="radio" aria-checked=(!latest) press=choose(false)"#;
    let macos = FILTER
        .replace(APPLE, r#"if page.platform == "macos":"#)
        .replacen(plain, symbol, 1);
    for (source, own) in [(ios, "ios"), (macos, "macos")] {
        for host in HOSTS.map(Some).into_iter().chain([None]) {
            assert_eq!(refused(&source, host), [], "{host:?}: {source}");
        }
        let both = source.replace(&format!("if page.platform == \"{own}\":"), APPLE);
        for host in ["ios", "macos"] {
            let errors = refused(&both, Some(host));
            assert_eq!(errors.is_empty(), host == own, "{host}: {errors:?}");
        }
    }
}

/// Each line is for `own` alone, and `other` refuses it where it can run.
#[test]
fn an_arm_can_hold_what_only_its_host_draws() {
    for (own, other, line) in [
        (
            "ios",
            "web",
            "button aria-label=\"Close\" -exact-corner-style=\"circle\":\n          image \"symbol:close\"",
        ),
        (
            "ios",
            "web",
            "column id=\"word\" popover=\"auto\" position-area=\"inline-end\" navigationDetent=\"auto\":\n          text \"Word\"",
        ),
        (
            "web",
            "tvos",
            "list virtualized=true listStyle=\"none\" height=200:\n          view height=20\n          for word in [\"One\", \"Two\"] key=word:\n            text word",
        ),
        (
            "web",
            "ios",
            "textarea aria-label=\"Name\" placeholder=\"Name\" field-sizing=\"content\":\n          ::placeholder:\n            font-size=16",
        ),
        (
            "web",
            "ios",
            "input aria-label=\"Name\" placeholder=\"Name\":\n          ::placeholder:\n            font-size=\"0.9rem\"",
        ),
    ] {
        let app = |host: &str| {
            format!(
                "type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      button \"Word\" popovertarget=\"word\"
      if page.platform == \"{host}\":
        {line}
      else:
        text \"Other\" id=\"word\" popover=\"auto\"
"
            )
        };
        for host in [own, other] {
            assert_eq!(refused(&app(own), Some(host)), [], "{host}: {line}");
        }
        let errors = refused(&app(other), Some(other));
        let at = 8 + line.contains("font-size") as u32 * 2;
        assert_eq!((errors.len(), errors[0].0), (1, at), "{line}: {errors:?}");
    }
}
