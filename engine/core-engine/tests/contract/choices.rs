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
