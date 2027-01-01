use super::*;

#[test]
fn viewport_gates_read_opening_state_before_late_slots_capture_the_answer() {
    let plan = contract::compile(
        r#"type Size = { width: number }
component App:
  state enabled = false
  resource size = exactViewport() when enabled as shape Size
  resource measured = exactViewport() when size.width > 0 as shape Size
  view:
    Capture(width=measured.width)
component Capture:
  props:
    width: number
  state initial = width
  view:
    text "Captured" testId=`initial-${initial}`
"#,
    )
    .unwrap();
    let closed = project_static_snapshot(&plan, &[]).unwrap();
    assert!(closed.resource_is_placeholder("measured"));
    assert!(closed.find_by_test_id("initial-0").is_some());
    let open = project_static_snapshot(&plan, &[("enabled", Value::Bool(true))]).unwrap();
    assert!(!open.resource_is_placeholder("measured"));
    assert!(open.find_by_test_id("initial-390").is_some());
}

/// Which of `ids` a page of `app` shows when it opens with `wanted`.
fn opening<'a>(app: &str, wanted: &str, ids: &[&'a str]) -> Vec<&'a str> {
    let read = "source read(key: string) -> string:\n  url \"https://rows.example/{key}\"\n";
    let plan = contract::compile(&format!("{read}{app}")).unwrap();
    let page = project_static_snapshot(&plan, &[("wanted", Value::str(wanted))]).unwrap();
    let shown = |id: &&&str| page.find_by_test_id(id).is_some();
    ids.iter().filter(shown).copied().collect()
}

#[test]
fn a_read_that_state_holds_back_opens_without_pending() {
    let app = r#"type Time = { now: number }
component App:
  state wanted = ""
  derive ready = wanted != ""
  resource rows = read(wanted) when ready as shape string
  resource time = exactTime() when ready as shape Time
  view:
    column:
      text "Rows" testId=`rows-${pending(rows)}`
      text "Time" testId=`time-${pending(time)}`
      Child(ready=ready, loading=pending(rows))
component Child:
  props:
    ready: bool
    loading: bool
  state first = ready
  state opened = loading
  view:
    text `${first}` testId=`opened-${opened}`
"#;
    for (wanted, pending) in [("", false), ("a", true)] {
        let ids = ["rows", "opened"].map(|id| format!("{id}-{pending}"));
        let ids = ids.each_ref().map(String::as_str);
        assert_eq!(opening(app, wanted, &ids), ids, "{wanted}");
        // The web restores this flag from the missing answer.
        assert_eq!(
            opening(app, wanted, &["time-true"]),
            ["time-true"],
            "{wanted}"
        );
    }
}

#[test]
fn a_gate_that_only_the_app_can_settle_leaves_its_read_pending() {
    for (gate, shown) in [
        (r#"wanted == "never""#, "rows-false"),
        (r#"copy == "never""#, "rows-false"),
        (r#"wanted == "never" && !pending(other)"#, "rows-true"),
        ("settled", "rows-true"),
        ("saved", "rows-true"),
        ("restored", "rows-true"),
        (r#"searchParam(top(nav), "q") == "open""#, "rows-true"),
        ("performanceNow() > 100", "rows-true"),
        ("range(wanted.length - 1).length > 0", "rows-true"),
    ] {
        let app = format!(
            r#"routes nav
  home "/" Home
component App:
  state wanted = ""
  state copy = "a"
  state saved = false persist
  state restored = saved
  resource other = read("other") as shape string
  derive settled = !pending(other)
  resource rows = read("a") when {gate} as shape string
  view:
    column:
      text "Rows" testId=`rows-${{pending(rows)}}`
      outlet
component Home:
  view:
    text "Home"
"#
        );
        assert_eq!(
            opening(&app, "", &["rows-false", "rows-true"]),
            [shown],
            "{gate}"
        );
    }
}

#[test]
fn literal_values_match_the_evaluator_byte_for_byte() {
    let plan = contract::compile("component App:\n  view:\n    text \"literal\"\n").unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    let codes = [
        Value::Unit,
        Value::NONE,
        Value::Bool(false),
        Value::Bool(true),
        Value::Number(-0.0),
        Value::str("a long literal string"),
    ]
    .map(|value| builder.constant(&value));
    let plan = builder.finish().unwrap();
    let snapshot = project_static_snapshot(&plan, &[]).unwrap();
    for code in codes {
        let plan = snapshot.plan();
        let expected = snapshot.eval.eval_program(plan, code, &[], None).unwrap();
        let literal = index::eval_literal(plan, code).unwrap();
        assert_eq!(literal.to_bytes(), expected.to_bytes());
    }
}

#[test]
fn standalone_loads_match_tracked_evaluation_in_nested_frames() {
    use exact_plan::asm::Asm;
    let plan = contract::compile("component App:\n  view:\n    text \"literal\"\n").unwrap();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    let number = builder.primitive(exact_plan::TypeKind::Number);
    let constant = builder.constant(&Value::Number(5.0));
    let slot = builder.slot("count", number, constant);
    let derive = builder.derive("total", number, constant);
    let mut codes = [(); 5].map(|_| Asm::new());
    codes[0].load_item(1);
    codes[1].load_index(1);
    codes[2].load_bound(0);
    codes[3].load_slot(slot);
    codes[4].load_derive(derive);
    let codes = codes.map(|asm| builder.code(asm));
    let plan = builder.finish().unwrap();
    let snapshot = project_static_snapshot(&plan, &[]).unwrap();
    let plan = snapshot.plan();
    let row = DevFrame::new(FrameKind::Row {
        region: 0,
        item: Value::str("item"),
        index: 9,
        key: "row".into(),
        ordinal: 0,
        key_value: Value::str("row"),
    });
    let mut bound = DevFrame::new(FrameKind::Bound {
        region: 1,
        arm: 0,
        value: Value::str("nested"),
    });
    bound.slots.push((slot.0, Value::Number(7.0)));
    let frames = [Rc::new(row), Rc::new(bound)];
    let mut reads = Vec::new();
    for code in codes {
        let direct = snapshot.eval.eval_in(plan, code, &frames).unwrap();
        let tracked = snapshot
            .eval
            .eval_program(plan, code, &frames, Some(&mut reads))
            .unwrap();
        assert_eq!(direct, tracked);
    }
    assert_eq!(
        reads,
        [
            (Opcode::LoadSlot, slot.0.into()),
            (Opcode::LoadDerive, derive.0.into())
        ]
    );
}

#[test]
fn views_in_one_row_share_a_frame() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      for item in ["a", "b"] key=item:
        column testId=item:
          text item
"#,
    )
    .unwrap();
    let snapshot = project_static_snapshot(&plan, &[]).unwrap();
    let frames = |view| &snapshot.site_entry(view).unwrap().1;
    let a = snapshot.find_views_by_test_id("a")[0];
    let b = snapshot.find_views_by_test_id("b")[0];
    let child = snapshot.view_node(a).unwrap().children()[0];
    assert!(Rc::ptr_eq(frames(a), frames(child)));
    assert!(!Rc::ptr_eq(frames(a), frames(b)));
}

#[test]
fn blog_lookup_uses_the_article_slug() {
    let path = std::path::Path::new("../../apps/web-fixture/static-blog/app.contract");
    let (plan, _) = contract::compile_path_mapped(path).unwrap();
    let index = Rc::new(PlanIndex::new(Arc::new(plan)));
    let view =
        project_static_snapshot_indexed(&index, "/articles/layout-solvers", None, &[]).unwrap();
    assert!(view.journal().next().is_none());
    assert!(index.groups.borrow().values().any(|rows| {
        rows.as_ref()
            .is_some_and(|m| m.contains_key("layout-solvers"))
    }));
}

#[test]
fn filtering_by_outer_key_keeps_equal_rows_in_source_order() {
    let source = r#"type Ticket = {
  id: number,
  team: string,
}
component App:
  derive tickets = range(3).map(i => Ticket(id=i, team=`team-${i % 2}`))
  view:
    column:
      for team in ["team-0", "missing"] key=team:
        for t in tickets.filter(t => t.team == team) key=t.id:
          text t.team testId=`ticket-${t.id}`
"#;
    let index = Rc::new(PlanIndex::new(Arc::new(contract::compile(source).unwrap())));
    let view = project_static_snapshot_indexed(&index, "/", None, &[]).unwrap();
    assert!(!index.groups.borrow().is_empty());
    let tickets = ["ticket-0", "ticket-2"].map(|id| view.find_views_by_test_id(id)[0]);
    assert_eq!(view.view_node(view.roots()[0]).unwrap().children(), tickets);
}

#[test]
fn a_childs_derive_looks_up_its_row_with_the_key_of_its_owner() {
    let path = std::path::Path::new("../../apps/web-fixture/static-blog/app.contract");
    let app = r#"type Article = { slug: string, title: string, summary: string, body: string }
data articles: Article[] from "./articles.json"
component App:
  view:
    column:
      for slug in ["layout-solvers", "state-machines", "missing"] key=slug:
"#;
    let card = r#"component Card(slug: string, at: string):
  derive article = articles.find(a => a.slug == slug)
  view:
    column:
      text `${article?.title ?? "none"}` testId=`${slug}-${at}`
      for n in ["a", "b"] key=n:
        text `${article?.title ?? "none"}` testId=`${slug}-${at}-${n}`
"#;
    // One use is inlined. Two uses share a compiled component with a frame of its own.
    for (key, uses) in [
        ("slug", &["top"][..]),
        ("slug", &["top", "end"]),
        ("slug.trim()", &["top"]),
        ("slug.trim()", &["top", "end"]),
    ] {
        let calls = uses
            .iter()
            .map(|at| format!("        Card(slug={key}, at=\"{at}\")\n"));
        let source = app.to_owned() + &calls.collect::<String>() + card;
        let plan = contract::compile_path_source(path, &source).unwrap();
        assert_eq!(plan.component_uses.is_empty(), uses.len() == 1);
        let list = plan
            .derives
            .iter()
            .position(|d| plan.str(d.name) == "@data_articles");
        let index = Rc::new(PlanIndex::new(Arc::new(plan)));
        let view = project_static_snapshot_indexed(&index, "/", None, &[]).unwrap();
        assert!(!index.groups.borrow().is_empty(), "{key} {uses:?}");
        for (slug, title) in [
            ("layout-solvers", "Layout Solvers"),
            ("state-machines", "State Machines"),
            ("missing", "none"),
        ] {
            for site in uses
                .iter()
                .flat_map(|at| ["", "-a", "-b"].map(|row| format!("{at}{row}")))
            {
                let text = view.find_views_by_test_id(&format!("{slug}-{site}"))[0];
                let props = view.view_node(text).unwrap().props;
                assert_eq!(props.str(PropId::Text), Some(title), "{key} {slug} {site}");
                // A tracked read runs the body, so the reader depends on the list.
                let (node, frames) = view.site_entry(text).unwrap();
                let bindings = index.plan.node(*node).bindings.iter();
                let binding = bindings
                    .map(|id| index.plan.binding(id))
                    .find(|b| exact_core_plan::BindingKey::is_prop(b, PropId::Text))
                    .unwrap();
                let mut reads = Vec::new();
                let tracked = view
                    .eval
                    .eval_program(&index.plan, binding.expr, frames, Some(&mut reads))
                    .unwrap();
                assert_eq!(tracked, Value::str(title));
                assert!(reads.contains(&(Opcode::LoadDerive, list.unwrap() as u64)));
            }
        }
    }
}

#[test]
fn only_virtualized_lists_limit_their_snapshot_rows() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      list listStyle="none" virtualized=true height=120:
        for i in range(64) key=i:
          text `${i}`
      list listStyle="none" virtualized=false:
        for i in range(64) key=i:
          text `${i}`
      list listStyle="none":
        for i in range(64) key=i:
          text `${i}`
        text "64"
"#,
    )
    .unwrap();
    let view = project_static_snapshot(&plan, &[]).unwrap();
    let lists = view.view_node(view.roots()[0]).unwrap().children();
    let [window, eager, plain] = lists.try_into().unwrap();
    let collection = view.collection(window).unwrap();
    assert_eq!((collection.count, collection.rows.len()), (64, 32));
    for (id, count) in [(window, 32), (eager, 64), (plain, 65)] {
        let rows = view.view_node(id).unwrap().child_nodes();
        assert_eq!(rows.len(), count);
        for (i, row) in rows.enumerate() {
            assert_eq!(row.props.str(PropId::Text).unwrap(), i.to_string());
        }
    }
}

#[test]
fn packed_plan_index_keeps_compact_child_layout_and_list_parity() {
    let source = r#"component App:
  state shown = true
  derive items = ["alpha", "beta", "gamma"]
  view:
    Wrapper():
      if shown:
        list listStyle="none" virtualized=true estimated-item-height=24 height=120 width=200 testId="list":
          for item in items key=item:
            Row(label=item)

component Wrapper:
  slot
  view:
    column testId="root":
      children

component Row:
  props:
    label: string
  view:
    text label testId=`item-${label}`
"#;
    let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
    let index = Rc::new(PlanIndex::new(Arc::new(plan)));
    assert_eq!(std::mem::size_of_val(&index.root_children[0]), 4);
    assert_eq!(index.window_regions.len(), 1);
    let view = project_static_snapshot_indexed(&index, "/", None, &[]).unwrap();
    let unique = |name: &str| {
        let ids = view.find_views_by_test_id(name);
        assert_eq!(ids.len(), 1, "{name}");
        ids[0]
    };
    let root = unique("root");
    let list = unique("list");
    let rows = ["item-alpha", "item-beta", "item-gamma"].map(unique);
    assert_eq!(view.roots(), [root]);
    assert_eq!(view.view_node(root).unwrap().children(), [list]);
    assert_eq!(view.view_node(list).unwrap().children(), rows);
    let collection = view.collection(list).unwrap();
    assert_eq!(collection.count, rows.len());
    assert_eq!(collection.rows.len(), rows.len());
    for (index, root) in rows.into_iter().enumerate() {
        assert_eq!(collection.rows[index], SsrCollectionRow { index, root });
    }
}

#[test]
fn children_report_the_steps_to_the_row_that_shows_them() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      Rows(names=["a", "b"]):
        text "shown" testId="shown"
      Rows(names=["c"]):
        text "other"
component Rows(names: string[]):
  slot
  view:
    column:
      for name in names key=name:
        children
"#,
    )
    .unwrap();
    let snapshot = project_static_snapshot(&plan, &[]).unwrap();
    let mut rows = Vec::new();
    for (view, ..) in snapshot.view_sites_all() {
        let node = snapshot.view_node(view).unwrap();
        if node.props.str(PropId::TestId) != Some("shown") {
            continue;
        }
        let steps: Vec<_> = snapshot.view_occurrences(view).collect();
        let [SsrOccurrence::Fill(_, shown)] = &steps[..] else {
            panic!("children have one step in their caller");
        };
        let [SsrOccurrence::Component(_), SsrOccurrence::Row(_, key, 0)] = &shown[..] else {
            panic!("the step leads through the component to its row");
        };
        rows.push(key.as_str().unwrap().to_owned());
    }
    assert_eq!(rows, ["a", "b"]);
}

#[test]
fn a_press_inside_one_copy_of_a_component_shows_in_the_snapshot() {
    use exact_engine_api::{Acknowledgement, Answered, Engine, Event, Question, Verdict, Viewport};
    // Children, equal keys and a virtualized list each give a copy an address of its own.
    let source = r#"component App:
  state names = ["a", "b", "b"]
  view:
    column:
      text "Copies"
      Copy(name="first")
      Copy(name="second")
      for name in names key=name:
        Copy(name=`${name}-row`)
      Twice():
        Copy(name="child")
      list listStyle="none" virtualized=true estimated-item-height=24 height=120:
        for n in range(3) key=n:
          Copy(name=`${n}-window`)
component Twice:
  slot
  view:
    column:
      children
      column:
        children
component Copy(name: string):
  state open = false
  state count = 0
  action toggle:
    open = !open
    count = count + 1
  view:
    column:
      button "Toggle" press=toggle testId=`press-${name}`
      if open:
        Copied(name=name)
      else:
        text `Closed ${count}` testId=`closed-${name}`
component Copied(name: string):
  state shown = 1
  action more:
    shown = shown + 1
  view:
    column:
      button "More" press=more testId=`more-${name}`
      if shown > 1:
        text `More ${shown}`
"#;
    for tier in [
        contract::ComponentTier::Frames,
        contract::ComponentTier::Inline,
    ] {
        let plan = contract::compile_at_tier(source, tier).unwrap();
        let viewport = Viewport {
            width: 480.,
            height: 900.,
            font: 16.,
        };
        let inputs = crate::failure_tests::test_host(viewport);
        let mut engine = CoreEngine::new(&plan, 7, inputs).unwrap();
        engine.open("/").unwrap();
        // The authored nodes of the scene and of the snapshot, by the scene's numbers.
        let compare = |engine: &mut CoreEngine, step: &str| {
            while let Some(revision) = engine.take_revision().unwrap() {
                let h = revision.header;
                let shown = Acknowledgement::new(h.session, h.revision, h.generation);
                assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
            }
            let snapshot = engine.style_snapshot().unwrap();
            let session = engine.session.as_ref().unwrap();
            let reader = session.reader();
            let mut mounted = 0;
            for id in engine.mounted_slots(&reader) {
                let site = engine.view.sites.site(session.core(), id).unwrap().1;
                if site.declaration == exact_core_plan::lists::VIEW {
                    continue;
                }
                mounted += 1;
                let number = engine.view.numbers.held(id).unwrap();
                let node = snapshot.node(number);
                let node =
                    node.unwrap_or_else(|| panic!("{step}: {number} is not in the snapshot"));
                let text = reader.get(id).unwrap().text.with_str(str::to_owned);
                assert_eq!(
                    node.props.str(PropId::Text).unwrap_or_default(),
                    text,
                    "{step}"
                );
            }
            assert_eq!(snapshot.sites.len(), mounted, "{step}");
        };
        compare(&mut engine, "open");
        for step in [
            "press-second",
            "more-second",
            "press-b-row",
            "more-b-row",
            "press-child",
            "press-1-window",
            "more-1-window",
            "press-second",
        ] {
            let test_id = step.to_owned();
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id }) else {
                panic!("no {step}")
            };
            engine.post(Event::Press { node });
            assert_eq!(engine.run(), Verdict::Accepted, "{step}");
            compare(&mut engine, step);
        }
    }
}

#[test]
fn a_row_opens_pending_only_when_its_key_is_asked() {
    let app = r#"
component App:
  state wanted = ""
  view:
    column:
      for id in ["a", "b"] key=id:
        Row(id=id, active=wanted)

component Row(id: string, active: string):
  resource item = read(id) when active == id as shape string
  view:
    Status(id=id, value=item)

component Status(id: string, value: string):
  view:
    text value testId=`${id}-${pending(value)}`
"#;
    let ids = ["a-true", "b-false"];
    assert_eq!(opening(app, "a", &ids), ids);
    let saved = app.replace("state wanted = \"\"", "state wanted = \"\" persist");
    let ids = ["a-true", "b-true"];
    assert_eq!(opening(&saved, "a", &ids), ids);
}
