//! The same in a window that shows a collection, whose engine queues each input for a later turn.
use super::*;
use crate::desktop::forms::tests::{beside_a_collection, in_collection};

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_collection_window_moves_a_panel_beside_a_deep_row() {
    let name =
        "popover_commands::tests::collections::a_collection_window_moves_a_panel_beside_a_deep_row";
    beside_a_collection(name, DEEP, act_on_a_deep_row());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn popovers_beside_a_collection_share_one_stack() {
    let name = "popover_commands::tests::collections::popovers_beside_a_collection_share_one_stack";
    beside_a_collection(name, MIXED, mix_actions_and_buttons());
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_button_beside_a_collection_toggles_what_another_opened() {
    let name =
        "popover_commands::tests::collections::a_button_beside_a_collection_toggles_what_another_opened";
    beside_a_collection(name, &buttons("auto"), press_the_buttons("auto"));
}

/// Each row of the collection is the source of one panel.
const ROWS: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (title)
component App:
  state said = ""
  state picked = ""
  action fill:
    write notes.add(Note(title="Maple"))
    write notes.add(Note(title="Oak"))
    write notes.add(Note(title="Pine"))
  action pick(id: string):
    picked = id
    showPopover("card", source=`row-${id}`)
  action flip(id: string):
    picked = id
    togglePopover("card", source=`row-${id}`)
  action above:
    write notes.add(Note(title="Ash"))
  action drop:
    write notes.remove(picked)
  action told(e: ToggleEvent):
    said = said + " " + e.oldState + ">" + e.newState
  view:
    column width=600 align-items="flex-start":
      button "Fill" press=fill width=100 height=40
      if !pending(notes):
        text "Read"
      list virtualized=true height=160 width=400 estimated-item-height=40:
        for note in notes:
          row id=`row-${note.id}` height=40:
            text note.title width=100
            button `Pick ${note.title}` press=pick(note.id) width=100 height=36
            button `Flip ${note.title}` press=flip(note.id) width=100 height=36
      text `Said${said}`
      column id="card" popover="auto" toggle=told width=220 height=110:
        input autofocus=true aria-label="Name" value="field" height=30
        text "Card"
        button "Above" press=above width=80 height=30
        button "Drop" press=drop width=80 height=30
"#;

async fn pick_rows() {
    let hand = Hand::opened("Read").await;
    hand.click("1", "Fill").await;
    hand.shows("Pine").await;
    let says = async |events: &[&str]| says(&hand, &events.concat()).await;
    let beside = |row: &str| {
        let [x, y, _, h] = at(&hand, row).unwrap();
        move |[px, py, ..]: [i32; 4]| (px, py) == (x, y + h)
    };
    hand.click("1", "Pick Oak").await;
    hand.focused("field").await;
    stands(&hand, "Card", beside("Oak")).await;
    says(&[OPENED]).await;

    // A new row above moves the source, and the open panel goes with it.
    let was = at(&hand, "Oak").unwrap();
    hand.click("1", "Above").await;
    hand.shows("Ash").await;
    hand.eventually(|_| at(&hand, "Oak").is_some_and(|now| now[1] == was[1] + 40))
        .await;
    stands(&hand, "Card", beside("Oak")).await;
    hand.focused("Above").await;
    says(&[OPENED]).await;

    // The source leaves the collection, and with it the button that had the focus before.
    hand.click("1", "Drop").await;
    gone(&hand, "Oak").await;
    gone(&hand, "Card").await;
    let mut told = vec![OPENED, CLOSED];
    says(&told).await;

    // The button of another row opens the panel again, closes it, and gets the focus back.
    for _ in 0..2 {
        hand.click("1", "Flip Maple").await;
        hand.focused("field").await;
        hand.click("1", "Flip Maple").await;
        gone(&hand, "Card").await;
        hand.focused("Flip Maple").await;
        told.extend([OPENED, CLOSED]);
    }
    says(&told).await;

    // A press on another row closes the panel, and its action opens it there.
    hand.click("1", "Pick Maple").await;
    stands(&hand, "Card", beside("Maple")).await;
    hand.click("1", "Pick Ash").await;
    stands(&hand, "Card", beside("Ash")).await;
    told.extend([OPENED, CLOSED, OPENED]);
    says(&told).await;
    hand.key("Escape").await;
    gone(&hand, "Card").await;
    hand.focused("Pick Ash").await;
    told.push(CLOSED);
    says(&told).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_panel_stays_with_its_row_and_closes_when_the_row_leaves() {
    let name = "popover_commands::tests::collections::a_panel_stays_with_its_row_and_closes_when_the_row_leaves";
    in_collection(name, ROWS, pick_rows());
}
