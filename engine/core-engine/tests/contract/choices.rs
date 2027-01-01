use super::*;
use exact_scene::{state, Authored};

#[cfg(not(exact_choice_keys))]
#[test]
fn unselected_choices_publish_no_keyboard_hints() {
    let plan = contract::compile(
        r#"component App:
  view:
    column role="listbox" direction="rtl" aria-orientation="horizontal":
      text "Tea" role="option"
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let row = scene.row::<Authored>(scene.reading_order()[0]).unwrap().0;
    assert_eq!((row.value, row.state & state::HORIZONTALGROUP), (0, 0));
}

#[cfg(exact_choice_keys)]
#[test]
fn list_and_tree_keys_match_the_browser() {
    use exact_scene::{
        choices::{choice_key, Choice},
        Role,
    };
    let cases: serde_json::Value = serde_json::from_str(include_str!("choice-keys.json")).unwrap();
    for (name, initial, attrs, items) in [
        ("listbox", "Bold", "", ["Bold", "Italic", "Code", "Color"]),
        (
            "horizontalRTL",
            "Underline",
            r#"direction="rtl" aria-orientation="horizontal""#,
            ["Bold", "Italic", "Color", "Underline"],
        ),
        (
            "scroll",
            "Underline",
            r#"direction="rtl" aria-orientation="horizontal" height=120"#,
            ["Bold", "Italic", "Color", "Underline"],
        ),
        ("tree", "Folder", "", ["", "", "", ""]),
        ("treeAdjacent", "Folder", "", ["", "", "", ""]),
        ("treeRTL", "Folder", r#"direction="rtl""#, ["", "", "", ""]),
    ] {
        let tag = if name == "scroll" { "scroll" } else { "column" };
        let tree = name.starts_with("tree");
        let group = if tree { "tree" } else { "listbox" };
        let member = if tree { Role::Treeitem } else { Role::Option };
        let body = if name == "treeAdjacent" {
            r#"button "Folder" role="treeitem" press=toggle
      column role="group":
        button "Notes" role="treeitem" press=toggle"#
                .to_string()
        } else if tree {
            r#"button "Folder" role="treeitem" aria-expanded=opened press=toggle
      if opened:
        text "Divider"
        column role="group":
          button "Notes" role="treeitem" press=toggle
      button "Readme" role="treeitem" press=toggle"#
                .to_string()
        } else {
            format!(
                r#"for name in {items:?} key=name:
        text name role="option" aria-disabled=(name == "Italic") press=toggle"#
            )
        };
        let plan = contract::compile(&format!(
            r#"component App:
  state opened = {}
  action toggle:
    opened = !opened
  view:
    {tag} role="{group}" {attrs}:
      {body}
"#,
            name == "treeRTL"
        ))
        .unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let mut focus = initial.to_owned();
        let mut prefix = String::new();
        let steps = if name == "scroll" {
            "horizontalRTL"
        } else {
            name
        };
        for step in cases[steps].as_array().unwrap() {
            let order = scene.reading_order();
            let root = order[0];
            let stops = order
                .into_iter()
                .filter(|&id| {
                    scene.role(id) == Some(member)
                        && scene.row::<Authored>(id).unwrap().0.state & state::ARIADISABLED == 0
                })
                .collect::<Vec<_>>();
            let at = *stops
                .iter()
                .find(|&&id| scene.name(id).as_ref() == Some(&focus))
                .unwrap();
            let key = step[0].as_str().unwrap();
            let letter = key.len() == 1;
            if letter {
                prefix.push_str(key);
            } else {
                prefix.clear();
            }
            let result = choice_key(
                &scene,
                root,
                &stops,
                at,
                if letter { &prefix } else { key },
                letter,
            );
            assert_eq!(result == Choice::Press, step[2], "{name} {step}");
            match result {
                Choice::Focus(id) => focus = scene.name(id).unwrap(),
                Choice::Press if tree => {
                    assert_eq!(engine.post(Event::Press { node: at }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Accepted);
                    present(&mut engine, &mut scene);
                }
                _ => {}
            }
            assert_eq!(focus, step[1], "{name} {step}");
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn virtual_choices_use_logical_order() {
    use exact_core_engine::HostCommand;
    use exact_scene::{NativeEvent, Role, Target};
    for (role, member) in [("listbox", "option"), ("tree", "treeitem")] {
        let plan = contract::compile(&format!(r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="{role}" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i == 400 || i == 401 ? "Zoom" : i.toString()) height=40 role="{member}" disabled=(i == 499 || i == 400) press=pick(i)
"#)).unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let members = |scene: &Snapshot| {
            scene
                .reading_order()
                .into_iter()
                .filter(|&n| matches!(scene.role(n), Some(Role::Option | Role::Treeitem)))
                .collect::<Vec<_>>()
        };
        let mut focused = members(&scene)[0];
        for (key, expected) in [
            ("PageDown", "2"),
            ("PageUp", "0"),
            ("End", "498"),
            ("Home", "0"),
            ("type z", "Zoom"),
            ("End", "498"),
            ("type Z", "Zoom"),
        ] {
            let target = Target::new(
                scene.header.revision,
                focused,
                scene.item(focused).unwrap().node.generation,
            );
            assert_eq!(
                engine.post(Event::Native {
                    target,
                    kind: NativeEvent::ControlChange,
                    request: 0,
                    value: format!("choice {key}"),
                }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
            let commands = if let Some(revision) = engine.take_revision().unwrap() {
                scene.apply(&revision).unwrap();
                let shown = receipt(scene.header);
                assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
                engine.take_acknowledged_host_commands(shown)
            } else {
                // A page key can land on a row that is already in view.
                engine.take_host_commands()
            };
            let [HostCommand::Reveal(id, _), HostCommand::ChoiceFocus(next)] = commands.as_slice()
            else {
                panic!("{role} {key}: {commands:?}")
            };
            assert_eq!(id, next);
            focused = *next;
            assert_eq!(
                scene.name(focused).as_deref(),
                Some(expected),
                "{role} {key}"
            );
            assert!(members(&scene).len() < 100);
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn prefix_search_is_bounded_and_reads_only_the_row_name() {
    let plan = contract::compile(
        r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(5000) key=i:
        row role="option" height=40 aria-label=(i == 4097 ? "Far" : i == 4096 ? "Near" : "") press=pick(i):
          text "Title"
          text i.toString()
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let focused = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    let mut find = |text| engine.seek_choice(focused, text, true, exact_scene::choices::starts);
    // The title would need both text children. Far needs one more row than the limit.
    assert_eq!(find("t"), None);
    assert_eq!(find("f"), None);
    let next = find("n").unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(scene.name(next).as_deref(), Some("Near"));
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn window_keys_observe_the_destination_bindings() {
    let plan = contract::compile(r#"component App:
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i > 495 ? "Zebra" : i.toString()) height=40 role=(i == 499 ? "separator" : "option") inert=(i == 498) aria-disabled=(i == 497) disabled=(i == 496)
"#).unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let first = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    assert_eq!(
        engine.seek_choice(first, "z", true, exact_scene::choices::starts),
        None
    );
    let next = engine
        .seek_choice(first, "End", false, exact_scene::choices::starts)
        .unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(scene.name(next).as_deref(), Some("495"));
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn virtual_pages_stop_at_the_ends() {
    for count in [0, 1, 3] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    list virtualized=true role="listbox" height=20 estimated-item-height=40:
      for i in range({count}) key=i:
        button (i == 0 ? "Zebra" : i.toString()) height=40 role="option" disabled=(i > 0)
"#
        ))
        .unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let first = scene
            .reading_order()
            .into_iter()
            .find(|&n| scene.role(n) == Some(exact_scene::Role::Option));
        assert_eq!(first.is_some(), count != 0);
        for key in ["PageDown", "PageUp", "ze"] {
            assert_eq!(
                engine.seek_choice(
                    first.unwrap_or(0),
                    key,
                    key == "ze",
                    exact_scene::choices::starts
                ),
                None
            );
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn listener_after_list_seek() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action hear(k: string, event: KeyboardEvent):
    log = k + event.target
  view:
    column:
      column keydown=hear:
        text log
        list virtualized=true role="listbox" height=120 estimated-item-height=40:
          for i in range(500) key=i:
            button i.toString() height=40 role="option" id=`item-${i}`
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let first = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    let next = engine
        .seek_choice(first, "End", false, exact_scene::choices::starts)
        .unwrap();
    let generation = engine.node_generation(next).unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(engine.node_generation(next), Some(generation));
    for target in [first, next] {
        let heard =
            engine.dispatch_display_key(Some(target), None, "End", Some(([false; 4], false)), 0);
        assert_eq!(scene.item(target).is_some(), target == next);
        assert_eq!(heard, Ok(target == next));
    }
    present(&mut engine, &mut scene);
    text_row(&scene, "Enditem-499");
}
