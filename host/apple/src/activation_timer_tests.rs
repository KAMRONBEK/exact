use super::*;
use crate::store::KeptStore;
use exact_plan::Value;
use exact_runner::{DataError, DataSource, StoreWrite};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

const WATCH_EVERY_PLAN: &str = r#"
component WatchClock
  state ticks = 0
  state saved = false persist
  state divisor = 1 persist
  state zero = 0
  action tick
    ticks = ticks + 1
  action fail
    ticks = 1 / zero
  task ticker mount
    every(250, tick)
  task guard key=1 / divisor
    after(1000000, tick)
  view
    column
      text `${ticks} ${saved}`
      button press=fail testId="fail"
        text "Fail"
"#;

const MIXED_TIMER_PLAN: &str = r#"
component MixedTimers
  state ticks = 0
  state saved = false persist
  action tick
    ticks = ticks + 1
  task ticker mount
    every(250, tick)
  task frameWait mount
    after(100, tick, wait=frame)
  view
    text `${ticks} ${saved}`
"#;

const NO_TIMER_PLAN: &str = r#"
component Quiet
  state saved = false persist
  view
    text `${saved}`
"#;

/// A data source whose preload stays pending until `ready` is set.
struct PendingSource(Arc<AtomicBool>);
impl DataSource for PendingSource {
    fn app_id(&self) -> &str {
        "test.exact.watch-timer"
    }
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(name.into()))
    }
    fn preload(&self) -> Result<bool, DataError> {
        Ok(self.0.load(Ordering::SeqCst))
    }
    fn when_preloaded(&self, _: Box<dyn FnOnce() + Send>) {}
}

struct ToggleReadStore {
    platform: crate::store::Platform,
    incomplete: Arc<AtomicBool>,
}
impl KeptStore for ToggleReadStore {
    fn snapshot(&self, previous: Vec<(String, Vec<u8>)>) -> crate::store::StoreRead {
        let mut read = self.platform.snapshot(previous);
        if self.incomplete.load(Ordering::SeqCst) {
            read.complete = false;
        }
        read
    }
    fn retry_snapshot(
        &self,
        previous: Vec<(String, Vec<u8>)>,
        names: &[String],
    ) -> crate::store::StoreRead {
        let mut read = self.platform.retry_snapshot(previous, names);
        if self.incomplete.load(Ordering::SeqCst) {
            read.complete = false;
        }
        read
    }
    fn write(&self, write: &StoreWrite) -> Result<(), String> {
        KeptStore::write(&self.platform, write)
    }
    fn kept_failures(&self) -> Vec<String> {
        self.platform.kept_failures()
    }
}

thread_local! {
    static TEST_PLATFORM: RefCell<Option<(crate::store::Platform, Arc<AtomicBool>)>> =
        const { RefCell::new(None) };
}

fn test_endow(_: &str, _: &str, _: bool) -> crate::store::Endowed {
    let (platform, incomplete) = TEST_PLATFORM.with(|p| p.borrow().clone().expect("test platform"));
    let snapshot = platform.snapshot(Vec::new()).values;
    crate::store::Endowed {
        snapshot,
        secrets: Some(Box::new(ToggleReadStore {
            platform,
            incomplete,
        })),
        ..crate::store::Endowed::none()
    }
}

fn test_links() -> crate::link::Links<PendingSource> {
    let mut io = crate::link::Links::<PendingSource>::ALL.io.unwrap();
    io.endow = test_endow;
    crate::link::Links {
        io: Some(io),
        ..crate::link::Links::ALL
    }
}

struct PlatformGuard;
impl Drop for PlatformGuard {
    fn drop(&mut self) {
        TEST_PLATFORM.with(|p| *p.borrow_mut() = None);
        crate::store::PLATFORM.with(|p| *p.borrow_mut() = None);
    }
}

fn with_memory_platform() -> (crate::store::Platform, Arc<AtomicBool>, PlatformGuard) {
    let store = Arc::new(ibex2::secrets::MemoryStore::new());
    crate::store::PLATFORM.with(|p| *p.borrow_mut() = Some(store));
    let bindings = crate::store::endow("").unwrap();
    let platform = crate::store::Platform::of(&bindings);
    let incomplete = Arc::new(AtomicBool::new(false));
    TEST_PLATFORM.with(|p| *p.borrow_mut() = Some((platform.clone(), incomplete.clone())));
    (platform, incomplete, PlatformGuard)
}

fn without_io() -> crate::link::Links<PendingSource> {
    crate::link::Links {
        io: None,
        ..crate::link::Links::ALL
    }
}

fn json_reply<D: DataSource>(bridge: &Bridge<D>, len: u32) -> serde_json::Value {
    serde_json::from_slice(bridge.output_bytes(len as usize)).unwrap()
}

fn decode_native_timers(value: &serde_json::Value) -> Vec<exact_runner::NativeTimer> {
    value
        .as_array()
        .expect("nativeTimers array")
        .iter()
        .map(|row| exact_runner::NativeTimer {
            index: row["index"].as_u64().unwrap() as u32,
            generation: row["generation"].as_str().unwrap().parse().unwrap(),
            due_ms: row["due"].as_f64().unwrap(),
            interval_ms: row["interval"].as_u64().unwrap() as u32,
            tolerance_ms: row["tolerance"].as_u64().unwrap() as u32,
            once: row["once"].as_bool().unwrap(),
        })
        .collect()
}

fn find_button_id(boot: &serde_json::Value, test_id: &str) -> u32 {
    boot["ops"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|op| {
            (op["op"] == "create" && op["props"]["testId"] == test_id)
                .then(|| op["id"].as_u64().unwrap() as u32)
        })
        .expect("button id in boot ops")
}

#[test]
fn unchanged_and_pending_activation_replies_keep_the_every_deadline() {
    let (_platform, _incomplete, _guard) = with_memory_platform();
    let plan = contract::compile(WATCH_EVERY_PLAN).unwrap().encode();
    let ready = Arc::new(AtomicBool::new(false));
    let mut bridge = Bridge::with_links(test_links());
    let len = bridge.boot(
        &plan,
        PendingSource(ready.clone()),
        Hooks::none(),
        200.,
        200.,
    );
    let boot = json_reply(&bridge, len);
    assert_eq!(boot["timer_due_ms"].as_f64(), Some(250.), "{boot}");
    assert!(boot.get("nativeTimers").is_none(), "{boot}");
    assert_eq!(boot["timers"], true, "{boot}");

    // Pre-activation store refresh (allow_unchanged fast path while !data_activated).
    let len = bridge.store_changed(false);
    let pre = json_reply(&bridge, len);
    assert_eq!(pre["unchanged"], true, "{pre}");
    assert_eq!(pre["timer_due_ms"].as_f64(), Some(250.), "{pre}");
    assert!(pre.get("nativeTimers").is_none(), "{pre}");
    assert_eq!(pre["timers"], true, "{pre}");

    // Pending preload reply from data_ready().
    let len = bridge.data_ready();
    let pending = json_reply(&bridge, len);
    assert_eq!(pending["pending"], true, "{pending}");
    assert_eq!(pending["timer_due_ms"].as_f64(), Some(250.), "{pending}");
    assert!(pending.get("nativeTimers").is_none(), "{pending}");
    assert_eq!(pending["timers"], true, "{pending}");

    // Activate data, then take an unchanged store turn and a repeated data_ready().
    ready.store(true, Ordering::SeqCst);
    let len = bridge.data_ready();
    let activated = json_reply(&bridge, len);
    assert!(activated["error"].is_null(), "{activated}");
    assert_eq!(
        activated["timer_due_ms"].as_f64(),
        Some(250.),
        "{activated}"
    );

    let len = bridge.store_changed(false);
    let unchanged = json_reply(&bridge, len);
    assert_eq!(unchanged["unchanged"], true, "{unchanged}");
    assert_eq!(
        unchanged["timer_due_ms"].as_f64(),
        Some(250.),
        "{unchanged}"
    );
    assert_eq!(unchanged["timers"], true, "{unchanged}");

    let len = bridge.data_ready();
    let repeat = json_reply(&bridge, len);
    assert_eq!(repeat["unchanged"], true, "{repeat}");
    assert_eq!(repeat["timer_due_ms"].as_f64(), Some(250.), "{repeat}");
    assert_eq!(repeat["timers"], true, "{repeat}");

    // Unendowed store (secrets.is_none(), via io: None).
    let mut unendowed_bridge = Bridge::with_links(without_io());
    let len = unendowed_bridge.boot(
        &plan,
        PendingSource(Arc::new(AtomicBool::new(true))),
        Hooks::none(),
        200.,
        200.,
    );
    assert_eq!(
        json_reply(&unendowed_bridge, len)["timer_due_ms"].as_f64(),
        Some(250.)
    );
    let len = unendowed_bridge.store_changed(false);
    let unendowed = json_reply(&unendowed_bridge, len);
    assert_eq!(unendowed["unchanged"], true, "{unendowed}");
    assert_eq!(
        unendowed["timer_due_ms"].as_f64(),
        Some(250.),
        "{unendowed}"
    );
    assert_eq!(unendowed["timers"], true, "{unendowed}");

    // Absence of timer_due_ms means the app has no timer.
    let quiet_plan = contract::compile(NO_TIMER_PLAN).unwrap().encode();
    let quiet_ready = Arc::new(AtomicBool::new(false));
    let mut quiet = Bridge::with_links(test_links());
    quiet.boot(
        &quiet_plan,
        PendingSource(quiet_ready.clone()),
        Hooks::none(),
        200.,
        200.,
    );
    let mut quiet_unendowed = Bridge::with_links(without_io());
    quiet_unendowed.boot(
        &quiet_plan,
        PendingSource(Arc::new(AtomicBool::new(true))),
        Hooks::none(),
        200.,
        200.,
    );
    let replies = [
        {
            let n = quiet.store_changed(false);
            json_reply(&quiet, n)
        },
        {
            let n = quiet.data_ready();
            json_reply(&quiet, n)
        },
        {
            quiet_ready.store(true, Ordering::SeqCst);
            let n = quiet.data_ready();
            json_reply(&quiet, n)
        },
        {
            let n = quiet.store_changed(false);
            json_reply(&quiet, n)
        },
        {
            let n = quiet_unendowed.store_changed(false);
            json_reply(&quiet_unendowed, n)
        },
    ];
    for json in replies {
        assert!(json.get("timer_due_ms").is_none(), "{json}");
        assert!(json.get("nativeTimers").is_none(), "{json}");
        assert_eq!(json["timers"], false, "{json}");
    }
}

#[test]
fn quiet_replies_carry_native_timers_and_keep_timer_due_ms_for_runner_wakes() {
    extern "C" fn zero_wall() -> f64 {
        0.0
    }
    let (_platform, _incomplete, _guard) = with_memory_platform();
    let plan = contract::compile(WATCH_EVERY_PLAN).unwrap().encode();
    let ready = Arc::new(AtomicBool::new(false));
    let mut bridge = Bridge::with_links(test_links());
    bridge.native_timers(true);
    bridge.set_live_clock(Some(zero_wall));
    let len = bridge.boot(
        &plan,
        PendingSource(ready.clone()),
        Hooks::none(),
        200.,
        200.,
    );
    let boot = json_reply(&bridge, len);
    assert_eq!(boot["timers"], true, "{boot}");
    assert!(boot.get("timer_due_ms").is_none(), "{boot}");
    let expected = boot["nativeTimers"].clone();
    assert_eq!(expected[0]["due"].as_f64(), Some(250.), "{boot}");

    let mut unendowed = Bridge::with_links(without_io());
    unendowed.native_timers(true);
    unendowed.set_live_clock(Some(zero_wall));
    unendowed.boot(
        &plan,
        PendingSource(Arc::new(AtomicBool::new(true))),
        Hooks::none(),
        200.,
        200.,
    );

    for (label, json) in [
        ("pre-activation unchanged", {
            let n = bridge.store_changed(false);
            json_reply(&bridge, n)
        }),
        ("pending preload", {
            let n = bridge.data_ready();
            json_reply(&bridge, n)
        }),
        ("activated", {
            ready.store(true, Ordering::SeqCst);
            let n = bridge.data_ready();
            json_reply(&bridge, n)
        }),
        ("post-activation unchanged", {
            let n = bridge.store_changed(false);
            json_reply(&bridge, n)
        }),
        ("repeated data_ready", {
            let n = bridge.data_ready();
            json_reply(&bridge, n)
        }),
        ("unendowed unchanged", {
            let n = unendowed.store_changed(false);
            json_reply(&unendowed, n)
        }),
    ] {
        assert_eq!(json["timers"], true, "{label}: {json}");
        assert!(
            json.get("timer_due_ms").is_none(),
            "{label} must keep timer_due_ms reserved for runner-owned wakes: {json}"
        );
        assert_eq!(json["nativeTimers"], expected, "{label}: {json}");
    }

    // Mixed plan: native ordinary timer + runner-owned wait timer both appear on quiet replies.
    let mixed_plan = contract::compile(MIXED_TIMER_PLAN).unwrap().encode();
    let mut mixed = Bridge::with_links(test_links());
    mixed.native_timers(true);
    mixed.set_live_clock(Some(zero_wall));
    let len = mixed.boot(
        &mixed_plan,
        PendingSource(Arc::new(AtomicBool::new(true))),
        Hooks::none(),
        200.,
        200.,
    );
    let mixed_boot = json_reply(&mixed, len);
    assert_eq!(
        mixed_boot["timer_due_ms"].as_f64(),
        Some(100.),
        "{mixed_boot}"
    );
    assert_eq!(
        mixed_boot["nativeTimers"][0]["due"].as_f64(),
        Some(250.),
        "{mixed_boot}"
    );
    mixed.data_ready();
    let len = mixed.store_changed(false);
    let mixed_unchanged = json_reply(&mixed, len);
    assert_eq!(mixed_unchanged["unchanged"], true, "{mixed_unchanged}");
    assert_eq!(mixed_unchanged["timers"], true, "{mixed_unchanged}");
    assert_eq!(
        mixed_unchanged["timer_due_ms"].as_f64(),
        Some(100.),
        "{mixed_unchanged}"
    );
    assert_eq!(
        mixed_unchanged["nativeTimers"], mixed_boot["nativeTimers"],
        "{mixed_unchanged}"
    );

    // No-timer plan with native timers enabled reports empty nativeTimers and timers:false.
    let quiet_plan = contract::compile(NO_TIMER_PLAN).unwrap().encode();
    let mut quiet = Bridge::with_links(test_links());
    quiet.native_timers(true);
    quiet.set_live_clock(Some(zero_wall));
    quiet.boot(
        &quiet_plan,
        PendingSource(Arc::new(AtomicBool::new(true))),
        Hooks::none(),
        200.,
        200.,
    );
    quiet.data_ready();
    let len = quiet.store_changed(false);
    let quiet_unchanged = json_reply(&quiet, len);
    assert_eq!(quiet_unchanged["unchanged"], true, "{quiet_unchanged}");
    assert_eq!(quiet_unchanged["timers"], false, "{quiet_unchanged}");
    assert!(
        quiet_unchanged.get("timer_due_ms").is_none(),
        "{quiet_unchanged}"
    );
    assert_eq!(
        quiet_unchanged["nativeTimers"],
        serde_json::json!([]),
        "{quiet_unchanged}"
    );
}

#[test]
fn random_turn_kinds_always_report_an_armed_deadline_for_an_every_task() {
    thread_local! {
        static RUNTIMES: RefCell<Registry<PendingSource>> = RefCell::new(Registry::default());
    }
    static LIVE_WALL: AtomicU64 = AtomicU64::new(0);
    extern "C" fn live_wall() -> f64 {
        f64::from_bits(LIVE_WALL.load(Ordering::SeqCst))
    }
    struct RuntimeGuard(u32);
    impl Drop for RuntimeGuard {
        fn drop(&mut self) {
            RUNTIMES.with(|r| {
                r.borrow_mut().destroy(self.0);
            });
        }
    }

    let plan = contract::compile(WATCH_EVERY_PLAN).unwrap().encode();
    for native in [false, true] {
        let mut seen = [0usize; 6];
        let mut seen_pending_preload = false;
        let mut seen_pending_read = false;
        let mut seen_pending_activation = false;
        for seed in [1u64, 7, 42, 999] {
            let (platform, incomplete, _platform_guard) = with_memory_platform();
            let ready = Arc::new(AtomicBool::new(false));
            let mut state = seed;
            let mut next = || {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((state >> 33) as usize) % 6
            };
            LIVE_WALL.store(0.0f64.to_bits(), Ordering::SeqCst);
            let rt = RUNTIMES.with(|r| r.borrow_mut().create_linked(test_links()));
            let _rt_guard = RuntimeGuard(rt);
            let fail_id = with_runtime(
                &RUNTIMES,
                rt,
                false,
                |bridge, hooks| {
                    if native {
                        bridge.native_timers(true);
                        bridge.set_live_clock(Some(live_wall));
                    }
                    let len = bridge.boot(&plan, PendingSource(ready.clone()), hooks, 200., 200.);
                    let boot = json_reply(bridge, len);
                    find_button_id(&boot, "fail")
                },
                |_| panic!("boot runtime must be available"),
            );
            let mut saved = false;
            let mut activated = false;
            let mut clock = 0.0f64;

            for step in 0..70 {
                if step == 10 {
                    ready.store(true, Ordering::SeqCst);
                    with_runtime(
                        &RUNTIMES,
                        rt,
                        false,
                        |bridge, _| {
                            let len = bridge.data_ready();
                            let out = json_reply(bridge, len);
                            assert!(out["error"].is_null(), "{out}");
                            let expected = bridge.host.as_ref().unwrap().runner();
                            if native {
                                assert_eq!(
                                    decode_native_timers(&out["nativeTimers"]),
                                    expected.native_timers()
                                );
                            } else {
                                assert_eq!(out["timer_due_ms"].as_f64(), expected.timer_due_ms());
                            }
                            assert_eq!(out["timers"], true);
                        },
                        |_| panic!("runtime must be available"),
                    );
                    activated = true;
                }
                let kind = next();
                seen[kind] += 1;
                let (due_before, native_before) = with_runtime(
                    &RUNTIMES,
                    rt,
                    false,
                    |bridge, _| {
                        let runner = bridge.host.as_ref().unwrap().runner();
                        (runner.timer_due_ms(), runner.native_timers())
                    },
                    |_| panic!("runtime must be available"),
                );
                if native {
                    assert!(
                        due_before.is_none(),
                        "native={native} seed={seed} step={step}"
                    );
                    assert!(
                        !native_before.is_empty(),
                        "native={native} seed={seed} step={step}"
                    );
                } else {
                    assert!(
                        due_before.is_some(),
                        "native={native} seed={seed} step={step}"
                    );
                }

                let json = match kind {
                    0 => {
                        // Timer turn: fire the runner or native wake on the registered runtime.
                        with_runtime(
                            &RUNTIMES,
                            rt,
                            false,
                            |bridge, _| {
                                let len = if native {
                                    let row = native_before
                                        .iter()
                                        .min_by(|a, b| a.due_ms.total_cmp(&b.due_ms))
                                        .unwrap();
                                    clock = clock.max(row.due_ms);
                                    LIVE_WALL.store(clock.to_bits(), Ordering::SeqCst);
                                    bridge.fire_native_timer(row.index, row.generation, clock)
                                } else {
                                    clock = clock.max(due_before.unwrap());
                                    bridge.advance(clock, 0)
                                };
                                json_reply(bridge, len)
                            },
                            |_| panic!("runtime must be available"),
                        )
                    }
                    1 => {
                        // Store changed: flip persisted state and refresh the registered runtime.
                        saved = !saved;
                        platform
                            .write(&StoreWrite {
                                durable: false,
                                name: "exact.state.saved".into(),
                                value: Some(if saved {
                                    b"true".to_vec()
                                } else {
                                    b"false".to_vec()
                                }),
                            })
                            .unwrap();
                        incomplete.store(false, Ordering::SeqCst);
                        with_runtime(
                            &RUNTIMES,
                            rt,
                            false,
                            |bridge, _| {
                                let len = bridge.store_changed(false);
                                let out = json_reply(bridge, len);
                                if activated {
                                    assert!(
                                        out.get("unchanged").is_none(),
                                        "native={native} seed={seed} step={step}: {out}"
                                    );
                                    assert_eq!(
                                        bridge.host.as_ref().unwrap().runner().persisted("saved"),
                                        Some(Value::Bool(saved))
                                    );
                                } else {
                                    assert_eq!(out["storeActivationPending"], true, "{out}");
                                    seen_pending_activation = true;
                                }
                                out
                            },
                            |_| panic!("runtime must be available"),
                        )
                    }
                    2 => {
                        // Store unchanged / pending preload / incomplete read.
                        let want_incomplete = activated && step % 3 == 0;
                        incomplete.store(want_incomplete, Ordering::SeqCst);
                        let out = with_runtime(
                            &RUNTIMES,
                            rt,
                            false,
                            |bridge, _| {
                                let len = if step % 2 == 0 {
                                    bridge.store_changed(false)
                                } else {
                                    bridge.data_ready()
                                };
                                json_reply(bridge, len)
                            },
                            |_| panic!("runtime must be available"),
                        );
                        incomplete.store(false, Ordering::SeqCst);
                        if out["pending"] == true {
                            seen_pending_preload = true;
                        }
                        if out["storeReadPending"] == true {
                            seen_pending_read = true;
                        }
                        if out["storeActivationPending"] == true {
                            seen_pending_activation = true;
                        }
                        out
                    }
                    3 => {
                        // Resume: catch up the clock (before or past the deadline).
                        clock += if step % 2 == 0 { 100.0 } else { 300.0 };
                        LIVE_WALL.store(clock.to_bits(), Ordering::SeqCst);
                        with_runtime(
                            &RUNTIMES,
                            rt,
                            false,
                            |bridge, _| {
                                let len = bridge.advance(clock, 0);
                                json_reply(bridge, len)
                            },
                            |_| panic!("runtime must be available"),
                        )
                    }
                    4 => {
                        // Error: alternate a failing button press and (once activated) a refused store change.
                        if !activated || step % 2 == 0 {
                            with_runtime(
                                &RUNTIMES,
                                rt,
                                false,
                                |bridge, _| {
                                    let len = bridge.dispatch(fail_id, 0, 0, clock);
                                    let out = json_reply(bridge, len);
                                    assert!(
                                        out["error"].is_string(),
                                        "native={native} seed={seed} step={step}: {out}"
                                    );
                                    out
                                },
                                |_| panic!("runtime must be available"),
                            )
                        } else {
                            platform
                                .write(&StoreWrite {
                                    durable: false,
                                    name: "exact.state.divisor".into(),
                                    value: Some(b"0".to_vec()),
                                })
                                .unwrap();
                            let out = with_runtime(
                                &RUNTIMES,
                                rt,
                                false,
                                |bridge, _| {
                                    let len = bridge.store_changed(false);
                                    let out = json_reply(bridge, len);
                                    assert!(
                                        out["error"].is_string(),
                                        "native={native} seed={seed} step={step}: {out}"
                                    );
                                    out
                                },
                                |_| panic!("runtime must be available"),
                            );
                            platform
                                .write(&StoreWrite {
                                    durable: false,
                                    name: "exact.state.divisor".into(),
                                    value: Some(b"1".to_vec()),
                                })
                                .unwrap();
                            with_runtime(
                                &RUNTIMES,
                                rt,
                                false,
                                |bridge, _| {
                                    let len = bridge.store_changed(false);
                                    assert!(json_reply(bridge, len)["error"].is_null());
                                },
                                |_| panic!("runtime must be available"),
                            );
                            out
                        }
                    }
                    5 => {
                        // Busy: re-enter THIS registered, booted runtime while it is borrowed.
                        with_runtime(
                            &RUNTIMES,
                            rt,
                            false,
                            |_, _| {
                                let len = with_runtime(
                                    &RUNTIMES,
                                    rt,
                                    false,
                                    |_, _| {
                                        panic!("re-entrant call must not reach the borrowed host")
                                    },
                                    |len| len as usize,
                                );
                                REFUSAL
                                    .with(|r| serde_json::from_slice(&r.borrow()[..len]).unwrap())
                            },
                            |_| panic!("outer runtime handle must be available"),
                        )
                    }
                    _ => unreachable!(),
                };

                let (due_after, native_after) = with_runtime(
                    &RUNTIMES,
                    rt,
                    false,
                    |bridge, _| {
                        let runner = bridge.host.as_ref().unwrap().runner();
                        (runner.timer_due_ms(), runner.native_timers())
                    },
                    |_| panic!("runtime must be available after turn"),
                );
                if json["busy"] == true {
                    assert_eq!(
                        due_after, due_before,
                        "native={native} seed={seed} step={step}: busy must keep deadline"
                    );
                    assert_eq!(
                        native_after, native_before,
                        "native={native} seed={seed} step={step}: busy must keep native timers"
                    );
                } else if native {
                    assert!(
                        due_after.is_none(),
                        "native={native} seed={seed} step={step}: {json}"
                    );
                    assert!(
                        json.get("timer_due_ms").is_none(),
                        "native={native} seed={seed} step={step}: {json}"
                    );
                    assert!(
                        !native_after.is_empty(),
                        "native={native} seed={seed} step={step}: {json}"
                    );
                    assert_eq!(
                        decode_native_timers(&json["nativeTimers"]),
                        native_after,
                        "native={native} seed={seed} step={step}: {json}"
                    );
                    assert_eq!(
                        json["timers"], true,
                        "native={native} seed={seed} step={step}: {json}"
                    );
                } else {
                    let due = due_after.expect("every() remains armed");
                    assert_eq!(
                        json["timer_due_ms"].as_f64(),
                        Some(due),
                        "native={native} seed={seed} step={step} kind={kind}: {json}"
                    );
                    assert!(
                        json.get("nativeTimers").is_none(),
                        "native={native} seed={seed} step={step} kind={kind}: {json}"
                    );
                    assert_eq!(
                        json["timers"], true,
                        "native={native} seed={seed} step={step} kind={kind}: {json}"
                    );
                }
            }
        }
        assert!(
            seen.iter().all(|&n| n > 0),
            "native={native}: every turn kind ran: {seen:?}"
        );
        assert!(seen_pending_preload, "native={native}: pending preload ran");
        assert!(seen_pending_read, "native={native}: pending read ran");
        assert!(
            seen_pending_activation,
            "native={native}: pending activation ran"
        );
    }
}
