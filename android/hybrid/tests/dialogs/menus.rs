//! A menu item that opens a dialog.

use super::dialog_tests::{boot_popovers, pump_all};
use super::wire::Mirror;
use exact_android::Session;

#[test]
fn a_menu_row_closes_its_menu_and_opens_a_dialog() {
    let (mut session, mut scene) = boot_popovers(
        r#"component App:
  state log = ""
  action note(what: string):
    log = `${log}${what} `
  action both:
    showModal("confirm")
  action undo:
    showModal("name")
    close("name")
  view:
    main padding=80:
      button "Options" popovertarget="item" testId="open"
      column id="item" popover="auto" role="menu":
        button "Delete" commandfor="confirm" command="show-modal" testId="delete"
        column role="group" aria-label="Item":
          button "Rename" appearance="none" press=note("rename") commandfor="name" command="show-modal" testId="rename"
        button "Both" press=both commandfor="name" command="show-modal" testId="both"
        button "Undo" press=undo commandfor="name" command="show-modal" testId="undo"
      dialog id="confirm" role="alertdialog" aria-label="Delete this item?":
        button "Cancel" commandfor="confirm" command="close" testId="cancel"
        button "Remove" commandfor="confirm" command="close" press=note("removed")
      dialog id="name" aria-label="Name":
        button "Done" commandfor="name" command="close" testId="done"
      text log testId="log"
"#,
    );
    let mut now = 0;
    let mut press = |session: &mut Session, scene: &mut Mirror, name: &str| {
        now += 1;
        let node = scene.any_by_test_id(name)[0];
        let generation = scene.nodes[&node].generation;
        assert!(
            session.press(scene.revision, node, generation, now),
            "{name}"
        );
        pump_all(session, scene);
    };
    let open = |scene: &Mirror| -> Vec<String> {
        let tail = scene.dialogs.as_ref().unwrap();
        let title = |id: &u32| {
            tail.dialogs
                .iter()
                .find(|d| d.node == *id)
                .unwrap()
                .title
                .clone()
        };
        tail.open_stack.iter().map(title).collect()
    };
    for (row, title, close, log) in [
        ("delete", "Delete this item?", "cancel", ""),
        ("rename", "Name", "done", "rename "),
    ] {
        press(&mut session, &mut scene, "open");
        assert_eq!(open(&scene).len(), 1, "{row}");
        press(&mut session, &mut scene, row);
        assert_eq!(open(&scene), [title], "{row}");
        press(&mut session, &mut scene, close);
        assert!(open(&scene).is_empty(), "{row}");
        let text = scene.by_test_id("log").unwrap();
        assert_eq!(scene.texts_under(text).concat(), log, "{row}");
    }
    // The menu closes too when the action itself closes the dialog that it opened.
    press(&mut session, &mut scene, "open");
    press(&mut session, &mut scene, "undo");
    assert!(open(&scene).is_empty());
    // A dialog that the action opens stays under the item's own.
    press(&mut session, &mut scene, "open");
    press(&mut session, &mut scene, "both");
    assert_eq!(open(&scene), ["Delete this item?", "Name"]);
}

#[test]
fn a_menu_button_keeps_its_image_and_caption_column() {
    let (mut session, mut scene) = boot_popovers(
        r#"component App:
  view:
    main:
      button "Folders" popovertarget="folders" testId="open"
      column id="folders" popover="auto" role="menu":
        button role="menuitem" popovertarget="folders" popovertargetaction="hide" testId="archive" display="flex":
          image "symbol:archive" width=17 height=17 aria-hidden=true testId="icon"
          column gap=2:
            text "Archive Folder"
            text "Excludes this folder from updates."
"#,
    );
    let open = scene.by_test_id("open").unwrap();
    assert!(session.press(scene.revision, open, scene.nodes[&open].generation, 1));
    pump_all(&mut session, &mut scene);
    let action = scene.any_by_test_id("archive")[0];
    let icon = scene.any_by_test_id("icon")[0];
    assert_eq!(scene.nodes[&icon].parent, action);
    assert_eq!(
        scene.texts_under(action),
        ["Archive Folder", "Excludes this folder from updates."]
    );
}
