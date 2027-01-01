//! Bounded mail workload for the production AppKit presenter (LLP 1252).
mod bar;
mod blank;
pub(super) mod clipboard;
mod dialog;
mod disclosure;
mod double_click;
mod drawn_pictures;
mod exercise;
mod file_drop;
mod fonts;
mod inspector;
mod interrupted;
mod kept;
mod leaves;
mod list_keys;
mod live;
mod load;
mod network;
mod placement;
mod probe;
mod restore_windows;
mod retained;
mod scroll_actions;
mod selection;
mod smoothing;
mod store;
mod text_label;
mod type_options;
mod unbound;
mod video;
mod zoom;

use super::*;
use exact_engine_api::Reply;
use exact_plan::Value;
pub(super) use exercise::exercise_list_fixture;
use exercise::exercise_mail;
use inspector::exercise_inspector;
use list_keys::exercise_keys;
pub(super) use live::{live_bridge, live_entry, window_input};
use scroll_actions::exercise_scroll_actions;
pub(super) use selection::seed;

fn fetch(store: &mut store::Store, split: usize, start: usize) -> Vec<Value> {
    let args = Value::list(vec![
        Value::Number(split as f64),
        Value::Number(start as f64),
    ]);
    let Reply::Called(Ok(bytes)) = store.call("mailWindow", &args.to_bytes()) else {
        panic!("mail window call failed")
    };
    let Value::List(rows) = Value::from_bytes(&bytes).unwrap() else {
        panic!()
    };
    rows.to_vec()
}

fn valid_page(rows: &[Value], first: usize) -> bool {
    rows.len() == 200
        && rows.iter().enumerate().all(|(i, row)| {
            let Value::Record(fields) = row else {
                return false;
            };
            fields.first() == Some(&Value::Number((first + i) as f64))
        })
}

#[test]
fn seeded_missing_reordered_and_stale_thread_windows_are_rejected() {
    let mut store = store::Store::open(PathBuf::new()).unwrap();
    let inbox = fetch(&mut store, 0, 0);
    assert!(valid_page(&inbox, 0));
    assert!(!valid_page(&inbox[..199], 0));
    let mut other = fetch(&mut store, 1, 49_800);
    assert!(valid_page(&other, 99_800));
    assert!(!valid_page(&other, 0));
    other.swap(0, 1);
    assert!(!valid_page(&other, 99_800));
}

#[test]
fn ibex_returns_the_same_bounded_pages_as_the_store() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = workspace_root().join("host/macos/tests/mail");
    let (plan, _) = exact_macos::build::compile_app_plan(&app).unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::copy(app.join("ibex.ts"), dir.path().join("app.ts")).unwrap();
    let config = exact_macos::MacosAppConfig::defaults_for("MailBench");
    let bytes = exact_macos::calls::compile(&plan, dir.path(), &config, false, true)
        .unwrap()
        .unwrap();
    let mut ibex =
        exact_js_ibex::IbexAppCarrier::from_bytes(&plan.encode(), bytes, Default::default())
            .unwrap();
    let mut store = store::Store::open(PathBuf::new()).unwrap();
    for (split, offset) in [(0, 0), (1, 49_800), (1, 0), (0, 49_800), (0, 0)] {
        let args = Value::list(vec![
            Value::Number(split as f64),
            Value::Number(offset as f64),
        ]);
        let (page, _) = ibex.invoke_bytes("mailWindow", &args.to_bytes()).unwrap();
        let expected = Value::list(fetch(&mut store, split, offset));
        assert!(
            Value::from_bytes(&page).unwrap() == expected,
            "stale or malformed page at {split}/{offset}"
        );
    }
}

#[test]
#[ignore = "builds and exercises an optimized AppKit mailbox on macOS"]
fn bounded_mail_on_appkit() {
    exercise_mail(false);
}

#[test]
#[ignore = "builds the same mailbox with an Ibex TypeScript provider"]
fn ibex_mail_on_appkit() {
    exercise_mail(true);
}

#[test]
#[ignore = "exercises scroll callbacks and pagination on the AppKit worker"]
fn scroll_actions_on_appkit() {
    exercise_scroll_actions(true);
}

#[test]
#[ignore = "checks the same callbacks with the worker disabled"]
fn scroll_actions_on_main() {
    exercise_scroll_actions(false);
}

#[test]
#[ignore = "exercises AppKit route changes, Back and toolbar insets on the worker"]
fn list_navigation_on_appkit() {
    exercise_list_navigation(true);
}

#[test]
#[ignore = "checks list navigation with the worker disabled"]
fn list_navigation_on_main() {
    exercise_list_navigation(false);
}

#[test]
#[ignore = "exercises AppKit list windows and sibling wakeups on the worker"]
fn list_windows_on_appkit() {
    exercise_windows(true);
}

fn exercise_windows(worker: bool) {
    let home = exercise_list_fixture(
        worker,
        "Windows",
        include_str!("windows.contract"),
        include_str!("WindowsWindow.swift"),
    );
    run_window(&home, "ListWindows", ["--exact-background", "--restored"]);
}

#[test]
#[ignore = "checks list windows with the worker disabled"]
fn list_windows_on_main() {
    exercise_windows(false);
}

#[test]
#[ignore = "closes windows from a row, a dialog, an alert and a modal page, with direct and worker sessions"]
fn an_action_closes_its_window() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Closing",
            include_str!("closing.contract"),
            include_str!("ClosingWindow.swift"),
        );
    }
}

#[test]
#[ignore = "presses the empty space and the controls of an AppKit window, with direct and worker sessions"]
fn empty_space_in_a_region_moves_the_window() {
    let page = include_str!("region.contract");
    let labels = page.replace(r#" text-wrap="balance""#, "");
    // One balanced text makes every text of the page glyphs, which select words by themselves.
    for (worker, page) in [(false, labels.as_str()), (true, page)] {
        exercise_list_fixture(worker, "Region", page, include_str!("RegionWindow.swift"));
    }
}

#[test]
#[ignore = "builds a window that stands in for AppKit's full screen, with direct and worker sessions"]
fn seeded_the_window_enters_and_leaves_full_screen() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Screen",
            include_str!("screen.contract"),
            include_str!("ScreenWindow.swift"),
        );
    }
}

#[test]
#[ignore = "returns from a native dialog without the route sheet implementation"]
fn fullscreen_dialog_on_main() {
    exercise_list_fixture(
        false,
        "Fullscreen",
        include_str!("fullscreen.contract"),
        include_str!("FullscreenWindow.swift"),
    );
}

fn exercise_list_navigation(worker: bool) {
    exercise_list_fixture(
        worker,
        "Navigation",
        include_str!("navigation.contract"),
        include_str!("NavigationWindow.swift"),
    );
}

#[test]
#[ignore = "exercises focus, blur and native field editing on the worker"]
fn list_fields_on_appkit() {
    exercise_fields(true);
}

#[test]
#[ignore = "checks the same AppKit editors with the worker disabled"]
fn list_fields_on_main() {
    exercise_fields(false);
}

#[test]
#[ignore = "edits a toolbar search on the worker"]
fn header_search_on_appkit() {
    exercise_search(true);
}

#[test]
#[ignore = "edits a toolbar search with the worker disabled"]
fn header_search_on_main() {
    exercise_search(false);
}

#[test]
#[ignore = "opens a route sheet in front of a window with a toolbar search"]
fn search_menu_behind_a_sheet() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SearchSheet",
            include_str!("search_sheet.contract"),
            include_str!("SearchSheet.swift"),
        );
    }
}

fn exercise_search(worker: bool) {
    let window = include_str!("SearchWindow.swift");
    let mark = if worker { "inert" } else { "disabled" };
    exercise_list_fixture(worker, "Search", &search_fixture(mark), window);
}

/// The fixture builds for iOS too, whose header cannot show an unavailable scope.
fn search_fixture(mark: &str) -> String {
    let option = r#"option "All Collections" value="all""#;
    let source = include_str!("search.contract");
    assert!(source.contains(option));
    source.replace(option, &format!("{option} {mark}=indexing"))
}

#[test]
#[ignore = "chooses the title segments of a page in a toolbar"]
fn title_segments() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "TitleSegments",
            include_str!("title-segments.contract"),
            include_str!("TitleSegmentsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "moves an inspector between the detail split and a sheet"]
fn inspector_on_main() {
    exercise_inspector(false);
}

#[test]
#[ignore = "moves an inspector between the detail split and a sheet"]
fn inspector_on_worker() {
    exercise_inspector(true);
}

#[test]
#[ignore = "compares nested sheets with the immediate presenter and document"]
fn nested_sheet_chain() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SheetChain",
            include_str!("sheet-chain.contract"),
            include_str!("SheetChain.swift"),
        );
    }
}

#[test]
#[ignore = "moves a mounted page between the window and a sheet as it asks"]
fn a_mounted_page_changes_its_presentation() {
    exercise_list_fixture(
        false,
        "SheetRequest",
        include_str!("../../../../apple/tool/tests/sheet_request/app.contract"),
        include_str!("SheetRequest.swift"),
    );
}

#[test]
#[ignore = "compares a viewport-only resource with a fixed-size AppKit content view"]
fn viewport_edges_without_fit_or_style_reads() {
    let source = r#"type Viewport = { safeAreaTop: number, safeAreaRight: number, safeAreaBottom: number, safeAreaLeft: number }
component App:
  resource vp = exactViewport() as shape Viewport
  state rows = range(80)
  view:
    column:
      text `${vp.safeAreaTop},${vp.safeAreaRight},${vp.safeAreaBottom},${vp.safeAreaLeft}` testId="edges"
      list virtualized=true listStyle="none" width=240 height=200 estimated-item-height=40:
        for i in rows key=`r${i}`:
          row height=40:
            text `Message ${i}`
"#;
    let nested = source.replace(
        "testId=\"edges\"",
        "testId=\"edges\" viewport-fit=\"cover\"",
    );
    for worker in [false, true] {
        for document in [source, nested.as_str()] {
            exercise_list_fixture(
                worker,
                "ViewportEdges",
                document,
                include_str!("ViewportEdges.swift"),
            );
        }
    }
}

#[test]
#[ignore = "reads the measured keys in a live AppKit window"]
fn visible_keys_follow_the_clip_and_collection() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "VisibleKeys",
            include_str!("../../../../apps/apple-list/visible.contract"),
            include_str!("VisibleKeys.swift"),
        );
    }
}

#[test]
#[ignore = "compares zoomed list clearance with the AppKit window on both delivery paths"]
fn zoomed_navigation_scroll() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ZoomScroll",
            include_str!("zoom-scroll.contract"),
            include_str!("ZoomScroll.swift"),
        );
    }
}

#[test]
#[ignore = "compares nested rows with AppKit while moving and hiding a split"]
fn container_margins() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Margins",
            include_str!("margins.contract"),
            include_str!("Margins.swift"),
        );
    }
}

#[test]
#[ignore = "compares view, window and screen edges with AppKit"]
fn window_content_and_screen_insets() {
    let source = include_str!("window-insets.contract");
    for worker in [false, true] {
        exercise_list_fixture(worker, "Bands", source, include_str!("WindowInsets.swift"));
    }
}

#[test]
#[ignore = "checks region-only style reads in a split window"]
fn header_search_regions() {
    let source = search_fixture("disabled")
        .replace(
            "var(--exact-safe-area-inset-left)",
            "var(--exact-layout-margins-inset-left, 9px)",
        )
        .replace(
            "var(--exact-safe-area-inset-right)",
            "env(-exact-readable-content-corners-inset-right, 9px)",
        );
    assert!(!source.contains("--exact-safe-area-inset-"));
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Regions",
            &source,
            include_str!("SearchWindow.swift"),
        );
    }
}

#[test]
#[ignore = "grows a controlled editor on the worker"]
fn growing_on_appkit() {
    exercise_growth(true);
}

#[test]
#[ignore = "grows a controlled editor on a direct session"]
fn growing_on_main() {
    exercise_growth(false);
}

fn exercise_growth(worker: bool) {
    exercise_list_fixture(
        worker,
        "Growing",
        include_str!("growing.contract"),
        include_str!("GrowingWindow.swift"),
    );
}

fn exercise_fields(worker: bool) {
    exercise_list_fixture(
        worker,
        "Fields",
        include_str!("fields.contract"),
        include_str!("FieldsWindow.swift"),
    );
}

#[test]
#[ignore = "routes keys through the focused pane and live document order on the worker"]
fn list_keys_on_appkit() {
    exercise_keys(true);
}

#[test]
#[ignore = "routes keys through the focused pane and live document order on main"]
fn list_keys_on_main() {
    exercise_keys(false);
}

#[test]
#[ignore = "drag a narrow divider with a worker list open"]
fn list_pointer_on_appkit() {
    exercise_pointer(true);
}

#[test]
#[ignore = "drag a narrow divider with a direct list open"]
fn list_pointer_on_main() {
    exercise_pointer(false);
}

fn exercise_pointer(worker: bool) {
    exercise_list_fixture(
        worker,
        "Pointer",
        include_str!("pointer.contract"),
        include_str!("PointerWindow.swift"),
    );
}

#[test]
#[ignore = "drags cards with a swipe in a worker window"]
fn swipes_on_appkit() {
    exercise_swipes(true);
}

#[test]
#[ignore = "drags cards with a swipe with the worker disabled"]
fn swipes_on_main() {
    exercise_swipes(false);
}

#[test]
#[ignore = "samples the two hints in a swiped AppKit card"]
fn swipe_progress_and_a_new_knee_during_return() {
    exercise_list_fixture(
        false,
        "SwipeProgress",
        include_str!("swipe-progress.contract"),
        include_str!("SwipeProgress.swift"),
    );
}

#[test]
#[ignore = "changes the knee and direction in a background AppKit window"]
fn held_swipe_retunes_with_cues() {
    exercise_list_fixture(
        false,
        "SwipeCues",
        &include_str!("swipe-retune.contract").replace("knee=40)", "knee=40, haptic=both)"),
        include_str!("SwipeRetune.swift"),
    );
}

#[test]
#[ignore = "changes the knee and direction without trackpad feedback"]
fn held_swipe_retunes_without_cues() {
    exercise_list_fixture(
        false,
        "SwipeRetune",
        include_str!("swipe-retune.contract"),
        include_str!("SwipeRetune.swift"),
    );
}

fn exercise_swipes(worker: bool) {
    exercise_list_fixture(
        worker,
        "Swipe",
        include_str!("swipe.contract"),
        concat!(
            include_str!("PressRecorder.swift"),
            include_str!("SwipeWindow.swift")
        ),
    );
}

#[test]
#[ignore = "checks the advances of an unstyled system family on an AppKit worker"]
fn system_label_widths_on_appkit() {
    exercise_weights(true);
}

#[test]
#[ignore = "checks changes of backing scale in a direct AppKit window"]
fn system_label_widths_on_main() {
    exercise_weights(false);
}

fn exercise_weights(worker: bool) {
    exercise_list_fixture(
        worker,
        "Weights",
        include_str!("weights.contract"),
        include_str!("WeightsWindow.swift"),
    );
}

#[test]
#[ignore = "checks pinned grouped headings in a worker window"]
fn section_headers_on_appkit() {
    exercise_headers(true);
}

#[test]
#[ignore = "checks pinned grouped headings with the worker disabled"]
fn section_headers_on_main() {
    exercise_headers(false);
}

#[test]
#[ignore = "sends the keys of a table to two lists in an offscreen AppKit window"]
fn a_focused_list_answers_the_keys_of_a_table() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Table",
            include_str!("list-keys.contract"),
            include_str!("ListKeysWindow.swift"),
        );
    }
}

#[test]
#[ignore = "selects the destinations of a split's sidebar in an offscreen AppKit window"]
fn a_split_sidebar_selects_its_destination() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Sidebar",
            include_str!("sidebar-list.contract"),
            include_str!("SidebarListWindow.swift"),
        );
    }
}

#[test]
#[ignore = "deletes the selected rows of a list by key and by menu in an offscreen AppKit window"]
fn a_focused_list_answers_the_delete_command() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Delete",
            include_str!("list-delete.contract"),
            include_str!("ListDeleteWindow.swift"),
        );
    }
}

#[test]
#[ignore = "runs VoiceOver actions and answers native alerts in an AppKit window"]
fn list_actions_return_to_the_surviving_row() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ListActions",
            include_str!("../../../../apple/tool/tests/gestures/list-menu/app.contract"),
            include_str!("ListActionsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "presses the menu commands of three lists in an offscreen AppKit window"]
fn list_menus_take_the_keys_of_their_moment() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Menus",
            include_str!("list-menus.contract"),
            include_str!("ListMenusWindow.swift"),
        );
    }
}

#[test]
#[ignore = "swipes cards in a scrolling page to their Delete in an offscreen AppKit window"]
fn cards_swipe_to_delete_on_appkit() {
    exercise_list_fixture(
        false,
        "Cards",
        include_str!("../../../../apple/tool/tests/gestures/card-delete/app.contract"),
        include_str!("CardsWindow.swift"),
    );
}

#[test]
#[ignore = "opens and closes swipe actions in every way in an offscreen AppKit window"]
fn swipe_actions_say_when_they_open_and_close_on_appkit() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "SwipeState",
            // AppKit admits only immediate offset writes.
            &include_str!("../../../../apple/tool/tests/gestures/swipe-state/app.contract")
                .replace(r#" scroll-behavior="smooth""#, ""),
            include_str!("SwipeStateWindow.swift"),
        );
    }
}

fn exercise_headers(worker: bool) {
    exercise_list_fixture(
        worker,
        "Headers",
        include_str!("headers.contract"),
        include_str!("HeadersWindow.swift"),
    );
}

#[test]
#[ignore = "measures Latin and Hangul labels in an AppKit window"]
fn explicit_line_height_across_fallback_fonts() {
    exercise_list_fixture(
        false,
        "Fallback",
        include_str!("fallback.contract"),
        include_str!("FallbackWindow.swift"),
    );
}

#[test]
#[ignore = "compares shaped text pixels on the AppKit worker and direct session"]
fn list_shaped_text_on_appkit() {
    let render = |worker| {
        let home = exercise_list_fixture(
            worker,
            "Shaped",
            r#"component App
  state rows = range(80)
  action clear
    removeAllRanges()
  view
    column width="100%"
      button "Clear" press=clear testId="clear"
      list virtualized=true listStyle="none" width="100%" height=210 testId="rows"
        for i in rows key=`r${i}`
          row height=70 width="100%" gap=8
            text `Mail ${i}: 日本語 العربية` text-wrap="balance" font-size=17 width=190 testId=`mail-${i}`
            text (i < 40 ? "Inbox" : "शुभ दिन") text-wrap="balance" font-size=(i < 40 ? 14 : 21) font-weight=700 width=140 testId=`folder-${i}`
"#,
            include_str!("ShapedWindow.swift"),
        );
        let pixels = home.path().join("pixels");
        let released = fs::read(&pixels).unwrap();
        fs::rename(&pixels, home.path().join("hold")).unwrap();
        run_window(&home, "ListShaped", Some("--exact-background"));
        assert!(
            fs::read(&pixels).unwrap() == released,
            "held jump drew different rows"
        );
        released
    };
    let worker = render(true);
    let direct = render(false);
    assert!(
        !worker.is_empty() && worker == direct,
        "shaped list pixels differ"
    );
}

#[test]
#[ignore = "runs the offscreen AppKit scroll position fixture on the worker"]
fn authored_positions_on_worker() {
    authored_positions(true);
}

#[test]
#[ignore = "runs the offscreen AppKit scroll position fixture on the captured session"]
fn authored_positions_on_main() {
    authored_positions(false);
}

fn authored_positions(worker: bool) {
    exercise_list_fixture(
        worker,
        "Positions",
        include_str!("positions.contract"),
        include_str!("PositionsWindow.swift"),
    );
}

#[test]
#[ignore = "opens and minimizes real AppKit windows"]
fn multi_window_protocol() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Protocol",
            include_str!("windows.contract"),
            include_str!("ProtocolWindow.swift"),
        );
    }
}

#[test]
#[ignore = "moves the focus through toolbars and grids in a real AppKit window"]
fn group_keys_on_appkit() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "GroupKeys",
            include_str!("group_keys.contract"),
            include_str!("GroupKeysWindow.swift"),
        );
    }
}

#[test]
#[ignore = "moves the focus into a toolbar without Keyboard Navigation in a real AppKit window"]
fn a_tabindex_makes_a_group_a_stop_without_keyboard_navigation() {
    let contract = r#"component App:
  state said = ""
  action say(word: string):
    said = word
  view:
    column width=300 height=200:
      button "Before" testId="before" tabindex=0 press=say("before")
      row role="toolbar" aria-label="Plain":
        button "One" testId="one" press=say("one")
      row role="toolbar" aria-label="Asked":
        button "Two" testId="two" tabindex=-1 press=say("two")
        button "Three" testId="three" tabindex=0 press=say("three")
      row role="toolbar" aria-label="Check":
        input type="checkbox" checked=false aria-label="Check" testId="check"
        button "More" tabindex=0 press=say("more")
      row role="toolbar" aria-label="Switch":
        input type="checkbox" switch checked=false aria-label="Switch" testId="toggle"
        button "Other" tabindex=0 press=say("other")
      button "After" testId="after" tabindex=0 press=say("after")
"#;
    exercise_list_fixture(
        false,
        "GroupRanks",
        contract,
        include_str!("GroupRanksWindow.swift"),
    );
}

#[test]
#[ignore = "builds a release mail window and selects rows through AppKit"]
fn list_selection_on_appkit() {
    let ws = workspace_root();
    let out = ws.join("target/macos-list-selection");
    let app = out.join("mail");
    fs::create_dir_all(app.join("assets")).unwrap();
    for path in ["app.json", "store.rs", "assets/sender.png"] {
        fs::copy(ws.join("host/macos/tests/mail").join(path), app.join(path)).unwrap();
    }
    let source = include_str!("app.contract")
        .replace(
            "state checked:",
            "state selected: string[200] = []\n  state checked:",
        )
        .replace(
            "virtualized=true",
            r#"virtualized=true, bind=selected, press=archive, contextPopover="actions""#,
        )
        .replace(
            "for t in visible key=t.id",
            "for t in visible key=`${t.id}`",
        )
        .replace(
            "contextmenu=aimThread(t.id), contextPopover=\"thread-menu\",",
            "",
        )
        .replace("${checked.length} selected", "${selected.length} selected")
        .replace(
            "if checked.length == 0:",
            r#"if selected.length > 0:
          done = done.concat(inbox.filter(t => selected.includes(`${t.id}`)).map(t => t.id))
        elif checked.length == 0:"#,
        )
        .replace(
            "  action openHelp:",
            r#"  action archive(e: ListActionEvent):
    done = done.concat(inbox.filter(t => e.keys.includes(`${t.id}`)).map(t => t.id))

  action openHelp:"#,
        )
        .replace(
            "      column id=\"thread-menu\"",
            r#"      column id="actions" popover="auto" role="menu":
        button "Archive" id="archive" press=archive -exact-menu="edit"
      column id="thread-menu""#,
        );
    fs::write(app.join("app.contract"), source).unwrap();
    exercise_window(
        &app,
        &out,
        "MailBench",
        include_str!("ListSelectionWindow.swift"),
        false,
    );
}

#[test]
fn mail_replay_attaches_to_the_shipping_entry() {
    let source = include_str!("../../swift/App.swift");
    let fixture = live_entry(source.to_owned());
    assert_eq!(fixture.matches("var mailLive: MailLive?").count(), 1);
    assert_eq!(fixture.matches("mailLive!.start()").count(), 1);
    for required in [
        "view.bootIfNeeded()",
        "win.makeKeyAndOrderFront(nil)",
        "app.run()",
    ] {
        assert_eq!(fixture.matches(required).count(), 1, "{required}");
    }
}

#[test]
fn multiple_email_links_only_the_address_editor() {
    let config = exact_macos::MacosAppConfig::defaults_for("Addresses");
    for (attrs, tokens) in [
        (r#"type="email" multiple"#, true),
        (r#"type="EMAIL" multiple=true"#, true),
        (r#"type="email""#, false),
        (r#"type="email" multiple=false"#, false),
        (r#"type="text""#, false),
    ] {
        let src = format!("component App:\n  state to = \"\"\n  view:\n    input {attrs} bind=to aria-label=\"To\"\n");
        let plan = contract::compile(&src).unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        let (_, links) = exact_macos::links::emit_links(&selected);
        assert_eq!(links.contains("SceneRecipientField"), tokens, "{attrs}");
    }
    let file = contract::compile(
        "component App:\n  view:\n    input type=\"file\" multiple aria-label=\"Attachments\"\n",
    )
    .unwrap();
    let selected = exact_macos::select::select_for_plan(&file, &config, true);
    assert!(!selected.recipient_fields);
    for attrs in [
        r#"type="text" multiple"#,
        r#"type="password" multiple=true"#,
        r#"type="email" accept="image/*""#,
        r#"type="email" capture="user""#,
    ] {
        let src = format!("component App:\n  view:\n    input {attrs} aria-label=\"To\"\n");
        assert!(contract::compile(&src).is_err(), "{attrs}");
    }
}

#[test]
#[ignore = "exercises AppKit spring navigation and a text drop in a worker window"]
fn spring_loaded_drop_on_appkit() {
    exercise_spring_drop(true);
}

#[test]
#[ignore = "exercises AppKit spring navigation and a text drop on the main thread"]
fn spring_loaded_drop_on_main() {
    exercise_spring_drop(false);
}

fn exercise_spring_drop(worker: bool) {
    exercise_list_fixture(
        worker,
        "Spring",
        include_str!("spring.contract"),
        include_str!("SpringWindow.swift"),
    );
}

#[test]
#[ignore = "exercises the native clip view in a covering window"]
fn collection_sides_on_appkit() {
    exercise_collection_sides(true);
}

#[test]
#[ignore = "exercises the native clip view on the main thread"]
fn collection_sides_on_main() {
    exercise_collection_sides(false);
}

fn exercise_collection_sides(worker: bool) {
    exercise_list_fixture(
        worker,
        "Collection",
        include_str!("collection.contract"),
        concat!(
            include_str!("CollectionWindow.swift"),
            include_str!("DrawKeyframes.swift")
        ),
    );
}

#[test]
#[ignore = "records URL delivery after worker acknowledgement"]
fn open_url_on_appkit() {
    exercise_open_url(true);
}

#[test]
#[ignore = "records URL delivery on a direct session"]
fn open_url_on_main() {
    exercise_open_url(false);
}

fn exercise_open_url(worker: bool) {
    exercise_list_fixture(
        worker,
        "OpenURL",
        include_str!("open_url.contract"),
        include_str!("OpenURLWindow.swift"),
    );
}

#[test]
#[ignore = "checks native sharing after a worker scene acknowledgement"]
fn list_share_on_appkit() {
    exercise_list_share(true);
}

#[test]
#[ignore = "checks native sharing on a direct AppKit session"]
fn list_share_on_main() {
    exercise_list_share(false);
}

#[test]
#[ignore = "clicks toolbar items in two windows and a sheet"]
fn list_share_toolbar_on_appkit() {
    exercise_share_toolbar(true);
}

#[test]
#[ignore = "clicks toolbar items in two windows and a sheet"]
fn list_share_toolbar_on_main() {
    exercise_share_toolbar(false);
}

fn exercise_share_toolbar(worker: bool) {
    // Both probes record the picker in place of the system's.
    let picker = include_str!("ShareWindow.swift");
    let picker = &picker[..picker.find("extension ExactMacAppDelegate").unwrap()];
    exercise_list_fixture(
        worker,
        "ShareToolbar",
        include_str!("share-toolbar.contract"),
        &format!("{picker}{}", include_str!("ShareToolbar.swift")),
    );
}

fn exercise_list_share(worker: bool) {
    exercise_list_fixture(
        worker,
        "Share",
        include_str!("share.contract"),
        include_str!("ShareWindow.swift"),
    );
}

#[test]
#[ignore = "holds the first local store answer across native window keystrokes"]
fn opening_keys_wait_for_local_rows() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.json"),
        r#"{
        "app":{"name":"Opening","id":"org.example.opening"},
        "host":{"macos":{"store":true,"workerEngine":true}}
    }"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"component App:
  state log = ""
  resource row = firstRow() as shape string else empty()
  action record(k: string):
    log = log + row + k
  view:
    column keydown=record:
      text row testId="row"
      text log testId="log"
      list virtualized=true width=320 height=180:
        for i in range(80) key=`r${i}`:
          row height=40:
            text `${row} ${i}`
"#,
    )
    .unwrap();
    fs::write(
        dir.join("store.rs"),
        r#"pub struct Store;
impl Store {
    pub fn open(_: std::path::PathBuf) -> Result<Self, String> { Ok(Self) }
    pub fn call(&mut self, _: &str, _: &[u8]) -> exact_engine_api::Reply {
        let start = std::time::Instant::now();
        while !std::path::Path::new("release-row").is_file() {
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let row = exact_plan::Value::str("row");
        exact_engine_api::Reply::Called(Ok(row.to_bytes()))
    }
}"#,
    )
    .unwrap();
    exercise_window(
        dir,
        &workspace_root().join("target/macos-opening"),
        "Opening",
        include_str!("OpeningWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "builds and starts two signed AppKit windows"]
fn mac_store_relinks_its_cargo_library() {
    let app = tempfile::Builder::new()
        .prefix("store app ")
        .tempdir()
        .unwrap();
    let dir = app.path();
    let out = workspace_root().join("target/macos-store-package");
    fs::write(
        dir.join("app.json"),
        r#"{
        "app":{"name":"StoreMail","id":"org.example.storemail"},
        "host":{"macos":{"store":true,"workerEngine":true}},
        "rust":{"module":{"package":"mail-data"}}
    }"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"component App:
  resource title = subject() as shape string
  view:
    text title testId="subject"
"#,
    )
    .unwrap();
    fs::write(
        dir.join("store.rs"),
        r#"
pub struct Store;
impl Store {
    pub fn open(_: std::path::PathBuf) -> Result<Self, String> { Ok(Self) }
    pub fn call(&mut self, name: &str, _: &[u8]) -> exact_engine_api::Reply {
        assert_eq!(name, "subject");
        let reply = exact_plan::Value::str(mail_data::subject());
        exact_engine_api::Reply::Called(Ok(reply.to_bytes()))
    }
}"#,
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        r#"[package]
name='mail-data'
version='1.0.0'
edition='2021'
[workspace]
[dependencies]
expose={path='expose'}
"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join("expose/src")).unwrap();
    fs::write(
        dir.join("expose/Cargo.toml"),
        "[package]\nname='expose'\nversion='1.0.0'\nedition='2021'\n[lib]\nproc-macro=true\n",
    )
    .unwrap();
    fs::write(
        dir.join("expose/src/lib.rs"),
        r#"use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn entry(_: TokenStream, item: TokenStream) -> TokenStream {
    item
}
"#,
    )
    .unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    let source = dir.join("src/lib.rs");
    for subject in ["First", "Revised"] {
        fs::write(
            &source,
            format!("#[expose::entry]\npub fn subject() -> &'static str {{ {subject:?} }}"),
        )
        .unwrap();
        if !dir.join("Cargo.lock").exists() {
            assert!(Command::new("cargo")
                .current_dir(dir)
                .args(["generate-lockfile", "--offline"])
                .status()
                .unwrap()
                .success());
        }
        let exercise = r#"
extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView else { fatalError("missing session") }
    let timeout = Date().addingTimeInterval(5)
    while Date() < timeout {
      if let node = host.testIds.first(where: { $0.value == "subject" })?.key,
        let text = host.snapshot?.text(node), !text.isEmpty {
        guard text == "EXPECTED" else { fatalError("stale subject \(text)") }
        return
      }
      RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
    fatalError("missing subject")
  }
}
"#
        .replace("EXPECTED", subject);
        exercise_window(dir, &out, "StoreMail", &exercise, false);
    }
}

#[test]
#[ignore = "posts mouse drags to competing pan clauses in an AppKit window"]
fn pan_clauses() {
    exercise_pans(false);
}

#[test]
#[ignore = "samples a keyed word moving in an AppKit list"]
fn kana_move() {
    exercise_list_fixture(
        true,
        "Kana",
        include_str!("../../../../apple/tool/tests/list/row_recycle/kana.contract"),
        include_str!("KanaWindow.swift"),
    );
}

#[test]
#[ignore = "posts mouse drags to competing pan clauses with a worker"]
fn pan_clauses_on_appkit() {
    exercise_pans(true);
}

fn exercise_pans(worker: bool) {
    exercise_list_fixture(
        worker,
        "PanClauses",
        r#"component App:
  state rows = range(80)
  state log = ""
  action leaked:
    log = log + "leak "
  action lifted(vx: number, vy: number, e: PanEvent):
    log = log + `${e.clause}/${e.dx}/${e.dy} `
  view:
    column:
      row width=360 height=440:
        box width=140 height=240 testId="photo" gesture="tap(taps=2), pan(x, slop=12), pan(y, slop=30)" panrelease=lifted
        box width=100 height=100 testId="mixed" gesture="swipe(right); pan(y)" panrelease=lifted
        column width=120:
          box width=120 height=30 testId="boundary" gesture="pan(y)" panrelease=lifted
          box width=120 height=40 pointerup=leaked testId="sibling"
      text log testId="log"
      list virtualized=true width=320 height=80:
        for i in rows key=i:
          text `Row ${i}`
"#,
        include_str!("PanClauses.swift"),
    );
}

#[test]
#[ignore = "drives nested scroll views in an AppKit window"]
fn scroll_drag_toolbar() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ScrollDrag",
            include_str!("scroll-drag.contract"),
            include_str!("ScrollDrag.swift"),
        );
    }
}

#[test]
#[ignore = "moves a search label in an AppKit window"]
fn shared_label_on_appkit() {
    for rtl in [false, true] {
        let source = include_str!("../../../../contract/corpus/shared-elements.contract")
            .replace(
                "  view:",
                "  action restore:\n    motion(transition=\"none\")\n    open = true\n  view:",
            )
            .replace(
                "      if open:\n        box",
                "      button \"Restore\" press=restore testId=\"restore\"\n      if open:\n        box",
            )
            .replace(
                "text \"Find\" sharedElement=\"label\" class=Photo testId=\"leading\"",
                "text \"Find\" font-size=28 sharedElement=\"label\" class=Photo testId=\"leading\"",
            )
            .replace(
                "column testId",
                if rtl {
                    "column direction=\"rtl\" testId"
                } else {
                    "column testId"
                },
            );
        let fixture = include_str!("LabelsWindow.swift");
        exercise_list_fixture(
            false,
            "Labels",
            &source,
            &format!("private let rtl = {rtl}\n{fixture}"),
        );
    }
}

#[test]
#[ignore = "opens a photo, reverses and opens again in an AppKit window"]
fn shared_picture_on_appkit() {
    exercise_list_fixture(
        false,
        "SharedPhoto",
        r#"style Move:
  -exact-layout-transition="1s linear"
component App:
  state open = false
  action flip:
    open = !open
  view:
    column:
      view position="absolute" left=125 top=45 z-index=5 width=20 height=20 background-color="white" testId="shade"
      if open:
        button press=flip aria-label="Close" testId="toggle" padding=0 width=240 height=120 margin-left=120:
          image "assets/photo.png" aria-label="Photo" width=240 height=120 object-fit="contain" sharedElement="photo" class=Move testId="large"
      else:
        scroll width=80 height=80:
          button press=flip aria-label="Open" testId="toggle" padding=0 width=80 height=80 opacity=0.5:
            image "assets/photo.png" aria-label="Photo" width=80 height=80 object-fit="cover" border-radius=16 sharedElement="photo" class=Move testId="thumb"
      image "" aria-label="Loading" width=20 height=20 object-fit="scale-down" sharedElement="pending" class=Move testId="pending"
"#,
        include_str!("SharedPhotoWindow.swift"),
    );
}

#[test]
#[ignore = "settles a shelf in an AppKit window with each engine owner"]
fn snap_changes_on_appkit() {
    let shelf = include_str!("../../../../apple/tool/tests/list/shelf.contract");
    // The worker owns the engine only in a workspace or an app with a virtual list.
    let with_list = format!(
        r#"{shelf}      list height=80 estimated-item-height=80 virtualized=true listStyle="none":
        for chapter in [1, 2, 3, 4] key=chapter:
          text chapter height=80
"#
    );
    for (worker, source) in [(false, shelf), (true, with_list.as_str())] {
        exercise_list_fixture(worker, "Shelf", source, include_str!("Shelf.swift"));
    }
}

#[test]
#[ignore = "waits for motions in a window"]
fn motion_results() {
    exercise_list_fixture(
        false,
        "MotionResults",
        include_str!("motion-results.contract"),
        concat!(
            include_str!("MotionResultsWindow.swift"),
            include_str!("../../../../apple/tool/tests/motion_ios/RepeatedEntries.swift")
        ),
    );
}

#[test]
#[ignore = "chooses a header select in an AppKit toolbar"]
fn header_select_in_the_window_toolbar() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "HeaderSelect",
            r#"routes nav:
  home "/":
    settings "/settings" modal
component App:
  state mode = "system"
  state locked = false
  state empty = false
  state held = false
  state renamed = false
  action hold:
    held = !held
  action rename:
    renamed = !renamed
  action show:
    nav = push(nav, "/settings")
  action close:
    nav = back(nav)
  action clear:
    empty = !empty
  action pick(value: string):
    if value != "stay":
      mode = value
  action reset:
    if mode == "system":
      locked = true
    mode = "system"
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "settings":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            header:
              h2 "Settings"
            button "Dark" press=pick("dark") testId="dark"
            button "Done" press=close testId="done"
        else:
          column navigationKey=`${e.id}` position="absolute" inset=0:
            header inert=held:
              select value=mode change=pick disabled=locked testId=(renamed ? "theme" : "appearance") aria-label=(renamed ? "Theme" : "Appearance"):
                if !empty:
                  option "System" value="system"
                  option "Light" value="light" disabled=true
                  option "Dark" value="dark"
                  option "Keep" value="stay"
              h2 "Style"
            text mode testId="mode"
            button "Reset" press=reset testId="reset"
            button "Clear" press=clear testId="clear"
            button "Hold" press=hold testId="hold"
            button "Rename" press=rename testId="rename"
            button "Settings" press=show testId="settings"
            list virtualized=true listStyle="none" width=240 height=200 estimated-item-height=40:
              for i in range(20) key=i:
                row height=40:
                  text `Item ${i}`
"#,
            include_str!("HeaderSelectWindow.swift"),
        );
    }
}

#[test]
#[ignore = "holds a retired AppKit worker through a second window's restart"]
fn restart_worker_window() {
    exercise_list_fixture(
        true,
        "WorkerRestart",
        r#"routes nav:
  home "/"
  login "/login"
component App:
  action another:
    openWindow(path("home"), reuse=false)
  action signOut:
    restartSession(path("login"))
  view:
    column:
      button "Another" press=another testId="another"
      button "Sign out" commandfor="confirm" command="show-modal" testId="ask"
      dialog id="confirm" role="dialog" aria-label="Sign out?":
        button "Confirm" press=signOut testId="logout"
      list virtualized=true height=120 estimated-item-height=40:
        for n in range(20) key=n:
          text n.toString()
"#,
        include_str!("RestartWindow.swift"),
    );
}

#[test]
#[ignore = "checks transform lists on the layers of an offscreen AppKit window"]
fn awning_lists_follow_the_box_and_its_clock() {
    exercise_list_fixture(
        false,
        "Awning",
        include_str!("awning.contract"),
        concat!(
            include_str!("AwningWindow.swift"),
            include_str!("DrawKeyframes.swift")
        ),
    );
}

#[test]
#[ignore = "drives magnification phases in an AppKit window"]
fn pinch_on_appkit() {
    exercise_list_fixture(
        false,
        "Pinch",
        include_str!("pinch.contract"),
        include_str!("PinchWindow.swift"),
    );
}

#[test]
#[ignore = "pastes into an empty list through the standard Edit menu in an AppKit window"]
fn focused_lists_paste_cards() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Paste",
            include_str!("../../../../modules/packages/clipboard/tests/cards.contract"),
            include_str!("ListPasteWindow.swift"),
        );
    }
}

#[test]
#[ignore = "renders AppKit keyframes at three times on the session clock"]
fn notes_cross_on_the_session_clock() {
    exercise_list_fixture(
        false,
        "Take",
        include_str!("take.contract"),
        concat!(
            include_str!("TakeWindow.swift"),
            include_str!("DrawKeyframes.swift")
        ),
    );
}
