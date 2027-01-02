use super::*;
use crate::host::shortcut::Ask;
use crate::Host;
use std::time::{Duration, Instant};

const CONTEXT: &str = r#"component App:
  state target = "none"
  state saved = 0
  state calm = false
  action aim(id: string):
    if calm:
      preventDefault()
    target = id
  action save:
    saved = saved + 1
  action hush:
    calm = !calm
  view:
    column contextmenu=aim("page") testId="page" width=300 height=300:
      for id in ["A", "B"] key=id:
        row contextmenu=aim(id) contextPopover="actions" aria-label=target:
          button id testId=`in-${id}`
      row contextPopover="actions":
        button "Menu only" testId="bare"
      column contextmenu=aim("inner") testId="alone":
        text "Action only"
      row contextmenu=aim("outer") contextPopover="actions":
        column contextmenu=aim("inner") testId="nested":
          text "Nested"
        button "Locked" disabled=true contextmenu=aim("locked") testId="locked"
      button "Hush" press=hush testId="hush"
      text target testId="target"
      text `${saved}` testId="saved"
      column id="actions" popover="auto" role="menu" position="absolute":
        button "Save" role="menuitem" press=save popovertarget="actions" popovertargetaction="hide" testId="save"
"#;

fn menu_host() -> Host {
    let plan = contract::compile(CONTEXT).unwrap();
    let mut host = Host::boot_product(plan, "/", (), (), (360, 400), api::desktop_links()).unwrap();
    host.frame().unwrap();
    host
}

#[test]
fn seeded_a_context_menu_opens_for_the_closest_element_that_names_one() {
    let mut host = menu_host();
    let save = host.find("save").unwrap();
    for (hit, target, opens) in [
        ("in-A", "A", true),
        ("in-B", "B", true),
        ("bare", "page", true),
        ("hush", "page", false),
        ("alone", "inner", false),
        ("nested", "inner", true),
        ("locked", "outer", true),
    ] {
        let hit_node = host.find(hit).unwrap();
        let free = host
            .ask_context(hit_node, &Ask::at([40, 50, 0, 0]))
            .unwrap();
        assert_eq!(free, !opens, "{hit}: a text can open its own menu instead");
        let stage = host.stage();
        let shown = stage.controls.iter().find(|c| c.node == save);
        assert_eq!(shown.is_some(), opens, "{hit}");
        assert!(shown.is_none_or(|c| (c.rect.x, c.rect.y) == (40, 50)));
        host.present(stage).unwrap();
        assert_eq!(host.text("target").as_deref(), Some(target), "{hit}");
        if opens {
            host.press(save).unwrap();
            host.frame().unwrap();
            assert!(!host.stage().controls.iter().any(|c| c.node == save));
        }
    }
    assert_eq!(host.text("saved").as_deref(), Some("5"));
}

#[test]
fn seeded_a_context_menu_turns_back_at_the_edge_and_honours_prevent_default() {
    let mut host = menu_host();
    let (row, save) = (host.find("in-A").unwrap(), host.find("save").unwrap());
    host.ask_context(row, &Ask::at([350, 390, 0, 0])).unwrap();
    let rect = |host: &mut Host| {
        let stage = host.stage();
        let rect = stage.controls.iter().find(|c| c.node == save);
        let rect = rect.map(|c| c.rect);
        host.present(stage).unwrap();
        rect
    };
    let edge = rect(&mut host).unwrap();
    assert!(edge.x + edge.w <= 360 && edge.y + edge.h <= 390, "{edge:?}");
    // Unrelated state leaves it open. Escape closes it.
    host.press(host.find("hush").unwrap()).unwrap();
    assert_eq!(rect(&mut host), Some(edge));
    host.key(crate::Key::Named("Escape")).unwrap();
    assert_eq!(rect(&mut host), None);
    host.ask_context(row, &Ask::at([40, 50, 0, 0])).unwrap();
    assert_eq!(rect(&mut host), None);
    assert_eq!(host.text("target").as_deref(), Some("A"));
    let alone = host.find("alone").unwrap();
    assert!(!host.ask_context(alone, &Ask::at([40, 50, 0, 0])).unwrap());
}

#[test]
fn seeded_the_action_of_a_context_menu_gets_the_pointer() {
    let source = r#"component App:
  state log = ""
  action ask(e: PointerEvent):
    log = `${e.target} ${e.offsetX},${e.offsetY} ${e.clientX},${e.clientY} ${e.button} ${e.buttons} ${e.pressure} ${e.pointerType} ${e.isPrimary}`
  view:
    column id="page" width=300 height=300 border-width=2 border-style="solid" border-color="black" contextmenu=ask:
      row id="row" width=200 height=40 contextPopover="actions":
        text "Words" id="words" width=50 height=40
        button "Go" id="go" width=50 height=40
      text log testId="log"
      column id="actions" popover="auto" role="menu" position="absolute":
        button "Save" role="menuitem"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host: Host =
        Host::boot_product(plan, "/", (), (), (360, 400), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let [page, row, go] = ["page", "row", "go"].map(|id| host.find(id).unwrap());
    let mut ask = Ask::at([60, 30, 0, 0]);
    // The row starts below the page's corner, which GTK scrolled out of the window.
    ask.corners = vec![(row, [2., 2.]), (page, [0., -10.])];
    let mut asks = |ask: &Ask| {
        host.ask_context(row, ask).unwrap();
        host.frame().unwrap();
        host.text("log").unwrap()
    };
    assert_eq!(asks(&ask), "go 58,38 60,30 2 2 0 mouse false");
    ask.request.pointer = exact_engine_api::PointerType::Touch;
    ask.request.buttons = 0;
    assert_eq!(asks(&ask), "go 58,38 60,30 -1 0 0 touch false");
    ask.request.pointer = exact_engine_api::PointerType::Mouse;
    ask.request.focus = Some(go);
    assert_eq!(asks(&ask), "go 58,38 60,30 -1 0 0 mouse false");
}

const WINDOW: &str = r#"component App:
  state target = "none"
  state saved = 0
  action aim(id: string):
    target = `${target} ${id}`
  action save:
    saved = saved + 1
  view:
    column width=300 height=300 contextmenu=aim("page"):
      for id in ["A", "B"] key=id:
        row width=300 height=40 contextmenu=aim(id) contextPopover="actions":
          text `Row ${id}` width=100
          button `Open ${id}` press=save width=80
          button `Locked ${id}` press=save disabled=true width=100
      input value="note" aria-label="Note" width=200 height=40
      text target
      text `${saved} saved`
      column id="actions" popover="auto" role="menu" position="absolute":
        button "Save" role="menuitem" press=save popovertarget="actions" popovertargetaction="hide"
"#;

/// Real input on the only window of this process.
pub(in crate::desktop) struct Hand(pub Window);

impl Hand {
    /// Wait for the window that says `text`, and give it the focus.
    pub async fn opened(text: &str) -> Self {
        Self::shown(|window| labelled(window, text).is_some())
            .await
            .unwrap_or_else(|| panic!("no window says {text}"))
    }

    /// Wait for the window that `is` the one, and give it the focus.
    pub async fn shown(is: impl Fn(&Widget) -> bool) -> Option<Self> {
        for _ in 0..1000 {
            // A test that failed in this process can have left its window.
            let windows = Window::list_toplevels().into_iter().rev();
            let mut windows = windows.filter_map(|w| w.downcast::<Window>().ok());
            if let Some(window) = windows.find(|w| is(w.upcast_ref())) {
                let hand = Self(window);
                // A test that failed during a press left the button of the display down.
                xdotool(&["mouseup", "1"]).await;
                hand.take_focus().await;
                hand.run(&["windowmove", "%1", "0", "0"]).await;
                return Some(hand);
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        None
    }

    /// Give the window the keyboard. Without a window manager, X gives it to no window after a
    /// dialog closes.
    pub async fn take_focus(&self) {
        focus::give(&self.0).await.unwrap();
    }

    pub async fn run(&self, args: &[&str]) {
        let title = self.0.title().unwrap();
        let window = ["search", "--onlyvisible", "--name", &title];
        xdotool(&[&window, args].concat()).await;
    }

    /// Click what says `text`, once it shows.
    pub async fn click(&self, button: &str, text: &str) {
        self.shows(text).await;
        let widget = labelled(self.0.upcast_ref(), text).unwrap();
        self.click_in(button, &widget, 0.5).await;
    }

    /// Click `widget` at a part of its width.
    pub async fn click_in(&self, button: &str, widget: &Widget, across: f32) {
        self.over(widget, across, &["click", button]).await;
    }

    /// Move the pointer to a part of the width of `widget`, and then do the rest.
    ///
    /// GTK follows the pointer once in a frame, and gives a press that comes before it to the
    /// widget at the old place. On X11, it also loses the first press after one of its menus if the
    /// pointer came in a single motion. So the pointer arrives in two, as a person's does in many.
    pub async fn over(&self, widget: &Widget, across: f32, then: &[&str]) {
        self.drawn().await;
        let [x, y, w, h] = bounds(widget, &self.0).unwrap();
        let (dx, dy) = self.0.surface_transform();
        let x = x + (w as f32 * across) as i32 + dx as i32;
        let y = (y + h / 2 + dy as i32).to_string();
        for x in [x - 1, x] {
            self.run(&["mousemove", "--window", "%1", &x.to_string(), &y])
                .await;
            self.drawn().await;
        }
        if !then.is_empty() {
            self.run(then).await;
        }
    }

    /// Wait for the next frame. A change of the page moves its boxes only then.
    pub async fn drawn(&self) {
        let clock = self.0.frame_clock().unwrap();
        let frame = clock.frame_counter();
        self.0.queue_draw();
        self.eventually(|_| clock.frame_counter() > frame).await;
    }

    pub async fn key(&self, key: &str) {
        self.run(&["key", key]).await;
    }

    /// Wait until the widget that says `text` holds the focus.
    pub async fn focused(&self, text: &str) {
        let holds = || {
            let focus = gtk4::prelude::GtkWindowExt::focus(&self.0)?;
            // A button holds the focus for its label.
            labelled(&focus, text).filter(|w| *w == focus || w.parent().as_ref() == Some(&focus))
        };
        if until(|| holds().is_some()).await {
            return;
        }
        let focus = gtk4::prelude::GtkWindowExt::focus(&self.0);
        panic!("{text} lacks the focus, which {focus:?} has");
    }

    pub async fn shows(&self, text: &str) {
        let shows = until(|| labelled(self.0.upcast_ref(), text).is_some()).await;
        assert!(shows, "the window does not show {text}");
    }

    pub async fn eventually(&self, holds: impl Fn(&Window) -> bool) {
        let changes = until(|| holds(&self.0)).await;
        assert!(changes, "the window does not change");
    }

    /// Wait until the clipboard holds what `key` should have copied.
    pub async fn copied(&self, key: &str, text: &str) {
        let clipboard = self.0.clipboard();
        for _ in 0..250 {
            if clipboard.read_text_future().await.ok().flatten().as_deref() == Some(text) {
                return;
            }
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        panic!("{key} does not copy {text}");
    }
}

/// Wait until `holds`, and say whether it did before the limit, which only ends a test that hangs.
pub(in crate::desktop) async fn until(holds: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !holds() {
        if start.elapsed() >= focus::LIMIT {
            return false;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    true
}

/// Without a window, a key goes through the X server, which repeats it while it is down.
pub(in crate::desktop) async fn xdotool(args: &[&str]) {
    let mut command = std::process::Command::new("xdotool");
    let mut child = command.args(args).spawn().unwrap();
    while child.try_wait().unwrap().is_none() {
        glib::timeout_future(Duration::from_millis(5)).await;
    }
    assert!(child.wait().unwrap().success(), "{args:?}");
}

/// From GTK 4.22 on, a widget that claims a press cancels the gestures around it. Do the same to
/// those of the window on an older one.
pub(in crate::desktop) fn cancel_around_a_claim(window: &Window) {
    fn each(widget: &Widget, window: &Window) {
        for gesture in native::yields::gestures(widget) {
            let window = window.downgrade();
            gesture.connect_sequence_state_changed(move |_, _, state| {
                let claimed = state == gtk4::EventSequenceState::Claimed;
                let window = window.upgrade().filter(|_| claimed);
                for around in window
                    .iter()
                    .flat_map(|w| native::yields::gestures(w.upcast_ref()))
                {
                    around.reset();
                }
            });
        }
        below(widget, window);
    }
    fn below(widget: &Widget, window: &Window) {
        let children = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
        children.for_each(|child| each(&child, window));
    }
    below(window.upcast_ref(), window);
}

/// The shown label or field in `widget` that says `text`.
pub(in crate::desktop) fn labelled(widget: &Widget, text: &str) -> Option<Widget> {
    let label = widget.downcast_ref::<Label>().map(|l| l.text());
    let field = widget.downcast_ref::<gtk4::Text>().map(|t| t.text());
    if widget.is_mapped() && label.or(field).is_some_and(|said| said == text) {
        return Some(widget.clone());
    }
    std::iter::successors(widget.first_child(), |w| w.next_sibling())
        .find_map(|child| labelled(&child, text))
}

async fn use_context_menus() {
    let hand = Hand::opened("Row A").await;
    hand.click("1", "note").await;
    hand.focused("note").await;
    // A label would open a menu of its own.
    hand.click("3", "Row A").await;
    hand.focused("Save").await;
    hand.shows("none A").await;
    // Another row asks while the first menu is open.
    hand.click("3", "Row B").await;
    hand.shows("none A B").await;
    hand.focused("Save").await;
    hand.key("Escape").await;
    hand.focused("note").await;
    // A click that gives the focus to nothing leaves it where it was.
    hand.click("3", "Row A").await;
    hand.focused("Save").await;
    hand.click("1", "0 saved").await;
    hand.focused("note").await;
    // A disabled control asks for the menu around it.
    hand.click("3", "Locked B").await;
    hand.shows("none A B A B").await;
    hand.focused("Save").await;
    hand.key("Return").await;
    hand.shows("1 saved").await;
    hand.focused("note").await;
    // The field keeps its edit menu.
    hand.click("3", "note").await;
    hand.shows("Paste").await;
    hand.key("Escape").await;
    hand.eventually(|window| labelled(window.upcast_ref(), "Paste").is_none())
        .await;
    hand.shows("none A B A B").await;
    // 76 is the F10 key. For its name, xdotool can hold Alt too, because Alt changes that key.
    for (key, asked) in [("Menu", "none A B A B A"), ("shift+76", "none A B A B A A")] {
        let open = labelled(hand.0.upcast_ref(), "Open A").unwrap();
        open.parent().unwrap().grab_focus();
        hand.key(key).await;
        hand.shows(asked).await;
        hand.focused("Save").await;
        hand.key("Escape").await;
        hand.focused("Open A").await;
    }
    // Only an action asks here, so the text opens the menu that GTK gives it.
    hand.click("3", "1 saved").await;
    hand.shows("none A B A B A A page").await;
    hand.shows("Copy").await;
    hand.key("Escape").await;
    hand.focused("Open A").await;
    hand.0.close();
}

const WORDS: &str = r#"component App:
  state asked = "none"
  action ask(id: string):
    asked = id
    if id == "kept":
      preventDefault()
  action cover:
    showModal("card")
  view:
    column width=300 height=300:
      text "Free words" contextmenu=ask("free") testId="free"
      text "Kept words" contextmenu=ask("kept") testId="kept"
      text "Named words" contextmenu=ask("named") contextPopover="late" testId="named"
      text "Cover words" contextmenu=cover testId="cover"
      if asked != "gone":
        text "Gone words" contextmenu=ask("gone") testId="gone"
      column inert=(asked == "still"):
        text "Still words" contextmenu=ask("still") testId="still"
      text `Asked ${asked}`
      if asked == "late":
        column id="late" popover="auto" role="menu" position="absolute":
          button "Late" role="menuitem"
      dialog id="card" aria-label="Card":
        text "Card words" contextmenu=ask("card") testId="card"
"#;

#[test]
fn seeded_text_offers_its_menu_only_where_the_user_can_reach_it() {
    let plan = contract::compile(WORDS).unwrap();
    let mut host: Host =
        Host::boot_product(plan, "/", (), (), (360, 400), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let hits = ["free", "kept", "named", "gone", "still", "cover", "card"];
    let mut free = hits.to_vec();
    free.retain(|hit| {
        let free = host.ask_context(host.find(hit).unwrap(), &Ask::at([9, 9, 0, 0]));
        host.frame().unwrap();
        free.unwrap()
    });
    assert_eq!(free, ["free", "card"]);
}

async fn copy_selected_words() {
    let hand = Hand::opened("Free words").await;
    let shown = |text: &str| labelled(hand.0.upcast_ref(), text);
    let select = |text: &str, to: i32| {
        let label = shown(text).and_downcast::<Label>().unwrap();
        label.select_region(0, to);
    };
    let copies = || shown("Copy").unwrap().is_sensitive();
    select("Free words", 0);
    hand.click("3", "Free words").await;
    hand.shows("Asked free").await;
    hand.shows("Copy").await;
    assert!(!copies(), "nothing is selected");
    hand.key("Escape").await;
    // An open menu takes the next press.
    hand.eventually(|_| shown("Copy").is_none()).await;

    select("Kept words", 4);
    hand.click("3", "Kept words").await;
    hand.shows("Asked kept").await;
    glib::timeout_future(Duration::from_millis(200)).await;
    assert!(shown("Copy").is_none(), "the action prevents the menu");

    select("Free words", 4);
    hand.click("3", "Free words").await;
    hand.shows("Copy").await;
    assert!(copies());
    // The menu has a surface of its own, which the window's coordinates do not reach.
    let copy = shown("Copy").unwrap().parent().unwrap();
    assert!(copy.activate());
    let copied = hand.0.clipboard().read_text_future().await.unwrap();
    assert_eq!(copied.as_deref(), Some("Free"));

    hand.eventually(|_| shown("Copy").is_none()).await;
    hand.click("3", "Cover words").await;
    hand.shows("Card words").await;
    glib::timeout_future(Duration::from_millis(200)).await;
    assert!(shown("Copy").is_none(), "the dialog covers the text");
    hand.click("3", "Card words").await;
    hand.shows("Asked card").await;
    hand.shows("Copy").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_selected_text_keeps_its_menu_beside_a_context_action() {
    let name = "layers::tests::seeded_selected_text_keeps_its_menu_beside_a_context_action";
    in_window(
        name,
        contract::compile(WORDS).unwrap(),
        copy_selected_words(),
    );
}

async fn copy_with_the_keyboard() {
    let hand = Hand::opened("Plain words").await;
    let shown = |text: &str| labelled(hand.0.upcast_ref(), text);
    let select = |text: &str, to: i32| {
        let label = shown(text).and_downcast::<Label>().unwrap();
        label.select_region(0, to);
    };
    let copied = async |key: &str, text: &str| hand.copied(key, text).await;
    hand.0.clipboard().set_text("before");
    select("Plain words", 5);
    hand.key("ctrl+c").await;
    copied("Ctrl+C", "Plain").await;
    select("Mixed \u{fffc} words", -1);
    hand.key("ctrl+Insert").await;
    copied("Ctrl+Insert", "Mixed  words").await;

    // A field keeps the focus when the person selects words of a text.
    hand.click("1", "note").await;
    hand.focused("note").await;
    select("Plain words", 5);
    hand.key("ctrl+c").await;
    copied("Ctrl+C beside a field", "Plain").await;
    // What the person selects in the field ends the selection in the text.
    hand.key("ctrl+a").await;
    hand.key("ctrl+c").await;
    copied("Ctrl+C in the field", "note").await;

    // After Ctrl+Shift+U, C is a digit of a character, which ends when Ctrl goes up.
    hand.key("End").await;
    hand.key("ctrl+shift+u").await;
    select("Plain words", 5);
    hand.key("ctrl+c").await;
    hand.shows("note\u{c}").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_keyboard_copies_the_words_that_are_selected() {
    const COPIED: &str = r#"component App:
  view:
    column width=300 height=200:
      text "Plain words" user-select="text"
      text user-select="text":
        text "Mixed "
        image "symbol:star" width=12 height=12 aria-label="Starred"
        text " words"
      input value="note" aria-label="Note" width=200 height=40
"#;
    let name = "layers::tests::seeded_the_keyboard_copies_the_words_that_are_selected";
    in_window(
        name,
        contract::compile(COPIED).unwrap(),
        copy_with_the_keyboard(),
    );
}

#[cfg(feature = "commands")]
async fn copy_beside_a_command() {
    let hand = Hand::opened("Plain words").await;
    let plain = labelled(hand.0.upcast_ref(), "Plain words");
    let plain = plain.and_downcast::<Label>().unwrap();
    plain.select_region(0, 5);
    hand.key("ctrl+c").await;
    hand.shows("1 copied").await;

    // Undo selects the word again, and the text keeps its own selection.
    fn editor(widget: &Widget) -> Option<gtk4::TextView> {
        let inside = || {
            std::iter::successors(widget.first_child(), Widget::next_sibling)
                .find_map(|child| editor(&child))
        };
        widget.clone().downcast().ok().or_else(inside)
    }
    let draft = editor(hand.0.upcast_ref()).unwrap();
    let selects = async |ends: Option<(i32, i32)>| {
        let ends_now = || {
            let bounds = draft.buffer().selection_bounds();
            bounds.map(|(a, z)| (a.offset(), z.offset()))
        };
        until(|| ends_now() == ends).await;
        assert_eq!(ends_now(), ends, "what the field selects");
    };
    assert!(draft.grab_focus());
    hand.key("ctrl+a").await;
    selects(Some((0, 4))).await;
    hand.key("ctrl+b").await;
    selects(Some((2, 6))).await;
    plain.select_region(0, 5);
    selects(None).await;
    hand.key("ctrl+c").await;
    hand.copied("Ctrl+C beside a field", "Plain").await;
    hand.key("ctrl+z").await;
    selects(Some((0, 4))).await;
    assert_eq!(plain.selection_bounds(), Some((0, 5)));
    hand.key("ctrl+c").await;
    hand.copied("Ctrl+C after Undo", "word").await;
    hand.shows("1 copied").await;
    hand.0.close();
}

#[cfg(feature = "commands")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_command_and_a_field_copy_before_the_selected_words() {
    const COMMANDS: &str = r#"component App:
  state count = 0
  action copy():
    count = count + 1
  action bold():
    format("draft", "bold")
  view:
    column width=300 height=250:
      text "Plain words" user-select="text"
      text `${count} copied`
      button "Copy" press=copy aria-keyshortcuts="Control+C" width=100 height=32
      button "Bold" press=bold aria-keyshortcuts="Control+B" width=100 height=32
      textarea id="draft" markup="markdown" value="word" aria-label="Draft" width=200 height=60
"#;
    let name = "layers::tests::seeded_a_command_and_a_field_copy_before_the_selected_words";
    in_window(
        name,
        contract::compile(COMMANDS).unwrap(),
        copy_beside_a_command(),
    );
}

const RENAMED: &str = r#"component App:
  state name = "Options"
  state presses = 0
  action rename:
    name = name == "Options" ? "Choices" : "Options"
    presses = presses + 1
  view:
    column width=300 height=300:
      button name press=rename popovertarget="tools" width=100
      text `${presses} presses`
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Pick" role="menuitem"
"#;

async fn press_a_renamed_button() {
    let hand = Hand::opened("Options").await;
    let shown = |text: &str| labelled(hand.0.upcast_ref(), text);
    let button = shown("Options").unwrap().parent().unwrap();
    let button = button.downcast::<Button>().unwrap();
    button.grab_focus();
    hand.key("Return").await;
    hand.shows("Choices").await;
    hand.focused("Pick").await;
    assert!(button.is_mapped(), "a new caption keeps the button");
    hand.key("Escape").await;
    hand.focused("Choices").await;
    assert!(button.has_focus());

    // The second press leaves before the button has the name that the first one gives it.
    button.emit_clicked();
    button.emit_clicked();
    hand.shows("3 presses").await;
    hand.focused("Choices").await;
    assert!(shown("Pick").is_none(), "the second press closes the menu");
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_renamed_button_stays_and_takes_a_second_press() {
    let name = "layers::tests::seeded_a_renamed_button_stays_and_takes_a_second_press";
    in_window(
        name,
        contract::compile(RENAMED).unwrap(),
        press_a_renamed_button(),
    );
}

const TALL: &str = r#"component App:
  state chosen = "nothing"
  action pick(name: string):
    chosen = name
  view:
    column width=300 height=300:
      button "Options" popovertarget="tools" width=100
      text `Chose ${chosen}`
      column id="tools" popover="auto" role="menu" position="absolute" width=160 max-height=100:
        for name in ["First", "Second", "Third", "Fourth"] key=name:
          button name role="menuitem" press=pick(name) height=40 flex-shrink=0 popovertarget="tools" popovertargetaction="hide"
"#;

async fn reach_the_last_row_of_a_tall_menu() {
    let hand = Hand::opened("Options").await;
    hand.click("1", "Options").await;
    hand.focused("First").await;
    let first = labelled(hand.0.upcast_ref(), "First").unwrap();
    let port = first.ancestor(gtk4::ScrolledWindow::static_type()).unwrap();
    let port = port.downcast::<gtk4::ScrolledWindow>().unwrap();
    let axis = port.vadjustment();
    hand.eventually(|_| (axis.upper(), axis.page_size()) == (160., 100.))
        .await;
    // The focus brings its row into view, and a click reaches the row there.
    hand.key("End").await;
    hand.focused("Fourth").await;
    until(|| axis.value() == 60.).await;
    assert_eq!(axis.value(), 60.);
    hand.click("1", "Fourth").await;
    hand.shows("Chose Fourth").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_menu_with_a_limited_height_scrolls() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, TALL).unwrap();
    map.select_scroll_views(&mut plan, |p, _| {
        api::describe(root.path(), p, false).err().map(String::from)
    });
    in_window(
        "layers::tests::a_menu_with_a_limited_height_scrolls",
        plan,
        reach_the_last_row_of_a_tall_menu(),
    );
}

const DIALOG: &str = r#"component App:
  state picks = 0
  state seen = ""
  state closes = 0
  action inspect:
    showModal("tools")
  action pick:
    picks = picks + 1
    seen = elementsFromPoint(290, 280).join(" ")
  action closed:
    closes = closes + 1
  view:
    column id="page" width=300 height=300:
      button "Review" commandfor="tools" command="show-modal" width=100
      button "Options" popovertarget="tools" width=100
      button "Inspect" press=inspect width=100
      text `Picked ${picks}, ${closes} closed, saw ${seen}`
      dialog id="tools" popover="auto" role="menu" aria-label="Tools" position="absolute" close=closed:
        button "Rename" role="menuitem" press=pick popovertarget="tools" popovertargetaction="hide"
        button "Done" role="menuitem" commandfor="tools" command="close"
"#;

async fn open_a_dialog_both_ways() {
    let hand = Hand::opened("Options").await;
    let gone = async || {
        let shows = |window: &Window| labelled(window.upcast_ref(), "Rename").is_some();
        hand.eventually(|window| !shows(window)).await;
    };
    let usable = |text: &str| {
        let label = labelled(hand.0.upcast_ref(), text).unwrap();
        label.is_sensitive()
    };
    // As a menu it stands below its button, and the page stays in use.
    hand.click("1", "Options").await;
    hand.focused("Rename").await;
    assert!(usable("Review"));
    hand.eventually(|window| {
        let place = |text: &str| {
            let label = labelled(window.upcast_ref(), text)?;
            bounds(&label.parent()?, window)
        };
        let below = |[x, y, _, h]: [i32; 4], [left, top, ..]: [i32; 4]| {
            (0..40).contains(&(left - x)) && (0..40).contains(&(top - y - h))
        };
        place("Options")
            .zip(place("Rename"))
            .is_some_and(|(button, item)| below(button, item))
    })
    .await;
    hand.click("1", "Done").await;
    hand.focused("Done").await;
    hand.key("Escape").await;
    gone().await;
    hand.focused("Options").await;
    hand.click("1", "Options").await;
    hand.click("1", "Rename").await;
    gone().await;
    hand.shows("Picked 1, 0 closed, saw page").await;
    // `show-modal` closes the menu and opens the dialog, which covers the page.
    hand.click("1", "Options").await;
    hand.focused("Rename").await;
    hand.click("1", "Review").await;
    hand.eventually(|_| !usable("Options")).await;
    hand.click("1", "Rename").await;
    hand.shows("Picked 2, 0 closed, saw tools").await;
    hand.click("1", "Done").await;
    gone().await;
    hand.shows("Picked 2, 1 closed, saw tools").await;
    assert!(usable("Options"));
    hand.click("1", "Inspect").await;
    hand.eventually(|_| !usable("Options")).await;
    hand.click("1", "Done").await;
    gone().await;
    hand.shows("Picked 2, 2 closed, saw tools").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_dialog_with_the_menu_role_opens_as_a_menu_and_as_a_modal() {
    let name = "layers::tests::seeded_a_dialog_with_the_menu_role_opens_as_a_menu_and_as_a_modal";
    in_window(
        name,
        contract::compile(DIALOG).unwrap(),
        open_a_dialog_both_ways(),
    );
}

async fn use_named_anchors() {
    let hand = Hand::opened("Row A").await;
    let place = |text: &str| {
        let label = labelled(hand.0.upcast_ref(), text).unwrap_or_else(|| panic!("no {text}"));
        bounds(&label.parent().unwrap(), &hand.0).unwrap()
    };
    let stands = async |item: &str, x: i32, y: i32| {
        until(|| place(item)[..2] == [x, y]).await;
        assert_eq!(place(item)[..2], [x, y], "{item}");
    };
    // A name changes neither the clicks nor the clip of its box.
    let row = labelled(hand.0.upcast_ref(), "Row A").unwrap().parent();
    assert_eq!(row.unwrap().overflow(), gtk4::Overflow::Visible);
    for row in ["A", "B"] {
        let [x, y, _, h] = place(&format!("Row {row}"));
        let (open, item) = (format!("Open {row}"), format!("Pick {row}"));
        hand.click("1", &open).await;
        hand.focused(&item).await;
        stands(&item, x, y + h).await;
        hand.key("Escape").await;
        hand.focused(&open).await;
    }
    let [x, y, w, h] = place("Open late");
    hand.click("1", "Open late").await;
    hand.focused("Drop").await;
    stands("Drop", x + w, y + h).await;
    hand.click("1", "Drop").await;
    stands("Drop", x, y + h).await;
    hand.key("Escape").await;
    hand.focused("Open late").await;
    // A box outside its scroll port does not show.
    let [x, y, _, h] = place("Open below");
    hand.click("1", "Open below").await;
    hand.focused("Stay").await;
    stands("Stay", x, y + h).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_context_menu_answers_a_real_pointer_and_keyboard() {
    let name = "layers::tests::seeded_a_context_menu_answers_a_real_pointer_and_keyboard";
    in_window(
        name,
        contract::compile(WINDOW).unwrap(),
        use_context_menus(),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_menu_opens_at_its_named_box_in_a_real_window() {
    let name = "layers::tests::a_menu_opens_at_its_named_box_in_a_real_window";
    let source = include_str!("../../tests/desktop/anchors.contract");
    in_window(
        name,
        contract::compile(source).unwrap(),
        use_named_anchors(),
    );
}

pub(in crate::desktop) fn in_window(
    name: &str,
    plan: exact_plan::Plan,
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    in_app(name, plan, hand, |app, plan| {
        start::show::<false, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

/// Run an app in a process of its own, with `hand` beside it.
pub(in crate::desktop) fn in_app(
    name: &str,
    plan: exact_plan::Plan,
    hand: impl std::future::Future<Output = ()> + 'static,
    run: impl FnOnce(api::App, exact_plan::Plan) -> Result<(), String>,
) {
    alone(name, hand, |name| {
        let root = tempfile::tempdir().unwrap();
        let mut app = api::describe(root.path(), &plan, false).unwrap();
        app.name = name;
        run(app, plan)
    });
}

/// `run` gets the name of the window. The app must end after the last step of `hand`, not before.
pub(in crate::desktop) fn alone(
    name: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
    run: impl FnOnce(String) -> Result<(), String>,
) {
    alone_in(&[], name, hand, run);
}

/// As [`alone`], with more variables in the environment of the process.
pub(in crate::desktop) fn alone_in(
    more: &[(&str, &str)],
    name: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
    run: impl FnOnce(String) -> Result<(), String>,
) {
    // GTK belongs to one thread, and the window runs the main loop of its process.
    if std::env::var_os("EXACT_TEST_LAUNCH").is_none() {
        let data = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(format!("desktop::{name}"))
            .args(["--exact", "--ignored", "--nocapture"])
            .envs(more.iter().copied())
            .env("XDG_DATA_HOME", data.path())
            .env("EXACT_TEST_LAUNCH", "window")
            .status()
            .unwrap();
        return assert!(status.success());
    }
    // The main loop would run on after a failure.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(1);
    }));
    let finished = Rc::new(Cell::new(false));
    let end = finished.clone();
    glib::MainContext::default().spawn_local(async move {
        hand.await;
        end.set(true);
        glib::timeout_future(focus::LIMIT).await;
        panic!("the app goes on after the test");
    });
    run(format!("Menus-{}", std::process::id())).unwrap();
    assert!(finished.get(), "the window closed before the test ended");
}

/// Notes that the app's Rust crate returns. The answer for the second page waits for the test.
#[cfg(feature = "queries")]
mod queried {
    use super::*;
    use crate::{Answer, Calls};
    use exact_plan::Value;
    use std::sync::{Arc, Mutex};

    const NOTES: &str = r#"type Note = { id: string, title: string }
component App:
  state page = 1
  state aimed = "none"
  state renamed = "none"
  resource notes = notes(page) as shape Note[]
  action next:
    page = page + 1
  action aim(id: string):
    aimed = id
  action rename:
    renamed = aimed
  view:
    column width=300 height=300:
      button "Next" press=next width=80
      for note in notes key=note.id:
        row width=300 height=40 contextmenu=aim(note.id) contextPopover="actions":
          button note.title press=next width=100
      text `Aimed ${aimed}`
      text `Renamed ${renamed}`
      column id="actions" popover="auto" role="menu" position="absolute":
        button "Rename" role="menuitem" press=rename popovertarget="actions" popovertargetaction="hide"
"#;

    #[derive(Clone, Default)]
    struct Pages(Arc<Mutex<Option<Answer>>>);

    fn notes(titles: [&str; 2]) -> Result<Value, String> {
        let note = |title: &str| Value::record(vec![Value::str(title), Value::str(title)]);
        Ok(Value::list(titles.map(note).to_vec()))
    }

    impl Calls for Pages {
        fn call(&mut self, _: &str, page: &[Value], answer: Answer) {
            if page == [Value::Number(1.)] {
                answer.give(notes(["Tea", "Rice"]));
            } else {
                *self.0.lock().unwrap() = Some(answer);
            }
        }
    }

    async fn use_returned_rows(pages: Pages) {
        let hand = Hand::opened("Tea").await;
        hand.click("3", "Rice").await;
        hand.focused("Rename").await;
        hand.key("Return").await;
        hand.shows("Renamed Rice").await;
        let tea = labelled(hand.0.upcast_ref(), "Tea").unwrap();
        tea.parent().unwrap().grab_focus();
        hand.key("Menu").await;
        hand.focused("Rename").await;
        hand.key("Return").await;
        hand.shows("Renamed Tea").await;

        // The rows stay until the answer for the next page arrives.
        hand.click("1", "Next").await;
        hand.click("3", "Rice").await;
        hand.shows("Aimed Rice").await;
        hand.focused("Rename").await;
        let answer = pages.0.lock().unwrap().take().unwrap();
        answer.give(notes(["Milk", "Salt"]));
        hand.shows("Salt").await;
        hand.key("Return").await;
        glib::timeout_future(Duration::from_millis(200)).await;
        assert!(labelled(hand.0.upcast_ref(), "Rename").is_none());
        hand.shows("Renamed Tea").await;
        hand.click("3", "Milk").await;
        hand.focused("Rename").await;
        hand.key("Return").await;
        hand.shows("Renamed Milk").await;
        hand.0.close();
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_a_returned_row_opens_its_context_menu_and_a_new_answer_closes_it() {
        let name = "layers::tests::queried::seeded_a_returned_row_opens_its_context_menu_and_a_new_answer_closes_it";
        let root = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).unwrap();
        write(
            "app.json",
            r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#,
        );
        write("app.contract", NOTES);
        let plan = contract::compile_path(&root.path().join("app.contract")).unwrap();
        let pages = Pages::default();
        alone(name, use_returned_rows(pages.clone()), |name| {
            let mut app = api::live::describe(root.path(), &plan, false, "sample").unwrap();
            assert_eq!(app.provider(&plan), api::Provider::Queries);
            app.name = name;
            let catalogue = vector::decode(&app).unwrap();
            let entry = LaunchUrl::default();
            facts::resource_window(app, plan.clone(), entry, false, catalogue, pages)
        });
    }

    /// The worker in the test answers once, and notes that it started.
    #[cfg(all(feature = "query-clock", feature = "commands"))]
    const PANE: &str = r#"routes nav:
  home "/"
component App:
  state pointer = "none"
  state chosen = 0
  resource title = title() as shape string
  action down(e: PointerEvent):
    pointer = e.pointerType
  action choose(s: Selection):
    chosen = s.text.length
  action open:
    openWindow(path("home"), reuse=false)
  view:
    column width=300 height=300:
      text title user-select="text" selectionchange=choose
      column width=200 height=40 pointerdown=down:
        text "Pad"
      button "Open" press=open width=80
      text `Pointer ${pointer}`
      text `Chosen ${chosen}`
"#;

    #[cfg(all(feature = "query-clock", feature = "commands"))]
    async fn use_pane() {
        let hand = Hand::opened("Harbor").await;
        hand.click("1", "Pad").await;
        hand.shows("Pointer mouse").await;
        let title = labelled(hand.0.upcast_ref(), "Harbor").unwrap();
        let twice = ["click", "--repeat", "2", "--delay", "50", "1"];
        hand.over(&title, 0.1, &twice).await;
        hand.shows("Chosen 6").await;
        hand.click("1", "Open").await;
        let answers = || {
            let windows = Window::list_toplevels();
            windows
                .iter()
                .filter(|w| labelled(w, "Harbor").is_some())
                .count()
        };
        let second = until(|| answers() == 2).await;
        assert!(second, "the second window shows no answer");
        for window in Window::list_toplevels() {
            window.downcast::<Window>().unwrap().close();
        }
    }

    #[cfg(all(feature = "query-clock", feature = "commands"))]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn windows_with_rust_queries_hear_the_pointer_and_the_selection() {
        use std::os::unix::fs::PermissionsExt;
        let name =
            "layers::tests::queried::windows_with_rust_queries_hear_the_pointer_and_the_selection";
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name);
        let named = r#"{"app":{"id":"org.example.pane","name":"Pane"}}"#;
        std::fs::write(path("app.json"), named).unwrap();
        std::fs::write(path("app.contract"), PANE).unwrap();
        let plan = contract::compile_path(&path("app.contract")).unwrap();
        let answer = exact_engine_carrier::Answered {
            key: 1,
            reply: exact_engine_api::Reply::Called(Ok(Value::str("Harbor").to_bytes())),
        };
        let answer = serde_json::to_string(&answer).unwrap();
        let (worker, starts) = (path("worker"), path("starts"));
        let script = format!(
            "#!/bin/sh\necho start >> '{}'\nread call\necho 'exact-carrier {answer}'\nread call\n",
            starts.display()
        );
        std::fs::write(&worker, script).unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        alone(name, use_pane(), |name| {
            let mut app = api::live::describe(root.path(), &plan, false, "sample").unwrap();
            assert_eq!(app.provider(&plan), api::Provider::QueryCommands);
            app.name = name;
            let entry = LaunchUrl::default();
            start::query_windows(app, plan.clone(), entry, false, worker, |queries, _| {
                Ok(queries)
            })?;
            let starts = std::fs::read_to_string(starts).unwrap();
            assert_eq!(starts.lines().count(), 2, "each window has a worker");
            Ok(())
        });
    }

    #[cfg(all(feature = "query-motion", feature = "commands", feature = "reads"))]
    async fn fade() {
        let opened = async || {
            for _ in 0..500 {
                for window in Window::list_toplevels() {
                    if ["Harbor", "Ada"]
                        .iter()
                        .all(|text| labelled(&window, text).is_some())
                    {
                        return window;
                    }
                }
                glib::timeout_future(Duration::from_millis(20)).await;
            }
            panic!("the window shows no answer of the crate and the server");
        };
        let window = opened().await;
        // The widget that fades, which can be the text or the box around it.
        let shown = || {
            let mut at = labelled(&window, "Harbor").unwrap();
            let mut least = at.opacity();
            while let Some(parent) = at.parent() {
                least = least.min(parent.opacity());
                at = parent;
            }
            least
        };
        assert_eq!(shown(), 1.);
        let press = labelled(&window, "Leave").unwrap();
        let press = press.ancestor(gtk4::Button::static_type()).unwrap();
        press.downcast::<gtk4::Button>().unwrap().emit_clicked();
        let mut between = 0;
        for _ in 0..500 {
            let now = shown();
            if now == 0. {
                assert!(between > 2, "the box jumped to its end");
                window.downcast::<Window>().unwrap().close();
                return;
            }
            between += usize::from((0.2..0.8).contains(&now));
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        panic!("the box still shows at {}", shown());
    }

    #[cfg(all(feature = "query-motion", feature = "commands", feature = "reads"))]
    #[test]
    #[ignore = "requires a GTK display"]
    fn a_window_with_rust_queries_and_requests_plays_a_transition() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::fs::PermissionsExt;
        let name =
            "layers::tests::queried::a_window_with_rust_queries_and_requests_plays_a_transition";
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let source = format!(
            r#"source person() -> string:
  url "http://{}/person"
component App:
  state away = false
  resource title = title() as shape string
  resource person = person() as shape string
  action leave:
    away = true
  view:
    column width=300 height=300:
      text person
      text title opacity=(away ? 0 : 1) transition="opacity 1s linear"
      button "Leave" press=leave width=80
"#,
            server.local_addr().unwrap()
        );
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name);
        let named = r#"{"app":{"id":"org.example.fade","name":"Fade"}}"#;
        std::fs::write(path("app.json"), named).unwrap();
        std::fs::write(path("app.contract"), source).unwrap();
        let plan = contract::compile_path(&path("app.contract")).unwrap();
        let answer = exact_engine_carrier::Answered {
            key: 1,
            reply: exact_engine_api::Reply::Called(Ok(Value::str("Harbor").to_bytes())),
        };
        let answer = serde_json::to_string(&answer).unwrap();
        let worker = path("worker");
        let script = format!("#!/bin/sh\nread call\necho 'exact-carrier {answer}'\nread call\n");
        std::fs::write(&worker, script).unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        alone(name, fade(), |name| {
            std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
                lines.find(|line| line.is_empty()).unwrap();
                let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 5";
                write!(stream, "{head}\r\nConnection: close\r\n\r\n\"Ada\"").unwrap();
            });
            gtk4::init().unwrap();
            gtk4::Settings::default()
                .unwrap()
                .set_gtk_enable_animations(true);
            let mut app = api::live::describe(root.path(), &plan, false, "sample").unwrap();
            app.name = name;
            start::query_windows(
                app,
                plan.clone(),
                LaunchUrl::default(),
                false,
                worker,
                |queries, _| Ok(queries),
            )
        });
    }

    #[cfg(all(feature = "query-motion", feature = "commands", feature = "sends"))]
    async fn swipe() {
        let hand = Hand::opened("Total 0").await;
        // The server refuses the first message and takes the second.
        for (total, outcome) in [("Total 1", "Refused"), ("Total 2", "Hello Ada")] {
            let pad = labelled(hand.0.upcast_ref(), "Pad").unwrap();
            hand.over(&pad, 0.5, &["mousedown", "1"]).await;
            // GTK joins the moves that arrive together, and a swipe starts at its second one.
            for _ in 0..4 {
                xdotool(&["mousemove_relative", "--sync", "25", "0"]).await;
                glib::timeout_future(Duration::from_millis(50)).await;
            }
            xdotool(&["mouseup", "1"]).await;
            hand.shows(total).await;
            hand.shows(outcome).await;
        }
        hand.0.close();
    }

    #[cfg(all(feature = "query-motion", feature = "commands", feature = "sends"))]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_swipe_beside_rust_queries_posts_and_the_crate_answers_after_a_refusal() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::os::unix::fs::PermissionsExt;
        let name = "layers::tests::queried::a_swipe_beside_rust_queries_posts_and_the_crate_answers_after_a_refusal";
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let source = format!(
            r#"source greet(name: string) -> string:
  method "POST"
  url "http://{}/greet"
  body json
component App:
  state sent = 0
  resource total = total(sent) as shape string
  mutation greeting as shape string
  action send:
    sent = sent + 1
    send greeting = greet("Ada")
  view:
    column width=300 height=300:
      column width=240 height=60 gesture="swipe(both, knee=64)" swiperight=send:
        text "Pad"
      text total
      if failed(greeting):
        text "Refused"
      else:
        text `${{match greeting {{ case some(text) => text, case none => "Nothing sent" }}}}`
"#,
            server.local_addr().unwrap()
        );
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name);
        let named = r#"{"app":{"id":"org.example.greet","name":"Greet"}}"#;
        std::fs::write(path("app.json"), named).unwrap();
        std::fs::write(path("app.contract"), source).unwrap();
        let plan = contract::compile_path(&path("app.contract")).unwrap();
        let mut script = String::from("#!/bin/sh\n");
        for sent in 0..3 {
            let total = Value::str(&format!("Total {sent}")).to_bytes();
            let answer = exact_engine_carrier::Answered {
                key: sent + 1,
                reply: exact_engine_api::Reply::Called(Ok(total)),
            };
            let answer = serde_json::to_string(&answer).unwrap();
            script += &format!("read call\necho 'exact-carrier {answer}'\n");
        }
        let worker = path("worker");
        std::fs::write(&worker, script + "read call\n").unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        alone(name, swipe(), |name| {
            let posts = std::thread::spawn(move || {
                [
                    ("422 Unprocessable Content", ""),
                    ("200 OK", "\"Hello Ada\""),
                ]
                .map(|(status, reply)| {
                    let (mut stream, _) = server.accept().unwrap();
                    let mut reader = BufReader::new(&stream);
                    let mut head = Vec::new();
                    while head.last().is_none_or(|line: &String| line != "\r\n") {
                        head.push(String::new());
                        reader.read_line(head.last_mut().unwrap()).unwrap();
                    }
                    let length = head.iter().find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        let named = name.eq_ignore_ascii_case("content-length");
                        named.then(|| value.trim().parse().unwrap())
                    });
                    let mut body = vec![0; length.unwrap()];
                    reader.read_exact(&mut body).unwrap();
                    let length = reply.len();
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{reply}").unwrap();
                    (head.swap_remove(0), String::from_utf8(body).unwrap())
                })
            });
            let mut app = api::live::describe(root.path(), &plan, false, "sample").unwrap();
            let protocol = entry::protocol(app.provider(&plan));
            for (part, repair) in api::live::window_parts(&app, &plan) {
                assert!(protocol.contains(part), "{repair}");
            }
            app.name = name;
            start::query_windows(
                app,
                plan.clone(),
                LaunchUrl::default(),
                false,
                worker,
                |queries, _| Ok(queries),
            )?;
            for (asked, body) in posts.join().unwrap() {
                assert_eq!(asked, "POST /greet HTTP/1.1\r\n");
                assert!(body.contains("Ada"), "{body}");
            }
            Ok(())
        });
    }
}
