//! A large public record (Grow a Garden's whole backpack, diary 004 limit 2):
//! a change to one small field re-encodes only that field, and the journal
//! keeps a bounded line for a large one.
use exact_game::*;

struct Empty;
impl Game for Empty {
    type Args = ();
    const ID: &'static str = "published";
    fn setup(_: &mut World, _: &()) {}
    fn tick(_: &mut World, _: &Input, _: &()) {}
}
#[derive(Default, Data, Clone)]
struct Fruit {
    id: u32,
    label: String,
    weight: f64,
    value: u32,
    mutated: bool,
}
#[derive(Default, Data)]
struct Hud {
    status: String,
    backpack: Vec<Fruit>,
}
fn backpack(n: u32) -> Vec<Fruit> {
    (0..n)
        .map(|id| Fruit {
            id,
            label: format!("Golden carrot {id}"),
            weight: 1.25 + id as f64 / 7.0,
            value: 30 + id % 17,
            mutated: id % 5 == 0,
        })
        .collect()
}

#[test]
fn unchanged_nan_is_published_once_across_ticks() {
    #[derive(Default, Data)]
    struct AccuracyHud {
        record_accuracy: f32,
    }
    struct Accuracy;
    impl Game for Accuracy {
        type Args = ();
        const ID: &'static str = "nan-publication";
        const HZ: u32 = 100;
        fn setup(_: &mut World, _: &()) {}
        fn tick(w: &mut World, _: &Input, _: &()) {
            let (hits, shots) = (0.0f32, 0.0f32);
            w.publish("accuracy", hits / shots);
            w.publish_record(&AccuracyHud {
                record_accuracy: hits / shots,
            });
            w.publish("steady", 1.0);
        }
    }
    let mut sim = Sim::<Accuracy>::new(()).unwrap();
    sim.take_published();
    let mut deliveries = Vec::new();
    for _ in 0..10 {
        assert_eq!(sim.run(10.0), 1);
        if let Some(record) = sim.take_published() {
            deliveries.push(record);
        }
    }
    let journal = sim.world().journal();
    let count = |key| {
        journal
            .iter()
            .filter(|event| event.line.contains(&format!("publish {key}:")))
            .count()
    };
    assert_eq!(
        (
            count("accuracy"),
            count("record_accuracy"),
            deliveries.len()
        ),
        (1, 1, 1)
    );
    assert_eq!(count("steady"), 1);
    assert_eq!(
        deliveries,
        [r#"{"accuracy":null,"record_accuracy":null,"steady":1}"#]
    );
}

#[test]
fn publication_journal_uses_delivered_json() {
    let mut sim = Sim::<Empty>::new(()).unwrap();
    for (value, json) in [
        (Value::Number(f64::NAN), "null"),
        (Value::Number(f64::INFINITY), "null"),
        (Value::Number(f64::NEG_INFINITY), "null"),
        (Value::Number(-0.0), "-0"),
        (Value::Number(1.23456789), "1.23456789"),
        (Value::str("quote \"\n"), r#""quote \"\n""#),
        (
            Value::record(vec![Value::Number(f64::NAN), Value::Bool(true)]),
            "[null,true]",
        ),
    ] {
        sim.world().publish("value", value);
        assert_eq!(sim.take_published(), Some(format!("{{\"value\":{json}}}")));
        let journal = sim.world().journal();
        assert!(
            journal
                .last()
                .unwrap()
                .line
                .ends_with(&format!("publish value: {json}")),
            "{}",
            journal.last().unwrap().line
        );
    }
    #[derive(Default, Data)]
    struct Readings {
        reading: Option<f64>,
        values: Vec<f32>,
    }
    #[derive(Default, Data)]
    struct Nested {
        metrics: Readings,
    }
    sim.world().publish_record(&Nested {
        metrics: Readings {
            reading: Some(f64::NAN),
            values: vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.125],
        },
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"metrics":{"reading":null,"values":[null,null,null,0.125]},"value":[null,true]}"#)
    );
    assert!(sim
        .world()
        .journal()
        .last()
        .unwrap()
        .line
        .ends_with(r#"publish metrics: {"reading":null,"values":[null,null,null,0.125]}"#));
}

#[test]
fn publication_compares_numeric_bits_with_canonical_nan_recursively() {
    #[derive(Default, Data)]
    struct Readings {
        values: Vec<Option<f64>>,
    }
    #[derive(Default, Data)]
    struct Nested {
        metrics: Readings,
    }
    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.take_published();
    for (index, (number, changed)) in [
        (f64::NAN, true),
        (f64::from_bits(0x7ff0_0000_0000_0001), false),
        (f64::from_bits(0xfff8_0000_0000_0042), false),
        (f64::INFINITY, true),
        (f64::INFINITY, false),
        (f64::NEG_INFINITY, true),
        (f64::NEG_INFINITY, false),
        (1.25, true),
        (1.25, false),
        (1.25000001, true),
        (0.0, true),
        (-0.0, true),
        (-0.0, false),
        (f64::NAN, true),
        (f64::from_bits(0x7ff8_0000_0000_0042), false),
    ]
    .into_iter()
    .enumerate()
    {
        let epoch = sim.world().mutation_epoch();
        let journal = sim.world().journal_next();
        sim.world().publish("scalar", number);
        sim.world().publish_record(&Nested {
            metrics: Readings {
                values: vec![Some(number)],
            },
        });
        sim.world().publish(
            "positional",
            Value::record(vec![Value::list(vec![Value::Option(Some(
                std::rc::Rc::new(Value::Number(number)),
            ))])]),
        );
        assert_eq!(sim.take_published().is_some(), changed, "sample {index}");
        assert_eq!(
            sim.world().mutation_epoch() != epoch,
            changed,
            "sample {index}"
        );
        assert_eq!(
            sim.world().journal_next() - journal,
            if changed { 3 } else { 0 },
            "sample {index}"
        );
        if index == 0 {
            let saved = sim.save().unwrap();
            sim.restore(&saved).unwrap();
            assert!(sim.take_published().is_some());
        }
    }
}

#[test]
fn a_large_field_is_journaled_bounded_and_the_record_stays_exact() {
    let mut sim = Sim::<Empty>::new(()).unwrap();
    let hud = Hud {
        status: "day 1".into(),
        backpack: backpack(2_000),
    };
    sim.world().publish_record(&hud);
    let whole = sim.take_published().unwrap();
    assert!(whole.len() > 100_000, "{}", whole.len());
    assert!(whole.ends_with(r#"],"status":"day 1"}"#));
    let line = sim
        .world()
        .journal()
        .into_iter()
        .map(|e| e.line)
        .find(|l| l.contains("publish backpack:"))
        .unwrap();
    assert!(line.len() < 4_200, "journal line is {} bytes", line.len());
    assert!(line.ends_with(" bytes)"), "{}", &line[line.len() - 40..]);
    // One small field changes: the record is the old one with it replaced.
    sim.world().publish_record(&Hud {
        status: "day 2".into(),
        ..hud
    });
    let next = sim.take_published().unwrap();
    assert_eq!(next, whole.replace("day 1", "day 2"));
    // A save and restore carry the same record.
    let saved = sim.save().unwrap();
    let mut restored = Sim::<Empty>::new(()).unwrap();
    restored.restore(&saved).unwrap();
    assert_eq!(restored.take_published().as_deref(), Some(next.as_str()));
}

/// `cargo test --release -p exact-game --test published -- --ignored --nocapture`:
/// the garden's 69,327-fruit backpack (~6.4 MB) published beside a status
/// line that changes once a garden second; the time to take the record after
/// one status change.
#[test]
#[ignore = "measurement"]
fn status_change_beside_a_whole_backpack() {
    let mut sim = Sim::<Empty>::new(()).unwrap();
    let rows = backpack(69_327);
    sim.world().publish_record(&Hud {
        status: "t=0".into(),
        backpack: rows.clone(),
    });
    let bytes = sim.take_published().unwrap().len();
    let rounds = 20;
    let start = std::time::Instant::now();
    for i in 1..=rounds {
        sim.world().publish("status", format!("t={i}").as_str());
        assert!(sim.take_published().is_some());
    }
    let per = start.elapsed().as_secs_f64() * 1e3 / rounds as f64;
    println!("record {bytes} bytes: {per:.2} ms per status change");
}

/// `presented` is the host's member of the canvas's record (LLP 1009 D9).
#[test]
#[should_panic(expected = "`presented` is the host's field")]
fn presented_is_the_hosts_name() {
    World::new(60, 0).publish("presented", true);
}

#[test]
#[should_panic(expected = "`presented` is the host's field")]
fn a_record_cannot_carry_presented_either() {
    #[derive(Default, Data)]
    struct Shown {
        presented: bool,
    }
    World::new(60, 0).publish_record(&Shown::default());
}

#[test]
fn top_level_records_merge_keys_and_journal_in_sorted_order() {
    #[derive(Default, Data)]
    struct First {
        zeta: u32,
        alpha: u32,
        middle: u32,
    }
    #[derive(Default, Data)]
    struct Second {
        beta: String,
    }
    #[derive(Default, Data)]
    struct NestedPresented {
        presented: bool,
    }
    #[derive(Default, Data)]
    struct Outer {
        inner: NestedPresented,
    }

    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.take_published();
    let start = sim.world().journal().len();
    sim.world().publish_record(&First {
        zeta: 3,
        alpha: 1,
        middle: 2,
    });
    let lines: Vec<_> = sim.world().journal()[start..]
        .iter()
        .map(|e| e.line.clone())
        .collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].ends_with("publish alpha: 1"), "{}", lines[0]);
    assert!(lines[1].ends_with("publish middle: 2"), "{}", lines[1]);
    assert!(lines[2].ends_with("publish zeta: 3"), "{}", lines[2]);
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"alpha":1,"middle":2,"zeta":3}"#)
    );

    // Publishing a disjoint record keeps previously published top-level keys.
    sim.world().publish_record(&Second {
        beta: "kept".into(),
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"alpha":1,"beta":"kept","middle":2,"zeta":3}"#)
    );

    // `presented` is reserved only at top level, not inside nested records.
    sim.world().publish_record(&Outer {
        inner: NestedPresented { presented: true },
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"alpha":1,"beta":"kept","inner":{"presented":true},"middle":2,"zeta":3}"#)
    );
}

#[test]
fn nested_collections_options_bulk_and_type_changes_diff_accurately() {
    use std::collections::BTreeMap;
    use std::rc::Rc;

    #[derive(Default, Data)]
    struct MapHud {
        items: BTreeMap<String, u32>,
        list: Vec<Fruit>,
        opt: Option<Option<u32>>,
        bytes: Vec<u8>,
        floats: Vec<f32>,
    }

    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.take_published();

    let mut items = BTreeMap::new();
    items.insert("a".into(), 1);
    items.insert("b".into(), 2);
    let mut hud = MapHud {
        items,
        list: backpack(4),
        opt: Some(None),
        bytes: vec![1, 2, 3],
        floats: vec![0.0, -0.0, f32::NAN],
    };
    sim.world().publish_record(&hud);
    assert!(sim.take_published().is_some());

    // Identical republish produces nothing.
    sim.world().publish_record(&hud);
    assert!(sim.take_published().is_none());

    // Removing a key from a nested map must publish.
    hud.items.remove("b");
    sim.world().publish_record(&hud);
    let json = sim.take_published().unwrap();
    assert!(json.contains(r#""items":{"a":1}"#), "{json}");

    // Adding a key to a nested map must publish.
    hud.items.insert("c".into(), 3);
    sim.world().publish_record(&hud);
    let json = sim.take_published().unwrap();
    assert!(json.contains(r#""items":{"a":1,"c":3}"#), "{json}");

    // Emptying a nested map must publish.
    hud.items.clear();
    sim.world().publish_record(&hud);
    let json = sim.take_published().unwrap();
    assert!(json.contains(r#""items":{}"#), "{json}");

    // Growing and shrinking a nested list, and mutating a deep late element.
    hud.list.push(Fruit {
        id: 99,
        label: "star".into(),
        weight: 9.5,
        value: 500,
        mutated: true,
    });
    sim.world().publish_record(&hud);
    assert!(sim.take_published().unwrap().contains(r#""id":99"#));

    hud.list.last_mut().unwrap().mutated = false;
    sim.world().publish_record(&hud);
    assert!(sim
        .take_published()
        .unwrap()
        .contains(r#""id":99,"label":"star","mutated":false"#));

    hud.list.truncate(2);
    sim.world().publish_record(&hud);
    let json = sim.take_published().unwrap();
    assert!(!json.contains(r#""id":2"#), "{json}");

    hud.list.clear();
    sim.world().publish_record(&hud);
    assert!(sim.take_published().unwrap().contains(r#""list":[]"#));

    // Nested Option<Option<u32>> transitions.
    hud.opt = Some(Some(7));
    sim.world().publish_record(&hud);
    assert!(sim.take_published().unwrap().contains(r#""opt":7"#));
    hud.opt = Some(None);
    sim.world().publish_record(&hud);
    assert!(sim.take_published().unwrap().contains(r#""opt":null"#));
    hud.opt = None;
    sim.world().publish_record(&hud);
    assert!(sim.take_published().unwrap().contains(r#""opt":null"#));
    sim.world().publish_record(&hud);
    assert!(sim.take_published().is_none());

    // Bulk numeric vector sign and value changes.
    hud.floats[0] = -0.0;
    sim.world().publish_record(&hud);
    assert!(sim
        .take_published()
        .unwrap()
        .contains(r#""floats":[-0,-0,null]"#));
    hud.bytes.push(4);
    sim.world().publish_record(&hud);
    assert!(sim
        .take_published()
        .unwrap()
        .contains(r#""bytes":[1,2,3,4]"#));

    // Stored::Unit vs Stored::Option(None) are distinct saved variants despite identical JSON.
    #[derive(Default, Data)]
    struct AsUnit {
        slot: (),
    }
    #[derive(Default, Data)]
    struct AsOpt {
        slot: Option<u32>,
    }
    sim.world().publish_record(&AsUnit { slot: () });
    assert!(sim.take_published().is_some());
    sim.world().publish_record(&AsOpt { slot: None });
    assert!(
        sim.take_published().is_some(),
        "Unit -> Option(None) must update stored variant"
    );
    sim.world().publish_record(&AsUnit { slot: () });
    assert!(
        sim.take_published().is_some(),
        "Option(None) -> Unit must update stored variant"
    );

    // Stored::Record (from Value::record) vs Stored::List (from Vec) are distinct.
    #[derive(Default, Data)]
    struct AsList {
        pair: Vec<u32>,
    }
    sim.world().publish(
        "pair",
        Value::record(vec![Value::Number(1.0), Value::Number(2.0)]),
    );
    assert!(sim.take_published().is_some());
    sim.world().publish_record(&AsList { pair: vec![1, 2] });
    assert!(
        sim.take_published().is_some(),
        "Record -> List must update stored variant"
    );
    sim.world().publish_record(&AsList { pair: vec![1, 2] });
    assert!(sim.take_published().is_none());

    // Matching an already-stored Option(Some(Unit)) must still refuse Some(()).
    #[derive(Default, Data)]
    struct OptUnit {
        unit_opt: Option<()>,
    }
    sim.world()
        .publish("unit_opt", Value::Option(Some(Rc::new(Value::Unit))));
    assert!(sim.take_published().is_some());
    let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sim.world().publish_record(&OptUnit { unit_opt: Some(()) });
    }))
    .unwrap_err();
    let msg = err
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| err.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("");
    assert!(msg.contains("Some(())"), "{msg}");
}

#[test]
fn duplicate_keys_deep_nesting_and_wide_objects_match_record_semantics() {
    #[derive(Default)]
    struct TopPairs(Vec<(&'static str, u32)>);
    impl Data for TopPairs {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            for &(k, v) in &self.0 {
                w.field(k);
                v.write(w);
            }
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct NestedPairs {
        box_key: &'static str,
        entries: Vec<(String, Vec<u32>)>,
    }
    impl Data for NestedPairs {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field(self.box_key);
            w.begin_struct();
            for (k, v) in &self.entries {
                w.field(k);
                v.write(w);
            }
            w.end_struct();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }

    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.take_published();

    // Top-level duplicate keys: last value wins, published once.
    sim.world()
        .publish_record(&TopPairs(vec![("a", 1), ("a", 2)]));
    assert_eq!(sim.take_published().as_deref(), Some(r#"{"a":2}"#));

    // Self-canceling top-level duplicate keys leave state, epoch and journal untouched.
    let epoch = sim.world().mutation_epoch();
    let journal = sim.world().journal_next();
    sim.world()
        .publish_record(&TopPairs(vec![("a", 99), ("a", 2)]));
    assert!(sim.take_published().is_none());
    assert_eq!(sim.world().mutation_epoch(), epoch);
    assert_eq!(sim.world().journal_next(), journal);

    // Nested duplicate key omitting sibling "b" must NOT falsely match {"a":[1,2],"b":[3]}.
    sim.world().publish_record(&NestedPairs {
        box_key: "obj",
        entries: vec![("a".into(), vec![1, 2]), ("b".into(), vec![3])],
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"a":2,"obj":{"a":[1,2],"b":[3]}}"#)
    );
    sim.world().publish_record(&NestedPairs {
        box_key: "obj",
        entries: vec![("a".into(), vec![1, 2]), ("a".into(), vec![1, 2])],
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"a":2,"obj":{"a":[1,2]}}"#)
    );

    // Nested self-canceling duplicate key must NOT emit a change.
    let epoch = sim.world().mutation_epoch();
    let journal = sim.world().journal_next();
    sim.world().publish_record(&NestedPairs {
        box_key: "obj",
        entries: vec![("a".into(), vec![9, 9]), ("a".into(), vec![1, 2])],
    });
    assert!(sim.take_published().is_none());
    assert_eq!(sim.world().mutation_epoch(), epoch);
    assert_eq!(sim.world().journal_next(), journal);

    // Nested duplicate key diverging after first occurrence matched.
    sim.world().publish_record(&NestedPairs {
        box_key: "obj",
        entries: vec![
            ("a".into(), vec![1, 2]),
            ("a".into(), vec![1, 9]),
            ("b".into(), vec![3]),
        ],
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"a":2,"obj":{"a":[1,9],"b":[3]}}"#)
    );

    // Wide unsorted nested object (> 128 keys) exercises the BTreeSet fallback.
    let wide_entries: Vec<_> = (0..140u32)
        .rev()
        .map(|i| (format!("k{i:03}"), vec![i]))
        .collect();
    sim.world().publish_record(&NestedPairs {
        box_key: "wide",
        entries: wide_entries.clone(),
    });
    assert!(sim.take_published().is_some());
    sim.world().publish_record(&NestedPairs {
        box_key: "wide",
        entries: wide_entries.clone(),
    });
    assert!(sim.take_published().is_none());

    // Duplicate replacing a missing key in a >128-key object must still be detected.
    let mut dup_missing = wide_entries.clone();
    dup_missing[0] = dup_missing[1].clone();
    sim.world().publish_record(&NestedPairs {
        box_key: "wide",
        entries: dup_missing,
    });
    assert!(sim.take_published().is_some());

    // Deep nesting beyond inline frame capacity (40 > 32) both unchanged and mutated.
    #[derive(Default)]
    struct Deep {
        depth: usize,
        leaf: u32,
    }
    impl Data for Deep {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("deep");
            for _ in 0..self.depth {
                w.begin_struct();
                w.field("n");
            }
            self.leaf.write(w);
            for _ in 0..self.depth {
                w.end_struct();
            }
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    sim.world().publish_record(&Deep { depth: 40, leaf: 1 });
    assert!(sim.take_published().is_some());
    sim.world().publish_record(&Deep { depth: 40, leaf: 1 });
    assert!(sim.take_published().is_none());
    sim.world().publish_record(&Deep { depth: 40, leaf: 2 });
    assert!(sim.take_published().unwrap().contains(":2}"));
}

#[test]
fn publish_record_rejects_invalid_inputs_atomically() {
    #[derive(Default, Data)]
    enum Choice {
        #[default]
        A,
    }
    #[derive(Default, Data)]
    struct Tuple(u32);
    #[derive(Default)]
    struct Noop;
    impl Data for Noop {
        fn write(&self, _: &mut dyn Writer) {}
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    #[derive(Default)]
    struct Unclosed;
    impl Data for Unclosed {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("alpha");
            999u32.write(w);
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    #[derive(Default, Data)]
    struct ValidBase {
        alpha: u32,
    }
    #[derive(Default, Data)]
    struct BadEnum {
        alpha: u32,
        beta: Choice,
    }
    #[derive(Default, Data)]
    struct BadSomeUnit {
        alpha: u32,
        beta: Option<()>,
    }
    #[derive(Default, Data)]
    struct BadRange {
        alpha: u32,
        beta: u64,
    }
    #[derive(Default, Data)]
    struct BadPresented {
        alpha: u32,
        presented: bool,
    }

    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.world().publish_record(&ValidBase { alpha: 1 });
    assert_eq!(sim.take_published().as_deref(), Some(r#"{"alpha":1}"#));

    let check_atomic = |sim: &mut Sim<Empty>, expected: &str, f: &dyn Fn(&World)| {
        let epoch = sim.world().mutation_epoch();
        let journal = sim.world().journal_next();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(sim.world())))
            .expect_err(expected);
        let msg = caught
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| caught.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("");
        assert!(msg.contains(expected), "expected `{expected}`, got `{msg}`");
        assert!(sim.take_published().is_none(), "must not mark pending");
        assert_eq!(sim.world().published("alpha"), Some(Value::Number(1.0)));
        assert_eq!(sim.world().mutation_epoch(), epoch);
        assert_eq!(sim.world().journal_next(), journal);
    };

    check_atomic(
        &mut sim,
        "publish_record expects ordinary records, not enum variants",
        &|w| {
            w.publish_record(&BadEnum {
                alpha: 99,
                beta: Choice::A,
            });
        },
    );
    check_atomic(
        &mut sim,
        "publish_record: Some(()) is ambiguous with None in Contract JSON",
        &|w| {
            w.publish_record(&BadSomeUnit {
                alpha: 99,
                beta: Some(()),
            });
        },
    );
    check_atomic(
        &mut sim,
        "publish_record: integer outside Contract safe range",
        &|w| {
            w.publish_record(&BadRange {
                alpha: 99,
                beta: u64::MAX,
            });
        },
    );
    check_atomic(&mut sim, "`presented` is the host's field", &|w| {
        w.publish_record(&BadPresented {
            alpha: 99,
            presented: true,
        });
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&42u32);
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&());
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&vec![1u32, 2]);
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&None::<u32>);
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&Tuple(1));
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&Noop);
    });
    check_atomic(&mut sim, "publish_record expects a named record", &|w| {
        w.publish_record(&Unclosed);
    });
    check_atomic(
        &mut sim,
        "publish_record: integer outside Contract safe range",
        &|w| {
            w.publish_record(&u64::MAX);
        },
    );
    check_atomic(
        &mut sim,
        "publish_record: Some(()) is ambiguous with None in Contract JSON",
        &|w| {
            w.publish_record(&Some(()));
        },
    );
    check_atomic(
        &mut sim,
        "publish_record: Some(()) is ambiguous with None in Contract JSON",
        &|w| {
            w.publish_record(&Some(Some(())));
        },
    );
    check_atomic(
        &mut sim,
        "publish_record expects ordinary records, not enum variants",
        &|w| {
            w.publish_record(&Choice::A);
        },
    );
}

#[test]
fn publish_record_stays_deterministic_under_paranoid_rebuilds() {
    #[derive(Default, Data)]
    struct TickHud {
        phase: String,
        score: u32,
        bag: Vec<Fruit>,
    }
    struct Publishing;
    impl Game for Publishing {
        type Args = ();
        const ID: &'static str = "publish-determinism";
        const HZ: u32 = 60;
        fn setup(w: &mut World, _: &()) {
            w.publish_record(&TickHud {
                phase: "start".into(),
                score: 0,
                bag: backpack(12),
            });
        }
        fn tick(w: &mut World, _: &Input, _: &()) {
            let t = w.tick();
            let mut bag = backpack(12);
            if t >= 20 {
                bag[5].value += (t / 10) as u32;
            }
            w.publish_record(&TickHud {
                phase: if t < 15 { "early" } else { "late" }.into(),
                score: (t / 5) as u32,
                bag,
            });
        }
    }

    let mut plain = Sim::<Publishing>::new(()).unwrap();
    let mut paranoid = Sim::<Publishing>::new(()).unwrap().paranoid(Paranoid::Save);
    plain.run(1000.0);
    paranoid.run(1000.0);
    assert_eq!(plain.world().hash(), paranoid.world().hash());
    assert_eq!(plain.save().unwrap(), paranoid.save().unwrap());
    assert_eq!(plain.take_published(), paranoid.take_published());
}

#[test]
fn inaccurate_seq_hints_multi_root_option_overwrites_and_deep_replacements() {
    #[derive(Default)]
    struct HintedSeq {
        hint: usize,
        items: Vec<u32>,
    }
    impl Data for HintedSeq {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("seq");
            w.begin_seq(self.hint);
            for &v in &self.items {
                w.item();
                v.write(w);
            }
            w.end_seq();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }

    let mut sim = Sim::<Empty>::new(()).unwrap();
    sim.take_published();

    // Under-hinted and over-hinted sequences match, diverge, grow and truncate accurately.
    sim.world().publish_record(&HintedSeq {
        hint: 0,
        items: vec![1, 2, 3],
    });
    assert_eq!(sim.take_published().as_deref(), Some(r#"{"seq":[1,2,3]}"#));
    sim.world().publish_record(&HintedSeq {
        hint: 100,
        items: vec![1, 2, 3],
    });
    assert!(sim.take_published().is_none());
    sim.world().publish_record(&HintedSeq {
        hint: 0,
        items: vec![1, 2, 9, 10],
    });
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"seq":[1,2,9,10]}"#)
    );
    sim.world().publish_record(&HintedSeq {
        hint: 100,
        items: vec![1, 2],
    });
    assert_eq!(sim.take_published().as_deref(), Some(r#"{"seq":[1,2]}"#));

    // Multi-root streams: a second complete root overwrites staged changes and `presented`.
    #[derive(Default)]
    struct TwoRoots;
    impl Data for TwoRoots {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("presented");
            true.write(w);
            w.field("first");
            1u32.write(w);
            w.end_struct();
            w.begin_struct();
            w.field("second");
            2u32.write(w);
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    sim.world().publish_record(&TwoRoots);
    assert_eq!(
        sim.take_published().as_deref(),
        Some(r#"{"second":2,"seq":[1,2]}"#)
    );

    // Complete struct root followed by a scalar or unclosed container is refused atomically.
    #[derive(Default)]
    struct StructThenScalar;
    impl Data for StructThenScalar {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("second");
            99u32.write(w);
            w.end_struct();
            w.unit();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    #[derive(Default)]
    struct StructThenUnclosedSeq;
    impl Data for StructThenUnclosedSeq {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("second");
            99u32.write(w);
            w.end_struct();
            w.begin_seq(1);
            1u32.write(w);
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    #[derive(Default)]
    struct StructThenUnclosedStruct;
    impl Data for StructThenUnclosedStruct {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("second");
            99u32.write(w);
            w.end_struct();
            w.begin_struct();
            w.field("second");
            88u32.write(w);
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    for run in [
        (|w: &World| w.publish_record(&StructThenScalar)) as fn(&World),
        |w: &World| w.publish_record(&StructThenUnclosedSeq),
        |w: &World| w.publish_record(&StructThenUnclosedStruct),
    ] {
        let epoch = sim.world().mutation_epoch();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(sim.world()))).is_err()
        );
        assert!(sim.take_published().is_none());
        assert_eq!(sim.world().published("second"), Some(Value::Number(2.0)));
        assert_eq!(sim.world().mutation_epoch(), epoch);
    }

    // Multiple values written inside one option: last value wins and self-canceling writes stay silent.
    #[derive(Default)]
    struct MultiOpt {
        unit_then_bool: bool,
        first: u32,
        second: u32,
    }
    impl Data for MultiOpt {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("opt");
            w.option(true);
            if self.unit_then_bool {
                w.unit();
                true.write(w);
            } else {
                self.first.write(w);
                self.second.write(w);
            }
            w.end_option();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    sim.world().publish_record(&MultiOpt {
        unit_then_bool: true,
        first: 0,
        second: 0,
    });
    assert!(sim.take_published().unwrap().contains(r#""opt":true"#));
    sim.world().publish_record(&MultiOpt {
        unit_then_bool: false,
        first: 5,
        second: 7,
    });
    assert!(sim.take_published().unwrap().contains(r#""opt":7"#));
    let epoch = sim.world().mutation_epoch();
    sim.world().publish_record(&MultiOpt {
        unit_then_bool: false,
        first: 99,
        second: 7,
    });
    assert!(sim.take_published().is_none());
    assert_eq!(sim.world().mutation_epoch(), epoch);

    // Deeper nested replacement (object -> list -> object -> option -> list) plus 64/128 bitset boundary.
    use std::collections::BTreeMap;
    #[derive(Default, Data, Clone)]
    struct Leaf {
        k1: Option<Vec<u32>>,
        k2: String,
    }
    #[derive(Default, Data)]
    struct Tree {
        a: Vec<Leaf>,
        b: BTreeMap<String, u32>,
    }
    #[derive(Default, Data)]
    struct TreeHud {
        tree: Tree,
    }
    let mut b = BTreeMap::new();
    b.insert("x".into(), 10);
    b.insert("y".into(), 20);
    let mut tree = TreeHud {
        tree: Tree {
            a: vec![
                Leaf {
                    k1: Some(vec![1, 2]),
                    k2: "same".into(),
                },
                Leaf {
                    k1: Some(vec![3, 4]),
                    k2: "same".into(),
                },
            ],
            b,
        },
    };
    sim.world().publish_record(&tree);
    assert!(sim.take_published().is_some());
    tree.tree.a[1].k1 = Some(vec![3]);
    tree.tree.b.remove("y");
    sim.world().publish_record(&tree);
    let json = sim.take_published().unwrap();
    assert!(
        json.contains(
            r#""tree":{"a":[{"k1":[1,2],"k2":"same"},{"k1":[3],"k2":"same"}],"b":{"x":10}}"#
        ),
        "{json}"
    );

    // 128-key out-of-order object spanning both u64 bitset words (indices 0..64 and 64..128).
    #[derive(Default)]
    struct Bitset128(Vec<(String, u32)>);
    impl Data for Bitset128 {
        fn write(&self, w: &mut dyn Writer) {
            w.begin_struct();
            w.field("b128");
            w.begin_struct();
            for (k, v) in &self.0 {
                w.field(k);
                v.write(w);
            }
            w.end_struct();
            w.end_struct();
        }
        fn read(&mut self, _: &mut dyn Reader) -> Result<(), DataError> {
            Ok(())
        }
    }
    let mut entries: Vec<_> = (0..128u32).rev().map(|i| (format!("k{i:03}"), i)).collect();
    sim.world().publish_record(&Bitset128(entries.clone()));
    assert!(sim.take_published().is_some());
    sim.world().publish_record(&Bitset128(entries.clone()));
    assert!(sim.take_published().is_none());
    // Replace key 64 (start of second u64 word) with a duplicate of key 63 (end of first u64 word).
    entries[63] = entries[64].clone();
    sim.world().publish_record(&Bitset128(entries));
    let json = sim.take_published().unwrap();
    assert!(!json.contains(r#""k064":"#), "{json}");
    assert!(json.contains(r#""k063":63"#), "{json}");
}
