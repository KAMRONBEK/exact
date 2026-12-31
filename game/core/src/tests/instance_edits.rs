//! Publication work for arriving and retained instance looks.
use crate::*;
#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Value(u64);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Changed(u64);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kept;
#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Force(u8);
components! { saved: [Value], resources: [Force], looks: [Changed, Kept], }
struct Instances;
impl Game for Instances {
    type Args = u32;
    fn registration() -> Registration {
        Registration::new().list(list())
    }
    fn setup(w: &mut World, n: &u32) {
        w.insert_resource(Force(0));
        for _ in 0..*n {
            w.spawn(Value(0));
        }
    }
    fn tick(w: &mut World, _: &Input, _: &u32) {
        w.query::<&mut Value>().for_each(|mut v| v.0 += 1);
    }
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        p.looks.repeat_instance_edits = w.resource::<Force>().0 == 1;
        p.looks.rejudge_retained = w.resource::<Force>().0 == 2;
        p.looks.rewrite_equal = w.resource::<Force>().0 == 3;
        p.each::<Value>(w, |_, value, out| {
            out.instance("piece").look(Changed(value.0)).look(Kept);
        });
    }
}
fn work(n: u32, seed: u8) -> PresentWork {
    let mut sim = Sim::new::<Instances>(n, 1, Identity::default()).unwrap();
    sim.present(&Settings::default());
    sim.edit(|w| w.insert_resource(Force(seed)));
    sim.step(1);
    sim.reset_counters();
    let report = sim.present(&Settings::default());
    let work = sim.present_work();
    assert_eq!((report.changed, report.kept), (n.into(), n.into()));
    for (owner, value) in sim.looks().instances::<Changed>() {
        assert_eq!(*value, Changed(1));
        assert_eq!(
            sim.looks().row::<Changed>(owner).unwrap().1,
            Some(&Changed(0))
        );
    }
    println!(
        "N={n} seed={seed}: replayed={} lookups={} judgments={}",
        work.replayed, work.lookups, work.judgments
    );
    work
}
#[test]
fn retained_instance_indexes_have_no_edits_at_eightfold_sizes() {
    for n in [32, 256] {
        assert_eq!(work(n, 0).replayed, 0);
    }
}
#[test]
fn seeded_repeated_ownership_edits_are_refused() {
    for n in [32, 256] {
        assert!(work(n, 1).replayed > 0);
    }
}
#[test]
fn validated_retained_keys_need_no_second_ownership_judgment() {
    for n in [32, 256] {
        assert_eq!(work(n, 0).judgments, 0);
    }
}
#[test]
fn seeded_repeated_retained_judgments_are_refused() {
    for n in [32, 256] {
        assert!(work(n, 2).judgments > 2 * u64::from(n));
    }
}

fn insertion_work(n: u32, mirror: bool) -> u64 {
    let mut sim = Sim::new::<Instances>(n, 1, Identity::default()).unwrap();
    sim.edit(|w| w.insert_resource(Force(u8::from(mirror))));
    let report = sim.present(&Settings::default());
    assert_eq!(report.added, 2 * u64::from(n));
    sim.present_work().replayed
}

#[test]
fn arriving_instances_index_each_row_once() {
    for n in [32, 256] {
        let bound = 2 * u64::from(n);
        assert_eq!(insertion_work(n, false), bound);
        assert!(insertion_work(n, true) > bound);
    }
}

#[test]
fn ordering_visits_no_key_of_a_scope_that_keeps_its_rows() {
    for n in [32, 256] {
        for repeat in [false, true] {
            let mut sim = Sim::new::<Instances>(n, 1, Identity::default()).unwrap();
            sim.present(&Settings::default());
            sim.edit(|w| w.insert_resource(Force(if repeat { 2 } else { 0 })));
            sim.step(1);
            sim.scopes.ordering_reads.set(0);
            sim.present(&Settings::default());
            let reads = sim.scopes.ordering_reads.get();
            assert_eq!(
                reads > 0,
                repeat,
                "{n} retained owners: {reads} ordering reads"
            );
        }
    }
}

fn arrival_lookup_law(sizes: [u32; 2], old_per_new: u32) {
    for n in sizes {
        for repeat in [false, true] {
            let mut sim = Sim::new::<Instances>(n * old_per_new, 1, Identity::default()).unwrap();
            sim.present(&Settings::default());
            sim.edit(|w| {
                for _ in 0..n {
                    w.spawn(Value(1));
                }
            });
            if repeat {
                sim.inject_present(PresentFault::SecondLookup);
            }
            sim.reset_counters();
            let report = sim.present(&Settings::default());
            assert_eq!(report.added, 2 * u64::from(n));
            let steps = sim.present_work().lookups;
            // A new key is matched against the published band from its first
            // candidate, so the older entities add no lookup.
            let arrivals = 2 * u64::from(n);
            let band_searches = 32 * (1 + u64::from(n).div_ceil(256));
            let bound = arrivals + band_searches;
            println!("n={n} repeat={repeat} lookups={steps} bound={bound}");
            assert_eq!(
                steps > bound,
                repeat,
                "{n} arriving instances: {steps} lookups for a bound of {bound}"
            );
        }
    }
}

#[test]
fn arriving_rows_are_resolved_in_the_index_merge() {
    arrival_lookup_law([64, 512], 1);
}

#[test]
fn growth_sized_arrivals_share_the_row_walk() {
    arrival_lookup_law([32, 256], 12);
    arrival_lookup_law([32, 256], 18);
}

#[test]
fn equal_retained_rows_cost_no_publication_write() {
    for rows in [32, 256] {
        for rewrite in [true, false] {
            let mut sim = Sim::new::<Instances>(rows / 2, 1, Identity::default()).unwrap();
            sim.present(&Settings::default());
            for changed in [0, rows / 8] {
                sim.edit(|w| {
                    w.insert_resource(Force(if rewrite { 3 } else { 4 }));
                    w.query::<&mut Value>().for_each_entity(|e, mut v| {
                        if e.index < changed {
                            v.0 += 1;
                        }
                    });
                });
                sim.reset_counters();
                let report = sim.present(&Settings::default());
                let counts = sim.counters();
                assert_eq!(counts.look_rows_written(), u64::from(rows));
                assert_eq!(report.changed, u64::from(changed));
                let writes = counts.look_rows_published();
                eprintln!("{rows} staged, {changed} changed, rewrite={rewrite}: {writes} writes");
                assert_eq!(writes == u64::from(changed), !rewrite);
            }
        }
    }
}

struct Patch<const N: u32, const FIRST: bool>;
impl<const N: u32, const FIRST: bool> Game for Patch<N, FIRST> {
    type Args = ();
    fn registration() -> Registration {
        Registration::new().list(list())
    }
    fn setup(w: &mut World, _: &()) {
        w.insert_resource(Force(0));
    }
    fn tick(_: &mut World, _: &Input, _: &()) {}
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        p.looks.rejudge_retained = w.resource::<Force>().0 == 2;
        p.global(|out| {
            let tick = w.tick().0 as u32;
            let extra = (tick != 2).then_some(N + tick);
            let keys = extra
                .filter(|_| FIRST)
                .into_iter()
                .chain(0..N)
                .chain(extra.filter(|_| !FIRST));
            for key in keys {
                out.instance(&key).look(Changed(key.into())).look(Kept);
            }
        });
    }
}

fn patch_work<const N: u32, const FIRST: bool>(repeat: bool) {
    let mut sim = Sim::new::<Patch<N, FIRST>>((), 1, Identity::default()).unwrap();
    let settings = Settings::default();
    sim.present(&settings);
    if repeat {
        sim.edit(|w| w.insert_resource(Force(2)));
    }
    let stable_keys = |run: &super::Run| {
        let start = if FIRST { run.used - 2 * N as usize } else { 0 };
        run.rows[start..start + 2 * N as usize]
            .iter()
            .map(|row| {
                let Owner::Instance { key, .. } = &row.0 .0 else {
                    unreachable!()
                };
                key.clone()
            })
            .collect::<Vec<_>>()
    };
    let keys = stable_keys(&sim.scopes.staging[0]);
    for (added, removed) in [(2, 2), (0, 2), (2, 0)] {
        sim.step(1);
        sim.reset_counters();
        let builds = sim.scopes.staging[0].index_builds;
        let report = sim.present(&settings);
        assert_eq!(
            (report.added, report.removed, report.changed),
            (added, removed, 0)
        );
        assert_eq!(report.kept, 2 * u64::from(N));
        let work = sim.present_work();
        assert_eq!(
            work.judgments > 3,
            repeat,
            "{N} first={FIRST} judgments={}",
            work.judgments
        );
        assert!(work.lookups <= report.kept + 128, "{}", work.lookups);
        let run = &sim.scopes.staging[0];
        assert_eq!(run.index_builds, builds);
        assert!(keys
            .iter()
            .zip(stable_keys(run))
            .all(|(a, b)| std::rc::Rc::ptr_eq(a, &b)));
    }
}

#[test]
fn one_instance_edit_reuses_the_other_declarations() {
    for repeat in [false, true] {
        patch_work::<128, true>(repeat);
        patch_work::<128, false>(repeat);
        patch_work::<1024, true>(repeat);
        patch_work::<1024, false>(repeat);
    }
}
