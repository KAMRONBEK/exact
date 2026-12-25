use super::*;
use exact_scene::{ChromeItem, Covered, Target};

#[test]
fn bottom_search_keeps_its_place_among_the_actions() {
    let source = r#"
routes nav:
  home "/"
component App:
  state query = ""
  action search(v: string):
    query = v
  action act:
    query = ""
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Library"
          text "Results"
          row role="toolbar" toolbarPlacement="bottom" testId="tools":
            button "Filter" press=act testId="filter"
            input type="search" value=query input=search aria-label="Find" testId="find"
            button "Add" press=act testId="add"
"#;
    let second = "            input type=\"search\" aria-label=\"Other\"\n";
    for (tag, source, projected) in [
        ("one field", source.to_owned(), true),
        ("two fields", format!("{source}{second}"), false),
        (
            "field in the header too",
            source.replace("h2 \"Library\"\n", &format!("h2 \"Library\"\n{second}")),
            false,
        ),
        (
            "no navigation bar",
            source.replace(
                "column navigationKey",
                "column navigationBar=\"none\" navigationKey",
            ),
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        let mut h = Host::new(&plan);
        h.engine.open("/").unwrap();
        h.apply(&Op::Present);
        let tools = h.node("tools");
        let rows: Vec<_> = ["filter", "find", "add"]
            .map(|id| h.node(id))
            .into_iter()
            .filter_map(|id| h.scene.row::<ChromeItem>(id))
            .map(|(row, _)| (row.header, row.ordinal, row.flags))
            .collect();
        let expected = [(tools, 0, 64), (tools, 1, 64), (tools, 2, 64)];
        assert_eq!(rows, if projected { &expected[..] } else { &[] }, "{tag}");
        assert_eq!(h.scene.row::<Covered>(tools).is_some(), projected, "{tag}");
        let id = h.node("find");
        let generation = h.scene.item(id).unwrap().node.generation;
        let target = Target::new(h.scene.header.revision, id, generation);
        assert!(h.scene.accepts_target(&target), "{tag}");
    }
}
