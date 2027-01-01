//! Context menus of the rows of a collection.

use super::*;
#[cfg(feature = "context-menus")]
use crate::host::shortcut::Ask;

#[cfg(feature = "context-menus")]
const ROW_MENUS: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state added = 0
  state asked = "none"
  state locked = false
  action add:
    write notes.add(Note(title=`Note ${added}`))
    added = added + 1
  action ask(title: string):
    asked = title
    if locked:
      preventDefault()
  action lock:
    locked = true
  action rename:
    asked = asked + " renamed"
  view:
    column:
      button "Add" press=add
      button "Lock" press=lock
      button "Options" popovertarget="tools"
      text (pending(notes) ? "Reading" : `Added ${added}`)
      text `Asked ${asked}`
      text (locked ? "Locked" : "Open")
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          button note.title height=48 press=lock contextmenu=ask(note.title) contextPopover="tools"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Rename" role="menuitem" press=rename popovertarget="tools" popovertargetaction="hide"
"#;

#[cfg(feature = "context-menus")]
#[test]
fn seeded_collection_rows_have_context_menus_after_scrolling() {
    let root = tempfile::tempdir().unwrap();
    device(
        root.path(),
        ROW_MENUS,
        LaunchUrl::default(),
        |input, pages| {
            let open = |f: &Frame| target(f, "Rename").is_some();
            let rows = |f: &Frame| -> Vec<(Target, String)> {
                let row = |c: &&Control| c.name.starts_with("Note ");
                let rows = f.controls.iter().filter(row);
                rows.map(|c| (c.target, c.name.clone())).collect()
            };
            let mut frame = after(input, pages, Action::Wake, |f| {
                target(f, "Added 0").is_some()
            });
            for _ in 0..20 {
                input
                    .send(Action::Press(target(&frame, "Add").unwrap()))
                    .unwrap();
            }
            frame = after(input, pages, Action::Wake, |f| {
                target(f, "Added 20").is_some() && rows(f).len() > 3
            });
            assert!(!open(&frame));
            let list = |f: &Frame| f.controls.iter().find(|c| c.port.is_some()).unwrap().target;

            // The first row leaves the list and returns under a new generation.
            let (first, title) = rows(&frame)[0].clone();
            let shows = |f: &Frame| rows(f).iter().any(|(_, name)| *name == title);
            for (offset, shown) in [(480., false), (0., true)] {
                let at = exact_engine_api::ScrollPosition {
                    offset,
                    maximum: 864.,
                };
                let scroll = Action::Scroll(list(&frame), at);
                frame = after(input, pages, scroll, |f| shows(f) == shown);
            }
            let again = rows(&frame);
            let (row, _) = again.iter().find(|(_, name)| *name == title).unwrap();
            assert_ne!(*row, first);

            input
                .send(Action::Context(
                    first,
                    Box::new(Ask::at([9, 9, 0, 0])),
                    None,
                ))
                .unwrap();
            frame = after(input, pages, Action::Size(539, 480), |f| f.size.0 == 539);
            assert!(!open(&frame) && target(&frame, "Asked none").is_some());

            let asked = format!("Asked {title}");
            frame = after(
                input,
                pages,
                Action::Context(*row, Box::new(Ask::at([9, 200, 0, 0])), None),
                open,
            );
            assert!(target(&frame, &asked).is_some());

            let item = frame.controls.iter().find(|c| c.name == "Rename").unwrap();
            let choose = Action::Menu(item.target, item.menu.clone().unwrap(), None);
            frame = after(input, pages, choose, |f| !open(f));
            assert!(target(&frame, &format!("{asked} renamed")).is_some());

            // A button of the page opens the same menu, and a click outside closes it.
            let options = frame.controls.iter().find(|c| c.name == "Options").unwrap();
            let show = Action::Menu(options.target, options.menu.clone().unwrap(), None);
            frame = after(input, pages, show, open);
            let (visit, serial) = frame.layers.shown();
            let outside = Action::Dismiss(visit, serial, 0);
            frame = after(input, pages, outside, |f| !open(f));

            let lock = Action::Press(target(&frame, "Lock").unwrap());
            frame = after(input, pages, lock, |f| target(f, "Locked").is_some());
            let (row, title) = rows(&frame)[1].clone();
            let asked = format!("Asked {title}");
            frame = after(
                input,
                pages,
                Action::Context(row, Box::new(Ask::at([9, 200, 0, 0])), None),
                |f| target(f, &asked).is_some(),
            );
            assert!(!open(&frame), "`preventDefault()` keeps the menu closed");
        },
    );
}

#[cfg(feature = "context-menus")]
#[test]
fn seeded_a_collection_menu_opens_for_what_its_action_left() {
    let root = tempfile::tempdir().unwrap();
    let (channels, _pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let mut shown = Shown::open(root.path(), &channels);
    let menus = |shown: &Shown| shown.view.menus.stack.len();

    // The press renames its own button.
    shown.press("Options");
    assert!(shown.find("Choices").is_some());
    assert_eq!(menus(&shown), 1);
    shown.press("Choices");
    assert!(shown.find("Options").is_some());
    assert_eq!(menus(&shown), 0);

    let context = |t| Action::Context(t, Box::new(Ask::at([9, 9, 0, 0])), None);
    let note = shown.find("Note").unwrap();
    shown.input(context(note));
    assert_eq!(menus(&shown), 1);
    assert!(shown.find("Pressed asked").is_some());
    shown.input(Action::Dismiss(0, 0, 0));

    // The engine has replaced the element, so its action is dropped.
    let turn = Action::Press(shown.find("Turn").unwrap());
    shown.behind([turn, context(note)]);
    assert!(shown.find("Other").is_some());
    assert_eq!(menus(&shown), 0);

    #[cfg(feature = "commands")]
    {
        // The first read can itself ask for a frame.
        shown.wait_for_read();
        shown.press("Cover");
        assert_eq!(shown.view.companion.open_modals, ["cover"]);
        shown.view.dirty = false;
        shown.press("Toggle");
        assert!(!shown.view.dirty);
    }
}

#[cfg(feature = "context-menus")]
#[test]
fn seeded_text_in_a_collection_window_can_open_its_own_menu() {
    let root = tempfile::tempdir().unwrap();
    let (channels, _pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        true,
    );
    let mut shown = Shown::open(root.path(), &channels);
    let mut free = |text: &str, said: &str| {
        let (answer, mut free) = futures_channel::oneshot::channel();
        let text = shown.find(text).unwrap();
        shown.input(Action::Context(
            text,
            Box::new(Ask::at([9, 9, 0, 0])),
            Some(answer),
        ));
        assert!(shown.find(said).is_some());
        // A window that drops the question gives the text no menu.
        free.try_recv().unwrap_or(Some(false))
    };
    assert_eq!(free("Free words", "Pressed asked"), Some(true));
    assert_eq!(free("Kept words", "Pressed refused"), Some(false));
    assert_eq!(free("Note", "Pressed asked"), Some(false), "it has a menu");
    assert_eq!(
        free("Late words", "Pressed asked"),
        Some(false),
        "it names a menu"
    );
    #[cfg(feature = "commands")]
    assert_eq!(
        free("Cover words", "Pressed asked"),
        Some(false),
        "a dialog covers it"
    );
}

#[cfg(feature = "context-menus")]
const ADDER: &str = r#"collection notes: Note key id origin:
  order (id)
type Note = {
  id: string,
  title: string,
}
component Notebook:
  state added = 0
  action add:
    write notes.add(Note(title=`Note ${added}`))
    added = added + 1
  view:
    column:
      button "More" popovertarget="more"
      button "Close" popovertarget="more" popovertargetaction="hide"
      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          button note.title height=48 press=add
      column id="more" popover="manual" width=200:
        text `Added ${added}`
        button "Add" press=add
"#;

#[cfg(feature = "context-menus")]
#[test]
fn a_panel_beside_a_collection_stays_until_a_button_closes_it() {
    let root = tempfile::tempdir().unwrap();
    device(root.path(), ADDER, LaunchUrl::default(), |input, pages| {
        let open = |f: &Frame| target(f, "Add").is_some();
        let command = |f: &Frame, name: &str| {
            let button = f.controls.iter().find(|c| c.name == name).unwrap();
            Action::Menu(button.target, button.menu.clone().unwrap(), None)
        };
        let mut frame = after(input, pages, Action::Wake, |f| target(f, "More").is_some());
        assert!(!open(&frame));
        for closer in ["More", "Close"] {
            frame = after(input, pages, command(&frame, "More"), open);
            let press = target(&frame, "Add").unwrap();
            let count = if closer == "More" {
                "Added 1"
            } else {
                "Added 2"
            };
            frame = after(input, pages, Action::Press(press), |f| {
                target(f, count).is_some()
            });
            assert!(open(&frame));
            frame = after(input, pages, command(&frame, closer), |f| !open(f));
        }
    });
}

#[cfg(feature = "popover-commands")]
const HEARD: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state count = 0
  action open:
    showPopover("first", source="open")
  action swap:
    showPopover("second")
    hidePopover("first")
  action told(name: string, e: ToggleEvent):
    write notes.add(Note(title=`${count} ${name} ${e.newState}`))
    count = count + 1
  view:
    column:
      button "Open" id="open" press=open
      text (pending(notes) ? "Reading" : "Read")
      text `Count ${count}`
      list virtualized=true height=120 estimated-item-height=20:
        for note in notes:
          text note.title height=20
      column id="first" popover="manual" toggle=told("first"):
        button "Swap" press=swap
      column id="second" popover="manual" toggle=told("second"):
        text "Second"
"#;

/// The action of `toggle` can write to the collection, and the next frame has what it changed.
#[cfg(feature = "popover-commands")]
#[test]
fn a_toggle_writes_to_the_collection_before_the_next_frame() {
    let root = tempfile::tempdir().unwrap();
    device(root.path(), HEARD, LaunchUrl::default(), |input, pages| {
        let shows = |f: &Frame, name: &str| target(f, name).is_some();
        let mut frame = after(input, pages, Action::Wake, |f| shows(f, "Read"));
        let press = Action::Press(target(&frame, "Open").unwrap());
        frame = after(input, pages, press, |f| shows(f, "Swap"));
        assert!(shows(&frame, "Count 1"));
        let press = Action::Press(target(&frame, "Swap").unwrap());
        // The commands run in order, so the second opens before the first closes.
        frame = after(input, pages, press, |f| !shows(f, "Swap"));
        assert!(shows(&frame, "Count 3") && shows(&frame, "Second"));
        let written = |f: &Frame| {
            let notes = ["0 first open", "1 second open", "2 first closed"];
            notes.iter().all(|note| shows(f, note))
        };
        if !written(&frame) {
            wait_for(input, pages, written);
        }
    });
}
