use super::tests::{component_page, extract_scripts};
use crate::build_unmeasured;
use std::path::Path;

#[test]
fn reused_component_preserves_conditional_length_units() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"name":"Quotes","app":{"id":"com.example.quotes","name":"Quotes"}}"#,
    )
    .unwrap();
    let source = r#"component App:
  state points = 12
  action enlarge:
    points = 20
  view:
    column:
      button "Enlarge" press=enlarge font-size="1.25rem"
      Quote(points=points)
      Quote(points=16)

component Quote(points: number):
  view:
    column:
      text "Headline" font-size=(points >= 16 ? "1.125rem" : "0.625rem")
      text "Spacing" letter-spacing=(points >= 16 ? "2px" : "0.1em")
      text "Gap" row-gap=(points >= 16 ? "1em" : "0.5rem")
      text "Left padding" padding-left=(points >= 16 ? "2rem" : "1rem")
      text "Three arms" font-size=(points >= 20 ? "1.25rem" : points >= 16 ? "0.9375rem" : "0.8125rem")
      text "Nested first arm" font-size=(points < 20 ? (points < 16 ? "0.8125rem" : "0.9375rem") : "1.25rem")
      text "Signed spacing" letter-spacing=(points >= 16 ? "-0.1em" : "-0.05em")
      text "Zero arm" letter-spacing=(points >= 16 ? "0" : "0.125rem")
      text "Zero last" letter-spacing=(points < 16 ? "0.125rem" : "0")
      text "Viewport height" font-size=(points >= 16 ? "3vh" : "2vh")
      text "Viewport units" font-size=(points >= 16 ? "2vw" : "1vw")
      text "Percentage padding" padding-left=(points>=16 ? "50%" : "10px")
      text "Character width" padding-left=(points >= 16 ? "2ch" : "1ch")
      text "Calculated size" font-size=(points >= 16 ? "calc(1rem + 4px)" : "calc(1rem - 4px)")
      text "Pixel sizes" font-size=(points >= 16 ? "14px" : "12px")
      text "Numeric" font-size=points
      text "Unitless" font-size=(points >= 16 ? "0" : "-0")
      text "Template" width=`${points}px`
      text "Percentage" width=`${points}%`
      text "Padding" padding-left=`${points}%`
"#;
    let publish = |source: &str, out: &Path| {
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        build_unmeasured(&crate::tests::options(app.path(), out))
    };
    let out = app.path().join("dist");
    let result = publish(source, &out);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains(r#"<button data-k="n1" type="button" style="font-size:1.25rem;">"#));
    let js = extract_scripts(&html);
    assert!(js.contains("function _c0("), "component factory");
    let style = |label: &str| {
        let before_text = js.split_once(&format!(r#"}},text:"{label}""#)).unwrap().0;
        before_text.rsplit_once("attrs:{style:").unwrap().1
    };
    let cases = [
        (
            "Headline",
            [
                "font-size:0.625rem;",
                "font-size:1.125rem;",
                "font-size:1.125rem;",
            ],
        ),
        (
            "Spacing",
            [
                "letter-spacing:0.1em;",
                "letter-spacing:2px;",
                "letter-spacing:2px;",
            ],
        ),
        ("Gap", ["row-gap:0.5rem;", "row-gap:1em;", "row-gap:1em;"]),
        (
            "Left padding",
            [
                "padding-left:1rem;",
                "padding-left:2rem;",
                "padding-left:2rem;",
            ],
        ),
        (
            "Three arms",
            [
                "font-size:0.8125rem;",
                "font-size:0.9375rem;",
                "font-size:1.25rem;",
            ],
        ),
        (
            "Nested first arm",
            [
                "font-size:0.8125rem;",
                "font-size:0.9375rem;",
                "font-size:1.25rem;",
            ],
        ),
        (
            "Signed spacing",
            [
                "letter-spacing:-0.05em;",
                "letter-spacing:-0.1em;",
                "letter-spacing:-0.1em;",
            ],
        ),
        (
            "Zero arm",
            [
                "letter-spacing:0.125rem;",
                "letter-spacing:0px;",
                "letter-spacing:0px;",
            ],
        ),
        (
            "Zero last",
            [
                "letter-spacing:0.125rem;",
                "letter-spacing:0px;",
                "letter-spacing:0px;",
            ],
        ),
        (
            "Viewport height",
            ["font-size:2vh;", "font-size:3vh;", "font-size:3vh;"],
        ),
        (
            "Viewport units",
            ["font-size:1vw;", "font-size:2vw;", "font-size:2vw;"],
        ),
        (
            "Percentage padding",
            [
                "padding-left:10px;",
                "padding-left:50%;",
                "padding-left:50%;",
            ],
        ),
        (
            "Character width",
            [
                "padding-left:8px;",
                "padding-left:16px;",
                "padding-left:16px;",
            ],
        ),
        (
            "Calculated size",
            [
                "font-size:calc(-4px + 1rem);",
                "font-size:calc(4px + 1rem);",
                "font-size:calc(4px + 1rem);",
            ],
        ),
        (
            "Pixel sizes",
            ["font-size:12px;", "font-size:14px;", "font-size:14px;"],
        ),
    ];
    let styles = cases.map(|(label, _)| format!("($p) => {}", style(label)));
    let output = crate::tests::run_js(&format!(
            "const styles = [{}]; console.log(JSON.stringify(styles.map(style => [12, 16, 20].map(points => style([points])))));",
            styles.join(","),
        ));
    let actual: Vec<[String; 3]> = serde_json::from_slice(&output).unwrap();
    assert_eq!(actual.len(), cases.len());
    for ((label, expected), actual) in cases.into_iter().zip(actual) {
        assert_eq!(actual, expected, "{label} at 12, 16 and 20 points");
    }
    assert_eq!(
        style("Numeric"),
        "('font-size:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid font-size');return v})($p[0])+'px;')"
    );
    assert_eq!(style("Unitless"), r#"(($p[0]>=16),"font-size:0px;")"#);
    assert_eq!(style("Template"), "('width:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid width');return v})($p[0])+'px;')");
    assert_eq!(style("Percentage"), "('width:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid width');return v})($p[0])+'%;')");
    assert_eq!(
        style("Padding"),
        "('padding-left:'+((v)=>{if(!Number.isFinite(v)||v<0)throw Error('Invalid padding-left');return v})($p[0])+'%;')"
    );

    let invalid = source.replace(
        r#"points >= 16 ? "1.125rem""#,
        "points >= 99 ? invalidLength()",
    ) + "\nfn invalidLength() -> string = \"1rem; color:red\"\n";
    let result = publish(&invalid, &app.path().join("invalid"));
    assert_ne!(result.exit_code, 0);
    assert!(
        result.findings.iter().any(|finding| {
            finding.id == "web.static-required" && finding.message.contains("style: FontSize")
        }),
        "{:?}",
        result.findings
    );
}

#[test]
fn a_derive_in_a_slot_fill_reads_the_callers_match_value() {
    let source = r#"type Item = { id: number, title: string }

component App:
  state feed = [Item(id=1, title="First"), Item(id=2, title="Second")]
  state pick = 1
  action switchItem:
    pick = 3 - pick
  view:
    main:
      button "Switch" press=switchItem
      Frame(testId="one"):
        text("One")
      match feed.find(i => i.id == pick):
        some(c):
          Frame(testId="two"):
            if c.title != "":
              Words(words=c.title)
        none:
          text("None")

component Frame(testId: string):
  slot
  view:
    column(testId=testId):
      children

component Words(words: string):
  view:
    text(words)
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    assert!(js.contains("function _c0("), "Frame must be shared");
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['Switch', 'One', 'First']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['Switch', 'One', 'Second']);
"#,
    );
}

/// Children shown in a list row belong to that row: their nodes move with it, a component among
/// them keeps its own state, and they still read the state of the component that wrote them.
#[test]
fn children_shown_in_rows_keep_their_row() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  view:
    column:
      Card(name="A")
      Card(name="B")

component Card(name: string):
  state items = ["1", "2", "3"]
  state count = 0
  action flip:
    items = items.length == 3 ? ["3", "1"] : ["1", "2", "3"]
  action add:
    count = count + 1
  view:
    column:
      button "flip" press=flip
      button "add" press=add
      Outer(rows=items):
        Tally()
        for part in ["p", "q"] key=part:
          text `${name}${count}${part}`
      Outer(rows=["x"]):
        Tally()

component Outer(rows: string[]):
  slot
  view:
    column:
      Rows(rows=rows):
        children
      Rows(rows=["y"]):
        text "-"

component Rows(rows: string[]):
  slot
  view:
    column:
      for row in rows key=row:
        if row != "":
          text row
          children

component Tally:
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button `${taps}` press=tap
"#;
    // An element around the children keeps the fields apart, but not the state of a component.
    let wrapped = source.replace(
        "          text row\n          children",
        "          column:\n            text row\n            children",
    );
    assert_ne!(source, wrapped);
    for source in [source, &wrapped] {
        let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
        assert!(js.contains("...($s?$s("), "Rows must be shared");
        run(
            &js,
            r#"
const assert = require('node:assert/strict');
const read = () => walk(root).join(' ');
const unique = node => {
  const keys = node.children.map(child => child.dataset.k).filter(Boolean);
  assert.equal(new Set(keys).size, keys.length, keys.join('\n'));
  node.children.forEach(unique);
};
const rest = 'y - x 0 y -';
const other = `flip add 1 0 B0p B0q 2 0 B0p B0q 3 0 B0p B0q ${rest}`;
assert.equal(read(), `flip add 1 0 A0p A0q 2 0 A0p A0q 3 0 A0p A0q ${rest} ${other}`);
unique(root);
const tally = buttons(root).slice(2, 5);
tally[2].onclick(ev());
buttons(root)[1].onclick(ev());
assert.equal(read(), `flip add 1 0 A1p A1q 2 0 A1p A1q 3 1 A1p A1q ${rest} ${other}`);
buttons(root)[0].onclick(ev());
assert.equal(read(), `flip add 3 1 A1p A1q 1 0 A1p A1q ${rest} ${other}`);
assert.ok(buttons(root)[2] === tally[2] && buttons(root)[3] === tally[0]);
unique(root);
"#,
        );
    }
}

/// Code in a list row of a component reads and writes the one state of that component.
#[test]
fn rows_share_the_state_of_their_component() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  view:
    column:
      Card()
      Card()

component Card:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      for row in ["1", "2"] key=`["u",${row}]`:
        button `${row}:${count}` press=add
      text `${count}`
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    assert!(js.contains("function _c0("), "Card must be shared");
    run(
        &js,
        r#"
const assert = require('node:assert/strict');
buttons(root)[1].onclick(ev());
assert.deepEqual(walk(root), ['1:1', '2:1', '1', '1:0', '2:0', '0']);
"#,
    );
}

/// An action that a component runs for its caller acts on the event of the component's
/// handler: bound to it or called by a local action, also through a second component.
#[test]
fn a_callers_action_cancels_the_event_in_a_component() {
    use super::component_dom::{extract_scripts, run};
    let source = r#"component App:
  state log = ""
  action cancel(name: string, by: number):
    log = `${log}${name}${by} `
    preventDefault()
    stopPropagation()
  action late:
    preventDefault()
  task once mount:
    after(100, late)
  view:
    column:
      text log
      Step(name="a", step=cancel("a"))
      Step(name="b", step=cancel("b"))

component Step:
  props:
    name: string
    step: action(number)
  action double(by: number):
    step(by * 2)
  view:
    column:
      Inner(name=name, run=step)
      Inner(name=name, run=double)

component Inner:
  props:
    name: string
    run: action(number)
  state taps = 0
  action tap:
    taps = taps + 1
    run(5)
  task once mount:
    after(50, tap)
  view:
    row:
      button appearance="none" press=run(3):
        text name
      button appearance="none" press=tap:
        text name
"#;
    let js = extract_scripts(&super::tests::component_page(CALLS, source));
    assert_eq!(js.matches("function _c").count(), 2);
    run(
        &js,
        r#"
const event = (calls) => ({ preventDefault: () => calls.push('prevent'), stopPropagation: () => calls.push('stop') });
for (const at of [4, 5, 6, 7]) {
  const calls = [];
  buttons(root)[at].onclick(event(calls));
  // A press never bubbles; the action adds its own two calls.
  if (calls.join() !== 'stop,prevent,stop') throw Error(`button ${at}: ${calls}`);
}
const log = () => walk(root)[0];
if (log() !== 'b3 b5 b6 b10 ') throw Error(log());
// A timer runs the same actions without an event.
advance(100);
if (log() !== 'b3 b5 b6 b10 a5 a10 b5 b10 ') throw Error(log());
"#,
    );
}

/// A shared component lets the keys through that its caller's action does not stop, as one
/// that is written in place does. Another use of it, whose action acts on no key, stops them.
#[test]
fn a_component_lets_the_keys_through_that_its_caller_does_not_stop() {
    let page = |uses: &str| {
        let source = format!(
            r#"component App:
  state last = ""
  action only(name: string):
    last = name
    if name == "Enter":
      stopPropagation()
  action note(name: string):
    last = name
  view:
    column:
      text last
{uses}
component Box:
  props:
    act: action(string)
  view:
    column tabindex=0 keydown=act:
      text "box"
"#
        );
        super::tests::component_page(CALLS, &source)
    };
    let [only, note] = ["only", "note"].map(|name| format!("      Box(act={name})\n"));
    for (uses, shared) in [(only.clone(), false), (only.repeat(2), true)] {
        let html = page(&uses);
        assert_eq!(html.contains("function _c0("), shared);
        let (before, _) = html.split_once(r#",event:["keydown""#).unwrap();
        let (_, handler) = before.rsplit_once("press:e=>{").unwrap();
        assert!(handler.starts_with("turn("), "{handler}");
        assert!(!html.contains("e?.stopPropagation();"));
    }
    let mixed = page(&(only + &note));
    assert_eq!(mixed.matches("(p0,e)=>{e?.stopPropagation();").count(), 1);
}

/// A press goes on to the elements around a shared component from every use of it.
#[test]
fn a_component_passes_a_press_on_when_another_caller_acts_on_it() {
    let page = |event: &str| {
        let source = format!(
            r#"component App:
  state last = ""
  action only(name: string):
    last = name
    preventDefault()
  action note(name: string):
    last = name
  view:
    column:
      text last
      Box(act=only)
      Box(act=note)
component Box:
  props:
    act: action(string)
  view:
    column {event}=act("box"):
      text "box"
"#
        );
        super::tests::component_page(CALLS, &source)
    };
    let passes = "(p0,e)=>{/r(down|up)$/.test(e?.type)||e?.stopPropagation();";
    for (event, expected) in [("pointerdown", 1), ("pointerup", 1), ("contextmenu", 0)] {
        let html = page(event);
        assert_eq!(html.matches(passes).count(), expected, "{event}");
        assert_eq!(
            html.matches("(p0,e)=>{e?.stopPropagation();").count(),
            1 - expected,
            "{event}"
        );
    }
}

/// Neither a shared component nor one written in place takes an event that the commands
/// cannot act on, also when an input runs as a press. A focus event ignores the command.
#[test]
fn a_component_refuses_events_that_cannot_be_acted_on() {
    let page = |uses: usize, development: bool, field: &str| {
        let uses = "        Field(act=cancel)\n".repeat(uses);
        let source = format!(
            r#"routes nav:
  tab home "/"
  tab other "/other"
component App:
  state text = ""
  action cancel(name: string):
    text = name
    preventDefault()
  view:
    column navigationKey=top(nav).id:
      if top(nav).name == "home":
{uses}        text text
component Field:
  props:
    act: action(string)
  view:
    {field}
"#
        );
        crate::tests::build_app(CALLS, &source, development).1
    };
    let focus = "column tabindex=0 focus=act(\"box\"):\n      text \"box\"";
    let input = "input type=\"text\" aria-label=\"Name\" input=act";
    assert_eq!(page(1, false, focus).exit_code, 0);
    for (uses, development) in [(1, false), (2, false), (2, true)] {
        let result = page(uses, development, input);
        let messages: Vec<_> = result.findings.iter().map(|f| f.message.as_str()).collect();
        let refused = messages.iter().any(|m| m.contains("preventDefault needs"));
        assert!(refused, "{uses} {development}: {messages:?}");
    }
}

const CALLS: &str =
    r#"{"name":"calls","id":"com.example.calls","app":{"id":"com.example.calls","name":"calls"}}"#;

#[test]
fn seeded_release_badges_share_literals_but_keep_their_own_state() {
    let calls = "      Badge(title=\"Open the path list\", paths=[\"M0 0L1 1\", \"M2 2L3 3\"])\n"
        .repeat(12);
    let source = format!(
        r#"component App:
  state status = ""
  action ready:
    status = "function turn(body"
  task load mount:
    after(10, ready)
  view:
    column:
      text status
{calls}      for n in [1, 2] key=n:
        Editor(seed=n)

component Editor(seed: number):
  state value = seed
  action add:
    value = value + 1
  view:
    button `${{value}}` press=add

component Badge(title: string, paths: string[]):
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button title press=toggle
      if open:
        for path in paths key=path:
          text path
"#
    );
    let js = extract_scripts(&crate::expr_tests::build(&source).unwrap());
    assert_eq!(js.matches("..._c0(").count(), 12);
    assert!(!js.contains("regionCache") && !js.contains("deriveCache"));
    assert_eq!(js.matches("M0 0L1 1").count(), 1);
    assert_eq!(js.matches("Open the path list").count(), 1);
    assert!(!js.contains("){return []}"));
    let js = js.replacen(
        "function routeLocal(",
        "globalThis.probe={turn,routeLocal};function routeLocal(",
        1,
    );
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
const {turn,routeLocal} = probe;
const k='[[0,"1:0"],["u",4],[1,"row:1"]]';
let reads=0;
const parse=JSON.parse;
JSON.parse=(text,...args)=>{if(text===k)reads++;return parse(text,...args)};
const read=()=>{
  assert.equal(routeLocal(0,k),routeLocal(0,'[[0,"1:0"]]'));
  assert.equal(routeLocal(1,k),routeLocal(1,'[[0,"1:0"],["u",4]]'));
};
assert.equal(turn(()=>{
  read();
  assert.equal(turn(()=>{read();read();throw Error("refuse")}),"CommitRefused");
  read();
}),"Accepted");
assert.equal(reads,2);
assert.equal(turn(()=>{read();throw Error("refuse")}),"CommitRefused");
assert.equal(turn(read),"Accepted");
assert.equal(reads,4);
JSON.parse=parse;
buttons(root)[4].onclick(ev());
const expected = Array(12).fill("Open the path list");
expected.splice(5,0,"M0 0L1 1","M2 2L3 3");
expected.push("1","2");
assert.deepEqual(walk(root),expected);
advance(10);
assert.deepEqual(walk(root),["function turn(body",...expected]);
"#,
    );
}

#[test]
fn literal_arguments_do_not_capture_route_frames() {
    let source = r#"routes nav:
  tab home "/"
  tab away "/away"
  notfound
component App:
  state n = 0
  action add:
    n = n + 1
  view:
    main navigationKey=`${top(nav).id}`:
      button `${n}` press=add
      view:
        Badge(label="items indices", count=n)
        Badge(label="Second", count=n)
      for name, i in ["one", "two"] key=name:
        text `${name} ${i}`
component Badge(label: string, count: number):
  view:
    text `${label} ${count}`
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    let row = js
        .split("function ")
        .find(|f| f.contains("items indices"))
        .unwrap();
    let (_, body) = row.split_once("){").unwrap();
    assert!(
        !body.contains("env.at(") && !body.replace("items indices", "").contains("items"),
        "{row}"
    );
}

#[test]
fn a_loop_in_a_slot_keeps_the_callers_row_key() {
    let source = r#"component App:
  state names = ["A", "B"]
  view:
    column:
      Frame(label="Start"):
        Tally(label="Start")
      for name in names key=name:
        Frame(label=name):
          for n in [1, 2] key=n:
            Tally(label=name)

component Frame(label: string):
  slot
  view:
    column:
      text label
      children

component Tally(label: string):
  state taps = 0
  action add:
    taps = taps + 1
  view:
    button `${label} ${taps}` press=add
"#;
    let js = extract_scripts(&crate::expr_tests::build(source).unwrap());
    // The call outside every row and slot has a constant key. The other three share a definition.
    assert_eq!(js.matches("k.slice(0,-1)+',':'['").count(), 1);
    assert_eq!(js.matches("($uk(k,").count(), 3);
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
const counts = () => buttons(root).map(b => walk(b).join(''));
assert.deepEqual(counts(), ['Start 0', 'A 0', 'A 0', 'B 0', 'B 0']);
buttons(root)[3].onclick(ev());
assert.deepEqual(counts(), ['Start 0', 'A 0', 'A 0', 'B 1', 'B 0']);
"#,
    );
}

/// `Dot` twice under a button of `App`. `dot` is the rest of `Dot` after its prop `name`.
fn two_dots(first: &str, dot: &str) -> String {
    format!(
        r#"component App:
  state hue = "red"
  action change:
    hue = "green"
  view:
    column:
      button "App" press=change
      Dot(name={first})
      Dot(name="blue")

component Dot(name: string):
{dot}"#
    )
}

/// A state that nothing changes is a constant of its occurrence. Both occurrences show their own
/// value, the page has no script, and a live page accepts the same component.
#[test]
fn a_state_that_nothing_changes_needs_no_script_in_a_shared_component() {
    let manifest = r#"{"name":"Dots","app":{"id":"com.example.dots","name":"Dots"}}"#;
    for (dot, first, second) in [
        (
            r#"  state ink = "red"
  view:
    column width=9 background-color=ink
"#,
            "background-color:#ff0000",
            "background-color:#ff0000",
        ),
        (
            r#"  state ink = name
  view:
    column width=9 background-color=ink
"#,
            "background-color:#ff0000",
            "background-color:#0000ff",
        ),
        (
            r#"  state ink = name
  derive back = ink == "red" ? "blue" : "red"
  view:
    column width=9 background-color=back
"#,
            "background-color:#0000ff",
            "background-color:#ff0000",
        ),
        (
            r#"  state size = 40
  view:
    column width=size
"#,
            "width:40px",
            "width:40px",
        ),
        (
            r#"  state ink = name
  view:
    column:
      if ink == "red":
        text "warm"
      else:
        text "cold"
"#,
            ">warm<",
            ">cold<",
        ),
        (
            r#"  state inks = [name, "white"]
  view:
    column:
      for ink in inks key=ink:
        text ink
"#,
            ">red</div><div>white<",
            ">blue</div><div>white<",
        ),
        (
            r#"  state ink = name
  view:
    text ink aria-label=`a ${ink} dot`
"#,
            r#"aria-label="a red dot">red<"#,
            r#"aria-label="a blue dot">blue<"#,
        ),
    ] {
        let source = two_dots("\"red\"", dot).replace("      button \"App\" press=change\n", "");
        let page = component_page(manifest, &source);
        assert!(!page.contains("<script"), "{dot}{page}");
        let (_, rest) = page.split_once(first).expect(&page);
        assert!(rest.contains(second), "{dot}{page}");
        let (_dir, live) = crate::tests::build_app(manifest, &source, true);
        assert_eq!(live.exit_code, 0, "{dot}{live:?}");
    }
}

/// What a press or the caller can still change keeps its binding beside a state that stays.
#[test]
fn a_shared_component_keeps_the_bindings_that_can_change() {
    let source = two_dots(
        r#"hue == "red" ? "red" : "green""#,
        r#"  state start = name
  state own = 0
  action add:
    own = own + 1
  view:
    column:
      button `${start} ${name} ${own}` press=add
      if name == start:
        text "same"
      else:
        text "changed"
"#,
    );
    super::component_dom::run(
        &extract_scripts(&crate::expr_tests::build(&source).unwrap()),
        r#"
const assert = require('node:assert/strict');
assert.deepEqual(walk(root), ['App', 'red red 0', 'same', 'blue blue 0', 'same']);
buttons(root)[2].onclick(ev());
assert.deepEqual(walk(root), ['App', 'red red 0', 'same', 'blue blue 1', 'same']);
buttons(root)[0].onclick(ev());
assert.deepEqual(walk(root), ['App', 'red green 0', 'changed', 'blue blue 1', 'same']);
"#,
    );
}

/// A state that nothing writes still starts from the prop of the moment when its component mounts.
#[test]
fn a_shared_component_that_mounts_later_starts_from_the_prop_of_that_time() {
    let source = r#"component App:
  state hue = "red"
  state shown = 0
  action change:
    hue = "green"
  action show:
    shown = shown + 1
  view:
    column:
      button "Change" press=change
      button "Show" press=show
      Dot(name=hue)
      if shown > 0:
        Dot(name=hue)
      for n in range(shown) key=n:
        Dot(name=hue)

component Dot(name: string):
  state ink = name
  view:
    text ink aria-label=ink
"#;
    super::component_dom::run(
        &extract_scripts(&crate::expr_tests::build(source).unwrap()),
        r#"
const assert = require('node:assert/strict');
const inks = () => walk(root).slice(2);
assert.deepEqual(inks(), ['red']);
buttons(root)[0].onclick(ev());
buttons(root)[1].onclick(ev());
assert.deepEqual(inks(), ['red', 'green', 'green']);
"#,
    );
}

/// Give each call of `name` a declaration of its own, which no other call can share.
fn apart(source: &str, name: &str) -> String {
    let (page, declaration) = source.split_once(&format!("\ncomponent {name}")).unwrap();
    let call = format!("{name}(");
    let mut calls = page.split(&call);
    let mut out = calls.next().unwrap().to_owned();
    let mut declarations = String::new();
    for (i, call) in calls.enumerate() {
        out += &format!("{name}{i}({call}");
        declarations += &format!("\ncomponent {name}{i}{declaration}");
    }
    out + &declarations
}

/// Run `events` on a page whose calls share a declaration and on one where each has its own,
/// and compare the elements after each `show()`.
fn runs_alike(name: &str, source: &str, uses: usize, events: &str) {
    use super::component_dom::{extract_scripts, run};
    let pages = [source.to_owned(), apart(source, name)].map(|source| {
        let page = super::tests::component_page(CALLS, &source);
        let style = page.split_once("<style>").unwrap().1;
        let style = serde_json::to_string(style.split_once("</style>").unwrap().0).unwrap();
        (extract_scripts(&page), style)
    });
    assert_eq!(pages[0].0.matches("..._c0(").count(), uses, "{name}");
    assert!(!pages[1].0.contains("function _c"), "{name} is expanded");
    let [shown, expanded] = pages.map(|(script, style)| {
        // A literal style is in a class, and one that a call can change is on the element.
        let checks = format!(
            r#"
const rules = new Map([...{style}.matchAll(/\.(\w+)\{{([^}}]*)\}}/g)].map(rule => rule.slice(1)));
const look = n => (n.getAttribute('class') || '').split(' ').map(c => rules.get(c) || '')
  .concat(n.getAttribute('style') || '').join('').split(';').filter(Boolean).sort();
const tree = n => [n.localName, look(n), n.textContent,
  [...n.attributes].filter(([k]) => !/^(class|style|data-exact.*)$/.test(k)), n.children.map(tree)];
const show = () => console.log(JSON.stringify(root.children.map(tree)));
show();
{events}
"#
        );
        run(&script, &checks)
    });
    assert_eq!(shown, expanded, "{name}");
    assert!(shown.lines().count() > 1, "{shown}");
}

#[test]
fn a_shared_row_runs_the_bare_actions_of_its_call() {
    let source = r#"component App:
  state log = ""
  action pick(id):
    log = `${log}p${id} `
  action over(id, on):
    log = `${log}h${id}${on ? 1 : 0} `
  action zone(at: number, n):
    log = `${log}z${at}${n} `
  view:
    column:
      text log
      for id in ["a", "b"] key=id:
        Row(id=id, pick=pick, hover=over, zone=zone(7))
      Row(id="c", pick=pick, hover=over, zone=zone(8))
component Row(id: string, pick: action, hover: action, zone: action):
  view:
    row:
      button press=pick(id) hover=hover(id) appearance="none":
        text id
      for n in [1, 2] key=n:
        button press=zone(n) appearance="none":
          text `${n}`
"#;
    runs_alike(
        "Row",
        source,
        2,
        r#"
const all = buttons(root);
for (const at of [1, 5, 8]) { all[at].onclick(ev()); show(); }
for (const at of [0, 6]) { all[at].emit('click'); show(); }
for (const at of [0, 6]) for (const type of ['pointerenter', 'pointerleave']) {
  all[at].emit(type); frame(clockNow + 16); show();
}
require('node:assert/strict').equal(walk(root)[0], 'z71 z72 z82 pa pc ha1 ha0 hc1 hc0 ');
"#,
    );
}

#[test]
fn a_shared_icon_draws_the_arm_of_its_call() {
    let source = icons(20);
    let flip = "buttons(root)[0].onclick(ev()); show();\n";
    runs_alike("Icon", &source, 21, &flip.repeat(3));
}

/// Four such icons share a body in a plan (`icons.rs`). A page needs sixteen drawings, and the
/// call that follows a state has three.
#[test]
fn a_page_shares_an_icon_only_when_its_calls_repay_the_function() {
    for (literal, shares) in [(3, false), (12, false), (13, true)] {
        let page = super::tests::component_page(CALLS, &icons(literal));
        assert_eq!(page.contains("function _c0("), shares, "{literal}");
    }
}

/// A page with one icon that follows a state and `literal` that do not.
fn icons(literal: usize) -> String {
    let calls: String = (0..literal)
        .map(|i| {
            format!(
                "      Icon(name=\"{}\", size={i})\n",
                ["home", "cart"][i % 2]
            )
        })
        .collect();
    format!(
        r#"component App:
  state on = "home"
  action flip:
    on = on == "home" ? "cart" : on == "cart" ? "gone" : "home"
  view:
    column:
      button "Flip" press=flip
      Icon(name=on, size=30)
{calls}
component Icon(name: string, size: number):
  view:
    svg width=size height=size viewBox="0 0 24 24" fill="none" stroke="currentColor":
      if name == "home":
        path d="M3 10.5 12 3l9 7.5V20z"
      elif name == "cart":
        circle cx=11 cy=11 r=7
        path d="M6 7h12l-1 13H7z"
"#
    )
}

#[test]
fn a_shared_component_with_an_if_at_its_root_shows_the_arm_of_its_call() {
    let source = r#"component App:
  state on = true
  state items = ["a", "b"]
  state log = ""
  action flip:
    on = !on
  action add:
    items = items.concat(["c"])
  action pick(id: string):
    log = `${log}${id}`
  view:
    column:
      text log
      button "Flip" press=flip
      button "Add" press=add
      Card(title="A", on=on, pick=pick)
      text "between"
      Card(title="B", on=!on, pick=pick)
      Card(title="C", on=!on, pick=pick)
      list:
        for item in items key=item:
          Card(title=item, on=on, pick=pick)
      for item in items key=item:
        Card(title=item, on=!on, pick=pick)

component Card(title: string, on: bool, pick: action(string)):
  state taps = 0
  action tap:
    taps = taps + 1
    pick(title)
  view:
    if on:
      row padding=4:
        button press=tap appearance="none":
          text `${title}${taps}`
        text title aria-label=title
    elif taps > 1:
      text `${title} was pressed ${taps}`
"#;
    let events = "
const press = (...at) => { for (const i of at) { buttons(root)[i].onclick(ev()); show(); } };
press(2, 2, 3, 1, 0, 2, 3, 0, 2, 1, 5);
require('node:assert/strict').match(walk(root)[0], /^AAa/);
";
    runs_alike("Card", source, 4, events);
}

/// `press` and `resize` for the events of `runs_alike`; each shows the page after it.
const STEPS: &str = "
const press = (...at) => { for (const i of at) { buttons(root)[i].onclick(ev()); show(); } };
const resize = width => {
  globalThis.innerWidth = width;
  for (const f of listeners.get('resize') || []) f({ type: 'resize' });
  frame(clockNow + 16);
  show();
};
";

#[test]
fn a_statement_gives_the_bare_action_of_its_call_an_argument() {
    let source = r#"component App:
  state log = ""
  action pick(id, n):
    log = `${log}p${id}${n} `
  action drop(from: string, id, n):
    log = `${log}d${from}${id}${n} `
  view:
    column:
      text log
      Row(id="a", pick=pick)
      for id in ["b", "c"] key=id:
        Row(id=id, pick=drop(id))
component Row(id: string, pick: action):
  state taps = 0
  action go:
    let next = taps + 1
    taps = next
    pick(id, next)
  view:
    button press=go appearance="none":
      text `${id}${taps}`
"#;
    let events = format!(
        "{STEPS}press(0, 0, 1, 2, 2);
require('node:assert/strict').equal(walk(root)[0], 'pa1 pa2 dbb1 dcc1 dcc2 ');"
    );
    runs_alike("Row", source, 2, &events);
}

#[test]
fn a_shared_card_reads_the_viewport_of_now_in_and_out_of_a_dialog() {
    let source = r#"type Viewport = { width: number }
component App:
  state log = ""
  action pick(id: string):
    log = `${log}${id}`
  view:
    column:
      text log
      Card(title="a", pick=pick)
      dialog id="one" aria-label="One":
        Card(title="b", pick=pick)
        Card(title="c", pick=pick)
        Card(title="d", pick=pick)
      dialog id="two" aria-label="Two":
        Card(title="e", pick=pick)
component Note(note: string):
  resource viewport = exactViewport() as shape Viewport
  view:
    row role="note":
      text `${note} ${viewport.width > 600 ? "wide" : "narrow"}`
      if viewport.width > 600:
        text `${viewport.width}`
component Card(title: string, pick: action(string)):
  state taps = 0
  action tap:
    taps = taps + 1
    pick(title)
  view:
    column:
      button press=tap appearance="none":
        text `${title}${taps}`
      Note(note=title)
"#;
    let events = format!(
        "{STEPS}resize(601); press(0, 1, 1); resize(600); press(3, 4); resize(1024);
require('node:assert/strict').equal(walk(root).filter(t => t === '1024').length, 5);"
    );
    runs_alike("Card", source, 5, &events);
}

#[test]
fn shared_lists_keep_their_own_rows() {
    let page = |view: &str| {
        format!(
            r#"component App:
  state end = false
  state items = ["x", "y"]
  state log = ""
  action flip:
    end = !end
  action add:
    items = items.concat(["z"])
  action pick(id: string):
    log = `${{log}}${{id}} `
  view:
    column:
      text log
      button "Flip" press=flip
      button "Add" press=add
      Rows(id="a", items=items, end=end, pick=pick)
      Rows(id="b", items=["x"], end=!end, pick=pick)
      text "between"
      Rows(id="c", items=items, end=!end, pick=pick)
      for id in ["d", "e"] key=id:
        Rows(id=id, items=items, end=end, pick=pick)
component Rows(id: string, items: string[], end: bool, pick: action(string)):
  state picked = ""
  action choose(item: string):
    picked = item
    pick(`${{id}}-${{item}}`)
  view:
{view}"#
        )
    };
    let list = r#"    list id=id height=120 listStyle="none":
      for item in items key=item:
        button press=choose(item) appearance="none":
          text `${item}${picked == item ? "!" : ""}`
"#;
    let arms = r#"    if end:
      scroll max-height=90:
        for item in items key=item:
          button press=choose(item) appearance="none":
            text `${item}${picked == item ? "!" : ""}`
    else:
      list height=120:
        for item in items key=item:
          text `${item}${picked == item ? "!" : ""}`
"#;
    for view in [list, arms] {
        let events = format!("{STEPS}press(2, 3, 1, 4, 5, 0, 2, 4, 1, 0, 3);");
        runs_alike("Rows", &page(view), 4, &events);
    }
}

#[test]
fn a_shared_list_draws_the_children_of_its_call() {
    let source = r#"component App:
  state end = false
  state items = ["x", "y"]
  state log = ""
  action flip:
    end = !end
  action add:
    items = items.concat(["z"])
  action more(id: string):
    log = `${log}${id} `
  view:
    column:
      text log
      button "Flip" press=flip
      button "Add" press=add
      Virtualizer(id="a", fromEnd=end, loadMore=more("a")):
        for item in items key=item:
          button press=more(item) appearance="none":
            text item
      for id in ["b", "c"] key=id:
        Virtualizer(id=id, fromEnd=!end, loadMore=more(id)):
          text id
      Virtualizer(id="d", loadMore=more("d")):
        button "D" press=more("in d") appearance="none"
      Virtualizer(id="e", loadMore=more("e")):
        text "last"
component Virtualizer:
  props:
    id: string
    fromEnd: bool = false
    loadMore: action
  slot
  view:
    if fromEnd:
      list id=id height=120 position="relative":
        button "More" press=loadMore appearance="none"
        children
    else:
      list id=id height=120 position="relative":
        children
        button "More" press=loadMore appearance="none"
"#;
    let events = format!("{STEPS}press(2, 3, 1, 4, 0, 2, 5, 1, 0, 3);");
    runs_alike("Virtualizer", source, 4, &events);
}

/// A reference to an `id` in a shared body finds no element, so such a call stays in the page.
#[test]
fn a_page_names_an_element_of_a_card_in_its_dialog() {
    let source = r#"component App:
  view:
    column:
      Card(id="a")
      Card(id="b")
      dialog id="one" aria-labelledby="c":
        Card(id="c")
      dialog id="two" aria-labelledby="d":
        Card(id="d")
component Card(id: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      text `Card ${id}` id=id
      button press=tap appearance="none":
        text `${taps}`
"#;
    let page = super::tests::component_page(CALLS, source);
    let scripts = super::component_dom::extract_scripts(&page);
    assert_eq!(scripts.matches("..._c0(").count(), 2);
    for id in ["c", "d"] {
        assert!(page.contains(&format!("aria-labelledby=\"{id}\"")), "{id}");
    }
}

/// A call with a constant condition keeps one arm when it expands. A shared body keeps both, and
/// the `id` in one is no target for the reference in the other.
#[test]
fn a_card_in_a_dialog_names_an_id_that_only_its_other_arm_has() {
    let source = r#"component App:
  view:
    column:
      dialog id="one" aria-label="One":
        Card(id="a", open=true)
        Card(id="b", open=true)
component Card(id: string, open: bool):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap appearance="none":
        text `${taps}`
      if open:
        text `Card ${id}` id=id
      else:
        column role="region" aria-labelledby=id:
          text "Closed"
"#;
    let page = super::tests::component_page(CALLS, source);
    for id in ["a", "b"] {
        assert!(page.contains(&format!("id=\"{id}\"")), "{id}");
    }
}

#[path = "component_list_tests.rs"]
mod lists;

#[test]
fn a_shared_button_draws_its_own_corners_and_paint() {
    let source = r##"component App:
  view:
    column:
      Pad(paint="#2563eb"):
        text "Save"
      Pad(paint="#475569"):
        text "Send"
component Pad(paint: string, id: string = ""):
  slot
  state down = false
  action toggle:
    down = !down
  derive ink = paint
  derive radius = down ? 8 : 20
  view:
    button id=id press=toggle appearance="none" position="relative" background-color=(down ? ink : "transparent"):
      svg width=100 height=40:
        rect x=0 y=0 width=100 height=40 rx=radius ry=radius fill=ink stroke=ink transition="rx 200ms ease, ry 200ms ease"
      row:
        children
"##;
    runs_alike(
        "Pad",
        source,
        2,
        "for (const i of [0,1,0]) { buttons(root)[i].onclick(ev()); show(); }",
    );
    let wrapped = source.replace("      Pad(", "      Wrapper(")
        + "component Wrapper(paint: string):\n  slot\n  derive tint = paint\n  view:\n    Pad(paint=tint):\n      children\n";
    let page = super::tests::component_page(CALLS, &wrapped);
    assert!(page.contains("function _c"));
    for color in ["#2563eb", "#475569"] {
        for property in ["fill", "stroke", "background-color"] {
            assert!(
                page.contains(&format!("{property}:{color}")),
                "{property} {color}"
            );
        }
    }
    let single = super::tests::component_page(CALLS, &source.replace("#475569", "#2563eb"));
    assert!(single.contains("fill:#2563eb"));
    assert!(!single.contains(r##"v==="#2563eb""##));
    let duplicate = source.replace("      Pad(", "      Pad(id=\"dup\", ");
    let result = crate::tests::build_app(CALLS, &duplicate, false).1;
    assert!(
        result.findings.iter().any(|f| f
            .message
            .contains(r#"id "dup" matches 2 elements; give each target a distinct id"#)),
        "{:?}",
        result.findings
    );
}

#[test]
fn indexed_background_colors_keep_the_lookup_and_hex_check() {
    for n in [1, 20] {
        let colors = (0..n)
            .map(|i| format!(r##""#{i:06x}""##))
            .collect::<Vec<_>>()
            .join(", ");
        let src = format!(
            r##"component App:
  state idx = 30
  action next:
    idx = idx + 1
  view:
    column:
      button "Next" press=next background-color=([{colors}].at(idx) ?? "#abcdef")
"##
        );
        let page = component_page(CALLS, &src);
        assert!(
            page.contains("Expected #RRGGBB for background-color"),
            "{n} colors"
        );
        assert!(!page.contains(r##"v==="#000000""##));
        assert!(page.contains("#abcdef"));
    }
}

#[test]
fn shared_buttons_update_their_colors_and_keep_separate_counts() {
    let source = r##"component App:
  state n = 0
  action hit:
    n = n + 1
  view:
    column:
      text `total ${n}`
      Press(fg=(n == 0 ? "#123" : "#abc"), press=hit)
      Press(fg=(n == 1 ? "#abc" : "#345"), press=hit)
      Press(fg=(n == 2 ? "#abc" : "#567"), press=hit)
      Press(fg=(n == 3 ? "#abc" : "#789"), press=hit)
component Press(fg: string, press: action()):
  state clicks = 0
  action act:
    clicks = clicks + 1
    press()
  view:
    button press=act color=fg border-color=fg:
      text `${clicks}`
"##;
    runs_alike(
        "Press",
        source,
        4,
        "for (const i of [0,1,0]) { buttons(root)[i].onclick(ev()); show(); }",
    );
    let wrapped = source.replace("      Press(", "      Wrap(")
        + r#"component Wrap(fg: string, press: action()):
  derive ink = fg
  view:
    Press(fg=ink, press=press)
"#;
    let js = extract_scripts(&component_page(CALLS, &wrapped));
    assert_eq!(js.matches("function _c").count(), 2, "Wrap and Press");
    // Development keeps the derive that a release can replace with the prop.
    let (_, dev) = crate::tests::build_app(CALLS, &wrapped, true);
    assert_eq!(dev.exit_code, 0, "{:?}", dev.findings);
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
function check(colors) {
  const styles = buttons(root).map(b => b.getAttribute('style').split(';'));
  for (const name of ['color', 'border-top-color', 'border-right-color', 'border-bottom-color', 'border-left-color']) {
    assert.deepEqual(styles.map(s => s.findLast(v => v.startsWith(name + ':'))),
      colors.map(c => name + ':#' + c + 'ff'));
  }
}
check(['112233', '334455', '556677', '778899']);
buttons(root)[0].onclick(ev());
check(['aabbcc', 'aabbcc', '556677', '778899']);
"#,
    );
    for property in ["color", "border-color", "background-color"] {
        let invalid = source
            .replace("color=fg border-color=fg", &format!("{property}=fg"))
            .replace("#abc", "bad-ink");
        let result = crate::tests::build_app(CALLS, &invalid, false).1;
        assert!(
            result
                .findings
                .iter()
                .any(|f| f.message.contains("bad-ink")),
            "{property}: {:?}",
            result.findings
        );
    }
}
