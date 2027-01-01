//! Native plans store one body for the long ones that differ only in their operands (LLP 1248).

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::{native_tables::NativeTables, StyleColumn};
use exact_engine_api::{
    Acknowledgement, Answered, Engine, Event, Measurement, Metrics, Question, Reply,
    StyledPlatform, Verdict, Viewport,
};
use exact_plan::collection::{Admission, CollectionPlan};
use exact_plan::{Code, Plan};
use std::collections::BTreeSet;

const HANDLERS: usize = 28;
const BORDERS: usize = 28;
const LEVELS: usize = 18;
const ANSWERS: usize = 2;

/// 60 conditions that read four values of their caller, as a component written out for each of
/// its uses does. No `fn` holds them.
fn arms(caller: usize, of: &str) -> String {
    let arms: Vec<_> = (0..60)
        .map(|arm| {
            format!(
                "(kind.toLowerCase() == \"k{arm}\" && last != \"card-{caller}\" && n > {} ? {of} * {} : {arm})",
                caller + 1,
                caller * 100 + 7
            )
        })
        .collect();
    arms.join(" + ")
}

/// Keyed rows with a handler for each column, a border whose width each box works out, and a
/// component whose argument each caller works out.
fn app() -> String {
    let mut source = String::from(
        r#"source save(id: string) -> string:
  url "https://example.test/{id}"
  method "POST"
component App:
  state n = 3
  state zero = 0
  state kind = "K1"
  state last = ""
  action moved(ticket: number, outcome: string):
    last = `${last} ${ticket} ${outcome}`
  action next:
    kind = `K${n % 60}`
"#,
    );
    for i in 0..ANSWERS {
        source += &format!(
            "  mutation saved{i} as shape string then answered{i}
  action answered{i}:
    n = ({}) % 89
    last = `a{i} ${{last}}`
",
            arms(i, "n")
        );
    }
    for i in 0..HANDLERS {
        // The handlers of one shape: each sets state, some rows are refused by a division, one
        // row leaves a request open, and each asks what became of a scroll.
        source += &format!(
            "  action tap{i}(row: string):
    n = ({}) % 97
    last = `t{i} ${{row}}`
    if row == \"send\":
      send saved{} = save(\"s{i}\")
    if row == \"refuse\":
      n = {i} / zero
    scrollIntoView(\"box-{i}\", then=moved({i}))
",
            arms(i, "n"),
            i % ANSWERS
        );
    }
    source += "  view:\n    column:\n      button \"next\" press=next testId=\"next\"\n";
    source += "      text `${n} ${kind} ${last}` testId=\"state\"\n";
    source += "      for row in [\"plain\", \"send\", \"refuse\"] key=row:\n        row:\n";
    for i in 0..HANDLERS {
        source += &format!("          button \"{i}\" press=tap{i}(row) testId=`tap{i}-${{row}}`\n");
    }
    for i in 0..BORDERS {
        source += &format!(
            "      box id=\"box-{i}\" border-color=\"black\" border-width=(({}) % 5 + 1)\n",
            arms(i, "2")
        );
    }
    for i in 0..LEVELS {
        source += &format!("      Meter(level=({}))\n", arms(i, "3"));
    }
    source += "component Meter(level: number):\n  view:\n    text `${level}`\n";
    source
}

const NOTES: usize = 6;

/// The same app with notes kept on the device, which writes with a long title add.
fn with_notes() -> String {
    let notes: String = (0..NOTES)
        .map(|i| {
            let title = arms(i, "4");
            format!("  action note{i}:\n    write notes.add(Note(title=`${{{title}}}`))\n")
        })
        .collect();
    let presses: String = (0..NOTES)
        .map(|i| format!("      button \"Note {i}\" press=note{i} testId=\"note{i}\"\n"))
        .collect();
    let head = "type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
";
    let list = "      list virtualized=true height=384 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
";
    let app = app().replacen(
        "  view:\n    column:\n",
        &format!("{notes}  view:\n    column:\n"),
        1,
    );
    app.replacen("component App", &format!("{head}component App"), 1)
        .replacen(
            "component Meter",
            &format!("{presses}{list}component Meter"),
            1,
        )
}

/// Compiles with the 8 MiB that the compiler's programs have: the sums of 60 arms are deep.
fn compiled(target: &str, source: &str) -> contract::PortCompiled {
    let path = super::control_roles::app("", "", source);
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn_scoped(scope, || {
                contract::compile_path_ported_for_target(&path, target).unwrap()
            })
            .unwrap()
            .join()
            .unwrap()
    })
}

fn for_target(target: &str, source: &str) -> Plan {
    match compiled(target, source) {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(_) => panic!("no collection was declared"),
    }
}

/// The plan with each body in full, as every plan was stored before.
fn in_full(plan: &Plan) -> Plan {
    let mut plan = plan.clone();
    plan.code_mut();
    assert!(!plan.shares_code_shapes());
    plan
}

/// The distinct bodies of at least 1 KiB.
fn long_bodies(plan: &Plan) -> usize {
    let mut long = BTreeSet::new();
    plan.each_code(&mut |c: Code| {
        if c.len >= 1024 {
            long.insert(plan.read_code_at(c).0.to_vec());
        }
    });
    long.len()
}

#[test]
fn a_native_plan_stores_a_repeated_body_once() {
    let source = app();
    for target in ["ios", "android", "macos", "linux", "windows"] {
        let plan = for_target(target, &source);
        assert!(plan.functions.is_empty(), "no fn repeats here");
        let full = in_full(&plan);
        assert_eq!(long_bodies(&plan), HANDLERS + BORDERS + LEVELS + ANSWERS);
        assert_eq!(plan, full);
        assert_eq!(full.code_stored_len(), full.code_len());
        let (before, after) = (full.code_len(), plan.code_stored_len());
        assert!(after * 5 < before, "{target}: {before} to {after} bytes");
        let (whole, wire) = (full.encode().len(), plan.encode().len());
        assert_eq!(whole - wire, before - after - 4, "{target}");
    }
    assert!(!for_target("web", &source).shares_code_shapes());
}

#[test]
fn an_app_with_a_collection_stores_a_repeated_body_once() {
    let source = with_notes();
    for target in ["ios", "android", "macos", "linux", "windows"] {
        let contract::PortCompiled::Collection(app) = compiled(target, &source) else {
            panic!("a collection was declared");
        };
        let (plan, declaration) = (app.plan.plan(), app.plan.declaration());
        assert!(plan.shares_code_shapes(), "{target}");
        let whole = CollectionPlan::encode(&in_full(plan), &[declaration.clone()]).unwrap();
        let (before, after) = (whole.len(), app.envelope.len());
        assert!(after * 5 < before, "{target}: {before} to {after} bytes");
        let read = |bytes: &[u8]| CollectionPlan::decode(bytes, Admission::Open).unwrap();
        let opened = read(&app.envelope);
        assert!(opened.plan().shares_code_shapes());
        assert_eq!(opened, read(&whole));
        assert_eq!(opened, app.plan);
    }
}

/// A write names its argument by the address it has in a pool that holds each body in full.
/// One that names a part of a body, or no body, is refused in both forms alike.
#[test]
fn a_write_finds_its_argument_among_shared_bodies() {
    let contract::PortCompiled::Collection(app) = compiled("ios", &with_notes()) else {
        panic!("a collection was declared");
    };
    let (plan, full) = (app.plan.plan(), in_full(app.plan.plan()));
    let sites = &app.plan.declaration().sites;
    assert_eq!(sites.len(), NOTES);
    let shapes: BTreeSet<_> = (sites.iter())
        .map(|site| plan.code_shape(site.argument).unwrap().offset)
        .collect();
    assert_eq!(shapes.len(), 1, "the titles have one shape");
    let end = plan.code_len() as u32;
    let mut refused = 0;
    for (i, site) in sites.iter().enumerate() {
        let Code { offset, len } = site.argument;
        for (offset, len) in [
            (offset, len),
            (offset, len - 1),
            (offset + 1, len - 1),
            (offset, len + 1),
            (end - 1, 1),
            (end, len),
            (u32::MAX, len),
            (plan.derives.first().map_or(0, |d| d.body.offset), 1),
            (sites[(i + 1) % NOTES].argument.offset, len),
        ] {
            let mut declaration = app.plan.declaration().clone();
            declaration.sites[i].argument = Code { offset, len };
            let encode = |plan| CollectionPlan::encode(plan, &[declaration.clone()]).map(drop);
            let expected = encode(&full);
            refused += usize::from(expected.is_err());
            assert_eq!(
                format!("{:?}", encode(plan)),
                format!("{expected:?}"),
                "site {i} at {offset} for {len}"
            );
        }
    }
    assert_eq!(refused, 7 * NOTES);
}

struct Fixed;

impl StyledPlatform for Fixed {
    fn measure(&self, _: &Measurement<'_>) -> Metrics {
        Metrics::new(20., 10., 8.)
    }
}

/// An engine with the tables of the iOS host.
fn engine(plan: &Plan) -> CoreEngine {
    let plan = Plan::decode(&plan.encode()).unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 320.,
            height: 640.,
            font: 16.,
        },
        platform: Box::new(Fixed),
        column: StyleColumn::Ios,
    };
    let mut links = exact_core_link::development(&plan, StyleColumn::Ios, false);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::selected(&plan, 4, host, links).unwrap();
    engine.open("/").unwrap();
    engine
}

/// Everything a host would draw next, acknowledged. Each engine has a generation of its own.
fn drawn(engine: &mut CoreEngine) -> String {
    let mut out = String::new();
    while let Some(mut revision) = engine.take_revision().unwrap() {
        let h = revision.header;
        let shown = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
        revision.header.generation = 0;
        out += &format!("{revision:?}");
    }
    out
}

/// What a press leads to: its verdict, the commands to the host, the answer to a request and what is
/// drawn.
fn press(engine: &mut CoreEngine, id: &str) -> String {
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() }) else {
        panic!("missing {id}");
    };
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    let mut out = format!("{:?}", engine.run());
    out += &format!(" {:?} {}", engine.take_host_commands(), drawn(engine));
    // The answer to a request runs the action after its `then`.
    for request in engine.take_work() {
        let reply = Reply::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: b"\"done\"".to_vec(),
        };
        let verdict = engine.deliver(&request.capability, reply);
        assert_eq!(verdict, Verdict::Accepted);
        out += &format!("{:?} {}", engine.run(), drawn(engine));
    }
    out
}

#[test]
fn every_action_of_a_shared_body_answers_as_the_body_in_full() {
    let plan = for_target("ios", &app());
    assert!(plan.shares_code_shapes());
    let (mut shared, mut whole) = (engine(&plan), engine(&in_full(&plan)));
    assert_eq!(drawn(&mut shared), drawn(&mut whole));
    let (mut values, mut refused) = (BTreeSet::new(), 0);
    for i in 0..HANDLERS {
        for row in ["plain", "send", "refuse"] {
            for id in ["next".to_owned(), format!("tap{i}-{row}")] {
                let seen = press(&mut whole, &id);
                assert_eq!(press(&mut shared, &id), seen, "{id}");
                refused += usize::from(!seen.starts_with("Accepted"));
            }
            for slot in ["n", "kind", "last"] {
                let value = whole.slot_by_name(slot);
                assert_eq!(shared.slot_by_name(slot), value, "tap{i} {row}");
                values.insert(format!("{value:?}"));
            }
        }
    }
    assert!(values.len() > 100, "{values:?}");
    assert_eq!(refused, HANDLERS);
}
