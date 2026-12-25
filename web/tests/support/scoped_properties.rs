#[path = "core_engine.rs"]
mod core_engine;
use super::*;
use core_engine::{TestEvent, TestRunner};

const TREE: &str = r##"component App
  state active = true
  action toggle
    active = !active
  view
    column --size="14px" --ink="#446688"
      column --size=(active ? some("22px") : none)
        Frame()
          box width="var(--size)" height=4 background-color="var(--ink)" testId="slot"
        box width="var(--size)" height=4 background-color="var(--ink)" testId="one"
        box width="var(--size)" height=4 background-color="var(--ink)" testId="two"
      for x in [16,24] key=x.toString()
        column --local=x
          for x in [80] key=x.toString()
            box width="calc(var(--local) * 1px + 2px)" height=4 background-color="var(--ink)" testId="row"
      box width="var(--local, 10px)" height=4 background-color="var(--ink)" testId="end"
      box --size=(active ? "20px" : "") width="var(--size)" height=4 background-color="var(--ink)" testId="empty"
      box --size=(active ? some("") : none) width="var(--size)" height=4 background-color="var(--ink)" testId="optional"
      button "Toggle" press=toggle testId="toggle"
component Frame
  slot
  view
    column --ink="#ff8800"
      children
"##;

fn frames(source: &str) -> Vec<Vec<serde_json::Value>> {
    let plan = contract::compile(source).unwrap();
    let mut runner = TestRunner::boot(plan, (), Default::default(), "/").unwrap();
    let mut frames = vec![];
    for _ in 0..2 {
        let tree = runner.kernel();
        let layout = runner.layout_frames(tree.roots()[0], 390., 844.).unwrap();
        let mut rows = vec![];
        for id in ["slot", "one", "two", "row", "end", "empty", "optional"] {
            for key in tree.find_by_test_id(id) {
                let b = layout[&key];
                let fill = tree
                    .node_by_key(key)
                    .unwrap()
                    .style
                    .background_color
                    .unwrap()
                    .resolve(false);
                rows.push(serde_json::json!([
                    b.x,
                    b.y,
                    b.width,
                    b.height,
                    fill.r(),
                    fill.g(),
                    fill.b()
                ]));
            }
        }
        frames.push(rows);
        let button = tree
            .node_by_key(tree.find_by_test_id("toggle")[0])
            .unwrap()
            .id;
        runner.dispatch(button, TestEvent::Press).unwrap();
    }
    frames
}

#[test]
fn scoped_reads_distinguish_outermost_and_rebound_names() {
    let actual = frames(TREE);
    assert_eq!(actual[0][7][2], 14.0);
    assert_eq!(actual[1][6][2], 14.0);
    assert_ne!(actual, frames(&TREE.replace("var(--size)", "14px")));
    assert_ne!(
        actual,
        frames(&TREE.replace(
            "\"calc(var(--local) * 1px + 2px)\"",
            "`calc(${x} * 1px + 2px)`"
        ))
    );
}

fn boot(source: &str) -> TestRunner {
    let plan = contract::compile(source).unwrap();
    TestRunner::boot(plan, (), Default::default(), "/").unwrap_or_else(|e| panic!("{e}"))
}

fn widths(runner: &mut TestRunner) -> Vec<f32> {
    let tree = runner.kernel();
    let layout = runner.layout_frames(tree.roots()[0], 390., 844.).unwrap();
    let rows = tree.find_by_test_id("row");
    rows.iter().map(|key| layout[key].width).collect()
}

fn press(runner: &mut TestRunner, at: usize) {
    let tree = runner.kernel();
    let key = tree.find_by_test_id("toggle")[at];
    let button = tree.node_by_key(key).unwrap().id;
    runner.dispatch(button, TestEvent::Press).unwrap();
}

const CROPPERS: &str = r##"component App
  state hint = "var(--ink)"
  view
    column --ink="#334455"
      Cropper()
      Cropper()
      Badge()
      text hint testId="hint"
component Badge(tint: string = "var(--ink)"):
  view:
    box --badge=tint testId="badge"
component Cropper
  state dragging = true
  derive line = dragging ? 3 : 1
  action toggle
    dragging = !dragging
  view
    column --image-cropper-dragging=`${dragging ? 3 : 1}px` --line=`${line}px`
      box width="var(--image-cropper-dragging)" height=4 background-color="red" testId="row"
      box width="var(--line)" height=4 background-color="red" testId="row"
      button "Toggle" press=toggle testId="toggle"
"##;

#[test]
fn scoped_reads_of_child_state_start_and_change_with_each_instance() {
    let mut runner = boot(CROPPERS);
    assert_eq!(widths(&mut runner), [3., 3., 3., 3.]);
    press(&mut runner, 1);
    assert_eq!(widths(&mut runner), [3., 3., 1., 1.]);
}

#[test]
fn scoped_reads_pass_through_shared_components() {
    let uses = "      Leaf(w=w)\n".repeat(12);
    let source = format!(
        r#"component App
  view
    column --a="10px"
      Wrap(w="var(--a)")
component Wrap(w: string)
  view
    column
{uses}component Leaf(w: string)
  view
    column
      text "one"
      box width=w height=4 testId="row"
      text "two"
"#
    );
    let optional = source
        .replace("w: string", "w: string?")
        .replace("w=\"var(--a)\"", "w=some(\"var(--a)\")")
        .replace(
            "width=w",
            "width=(match w { case some(x) => x, case none => \"3px\" })",
        );
    let fallback = source.replace("Wrap(w=\"var(--a)\")", "Wrap()").replace(
        "Wrap(w: string)\n  view\n    column\n",
        "Wrap(w: string = \"var(--a)\"):\n  view:\n    column:\n",
    );
    for source in [source, optional, fallback] {
        assert_eq!(widths(&mut boot(&source)), [10.; 12], "{source}");
    }
}

#[test]
fn scoped_optional_numbers_clear_a_composite_row() {
    let source = r#"component App
  state active = true
  state outer = true
  action toggle
    active = !active
  view
    column --size=(outer ? "12px" : "")
      box --n=(active ? some(10) : none) width="calc(var(--n) * 1px)" height=4 testId="row"
      box --size=(active ? some(5) : none) width="var(--size)" height=4 testId="row"
      button "Toggle" press=toggle testId="toggle"
"#;
    let mut runner = boot(source);
    let before = widths(&mut runner);
    press(&mut runner, 0);
    let after = widths(&mut runner);
    assert_eq!((before, after), (vec![10., 5.], vec![390., 12.]));
}

pub(super) fn publish(root: &Path) {
    index(&prepare(
        &root.join("scoped"),
        &data_manifest(&[], false),
        TREE,
        true,
    ));
    index(&prepare(
        &root.join("scoped-child"),
        &data_manifest(&[], false),
        CROPPERS,
        true,
    ));
    std::fs::write(
        root.join("engine.json"),
        serde_json::to_vec(&frames(TREE)).unwrap(),
    )
    .unwrap();
}
