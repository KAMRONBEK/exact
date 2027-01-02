//! Wrappers that draw a fill with state at several places hold that fill once.

use super::{boot, pressable_views, same, snap_tree, Event, NodeSnap, Plan};
use std::fmt::Write;

/// The plans of `src` with shared bodies and with every call expanded.
fn plans(src: &str) -> [Plan; 2] {
    [contract::compile(src), contract::compile_inline(src)]
        .map(|plan| plan.unwrap_or_else(|e| panic!("{}: {}\n{src}", e.id, e.message)))
}

/// Whether a supplied fill owns a state.
fn owns_in_fill(plan: &Plan) -> bool {
    let fills = || (plan.component_use_frames.iter()).filter_map(|frame| frame.slot_arm);
    (plan.slots.iter()).any(|slot| {
        let outside = |arm| plan.region(plan.arm(arm).region).arm;
        std::iter::successors(slot.owner, |&arm| outside(arm)).any(|arm| fills().any(|f| f == arm))
    })
}

/// Two roots in one arm keep `Pick` and its caller `Tally` inline.
const LEAVES: &str = r#"component Tally(name: string):
  slot
  state n = 1
  action up:
    n = n * 2
  view:
    column:
      button `${name} ${n}` press=up
      Pick(n=n)
      children
component Pick(n: number):
  view:
    if n == 1:
      text "first"
      Leaf(n=n)
    else:
      Leaf(n=n + 1)
component Leaf(n: number):
  view:
    text `leaf ${n}` width="6em"
component Counter(name: string):
  state n = 0
  action up:
    n = n + 1
  view:
    button `${name} ${n}` press=up
"#;

/// Reads a custom property of the elements around its call.
const SPACED: &str = r#"component Spaced(name: string):
  state n = 0
  action up:
    n = n + 1
  view:
    column padding="var(--gap)":
      button `${name} ${n}` press=up
"#;

/// `depth` nested wrappers with a place for `children` in both arms around a stateful fill.
fn nested(depth: usize) -> String {
    let mut src = String::from(
        "component App:\n  state mode = 0\n  action flip:\n    mode = 1 - mode\n  view:\n    column:\n      button \"flip\" press=flip\n",
    );
    let mut pad = "      ".to_owned();
    for i in 0..depth {
        writeln!(src, "{pad}Wrap{i}(mode=mode):").unwrap();
        pad.push_str("  ");
    }
    writeln!(src, "{pad}Tally(name=\"t\"):\n{pad}  text \"in\"").unwrap();
    for i in 0..depth {
        write!(
            src,
            "component Wrap{i}(mode: number):
  slot
  view:
    if mode == 0:
      column padding=4:
        children
    else:
      column padding=5:
        children
"
        )
        .unwrap();
    }
    src + LEAVES
}

#[test]
fn nested_wrappers_hold_a_stateful_fill_once() {
    let nodes = [4, 7, 10].map(|depth| {
        let plan = contract::compile(&nested(depth)).unwrap();
        assert!(owns_in_fill(&plan));
        plan.nodes.len()
    });
    assert_eq!(nodes[1] - nodes[0], nodes[2] - nodes[1], "{nodes:?}");
    assert!(nodes[2] < 60, "{nodes:?}");
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// The bodies of a wrapper. `mode` comes from the call, and `own` is a state of the wrapper.
const BODIES: &[&str] = &[
    "if mode == 0:
      column padding=4 color=\"#ff0000\":
        children
    else:
      column padding=5 color=\"#0000ff\":
        children",
    "if mode == 0:
      column --gap=\"4px\" font-size=14:
        children
    else:
      column --gap=\"9px\" font-size=20:
        children",
    "if mode == 0:
      column:
        children
    elif mode == 1:
      row gap=3:
        children
    else:
      column opacity=0.5:
        children",
    "column:
      button `own ${own}` press=turn
      if own == 0:
        row:
          children
      else:
        column:
          text \"other\"
          children",
    "column:
      row:
        children
      column:
        children",
    "column:
      if mode == 0:
        children
      if own == 0:
        children
      button \"turn\" press=turn",
    "column:
      if mode == 2:
        text \"off\"
      else:
        children",
    "column:
      for i in [1, 2] key=i:
        row:
          children
      if mode == 1:
        children",
];

fn fill(rng: &mut Rng, depth: usize, pad: &str, wrappers: &mut Vec<String>, src: &mut String) {
    for _ in 0..1 + rng.below(2) {
        let name = rng.below(100);
        let inner = format!("{pad}  ");
        match rng.below(if depth == 0 { 7 } else { 14 }) {
            0 => writeln!(src, "{pad}Tally(name=\"t{name}\")").unwrap(),
            1 => writeln!(src, "{pad}Counter(name=\"c{name}\")").unwrap(),
            2 => writeln!(src, "{pad}text `${{m0}} ${{m1}}`").unwrap(),
            3 => writeln!(src, "{pad}if m1 == 0:\n{inner}Tally(name=`i${{m0}}`)").unwrap(),
            4 => writeln!(
                src,
                "{pad}for x in names key=x:\n{inner}Tally(name=`${{x}} ${{m1}}`)"
            )
            .unwrap(),
            5 => {
                writeln!(src, "{pad}Tally(name=\"o{name}\"):").unwrap();
                writeln!(src, "{inner}Tally(name=\"n{name}\")").unwrap();
            }
            6 => writeln!(src, "{pad}Spaced(name=\"s{name}\")").unwrap(),
            _ => {
                let id = wrappers.len();
                wrappers.push(BODIES[rng.below(BODIES.len())].to_owned());
                writeln!(src, "{pad}Wrap{id}(mode=m{}):", rng.below(2)).unwrap();
                fill(rng, depth - 1, &inner, wrappers, src);
            }
        }
    }
}

fn program(rng: &mut Rng) -> String {
    let mut src = String::from(
        "component App:
  state m0 = 0
  state m1 = 0
  state names = [\"x\", \"y\"]
  action f0:
    m0 = (m0 + 1) % 3
  action f1:
    m1 = (m1 + 1) % 3
  action swap:
    names = names.length == 2 ? [\"y\", \"z\", \"x\"] : [\"x\", \"y\"]
  view:
    column --gap=\"1px\":
      button \"f0\" press=f0
      button \"f1\" press=f1
      button \"swap\" press=swap
",
    );
    let mut wrappers = Vec::new();
    for _ in 0..2 {
        let id = wrappers.len();
        wrappers.push(BODIES[rng.below(BODIES.len())].to_owned());
        writeln!(src, "      Wrap{id}(mode=m{}):", rng.below(2)).unwrap();
        fill(rng, 3, "        ", &mut wrappers, &mut src);
    }
    for (id, body) in wrappers.iter().enumerate() {
        write!(
            src,
            "component Wrap{id}(mode: number):
  slot
  state own = 0
  action turn:
    own = 1 - own
  view:
    {body}
"
        )
        .unwrap();
    }
    src + LEAVES + SPACED
}

/// The pages publish the same tree, with the same new and kept views, after every press.
#[test]
fn random_wrappers_keep_the_state_that_their_copies_keep() {
    const PROGRAMS: usize = 48;
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let programs: Vec<(String, u64)> = (0..PROGRAMS).map(|_| (program(&mut rng), rng.0)).collect();
    let run = |(src, seed): &(String, u64)| {
        let [shared, inline] = plans(src);
        let owns = owns_in_fill(&shared);
        let (mut a, mut b) = (boot(shared).unwrap(), boot(inline).unwrap());
        same(&mut a, &mut b, "boot").unwrap_or_else(|e| panic!("{e}\n{src}"));
        let mut rng = Rng(*seed);
        for step in 0..24 {
            let views = pressable_views(&a);
            // Half of the presses change a mode, which switches arms.
            let at = match rng.below(2) {
                0 => rng.below(3),
                _ => rng.below(views.len()),
            };
            let pressed = [&mut a, &mut b].map(|runner| runner.dispatch(views[at], Event::Press));
            assert!(
                pressed.iter().all(Result::is_ok),
                "step {step}: {pressed:?}\n{src}"
            );
            same(&mut a, &mut b, &format!("step {step}")).unwrap_or_else(|e| panic!("{e}\n{src}"));
        }
        usize::from(owns)
    };
    let owning: usize = std::thread::scope(|scope| {
        let parts = programs.chunks(PROGRAMS / 4);
        let parts: Vec<_> =
            (parts.map(|part| scope.spawn(move || part.iter().map(run).sum::<usize>()))).collect();
        parts.into_iter().map(|part| part.join().unwrap()).sum()
    });
    assert!(owning > PROGRAMS / 4, "{owning} pages own state in a fill");
}

fn ids(nodes: &[NodeSnap], found: &mut Vec<String>) {
    for node in nodes {
        found.extend(node.props.get("Id").cloned());
        ids(&node.children, found);
    }
}

/// A wrapper that forwards its fill cannot hold one that names its own elements: each place needs
/// an id of its own.
#[test]
fn a_forwarded_local_id_differs_at_each_place() {
    for (entry, call) in [
        (
            "  state n = 0\n  action edit:\n    n = n + 1",
            "Entry(title=\"A\")",
        ),
        ("  action edit:", "Entry(title=\"A\")"),
        ("  state n = 0\n  action edit:\n    n = n + 1", "Helper()"),
    ] {
        let src = format!(
            r#"component App:
  state mode = 0
  action flip:
    mode = 1 - mode
  view:
    column:
      button "flip" press=flip
      Outer(mode=mode):
        {call}
component Outer(mode: number):
  slot
  view:
    column:
      text "outer"
      Wrap(mode=mode):
        children
component Wrap(mode: number):
  slot
  view:
    column:
      row:
        children
      if mode == 1:
        children
component Helper:
  view:
    row:
      Entry(title="A")
component Entry(title: string):
  derive fieldID = localId("field")
{entry}
    focus(fieldID)
  view:
    column:
      input id=fieldID aria-label=title
      button "Edit" press=edit
"#
        );
        for plan in plans(&src) {
            let mut runner = boot(plan).unwrap();
            let flip = pressable_views(&runner)[0];
            runner.dispatch(flip, Event::Press).unwrap();
            let mut found = Vec::new();
            ids(&snap_tree(&runner), &mut found);
            assert_eq!(found.len(), 2, "{found:?}\n{src}");
            assert_ne!(found[0], found[1], "{src}");
        }
    }
}
