//! Each turn runs in two sessions of one plan. The second has the step of a product that
//! shares no value, which runs a derive's body at every read. Their scenes, deltas and subscriptions must be equal.
use super::*;

const LOW: &str = "range(20).filter(k => k >= n).at(0) ?? 0";

fn child(derive: &str, view: &str) -> String {
    format!(
        "component App:\n  state n = 3\n  state on = true\n  state items = [5, 6, 7]\n  action more:\n    n = n + 1\n  action flip:\n    on = !on\n  action move:\n    items = [6, 9, 5, 7]\n  view:\n    column:\n{view}\n{derive}"
    )
}

fn unshared(bytes: &[u8]) -> Result<Vec<Step>, String> {
    let mut steps = exact_core_eval::lower(bytes)?;
    let codes = exact_plan::bytecode::instructions(bytes);
    for (step, code) in steps.iter_mut().zip(codes) {
        if code.unwrap().op == Opcode::LoadDerive {
            step.run = exact_core_eval::op::load_derive;
        }
    }
    Ok(steps)
}

struct Pair {
    plan: Plan,
    sessions: [Session; 2],
}

impl Pair {
    fn new(source: &str, tier: contract::ComponentTier) -> Self {
        let plan = contract::compile_at_tier(source, tier).unwrap_or_else(|e| panic!("{e:?}"));
        let mut links = crate::DYNAMIC;
        links.property_mask |= crate::COMPONENTS;
        let sessions = [links.body.lower, unshared].map(|lower| {
            links.body.lower = lower;
            boot_selected(&plan, 1, Default::default(), "/", 0., links).unwrap()
        });
        let mut pair = Self { plan, sessions };
        pair.compare();
        pair
    }

    fn compare(&mut self) {
        let [shared, plain] = &mut self.sessions;
        crate::state::sibling_tests::compare_scene([shared, plain]);
    }

    /// The bodies each session ran in one turn.
    fn turn(&mut self, mut turn: impl FnMut(&mut Session)) -> [usize; 2] {
        let runs = self.sessions.each_mut().map(|live| {
            let runs = |live: &Session| live.state.as_ref().unwrap().derive_runs.get();
            let before = runs(live);
            turn(live);
            runs(live) - before
        });
        self.compare();
        runs
    }

    fn id(&self, name: &str) -> ActionsId {
        let at = (self.plan.actions.iter()).position(|a| self.plan.str(a.name) == name);
        ActionsId(at.unwrap() as u32)
    }

    fn action(&mut self, name: &str) -> [usize; 2] {
        let id = self.id(name);
        self.turn(|live| live.action(id, &[]).unwrap())
    }

    fn text(&self, id: &str) -> String {
        let live = &self.sessions[0];
        let node = live.target(id).unwrap_or_else(|| panic!("no {id}"));
        live.reader().get(node).unwrap().text.try_string().unwrap()
    }
}

const TIERS: [contract::ComponentTier; 2] = [
    contract::ComponentTier::Inline,
    contract::ComponentTier::Frames,
];

#[test]
fn a_child_derive_runs_once_for_its_rows() {
    for tier in TIERS {
        for view in [
            "      Child(n=n)",
            "      if on:\n        Child(n=n)",
            "      if on:\n        if n > 0:\n          Child(n=n)",
        ] {
            let source = child(
                &format!("component Child(n: number):\n  derive low = {LOW}\n  view:\n    column:\n      for i in range(10) key=i:\n        text `${{low + i}}` testId=`t${{i}}`\n"),
                view,
            );
            let mut pair = Pair::new(&source, tier);
            assert_eq!(pair.text("t2"), "5");
            assert_eq!(pair.action("more"), [1, 10], "{tier:?} {view}");
            assert_eq!(pair.text("t2"), "6");
            pair.action("flip");
            pair.action("flip");
            assert_eq!(pair.text("t9"), "13");
        }
    }
}

#[test]
fn a_hundred_readers_share_a_computed_prop() {
    for tier in TIERS {
        let source = child(
            "component Child(low: number):\n  view:\n    column:\n      for i in range(100) key=i:\n        text `${low + i}` testId=`t${i}`\n",
            "      Child(low=sortBy(range(1000).filter(k => k >= n), x => x).at(0) ?? 0)",
        );
        let mut pair = Pair::new(&source, tier);
        assert!(pair.plan.component_uses.is_empty());
        assert_eq!(pair.text("t99"), "102");
        assert_eq!(pair.action("more"), [1, 100], "{tier:?}");
        assert_eq!(pair.text("t99"), "103");
    }
}

#[test]
fn children_in_distinct_rows_share_a_derive_of_root_state() {
    let source = child(
        &format!("component Child(n: number, tag: number):\n  derive low = {LOW}\n  view:\n    text `${{low}}` testId=`t${{tag}}`\n"),
        "      for item in items key=item:\n        Child(n=n, tag=item)",
    );
    let mut pair = Pair::new(&source, contract::ComponentTier::Inline);
    assert_eq!(pair.action("more"), [1, 3]);
    assert_eq!([pair.text("t5"), pair.text("t7")], ["4", "4"]);
    pair.action("move");
    assert_eq!(pair.action("more"), [1, 4]);
    assert_eq!([pair.text("t9"), pair.text("t5")], ["5", "5"]);
}

#[test]
fn each_row_keeps_its_own_child_derive() {
    for tier in TIERS {
        let source = child(
            &format!("component Child(n: number, at: number):\n  derive low = {LOW}\n  view:\n    column:\n      for i in range(4) key=i:\n        text `${{low + i}}` testId=`t${{at}}-${{i}}`\n"),
            "      for item, at in items key=item:\n        Child(n=n + item, at=at)",
        );
        let mut pair = Pair::new(&source, tier);
        assert_eq!([pair.text("t0-0"), pair.text("t2-1")], ["8", "11"]);
        let [shared, plain] = pair.action("more");
        assert!(shared * 2 <= plain, "{tier:?}: {shared} of {plain}");
        assert_eq!([pair.text("t0-0"), pair.text("t2-1")], ["9", "12"]);
        pair.action("move");
        assert_eq!([pair.text("t0-0"), pair.text("t1-3")], ["10", "16"]);
        assert_eq!([pair.text("t2-0"), pair.text("t3-0")], ["9", "11"]);
    }
}

#[test]
fn two_uses_of_one_component_keep_their_values_apart() {
    for tier in TIERS {
        let source = child(
            &format!("component Child(n: number, at: string):\n  state extra = 0\n  derive low = ({LOW}) + extra\n  derive twice = [low, low].map(v => v * 2).at(0) ?? 0\n  action add:\n    extra = extra + 10\n  view:\n    column:\n      button press=add testId=`${{at}}-add`:\n        text \"add\"\n      for i in range(5) key=i:\n        text `${{low}}/${{twice}}` testId=`${{at}}-${{i}}`\n"),
            "      Child(n=n, at=\"a\")\n      Child(n=n + 2, at=\"b\")",
        );
        let mut pair = Pair::new(&source, tier);
        assert_eq!([pair.text("a-4"), pair.text("b-0")], ["3/6", "5/10"]);
        let [shared, plain] = pair.action("more");
        assert!(shared * 4 <= plain, "{tier:?}: {shared} of {plain}");
        let [shared, plain] = pair.turn(|live| {
            let add = live.target("a-add").unwrap();
            live.dispatch(add, EventKind::Press, None).unwrap();
        });
        assert!(shared * 4 <= plain, "{tier:?}: {shared} of {plain}");
        assert_eq!([pair.text("a-4"), pair.text("b-0")], ["14/28", "6/12"]);
    }
}

#[test]
fn bindings_outside_a_region_share_one_pass() {
    let texts = (0..6)
        .map(|i| format!("      text `${{low + {i}}}` testId=\"t{i}\"\n"))
        .collect::<String>();
    let source = child(
        &format!(
            "component Child(n: number):\n  derive low = {LOW}\n  view:\n    column:\n{texts}"
        ),
        "      Child(n=n)",
    );
    let mut pair = Pair::new(&source, contract::ComponentTier::Inline);
    assert_eq!(pair.action("more"), [1, 6]);
    assert_eq!(pair.text("t5"), "9");
    // A turn that changes no input reads nothing.
    assert_eq!(pair.action("flip"), [0, 0]);
}

/// A root derive settles between two bindings of one pass and changes what the child reads.
#[test]
fn a_settled_derive_between_bindings_leaves_no_stale_value() {
    let source = "component App:\n  state n = 3\n  derive m = n * 2\n  action more:\n    n = n + 1\n  view:\n    column:\n      text `${n}` testId=\"n\"\n      Child(n=m)\n      Child(n=n)\ncomponent Child(n: number):\n  derive low = range(40).filter(k => k >= n).at(0) ?? 0\n  view:\n    column:\n      text `${low}` testId=`low-${n}`\n      text `${low}!`\n";
    let mut pair = Pair::new(source, contract::ComponentTier::Inline);
    pair.action("more");
    assert_eq!([pair.text("low-8"), pair.text("low-4")], ["8", "4"]);
}

/// The value is computed when a reader asks for it, so a guard still protects it.
#[test]
fn an_unread_child_derive_does_not_run() {
    for tier in TIERS {
        let source = child(
            "component Child(n: number):\n  derive big = range(n * 8000).filter(k => k < 2).length\n  view:\n    column:\n      if n < 5:\n        text `${big}` testId=\"big\"\n        text `${big}?`\n",
            "      Child(n=n)",
        );
        let mut pair = Pair::new(&source, tier);
        assert_eq!(pair.text("big"), "2");
        assert_eq!(pair.action("more")[0], 1, "{tier:?}");
        assert_eq!(pair.action("more"), [0, 0], "{tier:?}");
        assert!(pair.sessions[0].target("big").is_none());
    }
}

/// Two readers of one evaluation spend its steps twice, as two runs of the body do. The
/// second text passes the limit and stays unset in both sessions.
#[test]
fn a_kept_value_spends_the_steps_of_its_body() {
    for tier in TIERS {
        let source = child(
            "component Child(n: number):\n  derive big = range(n * 5000).filter(k => k < 2).length\n  view:\n    column:\n      if n > 0:\n        text `${big}` testId=\"one\"\n        text `${big}+${big + 1}` testId=\"two\"\n        text `${range(20000).filter(k => k < 3).length}+${big}` testId=\"more\"\n",
            "      Child(n=n)",
        );
        let mut pair = Pair::new(&source, tier);
        let texts = |pair: &Pair| ["one", "two", "more"].map(|id| pair.text(id));
        assert_eq!(texts(&pair), ["2", "2+3", ""], "{tier:?}");
        pair.action("more");
        assert_eq!(texts(&pair), ["2", "", ""], "{tier:?}");
    }
}

#[test]
fn numbers_without_an_order_and_empty_lists_are_shared_like_any_other() {
    for tier in TIERS {
        for (value, low) in [
            ("0 / 0", "0"),
            ("1 / 0", "0"),
            ("0 - 1 / 0", "0"),
            ("0 - 0", "0"),
        ] {
            let source = child(
                &format!("component Child(n: number, list: number[]):\n  derive low = {LOW}\n  derive high = list.filter(v => v > 99)\n  view:\n    column:\n      for i in range(3) key=i:\n        text `${{low}}/${{high.length}}/${{high.at(0) ?? 7}}` testId=`t${{i}}`\n"),
                &format!("      Child(n=n + ({value}), list=(on ? items : []))"),
            );
            let mut pair = Pair::new(&source, tier);
            let first = pair.text("t0");
            assert!(first.ends_with("/0/7"), "{tier:?} {value}: {first}");
            if value.contains("/ 0") {
                assert!(first.starts_with(low), "{tier:?} {value}: {first}");
            }
            for turn in ["flip", "more", "move", "flip"] {
                pair.action(turn);
            }
            assert_eq!(pair.text("t2"), pair.text("t0"));
        }
    }
}

/// The host takes one delta for two actions that ran back to back.
#[test]
fn two_actions_before_the_host_reads_reach_every_reader() {
    for tier in TIERS {
        let source = child(
            &format!("component Child(n: number):\n  derive low = {LOW}\n  view:\n    column:\n      for i in range(4) key=i:\n        text `${{low + i}}` testId=`t${{i}}`\n"),
            "      Child(n=n)",
        );
        let mut pair = Pair::new(&source, tier);
        let more = pair.id("more");
        let runs = pair.turn(|live| {
            live.action(more, &[]).unwrap();
            live.action(more, &[]).unwrap();
        });
        assert_eq!(runs, [2, 8], "{tier:?}");
        assert_eq!([pair.text("t0"), pair.text("t3")], ["5", "8"]);
    }
}

/// The clock is a cell, and a reader that finds a kept value subscribes to it.
#[test]
fn a_shared_derive_that_reads_the_clock_keeps_each_reader_subscribed() {
    for tier in TIERS {
        let source = child(
            "component Child(n: number):\n  derive low = range(n).filter(k => k >= performanceNow() * 0).length\n  view:\n    column:\n      for i in range(4) key=i:\n        text `${low + i}` testId=`t${i}`\n      text `${low}` testId=\"total\"\n",
            "      Child(n=n)",
        );
        let mut pair = Pair::new(&source, tier);
        for turn in ["more", "flip", "more"] {
            pair.action(turn);
        }
        assert_eq!([pair.text("t0"), pair.text("total")], ["5", "5"]);
    }
}

/// A row is found by its key, so a key that reads a shared value cannot be taken for a
/// function of the item alone.
#[test]
fn row_keys_follow_a_shared_derive() {
    for tier in TIERS {
        let source = child(
            &format!("component Child(n: number, items: number[]):\n  derive low = {LOW}\n  view:\n    column:\n      for item in items key=(item + low):\n        text `${{item}}/${{low}}` testId=`t${{item}}`\n"),
            "      Child(n=n, items=items)",
        );
        let mut pair = Pair::new(&source, tier);
        for turn in ["more", "move", "more", "flip", "move"] {
            pair.action(turn);
        }
        assert_eq!(pair.text("t9"), "9/5");
    }
}

/// A window keeps its rows until something they read changes, so a row must subscribe to
/// what a shared body read for an earlier row.
#[test]
fn window_rows_subscribe_to_what_a_shared_derive_read() {
    let list = "list listStyle=\"none\" virtualized=true estimated-item-height=24 height=96 width=120 testId=\"list\"";
    for tier in TIERS {
        for (view, turns) in [
            ("      Child(n=n * 2, at=0)", ["more", "flip", "more"]),
            (
                "      for item, at in items key=item:\n        Child(n=n + item, at=at)",
                ["more", "move", "more"],
            ),
            (
                "      for item, at in items key=item:\n        Child(n=item, at=at)",
                ["move", "more", "flip"],
            ),
        ] {
            let source = child(
                &format!("component Child(n: number, at: number):\n  state extra = 0\n  derive low = ({LOW}) + extra\n  derive rows = range(6).filter(i => i < n)\n  action add:\n    extra = extra + 1\n  view:\n    column:\n      button press=add testId=`add-${{at}}`:\n        text `${{low}}`\n      {list}:\n        for i in rows key=i:\n          view height=24:\n            text `${{low + i}}` testId=`t${{at}}-${{i}}`\n"),
                view,
            );
            let mut pair = Pair::new(&source, tier);
            for turn in turns {
                pair.action(turn);
            }
            let before: f64 = pair.text("t0-1").parse().unwrap();
            let [shared, plain] = pair.turn(|live| {
                let add = live.target("add-0").unwrap();
                live.dispatch(add, EventKind::Press, None).unwrap();
            });
            assert!(shared < plain, "{tier:?} {view}: {shared} of {plain}");
            assert_eq!(pair.text("t0-1"), format!("{}", before + 1.));
        }
    }
}

#[test]
fn a_window_ignores_a_local_behind_a_closed_guard() {
    for tier in TIERS {
        let source = child(
            "component Child(n: number):\n  state extra = 0\n  derive low = range(n).length + (n > 3 ? extra : 0)\n  action add:\n    extra = extra + 1\n  view:\n    column:\n      button \"Add\" press=add testId=\"add\"\n      list listStyle=\"none\" virtualized=true estimated-item-height=24 height=96 width=120:\n        for i in range(6) key=i:\n          view height=24:\n            text `${low + i}` testId=`t${i}`\n      text `${low}` testId=\"after\"\n",
            "      if on:\n        Child(n=n)",
        );
        let mut pair = Pair::new(&source, tier);
        let add = |live: &mut Session| {
            let node = live.target("add").unwrap();
            live.dispatch(node, EventKind::Press, None).unwrap();
        };
        assert_eq!(pair.turn(add), [0, 0], "{tier:?}");
        assert_eq!(pair.text("t1"), "4");
        pair.action("more");
        pair.turn(add);
        assert_eq!([pair.text("t1"), pair.text("after")], ["7", "6"]);
    }
}

#[test]
fn a_filter_and_its_label_share_both_computed_bounds() {
    let source = r#"component App:
  state n = 1
  state xs = range(40000)
  view:
    Child(xs=xs, lo=n + 1, hi=n + 2)
component Child(xs: number[], lo: number, hi: number):
  derive count = xs.filter(x => x >= lo && x <= hi).length
  view:
    text `${count + lo + hi}` testId="count"
"#;
    let pair = Pair::new(source, contract::ComponentTier::Inline);
    assert_eq!(pair.text("count"), "7");
}

#[test]
fn bindings_and_rows_each_share_one_pass() {
    let source = child(
        &format!("component Child(n: number):\n  derive low = {LOW}\n  view:\n    column:\n      text `${{low}}` testId=\"header\"\n      for i in range(100) key=i:\n        text `${{low + i}}` testId=`t${{i}}`\n"),
        "      Child(n=n)",
    );
    let mut pair = Pair::new(&source, contract::ComponentTier::Inline);
    assert_eq!(pair.action("more"), [2, 101]);
    assert_eq!([pair.text("header"), pair.text("t99")], ["4", "103"]);
}

#[test]
fn a_cached_reader_reports_the_inner_load_that_crosses_the_call_limit() {
    let source = r#"component App:
  state xs = range(32768)
  state n = 1
  view:
    Child(xs=xs, n=n)
component Child(xs: number[], n: number):
  derive next = n + 1
  derive values = xs.map(x => 1 + next)
  view:
    text `${values.length + values.length}`
"#;
    let plan = contract::compile(source).unwrap();
    let mut links = crate::DYNAMIC;
    let [shared, plain] = [links.body.lower, unshared].map(|lower| {
        links.body.lower = lower;
        boot_selected(&plan, 1, Default::default(), "/", 0., links)
            .err()
            .unwrap()
    });
    let pc = plan
        .derives
        .iter()
        .flat_map(|d| exact_plan::bytecode::instructions(plan.code(d.body)))
        .map(Result::unwrap)
        .find(|i| i.op == Opcode::LoadDerive)
        .unwrap()
        .pc;
    assert!(pc > 0);
    assert_eq!(plain, format!("binding 0: CallLimit {{ pc: {pc} }}"));
    assert_eq!(shared, plain);
}

#[test]
fn two_framed_children_keep_separate_lazy_arguments() {
    // The unshared scalar load counts executions of each argument.
    let source = child(
        "component Child(low: number, tag: string):\n  view:\n    column:\n      for i in range(100) key=i:\n        text `${low + i}` testId=`${tag}${i}`\n",
        "      let size = n + 1000\n      Child(low=sortBy(range(size).filter(k => k >= n), x => x).at(0) ?? 0, tag=\"a\")\n      Child(low=sortBy(range(size).filter(k => k > n), x => x).at(0) ?? 0, tag=\"b\")",
    );
    let mut pair = Pair::new(&source, contract::ComponentTier::Frames);
    assert_eq!(pair.plan.component_uses.len(), 2);
    assert_eq!([pair.text("a99"), pair.text("b99")], ["102", "103"]);
    assert_eq!(pair.action("more"), [2, 2]);
    assert_eq!([pair.text("a99"), pair.text("b99")], ["103", "104"]);
}

#[test]
fn a_route_verb_in_a_lazy_argument_rules_out_sharing() {
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state url = "/missing"
  view:
    column:
      Child(n=depth(nav))
      Child(n=depth(push(nav, url)))
component Child(n: number):
  derive low = floor(n)
  view:
    column:
      text `${low}`
      text `${low}`
"#;
    let tier = contract::ComponentTier::Frames;
    for (arg, shares) in [("nav", true), ("push(nav, url)", false)] {
        let pair = Pair::new(&source.replace("push(nav, url)", arg), tier);
        assert_eq!(pair.plan.component_uses.len(), 2);
        assert!(pair.plan.component_use_frames.is_empty());
        assert!(pair.plan.component_def_frames.is_empty());
        assert_eq!(pair.sessions[0].journal().len(), usize::from(!shares));
        assert_eq!(exact_core_eval::shares(&pair.plan), shares, "{arg}");
    }
}
