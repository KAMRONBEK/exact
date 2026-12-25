//! Pages that stand in the flow of their outlet, without `position="absolute"`.
use super::*;

type Frame = Option<(f32, f32, f32, f32)>;

const ROUTES: &str = r#"routes nav:
  home "/" Home
  far "/far" Far
  third "/third" Third
"#;

/// Three pages, and the shell with texts around its outlet. `$` marks what a case fills in.
const VIEWS: &str = r#"component App:
  state steps = 0
  action go(url: string):
    steps = steps + 1
    $push
  action leave:
    steps = steps + 1
    $back
  view:
    column gap=12 $shell:
      text "Above"
      button "Go" press=go("/far") testId="go"
      button "On" press=go("/third") testId="on"
      button "Leave" press=leave testId="leave"
      $outlet
      text "Below" testId="below"
component Home:
  view:
    column testId="home" $home:
      text "Home" height=50
      column testId="rows" height=100 overflow-y="scroll":
        view height=900
      view height=800
component Far:
  view:
    column testId="far" $far:
      text "Far" height=40
component Third:
  view:
    column testId="third" $far:
      text "Third" height=30
"#;

struct Case {
    shell: &'static str,
    home: &'static str,
    far: &'static str,
}

impl Case {
    fn plan(&self, routes: &str, [push, back, outlet]: [&str; 3]) -> Plan {
        let source = [
            ("$push", push),
            ("$back", back),
            ("$outlet", outlet),
            ("$shell", self.shell),
            ("$home", self.home),
            ("$far", self.far),
        ]
        .into_iter()
        .fold(format!("{routes}{VIEWS}"), |s, (mark, text)| {
            s.replace(mark, text)
        });
        contract::compile(&source).unwrap_or_else(|e| panic!("{e:?}\n{source}"))
    }

    fn open(&self, url: &'static str) -> Host {
        self.open_with(ROUTES, "push(nav, url)", url)
    }

    fn open_with(&self, routes: &str, go: &str, url: &'static str) -> Host {
        let go = format!("nav = {go}");
        shown(&self.plan(routes, [&go, "nav = back(nav)", "outlet"]), url)
    }

    /// The boxes of a page and of the text below it where the page stands in place of the
    /// outlet, with no other page in the app.
    fn alone(&self, page: &str) -> [Frame; 2] {
        let tag = format!("{page}()");
        let plan = self.plan("", ["steps = 0", "steps = 0", &tag]);
        frames(&mut shown(&plan, "/"), [&page.to_lowercase(), "below"])
    }
}

fn shown(plan: &Plan, url: &'static str) -> Host {
    let mut h = Host::new(plan);
    h.engine.open(url).unwrap();
    h.apply(&Op::Present);
    h
}

fn press(h: &mut Host, name: &'static str) {
    h.apply(&Op::Press(name));
    h.apply(&Op::Present);
}

fn frames<const N: usize>(h: &mut Host, names: [&str; N]) -> [Frame; N] {
    names.map(|name| {
        let node = h.node(name);
        h.scene.window_frame(node)
    })
}

const PLAIN: Case = Case {
    shell: "",
    home: "",
    far: "",
};

/// The page on top and the shell have the boxes that they have when no page is below, on a
/// push and on a direct entry. A page below keeps the box it had, and Back puts it in the flow
/// again.
#[test]
fn a_covered_page_takes_no_room_and_keeps_its_box() {
    for (shell, home, far) in [
        ("", "", ""),
        ("padding=20 margin=4", "margin=\"0 auto\" width=200", ""),
        ("height=600", "flex=1", "flex=1"),
        ("", "flex-basis=1000", ""),
        ("height=1200", "flex-grow=1", ""),
        ("height=300", "overflow-y=\"scroll\"", ""),
        ("height=1200 flex-direction=\"row\"", "", ""),
        ("height=600", "min-height=\"100%\"", "min-height=\"100%\""),
        ("align-items=\"center\"", "margin=8 padding=10", "margin=8"),
        (
            "margin=9 position=\"relative\"",
            "",
            "position=\"relative\"",
        ),
        ("overflow-y=\"scroll\" height=300", "max-width=200", ""),
        (
            "padding=5",
            "max-height=\"100%\" margin-inline-start=12",
            "",
        ),
    ] {
        let case = Case { shell, home, far };
        let at = format!("{shell} | {home} | {far}");
        let mut h = case.open("/");
        let first = frames(&mut h, ["home", "rows", "below"]);
        assert_eq!([first[0], first[2]], case.alone("Home"), "{at}");

        press(&mut h, "go");
        assert_eq!(frames(&mut h, ["far", "below"]), case.alone("Far"), "{at}");
        let held = frames(&mut h, ["home", "rows"]);
        assert_eq!(held, [first[0], first[1]], "{at}");
        // Out of the flow, but not a positioned box that would paint over the page on top.
        let home = h.node("home");
        assert!(h.scene.row::<exact_scene::PaintOrder>(home).is_none());

        press(&mut h, "on");
        let third = case.alone("Third");
        assert_eq!(frames(&mut h, ["third", "below"]), third, "{at}");
        let mut direct = case.open("/third");
        assert_eq!(frames(&mut direct, ["third", "below"]), third, "{at}");

        press(&mut h, "leave");
        press(&mut h, "leave");
        assert_eq!(frames(&mut h, ["home", "rows", "below"]), first, "{at}");
    }
}

/// A scroller around the outlet reaches as far as the page on top.
#[test]
fn a_covered_page_leaves_the_scroll_range() {
    let case = Case {
        shell: "testId=\"shell\" position=\"relative\" height=300 overflow-y=\"scroll\"",
        ..PLAIN
    };
    let range = |h: &mut Host| {
        let node = h.node("shell");
        let session = h.engine.session.as_ref().unwrap();
        let slot = h.engine.view.numbers.resolve(&session.reader(), node);
        session.core().scroll_port(slot.unwrap()).unwrap().maximum
    };
    let alone = case.plan("", ["steps = 0", "steps = 0", "Far()"]);
    let mut h = case.open("/");
    press(&mut h, "go");
    assert_eq!(range(&mut h), range(&mut shown(&alone, "/")));
}

/// Each tab has a panel of its own, out of the flow. The pages of one tab share its panel.
#[test]
fn a_page_in_a_tab_opens_where_the_page_below_began() {
    let routes =
        "routes nav:\n  tab home \"/\" Home\n  tab far \"/far\" Far\n  third \"/third\" Third\n";
    let mut h = PLAIN.open_with(routes, "go(nav, url)", "/");
    let home = frames(&mut h, ["home", "rows"]);
    press(&mut h, "go");
    let far = frames(&mut h, ["far"]);
    press(&mut h, "on");
    let third = Some((0., 0., 320., 30.));
    assert_eq!(frames(&mut h, ["third", "far"]), [third, far[0]]);
    press(&mut h, "leave");
    assert_eq!(frames(&mut h, ["far"]), far);
    h.apply(&Op::Open("/"));
    h.apply(&Op::Present);
    assert_eq!(frames(&mut h, ["home", "rows"]), home);
}

/// Report the container of the topmost sheet, as a host does once it shows one.
fn show_sheet(h: &mut Host) {
    let group = h.scene.rows::<exact_scene::Entry>().values();
    let group = group.map(|(entry, _)| entry.modal_group).max().unwrap();
    let placed = h.engine.set_modal_container_bounds(group, 300., 200.);
    assert_eq!(placed, exact_engine_api::Verdict::Accepted);
    h.apply(&Op::Present);
}

/// A full-screen page has no container of its own size. It covers every page below it, also the
/// one that presents a sheet. Android shows a modal page without heights in the same way.
#[test]
fn a_page_that_fills_the_window_covers_the_pages_below() {
    // AppKit shows the third page in the window of the sheet, and reports its size.
    let sheet = "modal detents=\"medium\"";
    let third_covers = !cfg!(exact_host_appkit);
    for (far, third, reported, covers) in [
        ("fullscreen", "", false, true),
        ("modal", "", false, cfg!(exact_android_canvas)),
        (sheet, "fullscreen", true, third_covers),
        (sheet, "fullscreen", false, third_covers),
    ] {
        let routes = ROUTES.replace("\"/far\"", &format!("\"/far\" {far}"));
        let routes = routes.replace("\"/third\"", &format!("\"/third\" {third}"));
        let mut h = PLAIN.open_with(&routes, "push(nav, url)", "/");
        let home = frames(&mut h, ["home", "below"]);
        press(&mut h, "go");
        let (mut top, mut name) = ("far", "Far");
        if reported {
            show_sheet(&mut h);
        }
        if !third.is_empty() {
            press(&mut h, "on");
            (top, name) = ("third", "Third");
        }
        let shown = frames(&mut h, [top, "below"]);
        assert_eq!(
            shown == PLAIN.alone(name),
            covers,
            "{far} {third} {reported}"
        );
        press(&mut h, "leave");
        if third.is_empty() {
            assert_eq!(frames(&mut h, ["home", "below"]), home, "{far}");
        }
    }
}

/// A `modal-on-compact` page is a sheet in a narrow window and covers the page below in a wide one.
#[test]
fn a_resize_moves_the_presenter_into_the_flow_and_out() {
    let routes = ROUTES.replace("\"/far\"", "\"/far\" modal-on-compact detents=\"medium\"");
    let mut h = PLAIN.open_with(&routes, "push(nav, url)", "/");
    let narrow = frames(&mut h, ["home"]);
    press(&mut h, "go");
    let resize = |h: &mut Host, width| {
        h.apply(&Op::Resize(width));
        h.apply(&Op::Present);
    };
    for _ in 0..2 {
        resize(&mut h, 1000.);
        let [home, far] = frames(&mut h, ["home", "far"]).map(Option::unwrap);
        assert_eq!((far.1, far.2), (home.1, 1000.));
        resize(&mut h, 320.);
        assert_eq!(frames(&mut h, ["home"]), narrow);
    }
}

/// The page that presents a sheet stays in the flow below it. A page below that one does not.
#[test]
fn the_page_under_a_sheet_stays_in_place() {
    let routes = ROUTES.replace("\"/third\"", "\"/third\" modal detents=\"medium\"");
    let mut h = PLAIN.open_with(&routes, "push(nav, url)", "/");
    press(&mut h, "go");
    press(&mut h, "on");
    show_sheet(&mut h);
    assert_eq!(frames(&mut h, ["far", "below"]), PLAIN.alone("Far"));
    press(&mut h, "leave");
    assert_eq!(frames(&mut h, ["far", "below"]), PLAIN.alone("Far"));
}

/// Below the width of its split, a detail stands where its list stood.
#[test]
fn a_narrow_split_shows_the_detail_in_place() {
    let routes = "routes nav:\n  home \"/\" split Home width=320:\n    far \"/far\" Far\n    third \"/third\" Third\n";
    // The split reads the width of the other shells in the turn, where both pages share the height.
    // With a written width, the page already has a pane of that width.
    let shared = |shell| Case {
        shell,
        home: "flex=1 min-height=0",
        far: "flex=1 min-height=0",
    };
    for case in [
        PLAIN,
        shared("height=600 max-width=300"),
        shared("height=600 width=300"),
    ] {
        let mut h = case.open_with(routes, "push(nav, url)", "/");
        let home = frames(&mut h, ["home", "below"]);
        press(&mut h, "go");
        assert_eq!(frames(&mut h, ["home"]), [home[0]]);
        assert_eq!(frames(&mut h, ["far", "below"]), case.alone("Far"));
        for width in [1000., 320.] {
            h.apply(&Op::Resize(width));
            h.apply(&Op::Present);
        }
        assert_eq!(frames(&mut h, ["far", "below"]), case.alone("Far"));
        press(&mut h, "leave");
        assert_eq!(frames(&mut h, ["home", "below"]), home);
    }
}

/// A page that is out of the flow already follows the window while another covers it.
#[test]
fn an_absolute_page_keeps_its_own_rule() {
    let case = Case {
        home: "position=\"absolute\" inset=0",
        ..PLAIN
    };
    let mut h = case.open("/");
    press(&mut h, "go");
    h.apply(&Op::Resize(500.));
    h.apply(&Op::Present);
    let [home] = frames(&mut h, ["home"]);
    assert_eq!(home.unwrap().2, 500.);
}

/// Content that a page places in the shell stays there while another page covers it.
#[test]
fn content_out_of_the_flow_keeps_its_place() {
    let source = r#"routes nav:
  home "/" Home
  far "/far" Far
component App:
  action go:
    nav = push(nav, "/far")
  action leave:
    nav = back(nav)
  view:
    column position="relative" height=600 $align:
      outlet
      button "Go" press=go testId="go"
      button "Leave" press=leave testId="leave"
component Home:
  view:
    column testId="home":
      view testId="list" position="absolute" inset=0
      $heading
component Far:
  view:
    text "Far" testId="far" height=40
"#;
    // The page takes room for its heading, only as wide as the shell, or has no size at all.
    for (align, heading) in [
        ("", "text \"Home\" height=50"),
        ("", ""),
        ("align-items=\"start\"", ""),
    ] {
        let source = source.replace("$align", align).replace("$heading", heading);
        let plan = contract::compile(&source).unwrap();
        let mut h = shown(&plan, "/");
        let list = Some((0., 0., 320., 600.));
        assert_eq!(frames(&mut h, ["list"]), [list]);
        press(&mut h, "go");
        assert_eq!(frames(&mut h, ["list"]), [list], "{align} {heading}");
        assert_eq!(frames(&mut h, ["far"])[0].unwrap().1, 0.);
        h.apply(&Op::Resize(500.));
        press(&mut h, "leave");
        let wide = Some((0., 0., 500., 600.));
        assert_eq!(frames(&mut h, ["list"]), [wide], "{align} {heading}");

        // Below the page of a direct entry, a page has no box yet. It fills the window.
        let mut h = shown(&plan, "/far");
        let [home, list, far] = frames(&mut h, ["home", "list", "far"]).map(Option::unwrap);
        assert_eq!((far.1, home), (0., list), "{align} {heading}");
        assert!(list.2 == 320. && list.3 >= 600., "{list:?}");
    }
}

/// A list that opens in an empty page while another covers it reaches to the end of the shell, as
/// it does after Back.
#[test]
fn a_list_that_arrives_below_another_page_fills_the_shell() {
    let source = r#"routes nav:
  home "/" Home
  far "/far" Far
component App:
  action go:
    nav = push(nav, "/far")
  action leave:
    nav = back(nav)
  view:
    column $shell:
      $above
      column:
        outlet
      button "Go" press=go testId="go"
      button "Leave" press=leave testId="leave"
component Home:
  state ready = false
  action fill:
    ready = true
  view:
    column testId="home":
      button "Fill" press=fill testId="fill" position="absolute" top=200
      if ready:
        view testId="list" position="absolute" inset=0
component Far:
  view:
    text "Far" testId="far" height=40
"#;
    for (align, above, top) in [
        ("", "", 0.),
        ("align-items=\"start\"", "", 0.),
        (
            "padding=8 border=\"2px solid red\"",
            "text \"Above\" height=50",
            60.,
        ),
    ] {
        let shell = format!("position=\"relative\" height=600 width=300 {align}");
        let source = source.replace("$shell", &shell).replace("$above", above);
        let mut h = shown(&contract::compile(&source).unwrap(), "/");
        press(&mut h, "go");
        press(&mut h, "fill");
        let [list, far] = frames(&mut h, ["list", "far"]).map(Option::unwrap);
        press(&mut h, "leave");
        let after = frames(&mut h, ["list"])[0].unwrap();
        assert_eq!((list.1, far.1), (top, top), "{align}");
        assert_eq!(list.1 + list.3, after.1 + after.3, "{align}");
        assert_eq!(list.2, 300., "{align}");
    }
}

/// Nothing below a page moves it: neither an empty page and its gap nor what arrives in it.
/// That still moves the rest of its own page.
#[test]
fn a_page_that_fills_below_another_moves_nothing() {
    let source = r#"routes nav:
  home "/"
  far "/far"
component App:
  state ready = false
  action go:
    nav = push(nav, "/far")
  action fill:
    ready = true
  action leave:
    nav = back(nav)
  view:
    column gap=12 navigationKey=`${top(nav).id}`:
      button "Go" press=go testId="go" height=20
      button "Fill" press=fill testId="fill" height=20
      button "Leave" press=leave testId="leave" height=20
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` testId=e.name:
          if e.name == "far":
            text "Far" height=40
          elif ready:
            text "Rows" height=300
          $rest
"#;
    let mut h = shown(
        &contract::compile(&source.replace("$rest", "")).unwrap(),
        "/",
    );
    let at = |height| Some((0., 96., 320., height));
    press(&mut h, "go");
    assert_eq!(frames(&mut h, ["home", "far"]), [at(0.), at(40.)]);
    press(&mut h, "fill");
    assert_eq!(frames(&mut h, ["home", "far"]), [at(300.), at(40.)]);
    press(&mut h, "leave");
    assert_eq!(frames(&mut h, ["home"]), [at(300.)]);

    let rest = r#"if e.name == "home":
            column position="relative" height=20:
              column:
                view testId="badge" position="absolute" top=4 left=4 width=8 height=8
            dialog id="note" testId="note":
              if ready:
                text "More" height=300
              text "Note" height=20
            table:
              tr:
                td testId="cell":
                  text "Cell""#;
    let source = source.replace("$rest", rest);
    let mut h = shown(&contract::compile(&source).unwrap(), "/");
    h.engine.session.as_mut().unwrap().open_modal("note");
    h.apply(&Op::Present);
    let names = ["badge", "cell", "note"];
    let first = frames(&mut h, names).map(Option::unwrap);
    press(&mut h, "go");
    assert_eq!(frames(&mut h, names).map(Option::unwrap), first);
    press(&mut h, "fill");
    let after = frames(&mut h, names).map(Option::unwrap);
    // The dialog has a place of its own and grows there.
    let moved = [0, 1].map(|i| (first[i].0, first[i].1 + 300., first[i].2, first[i].3));
    assert_eq!([after[0], after[1]], moved);
    assert_eq!(after[2].3, first[2].3 + 300.);
    press(&mut h, "leave");
    assert_eq!(frames(&mut h, names).map(Option::unwrap), after);
}

/// A dialog has a place of its own in the window. The pages of an outlet in it stay there.
#[test]
fn pages_in_a_dialog_keep_their_place_in_it() {
    let source = r#"routes nav:
  home "/" Home
  far "/far" Far
component App:
  action go:
    nav = push(nav, "/far")
  view:
    column:
      dialog id="flow" border="2px solid red" padding=10:
        button "Go" press=go testId="go" height=20
        outlet
component Home:
  view:
    text "Home" testId="home" height=50
component Far:
  view:
    text "Far" testId="far" height=40
"#;
    let mut h = shown(&contract::compile(source).unwrap(), "/");
    h.engine.session.as_mut().unwrap().open_modal("flow");
    h.apply(&Op::Present);
    let [home] = frames(&mut h, ["home"]).map(Option::unwrap);
    let [go] = frames(&mut h, ["go"]).map(Option::unwrap);
    press(&mut h, "go");
    // The dialog is now lower, and stands in the middle of the window.
    let [covered, far, button] = frames(&mut h, ["home", "far", "go"]).map(Option::unwrap);
    let place = |(x, y, ..): (f32, f32, f32, f32), of: (f32, f32, f32, f32)| (x - of.0, y - of.1);
    assert_eq!(place(covered, button), place(home, go));
    assert_eq!(place(far, button), place(home, go));
}

/// A guard sends a launch to another page, which covers the page below as any page does.
#[test]
fn a_launch_that_a_guard_redirects_opens_in_place() {
    let source = r#"routes nav:
  home "/" Home
  secret "/secret" Secret:
    when signedIn else redirect login
  login "/login" Login
component App:
  state signedIn = false
  view:
    column:
      outlet
component Home:
  view:
    text "Home" testId="home" height=300
component Secret:
  view:
    text "Secret"
component Login:
  view:
    text "Login" testId="login" height=40
"#;
    let mut h = shown(&contract::compile(source).unwrap(), "/secret");
    assert_eq!(frames(&mut h, ["login"]), [Some((0., 0., 320., 40.))]);
}

/// An app draws its own stack. A page that mounts after the router moved covers the page
/// below only then, and until it unmounts. A style that changes below a page applies once that
/// page is on top again.
#[test]
fn a_late_page_covers_the_page_below_once_it_mounts() {
    let source = r#"routes nav:
  home "/"
  far "/far"
component App:
  state ready = false
  state wide = false
  action go:
    nav = push(nav, "/far")
  action fill:
    ready = !ready
  action widen:
    wide = !wide
  action leave:
    nav = back(nav)
  view:
    column navigationKey=`${top(nav).id}`:
      button "Go" press=go testId="go" height=20
      button "Fill" press=fill testId="fill" height=20
      button "Widen" press=widen testId="widen" height=20
      button "Leave" press=leave testId="leave" height=20
      for e in stack(nav) key=e.id:
        if e.name == "home" || ready:
          column navigationKey=`${e.id}` testId=e.name height=(e.name == "home" ? 100 : 40) width=(wide ? 200 : 100) $inset=(wide ? 20 : 0)
      text "Below" testId="below" height=20
"#;
    for inset in ["margin-left", "position=\"relative\" left"] {
        late_page(&source.replace("$inset", inset));
    }
}

fn late_page(source: &str) {
    let mut h = shown(&contract::compile(source).unwrap(), "/");
    // Home, the page that covers it, and the text after them. A wide page is set in by 20.
    let page = |width: f32, height| Some(((width - 100.) / 5., 80., width, height));
    let check = |h: &mut Host, step, home: f32, far: Option<f32>, below: f32| {
        press(h, step);
        let [first, text] = frames(h, ["home", "below"]);
        assert_eq!(first, page(home, 100.), "{step}");
        assert_eq!(text.unwrap().1, below, "{step}");
        if let Some(width) = far {
            assert_eq!(frames(h, ["far"]), [page(width, 40.)], "{step}");
        }
    };
    check(&mut h, "go", 100., None, 180.);
    check(&mut h, "fill", 100., Some(100.), 120.);
    check(&mut h, "fill", 100., None, 180.);
    check(&mut h, "fill", 100., Some(100.), 120.);
    check(&mut h, "widen", 100., Some(200.), 120.);
    // Home has its first styles again, which are those of the box it keeps.
    check(&mut h, "widen", 100., Some(100.), 120.);
    check(&mut h, "leave", 100., None, 180.);
    check(&mut h, "go", 100., Some(100.), 120.);
    check(&mut h, "widen", 100., Some(200.), 120.);
    check(&mut h, "leave", 200., None, 180.);
}
