//! A modal route with declared heights opens in the window of a dialog sheet.

use super::wire::{Mirror, COVERED, DIALOG_ROOT};
use exact_android::{window::AndroidApp, FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

const APP: &str = r##"
routes nav:
  home "/":
    filters "/filters" modal detents="large,50%":
      range "/filters/range"
      help "/filters/help" modal
    draft "/draft" modal detents="medium"
    note "/note" modal detents="fit-content":
      size "/note/size"

component App:
  state asked = 0
  action open(path: string):
    nav = push(nav, path)
  action ask:
    asked = asked + 1
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` testId=`page-${e.name}` position="absolute" top=0 left=0 right=0 bottom=(e.name == "note" ? "auto" : "0px"):
          text `${e.name} ${asked}`
          button "Filters" press=open("/filters") testId=`${e.name}-filters`
          button "Range" press=open("/filters/range") testId=`${e.name}-range`
          button "Help" press=open("/filters/help") testId=`${e.name}-help`
          button "Draft" press=open("/draft") testId=`${e.name}-draft`
          button "Note" press=open("/note") testId=`${e.name}-note`
          button "Size" press=open("/note/size") testId=`${e.name}-size`
          if e.name == "draft":
            button "Keep" id="back" press=ask testId="keep"
"##;

const TABS: &str = r##"
routes nav:
  tab home "/":
    list "/list":
      filters "/list/filters" modal detents="medium":
        range "/list/filters/range"
  tab settings "/settings"

component App:
  action open(path: string):
    nav = push(nav, path)
  view:
    main navigationBack="back" width="100%" height="100%":
      for t in nav.tabs key=t.name:
        column position="absolute" inset=0:
          for e in t.stack key=e.id:
            column navigationKey=`${e.id}` testId=`page-${e.name}` position="absolute" inset=0:
              button "List" press=open("/list") testId=`${e.name}-list`
              button "Filters" press=open("/list/filters") testId=`${e.name}-filters`
              button "Range" press=open("/list/filters/range") testId=`${e.name}-range`
"##;

struct App(Session, Mirror);

impl App {
    fn boot() -> Self {
        Self::open(APP, "/", false)
    }

    /// Open a window at `url`. In a `rooted` one it is the only page.
    fn open(source: &str, url: &str, rooted: bool) -> Self {
        let plan = contract::compile(source).unwrap().encode();
        let session = Session::new_in_app(
            &AndroidApp::from_bytes(&plan).unwrap(),
            1,
            !rooted,
            rooted,
            url,
            None,
            Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        );
        let mut app = App(session.unwrap(), Mirror::default());
        app.pump();
        app
    }

    fn pump(&mut self) {
        while let Some(delta) = self.0.take_and_acknowledge_delta() {
            self.1.apply(&delta);
        }
    }

    fn press(&mut self, id: &str) {
        let node = self.node(id);
        let generation = self.1.nodes[&node].generation;
        assert!(self.0.press(self.1.revision, node, generation, 1), "{id}");
        self.pump();
    }

    /// The pages in windows of their own, lowest first, with the first page of the group and its heights.
    fn sheets(&self) -> Vec<(u32, u32, &str)> {
        let Some(tail) = &self.1.dialogs else {
            return Vec::new();
        };
        let row = |id: &u32| tail.dialogs.iter().find(|r| r.node == *id).unwrap();
        let rows = tail.open_stack.iter().map(row);
        rows.map(|r| (r.node, r.root, &*r.detents)).collect()
    }

    fn node(&self, id: &str) -> u32 {
        let [node] = self.1.any_by_test_id(id)[..] else {
            panic!("{id}");
        };
        node
    }

    fn page(&self, name: &str) -> u32 {
        self.node(&format!("page-{name}"))
    }

    /// Whether the main window paints the page, and whether another window does.
    fn placed(&self, name: &str) -> (bool, bool) {
        let flags = self.1.nodes[&self.page(name)].flags;
        let shown = flags & COVERED == 0;
        let own = flags & DIALOG_ROOT != 0;
        (shown && !own, shown && own)
    }

    fn leave(&mut self, whole: bool) -> bool {
        let &(page, _, _) = self.sheets().last().unwrap();
        let generation = self.1.nodes[&page].generation;
        let left = self.0.dismiss_dialog(page, generation, whole, 2);
        self.pump();
        left
    }
}

#[test]
fn a_routed_sheet_keeps_its_presenter_and_its_window() {
    let mut app = App::boot();
    assert_eq!((app.sheets(), app.placed("home")), (vec![], (true, false)));

    app.press("home-filters");
    let filters = app.page("filters");
    assert_eq!(app.sheets(), [(filters, filters, "large 50%")]);
    assert_eq!(
        app.placed("home"),
        (true, false),
        "the page behind the sheet"
    );
    assert_eq!(app.placed("filters"), (false, true));

    // The sheet reports its size and the group follows it. The page behind keeps its own.
    let generation = app.1.nodes[&filters].generation;
    assert!(app.0.resize_sheet(filters, generation, 390.0, 400.0));
    app.pump();
    assert_eq!(app.1.nodes[&filters].frame[3], 400.0);
    assert_eq!(app.1.nodes[&app.page("home")].frame[3], 844.0);

    // A push changes the page and not the window.
    app.press("filters-range");
    let range = app.page("range");
    assert_eq!(app.sheets(), [(range, filters, "large 50%")]);
    assert_eq!(app.placed("filters"), (false, false));
    assert_eq!(app.placed("range"), (false, true));
    assert_eq!(app.placed("home"), (true, false));
    assert_eq!(app.1.nodes[&range].frame[3], 400.0);
    assert!(
        !app.0.resize_sheet(filters, generation, 390.0, 300.0),
        "a page that is not shown"
    );

    // Back leaves one page. A swipe leaves the group.
    assert!(app.leave(false));
    assert_eq!(app.sheets(), [(filters, filters, "large 50%")]);
    app.press("filters-range");
    assert!(app.leave(true));
    assert_eq!((app.sheets(), app.placed("home")), (vec![], (true, false)));
    assert!(app.1.any_by_test_id("page-filters").is_empty());
}

#[test]
fn a_page_that_handles_back_is_asked_before_its_sheet_closes() {
    let mut app = App::boot();
    app.press("home-draft");
    for whole in [true, false] {
        app.leave(whole);
        assert_eq!(app.sheets().len(), 1, "whole={whole}");
    }
    assert!(app.1.nodes.values().any(|n| n.text == "draft 2"));
}

#[test]
fn a_modal_without_heights_covers_the_window_and_the_sheet_below() {
    let mut app = App::boot();
    app.press("home-filters");
    app.press("filters-help");
    assert_eq!(app.sheets(), []);
    assert_eq!(app.placed("help"), (true, false));
    assert_eq!(app.placed("home"), (false, false));
    assert!(app.0.back(3));
    app.pump();
    assert_eq!(app.sheets().len(), 1);
    assert_eq!(app.placed("home"), (true, false));
}

/// Without heights the page is drawn in the outlet, so the page below leaves the flow.
#[cfg(exact_android_canvas)]
#[test]
fn a_modal_without_heights_opens_where_the_page_below_began() {
    let below = "bottom=(e.name == \"note\" ? \"auto\" : \"0px\")";
    let source = APP
        .replace(" detents=\"medium\"", "")
        .replace("position=\"absolute\" top=0 left=0 right=0 ", "")
        .replace(below, "height=700");
    let mut app = App::open(&source, "/", false);
    let home = app.1.nodes[&app.page("home")].frame;
    app.press("home-draft");
    assert_eq!(app.placed("draft"), (true, false));
    assert_eq!(app.1.nodes[&app.page("draft")].frame, home);
}

#[test]
fn a_page_over_a_fitted_one_takes_the_height_of_the_sheet() {
    let mut app = App::boot();
    app.press("home-note");
    let note = app.page("note");
    let fitted = app.1.nodes[&note].frame[3];
    assert!(fitted < 844.0, "{fitted}");
    app.press("note-size");
    let size = app.page("size");
    assert_eq!(app.sheets(), [(size, note, "fit-content")]);
    let generation = app.1.nodes[&size].generation;
    assert!(app.0.resize_sheet(size, generation, 390.0, fitted));
    app.pump();
    for page in [note, size] {
        assert_eq!(app.1.nodes[&page].frame[3], fitted);
    }
}

#[test]
fn only_declared_heights_link_the_sheets() {
    let linked =
        |source: &str| exact_core_link::plan_uses_route_sheets(&contract::compile(source).unwrap());
    assert!(linked(APP));
    let plain = ["large,50%", "medium", "fit-content"].map(|stops| format!(" detents=\"{stops}\""));
    let plain = plain
        .iter()
        .fold(APP.to_owned(), |app, stops| app.replace(stops, ""));
    assert!(plain.contains("modal\n") && !linked(&plain));
}

#[test]
fn a_modal_that_opens_a_window_fills_it() {
    let app = App::open(APP, "/draft", true);
    assert_eq!(app.sheets(), []);
    assert_eq!(app.placed("draft"), (true, false));
}

#[test]
fn a_sheet_over_a_tab_follows_its_own_pages() {
    let mut app = App::open(TABS, "/", false);
    app.press("home-list");
    app.press("list-filters");
    let filters = app.page("filters");
    assert_eq!(app.sheets(), [(filters, filters, "medium")]);
    assert_eq!(app.placed("list"), (true, false));
    app.press("filters-range");
    assert_eq!(app.sheets(), [(app.page("range"), filters, "medium")]);
    assert_eq!(app.placed("list"), (true, false));
    assert!(app.leave(true));
    assert_eq!((app.sheets(), app.placed("list")), (vec![], (true, false)));
}

#[cfg(exact_video)]
#[test]
fn a_sheet_with_a_video_fills_the_window() {
    let shown = r#"          if e.name == "draft":
            video src="clip.mp4" width=160 height=90
"#;
    let (above, below) = APP
        .split_once("          if e.name == \"draft\":\n")
        .unwrap();
    let source = [above, shown, below].concat();
    let mut app = App::open(&source, "/", false);
    app.press("home-draft");
    assert_eq!(app.sheets(), []);
    assert_eq!(app.placed("draft"), (true, false));
}
