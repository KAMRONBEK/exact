//! One changed declaration searches once and allocates nothing after warming.
#[cfg(debug_assertions)]
#[path = "../../store/tests/alloc.rs"]
mod allocations;
use exact_game_core::*;
#[derive(Clone, Copy, Debug, PartialEq, Data)]
struct Value(u32);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen(u32);
components! { saved: [Value], looks: [Seen], }
struct Field;
impl Game for Field {
    type Args = u32;
    fn registration() -> Registration {
        Registration::new().list(list())
    }
    fn setup(w: &mut World, n: &u32) {
        for _ in 0..*n {
            w.spawn(Value(0));
        }
    }
    fn tick(w: &mut World, _: &Input, _: &u32) {
        w.query::<&mut Value>().for_each(|mut v| v.0 += 1);
    }
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        p.each::<Value>(w, |e, _, out| {
            out.look(Seen(w.require::<Value>(e).0));
        });
    }
}
#[cfg(debug_assertions)]
fn cost(n: u32, fault: Option<PresentFault>) -> bool {
    let mut sim = Sim::new::<Field>(n, 1, Identity::default()).unwrap();
    for _ in 0..8 {
        sim.step(1);
        sim.present(&Settings::default());
    }
    if let Some(fault) = fault {
        sim.inject_present(fault);
    }
    sim.step(1);
    sim.reset_counters();
    let before = allocations::allocations();
    let report = sim.present(&Settings::default());
    let allocated = allocations::allocations() - before;
    let lookups = sim.present_work().lookups;
    println!(
        "N={n} changed={} allocations={allocated} lookups={lookups}",
        report.changed
    );
    report.changed == u64::from(n) && allocated == 0 && lookups == u64::from(n)
}
#[cfg(debug_assertions)]
#[test]
fn changed_declarations_search_once_without_allocating() {
    for n in [1_000, 64_000] {
        assert!(cost(n, None));
    }
}
#[test]
#[ignore = "release measurement, five runs interleaved with the starting revision"]
fn changed_declaration_timing() {
    let n = 64_000;
    let mut sim = Sim::new::<Field>(n, 1, Identity::default()).unwrap();
    let mut times = Vec::new();
    for i in 0..120 {
        sim.step(1);
        let now = std::time::Instant::now();
        let report = sim.present(&Settings::default());
        let ns = now.elapsed().as_nanos();
        assert_eq!(report.added + report.changed, u64::from(n));
        if i >= 20 {
            times.push(ns);
        }
    }
    times.sort_unstable();
    println!(
        "changed N={n} median={}ns per_scope={}ns range={}..{}ns",
        times[50],
        times[50] as f64 / f64::from(n),
        times[0],
        times[99]
    );
}

#[cfg(debug_assertions)]
#[test]
fn seeded_second_lookup_and_fresh_vector_are_refused() {
    for n in [1_000, 64_000] {
        for fault in [PresentFault::SecondLookup, PresentFault::FreshRun] {
            assert!(!cost(n, Some(fault)));
        }
    }
}

#[cfg(debug_assertions)]
fn lookup_work(n: u32, seed: bool) -> bool {
    let mut sim = Sim::new::<Field>(n, 1, Identity::default()).unwrap();
    for _ in 0..8 {
        sim.step(1);
        sim.present(&Settings::default());
    }
    if seed {
        sim.inject_present(PresentFault::SearchRetainedSlot);
    }
    sim.step(1);
    sim.reset_counters();
    sim.present(&Settings::default());
    let steps = sim.present_work().lookups;
    println!("lookup work N={n} steps={steps} bound={n} seed={seed}");
    steps <= u64::from(n)
}
#[cfg(debug_assertions)]
#[test]
fn a_warm_declaration_uses_one_index_step() {
    const PENDING: bool = false;
    for n in [1_000, 64_000] {
        assert_eq!(lookup_work(n, false), !PENDING);
    }
}
#[cfg(debug_assertions)]
#[test]
fn seeded_researching_a_retained_slot_is_refused() {
    for n in [1_000, 64_000] {
        assert!(!lookup_work(n, true));
    }
}

#[cfg(debug_assertions)]
#[test]
fn stable_overlay_reuses_declarations() {
    struct Overlay;
    impl Game for Overlay {
        type Args = ();
        fn registration() -> Registration {
            Registration::new().list(list())
        }
        fn setup(_: &mut World, _: &()) {}
        fn tick(_: &mut World, _: &Input, _: &()) {}
        fn view(_: &Read, v: &mut ViewTick) {
            for i in 0..v.size_pixels()[0] {
                v.instance(&i).look(Seen(i));
            }
        }
    }

    let mut sim = Sim::new::<Overlay>((), 1, Identity::default()).unwrap();
    let settings = Settings::default();
    for n in [125, 1000] {
        let mut view = View::new(
            ViewId(0),
            Size {
                width: n as f32,
                height: 1.,
            },
            1.,
        );
        for tick in 0..4 {
            sim.step(1);
            sim.present(&settings);
            let before = allocations::allocations();
            let report = sim.view(&mut view, &settings);
            let calls = allocations::allocations() - before;
            if tick == 0 {
                assert_eq!(report.added, n);
                assert!(calls > 0);
            } else {
                assert_eq!(
                    report,
                    ViewReport {
                        kept: n,
                        ..ViewReport::default()
                    }
                );
                assert_eq!(calls, 0, "{n} stable rows");
            }
        }
    }
}
