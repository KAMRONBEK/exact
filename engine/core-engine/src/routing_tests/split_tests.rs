//! The empty pane of a split on a tab after the first.
use super::*;
use exact_scene::Entry;

fn wide(source: &str) -> Host {
    let mut h = Host::new(&contract::compile(source).unwrap());
    h.engine.open("/library").unwrap();
    h.engine.resize(Viewport {
        width: 1024.,
        height: 768.,
        font: 16.,
    });
    h.apply(&Op::Present);
    h
}

/// The selected tab's entries: its root, then its empty pane while the app shows one.
fn selected(h: &Host) -> Vec<Entry> {
    let entries = h.scene.entries().into_iter().map(|(entry, _)| *entry);
    entries.filter(|entry| entry.stack().is_some()).collect()
}

/// The pane has the order of its tab's root, which is 0 in native builds. Counted from the
/// first tab there, it would be above a visit on its own tab.
#[test]
fn an_empty_pane_keeps_its_place_in_the_stack() {
    let h = wide(
        r#"routes nav:
  tab start "/" Page
  tab home "/library" split Page width=320 empty=Pane:
    item "/library/item" Page
component App:
  view:
    main width="100%" height="100%":
      outlet
component Page:
  view:
    text "Page"
component Pane:
  view:
    text "Empty"
"#,
    );
    let orders: Vec<_> = selected(&h).iter().map(Entry::stack_order).collect();
    let root = u32::from(!cfg!(exact_native));
    assert_eq!(orders, [root, root]);
}

#[test]
fn the_selected_list_owns_its_mounted_placeholder() {
    let source = r#"routes nav:
  tab start "/" split First width=320:
    one "/one" Page
  tab home "/library" split Second width=320:
    item "/library/item" Page
component App:
  view:
    main width="100%" height="100%":
      outlet
component Page:
  view:
    text "Page"
component First:
  view:
    column:
      column navigationSplit="placeholder":
        text "First"
component Second:
  state shown = true
  action turn:
    shown = !shown
  view:
    column position="absolute" inset=0:
      button "Turn" press=turn testId="turn"
      if shown:
        column navigationSplit="placeholder" testId="second":
          text "Second"
"#;
    let single = source.replace(
        "  tab start \"/\" split First width=320:",
        "  tab start \"/\" Page:",
    );
    for app in [source, &single] {
        let mut h = wide(app);
        let list = selected(&h)[0].node;
        for panes in [1, 0, 1] {
            assert_eq!(selected(&h).len(), 1 + panes);
            if panes == 1 {
                assert_eq!(selected(&h)[1].node, h.node("second"));
            }
            assert!(!h.scene.navigation_covered(list), "{panes} panes");
            let whole = h.engine.project_tables().unwrap().unwrap().sides.entries;
            let whole: Vec<_> = whole.values().map(|(entry, _)| *entry).collect();
            let live = h.scene.entries().into_iter().map(|(entry, _)| *entry);
            assert_eq!(whole, live.collect::<Vec<_>>());
            h.apply(&Op::Press("turn"));
            h.apply(&Op::Present);
        }
    }
}
