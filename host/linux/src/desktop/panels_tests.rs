//! Popover panels in a real window, with a real pointer and keyboard.
use super::tests::{cancel_around_a_claim, in_window, labelled, Hand};
use super::*;
use gtk4::prelude::GtkWindowExt;
use gtk4::AccessibleRole as Ar;
use std::time::Duration;

/// The shown box around `widget` that has a role.
fn with_role(widget: &Widget, role: Ar) -> Widget {
    let mut around = std::iter::successors(Some(widget.clone()), |w| w.parent());
    around.find(|w| w.accessible_role() == role).unwrap()
}

impl Hand {
    fn says(&self, text: &str) -> Option<Widget> {
        labelled(self.0.upcast_ref(), text)
    }

    fn at(&self, text: &str) -> Option<[i32; 4]> {
        let label = self.says(text)?;
        bounds(&label.parent()?, &self.0)
    }

    async fn gone(&self, text: &str) {
        self.eventually(|window| labelled(window.upcast_ref(), text).is_none())
            .await;
    }

    /// Wait until the window shows `text`, and its button or box is `at` this place.
    async fn stands(&self, text: &str, at: impl Fn([i32; 4]) -> bool) {
        for _ in 0..250 {
            if self.at(text).is_some_and(&at) {
                return;
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        panic!("{text} is at {:?}", self.at(text));
    }

    /// Wait until the window has painted once more.
    async fn paints(&self) {
        let clock = self.0.frame_clock().unwrap();
        let painted = Rc::new(Cell::new(false));
        let after = painted.clone();
        let watch = clock.connect_after_paint(move |_| after.set(true));
        self.0.queue_draw();
        self.eventually(|_| painted.get()).await;
        clock.disconnect(watch);
    }

    /// The label or field that has the focus.
    fn focus(&self) -> Option<Widget> {
        GtkWindowExt::focus(&self.0)
    }

    /// The button that says `text`.
    fn button(&self, text: &str) -> Widget {
        let label = self.says(text).unwrap();
        label.ancestor(Button::static_type()).unwrap()
    }
}

/// A date picker beside its field, with a menu and another panel in it.
const PICKER: &str = r#"component App:
  state date = "none"
  state draft = ""
  state zone = "UTC"
  state beside = 0
  action pick(day: string):
    date = day
  action move(name: string):
    zone = name
  action press:
    beside = beside + 1
  view:
    column width=500 height=460 gap=8:
      row anchor-name="--start" width=300 height=40 gap=8 align-items="center":
        text `Start ${date}` width=120
        button "Choose" popovertarget="calendar" width=100
      button `Beside ${beside}` press=press width=120 margin-left=360
      button `Under ${beside}` press=press width=330 height=300
      text `Note ${draft}, zone ${zone}`
      column id="calendar" popover="auto" role="dialog" aria-label="Pick a date" position-anchor="--start" width=300 gap=8 padding=12:
        text "October"
        input bind=draft autofocus=true aria-label="Note" height=36
        for day in ["1 Oct", "2 Oct"] key=day:
          button day press=pick(day) popovertarget="calendar" popovertargetaction="hide" width=100
        button "Zone" popovertarget="zones" width=80
        button "More" popovertarget="more" width=80
        button "Done" popovertarget="calendar" popovertargetaction="hide" width=80
        column id="zones" popover="auto" position-area="right span-bottom" width=140 padding=8:
          button "Tokyo" press=move("Tokyo") popovertarget="zones" popovertargetaction="hide"
      column id="more" popover="auto" role="menu":
        button "Clear" role="menuitem" press=pick("none") popovertarget="more" popovertargetaction="hide"
"#;

async fn pick_a_date() {
    let hand = Hand::opened("Choose").await;
    let choose = hand.button("Choose");
    let expanded = |open: bool| {
        let state = gtk4::AccessibleState::Expanded;
        assert!(gtk4::test_accessible_has_state(&choose, state));
        assert_eq!(expands(&choose), open);
    };
    let popup = gtk4::AccessibleProperty::HasPopup;
    assert!(!gtk4::test_accessible_has_property(&choose, popup));
    expanded(false);
    let [_, y, _, h] = hand.at("Start none").unwrap();
    hand.click("1", "Choose").await;
    hand.shows("October").await;
    // The panel stands below the whole row, not below the button, and its field has the focus.
    let left = hand.at("Start none").unwrap()[0];
    hand.stands("October", |[px, py, ..]| (px, py) == (left, y + h))
        .await;
    hand.eventually(|_| hand.focus().is_some_and(|w| w.is::<gtk4::Text>()))
        .await;
    expanded(true);
    let panel = with_role(&hand.says("October").unwrap(), Ar::Dialog);
    let label = gtk4::AccessibleProperty::Label;
    assert!(gtk4::test_accessible_has_property(&panel, label));

    // The surface follows the desktop, and so does the text on it.
    let light = shade(&hand, &panel);
    let dark = |on| {
        let settings = hand.0.settings();
        settings.set_gtk_application_prefer_dark_theme(on);
    };
    dark(true);
    hand.eventually(|_| shade(&hand, &panel) < light / 2).await;
    dark(false);
    hand.eventually(|_| shade(&hand, &panel) == light).await;

    // The controls keep their keys. Only a menu takes the arrows, Home and Tab.
    for key in ["a", "c", "Left", "b", "Home", "End", "Down", "Up"] {
        hand.key(key).await;
    }
    hand.shows("Note abc, zone UTC").await;
    assert!(hand.says("October").is_some());
    hand.key("Tab").await;
    hand.focused("1 Oct").await;
    hand.key("shift+Tab").await;
    hand.key("shift+Tab").await;
    // In the order of the page, the panel comes after its opener.
    hand.focused("Choose").await;
    hand.key("Tab").await;
    hand.key("Tab").await;
    hand.key("Tab").await;
    hand.focused("2 Oct").await;
    hand.key("space").await;
    hand.shows("Start 2 Oct").await;
    hand.gone("October").await;
    hand.focused("Choose").await;
    expanded(false);

    // Escape gives the focus back, and so does the button inside.
    hand.key("space").await;
    hand.shows("October").await;
    hand.key("Escape").await;
    hand.gone("October").await;
    hand.focused("Choose").await;
    hand.click("1", "Choose").await;
    hand.click("1", "Done").await;
    hand.gone("October").await;
    hand.focused("Choose").await;

    // A press on the empty part of the panel stays there. The button under it hears nothing: it
    // would count too.
    hand.click("1", "Choose").await;
    hand.shows("October").await;
    let title = hand.says("October").unwrap().parent().unwrap();
    hand.over(&title, 0.98, &["click", "1"]).await;
    hand.click("1", "Zone").await;
    hand.shows("Tokyo").await;
    assert!(hand.says("Under 0").is_some());
    // A press outside closes the panel and reaches its own target.
    hand.click("1", "Beside 0").await;
    hand.shows("Beside 1").await;
    hand.gone("October").await;
    hand.focused("Beside 1").await;
    // The opener closes what it opened.
    hand.click("1", "Choose").await;
    hand.shows("October").await;
    hand.click("1", "Choose").await;
    hand.gone("October").await;
    hand.focused("Choose").await;
    hand.0.close();
}

/// The green of `widget` near its left top corner, where nothing is over its background.
fn shade(hand: &Hand, widget: &Widget) -> u8 {
    let frame = gtk4::Snapshot::new();
    let size = (widget.width().into(), widget.height().into());
    gtk4::WidgetPaintable::new(Some(widget)).snapshot(&frame, size.0, size.1);
    let Some(node) = frame.to_node() else {
        return u8::MAX;
    };
    let spot = gtk4::graphene::Rect::new(6., 60., 1., 1.);
    let mut pixel = [0; 4];
    let picture = hand.0.renderer().unwrap().render_texture(node, Some(&spot));
    picture.download(&mut pixel, 4);
    pixel[1]
}

pub(in crate::desktop) fn expands(widget: &Widget) -> bool {
    use gtk4::ffi;
    use gtk4::glib::translate::{from_glib_full, ToGlibPtr};
    let accessible: &gtk4::Accessible = widget.upcast_ref();
    let differs: Option<glib::GString> = unsafe {
        from_glib_full(ffi::gtk_test_accessible_check_state(
            accessible.to_glib_none().0,
            ffi::GTK_ACCESSIBLE_STATE_EXPANDED,
            glib::ffi::GTRUE,
        ))
    };
    differs.is_none()
}

fn run(name: &str, source: &str, hand: impl std::future::Future<Output = ()> + 'static) {
    let name = format!("layers::panels_tests::{name}");
    in_window(&name, contract::compile(source).unwrap(), hand);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_date_picker_opens_beside_its_field() {
    run(
        "a_date_picker_opens_beside_its_field",
        PICKER,
        pick_a_date(),
    );
}

async fn go_through_the_layers() {
    let hand = Hand::opened("Choose").await;
    let open = async |text: &str, shows: &str| {
        hand.click("1", text).await;
        hand.shows(shows).await;
    };
    open("Choose", "October").await;
    open("More", "Clear").await;
    hand.focused("Clear").await;
    // Tab leaves the menu and not the panel around it.
    hand.key("Tab").await;
    hand.gone("Clear").await;
    hand.focused("More").await;
    assert!(hand.says("October").is_some());
    open("Zone", "Tokyo").await;
    let [x, y, w, _] = hand.at("Zone").unwrap();
    hand.stands("Tokyo", |[px, py, ..]| px >= x + w && py >= y)
        .await;
    hand.key("Escape").await;
    hand.gone("Tokyo").await;
    assert!(hand.says("October").is_some());
    // The menu takes the place of the inner panel, and a press in the outer one closes the menu.
    open("Zone", "Tokyo").await;
    open("More", "Clear").await;
    hand.gone("Tokyo").await;
    hand.click("1", "October").await;
    hand.gone("Clear").await;
    assert!(hand.says("October").is_some());
    // A button of the outer panel works while an inner one is open.
    open("Zone", "Tokyo").await;
    hand.click("1", "1 Oct").await;
    hand.shows("Start 1 Oct").await;
    hand.gone("October").await;
    assert!(hand.says("Tokyo").is_none());
    open("Choose", "October").await;
    open("Zone", "Tokyo").await;
    hand.click("1", "Tokyo").await;
    hand.shows("Note , zone Tokyo").await;
    hand.gone("Tokyo").await;
    hand.focused("Zone").await;
    open("More", "Clear").await;
    hand.key("Return").await;
    hand.shows("Start none").await;
    hand.focused("More").await;
    // With both open, a press outside closes both.
    open("Zone", "Tokyo").await;
    hand.click("1", "Beside 0").await;
    hand.gone("October").await;
    hand.gone("Tokyo").await;
    hand.shows("Beside 1").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_menu_and_a_panel_open_in_a_panel() {
    let name = "a_menu_and_a_panel_open_in_a_panel";
    run(name, PICKER, go_through_the_layers());
}

/// The page is taller than the window, and one opener is at its end.
const MOVING: &str = r#"component App:
  state kind = "Bug"
  view:
    column width=400:
      box height=200
      button "Filter" popovertarget="filter" width=100 height=40
      box height=150
      button "Low" popovertarget="low" width=100 height=40
      box height=900
      button "Last" popovertarget="low" width=100 height=40
      column id="filter" popover="auto" width=200 padding=8 gap=8:
        text "Filters"
        select bind=kind aria-label="Kind":
          option "Bug"
          option "Idea"
        scroll height=60:
          column:
            for row in ["Row 1", "Row 2", "Row 3", "Row 4"] key=row:
              button row height=30 flex-shrink=0
      column id="low" popover="auto" width=200 height=120:
        text "Lower"
"#;

async fn follow_the_page() {
    let hand = Hand::opened("Filter").await;
    let body = hand
        .button("Filter")
        .ancestor(gtk4::ScrolledWindow::static_type());
    let page = body
        .and_downcast::<gtk4::ScrolledWindow>()
        .unwrap()
        .vadjustment();
    let height = hand.0.child().unwrap().height();
    assert!(height < 600, "{height}");
    // Without room below, the panel flips above.
    hand.click("1", "Low").await;
    hand.shows("Lower").await;
    let place = |text: &str| hand.at(text).unwrap();
    let low = place("Low");
    hand.stands("Lower", |[_, y, ..]| y == low[1] - 120).await;
    hand.key("Escape").await;
    hand.gone("Lower").await;

    hand.click("1", "Filter").await;
    hand.shows("Filters").await;
    let below = |hand: &Hand| {
        let ([_, y, _, h], [_, top, ..]) = (hand.at("Filter")?, hand.at("Filters")?);
        Some(top - y - h)
    };
    assert_eq!(below(&hand), Some(0));
    // No frame shows the panel away from its button.
    let (seen, apart) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let clock = hand.0.frame_clock().unwrap();
    let (window, count, wrong) = (Hand(hand.0.clone()), seen.clone(), apart.clone());
    let watch = clock.connect_paint(move |_| {
        if let Some(gap) = below(&window) {
            count.set(count.get() + 1);
            wrong.set(wrong.get() + i32::from(gap != 0));
        }
    });
    let top = place("Filter")[1];
    for by in [30., 60., 90., 120.] {
        page.set_value(by);
        hand.stands("Filter", |[_, y, ..]| y == top - by as i32)
            .await;
        hand.paints().await;
    }
    clock.disconnect(watch);
    assert!(seen.get() >= 4, "{}", seen.get());
    assert_eq!(apart.get(), 0, "of {} frames", seen.get());

    // The list of the select closes alone.
    let list = first::<gtk4::DropDown>(&hand.says("Filters").unwrap().parent().unwrap()).unwrap();
    let opened = || first::<gtk4::Popover>(list.upcast_ref()).is_some_and(|p| p.is_mapped());
    let ready = || {
        hand.focus()
            .is_some_and(|w| w == list || w.is_ancestor(&list))
    };
    list.grab_focus();
    for _ in 0..2 {
        hand.eventually(|_| ready() && !opened()).await;
        hand.key("space").await;
        hand.eventually(|_| opened()).await;
        hand.key("Escape").await;
        hand.eventually(|_| !opened()).await;
    }
    assert!(hand.says("Filters").is_some());

    // The panel closes once its button has left the view, and the page stays where it is.
    page.set_value(300.);
    hand.gone("Filters").await;
    hand.paints().await;
    assert_eq!(page.value(), 300.);
    assert_eq!(hand.focus(), Some(hand.button("Filter")));

    // The page opened far above this button.
    page.set_value(page.upper());
    hand.paints().await;
    hand.click("1", "Last").await;
    hand.shows("Lower").await;
    let last = place("Last");
    hand.stands("Lower", |[_, y, ..]| y == last[1] - 120).await;
    hand.0.close();
}

fn first<T: IsA<Widget>>(widget: &Widget) -> Option<T> {
    if let Some(found) = widget.downcast_ref::<T>() {
        return Some(found.clone());
    }
    let mut inner = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    inner.find_map(|w| first(&w))
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_follows_its_opener_and_closes_when_it_leaves() {
    let name = "a_panel_follows_its_opener_and_closes_when_it_leaves";
    run(name, MOVING, follow_the_page());
}

const MANUAL: &str = r##"component App:
  state named = true
  action rename:
    named = false
  view:
    column width=500 height=440 gap=8 align-items="flex-start":
      row gap=8:
        button "Keep" popovertarget="kept" width=90
        button "Other" popovertarget="other" width=90
        button "Auto" popovertarget="auto" width=90 testId="open"
        button "Drop" popovertarget="kept" popovertargetaction="hide" width=90
        button "Unname" press=rename width=90
      if named:
        box anchor-name="--box" width=80 height=30 margin-left=300 margin-top=150
      text "Words" contextPopover="actions" testId="words"
      column id="kept" popover="manual" width=90 height=100 background-color="#204060":
        text "Kept" color="#ffffff"
      column id="other" popover="manual" position-anchor="--box" width=90 height=80:
        text "Second"
      column id="auto" popover="auto" testId="auto" width=140 height=100:
        text "Third"
        text "Aim" contextPopover="actions" testId="aim"
      column id="actions" popover="auto" role="menu" testId="actions":
        button "Act" role="menuitem" popovertarget="actions" popovertargetaction="hide"
"##;

#[test]
fn a_context_menu_leaves_only_its_own_panel_open() {
    let plan = contract::compile(MANUAL).unwrap();
    let size = (500, 440);
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), size, api::desktop_links()).unwrap();
    host.frame().unwrap();
    let [open, panel, aim, words, menu] =
        ["open", "auto", "aim", "words", "actions"].map(|id| host.find(id).unwrap());
    host.press(open).unwrap();
    for (hit, shown) in [
        (aim, vec![panel, menu]),
        (aim, vec![panel, menu]),
        (words, vec![menu]),
    ] {
        host.ask_context(hit, &crate::host::shortcut::Ask::at([40, 50, 0, 0]))
            .unwrap();
        host.frame().unwrap();
        let open: Vec<_> = host.menus.stack.iter().map(|b| b.root.node).collect();
        assert_eq!(open, shown);
    }
}

async fn keep_manual_panels() {
    let hand = Hand::opened("Keep").await;
    for (button, text) in [("Keep", "Kept"), ("Other", "Second"), ("Auto", "Third")] {
        hand.click("1", button).await;
        hand.shows(text).await;
    }
    // Escape closes the automatic panel, then nothing.
    hand.key("Escape").await;
    hand.gone("Third").await;
    hand.key("Escape").await;
    hand.click("1", "Words").await;
    hand.click("1", "Auto").await;
    hand.shows("Third").await;
    assert!(hand.says("Kept").is_some() && hand.says("Second").is_some());
    // The menu of an element in a panel leaves the panel open, and one on the page closes it.
    hand.click("3", "Aim").await;
    hand.focused("Act").await;
    assert!(hand.says("Third").is_some());
    hand.key("Escape").await;
    hand.gone("Act").await;
    assert!(hand.says("Third").is_some());
    hand.click("3", "Words").await;
    hand.focused("Act").await;
    hand.gone("Third").await;
    assert!(hand.says("Kept").is_some() && hand.says("Second").is_some());
    hand.key("Escape").await;
    hand.gone("Act").await;
    // A button elsewhere closes one, and its own button the other.
    hand.click("1", "Drop").await;
    hand.gone("Kept").await;
    assert!(hand.says("Second").is_some());
    hand.click("1", "Other").await;
    hand.gone("Second").await;
    // A panel leaves with the box that it names, although its button shows.
    hand.click("1", "Other").await;
    hand.shows("Second").await;
    hand.click("1", "Unname").await;
    hand.gone("Second").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_manual_panel_stays_until_a_button_closes_it() {
    let name = "a_manual_panel_stays_until_a_button_closes_it";
    run(name, MANUAL, keep_manual_panels());
}

const IN_DIALOG: &str = r#"component App:
  state day = "none"
  action pick(name: string):
    day = name
  view:
    column width=500 height=440:
      button "Edit" commandfor="edit" command="show-modal" width=100
      button "Page" popovertarget="page" width=100
      text `Day ${day}`
      column id="page" popover="manual" width=100 height=60 position-area="right":
        text "Behind"
      dialog id="edit" aria-label="Edit" width=260 height=200:
        button "Close" commandfor="edit" command="close" width=100
        button "Day" popovertarget="days" width=100
        column id="days" popover="auto" width=140 padding=8 gap=8:
          input aria-label="Filter" autofocus=true height=34
          button "Monday" press=pick("Monday") popovertarget="days" popovertargetaction="hide"
"#;

async fn open_in_a_dialog() {
    let hand = Hand::opened("Edit").await;
    hand.click("1", "Page").await;
    hand.shows("Behind").await;
    hand.click("1", "Edit").await;
    hand.shows("Close").await;
    hand.gone("Behind").await;
    hand.click("1", "Day").await;
    hand.shows("Monday").await;
    hand.eventually(|_| hand.focus().is_some_and(|w| w.is::<gtk4::Text>()))
        .await;
    let [x, y, _, h] = hand.at("Day").unwrap();
    let panel = |[px, py, ..]: [i32; 4]| (x..x + 20).contains(&px) && py >= y + h;
    hand.stands("Monday", panel).await;
    // Escape closes the panel and leaves the dialog.
    hand.key("Escape").await;
    hand.gone("Monday").await;
    hand.focused("Day").await;
    assert!(hand.says("Close").is_some());
    hand.click("1", "Day").await;
    hand.click("1", "Monday").await;
    hand.shows("Day Monday").await;
    hand.focused("Day").await;
    // The dialog takes its panel with it.
    hand.click("1", "Day").await;
    hand.shows("Monday").await;
    hand.click("1", "Close").await;
    hand.gone("Close").await;
    hand.gone("Monday").await;
    hand.focused("Edit").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_opens_in_a_dialog() {
    run("a_panel_opens_in_a_dialog", IN_DIALOG, open_in_a_dialog());
}

/// Two layers can be open that do not lead to each other, when a manual panel is under one.
const APART: &str = r#"component App:
  state text = ""
  state note = ""
  state asked = 0
  state named = true
  action ask:
    asked = asked + 1
  action rename:
    named = false
  view:
    column width=500 height=440 gap=8 align-items="flex-start":
      row gap=8:
        button "Keep" popovertarget="kept" width=90
        button "Auto" popovertarget="auto" width=90
        button `Lost ${asked}` press=ask popovertarget="lost" width=90
        button "Unname" press=rename width=90
      box height=130
      text "Plain"
      input bind=text aria-label="Page" width=200 height=36
      text `Page ${text}.`
      scroll width=200 height=40:
        if named:
          box anchor-name="--box" width=80 height=30
      column id="kept" popover="manual" width=120 height=120:
        text "Kept"
        scroll height=50:
          column:
            button "Inner" popovertarget="inner" width=100 height=30 flex-shrink=0
            button "Next" width=100 height=30 flex-shrink=0
      column id="inner" popover="auto" position-area="right span-bottom" width=120 height=60:
        button "Deep" width=100
      column id="auto" popover="auto" width=140 height=100:
        text "Third"
        input bind=note autofocus=true aria-label="Note" height=36
      column id="lost" popover="auto" position-anchor="--box" width=140 height=60:
        text "Nowhere"
        input autofocus=true aria-label="Lost" height=36
"#;

async fn press_outside() {
    let hand = Hand::opened("Auto").await;
    let types = |hand: &Hand| hand.focus().filter(|w| w.is::<gtk4::Text>());
    let open = async || {
        hand.click("1", "Auto").await;
        hand.shows("Third").await;
        hand.eventually(|_| types(&hand).is_some()).await;
        types(&hand).unwrap()
    };
    // The press moves the focus as it begins, and closes the panel as it ends.
    let note = open().await;
    let page = first::<gtk4::Text>(&hand.says("Plain").unwrap().parent().unwrap());
    let page = page.filter(|w| *w != note).unwrap();
    hand.over(page.upcast_ref(), 0.5, &["mousedown", "1"]).await;
    hand.eventually(|_| types(&hand).as_ref() == Some(&page.clone().upcast()))
        .await;
    assert!(hand.says("Third").is_some());
    hand.run(&["mouseup", "1"]).await;
    hand.gone("Third").await;
    hand.key("a").await;
    hand.shows("Page a.").await;
    open().await;
    let keep = hand.button("Keep");
    hand.click_in("1", &keep, 0.5).await;
    hand.gone("Third").await;
    hand.shows("Kept").await;
    hand.focused("Keep").await;
    hand.click("1", "Keep").await;
    hand.gone("Kept").await;
    // Nothing takes this press, so the focus does not get lost with the field.
    open().await;
    hand.click("1", "Plain").await;
    hand.gone("Third").await;
    hand.focused("Auto").await;

    // Escape first ends the text that an input method has not finished.
    let note = open().await;
    note.emit_by_name::<()>("preedit-changed", &[&"n"]);
    hand.key("Escape").await;
    hand.paints().await;
    assert!(hand.says("Third").is_some());
    note.emit_by_name::<()>("preedit-changed", &[&""]);
    hand.eventually(|_| types(&hand).is_some()).await;
    glib::timeout_future(Duration::from_millis(100)).await;
    hand.key("Escape").await;
    hand.gone("Third").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_outside_leaves_the_focus_where_it_lands() {
    let name = "a_press_outside_leaves_the_focus_where_it_lands";
    run(name, APART, press_outside());
}

const CROSSED: &str = r#"component App:
  state page = 0
  state inside = 0
  action press:
    page = page + 1
  action touch:
    inside = inside + 1
  view:
    column width=500 height=400 gap=8 align-items="flex-start":
      button "Open" popovertarget="card" width=100
      box height=200
      button `Page ${page}` press=press width=100
      column id="card" popover="auto" ROLE width=140 height=100:
        button `Inside ${inside}` press=touch width=100
"#;

/// A press that crosses the edge of a popover, and one on its button that ends elsewhere, leave it
/// open. Each click inside shows that it is open still, and that the press before it did nothing.
async fn cross_the_edge() {
    let hand = Hand::opened("Open").await;
    let button = |text: &str| hand.button(text);
    hand.click("1", "Open").await;
    hand.shows("Inside 0").await;
    for (at, (from, to)) in [("Inside", "Page"), ("Page", "Inside"), ("Open", "Page")]
        .into_iter()
        .enumerate()
    {
        let named = |name: &str| match name {
            "Inside" => button(&format!("Inside {at}")),
            "Page" => button("Page 0"),
            name => button(name),
        };
        let (begins, ends) = (named(from), named(to));
        hand.over(&begins, 0.5, &["mousedown", "1"]).await;
        hand.over(&ends, 0.5, &["mouseup", "1"]).await;
        hand.click("1", &format!("Inside {at}")).await;
        hand.shows(&format!("Inside {}", at + 1)).await;
    }
    let page = button("Page 0");
    hand.over(&page, 0.5, &["mousedown", "1"]).await;
    hand.paints().await;
    assert!(hand.says("Inside 3").is_some());
    hand.run(&["mouseup", "1"]).await;
    hand.gone("Inside 3").await;
    hand.shows("Page 1").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_that_crosses_the_edge_of_a_panel_leaves_it_open() {
    let name = "a_press_that_crosses_the_edge_of_a_panel_leaves_it_open";
    let source = CROSSED.replace(" ROLE", "");
    run(name, &source, cross_the_edge());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_that_crosses_the_edge_of_a_menu_leaves_it_open() {
    let name = "a_press_that_crosses_the_edge_of_a_menu_leaves_it_open";
    let source = CROSSED.replace("ROLE", "role=\"menu\"");
    run(name, &source, cross_the_edge());
}

const TAKEN: &str = r#"component App:
  state moves = 0
  state presses = 0
  action follow:
    moves = moves + 1
  action press:
    presses = presses + 1
  view:
    column width=500 height=400 gap=8 align-items="flex-start":
      button "Open" popovertarget="card" width=100
      box height=150
      text "Words to select" width=200 height=40
      column pointermove=follow width=200 height=40:
        text "Track" width=100 height=40
      button `Page ${presses}` press=press width=100
      column id="card" popover="auto" width=140 height=100:
        text "Card"
"#;

/// Text that selects, an element that follows a drag and a button each take the press.
async fn take_the_press() {
    let hand = Hand::opened("Open").await;
    for around in [false, true] {
        if around {
            cancel_around_a_claim(&hand.0);
        }
        for (on, drags) in [
            ("Words to select", false),
            ("Words to select", true),
            ("Track", true),
            (if around { "Page 1" } else { "Page 0" }, false),
        ] {
            hand.click("1", "Open").await;
            hand.shows("Card").await;
            let widget = hand.says(on).unwrap();
            hand.over(&widget, 0.2, &["mousedown", "1"]).await;
            if drags {
                hand.over(&widget, 0.4, &[]).await;
                hand.over(&widget, 0.6, &[]).await;
            }
            hand.paints().await;
            assert!(hand.says("Card").is_some(), "{on}");
            hand.run(&["mouseup", "1"]).await;
            hand.gone("Card").await;
        }
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_press_outside_that_something_takes_closes_a_panel() {
    let name = "a_press_outside_that_something_takes_closes_a_panel";
    run(name, TAKEN, take_the_press());
}

async fn open_apart() {
    let hand = Hand::opened("Keep").await;
    // Tab goes from the button in a scroller into its panel, and on in the scroller.
    hand.click("1", "Keep").await;
    hand.shows("Kept").await;
    // A button that is not directly in a popover is a custom one, which draws its own words.
    let inner = || first::<Button>(&hand.says("Kept")?.parent()?);
    let button = inner().unwrap();
    hand.click_in("1", button.upcast_ref(), 0.5).await;
    hand.shows("Deep").await;
    let [_, y, ..] = bounds(button.upcast_ref(), &hand.0).unwrap();
    hand.stands("Deep", |[x, top, ..]| x >= 100 && top == y)
        .await;
    hand.key("Tab").await;
    hand.focused("Deep").await;
    hand.key("Tab").await;
    let next = button.next_sibling();
    hand.eventually(|_| hand.focus() == next).await;
    hand.key("Escape").await;
    hand.gone("Deep").await;
    hand.click("1", "Keep").await;
    hand.gone("Kept").await;

    // A panel that opens from a manual one closes the automatic one that does not lead to it.
    hand.click("1", "Auto").await;
    hand.shows("Third").await;
    hand.button("Keep").grab_focus();
    hand.key("space").await;
    hand.shows("Kept").await;
    assert!(hand.says("Third").is_some());
    inner().unwrap().grab_focus();
    hand.key("space").await;
    hand.shows("Deep").await;
    hand.gone("Third").await;
    hand.click("1", "Plain").await;
    hand.gone("Deep").await;
    assert!(hand.says("Kept").is_some());
    hand.click("1", "Keep").await;
    hand.gone("Kept").await;

    // The box that a panel names can be in a scroller too.
    hand.click("1", "Lost 0").await;
    hand.shows("Nowhere").await;
    hand.key("Escape").await;
    hand.gone("Nowhere").await;
    // Without that box, a panel closes as it opens, and the others stay in their places.
    hand.click("1", "Keep").await;
    hand.shows("Kept").await;
    let kept = hand.at("Kept");
    hand.click("1", "Unname").await;
    hand.click("1", "Lost 1").await;
    hand.shows("Lost 2").await;
    hand.gone("Nowhere").await;
    hand.focused("Lost 2").await;
    hand.paints().await;
    assert_eq!(hand.at("Kept"), kept);
    assert!(!expands(&hand.button("Lost 2")) && expands(&hand.button("Keep")));
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn panels_that_do_not_lead_to_each_other_close_alone() {
    let name = "panels_that_do_not_lead_to_each_other_close_alone";
    run(name, APART, open_apart());
}

const TOGETHER: &str = r#"component App:
  view:
    column width=500:
      button "A" popovertarget="a" width=100 height=40
      button "B" popovertarget="b" width=100 height=40
      box height=150
      button "C" popovertarget="c" width=100 height=40
      box height=900
      text "The end"
      for name in ["a", "b", "c"] key=name:
        column id=name popover="manual" width=100 height=50 position-area="right":
          text `Panel ${name}`
"#;

async fn leave_together() {
    let hand = Hand::opened("A").await;
    for (button, text) in [("A", "Panel a"), ("B", "Panel b"), ("C", "Panel c")] {
        hand.click("1", button).await;
        hand.shows(text).await;
    }
    let apart = |hand: &Hand| Some(hand.at("Panel c")?[1] - hand.at("C")?[1]);
    let gap = apart(&hand);
    let clock = hand.0.frame_clock().unwrap();
    let wrong = Rc::new(Cell::new(0));
    let (window, count) = (Hand(hand.0.clone()), wrong.clone());
    let watch = clock.connect_paint(move |_| {
        count.set(count.get() + i32::from(apart(&window) != gap));
    });
    let page = hand
        .button("A")
        .ancestor(gtk4::ScrolledWindow::static_type());
    let page = page.and_downcast::<gtk4::ScrolledWindow>().unwrap();
    page.vadjustment().set_value(120.);
    hand.gone("Panel a").await;
    hand.gone("Panel b").await;
    hand.paints().await;
    clock.disconnect(watch);
    assert_eq!(wrong.get(), 0);
    assert!(hand.says("Panel c").is_some());
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn panels_leave_together_and_the_others_stay_in_place() {
    let name = "panels_leave_together_and_the_others_stay_in_place";
    run(name, TOGETHER, leave_together());
}

/// A menu whose item opens a `manual` panel over it.
const OVER_MENU: &str = r#"component App:
  state text = ""
  state heard = 0
  action key(k: string):
    heard = heard + 1
  view:
    column width=500 height=300 gap=8 align-items="flex-start" keydown=key:
      button "Menu" popovertarget="menu" width=90
      text `Name ${text}.`
      text `Heard ${heard}`
      column id="menu" popover="auto" role="menu" width=120:
        button "Rename" role="menuitem" popovertarget="rename"
        button "Other" role="menuitem"
      column id="rename" popover="manual" position-area="right span-bottom" width=160 padding=8 gap=8:
        input bind=text autofocus=true aria-label="Name" height=36
        button "Save" popovertarget="rename" popovertargetaction="hide"
"#;

async fn type_over_a_menu() {
    let hand = Hand::opened("Menu").await;
    hand.click("1", "Menu").await;
    hand.focused("Rename").await;
    hand.key("Return").await;
    hand.eventually(|_| hand.focus().is_some_and(|w| w.is::<gtk4::Text>()))
        .await;
    // The field has the focus, so the menu under the panel takes none of its keys.
    for key in ["a", "c", "Left", "b", "Right", "Home", "d", "End", "e"] {
        hand.key(key).await;
    }
    hand.shows("Name dabce.").await;
    hand.shows("Heard 9").await;
    // These move the focus. The window drops a key that comes before the focus has moved.
    hand.key("Down").await;
    hand.focused("Save").await;
    hand.key("Up").await;
    hand.eventually(|_| hand.focus().is_some_and(|w| w.is::<gtk4::Text>()))
        .await;
    hand.key("Tab").await;
    hand.focused("Save").await;
    hand.shows("Heard 12").await;
    assert!(hand.says("Rename").is_some());
    // Back in the menu, the keys are its own.
    hand.key("shift+Tab").await;
    hand.eventually(|_| hand.focus().is_some_and(|w| w.is::<gtk4::Text>()))
        .await;
    hand.key("shift+Tab").await;
    hand.focused("Rename").await;
    hand.key("Down").await;
    hand.focused("Other").await;
    hand.key("Home").await;
    hand.focused("Rename").await;
    hand.key("Return").await;
    hand.gone("Save").await;
    hand.key("Return").await;
    hand.shows("Save").await;
    hand.key("Escape").await;
    hand.gone("Rename").await;
    hand.gone("Save").await;
    hand.focused("Menu").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_over_a_menu_keeps_its_keys() {
    let name = "a_panel_over_a_menu_keeps_its_keys";
    run(name, OVER_MENU, type_over_a_menu());
}

const UNDRAWN: &str = r#"component App:
  state drawn = true
  state opener = true
  action hide:
    drawn = !drawn
  action remove:
    opener = !opener
  view:
    column width=500:
      box height=100
      button "A" popovertarget="a" width=100 height=40
      box height=40
      button "B" popovertarget="b" width=100 height=40 display=(opener ? "flex" : "none")
      button "Hide" press=hide width=100 height=40
      button "Remove" press=remove width=100 height=40
      box height=900
      column id="b" popover="manual" width=100 height=40 position-area="right" display=(drawn ? "flex" : "none"):
        text "Panel b"
      column id="a" popover="auto" width=100 height=80 position-area="right":
        text "Panel a"
        button "Toggle" press=hide width=90
"#;

async fn hide_one_of_two() {
    let hand = Hand::opened("A").await;
    let page = hand
        .button("A")
        .ancestor(gtk4::ScrolledWindow::static_type());
    let page = page.and_downcast::<gtk4::ScrolledWindow>().unwrap();
    let page = page.vadjustment();
    let beside = |button: &str, text: &str| {
        let ([_, y, ..], [x, top, ..]) = (hand.at(button).unwrap(), hand.at(text).unwrap());
        (x, top - y)
    };
    hand.click("1", "B").await;
    hand.shows("Panel b").await;
    hand.click("1", "A").await;
    hand.shows("Panel a").await;
    hand.paints().await;
    let (a, b) = (beside("A", "Panel a"), beside("B", "Panel b"));
    assert_eq!(a.0, 100);
    // A panel that is not drawn leaves the other one beside its button.
    hand.click("1", "Toggle").await;
    hand.gone("Panel b").await;
    for by in [20., 40., 60.] {
        page.set_value(by);
        hand.paints().await;
        hand.paints().await;
        assert_eq!(beside("A", "Panel a"), a, "scrolled by {by}");
    }
    assert!(expands(&hand.button("A")) && expands(&hand.button("B")));
    // It is still open, and comes back to its place.
    hand.click("1", "Toggle").await;
    hand.shows("Panel b").await;
    hand.paints().await;
    assert_eq!((beside("A", "Panel a"), beside("B", "Panel b")), (a, b));
    // Escape closes the panel that shows. A panel without its button closes alone.
    hand.key("Escape").await;
    hand.gone("Panel a").await;
    hand.click("1", "A").await;
    hand.shows("Panel a").await;
    hand.button("Remove").grab_focus();
    hand.key("space").await;
    hand.gone("Panel b").await;
    hand.paints().await;
    assert_eq!(beside("A", "Panel a"), a);
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_that_is_not_drawn_leaves_the_others_in_place() {
    let name = "a_panel_that_is_not_drawn_leaves_the_others_in_place";
    run(name, UNDRAWN, hide_one_of_two());
}

const LONG_TEXT: &str = r#"component App:
  view:
    column width=400 height=300 align-items="flex-start":
      button "Notes" popovertarget="notes" width=100
      button "Next" width=100
      scroll id="notes" popover="auto" width=200 height=80:
        text "One" height=60 flex-shrink=0
        text "Two" height=60 flex-shrink=0
        text "Three" height=60 flex-shrink=0
"#;

async fn read_with_the_keyboard() {
    let hand = Hand::opened("Notes").await;
    hand.click("1", "Notes").await;
    hand.shows("One").await;
    hand.focused("Notes").await;
    hand.key("Tab").await;
    let text = hand.says("One").unwrap();
    let port = text.ancestor(gtk4::ScrolledWindow::static_type());
    hand.eventually(|_| hand.focus() == port).await;
    let port = port.and_downcast::<gtk4::ScrolledWindow>().unwrap();
    hand.key("Page_Down").await;
    hand.eventually(|_| port.vadjustment().value() > 0.).await;
    hand.key("Tab").await;
    hand.focused("Next").await;
    hand.key("shift+Tab").await;
    hand.key("shift+Tab").await;
    hand.focused("Notes").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_of_text_that_scrolls_takes_the_keyboard() {
    let name = "a_panel_of_text_that_scrolls_takes_the_keyboard";
    run(name, LONG_TEXT, read_with_the_keyboard());
}
