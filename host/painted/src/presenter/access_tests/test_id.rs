use super::*;

#[test]
fn reader_access_carries_test_ids_for_controls_bars_surfaces_and_toggles() {
    // Controls and fields carry their testId through reader_access; unset nodes carry "".
    let _hosting = hosting();
    let mut p = boot(CONTROLS, (320., 600.), 0);
    let shown = statement(&mut p);
    let ids: Vec<_> = shown
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.test_id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            ("Settings", "title"),
            ("On this phone", "levelled"),
            ("Remember me", "check"),
            ("Sound", "switch"),
            ("Volume", "slider"),
            ("Bold", "toggle"),
            ("Save", "save"),
            ("Unavailable", "off"),
            ("Nothing yet", "status"),
            ("Read more", "link"),
            ("Favourite", "star"),
            ("Name", "name"),
        ]
    );

    // Unset testId is empty; spaces and slashes are carried verbatim.
    let mut p = boot(
        r#"component App
  state tag = "save"
  action rename
    tag = "save-now"
  action clear
    tag = ""
  view
    column width=320 height=240 align-items="flex-start"
      button "Save" press=rename testId=tag height=24
      button "Plain" press=clear height=24
      text "Status" role="status" testId=tag height=20
      button "Spaced" testId="save draft" height=24
      button "Slashed" testId="nav/save" height=24
      select aria-label="Course" testId="course" width=160 height=30
        option value="soup" testId="opt-soup"
          text "Soup"
        option value="salad"
          text "Salad"
"#,
        (320., 240.),
        0,
    );
    let first = statement(&mut p);
    assert_eq!(named(&first.nodes, "Save").test_id, "save");
    assert_eq!(named(&first.nodes, "Plain").test_id, "");
    assert_eq!(named(&first.nodes, "Spaced").test_id, "save draft");
    assert_eq!(named(&first.nodes, "Slashed").test_id, "nav/save");
    assert_eq!(named(&first.nodes, "Course").test_id, "course");

    // Changing or clearing only testId emits TEST_ID cache invalidation without TalkBack speech events.
    let save_before = named(&first.nodes, "Save").clone();
    let status_before = named(&first.nodes, "Status").clone();
    tap(&mut p, "save");
    let renamed = statement(&mut p);
    assert!(!renamed.whole);
    assert_eq!(
        renamed.changes,
        [
            (save_before.id, change::TEST_ID, 0.0, 0.0),
            (status_before.id, change::TEST_ID, 0.0, 0.0),
        ]
    );
    let save_after = named(&renamed.nodes, "Save");
    assert_eq!(save_after.test_id, "save-now");
    assert_eq!(
        (
            save_after.role,
            save_after.flags,
            &save_after.name,
            &save_after.value,
            &save_after.hint,
        ),
        (
            save_before.role,
            save_before.flags,
            &save_before.name,
            &save_before.value,
            &save_before.hint,
        )
    );
    let plain_view = named(&renamed.nodes, "Plain").view;
    p.tap(plain_view).unwrap();
    settle(&mut p);
    let cleared = statement(&mut p);
    assert_eq!(
        cleared.changes,
        [
            (save_before.id, change::TEST_ID, 0.0, 0.0),
            (status_before.id, change::TEST_ID, 0.0, 0.0),
        ]
    );
    assert_eq!(named(&cleared.nodes, "Save").test_id, "");

    // An open select menu (painted or top-layer) carries each option's testId, not the select's on the listbox.
    for overlays in [false, true] {
        if overlays {
            p.serve_overlays();
        }
        assert!(p.access_act(named(&cleared.nodes, "Course").id, act::CLICK, 0., 0.));
        settle(&mut p);
        let open = statement(&mut p);
        assert_eq!(open.host != 0, overlays);
        assert_eq!(
            open.nodes
                .iter()
                .find(|n| n.role == role::LIST_BOX)
                .unwrap()
                .test_id,
            ""
        );
        assert_eq!(named(&open.nodes, "Soup").test_id, "opt-soup");
        assert_eq!(named(&open.nodes, "Salad").test_id, "");
        assert!(p.access_act(
            named(&open.nodes, if overlays { "Soup" } else { "Salad" }).id,
            act::CLICK,
            0.,
            0.
        ));
        settle(&mut p);
        let _ = statement(&mut p);
    }

    // Grouped toggle rows expose the switch's testId, else the row's, else "".
    let toggles = TOGGLES.replace(
        "        row\n          text \"Muted\"",
        "        row testId=\"muted-row\"\n          text \"Muted\"",
    );
    let mut p = boot(&toggles, (320., 600.), 0);
    let nodes = statement(&mut p).nodes;
    assert_eq!(named(&nodes, "Dark mode").test_id, "dark");
    assert_eq!(named(&nodes, "Play sounds").test_id, "sound");
    assert_eq!(named(&nodes, "Muted").test_id, "muted-row");
    assert_eq!(named(&nodes, "Managed").test_id, "");

    // Shelf bars, rows, menus and alerts carry testIds; synthetic Up and alert texts carry "".
    let mut p = shelf(3);
    let page = statement(&mut p);
    assert_eq!(named(&page.nodes, "Add Book").test_id, "add-book");
    assert_eq!(
        named(&page.nodes, "Search title or author").test_id,
        "search"
    );
    assert_eq!(named(&page.nodes, "Filter").test_id, "filter");
    assert_eq!(named(&page.nodes, "All").test_id, "filter-all");
    let row = named(&page.nodes, "Book 1 Susanna Clarke 44% · page 120 of 272");
    assert_eq!(row.test_id, "book-seed-1");
    let tail = &page.nodes[page.nodes.len() - 4..];
    assert_eq!(
        tail.iter().map(|n| n.test_id.as_str()).collect::<Vec<_>>(),
        ["tabs", "tab-library", "tab-discover", "tab-stats"]
    );
    assert!(p.access_act(row.id, act::LONG_CLICK, 0., 0.));
    settle(&mut p);
    let menu = statement(&mut p);
    assert_eq!(named(&menu.nodes, "Remove…").test_id, "menu-remove");
    assert!(p.access_act(menu.nodes[0].id, act::CLICK, 0., 0.));
    settle(&mut p);
    let alert = statement(&mut p);
    assert_eq!(named(&alert.nodes, "Cancel").test_id, "remove-cancel");
    assert_eq!(named(&alert.nodes, "Remove").test_id, "remove-confirm");
    assert_eq!(
        alert
            .nodes
            .iter()
            .find(|n| n.role == role::HEADING)
            .unwrap()
            .test_id,
        ""
    );
    assert!(p.access_act(named(&alert.nodes, "Cancel").id, act::CLICK, 0., 0.));
    settle(&mut p);
    tap(&mut p, "book-seed-1");
    let detail = statement(&mut p);
    assert_eq!(
        detail
            .nodes
            .iter()
            .find(|n| n.role == role::UP)
            .unwrap()
            .test_id,
        ""
    );
}

#[test]
fn dialogs_and_hosted_elements_keep_semantic_nodes_and_unique_test_ids() {
    // A scrollable dialog publishes its testId only on the dialog node, never duplicated on its inner scroller.
    let mut p = boot(
        r#"component App
  view
    column width=320 height=300
      column role="dialog" aria-label="Details" testId="details" overflow="auto" width=240 height=60
        text "Line 1" height=40 flex-shrink=0
        text "Line 2" height=40 flex-shrink=0
        text "Line 3" height=40 flex-shrink=0
"#,
        (320., 300.),
        0,
    );
    let tree = statement(&mut p);
    let dialog = tree.nodes.iter().find(|n| n.role == role::DIALOG).unwrap();
    let scroller = tree
        .nodes
        .iter()
        .find(|n| n.role == role::SCROLLER && n.parent == dialog.id)
        .unwrap();
    assert_eq!(dialog.test_id, "details");
    assert_eq!(scroller.test_id, "");
    assert_eq!(
        tree.nodes.iter().filter(|n| n.test_id == "details").count(),
        1
    );

    // A non-scrolling focusable dialog keeps its named, focusable child group (identical to an
    // app with no testId) and publishes testId once on the outer dialog; focusable or pressable
    // iframes and native modules keep their shared semantic nodes for Android TalkBack and
    // desktop AccessKit (Linux AT-SPI and Windows UIA).
    let mut p = boot(
        r#"component App
  state opened = 0
  action openDeck
    opened = opened + 1
  view
    column width=320 height=360
      column role="dialog" aria-label="Details" tabindex=0 testId="details" width=240 height=60
        text "Body" height=20
      iframe src="https://example.com/" aria-label="Manual" tabindex=0 testId="manual" width=200 height=60
      iframe src="https://example.com/" aria-label="Deck" tabindex=0 press=openDeck testId="deck" width=200 height=60
      x-map aria-label="Map" tabindex=0 testId="map" width=200 height=60
"#,
        (320., 360.),
        0,
    );
    let tree = statement(&mut p);
    let dialogs: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| n.test_id == "details")
        .collect();
    assert_eq!(dialogs.len(), 1, "{:?}", tree.nodes);
    let dialog = dialogs[0];
    assert_eq!(dialog.role, role::DIALOG);
    assert_ne!(dialog.flags & flag::FOCUSABLE, 0);
    let focus_group = tree
        .nodes
        .iter()
        .find(|n| n.role == role::GROUP && n.parent == dialog.id)
        .expect("non-scrolling focusable dialog keeps its child group");
    assert_eq!(focus_group.name, "Details");
    assert_ne!(focus_group.flags & flag::FOCUSABLE, 0);
    assert_eq!(focus_group.test_id, "");
    let body = named(&tree.nodes, "Body");
    assert_eq!(body.parent, focus_group.id);

    let manual = named(&tree.nodes, "Manual");
    assert_eq!(manual.role, role::GROUP);
    assert_ne!(manual.flags & flag::FOCUSABLE, 0);
    assert_eq!(manual.test_id, "manual");

    let deck = named(&tree.nodes, "Deck");
    assert_eq!(deck.role, role::BUTTON);
    assert_ne!(deck.flags & flag::CLICK, 0);
    assert_ne!(deck.flags & flag::FOCUSABLE, 0);
    assert_eq!(deck.test_id, "deck");

    let map = named(&tree.nodes, "Map");
    assert_eq!(map.role, role::GROUP);
    assert_ne!(map.flags & flag::FOCUSABLE, 0);
    assert_eq!(map.test_id, "map");

    // Desktop AccessKit (shared by Linux AT-SPI and Windows UIA) keeps the dialog's child group
    // and the hosted elements' semantic nodes.
    let mut desktop = crate::presenter::accesskit::WindowTree::default();
    let (update, changed) = desktop.update(&mut p, "App", (320., 360.), 1., false, |_| false);
    assert!(changed);
    let ak_dialog = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == ::accesskit::Role::Dialog && n.label() == Some("Details"))
        .map(|(_, n)| n)
        .expect("dialog in AccessKit tree");
    let ak_group = update
        .nodes
        .iter()
        .find(|(id, n)| {
            ak_dialog.children().contains(id)
                && n.role() == ::accesskit::Role::Group
                && n.label() == Some("Details")
        })
        .map(|(_, n)| n)
        .expect("focusable child group under dialog in AccessKit tree");
    assert!(
        update
            .nodes
            .iter()
            .any(|(id, n)| { ak_group.children().contains(id) && n.label() == Some("Body") }),
        "dialog Body stays parented under child group in AccessKit: {:?}",
        update.nodes
    );
    for label in ["Manual", "Deck", "Map"] {
        assert!(
            update.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "desktop AccessKit tree lost semantic node {label:?}: {:?}",
            update.nodes
        );
    }
}

#[test]
fn pushed_route_up_arrow_carries_authored_back_test_id_and_keeps_identity_and_action() {
    const PUSHED: &str = r#"routes nav
  home "/"
  detail "/detail"
  sheet "/sheet"
  sheetDetail "/sheet/detail"
component App
  state backTag = "back"
  action open(url: string)
    nav = push(nav, url)
  action goBack
    nav = back(nav)
  action renameBack
    backTag = "back-now"
  action clearBack
    backTag = ""
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width=412 height=840
      for e in stack(nav) key = e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0
            header
              text "Home" role="heading" aria-level=1
            button "Open detail" press=open("/detail") testId="open-detail" height=40
            button "Open sheet" press=open("/sheet") testId="open-sheet" height=40
        if e.name == "detail"
          column navigationKey=`${e.id}` position="absolute" inset=0
            header
              button id="back" press=goBack testId=backTag aria-label="Back"
                text "Back"
              text "Detail" role="heading" aria-level=2
            button "Rename back" press=renameBack testId="rename-back" height=40
            button "Clear back" press=clearBack testId="clear-back" height=40
        if e.name == "sheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="medium" position="absolute" inset=0
            header
              button id="back" press=goBack testId="sheet-close" aria-label="Close"
                text "Close"
              text "Sheet" role="heading" aria-level=2
            button "Push in sheet" press=open("/sheet/detail") testId="push-sheet" height=40
        if e.name == "sheetDetail"
          column navigationKey=`${e.id}` position="absolute" inset=0
            header
              button id="back" press=goBack testId="sheet-back" aria-label="Back"
                text "Back"
              text "Sheet Detail" role="heading" aria-level=2
            text "Nested"
"#;
    let mut p = boot(PUSHED, (412., 840.), 0);
    p.serve_requests();
    p.serve_windows(Box::new(Blank));
    assert_eq!(p.serve_bars(Box::new(Blank)), None);
    assert_eq!(p.set_window(WINDOW), None);
    settle(&mut p);

    // Primary pushed route: Up arrow carries the authored Back control's testId while keeping
    // its virtual identity (UP), view=0, empty label (Android fills "Navigate up"), and Back action.
    tap(&mut p, "open-detail");
    let detail = statement(&mut p);
    let up = detail.nodes.iter().find(|n| n.role == role::UP).unwrap();
    assert_eq!(up.id, UP);
    assert_eq!(up.view, 0);
    assert_eq!(up.action_owner, 0);
    assert_eq!(up.flags, flag::CLICK);
    assert_eq!(up.name, "");
    assert_eq!(up.test_id, "back");
    assert!(up.actions.is_empty());

    // Updating or clearing the authored Back control's testId invalidates the Up arrow cleanly.
    tap(&mut p, "rename-back");
    let renamed = statement(&mut p);
    assert_eq!(renamed.changes, [(UP, change::TEST_ID, 0.0, 0.0)]);
    assert_eq!(
        renamed
            .nodes
            .iter()
            .find(|n| n.role == role::UP)
            .unwrap()
            .test_id,
        "back-now"
    );

    tap(&mut p, "clear-back");
    let cleared = statement(&mut p);
    assert_eq!(cleared.changes, [(UP, change::TEST_ID, 0.0, 0.0)]);
    assert_eq!(
        cleared
            .nodes
            .iter()
            .find(|n| n.role == role::UP)
            .unwrap()
            .test_id,
        ""
    );

    // Clicking the Up arrow still runs system Back and returns to Home.
    assert!(p.access_act(UP, act::CLICK, 0., 0.));
    settle(&mut p);
    let home = statement(&mut p);
    assert_eq!(home.pane.1, "Home");
    assert!(home.nodes.iter().all(|n| n.role != role::UP));

    // Pushed route inside a modal sheet: Up arrow takes the sheet route's Back control testId.
    tap(&mut p, "open-sheet");
    let _ = statement(&mut p);
    tap(&mut p, "push-sheet");
    let sheet_detail = statement(&mut p);
    let sheet_up = sheet_detail
        .nodes
        .iter()
        .find(|n| n.role == role::UP)
        .expect("pushed sheet route exposes Up arrow");
    assert_eq!(sheet_up.id, UP);
    assert_eq!(sheet_up.view, 0);
    assert_eq!(sheet_up.test_id, "sheet-back");
    assert!(p.access_act(UP, act::CLICK, 0., 0.));
    settle(&mut p);
    let sheet_root = statement(&mut p);
    assert_eq!(sheet_root.pane.1, "Sheet");
    assert_eq!(named(&sheet_root.nodes, "Close").test_id, "sheet-close");
}

#[test]
fn test_id_is_attribute_only_and_never_alters_tree_structure() {
    fn strip_test_ids<D: DataSource>(p: &mut Presenter<D>) {
        let roots = p.host.runner().roots();
        let ids = p
            .host
            .kernel()
            .preorder_where(&roots, |_, props| props.get(PropId::TestId).is_some());
        if ids.is_empty() {
            return;
        }
        let ops: Vec<_> = ids
            .into_iter()
            .map(|id| exact_kernel::Op::ClearProp {
                id,
                prop: PropId::TestId,
            })
            .collect();
        let kernel = p.host.runner_mut().kernel_mut();
        let epoch = kernel.epoch();
        kernel.apply(0, epoch + 1, &ops).unwrap();
        p.access_reset();
    }

    fn without_test_id(nodes: &[Node]) -> Vec<Node> {
        nodes
            .iter()
            .cloned()
            .map(|mut n| {
                n.test_id.clear();
                n
            })
            .collect()
    }

    type AkNode = (
        ::accesskit::NodeId,
        ::accesskit::Role,
        Option<String>,
        Option<String>,
        Vec<::accesskit::NodeId>,
    );

    fn ak_signature(p: &mut Presenter<Data>, size: (f32, f32)) -> Vec<AkNode> {
        let mut desktop = crate::presenter::accesskit::WindowTree::default();
        let (update, _) =
            desktop.update(p, "App", (size.0 as f64, size.1 as f64), 1., false, |_| {
                false
            });
        update
            .nodes
            .into_iter()
            .map(|(id, n)| {
                (
                    id,
                    n.role(),
                    n.label().map(str::to_owned),
                    n.value().map(str::to_owned),
                    n.children().to_vec(),
                )
            })
            .collect()
    }

    fn assert_invariance(label: &str, mut p: Presenter<Data>, size: (f32, f32)) {
        let (with_ids, host_a, pane_a) = p.access_tree();
        let ak_a = ak_signature(&mut p, size);
        strip_test_ids(&mut p);
        let (stripped, host_b, pane_b) = p.access_tree();
        let ak_b = ak_signature(&mut p, size);
        assert!(
            stripped.iter().all(|n| n.test_id.is_empty()),
            "{label}: stripped tree still had test_id"
        );
        assert_eq!(host_a, host_b, "{label}: host differed");
        assert_eq!(pane_a, pane_b, "{label}: pane differed");
        assert_eq!(
            without_test_id(&with_ids),
            stripped,
            "{label}: testId altered access_tree"
        );
        assert_eq!(ak_a, ak_b, "{label}: testId altered AccessKit tree");
    }

    assert_invariance("controls", boot(CONTROLS, (320., 600.), 0), (320., 600.));
    assert_invariance("toggles", boot(TOGGLES, (320., 600.), 0), (320., 600.));
    assert_invariance("shelf-library", shelf(3), (412., 840.));
    assert_invariance(
        "non-scrolling-dialog",
        boot(
            r#"component App
  view
    column width=320 height=300
      column role="dialog" aria-label="Details" tabindex=0 testId="details" width=240 height=60
        text "Body" height=20
      column role="alertdialog" aria-label="Confirm" tabindex=0 testId="confirm" width=240 height=60
        text "Sure?" height=20
"#,
            (320., 300.),
            0,
        ),
        (320., 300.),
    );
    assert_invariance(
        "scrollable-dialog",
        boot(
            r#"component App
  view
    column width=320 height=300
      column role="dialog" aria-label="Details" testId="details" overflow="auto" width=240 height=60
        text "Line 1" height=40 flex-shrink=0
        text "Line 2" height=40 flex-shrink=0
        text "Line 3" height=40 flex-shrink=0
"#,
            (320., 300.),
            0,
        ),
        (320., 300.),
    );
}
