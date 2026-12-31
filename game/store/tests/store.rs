//! The store on its own: pages of both sizes, rows that own what they hold, the
//! pool, queries and their filters, and counting that a release build compiles out.

use exact_game_data::{fnv1a, Data, DecodeError, Reader, Shape, Writer};
use exact_game_store::*;
use std::rc::Rc;

const LIST: ListId = ListId(1);

/// Declares a test component by hand, as `components!` would.
macro_rules! component {
    ($ty:ident, $index:expr) => {
        impl Component for $ty {
            const ID: u64 = fnv1a(stringify!($ty).as_bytes());
            const LIST: ListId = LIST;
            const INDEX: u32 = $index;
            const CLASS: Class = Class::Saved;
            const LISTED: Listed = Listed::by_the_list_macro();
        }
        impl Stored for $ty {}
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place(u32);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Speed(f32);

/// A row that owns an allocation and shares a count of the rows alive.
#[derive(Clone, Debug)]
struct Name(String, #[allow(dead_code)] Rc<()>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Flag;

component!(Place, 0);
component!(Speed, 1);
component!(Name, 2);
component!(Flag, 3);

macro_rules! data {
    ($ty:ident, $of:ty, $shape:ident) => {
        impl Data for $ty {
            fn encode(&self, w: &mut Writer) {
                self.0.encode(w);
            }
            fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
                <$of>::decode(r).map(Self)
            }
            fn shape() -> Shape {
                Shape::$shape
            }
        }
    };
}

data!(Place, u32, U32);
data!(Speed, f32, F32);

impl Data for Name {
    fn encode(&self, w: &mut Writer) {
        w.str(&self.0);
    }
    fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        Ok(Name(r.str()?.to_owned(), Rc::new(())))
    }
    fn shape() -> Shape {
        Shape::Str(exact_game_data::Cap::NONE)
    }
}

impl Data for Flag {
    fn encode(&self, _: &mut Writer) {}
    fn decode(_: &mut Reader) -> Result<Self, DecodeError> {
        Ok(Flag)
    }
    fn shape() -> Shape {
        <()>::shape()
    }
}

fn store(rows: usize) -> Store {
    let kinds = vec![
        Kind::saved::<Place>(Place::ID, "Place", rows),
        Kind::saved::<Speed>(Speed::ID, "Speed", rows),
        Kind::saved_owned::<Name>(Name::ID, "Name", rows),
        Kind::saved::<Flag>(Flag::ID, "Flag", rows),
    ];
    Store::new(rows, vec![(LIST, kinds)])
}

/// The two sizes of the laws that count work by the row, in pages of 64 rows.
#[cfg(debug_assertions)]
const COUNTED: [u32; 2] = [64, if cfg!(miri) { 128 } else { 512 }];

#[test]
fn a_query_joins_filters_and_takes_options_in_entity_order_at_both_page_sizes() {
    let n = if cfg!(miri) { 200u32 } else { 1_300 };
    for rows in [64, 512] {
        let mut s = store(rows);
        let entities: Vec<Entity> = (0..n).map(|i| s.spawn(Place(i))).collect();
        for (i, entity) in entities.iter().enumerate() {
            if i % 3 == 0 {
                s.insert(*entity, Speed(i as f32));
            }
            if i % 5 == 0 {
                s.insert(*entity, Flag);
            }
        }
        let joined: Vec<u32> = s
            .query::<(&Place, &Speed)>()
            .iter()
            .map(|(e, _)| e.index)
            .collect();
        assert_eq!(
            joined,
            (0..n).filter(|i| i % 3 == 0).collect::<Vec<_>>(),
            "{rows}"
        );
        let with = s
            .query::<&Place>()
            .with::<Flag>()
            .without::<Speed>()
            .iter()
            .count();
        assert_eq!(with, (0..n).filter(|i| i % 5 == 0 && i % 3 != 0).count());
        // The loops over pages visit the rows the iterator yields, in its order.
        let mut each = Vec::new();
        s.query::<(&Place, &Speed)>()
            .for_each(|(place, _)| each.push(place.0));
        assert_eq!(each, joined, "{rows}");
        let mut filtered = Vec::new();
        s.query::<(&Place, Option<&Speed>)>()
            .with::<Flag>()
            .for_each_entity(|entity, (_, speed)| filtered.push((entity, speed.is_some())));
        let by_iter: Vec<(Entity, bool)> = s
            .query::<(&Place, Option<&Speed>)>()
            .with::<Flag>()
            .iter()
            .map(|(entity, (_, speed))| (entity, speed.is_some()))
            .collect();
        assert_eq!(filtered, by_iter, "{rows}");
        assert_eq!(filtered.len(), n as usize / 5);
        let mut options = s.query::<(&Place, Option<&Speed>)>();
        assert_eq!(
            options
                .iter()
                .filter(|(_, (_, speed))| speed.is_some())
                .count(),
            joined.len()
        );
        assert_eq!(options.iter().count(), n as usize);
        drop(options);
        for (_, (place, mut speed)) in s.query::<(&Place, &mut Speed)>().iter() {
            speed.0 += place.0 as f32;
        }
        assert_eq!(*s.require::<Speed>(entities[9]), Speed(18.0));
        let lone = s.spawn((Place(7), Flag, Name("lone".into(), Rc::new(()))));
        assert_eq!(s.query::<(&Place, &Name)>().one().0, lone);
        assert_eq!(s.len(), n as usize + 1);
    }
}

#[test]
#[should_panic(expected = "`one` found 0 rows")]
fn one_refuses_none_by_count() {
    let s = store(64);
    s.query::<&Name>().one();
}

#[test]
#[should_panic(expected = "entity 0v0 has no `")]
fn require_names_the_entity_and_the_component() {
    let mut s = store(64);
    let entity = s.spawn(Place(1));
    s.require::<Speed>(entity);
}

#[test]
#[should_panic(expected = "can match the same entities")]
fn two_queries_that_can_overlap_are_refused() {
    let mut s = store(64);
    s.spawn((Place(1), Speed(1.0)));
    let mut outer = s.query::<&mut Place>();
    for _ in outer.iter() {
        s.query::<(&Place, &Speed)>().iter().count();
    }
}

#[test]
fn two_queries_whose_shapes_cannot_overlap_run_together() {
    let mut s = store(64);
    let moving = s.spawn((Place(1), Speed(1.0)));
    let still = s.spawn(Place(5));
    let mut seen = Vec::new();
    for (entity, mut place) in s.query::<&mut Place>().with::<Speed>().iter() {
        for (other, other_place) in s.query::<&Place>().without::<Speed>().iter() {
            place.0 += other_place.0;
            seen.push((entity, other));
        }
    }
    assert_eq!(seen, [(moving, still)]);
    assert_eq!(*s.require::<Place>(moving), Place(6));
}

#[test]
#[should_panic(expected = "the world is read-only")]
fn a_read_only_store_refuses_a_write() {
    let mut s = store(64);
    let entity = s.spawn(Place(1));
    let _guard = s.read_only();
    s.get_mut::<Place>(entity);
}

#[test]
fn rows_that_own_are_cloned_by_a_page_copy_and_dropped_once() {
    let alive = Rc::new(());
    let mut s = store(64);
    let entities: Vec<Entity> = (0..100)
        .map(|i| s.spawn(Name(format!("row {i}"), alive.clone())))
        .collect();
    assert_eq!(Rc::strong_count(&alive), 101);
    let capture = s.capture();
    assert_eq!(Rc::strong_count(&alive), 101, "a capture copies no row");
    s.require_mut::<Name>(entities[3]).0.push('!');
    // The write copied the first page: its 64 rows are cloned.
    assert_eq!(Rc::strong_count(&alive), 101 + 64);
    assert_eq!(s.require::<Name>(entities[3]).0, "row 3!");
    assert!(s.despawn(entities[70]));
    assert_eq!(Rc::strong_count(&alive), 101 + 64 + 36 - 1);
    assert_eq!(s.restore(&capture), 2, "both pages are replaced");
    assert_eq!(Rc::strong_count(&alive), 101);
    assert_eq!(s.require::<Name>(entities[3]).0, "row 3");
    assert!(s.alive(entities[70]));
    drop(capture);
    assert_eq!(
        s.remove::<Name>(entities[5]).map(|name| name.0).as_deref(),
        Some("row 5")
    );
    assert_eq!(Rc::strong_count(&alive), 100);
    drop(s);
    assert_eq!(
        Rc::strong_count(&alive),
        1,
        "every row is dropped exactly once"
    );
}

#[test]
fn a_page_a_write_replaces_stays_readable_while_a_borrow_can_see_it() {
    let mut s = store(64);
    let a = s.spawn(Name("a".into(), Rc::new(())));
    let b = s.spawn(Name("b".into(), Rc::new(())));
    let capture = s.capture();
    let reader = s.require::<Name>(a);
    let before: *const Name = &*reader;
    s.require_mut::<Name>(b).0.push('!');
    drop(capture);
    // `reader` was taken before the copy: its row is now in another page.
    assert_eq!(reader.0, "a");
    assert_ne!(
        before, &*reader as *const Name,
        "a guard reaches its row through the table"
    );
    drop(reader);
    assert_eq!(s.require::<Name>(b).0, "b!");
}

#[test]
fn a_store_opened_over_a_capture_shares_pages_until_either_writes() {
    // Several pages, and a row past the first of them.
    let (rows, n) = if cfg!(miri) { (64, 200) } else { (512, 2_000) };
    let far = n / 2;
    let mut s = store(rows);
    let entities: Vec<Entity> = (0..n).map(|i| s.spawn(Place(i))).collect();
    let capture = s.capture();
    let mut child = Store::open(&capture);
    drop(capture);
    child.require_mut::<Place>(entities[0]).0 = 99;
    s.require_mut::<Place>(entities[far as usize]).0 = 77;
    assert_eq!(
        (
            *s.require::<Place>(entities[0]),
            *child.require::<Place>(entities[0])
        ),
        (Place(0), Place(99))
    );
    assert_eq!(*child.require::<Place>(entities[far as usize]), Place(far));
    let fresh = child.spawn(Place(5));
    assert_eq!(fresh.index, n);
    assert!(!s.alive(fresh));
    let since = child.revision();
    assert!(
        child.changed::<Place>(Revision(0)).count() == n as usize + 1,
        "an opened store reads as changed"
    );
    assert_eq!(child.changed::<Place>(since).count(), 0);
}

// Work counters and the laws that read them exist only in development builds.
#[cfg(debug_assertions)]
#[cfg_attr(
    miri,
    ignore = "a counted law at sizes Miri takes many minutes to reach"
)]
#[test]
fn copies_under_a_capture_every_tick_come_from_the_pool() {
    if !Counters::COUNTED {
        return;
    }
    let mut s = store(512);
    let entities: Vec<Entity> = (0..4_096u32).map(|i| s.spawn(Place(i))).collect();
    let mut held = s.capture();
    for _ in 0..3 {
        entities
            .iter()
            .for_each(|e| s.require_mut::<Place>(*e).0 += 1);
        held = s.capture();
    }
    s.work().reset();
    for _ in 0..10 {
        entities
            .iter()
            .for_each(|e| s.require_mut::<Place>(*e).0 += 1);
        held = s.capture();
    }
    drop(held);
    let c = s.work().counters();
    assert_eq!(c.pages_copied(), 80);
    assert_eq!(c.bytes_copied(), 80 * 512 * 4);
    assert_eq!(c.pages_allocated(), 0, "a steady cadence allocates no page");
    assert_eq!((c.rows_written(), c.rows_marked()), (40_960, 40_960));
}

#[test]
fn counting_is_compiled_out_of_a_release_build() {
    let mut s = store(64);
    let entity = s.spawn(Place(1));
    s.work().reset();
    s.require_mut::<Place>(entity).0 = 2;
    let counted = s.work().counters();
    if cfg!(debug_assertions) {
        assert_eq!(Counters::COUNTED, cfg!(debug_assertions));
        assert_eq!((counted.rows_written(), counted.rows_marked()), (1, 1));
    } else {
        assert_eq!(Counters::COUNTED, cfg!(debug_assertions));
        assert_eq!(
            std::mem::size_of::<Work>(),
            0,
            "a release build holds no counters"
        );
        assert_eq!(std::mem::size_of::<Counters>(), 0);
        assert_eq!((counted.rows_written(), counted.rows_marked()), (0, 0));
    }
}

#[test]
fn the_lowest_free_index_is_reused_first() {
    let mut s = store(64);
    let entities: Vec<Entity> = (0..200u32).map(|i| s.spawn(Place(i))).collect();
    for index in [150, 7, 64, 199] {
        assert!(s.despawn(entities[index]));
    }
    let reused: Vec<Entity> = (0..5).map(|_| s.spawn(())).collect();
    let indexes: Vec<u32> = reused.iter().map(|e| e.index).collect();
    assert_eq!(indexes, [7, 64, 150, 199, 200]);
    assert!(reused[..4].iter().all(|e| e.generation == 1) && reused[4].generation == 0);
    assert!(
        !s.has::<Place>(reused[0]),
        "a reused index starts with no components"
    );
    assert!(!s.alive(entities[7]) && s.alive(reused[0]));
}

/// A loop that writes every row of `n` rows prepares each page it writes once, and
/// a loop that writes none prepares and copies none.
#[cfg(debug_assertions)]
fn a_page_is_prepared_once(fault: Option<Fault>) -> Result<(), String> {
    for n in [4_096u32, 32_768] {
        let mut s = store(512);
        (0..n).for_each(|i| assert!(s.spawn(Place(i)).index == i));
        #[cfg(debug_assertions)]
        fault.into_iter().for_each(|fault| s.work().inject(fault));
        let _ = fault;
        let pages = n as u64 / 512;
        let held = s.capture();
        s.work().reset();
        let mut sum = 0;
        s.query::<&mut Place>().for_each(|place| sum += place.0);
        let c = s.work().counters();
        if (c.pages_prepared(), c.pages_copied(), c.rows_marked()) != (0, 0, 0) {
            return Err(format!(
                "n = {n}: a loop that wrote nothing prepared {} pages and copied {}",
                c.pages_prepared(),
                c.pages_copied()
            ));
        }
        // One row in each page, then every row.
        for (step, rows) in [(512, pages), (1, n as u64)] {
            s.work().reset();
            s.query::<&mut Place>()
                .for_each_entity(|entity, mut place| {
                    if entity.index.is_multiple_of(step) {
                        place.0 += 1;
                    }
                });
            let c = s.work().counters();
            if c.pages_prepared() != pages {
                return Err(format!(
                    "n = {n}: writing {rows} rows of {pages} pages prepared {} pages",
                    c.pages_prepared()
                ));
            }
            if (c.rows_written(), c.rows_marked()) != (rows, rows) {
                return Err(format!(
                    "n = {n}: {rows} rows written were not marked once each"
                ));
            }
            // The capture shares every page until the first loop that writes.
            let copied = if step == 512 { pages } else { 0 };
            if c.pages_copied() != copied {
                return Err(format!("n = {n}: {} pages were copied", c.pages_copied()));
            }
        }
        drop(held);
    }
    Ok(())
}

#[cfg(debug_assertions)]
#[cfg_attr(
    miri,
    ignore = "a counted law at sizes Miri takes many minutes to reach"
)]
#[test]
fn a_loop_that_writes_every_row_prepares_each_page_once_at_two_sizes() {
    a_page_is_prepared_once(None).unwrap();
}

#[cfg(debug_assertions)]
#[cfg_attr(
    miri,
    ignore = "a counted law at sizes Miri takes many minutes to reach"
)]
#[test]
fn seeded_a_write_that_prepares_its_page_every_time_is_refused() {
    let refused = a_page_is_prepared_once(Some(Fault::PrepareEveryWrite)).unwrap_err();
    assert!(
        refused.contains("writing 4096 rows of 8 pages prepared 4096 pages"),
        "{refused}"
    );
}

#[test]
fn a_changed_page_is_given_with_the_span_of_its_marked_rows() {
    let mut s = store(512);
    let entities: Vec<Entity> = (0..1_200u32).map(|i| s.spawn(Place(i))).collect();
    let pages = |s: &Store, since| s.changed_pages::<Place>(since).collect::<Vec<_>>();
    let since = s.revision();
    assert_eq!(pages(&s, since), []);
    for index in [400, 3, 600] {
        s.require_mut::<Place>(entities[index]).0 = 9_000 + index as u32;
    }
    // Page 0 from its first marked row to its last; page 1's one row; page 2 not.
    assert_eq!(pages(&s, since), [(0, 3..401), (1, 88..89)]);
    // A consumer copies each span of rows from the page, present or not.
    let column = s.pages::<Place>();
    let copied: usize = pages(&s, since)
        .iter()
        .map(|(page, span)| column.page(*page).unwrap().rows()[span.clone()].len())
        .sum();
    assert_eq!(copied, 398 + 1);
    assert_eq!(column.page(1).unwrap().get(88), Some(&Place(9_600)));
    assert_eq!(column.get(600), Some(&Place(9_600)));
    assert_eq!(column.get(1_200), None);
    assert_eq!(column.get(u32::MAX), None);
    drop(column);
    // A removed row is marked; a page a restore replaced is marked whole.
    let read = s.revision();
    let capture = s.capture();
    assert!(s.remove::<Place>(entities[1_100]).is_some());
    assert_eq!(pages(&s, read), [(2, 76..77)]);
    assert_eq!(s.changed::<Place>(read).count(), 0, "the row is gone");
    let read = s.revision();
    assert_eq!(s.restore(&capture), 1);
    assert_eq!(pages(&s, read), [(2, 0..512)]);
}

/// `derive_marked` sets one column from another's marked rows, those `pick`
/// leaves and the source holds: a page at a time, each row marked once, the
/// rows it did not reach as they were, a page made where there was none, and a
/// captured page copied once and left as it was.
#[test]
fn a_column_set_from_anothers_marked_rows_a_page_at_a_time() {
    let mut store = store(64);
    let all: Vec<Entity> = (0..200).map(|i| store.spawn(Place(i))).collect();
    for e in &all[..64] {
        store.insert(*e, Speed(-1.0));
    }
    let capture = store.capture();
    let since = store.revision();
    for e in all.iter().step_by(3) {
        store.require_mut::<Place>(*e).0 += 1000;
    }
    store.remove::<Place>(all[12]);
    store.work().reset();
    let mut asked = Vec::new();
    store.derive_marked::<Place, Speed>(
        since,
        |_, page, words| {
            asked.push((page, words.to_vec()));
            words[0] &= 0x5555_5555_5555_5555;
        },
        |p| Speed(p.0 as f32),
    );
    // Every third row was marked, the twelfth among them and taken off; even
    // indexes were picked.
    let set: Vec<u32> = (0..200).filter(|i| i % 6 == 0 && *i != 12).collect();
    let written = set.len() as u64;
    assert_eq!(asked.len(), 4, "one call a page with a mark: {asked:?}");
    for (i, e) in all.iter().enumerate() {
        let speed = store.get::<Speed>(*e).map(|s| s.0);
        let expected = match set.contains(&(i as u32)) {
            true => Some((i + 1000) as f32),
            false => (i < 64).then_some(-1.0),
        };
        assert_eq!(speed, expected, "entity {i}");
    }
    let changed: Vec<u32> = store.changed::<Speed>(since).map(|e| e.index).collect();
    assert_eq!(changed, set);
    let c = store.work().counters();
    if Counters::COUNTED {
        assert_eq!(c.rows_written(), written);
        assert_eq!(c.rows_marked(), written);
        assert_eq!(c.pages_prepared(), 4);
        assert_eq!(c.pages_copied(), 1, "the captured page of `Speed`");
    }
    let before = Store::open(&capture);
    assert_eq!(before.get::<Speed>(all[0]).map(|s| s.0), Some(-1.0));
    assert!(before.get::<Speed>(all[64]).is_none());
}

#[cfg(debug_assertions)]
fn typed_guard_reads(fault: Option<Fault>) -> Result<(), String> {
    // A typed traversal reads no runtime row layouts, at either size. Its
    // mutable dereferences still mark each row and prepare each page once.
    for n in COUNTED {
        let mut s = store(64);
        let entities: Vec<_> = (0..n).map(|i| s.spawn(Place(i))).collect();
        let held = s.capture();
        if let Some(fault) = fault {
            s.work().inject(fault);
        }
        s.work().reset();
        s.query::<&mut Place>().for_each(|mut value| {
            let next = value.0 + 1;
            value.0 = next;
        });
        let c = s.work().counters();
        if c.row_layout_reads() != 0 {
            return Err(format!(
                "{n} rows: {} runtime layouts, bound 0",
                c.row_layout_reads()
            ));
        }
        assert_eq!(c.rows_marked(), u64::from(n));
        assert_eq!(c.pages_prepared(), u64::from(n / 64));
        assert_eq!(c.pages_copied(), u64::from(n / 64));
        let before = Store::open(&held);
        for (i, entity) in entities.into_iter().enumerate() {
            assert_eq!(s.require::<Place>(entity).0, i as u32 + 1);
            assert_eq!(before.require::<Place>(entity).0, i as u32);
        }
    }
    Ok(())
}

#[cfg(debug_assertions)]
#[test]
fn typed_guards_read_without_resolving_the_runtime_layout() {
    typed_guard_reads(None).unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn seeded_runtime_layout_reads_are_refused() {
    let refusal = typed_guard_reads(Some(Fault::DynamicRowLayout)).unwrap_err();
    eprintln!("refused: {refusal}");
    assert!(refusal.contains("64 rows: 64 runtime layouts, bound 0"));
}

#[cfg(debug_assertions)]
fn derived_presence(fault: Option<Fault>) -> Result<(), String> {
    // Existing rows need zero presence writes, independently of the changed
    // values. Marks and values retain their per-row meaning.
    for n in COUNTED {
        let mut s = store(64);
        for i in 0..n {
            let e = s.spawn(Place(i));
            s.insert(e, Speed(-1.0));
        }
        let held = s.capture();
        if let Some(fault) = fault {
            s.work().inject(fault);
        }
        let since = s.revision();
        s.work().reset();
        s.derive_marked::<Place, Speed>(Revision(0), |_, _, _| {}, |p| Speed(p.0 as f32));
        let c = s.work().counters();
        if c.derived_presence_writes() != 0 {
            return Err(format!(
                "{n} rows: {} presence writes, bound 0",
                c.derived_presence_writes()
            ));
        }
        assert_eq!(c.rows_written(), u64::from(n));
        assert_eq!(c.rows_marked(), u64::from(n));
        assert_eq!(c.pages_prepared(), u64::from(n / 64));
        assert_eq!(c.derived_bytes_written(), u64::from(n) * 4);
        assert_eq!(s.changed::<Speed>(since).count(), n as usize);
        let before = Store::open(&held);
        s.query::<(&Place, &Speed)>().for_each_entity(|e, (p, v)| {
            assert_eq!(v.0, p.0 as f32);
            assert_eq!(before.require::<Speed>(e).0, -1.0);
        });
    }
    Ok(())
}

#[cfg(debug_assertions)]
#[test]
fn deriving_existing_rows_keeps_their_presence_words() {
    derived_presence(None).unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn seeded_redundant_derived_presence_is_refused() {
    let refusal = derived_presence(Some(Fault::RewriteDerivedPresence)).unwrap_err();
    eprintln!("refused: {refusal}");
    assert!(refusal.contains("64 rows: 64 presence writes, bound 0"));
}

#[test]
fn a_column_set_from_itself_is_refused() {
    let mut store = store(64);
    store.spawn(Place(1));
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        store.derive_marked::<Place, Place>(Revision(0), |_, _, _| {}, |p| *p)
    }));
    let message = refused.unwrap_err();
    let message = message
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("cannot be set from itself"), "{message}");
}

#[derive(Clone, Copy, PartialEq)]
enum DeriveSeed {
    None,
    #[cfg(debug_assertions)]
    Hash,
    FirstWord,
    RestoreBefore,
    RestoreAfter,
    Absent,
}

/// Hashes and restores surround a derivation in the last word. Restoring the
/// source marks its whole page, including a never-written row and a removed row.
fn derive_metadata(seed: DeriveSeed) -> Result<(), String> {
    let mut s = store(512);
    let all: Vec<_> = (0..512).map(|_| s.spawn(())).collect();
    s.insert(all[509], Place(7));
    s.insert(all[510], Place(8));
    s.insert(all[509], Speed(-1.0));
    s.insert(all[510], Speed(-2.0));
    let source = s.capture();
    s.insert(all[509], Place(99));
    s.restore(&source);
    s.remove::<Place>(all[510]);
    let before = s.capture();
    let hash =
        |s: &Store| s.columns()[1].root(&mut Writer::new(), true, std::panic::Location::caller());
    #[cfg(debug_assertions)]
    if seed == DeriveSeed::Hash {
        s.work().inject(Fault::HashKeepsPrepared);
    }
    s.insert(all[509], Speed(-1.0));
    let before_hash = hash(&s);
    s.derive_marked::<Place, Speed>(
        Revision(0),
        |_, _, words| {
            if seed == DeriveSeed::FirstWord {
                words[1..].fill(0);
            }
        },
        |p| Speed(p.0 as f32),
    );
    if seed == DeriveSeed::Absent {
        for i in [510, 511] {
            s.insert(all[i], Speed(0.0));
        }
    }
    let mut fresh = store(512);
    let entities: Vec<_> = (0..512).map(|_| fresh.spawn(())).collect();
    fresh.insert(entities[509], Speed(7.0));
    fresh.insert(entities[510], Speed(-2.0));
    if hash(&s) != hash(&fresh) {
        return Err("derived destination hash differs from fresh rows".into());
    }
    let read = |s: &Store, i| s.get::<Speed>(all[i]).map(|v| v.0);
    if read(&s, 509) != Some(7.0) || read(&s, 510) != Some(-2.0) || read(&s, 511).is_some() {
        return Err("last-word presence differs".into());
    }
    let after_hash = hash(&s);
    let after = s.capture();
    let since = s.revision();
    if seed != DeriveSeed::RestoreBefore {
        s.restore(&before);
    }
    if hash(&s) != before_hash || read(&s, 509) != Some(-1.0) {
        return Err("restore before derivation differs".into());
    }
    if !s.marked::<Speed>(since).any(|i| i == 509) {
        return Err("restore before has no mark".into());
    }
    let since = s.revision();
    if seed != DeriveSeed::RestoreAfter {
        s.restore(&after);
    }
    if hash(&s) != after_hash || read(&s, 509) != Some(7.0) {
        return Err("restore after derivation differs".into());
    }
    if !s.marked::<Speed>(since).any(|i| i == 509) {
        return Err("restore after has no mark".into());
    }
    // A restored source's floor includes absent rows. Only the one present row
    // may reach the callback, even though all eight words were marked.
    let mut visited = 0;
    s.derive_marked::<Place, Speed>(
        Revision(0),
        |_, _, _| {},
        |p| {
            visited += 1;
            Speed(p.0 as f32)
        },
    );
    if visited != 1 {
        return Err(format!("{visited} sources read instead of one"));
    }
    Ok(())
}

#[test]
fn derive_marked_preserves_hashes_restores_and_last_word_presence() {
    derive_metadata(DeriveSeed::None).unwrap();
}

#[cfg(debug_assertions)]
#[test]
fn seeded_derive_metadata_failures_are_refused() {
    // Each seed runs the check above again; under Miri one of them does.
    let seeds = if cfg!(miri) { 1 } else { 5 };
    let all = [
        (DeriveSeed::Hash, "destination hash"),
        (DeriveSeed::FirstWord, "destination hash"),
        (DeriveSeed::RestoreBefore, "restore before"),
        (DeriveSeed::RestoreAfter, "restore after"),
        (DeriveSeed::Absent, "destination hash"),
    ];
    for (seed, why) in all.into_iter().take(seeds) {
        let found = derive_metadata(seed).expect_err("metadata seed passed");
        assert!(found.contains(why), "{found}");
        println!("{found}");
    }
}

/// A stale handle must never read, replace or remove the new occupant of its index.
fn reused_handle(bundle_target: impl FnOnce(&Store, Entity) -> Entity) -> [bool; 4] {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut s = store(64);
    let old = s.spawn(Place(1));
    assert!(s.despawn(old));
    let new = s.spawn((Place(2), Speed(3.)));
    assert_eq!(new.index, old.index);
    assert_ne!(new.generation, old.generation);
    assert!(!s.alive(old) && !s.has::<Place>(old));
    assert!(s.get::<Place>(old).is_none() && s.get_mut::<Place>(old).is_none());
    assert!(s.remove::<Place>(old).is_none() && !s.despawn(old));
    s.for_each_with::<Place>(|_, _, others| assert!(others.get(old).is_none()));
    macro_rules! refuses {
        ($call:expr) => {
            catch_unwind(AssertUnwindSafe(|| {
                let _ = $call;
            }))
            .is_err()
        };
    }
    assert!(refuses!(s.require::<Place>(old)));
    assert!(refuses!(s.require_mut::<Place>(old)));
    assert!(refuses!(s.insert(old, Place(4))));
    let target = bundle_target(&s, old);
    let single = refuses!(Bundle::insert(Place(5), &mut s, target));
    let tuple = refuses!(Bundle::insert((Speed(6.), Place(7)), &mut s, target));
    let empty = refuses!(Bundle::insert((), &mut s, target));
    let unchanged = *s.require::<Place>(new) == Place(2) && *s.require::<Speed>(new) == Speed(3.);
    [single, tuple, empty, unchanged]
}

#[test]
fn reused_entity_is_refused_at_every_store_door() {
    assert_eq!(reused_handle(|_, old| old), [true; 4]);
}

#[cfg(debug_assertions)]
#[test]
fn seeded_index_only_bundle_target_overwrites_the_replacement() {
    assert_eq!(reused_handle(|s, old| s.at(old.index).unwrap()), [false; 4]);
}

#[cfg(debug_assertions)]
#[test]
fn spawn_needs_no_allocator_probes_for_its_bundle() {
    for n in [16, 128] {
        for extra in [false, true] {
            let mut s = store(64);
            s.work().reset();
            for i in 0..n {
                if extra {
                    let e = s.spawn(());
                    Bundle::insert((Place(i), Speed(1.)), &mut s, e);
                } else {
                    s.spawn((Place(i), Speed(1.)));
                }
            }
            assert_eq!(s.work().counters().allocator_probes() == 0, !extra);
        }
    }
}

fn late_column(n: u32) -> (Store, Entity) {
    let mut s = store(64);
    for _ in 0..n {
        s.spawn(Speed(0.));
    }
    let e = s.spawn((Place(77), Speed(1.)));
    (s, e)
}

#[cfg(debug_assertions)]
#[test]
fn sparse_scans_probe_only_the_required_suffix() {
    let sizes: &[u32] = if cfg!(miri) { &[256] } else { &[1024, 8192] };
    for &n in sizes {
        let (s, e) = late_column(n);
        for extra in [false, true] {
            if extra {
                s.work().inject(Fault::QueryScanFromZero);
            }
            for mode in 0..6 {
                s.work().reset();
                let mut seen = Vec::new();
                match mode {
                    0 => s.query::<&Place>().for_each(|v| seen.push(v.0)),
                    1 => seen.extend(s.query::<&Place>().iter().map(|(id, v)| {
                        assert_eq!(id, e);
                        v.0
                    })),
                    2 => s.query::<&Place>().for_each_run(|_, v| seen.push(v[0].0)),
                    3 => s
                        .query::<&mut Place>()
                        .for_each_run(|_, v| seen.push(v[0].0)),
                    4 => s
                        .query::<(&Place, &Speed)>()
                        .for_each(|(v, _)| seen.push(v.0)),
                    _ => s
                        .query::<&Speed>()
                        .with::<Place>()
                        .for_each(|v| seen.push(76 + v.0 as u32)),
                }
                assert_eq!(seen, [77]);
                let probes = s.work().counters().query_pages_probed();
                eprintln!("entities={n} mode={mode} extra={extra} probes={probes}");
                assert_eq!(probes <= 2, !extra);
            }
        }
    }
}

#[test]
fn sparse_pages_follow_allocations_and_capture_installation() {
    let mut s = store(64);
    let first = s.spawn(Place(1));
    for _ in 0..128 {
        s.spawn(());
    }
    let empty = s.capture();
    let late = s.spawn((Place(2), Speed(3.)));
    let snapshot = s.capture();
    s.insert(first, Speed(4.));
    assert_eq!(
        s.query::<&Speed>()
            .iter()
            .map(|(e, _)| e)
            .collect::<Vec<_>>(),
        [first, late]
    );
    s.restore(&snapshot);
    for store in [&s, &Store::open(&snapshot)] {
        assert_eq!(store.query::<&Speed>().one().0, late);
        assert_eq!(store.query::<&Place>().without::<Speed>().one().0, first);
        assert_eq!(store.query::<(&Place, Option<&Speed>)>().iter().count(), 2);
    }
    s.restore(&empty);
    assert_eq!(s.query::<&Speed>().iter().count(), 0);
    s.insert(first, Speed(5.));
    assert_eq!(s.query::<&Speed>().one().0, first);
}

#[test]
#[ignore = "release sparse query measurement"]
fn measure_one_late_page() {
    for n in [1024, 8192] {
        let (s, _) = late_column(n);
        let start = std::time::Instant::now();
        for _ in 0..100_000 {
            std::hint::black_box(&s).query::<&Place>().for_each(|v| {
                std::hint::black_box(v.0);
            });
        }
        eprintln!(
            "sparse {n} ns/query {}",
            start.elapsed().as_nanos() / 100_000
        );
    }
}
