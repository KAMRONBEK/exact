//! `import`'s decisions, searched over every order of snapshots, selections and
//! failures that a small world allows, and named cases for single orderings.
//!
//! The world is three phones, two revisions each, two selectable names, and a
//! failure after any step. The search visits every store those reach.
use super::import::*;
use std::collections::{BTreeMap, HashSet, VecDeque};

const NAMES: [&str; 2] = ["x", "y"];
const SENDERS: [&str; 3] = ["a", "b", "c"];

#[test]
fn select_never_downgrades() {
    for mask in 0..4 {
        let listed = Floor::Listed(
            ["first", "second"]
                .into_iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, id)| id.to_owned())
                .collect(),
        );
        for floor in [&listed, &Floor::All] {
            for recipient in ["first", "second", "unseen"] {
                for bits in 0..16 {
                    let key1 = bits & 1 != 0;
                    let key2 = bits & 2 != 0;
                    let suite = bits & 4 != 0;
                    let unrecorded = bits & 8 != 0;
                    let offer = Offer { key1, key2, suite };
                    let actual = select(floor, recipient, offer, unrecorded);
                    let floored = floor.contains(recipient) || unrecorded;
                    assert_eq!(actual == Selection::Two, key2 && suite);
                    assert_eq!(
                        actual == Selection::One,
                        key1 && !floored && !(key2 && suite)
                    );
                    if let Selection::None { floored: actual } = actual {
                        assert_eq!(actual, floored);
                    }
                }
            }
        }
    }
}

#[test]
fn a_floor_past_its_bound_never_forgets() {
    let mut floor = Floor::Listed(Vec::new());
    for i in 0..=FLOORED {
        let recipient = format!("watch-{i}");
        floor = floor.record(&recipient).unwrap();
        assert!(floor.record(&recipient).is_none());
        assert!((0..=i).all(|n| floor.contains(&format!("watch-{n}"))));
    }
    assert_eq!(floor, Floor::All);
    assert!(floor.record("unseen").is_none());
}

/// Exhaustive search over the phone's format floor (`Floor::record` and `select`)
/// across multiple watches, `observe`, `submit`, failed floor writes, oversized
/// sends, stripped announcements, 32-entry saturation to `"all"`, and process death.
/// Asserts P1–P6 on every reachable state.
#[test]
fn a_floor_is_recorded_before_a_format_2_seal() {
    use std::collections::BTreeSet;

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct PhoneFloorWorld {
        /// Durable floor: `None` means `Floor::All`; `Some(set)` holds indices into `watches`.
        /// When `prefilled` is true, 31 distinct prior watches are also in the durable floor.
        floor: Option<BTreeSet<u8>>,
        prefilled: bool,
        /// In-memory failed-write set (`None` = overflowed to `"all"`).
        unrecorded: Option<BTreeSet<u8>>,
        /// Ghost oracle: watches that ever received a format-2 seal (must never downgrade).
        ever_sealed_f2: BTreeSet<u8>,
        /// Ghost oracle: watches seen with a usable format-2 offer whose floor write succeeded
        /// or whose failed write has not been lost to process death.
        must_not_downgrade: BTreeSet<u8>,
        /// Ghost oracle: watches that suffered an oversized format-2 attempt.
        ever_oversized: BTreeSet<u8>,
        faults: u8,
        restarts: u8,
    }

    const WATCHES: [&str; 3] = ["watch-a", "watch-b", "watch-c"];
    const UNRECORDED_CAP: usize = 2; // small cap inside search to reach overflow-to-all

    impl PhoneFloorWorld {
        fn durable_floor(&self) -> Floor {
            match &self.floor {
                None => Floor::All,
                Some(set) => {
                    let mut ids = Vec::new();
                    if self.prefilled {
                        for i in 0..(FLOORED - 1) {
                            ids.push(format!("prior-{i}"));
                        }
                    }
                    for &w in set {
                        ids.push(WATCHES[w as usize].to_owned());
                    }
                    Floor::Listed(ids)
                }
            }
        }

        fn apply_record(&mut self, w: u8, all: bool) {
            let current = self.durable_floor();
            let next = if all && current != Floor::All {
                Some(Floor::All)
            } else {
                current.record(WATCHES[w as usize])
            };
            if let Some(updated) = next {
                assert!(
                    updated.contains(WATCHES[w as usize]),
                    "P3: recorded floor misses recipient"
                );
                match updated {
                    Floor::All => self.floor = None,
                    Floor::Listed(ids) => {
                        assert!(ids.len() <= FLOORED, "P6: floor exceeded bound");
                        if let Some(set) = &mut self.floor {
                            set.insert(w);
                        }
                    }
                }
            }
            if self.unrecorded.is_none() {
                assert!(all && self.floor.is_none());
                self.unrecorded = Some(BTreeSet::new());
            } else if let Some(set) = &mut self.unrecorded {
                set.remove(&w);
            }
        }

        fn remember_unrecorded(&mut self, w: u8) {
            if let Some(set) = &mut self.unrecorded {
                if !set.contains(&w) {
                    if set.len() == UNRECORDED_CAP {
                        self.unrecorded = None;
                    } else {
                        set.insert(w);
                    }
                }
            }
        }
    }

    let starts = [
        PhoneFloorWorld {
            floor: Some(BTreeSet::new()),
            prefilled: false,
            unrecorded: Some(BTreeSet::new()),
            ever_sealed_f2: BTreeSet::new(),
            must_not_downgrade: BTreeSet::new(),
            ever_oversized: BTreeSet::new(),
            faults: 0,
            restarts: 0,
        },
        // Start near real `FLOORED = 32` saturation (31 prior watches in floor).
        PhoneFloorWorld {
            floor: Some(BTreeSet::new()),
            prefilled: true,
            unrecorded: Some(BTreeSet::new()),
            ever_sealed_f2: BTreeSet::new(),
            must_not_downgrade: BTreeSet::new(),
            ever_oversized: BTreeSet::new(),
            faults: 0,
            restarts: 0,
        },
    ];

    let mut seen: HashSet<PhoneFloorWorld> = starts.iter().cloned().collect();
    let mut queue: VecDeque<PhoneFloorWorld> = starts.into_iter().collect();
    let mut saw_multi_watch_failed_writes = false;
    let mut saw_superseded_after_observe = false;
    let mut saw_oversized_stays_floored = false;
    let mut saw_saturation_to_all = false;
    let mut saw_unrecorded_overflow_to_all = false;

    while let Some(world) = queue.pop_front() {
        let floor = world.durable_floor();
        // P6 monotonicity: every ever-sealed format-2 watch stays in durable floor forever.
        for &w in &world.ever_sealed_f2 {
            assert!(
                floor.contains(WATCHES[w as usize]),
                "P1/P6: sealed watch {w} dropped from floor: {world:?}"
            );
        }
        if floor == Floor::All {
            saw_saturation_to_all = true;
        }
        if world.unrecorded.is_none() {
            saw_unrecorded_overflow_to_all = true;
        }
        if world.unrecorded.as_ref().is_some_and(|s| s.len() >= 2) {
            saw_multi_watch_failed_writes = true;
        }

        let mut enqueue = |next: PhoneFloorWorld| {
            if seen.insert(next.clone()) {
                queue.push_back(next);
            }
        };

        // Move 1: `observe(w)` (valid format-2 offer delivered).
        for w in 0..WATCHES.len() as u8 {
            let all = world.unrecorded.is_none();
            // Put succeeds:
            let mut ok = world.clone();
            ok.apply_record(w, all);
            ok.must_not_downgrade.insert(w);
            enqueue(ok);
            // Put fails (within fault budget; 3 faults exceed UNRECORDED_CAP = 2):
            if world.faults < 3 {
                let mut fail = world.clone();
                fail.faults += 1;
                fail.remember_unrecorded(w);
                fail.must_not_downgrade.insert(w);
                enqueue(fail);
            }
        }

        // Move 2: `submit(w, offer)` over format-1-only, format-2+format-1, and unavailable suite.
        for w in 0..WATCHES.len() as u8 {
            let all = world.unrecorded.is_none();
            let is_unrecorded = all || world.unrecorded.as_ref().is_some_and(|s| s.contains(&w));
            for offer in [
                Offer {
                    key1: true,
                    key2: false,
                    suite: true,
                },
                Offer {
                    key1: true,
                    key2: true,
                    suite: true,
                },
                Offer {
                    key1: true,
                    key2: true,
                    suite: false,
                },
            ] {
                let selection = select(&floor, WATCHES[w as usize], offer, is_unrecorded);
                // P1 & P2: select NEVER chooses format 1 for a floored, unrecorded, or F2-capable watch!
                if selection == Selection::One {
                    assert!(
                        !floor.contains(WATCHES[w as usize])
                            && !is_unrecorded
                            && !world.ever_sealed_f2.contains(&w)
                            && !world.must_not_downgrade.contains(&w)
                            && !(offer.key2 && offer.suite),
                        "P1/P2 violated for watch {w} in {world:?}"
                    );
                }
                if selection == Selection::Two || is_unrecorded {
                    // Put fails (P4: floor unchanged, nothing sealed!):
                    if world.faults < 3 {
                        let mut fail = world.clone();
                        fail.faults += 1;
                        if offer.key2 && offer.suite {
                            fail.remember_unrecorded(w);
                            fail.must_not_downgrade.insert(w);
                        }
                        enqueue(fail);
                    }
                    // Put succeeds:
                    let mut ok = world.clone();
                    ok.apply_record(w, all);
                    let recorded_floor = ok.durable_floor();
                    if selection == Selection::Two {
                        // P3: floor MUST contain w BEFORE sealing format 2!
                        assert!(recorded_floor.contains(WATCHES[w as usize]), "P3 violated");
                        ok.must_not_downgrade.insert(w);
                        // Branch A: sealed & accepted.
                        let mut accepted = ok.clone();
                        accepted.ever_sealed_f2.insert(w);
                        enqueue(accepted);
                        // Branch B: sealed & oversized (P5/R5: floor stays recorded, no format-1 fallback!).
                        let mut oversized = ok;
                        oversized.ever_oversized.insert(w);
                        enqueue(oversized);
                    } else {
                        // Unrecorded offer flushed while stripped to format 1 -> Selection::None { floored: true }.
                        assert_eq!(selection, Selection::None { floored: true });
                        saw_superseded_after_observe = true;
                        enqueue(ok);
                    }
                } else if let Selection::None { floored } = selection {
                    assert_eq!(
                        floored,
                        floor.contains(WATCHES[w as usize]) || is_unrecorded
                    );
                    if floored && offer.key1 && !offer.key2 {
                        if world.ever_oversized.contains(&w) {
                            saw_oversized_stays_floored = true;
                        }
                        if !world.ever_sealed_f2.contains(&w) {
                            saw_superseded_after_observe = true;
                        }
                    }
                }
            }
        }

        // Move 3: Process death / restart (in-memory `unrecorded` lost; durable `floor` survives).
        if world.restarts < 1 {
            let mut restarted = world.clone();
            restarted.restarts += 1;
            restarted.unrecorded = Some(BTreeSet::new());
            // Watches that were only in memory (`unrecorded`) and never written to durable floor
            // are lost on restart (R3's stated boundary); durable floor entries survive.
            let durable = restarted.durable_floor();
            restarted
                .must_not_downgrade
                .retain(|&w| durable.contains(WATCHES[w as usize]));
            enqueue(restarted);
        }
    }

    assert!(
        seen.len() > 1_000,
        "phone floor search visited too few states: {}",
        seen.len()
    );
    assert!(
        saw_multi_watch_failed_writes,
        "did not reach R2-A2 multi-watch failed writes"
    );
    assert!(
        saw_superseded_after_observe,
        "did not reach R3 superseded offer after observe"
    );
    assert!(
        saw_oversized_stays_floored,
        "did not reach P5/R5 oversized stays floored"
    );
    assert!(
        saw_saturation_to_all,
        "did not reach R2 32-entry saturation to All"
    );
    assert!(
        saw_unrecorded_overflow_to_all,
        "did not reach R2-A2 unrecorded overflow to All"
    );
}

/// A snapshot a phone sealed. `carries` is a bit per name in `NAMES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Snapshot {
    sender: usize,
    revision: u64,
    carries: u8,
}

/// The watch's store, and what the search knows about it that the store does not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct World {
    meta: Meta,
    /// Each stored name, and the snapshot whose value it holds.
    values: BTreeMap<&'static str, Snapshot>,
    /// The snapshot the record stands for.
    source: Option<Snapshot>,
    generation: u64,
    invalidations: u64,
}

fn selection(mask: u8) -> Vec<String> {
    NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, n)| (*n).to_owned())
        .collect()
}

fn incoming(snapshot: Snapshot, policy: u8) -> Incoming {
    Incoming {
        sender: SENDERS[snapshot.sender].into(),
        revision: snapshot.revision,
        names: selection(snapshot.carries & policy),
    }
}

fn name(n: &str) -> &'static str {
    NAMES.iter().find(|k| **k == n).expect("a known name")
}

/// Perform one step as `watch_sync::perform` does, on the model store.
fn perform(world: &mut World, step: &Step, snapshot: Option<Snapshot>) {
    match step {
        Step::Journal(journal) => world.meta.journal = Some(journal.clone()),
        Step::Invalidate => world.invalidations += 1,
        Step::Write(n) => {
            world
                .values
                .insert(name(n), snapshot.expect("a write has a snapshot"));
        }
        Step::Delete(n) => {
            world.values.remove(name(n));
        }
        Step::Record(record) => {
            if let (Some(old), Some(new)) = (&world.meta.received, snapshot) {
                assert!(
                    !old.retired.contains(&record.sender),
                    "a retired phone's snapshot was imported: {world:?}"
                );
                if old.sender == record.sender {
                    assert!(
                        old.revision <= new.revision,
                        "an older revision replaced a newer one: {world:?} {new:?}"
                    );
                }
            }
            assert!(record.retired.len() <= RETIRED);
            world.meta.received = Some(record.clone());
            world.source = snapshot.or(world.source);
        }
        Step::Generation => world.generation += 1,
        Step::Clear => world.meta.journal = None,
    }
}

/// A store with no journal holds exactly one import: each name the record
/// lists has that snapshot's value, and no other name is stored.
fn assert_whole(world: &World) {
    if world.meta.journal.is_some() {
        return;
    }
    let listed = world
        .meta
        .received
        .as_ref()
        .map(|r| r.names.clone())
        .unwrap_or_default();
    for n in NAMES {
        let held = world.values.get(n).copied();
        if listed.iter().any(|l| l == n) {
            assert_eq!(held, world.source, "{n} is not its record's: {world:?}");
        } else {
            assert_eq!(held, None, "{n} outlived its record: {world:?}");
        }
    }
}

/// The steps keep the order readers in other processes rely on.
fn assert_ordered(steps: &[Step]) {
    let at = |wanted: fn(&Step) -> bool| -> Vec<usize> {
        steps
            .iter()
            .enumerate()
            .filter(|(_, s)| wanted(s))
            .map(|(i, _)| i)
            .collect()
    };
    let journal = at(|s| matches!(s, Step::Journal(_)));
    let invalidate = at(|s| matches!(s, Step::Invalidate));
    let values = at(|s| matches!(s, Step::Write(_) | Step::Delete(_)));
    let record = at(|s| matches!(s, Step::Record(_)));
    let generation = at(|s| matches!(s, Step::Generation));
    let clear = at(|s| matches!(s, Step::Clear));
    assert_eq!(journal, [0], "{steps:?}");
    assert_eq!(clear, [steps.len() - 1], "{steps:?}");
    assert_eq!(invalidate.len(), 2, "{steps:?}");
    assert_eq!(generation.len(), 1, "{steps:?}");
    let last_change = values.iter().chain(&record).max().copied().unwrap_or(0);
    assert!(
        invalidate[0] < values.first().copied().unwrap_or(usize::MAX),
        "{steps:?}"
    );
    assert!(
        last_change < generation[0] && generation[0] < invalidate[1] && invalidate[1] < clear[0],
        "{steps:?}"
    );
}

#[derive(Clone, Copy, Debug)]
enum Move {
    /// The watch app applies `snapshot` under its binary's selection.
    Apply { snapshot: Snapshot, policy: u8 },
    /// A binary with this selection retires what it no longer selects.
    Retire { policy: u8 },
}

fn moves() -> Vec<Move> {
    let mut moves = Vec::new();
    for policy in [0b01, 0b11] {
        for sender in 0..SENDERS.len() {
            for revision in 1..=2 {
                for carries in [0b01, 0b11] {
                    let snapshot = Snapshot {
                        sender,
                        revision,
                        carries,
                    };
                    moves.push(Move::Apply { snapshot, policy });
                }
            }
        }
    }
    moves.extend([0b00, 0b01, 0b11].map(|policy| Move::Retire { policy }));
    moves
}

fn decision(world: &World, m: Move) -> (Decision, Option<Snapshot>) {
    match m {
        Move::Apply { snapshot, policy } => {
            let incoming = incoming(snapshot, policy);
            let decision = decide(&world.meta, &incoming);
            // An unfinished import is never answered as up to date.
            if world.meta.journal.is_some() {
                assert_ne!(decision, Decision::Current, "{world:?} {m:?}");
            }
            (decision, Some(snapshot))
        }
        Move::Retire { policy } => (retire(&world.meta, &selection(policy)), None),
    }
}

/// Every store one move reaches: the move finished, and the move failed after
/// each of its steps.
fn successors(world: &World, m: Move) -> Vec<World> {
    let (decision, snapshot) = decision(world, m);
    let Decision::Import(steps) = decision else {
        return Vec::new();
    };
    assert_ordered(&steps);
    let mut reached = Vec::new();
    let mut next = world.clone();
    for step in &steps {
        reached.push(next.clone());
        perform(&mut next, step, snapshot);
    }
    assert!(next.meta.journal.is_none());
    if let Move::Apply { snapshot, policy } = m {
        for n in selection(snapshot.carries & policy) {
            assert_eq!(next.values.get(name(&n)), Some(&snapshot));
        }
    }
    reached.push(next);
    reached
}

fn reachable() -> HashSet<World> {
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([World::default()]);
    let moves = moves();
    while let Some(world) = queue.pop_front() {
        // The counters only grow, and decide nothing.
        let key = World {
            generation: 0,
            invalidations: 0,
            ..world.clone()
        };
        if !seen.insert(key) {
            continue;
        }
        assert_whole(&world);
        recovers(&world);
        for m in &moves {
            queue.extend(successors(&world, *m));
        }
    }
    seen
}

/// An unfinished import is finished, in one application, by the snapshot that
/// began it and by any current snapshot of the phone already accepted.
fn recovers(world: &World) {
    let Some(journal) = &world.meta.journal else {
        return;
    };
    let mut finishers = Vec::new();
    if let Some(sender) = &journal.sender {
        let sender = SENDERS.iter().position(|s| s == sender).unwrap();
        finishers.push((sender, journal.revision));
    }
    if let Some(record) = &world.meta.received {
        let sender = SENDERS.iter().position(|s| *s == record.sender).unwrap();
        // A newer journal of the same phone is finished by that revision.
        let newer = journal
            .sender
            .as_ref()
            .filter(|s| **s == record.sender)
            .map_or(0, |_| journal.revision);
        finishers.push((sender, record.revision.max(newer)));
    }
    for (sender, revision) in finishers {
        for policy in [0b01, 0b11] {
            let snapshot = Snapshot {
                sender,
                revision,
                carries: 0b11,
            };
            let finished = successors(world, Move::Apply { snapshot, policy });
            let last = finished.last().unwrap_or_else(|| {
                panic!("{snapshot:?} cannot finish {world:?}");
            });
            assert!(last.meta.journal.is_none());
            assert_whole(last);
        }
    }
}

#[test]
fn every_reachable_store_is_one_import_or_refuses_readers() {
    let seen = reachable();
    // A search that stops early proves nothing: this world reaches 32,424.
    assert!(seen.len() > 30_000, "{} stores", seen.len());
}

/// The timeline of one or more moves: the store before each step and after the last.
fn timeline(world: &World, plan: &[(Move, Option<usize>)]) -> Vec<World> {
    let mut states = vec![world.clone()];
    let mut next = world.clone();
    for (m, stop) in plan {
        let (decision, snapshot) = decision(&next, *m);
        let Decision::Import(steps) = decision else {
            continue;
        };
        for step in steps.iter().take(stop.unwrap_or(steps.len())) {
            perform(&mut next, step, snapshot);
            states.push(next.clone());
        }
    }
    states
}

fn mark(world: &World) -> Mark {
    Mark {
        journal: world.meta.journal.is_some(),
        generation: world.generation,
    }
}

/// A reader in another process marks, reads `x`, reads `y`, and marks again,
/// with any step of an import between any two of those. A read it accepts is
/// one finished import's.
#[test]
fn a_read_an_import_overlaps_is_never_accepted() {
    let a = Snapshot {
        sender: 0,
        revision: 1,
        carries: 0b11,
    };
    let b = Snapshot {
        sender: 1,
        revision: 1,
        carries: 0b11,
    };
    let apply = |snapshot| Move::Apply {
        snapshot,
        policy: 0b11,
    };
    let start = timeline(&World::default(), &[(apply(a), None)])
        .pop()
        .unwrap();
    let mut accepted = 0;
    for first_stop in (0..8).map(Some).chain([None]) {
        // One import, then another: the reader may span both, or a failed
        // import and the retry that finishes it.
        let states = timeline(
            &start,
            &[
                (apply(b), first_stop),
                (apply(b), None),
                (apply(Snapshot { revision: 2, ..b }), None),
            ],
        );
        let last = states.len() - 1;
        for begin in 0..=last {
            for x in begin..=last {
                for y in x..=last {
                    for end in y..=last {
                        if !coherent(Some(&mark(&states[begin])), Some(&mark(&states[end]))) {
                            continue;
                        }
                        accepted += 1;
                        let read = (states[x].values.get("x"), states[y].values.get("y"));
                        assert_eq!(read.0, read.1, "a mixed read: {begin} {x} {y} {end}");
                        assert_eq!(read.0, states[begin].values.get("x"));
                        assert_whole(&states[begin]);
                    }
                }
            }
        }
    }
    assert!(accepted > 0, "no read was ever accepted");
    // A mark that cannot be read accepts nothing.
    let whole = mark(&start);
    assert!(!coherent(None, Some(&whole)) && !coherent(Some(&whole), None));
}

fn record(sender: &str, revision: u64, names: &[&str]) -> Record {
    Record {
        sender: sender.into(),
        revision,
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        retired: Vec::new(),
    }
}

fn snapshot(sender: &str, revision: u64, names: &[&str]) -> Incoming {
    Incoming {
        sender: sender.into(),
        revision,
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    }
}

fn deletes(decision: &Decision) -> Vec<&str> {
    let Decision::Import(steps) = decision else {
        panic!("{decision:?} is not an import");
    };
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Delete(n) => Some(n.as_str()),
            _ => None,
        })
        .collect()
}

/// A binary that selects less imports the retained context's remaining names,
/// and deletes the replica it no longer selects only as part of that accepted
/// import.
#[test]
fn a_narrower_selection_deletes_replicas_only_inside_an_accepted_import() {
    let meta = Meta {
        received: Some(record("phone", 1, &["x", "y"])),
        journal: None,
    };
    // The retained context still carries both; this binary selects `x`.
    let decision = decide(&meta, &snapshot("phone", 1, &["x"]));
    assert_eq!(deletes(&decision), ["y"]);
    let Decision::Import(steps) = &decision else {
        unreachable!()
    };
    assert!(matches!(steps[0], Step::Journal(_)));
    assert!(steps.contains(&Step::Record(record("phone", 1, &["x"]))));
}

/// A context already accepted holds a name the old binary did not select. The
/// binary that selects it imports that revision again; the same selection does
/// not.
#[test]
fn a_wider_selection_imports_the_accepted_revision_again() {
    let meta = Meta {
        received: Some(record("phone", 10, &["x"])),
        journal: None,
    };
    assert_eq!(
        decide(&meta, &snapshot("phone", 10, &["x"])),
        Decision::Current
    );
    let decision = decide(&meta, &snapshot("phone", 10, &["x", "y"]));
    let Decision::Import(steps) = decision else {
        panic!("the added name was skipped");
    };
    assert!(steps.contains(&Step::Write("y".into())));
    assert!(steps.contains(&Step::Record(record("phone", 10, &["x", "y"]))));
    // An older revision is refused whatever it carries.
    assert_eq!(
        decide(&meta, &snapshot("phone", 9, &["x", "y"])),
        Decision::Current
    );
}

/// The journal of phone B's failed import is finished by the accepted phone
/// A's retained context, and nothing answers "up to date" until then.
#[test]
fn the_accepted_phone_finishes_a_replacement_phones_failed_import() {
    let meta = Meta {
        received: Some(record("a", 1, &["x", "y"])),
        journal: Some(Journal {
            sender: Some("b".into()),
            revision: 2,
            names: vec!["x".into(), "y".into()],
        }),
    };
    let decision = decide(&meta, &snapshot("a", 1, &["x", "y"]));
    let Decision::Import(steps) = &decision else {
        panic!("phone A's context was acknowledged without finishing the import");
    };
    assert!(steps.contains(&Step::Record(record("a", 1, &["x", "y"]))));
    assert_eq!(steps.last(), Some(&Step::Clear));
    // B's older context cannot finish B's newer journal, and is not dropped as done.
    assert_eq!(
        decide(&meta, &snapshot("b", 1, &["x", "y"])),
        Decision::Blocked
    );
    // B's own retained context finishes it and retires A.
    let Decision::Import(steps) = decide(&meta, &snapshot("b", 2, &["x", "y"])) else {
        panic!("phone B's retained context must finish its import");
    };
    assert!(steps
        .iter()
        .any(|s| matches!(s, Step::Record(r) if r.sender == "b" && r.retired == ["a".to_owned()])));
    // A retired phone is refused, but not acknowledged, while a journal stands.
    let mut retired = meta.clone();
    retired.received.as_mut().unwrap().retired = vec!["old".into()];
    assert_eq!(
        decide(&retired, &snapshot("old", 9, &["x"])),
        Decision::Blocked
    );
    retired.journal = None;
    assert_eq!(
        decide(&retired, &snapshot("old", 9, &["x"])),
        Decision::Current
    );
}

/// A new phone is always imported, and the oldest retired identity is
/// forgotten to make room.
#[test]
fn a_phone_past_the_retired_bound_is_imported() {
    let mut meta = Meta::default();
    for n in 0..RETIRED + 8 {
        let decision = decide(&meta, &snapshot(&format!("phone-{n}"), 1, &["x"]));
        let Decision::Import(steps) = decision else {
            panic!("phone {n} was refused");
        };
        for step in steps {
            match step {
                Step::Record(record) => meta.received = Some(record),
                Step::Journal(_)
                | Step::Invalidate
                | Step::Write(_)
                | Step::Delete(_)
                | Step::Generation
                | Step::Clear => {}
            }
        }
    }
    let record = meta.received.as_ref().unwrap();
    assert_eq!(record.retired.len(), RETIRED);
    assert_eq!(record.retired[0], "phone-7");
    assert_eq!(record.sender, format!("phone-{}", RETIRED + 7));
    // One still remembered stays refused.
    assert_eq!(
        decide(&meta, &snapshot("phone-38", 2, &["x"])),
        Decision::Current
    );
}

/// Caches expire before the first value changes and again before the journal
/// clears, for an import and for a retirement.
#[test]
fn caches_expire_before_values_change_and_before_the_journal_clears() {
    let meta = Meta {
        received: Some(record("phone", 1, &["x", "y"])),
        journal: None,
    };
    let Decision::Import(import) = decide(&meta, &snapshot("phone", 2, &["x"])) else {
        panic!("a newer revision is imported");
    };
    let Decision::Import(retirement) = retire(&meta, &[]) else {
        panic!("a binary that selects nothing retires its replicas");
    };
    assert_eq!(deletes(&Decision::Import(retirement.clone())), ["x", "y"]);
    for steps in [import, retirement] {
        assert_ordered(&steps);
        assert_eq!(steps[1], Step::Invalidate, "{steps:?}");
        assert_eq!(
            &steps[steps.len() - 3..],
            [Step::Generation, Step::Invalidate, Step::Clear]
        );
    }
    assert_eq!(retire(&Meta::default(), &[]), Decision::Current);
}

/// The phone's revisions, over every order of snapshot, reserve, hand-over,
/// refusal and process death, three sends deep. A revision is spent only on a
/// snapshot that was handed to the transport, or whose process died before it
/// could say; and no revision ever numbers two hand-overs.
#[test]
fn a_revision_is_never_spent_on_a_refused_send_or_handed_over_twice() {
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct Phone {
        sent: Option<Sent>,
        /// The snapshot this process holds: its candidate, and whether it is reserved.
        held: Option<(Sent, bool)>,
        handed: Vec<u64>,
        /// Revisions spent by a process that died between reserve and hand-over.
        lost: Vec<u64>,
        sends: u8,
    }
    let start = Phone {
        sent: None,
        held: None,
        handed: Vec::new(),
        lost: Vec::new(),
        sends: 0,
    };
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([start]);
    while let Some(phone) = queue.pop_front() {
        if !seen.insert(phone.clone()) {
            continue;
        }
        let spent = phone.sent.as_ref().map_or(0, |s| s.revision);
        let mut accounted: Vec<u64> = phone.handed.iter().chain(&phone.lost).copied().collect();
        if let Some((held, true)) = &phone.held {
            accounted.push(held.revision);
        }
        accounted.sort();
        assert_eq!(
            accounted,
            (1..=spent).collect::<Vec<_>>(),
            "a revision was spent without leaving, or left twice: {phone:?}"
        );
        match &phone.held {
            None if phone.sends < 3 => {
                let next = candidate(phone.sent.as_ref(), "phone").unwrap();
                queue.push_back(Phone {
                    held: Some((next, false)),
                    sends: phone.sends + 1,
                    ..phone.clone()
                });
            }
            None => {}
            Some((held, false)) => {
                // Oversized, or no watch: the snapshot is dropped unspent.
                queue.push_back(Phone {
                    held: None,
                    ..phone.clone()
                });
                let spent = reserve(phone.sent.as_ref(), held).expect("the candidate reserves");
                queue.push_back(Phone {
                    sent: Some(spent),
                    held: Some((held.clone(), true)),
                    ..phone.clone()
                });
            }
            Some((held, true)) => {
                let mut handed = phone.handed.clone();
                handed.push(held.revision);
                queue.push_back(Phone {
                    held: None,
                    handed,
                    ..phone.clone()
                });
                // The transport refused it: the revision comes back.
                queue.push_back(Phone {
                    sent: release(phone.sent.as_ref().unwrap(), held.revision),
                    held: None,
                    ..phone.clone()
                });
                // The process died before the transport answered.
                let mut lost = phone.lost.clone();
                lost.push(held.revision);
                queue.push_back(Phone {
                    held: None,
                    lost,
                    ..phone.clone()
                });
            }
        }
    }
    assert!(seen.len() > 50, "{} states", seen.len());
    // A stale candidate, and a revision that is not the last, change nothing.
    let sent = Sent {
        sender: "phone".into(),
        revision: 4,
    };
    assert_eq!(reserve(Some(&sent), &sent), None);
    assert_eq!(release(&sent, 3), None);
    assert_eq!(release(&sent, 4).unwrap().revision, 3);
}
