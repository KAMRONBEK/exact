//! A call inside the copy of its caller shares the body of its component when its own place does.

use super::bare_actions::shares_alike;

/// Two `Tile` calls read their place, so that they are copies. The `Core` in each can share.
const TILES: &str = r#"component App:
  state n = 0
  action hit:
    n = n + 1
  view:
    column:
      Tile(name="a", go=hit)
      Tile(name="b", go=hit)
      row a11y-merge=true:
        Tile(name="c", go=hit)
        Tile(name="d", go=hit)
      text `${n}`
component Tile(name: string, go: action):
  view:
    column:
      Core(name=name, go=go):
        text `tile ${name}`
component Core(name: string, go: action):
  slot
  state taps = 0
  action tap:
    taps = taps + 1
    go()
  view:
    row:
      button press=tap testId=name appearance="none":
        text `${name}${taps}`
      children
"#;
const STEPS: &str = r#"test "each tile":
  tap "a"
  tap "b"
  tap "b"
"#;

#[test]
fn a_call_forwards_the_children_of_a_copied_caller() {
    // Two roots keep `Wrap` inline. Each copy gives its children to one shared `Core`.
    let source = r#"component App:
  state n = 1
  action hit:
    n = n + 1
  view:
    column:
      Wrap(label="a", go=hit):
        text "A"
      Wrap(label="b", go=hit):
        text `B${n}`
        text "more"
      for id in ["d", "e"] key=id:
        Wrap(label=id, go=hit):
          text `${id}${n}`
COUNT
      text `${n}`
component Wrap(label: string, go: action):
  slot
  view:
    text label
    Core(label=label, go=go):
      children
component Core(label: string, go: action):
  slot
  state taps = 0
  action tap:
    taps = taps + 1
    go()
  view:
    column:
      button press=tap appearance="none" testId=label:
        text `${label}${taps}`
      children
component Count:
  state k = 0
  action up:
    k = k + 1
  view:
    button press=up appearance="none" testId="count":
      text `k${k}`
test "each":
  tap "a"
  tap "b"
  tap "e"
"#;
    let plain = source.replace("COUNT\n", "");
    shares_alike("forwarded", &plain, &[("Core", 3)]);
    // The state of an inlined child belongs to the place that draws it, so this call is a copy.
    let count = "      Wrap(label=\"c\", go=hit):\n        Count()\n";
    let stateful = source.replace("COUNT\n", count) + "  tap \"count\"\n  tap \"c\"\n";
    shares_alike("with state", &stateful, &[("Core", 3)]);
}

/// A header counts the status in `Tile` as one of its items, so that the two calls there are copies.
/// Nothing in the header keeps the `Core` in them inline.
#[test]
fn a_call_in_a_copied_caller_is_examined_at_its_own_place() {
    let status = TILES.replace("row a11y-merge=true", "header").replace(
        "    column:\n      Core",
        "    column:\n      text name role=\"status\"\n      Core",
    );
    shares_alike(
        "status",
        &format!("{status}{STEPS}"),
        &[("Core", 3), ("Tile", 2)],
    );
    // Here the place around `Tile` is also the one around its `Core`, whose button the merged
    // label cannot read.
    shares_alike(
        "merged",
        &format!("{TILES}{STEPS}"),
        &[("Core", 1), ("Tile", 2)],
    );
}

/// One line of the source stands in two kinds of place. The body of the more frequent one serves
/// its calls, and the others are copies.
#[test]
fn the_more_frequent_place_of_a_line_keeps_its_body() {
    let source = r#"component App:
  state n = 0
  view:
    column:
      Pair(name="a")
      Pair(name="b")
      Pair(name="c")
      row a11y-merge=true:
        Pair(name="d")
        Pair(name="e")
component Pair(name: string):
  view:
    text "-"
    Word(name=name)
component Word(name: string):
  view:
    row:
      text name
      text "!"
"#;
    shares_alike("words", source, &[("Word", 3)]);
}

/// A copied line does not take the body from the call that the shared caller holds.
#[test]
fn the_call_in_a_shared_body_keeps_its_place() {
    let source = r#"component App:
  view:
    column:
      Wrap(name="a")
      Wrap(name="b")
      row a11y-merge=true:
        Wrap(name="c")
        Wrap(name="d")
        Wrap(name="e")
      column id="menu" popover="manual":
        Wrap(name="f")
component Wrap(name: string):
  view:
    Word(name=name)
component Word(name: string):
  view:
    row:
      text name
      text "!"
"#;
    shares_alike("words", source, &[("Word", 1), ("Wrap", 2)]);
}
