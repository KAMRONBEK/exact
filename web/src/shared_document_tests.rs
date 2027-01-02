//! Later documents of a shared publication: each is projected for its own route only when
//! the split replaces its activation, and its handler census counts its own records.
use crate::census::PublicationWork;
use crate::{ColdEntries, Envelope, Measure};

/// Nine parameter shells share one URL module; `item` holds `body` beside its link to `about`.
fn shared(common: &str, body: &str) -> String {
    let extras: String = (0..8)
        .map(|i| format!("  extra{i} \"/extra{i}/:value{i}\" render=request\n"))
        .collect();
    format!(
        r#"routes nav
  home "/" render=build
  item "/items/:id" render=request
  about "/about" render=build
{extras}
component App
  state count = 0
  action increment
    count = count + 1
  action follow(url: string)
    nav = go(nav, url)
  view
    column navigationKey=top(nav).id.toString() navigate=follow
{common}      if top(nav).name == "home"
        link href=path("item", "one") testId="open"
          text "Open item"
      if top(nav).name == "item"
        text "Item" testId="item"
{body}        link href=path("about") testId="about-link"
          text "About"
      if top(nav).name == "about"
        text "About page marker" testId="about"
      text count.toString() testId="count"
"#
    )
}

fn publish(source: &str, cold: ColdEntries, work: PublicationWork) -> (Envelope, String) {
    let (_temp, mut build) = crate::regressions_tests::fixture(source);
    build.development = false;
    let result = crate::tests::build_with_work(&build, cold, Measure::ExactBrotli, work);
    let shell = std::fs::read_to_string(build.out.join("routes/1.html")).unwrap_or_default();
    (result, shell)
}

const BUTTON: &str = "      button press=increment testId=\"increment\"\n        text \"Add\"\n";

#[test]
fn a_shared_shell_styles_the_preferred_action_of_a_later_route() {
    let source = shared(BUTTON, "")
        .replace(
            "column navigationKey",
            "column accent-color=\"#245683\" navigationKey",
        )
        .replace(
            r#"text "About page marker" testId="about""#,
            r#"button "Open" commandfor="ask" command="show-modal"
        dialog id="ask" role="alertdialog" aria-label="Ready?"
          text "Please confirm."
          button "Save" commandfor="ask" command="close" -exact-return-presses="default""#,
        );
    let (result, shell) = publish(&source, ColdEntries::Automatic, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert!(result.result["regions"]["shared_url"].is_string());
    assert!(
        shell.contains(":where(button[data-exact-default])") && shell.contains("--exact-accent:")
    );
}

#[test]
fn a_shell_the_split_keeps_whole_keeps_every_route_view() {
    // Reading the stack needs the router, so the split keeps the item shell whole.
    let reads = "        text `${stack(nav).length}` testId=\"depth\"\n";
    let source = shared(BUTTON, reads);
    let (result, shell) = publish(&source, ColdEntries::CompareDeferred, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let regions = &result.result["regions"];
    assert!(regions["shared_url"].is_string(), "{regions}");
    assert!(regions["policies"].get("routes/1.html").is_none());
    assert!(regions["policies"].get("routes/3.html").is_some());
    assert!(
        shell.contains("About page marker"),
        "the kept shell lost about's view"
    );
    // Projected for its route alone, the kept shell would have no other route's view.
    let seed = PublicationWork {
        restrict_kept_documents: true,
        ..Default::default()
    };
    let (refused, _) = publish(&source, ColdEntries::CompareDeferred, seed);
    assert_eq!(refused.exit_code, 1);
    let message = format!("{:?}", refused.findings);
    assert!(
        message
            .contains("routes/1.html was projected for its route alone, but keeps its activation"),
        "{message}"
    );
    println!("seed refused: {message}");
}

#[test]
fn a_shared_document_counts_its_own_handlers() {
    let guarded = BUTTON
        .replace("      ", "        ")
        .replace("\"increment\"", "\"home-add\"");
    let common = format!("{BUTTON}      if top(nav).name == \"home\"\n{guarded}");
    let source = shared(&common, "");
    let (result, shell) = publish(&source, ColdEntries::Automatic, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let regions = &result.result["regions"];
    assert!(regions["shared_url"].is_string(), "{regions}");
    assert!(regions["policies"].get("routes/1.html").is_some());
    assert!(
        !shell.contains("home-add"),
        "the item shell carries home's button"
    );
    // The publication's records hold home's button, which the item shell does not emit
    // beside the common button and the navigate handler.
    let seed = PublicationWork {
        count_publication_handlers: true,
        ..Default::default()
    };
    let (refused, _) = publish(&source, ColdEntries::Automatic, seed);
    assert_eq!(refused.exit_code, 1);
    let message = format!("{:?}", refused.findings);
    assert!(
        message.contains("Handler census: 2 emitted, 3 recorded, 2 planned"),
        "{message}"
    );
    println!("seed refused: {message}");
}

#[test]
fn shared_routes_emit_component_buttons_and_slot_fills_only_at_their_calls() {
    let calls = r#"        Pair(hit=increment):
          button "A" press=increment
        Pair(hit=increment):
          button "B" press=increment
"#;
    let source = shared("", calls)
        + r#"component Pair:
  props:
    hit: action()
  slot
  view:
    column:
      button "Shared" press=hit
      children
"#;
    let (result, shell) = publish(&source, ColdEntries::Automatic, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let regions = &result.result["regions"];
    assert!(regions["shared_url"].is_string());
    let templates = &regions["templates"];
    assert_ne!(templates["item"], templates["extra0"]);
    assert_eq!(shell.matches("<button").count(), 4);
}

/// A split records where it will edit the script while it prints it, so whether a list is
/// shared has to be settled before the first of its readers is printed.
#[test]
fn split_documents_print_the_lists_that_their_derives_filter() {
    let table = |name: &str| {
        let items: Vec<_> = (0..8)
            .map(|i| format!("Icon(key=\"{i}\", name=\"{name}.symbol.{i}\")"))
            .collect();
        format!("fn {name}() -> Icon[] = [{}]\n", items.join(", "))
    };
    let read = |derive: &str, name: &str, test: &str| {
        format!(
            "  derive {derive} = {name}().filter(x => x.key {test} `${{count}}`).map(x => x.name).join(\",\")\n"
        )
    };
    let state = format!(
        "  state count = 0\n{}{}{}",
        read("a", "once", "=="),
        read("b", "often", "=="),
        read("c", "often", "!=")
    );
    let shown = "      text `${a} ${b} ${c}` testId=\"names\"\n      text `${c} ${b} ${a}`\n";
    let source = format!(
        "type Icon = {{ key: string, name: string }}\n{}{}{}",
        table("once"),
        table("often"),
        shared(&format!("{BUTTON}{shown}"), "").replace("  state count = 0\n", &state)
    );
    let (result, shell) = publish(&source, ColdEntries::CompareDeferred, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert!(result.result["regions"]["continuation"].is_string());
    assert_eq!(shell.matches("const $list").count(), 1, "{shell}");
    for name in ["once", "often"] {
        let quoted = format!("\"{name}.symbol.7\"");
        assert_eq!(shell.matches(&quoted).count(), 1, "{shell}");
    }
}
