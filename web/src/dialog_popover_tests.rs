//! The dialog transaction ships its popover stack only where a popover can be open when the
//! dialog opens (`popovers`): a node with a `popover`, or a fragment in a host's document.
use super::*;

/// Every spelling of the popover stack, as the helper and the turn hooks print it, with the fact
/// that admits it.
const GATED: (&str, [&str; 9]) = (
    "popovers",
    [
        "const pStack=new Map();",
        "addEventListener('beforetoggle',",
        "function prepareDialogs(o,p){",
        "document.querySelectorAll('[popover]:popover-open')",
        "function restoreDialogs(f,p){",
        "q.showPopover(",
        "_po=[]",
        "prepareDialogs(_d,_po)",
        "restoreDialogs(_df,_po)",
    ],
);

/// The spellings a script gets wrong against its fact: shipped while the fact is false, or
/// missing while it is true.
fn misplaced(script: &str, admitted: bool) -> Vec<&'static str> {
    GATED
        .1
        .into_iter()
        .filter(|spelling| script.contains(spelling) != admitted)
        .collect()
}

/// A dialog a refused turn can open, beside `view`.
fn source(view: &str) -> String {
    format!(
        "component App\n  state count = 0\n  action reveal\n    count = count + 1\n    showModal(\"confirm\")\n  view\n    column\n      button press=reveal testId=\"reveal\"\n        text \"Reveal\"\n      dialog id=\"confirm\" aria-label=\"Confirm\" max-width=\"none\" max-height=\"none\"\n        text \"Confirm\"\n{view}"
    )
}

fn published(source: &str, development: bool, fragment: Option<&str>) -> String {
    published_with(source, development, fragment, false)
}

fn published_with(
    source: &str,
    development: bool,
    fragment: Option<&str>,
    mounted_references: bool,
) -> String {
    let dir = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({
        "name": "Dialog popovers",
        "web_mounted_references": mounted_references,
        "app": {"id": "dev.exact.fixture.dialog-popovers", "name": "Dialog popovers"},
    });
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let result = crate::build(&crate::Build {
        app: dir.path().into(),
        out: dir.path().join("site"),
        development,
        fragment: fragment.map(Into::into),
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    std::fs::read_to_string(dir.path().join("site/index.html")).unwrap()
}

#[test]
fn only_a_preferred_alert_action_needs_return_handling() {
    let alert = r#"component App:
  view:
    dialog id="ask" role="alertdialog" aria-label="Ready?":
      text "Continue to the next page?"
      button "OK" commandfor="ask" command="close"
"#;
    let plain = published(alert, false, None);
    assert!(plain.contains("attr(aria-label)"));
    assert!(!plain.contains("data-exact-default"));
    assert!(!plain.contains("data-exact-inherit"));
    assert!(!plain.contains("<script"));
    assert!(plain.contains("44px"));
    for attr in [r#"closedby="any""#, r##"background-color="#123456""##] {
        let custom = alert.replace("dialog id", &format!("dialog {attr} id"));
        assert!(!published(&custom, false, None).contains("44px"));
    }
    let sheet = published(&alert.replace(r#" role="alertdialog""#, ""), false, None);
    assert!(!sheet.contains("attr(aria-label)"));
    let preferred = alert.replace(r#""OK""#, r#""OK" -exact-return-presses="default""#);
    let html = published(&preferred, false, None);
    assert!(html.contains(" data-exact-default"));
    assert!(html.contains("addEventListener('keydown'"));
}

#[test]
fn a_default_on_another_route_adds_no_styles_to_a_plain_alert() {
    let source = r##"routes nav:
  home "/" render=build
  edit "/edit" render=build
component App:
  view:
    column accent-color="#245683":
      if top(nav).name == "edit":
        dialog id="ask" role="alertdialog" aria-label="Ready?":
          text "Please confirm."
          button "Save" commandfor="ask" command="close" -exact-return-presses="default"
      else:
        dialog id="info" role="alertdialog" aria-label="Done":
          text "Saved."
          button "OK" commandfor="info" command="close"
"##;
    let build = |source: &str| {
        let (_dir, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        let result = crate::build(&request);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let read = |path: &str| std::fs::read_to_string(request.out.join(path)).unwrap();
        (read("index.html"), read("edit/index.html"))
    };
    let (home, edit) = build(source);
    assert!(edit.contains("button[data-exact-default]") && edit.contains("--exact-accent:"));
    let plain = source.replace(r#" -exact-return-presses="default""#, "");
    assert_eq!(home, build(&plain).0);
}

#[test]
fn dialogs_need_a_name_even_with_a_heading() {
    let source = r#"component App:
  view:
    main:
      dialog:
        h2 "Delete note?"
      column role="alertdialog" aria-label=" " title="  ":
        text "Save changes?"
      view role="DIALOG" aria-labelledby=""
      dialog role="alertdialog" gap=4:
        text "Discard changes?"
        button "Cancel"
      dialog aria-labelledby="heading":
        h2 "Settings" id="heading"
      dialog role="alertdialog":
        text "Remove item?"
        button "Cancel"
      dialog title=""
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    let mut lines = Vec::new();
    for finding in &findings {
        assert_eq!(finding.id, "web.input-invalid", "{finding:?}");
        assert!(finding.message.contains("accessible name"), "{finding:?}");
        assert!(finding.fixes[0].title.contains("aria-labelledby"));
        let range = finding.range.as_ref().unwrap();
        assert_eq!(range.file, "app.contract");
        assert_eq!(range.column, 7);
        lines.push(range.line);
    }
    lines.sort_unstable();
    assert_eq!(lines, [4, 6, 8, 9, 17], "{findings:?}");
}

#[test]
fn title_names_dialog_elements_and_roles() {
    let html = crate::expr_tests::build(
        r#"component App:
  view:
    main:
      dialog title="Account"
      view role="dialog" title="Settings"
      view role="alertdialog" title="Discard changes?"
      Panel(caption="Profile")
component Panel:
  props:
    caption: string
  view:
    dialog title=caption
"#,
    )
    .unwrap();
    for title in ["Account", "Settings", "Discard changes?", "Profile"] {
        assert!(html.contains(&format!(r#"title="{title}""#)), "{html}");
    }
}

#[test]
fn a_shared_dialog_reports_a_missing_name_once() {
    let source = r#"component App:
  view:
    main:
      Panel(caption="Account")
      Panel(caption="")
      Panel(caption=" ")
component Panel:
  props:
    caption: string
  view:
    dialog title=caption
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let findings = crate::check_source(&request.app.join("app.contract"), source);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0].message.contains("accessible name"));
    assert_eq!(findings[0].range.as_ref().unwrap().line, 11);
}

#[test]
fn dialog_names_can_follow_state() {
    let html = crate::expr_tests::build(
        r#"component App:
  state title = "Edit note"
  action rename:
    title = "New note"
  view:
    main:
      button "New" press=rename
      dialog aria-label=title
      view role="dialog" title=title
"#,
    )
    .unwrap();
    assert!(html.contains(r#"aria-label="Edit note""#));
    assert!(html.contains("'aria-label'"));
    assert!(html.contains(r#"title="Edit note""#));
    assert!(html.contains("'title'"));
}

#[test]
fn dialog_can_clear_both_browser_size_limits() {
    let page = published(&source(""), false, None);
    assert!(page.contains("max-width:none;"));
    assert!(page.contains("max-height:none;"));
}

#[test]
fn a_native_source_rectangle_needs_a_web_alternative() {
    let panel = source(r#"      column popover="auto" id="definition""#)
        .replace("testId=\"reveal\"", "id=\"page\"")
        .replace("showModal(\"confirm\")", r#"showPopover("definition", source="page", sourceRect=DOMRect(x=20, y=32, width=64, height=18))"#);
    let range = panel.replace(
        "sourceRect=DOMRect(x=20, y=32, width=64, height=18)",
        "selectionStart=2, selectionEnd=4",
    );
    let error = crate::expr_tests::build(&range).unwrap_err();
    assert!(
        error.contains("selectionStart") && error.contains("popovertarget"),
        "{error}"
    );
    let refusal = crate::expr_tests::build(&panel).unwrap_err();
    assert!(
        refusal.contains("sourceRect") && refusal.contains("popovertarget"),
        "{refusal}"
    );
}

#[test]
fn closed_popover_css_follows_the_elements_that_can_open() {
    // The surrounding view already has a flex column and a separate dialog.
    let page = |view| crate::expr_tests::build(&source(view)).unwrap();
    let menu = "[popover]:not(:popover-open){display:none!important}";
    let dialog = "[popover]:not(dialog[open],:popover-open){display:none!important}";
    assert!(!page(r#"      view popover="auto""#).contains("[popover]:not("));
    for view in [
        r#"      column popover="auto""#,
        r#"      text "Hint" popover="manual" line-clamp=2"#,
        r#"      if count > 0
        view popover="auto" display=(count == 1 ? "grid" : "flex")"#,
    ] {
        assert!(page(view).contains(menu), "{view}");
    }
    let mixed = r#"      column popover="auto"
      dialog popover="manual" aria-label="Edit""#;
    assert!(page(mixed).contains(dialog));
}

/// An inline display would show a closed dialog. A `scroll` alone in a dialog gives it a display
/// on native hosts only.
#[test]
fn a_closed_dialog_with_its_own_display_stays_hidden() {
    let rule = "dialog:not([open],:popover-open){display:none!important}";
    let page = |attributes: &str| {
        let view = format!(
            "      dialog id=\"edit\" aria-label=\"Edit\"{attributes}\n        scroll height=\"100%\"\n          text \"Edit\"\n"
        );
        published(&source(&view), false, None)
    };
    assert!(!page("").contains(rule));
    for display in [r#""flex""#, r#"(count == 1 ? "grid" : "flex")"#] {
        assert!(
            page(&format!(" display={display}")).contains(rule),
            "{display}"
        );
    }
    // A page without script never opens its dialog.
    let still = "component App\n  view\n    dialog aria-label=\"Edit\" display=\"flex\"\n      text \"Edit\"\n";
    assert!(crate::expr_tests::build(still).unwrap().contains(rule));
}

#[test]
fn a_plain_static_popover_needs_no_visibility_rule() {
    let html =
        crate::expr_tests::build("component App\n  view\n    view popover=\"auto\"\n").unwrap();
    assert!(html.contains("popover=\"auto\""));
    assert!(!html.contains("<script") && !html.contains("[popover]:not("));
}

#[test]
fn a_windowed_popover_needs_the_rule_only_when_the_row_sets_display() {
    for (row, block) in [
        ("view", false),
        (r#"link href="https://example.org/""#, true),
    ] {
        let html = crate::expr_tests::build(&format!(
            r#"component App
  view
    list virtualized=true height=100
      for i in range(10) key=i
        {row} popover="auto" height=20
          text i.toString()
"#
        ))
        .unwrap();
        assert!(html.contains("window-rail") && html.contains("popover=\"auto\""));
        assert_eq!(html.contains("display:block;"), block, "{row}");
        assert_eq!(html.contains("[popover]:not("), block, "{row}");
    }
}

#[test]
fn a_managed_preview_supplies_display_on_a_popover() {
    let html = crate::expr_tests::build(
        r#"component App
  state count = 0
  action loaded
    count = count + 1
  view
    iframe src="https://preview.example.org/" sandbox="allow-scripts" title="Preview" popover="manual" load=loaded
"#,
    )
    .unwrap();
    assert!(html.contains("<exact-preview") && html.contains("display:inline-block"));
    assert!(html.contains("[popover]:not(:popover-open){display:none!important}"));
}

/// A dialog page with no popover ships none of the stack, nor does one whose menu is not a
/// popover; a `popover` on any node, or a fragment build, ships all of it, in release and
/// development.
#[test]
fn seeded_popover_stack_ships_only_with_a_popover_source() {
    let bare = source("");
    let pages = [
        (bare.clone(), None, false),
        // A menu is in the top layer only as a popover.
        (
            source("      column role=\"menu\"\n        text \"Menu\"\n"),
            None,
            false,
        ),
        (
            source("      column popover=\"auto\" role=\"menu\"\n        text \"Menu\"\n"),
            None,
            true,
        ),
        (bare, Some("embed"), true),
    ];
    for (source, fragment, admitted) in &pages {
        let compiled = contract::compile(source).unwrap();
        let plan = Plan::new(&compiled);
        assert!(transactional(&plan), "{source}");
        assert_eq!(popovers(&plan, fragment.is_some()), *admitted, "{source}");
        for development in [false, true] {
            let html = published(source, development, *fragment);
            assert_eq!(
                misplaced(&html, *admitted),
                Vec::<&str>::new(),
                "{} {source} {fragment:?} development={development}",
                GATED.0
            );
        }
    }
}

/// The same check refuses the stack forced onto a page without a popover, and the stack
/// dropped from a page with one, through the hooks and helper a page's script is written from.
#[test]
fn seeded_popover_stack_refuses_a_forced_fact() {
    let script = |source: &str, popovers: bool| {
        let compiled = contract::compile(source).unwrap();
        let plan = Plan::new(&compiled);
        let template = turn_template(&plan, include_str!("mutation.js"), popovers).unwrap();
        wire(&plan, template, false, popovers, false, Default::default()).unwrap()
    };
    let bare = source("");
    let menu = source("      column popover=\"auto\" role=\"menu\"\n        text \"Menu\"\n");
    assert_eq!(misplaced(&script(&bare, false), false), Vec::<&str>::new());
    assert_eq!(misplaced(&script(&menu, true), true), Vec::<&str>::new());
    // Seed: the stack emitted on a popover-free page.
    assert_eq!(misplaced(&script(&bare, true), false), GATED.1);
    // Seed: the stack dropped from a page with a popover.
    assert_eq!(misplaced(&script(&menu, false), true), GATED.1);
}

/// A component that receives its dialog's id as a prop closes the dialog with the folded constant,
/// as it opens it.
#[test]
fn a_prop_dialog_id_folds_for_close_as_for_show_modal() {
    let page = published(
        "component App\n  view\n    Confirm(id=\"confirm\")\ncomponent Confirm\n  props\n    id: string\n  action open\n    showModal(id)\n  action dismiss\n    close(id)\n  view\n    column\n      button press=open\n        text \"Open\"\n      dialog id=id aria-label=\"Confirm\"\n        button press=dismiss\n          text \"Close\"\n",
        false,
        None,
    );
    assert!(page.contains("[openBrowserDialog,\"confirm\"]"));
    assert!(page.contains("[closeBrowserDialog,\"confirm\"]"));
}

/// Only a page with a bound dialog ships the close counter and the fresh opening. The first two
/// spellings need the binding alone, the last also needs an exit animation.
#[test]
fn a_page_without_a_bound_dialog_omits_its_script() {
    let page = |bind: &str, open: &str, exit: &str, development| {
        published(
            &format!(
                "keyframes out:\n  to opacity=0\n\ncomponent App:\n  state pending: string? = none\n  state closed = false\n  action ask:\n    pending = some(\"A\")\n{open}  action dismiss:\n    pending = none\n    close(\"remove\")\n  action finish:\n    closed = true\n  view:\n    column:\n      button \"Ask\" press=ask\n      dialog id=\"remove\"{bind} close=finish aria-label=\"Remove\"{exit}:\n        button \"Dismiss\" press=dismiss\n"
            ),
            development,
            None,
        )
    };
    let shipped = |page: &str| {
        ["newState==='closed'", "const replaced=", "endBoundExit"]
            .map(|spelling| page.contains(spelling))
    };
    let exit = " -exact-exit-animation=\"out 40ms linear both\"";
    for development in [false, true] {
        let open = "    showModal(\"remove\")\n";
        assert_eq!(shipped(&page("", open, "", development)), [false; 3]);
        assert_eq!(shipped(&page("", open, exit, development)), [false; 3]);
        assert_eq!(
            shipped(&page(" bind=pending", "", "", development)),
            [true, true, false]
        );
        assert_eq!(
            shipped(&page(" bind=pending", "", exit, development)),
            [true; 3]
        );
    }
}

#[test]
fn only_a_dialog_with_copies_ships_the_copy_lookup() {
    let card = "component Card
  state pending: string? = none
  action ask
    pending = some(\"a\")
  action finish
    pending = none
  view
    column
      button \"Ask\" press=ask
      dialog id=\"remove\" bind=pending close=finish aria-label=\"Remove\"
        button \"Cancel\" commandfor=\"remove\" command=\"close\"
";
    for (cards, copied) in [(1, false), (2, true)] {
        let source = format!(
            "component App\n  view\n    column\n{}{card}",
            "      Card()\n".repeat(cards)
        );
        for development in [false, true] {
            let html = published_with(&source, development, None, true);
            let page = format!("{cards} copies, development {development}");
            assert_eq!(html.contains("data-exact-copy"), copied, "{page}");
            assert_eq!(html.contains("exactCopy"), copied, "{page}");
            assert_eq!(html.contains("id=\"remove\""), !copied, "{page}");
        }
    }
}

#[test]
fn a_close_command_names_the_dialog_of_the_component_that_wrote_it() {
    let source = "component App
  state pending: string? = none
  action stop
    close(\"remove\")
  view
    dialog id=\"remove\" bind=pending aria-label=\"Outer\"
      Child(stop=stop)
component Child
  props
    stop: action
  state pending: string? = none
  action both
    stop()
  action own
    close(\"remove\")
  view
    dialog id=\"remove\" bind=pending aria-label=\"Inner\"
      button \"Stop\" press=stop
      button \"Both\" press=both
      button \"Own\" press=own
";
    for development in [false, true] {
        let html = published_with(source, development, None, true);
        let closes = |site: usize| {
            let command = format!("[mountedDialog,['close',\"remove\",{site}],k]");
            html.matches(&command).count()
        };
        assert_eq!([closes(0), closes(1)], [2, 1], "development {development}");
    }
}

/// A release shortens what `stop` does first, so its command moves. The page of a site with its
/// own data and the pages that threads write still find the component that wrote the command.
#[test]
fn a_command_that_moves_in_a_release_keeps_the_dialog_of_its_author() {
    let source = |routes: usize, data: bool| {
        let paths: String = (1..routes)
            .map(|n| format!("  r{n} \"/r{n}\" render=build\n"))
            .collect();
        let (posts, latest, count) = if data {
            (
                "type Post = { id: number }\nsource posts() -> Post[]:\n  url \"https://api.example/posts\"\n",
                "  resource latest = posts() as shape Post[] else empty()\n",
                "          text `${latest.length}`\n",
            )
        } else {
            ("", "", "")
        };
        format!(
            r#"{posts}routes nav:
  home "/" render=build
{paths}component App:
  state pending: string? = none
  state n = 0
  derive size = "tiny"
{latest}  action stop:
    n = size == "tiny" ? 1 : 2
    close("remove")
  view:
    main:
      if top(nav).name == "home":
        column:
{count}          text `${{n}}`
          dialog id="remove" bind=pending aria-label="Outer":
            Child(stop=stop)
      else:
        text "Other"
component Child:
  props:
    stop: action
  state pending: string? = none
  action own:
    close("remove")
  view:
    dialog id="remove" bind=pending aria-label="Inner":
      button "Stop" press=stop
      button "Own" press=own
"#
        )
    };
    for (routes, data) in [(2, false), (2, true), (16, false)] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&source(routes, data));
        request.development = false;
        let manifest = request.app.join("app.json");
        let mut app: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        app["web_mounted_references"] = true.into();
        std::fs::write(manifest, app.to_string()).unwrap();
        let mut census = crate::census::Census::default();
        let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
        work.available_threads = Some(4);
        let prepared = crate::prepare_recorded(&request, &mut census).unwrap();
        let html = std::str::from_utf8(&prepared.files["index.html"]).unwrap();
        let commands = html.split("[mountedDialog,['close',\"remove\",").skip(1);
        let sites: std::collections::BTreeSet<_> =
            commands.map(|rest| rest.split(']').next()).collect();
        // One close is of the outer dialog and one of the inner.
        assert_eq!(sites.len(), 2, "{routes} routes, data {data}: {sites:?}");
    }
}

/// One dialog asks about any row of a list. The button can be in the row's own component, and the
/// dialog in the arm or the row that holds the list. A dialog that can be absent stays refused.
#[test]
fn one_dialog_serves_the_rows_of_a_list_beside_it() {
    const OPENED: &str = "[openBrowserDialog,\"remove\"";
    let build = |bound: bool, list: &str, view: &str| {
        let (state, ask, bind) = if bound {
            (
                "state who: string? = none",
                "who = some(name)",
                " bind=who close=gone",
            )
        } else {
            (
                "state who = \"\"",
                "who = name\n    showModal(\"remove\")",
                "",
            )
        };
        let view = view.replace("LIST", list).replace("BIND", bind);
        let source = format!(
            r#"component App:
  state shown = true
  view:
    column:
      if shown:
        People()
component People:
  state people = ["Ada", "Bo"]
  state ready = true
  {state}
  action ask(name: string):
    {ask}
  action gone:
    ready = true
  view:
    column:
{view}
component Person(name: string, ask: action(string)):
  view:
    button `Remove ${{name}}` press=ask(name)
"#
        );
        let manifest = r#"{"app":{"id":"dev.exact.fixture.rows","name":"Rows"}}"#;
        let (dir, result) = crate::tests::build_app(manifest, &source, false);
        let page = std::fs::read_to_string(dir.path().join("out/index.html"));
        let findings: Vec<_> = (result.findings.iter())
            .map(|f| f.message.clone())
            .collect();
        (page.unwrap_or_default(), findings)
    };
    let dialog = "dialog id=\"remove\"BIND aria-label=\"Remove?\":\n";
    let cancel = "button \"Cancel\" commandfor=\"remove\" command=\"close\"\n";
    let beside =
        format!("      for p in people key=p:\n        LIST\n      {dialog}        {cancel}");
    let within = format!(
        "      for team in [\"A\", \"B\"] key=team:\n        column:\n          for p in people key=p:\n            LIST\n          {dialog}            {cancel}"
    );
    let apart = format!(
        "      for p in people key=p:\n        LIST\n      if ready:\n        {dialog}          {cancel}"
    );
    for list in ["button p press=ask(p)", "Person(name=p, ask=ask)"] {
        for bound in [false, true] {
            let (page, findings) = build(bound, list, &beside);
            assert!(findings.is_empty(), "{list}, {bound}: {findings:?}");
            assert!(page.contains(OPENED), "{list}, {bound}");
        }
        let (page, findings) = build(false, list, &within);
        assert!(findings.is_empty(), "{list}: {findings:?}");
        assert!(page.contains("[openBrowserDialog,\"remove@"), "{list}");
        let (_, findings) = build(false, list, &apart);
        assert!(
            findings[0].contains("outside the handler's dialog copy"),
            "{list}: {findings:?}"
        );
    }
}

/// In a row, an action that a parent passes down opens the parent's dialog, also when the child has
/// one with the same id.
#[test]
fn a_passed_action_opens_the_dialog_of_its_author_in_a_row() {
    let source = r#"component App:
  view:
    column:
      for team in ["Red", "Blue"] key=team:
        Outer()
component Outer:
  action ask:
    showModal("remove")
  view:
    column:
      Inner(ask=ask)
      dialog id="remove" aria-label="Outer":
        text "Outer"
component Inner(ask: action):
  action own:
    showModal("remove")
  view:
    column:
      button "Ask" press=ask
      button "Own" press=own
      dialog id="remove" aria-label="Inner":
        text "Inner"
"#;
    let page = published(source, false, None);
    let opened: std::collections::BTreeSet<_> =
        (page.split("[openBrowserDialog,\"remove@").skip(1))
            .map(|rest| rest.split(':').next())
            .collect();
    assert_eq!(opened.len(), 2, "{opened:?}");
}

/// Each page has another handler that needs `attachEvent`, where the early opening is told. The
/// two pages share one build, and each holds the view of the other.
#[test]
fn only_a_page_with_a_popover_that_hears_toggle_tells_an_early_opening() {
    let pages = |route: &str, element: &str| {
        let source = format!(
            r#"routes nav:
  home "/" render=build
  other "/other" render=build
component App:
  state seen = ""
  action toggled(e: ToggleEvent):
    seen = e.newState
  action down:
    seen = "down"
  view:
    column:
      text seen pointerdown=down
      if top(nav).name == "{route}":
        {element}
          text "Item"
      else:
        text "Beside"
"#
        );
        let manifest = r#"{"name":"Menu","app":{"id":"dev.exact.fixture.menu","name":"Menu"}}"#;
        let (dir, result) = crate::tests::build_app(manifest, &source, false);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        ["index.html", "other/index.html"].map(|file| {
            let html = std::fs::read_to_string(dir.path().join("out").join(file)).unwrap();
            assert!(html.contains("function attachEvent("), "{file}: {element}");
            html.contains("newState:'open',stopPropagation")
        })
    };
    let menu = r#"column id="menu" popover="auto" toggle=toggled:"#;
    assert_eq!(pages("home", menu), [true, false]);
    assert_eq!(pages("other", menu), [false, true]);
    let silent = r#"column id="menu" popover="auto":"#;
    let details = "details open=(seen == \"open\") toggle=toggled:\n          summary \"More\"";
    assert_eq!([silent, details].map(|e| pages("home", e)), [[false; 2]; 2]);
}
