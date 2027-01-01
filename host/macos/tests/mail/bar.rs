//! Navigation bar visibility and grouped actions in AppKit (LLP 1252 D3).
use super::exercise_list_fixture;

#[test]
fn only_the_header_segments_take_square_symbols_beside_text() {
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let tabs = include_str!("tab-symbols.contract");
    let list = r#"row role="tablist" aria-label="Show":"#;
    let second = r#"row role="tablist":
              button "One" role="tab" press=pick("one")
            row role="tablist":"#;
    for other in ["row:", second] {
        std::fs::write(&path, tabs.replace(list, other)).unwrap();
        let Err(errors) = contract::compile_path_ported_for_target(&path, "macos") else {
            panic!("accepted a square symbol outside the header segments: {other}");
        };
        assert_eq!(errors[0].id, "lower-button-style-attr", "{errors:?}");
        assert!(errors[0].message.contains("font-size"), "{errors:?}");
    }
}

#[test]
#[ignore = "reads symbol sizes from a header in an AppKit window"]
fn header_tab_symbol_sizes() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "TabSymbols",
            include_str!("tab-symbols.contract"),
            include_str!("TabSymbolsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "pushes pages that hide the navigation bar in an AppKit window"]
fn a_hidden_bar_removes_back_from_the_toolbar() {
    exercise_list_fixture(
        false,
        "Chromeless",
        include_str!("chromeless.contract"),
        include_str!("ChromelessWindow.swift"),
    );
}

#[test]
#[ignore = "pushes a fullscreen review in one of two AppKit windows"]
fn fullscreen_review_releases_the_empty_toolbar() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Review",
            include_str!("review.contract"),
            include_str!("ReviewWindow.swift"),
        );
    }
}

#[test]
fn only_a_fullscreen_page_can_release_the_reserved_toolbar() {
    let review = include_str!("review.contract");
    let pushed = review.replace(" fullscreen", "");
    let mut config = exact_macos::MacosAppConfig::defaults_for("Review");
    for (source, linked) in [
        (review.to_owned(), true),
        (review.replace(r#" navigationBar="none""#, ""), false),
        (pushed.clone(), false),
        (
            pushed.replace("inset=0", r#"inset=0 navigationPresentation="fullscreen""#),
            true,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        for (hidden, buttons) in [(false, true), (true, true), (true, false)] {
            config.window.hidden_title = hidden;
            config.window.traffic_lights = buttons;
            let selected = exact_macos::select::select_for_plan(&plan, &config, true);
            let (_, swift) = exact_macos::build::emit_links(&selected);
            assert_eq!(
                swift.contains("restoreWindowToolbar"),
                hidden && buttons && linked,
                "{source}"
            );
        }
    }
}

fn follow(case: &str, contract: &str, steps: &str) {
    let window = include_str!("BarSteps.swift");
    exercise_list_fixture(
        false,
        case,
        contract,
        &format!("private let steps: [(String, [String]?)] = {steps}\n{window}"),
    );
}

#[test]
#[ignore = "opens a split inside a tab beside a leading search field"]
fn every_page_hides_back_in_a_tabbed_split() {
    follow(
        "BarTabs",
        include_str!("bar-tabs.contract"),
        r#"[
          ("folder", ["Back", "Search"]),
          ("bare", ["Back", "Search"]),
          ("back", ["Back", "Search"]),
          ("quiet", nil),
          ("bare", nil),
          ("info", nil),
          ("back", nil),
          ("auto", ["Back"]),
          ("back", nil),
          ("back", nil),
          ("compose", nil),
          ("step", nil),
          ("sheet-bar", ["Back"]),
          ("sheet-bar", nil),
        ]"#,
    );
}

#[test]
#[ignore = "mounts only the current page in an AppKit window"]
fn the_only_mounted_page_decides_back() {
    follow(
        "BarSingle",
        include_str!("bar-single.contract"),
        r#"[("next", nil), ("next", nil), ("bar", ["Back"]), ("bar", nil), ("back", nil)]"#,
    );
}

#[test]
fn only_an_app_that_can_hide_its_bar_links_the_rule() {
    let config = exact_macos::MacosAppConfig::defaults_for("Bar");
    for (bar, linked) in [
        (r#"navigationBar="none""#, true),
        (r#"navigationBar=(bare ? "none" : "auto")"#, true),
        (r#"navigationBar=(bare ? "auto" : "transparent")"#, false),
        (r#"navigationBar=mode"#, false),
        (r#"navigationBar=plain"#, false),
        (r#"navigationBar=alternate"#, true),
        (r#"navigationBar="auto""#, false),
        (r#"navigationScroll="rows""#, false),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
component App:
  state bare = true
  state mode = "auto"
  state alternate = "transparent"
  state plain = "auto"
  state saved = ""
  action change:
    let before = plain
    plain = "transparent"
    saved = before
  action toggle:
    mode = bare ? "auto" : "transparent"
    alternate = bare ? "none" : "transparent"
    bare = !bare
  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` {bar}:
          scroll id="rows" height=80:
            button "Bar" press=toggle
            button saved press=change
"#
        ))
        .unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        assert!(selected.nav_chrome, "{bar}");
        let (_, swift) = exact_macos::build::emit_links(&selected);
        assert_eq!(swift.contains("let modes = pages"), linked, "{bar}");
    }
}

#[test]
#[ignore = "resizes a reading toolbar in an AppKit window"]
fn named_header_actions() {
    let picker = include_str!("ShareWindow.swift");
    let picker = picker
        .split_once("extension ExactMacAppDelegate")
        .unwrap()
        .0;
    let window = include_str!("HeaderActionsWindow.swift");
    exercise_list_fixture(
        false,
        "HeaderActions",
        include_str!("header-actions.contract"),
        &format!("{picker}{window}"),
    );
}

const READING_MENUS: &str = r#"component App:
  state resets = 0
  state named = true
  action ungroup:
    named = false
  action resetSize:
    resets = resets + 1
  action other:
    resets = -1
  view:
    column:
      button "Format" -exact-menu="menu(Reading)" popovertarget="format"
      button "Tools" -exact-menu="status" popovertarget="format"
      button "Article" contextPopover="format" testId="article" press=other
      column id="format" popover="auto" role="menu":
        row role="group" aria-label=(named ? "Text size" : ""):
          button "Smaller" disabled=true press=other
          button "Reset" appearance="none" disabled=(named && resets >= 3) press=resetSize
          button "Larger" disabled=(named && resets >= 3) press=other
        row role="group" aria-label="Blocked":
          button "Off" pointer-events="none" press=other
        row role="group" aria-label="Empty" width=0 height=0:
          button "No box" press=other
        row role="group" aria-label="Inert" inert=true:
          button "Unavailable" press=other
        button "Done" press=other
      button "Ungroup" testId="ungroup" press=ungroup
      text resets testId="resets"
"#;

#[test]
#[ignore = "presses named groups in native AppKit menus"]
fn named_menu_actions() {
    exercise_list_fixture(
        false,
        "ReadingMenus",
        READING_MENUS,
        include_str!("ReadingMenusWindow.swift"),
    );
}

#[test]
fn group_presenters_link_independently() {
    let config = exact_macos::MacosAppConfig::defaults_for("HeaderActions");
    let status = READING_MENUS
        .replace(r#" -exact-menu="menu(Reading)""#, "")
        .replace(r#" contextPopover="format""#, "");
    let one = |row: &str, body: &str| {
        format!(
            r#"routes nav:
  home "/"
component App:
  state on = true
  action toggle:
    on = !on
  view:
    column navigationKey="1":
      header:
        h1 "Article"
        row role={row} aria-label="Group":
          {body}
"#
        )
    };
    let group = |body: &str| one(r#""group""#, body);
    let named = group(r#"button "Add" press=toggle"#);
    for (source, header, menu) in [
        (named.clone(), true, false),
        (named.replace("aria-label", "title"), false, false),
        (named.replace("row role", "column role"), false, false),
        (status, false, true),
        (
            group(r#"button "Radio" role="menuitemradio" aria-checked=on press=toggle"#),
            false,
            false,
        ),
        (
            group("text \"Count\"\n          button \"Add\" press=toggle"),
            false,
            false,
        ),
        (
            one(
                r#"(on ? "group" : "none")"#,
                r#"button "Bare" appearance="none" press=toggle"#,
            ),
            true,
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        let (_, swift) = exact_macos::build::emit_links(&selected);
        assert_eq!(swift.contains("NSToolbarItemGroup("), header, "{source}");
        assert_eq!(
            swift.contains("func macButtonGroup("),
            header || menu,
            "{source}"
        );
        assert!(!swift.contains("MacSavedToolbar"));
    }
}

#[test]
#[ignore = "opens a titled sheet above a standard AppKit toolbar"]
fn automatic_toolbar_keeps_the_presenting_title() {
    let source = include_str!("title.contract").replace(r#""clear""#, r#""auto""#);
    exercise_list_fixture(
        false,
        "AutoTitle",
        &source,
        include_str!("TitleWindow.swift"),
    );
}

#[test]
#[ignore = "scrolls a reading page and presents a sheet in one of two AppKit windows"]
fn clear_toolbar_follows_the_reading_page() {
    exercise_list_fixture(
        false,
        "Paper",
        include_str!("paper.contract"),
        include_str!("PaperWindow.swift"),
    );
}

#[test]
#[ignore = "shows a native title in place of a wordmark in one of two AppKit windows"]
fn clear_toolbar_shows_the_detail_title() {
    let source = include_str!("paper.contract").replace(
        r#"h2 "Library""#,
        r#"row:
          image "assets/sender.png" alt=""
          h2 "Library""#,
    );
    exercise_list_fixture(
        false,
        "PaperTitle",
        &source,
        include_str!("PaperWindow.swift"),
    );
}

#[test]
#[ignore = "checks which clear pages show the window title in AppKit"]
fn clear_toolbar_respects_the_document_and_title_items() {
    exercise_list_fixture(
        false,
        "Title",
        include_str!("title.contract"),
        include_str!("TitleWindow.swift"),
    );
}

#[test]
fn only_a_possible_clear_bar_links_the_window_appearance() {
    let config = exact_macos::MacosAppConfig::defaults_for("Paper");
    let check = |source: &str, clear, presenter| {
        let plan = contract::compile(source).unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        let (header, swift) = exact_macos::build::emit_links(&selected);
        let flags = selected.archive_plan.product_rustflags();
        let lookup = "exact_mac_presenter_title";
        assert_eq!(swift.contains("applyClearToolbar"), clear, "{source}");
        assert_eq!(swift.contains("macPresenterTitle"), presenter, "{source}");
        assert_eq!(swift.contains(lookup), presenter, "{source}");
        assert_eq!(header.contains(lookup), presenter, "{source}");
        assert_eq!(flags.contains(&lookup), presenter, "{source}");
        selected
    };
    for (bar, linked) in [
        (r#""clear""#, true),
        (r#"(saved ? "auto" : "clear")"#, true),
        (r#"(saved ? "opaque" : "transparent")"#, false),
        (r#""auto""#, false),
    ] {
        let source = include_str!("paper.contract").replace(r#""clear""#, bar);
        check(&source, linked, true);
    }
    let page = include_str!("paper.contract").replace("modal Notes", "Notes");
    let selected = check(&page, true, false);
    assert!(selected.document_head && !selected.route_sheets);

    let source = include_str!("paper.contract").replace("      head title=\"Notes\"\n", "");
    for smoothing in ["", r#" -webkit-font-smoothing="auto""#] {
        let page = source.replace(
            "testId=\"scroll\"",
            &format!("testId=\"scroll\"{smoothing}"),
        );
        let selected = check(&page, true, false);
        assert_eq!(selected.scene_admission, !smoothing.is_empty());
    }
}

#[test]
#[ignore = "edits a search and toggles an inspector in an offscreen AppKit window"]
fn window_commands_follow_the_inspector_and_keep_search_editing() {
    let guide = include_str!("../../../../docs/site/pages/platforms/macos.md");
    let (_, section) = guide
        .split_once("### Let people arrange the window's toolbar")
        .unwrap();
    let (_, app) = section.split_once("```contract app.contract\n").unwrap();
    let (source, _) = app.split_once("```").unwrap();
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ToolbarInspector",
            source,
            include_str!("ToolbarInspectorWindow.swift"),
        );
    }
}

#[test]
#[ignore = "opens Customize Toolbar on two pages of an offscreen AppKit window"]
fn the_default_set_is_the_toolbar_that_a_reset_leaves() {
    exercise_list_fixture(
        false,
        "ToolbarDefaults",
        include_str!("toolbar-defaults.contract"),
        include_str!("ToolbarDefaultsWindow.swift"),
    );
}

#[test]
#[ignore = "changes the toolbar display mode and reopens the AppKit window"]
fn toolbar_labels_follow_the_saved_choice() {
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state mode = "pending"
  state paused = false
  state visible = false
  action reveal:
    visible = true
  action toggle:
    paused = !paused
  action report(value: string):
    mode = value
  action next:
    nav = push(nav, "/detail")
  view:
    main navigationKey=`${top(nav).id}`:
      row role="toolbar" toolbarPlacement="window" id="study" value="both" change=report inert=paused:
        button id="archive" press=next display=(visible ? "flex" : "none"):
          image "symbol:sf/archivebox" width=18 height=18
          text "Archive"
        button "Review" id="review" press=next display=(visible ? "flex" : "none")
      button "Reveal" press=reveal testId="reveal"
      button "Open" commandfor="cover" command="show-modal" testId="open"
      dialog id="cover" aria-label="Cover" width=280 height=180:
        button "Done" commandfor="cover" command="close" testId="done"
      list virtualized=true estimated-item-height=20 width=200 height=40:
        for item in ["One", "Two"] key=item:
          text item height=20
      text mode testId="mode"
      button "Toggle" press=toggle testId="toggle"
      text (paused ? "paused" : "active") testId="status"
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 e.name
          button "Detail" press=next testId="next"
"#;
    let steps = include_str!("ToolbarLabelsWindow.swift");
    let usual = source.replace(r#" value="both""#, "");
    for (worker, app) in [(true, source), (false, usual.as_str())] {
        let home = exercise_list_fixture(worker, "ToolbarLabels", app, steps);
        super::run_window(
            &home,
            "ListToolbarLabels",
            ["--exact-background", "--restored"],
        );
    }
}
