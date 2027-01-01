//! The shared library tests plus Swift-specific executor, codec, and limit tests (LLP 1279).
#![cfg(exact_swift_fixture)]

use exact_js_value::slab::{encode_rows, ColumnKind, SlabLayout, StringOffsetUnit};
use exact_library_abi as abi;
use exact_library_carrier::{
    Answer, Carrier, Export, Failure, Library, Replies, Reply, Request, Services, Table, Token,
};
use exact_library_fixtures::{Best, BestFunction, SOURCES, TYPES};
use exact_library_swift_fixture::{
    exact_library_careless_swift, exact_library_notes_serial_swift, exact_library_notes_swift,
    exact_library_waiting_swift, swift_careless_bg_status, swift_careless_deinit_count,
    swift_careless_reset_close_probes, swift_careless_take_read_at_close,
    swift_value_encode_sample, swift_value_roundtrip,
};
use exact_plan::Value;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{channel, Receiver, Sender},
        Mutex,
    },
    time::Duration,
};

fn libraries() -> Vec<(&'static str, Library)> {
    let swift = unsafe { Library::new(exact_library_notes_swift(&abi::Platform::NONE)) };
    vec![("Swift", swift.unwrap())]
}

include!("../../../carrier/tests/shared/suite.rs");

fn careless() -> Session {
    let library =
        unsafe { Library::new(exact_library_careless_swift(&abi::Platform::NONE)) }.unwrap();
    Session::new(library)
}

#[test]
fn swift_value_codec_matches_rust_byte_for_byte() {
    // 1. Sample record from `app-library/sdk/src/value.rs` encoded on both sides.
    let rust_sample = exact_app::__private::Value::Record(vec![
        exact_app::__private::Value::Number(-1.5),
        exact_app::__private::Value::Bool(true),
        "héllo".into(),
        exact_app::__private::Value::Unit,
        exact_app::__private::Value::Option(None),
        exact_app::__private::Value::some(exact_app::__private::Value::List(vec![
            "".into(),
            exact_app::__private::Value::Number(9e15),
        ])),
    ]);
    let mut rust_bytes = Vec::new();
    rust_sample.encode(&mut rust_bytes);
    let plan = Value::from_bytes(&rust_bytes).unwrap();
    assert_eq!(plan.to_bytes(), rust_bytes);

    let mut swift_bytes = vec![0u8; 256];
    let len = unsafe { swift_value_encode_sample(swift_bytes.as_mut_ptr(), swift_bytes.len()) };
    assert!(len > 0);
    swift_bytes.truncate(len as usize);
    assert_eq!(swift_bytes, rust_bytes);

    // 2. Round-trip rich values through Swift decode + encode and compare exact bytes.
    let cases = [
        exact_app::__private::Value::Number(0.0),
        exact_app::__private::Value::Number(-0.0),
        exact_app::__private::Value::Number(f64::MIN_POSITIVE),
        exact_app::__private::Value::Bool(false),
        exact_app::__private::Value::Bool(true),
        exact_app::__private::Value::Text("".into()),
        exact_app::__private::Value::Text("héllo 🚀 日本語".into()),
        exact_app::__private::Value::Unit,
        exact_app::__private::Value::Option(None),
        exact_app::__private::Value::some(exact_app::__private::Value::Option(None)),
        exact_app::__private::Value::List(vec![]),
        exact_app::__private::Value::Record(vec![]),
        rust_sample,
    ];
    for case in &cases {
        let mut encoded = Vec::new();
        case.encode(&mut encoded);
        let mut out = vec![0u8; encoded.len() + 16];
        let written = unsafe {
            swift_value_roundtrip(encoded.as_ptr(), encoded.len(), out.as_mut_ptr(), out.len())
        };
        assert_eq!(written as usize, encoded.len());
        assert_eq!(&out[..encoded.len()], &encoded[..]);
        // Truncated inputs are rejected at every cut point.
        for end in 0..encoded.len() {
            let cut = unsafe {
                swift_value_roundtrip(encoded.as_ptr(), end, out.as_mut_ptr(), out.len())
            };
            assert_eq!(cut, -1, "truncated at {end}");
        }
        // Trailing garbage is rejected.
        let mut with_tail = encoded.clone();
        with_tail.push(0);
        let tail = unsafe {
            swift_value_roundtrip(
                with_tail.as_ptr(),
                with_tail.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(tail, -1);
    }

    // 3. Nesting limit: 64 levels decode; 65 levels are rejected, matching Rust `DEEPEST`.
    let nested = |depth: usize| {
        let mut v = exact_app::__private::Value::Unit;
        for _ in 0..depth {
            v = exact_app::__private::Value::some(v);
        }
        let mut out = Vec::new();
        v.encode(&mut out);
        out
    };
    let mut scratch = vec![0u8; 256];
    let ok64 = nested(64);
    assert_eq!(
        unsafe {
            swift_value_roundtrip(
                ok64.as_ptr(),
                ok64.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        ok64.len() as isize
    );
    let fail65 = nested(65);
    assert_eq!(
        unsafe {
            swift_value_roundtrip(
                fail65.as_ptr(),
                fail65.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        -1
    );

    // 4. Invalid UTF-8 in text is rejected.
    let invalid_utf8 = [2u8, 2, 0, 0, 0, 0xFF, 0xFE];
    assert_eq!(
        unsafe {
            swift_value_roundtrip(
                invalid_utf8.as_ptr(),
                invalid_utf8.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        -1
    );
}

#[test]
fn swift_executor_stays_on_turn_thread_and_wakes_from_other_threads() {
    let session = careless();
    let checked = session.ask("thread checks", vec![]);
    let (token, _) = session.sent();
    session.replies.give(token, ok(200, ""));
    let Value::Record(fields) = value(&checked).unwrap() else {
        panic!("expected record");
    };
    assert_eq!(fields[0], Value::Bool(true), "async helper on turn thread");
    assert_eq!(
        fields[1],
        Value::Bool(true),
        "after Task.yield on turn thread"
    );
    assert_eq!(fields[2], Value::Bool(true), "async let on turn thread");
    assert_eq!(
        fields[3],
        Value::Bool(true),
        "TaskGroup child on turn thread"
    );
    assert_eq!(
        fields[4],
        Value::Bool(true),
        "after HTTP reply on turn thread"
    );
    assert_eq!(
        fields[5],
        Value::Bool(true),
        "ExactApp.thread ran off turn thread"
    );
    assert_eq!(
        fields[6],
        Value::Bool(true),
        "after thread woke Exact on turn thread"
    );
    assert_eq!(
        fields[7],
        Value::Bool(true),
        "author unstructured Task ran on global pool"
    );
    assert_eq!(
        fields[8],
        Value::Bool(true),
        "after author Task woke Exact on turn thread"
    );
    session.carrier.close();
}

#[test]
fn a_table_that_is_kept_twice_stays_until_both_are_released() {
    let session = careless();
    let table = Table::new(&[1; 100_000]);
    let (_, sum) = session.ask_with("keep twice", vec![], vec![table]);
    session.replies.give(session.sent().0, ok(200, ""));
    assert_eq!(value(&sum), Ok(Value::Number(100_000.0)));
    // A library that released a table too often would have ended and restarted.
    let sent = session.ask("send", vec![]);
    for _ in 0..3 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sent), Ok(Value::Number(3.0)));
    session.carrier.close();
}

#[test]
fn a_kept_table_stays_when_one_of_two_tasks_is_cancelled() {
    let session = careless();
    let table = Table::new(&[1; 100_000]);
    let (_, sum) = session.ask_with("keep and cancel", vec![], vec![table]);
    session.replies.give(session.sent().0, ok(200, ""));
    assert_eq!(value(&sum), Ok(Value::Number(100_000.0)));
    session.carrier.close();
}

#[test]
fn a_call_that_always_yields_holds_no_other_and_close_is_bounded() {
    let session = careless();
    let spins = session.ask("spin", vec![]);
    assert_eq!(session.get("sign out", vec![]), Ok(Value::Number(0.0)));
    assert!(matches!(value(&spins), Err(Failure::Unavailable(_))));

    let (spin, _spins) = session.ask_with("spin", vec![], vec![]);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held), Ok(Value::Number(1.0)));
    session.carrier.drop_call(spin);
    close_bounded(session.carrier);

    // Even a task that ignores cancellation must not prevent `close` from ending.
    let session = careless();
    let stuck = session.ask("spin uncooperative", vec![]);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1, 2])]);
    assert_eq!(value(&held), Ok(Value::Number(2.0)));
    close_bounded(session.carrier);
    assert!(matches!(value(&stuck), Err(Failure::Unavailable(_))));
}

#[test]
fn native_batches_and_kept_tables_have_no_16_mib_or_256_mib_cap() {
    let session = careless();
    let large = session.ask("large", vec![]);
    assert_eq!(value(&large).unwrap().text().len(), 18usize << 20);

    let post = session.ask("large post", vec![]);
    let (token, req) = session.sent();
    assert_eq!(req.body.unwrap().bytes().len(), 18usize << 20);
    session.replies.give(token, ok(201, ""));
    assert_eq!(value(&post), Ok(Value::Number(201.0)));

    let chunk = Table::new(&vec![7u8; 96usize << 20]);
    let mut kept_calls = Vec::new();
    for _ in 0..3 {
        let (_, ans) = session.ask_with("keep large", vec![], vec![chunk.clone()]);
        kept_calls.push(ans);
    }
    let tokens: Vec<_> = (0..3).map(|_| session.sent().0).collect();
    for token in tokens {
        session.replies.give(token, ok(200, ""));
    }
    for ans in kept_calls {
        assert_eq!(value(&ans), Ok(Value::Number((96usize << 20) as f64)));
    }
    session.carrier.close();
}

#[test]
fn a_call_dropped_in_the_same_batch_never_runs() {
    let library = unsafe { Library::new(exact_library_notes_swift(&abi::Platform::NONE)) }.unwrap();
    let session = Session::new(library);
    assert_eq!(session.get("count", vec![]), Ok(count(1, false)));

    let open = session.block();
    let (dropped_count, _) = session.ask_with("count", vec![], vec![]);
    session.carrier.drop_call(dropped_count);
    let (dropped_signout, _) = session.ask_with("signOut", vec![], vec![]);
    session.carrier.drop_call(dropped_signout);
    drop(open);

    // `block()` itself called `count` once (count = 2); neither dropped call may have run.
    assert_eq!(session.get("count", vec![]), Ok(count(3, false)));
    // A second call confirms the dropped `signOut` did not reopen the library.
    assert_eq!(session.get("count", vec![]), Ok(count(4, false)));
    session.carrier.close();
}

#[test]
fn malformed_events_return_code_two_without_trapping() {
    unsafe extern "C" fn noop_wake(_: *mut c_void, _: u64) {}
    let lib = unsafe { &*exact_library_careless_swift(&abi::Platform::NONE) };
    let host = abi::Host {
        opening: 1,
        context: std::ptr::null_mut(),
        wake: noop_wake,
    };
    let app = unsafe { (lib.open)(&host) };
    assert!(!app.is_null());

    let run_turn = |records: &[u8], views: &[abi::View]| -> i32 {
        let events = abi::Batch {
            records: abi::Bytes {
                data: records.as_ptr(),
                length: records.len(),
            },
            views: if views.is_empty() {
                std::ptr::null()
            } else {
                views.as_ptr()
            },
            view_count: views.len(),
        };
        let mut work = abi::Batch {
            records: abi::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: std::ptr::null(),
            view_count: 0,
        };
        let rc = unsafe { (lib.turn)(app, &events, &mut work) };
        if rc == 0 {
            unsafe { (lib.release)(app) };
        }
        rc
    };

    let opened = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::OPENED)),
        Value::Bool(false),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&opened, &[]), 0);

    // Invalid encoding returns code 2.
    assert_eq!(run_turn(&[255], &[]), 2);

    // Out-of-range event kind (2^32 + 1) must return code 2 instead of trapping.
    let bad_kind = Value::list(vec![Value::list(vec![
        Value::Number(4_294_967_297.0),
        Value::Bool(false),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_kind, &[]), 2);

    // Out-of-range view index (2^32) must return code 2.
    let one_byte = [1u8];
    let one_view = [abi::View {
        handle: 1,
        bytes: abi::Bytes {
            data: one_byte.as_ptr(),
            length: one_byte.len(),
        },
    }];
    let bad_place = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::CALL)),
        Value::Number(1.0),
        Value::str("hold"),
        Value::list(vec![]),
        Value::list(vec![Value::Number(4_294_967_296.0)]),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_place, &one_view), 2);

    // Malformed reply headers must return code 2 without trapping.
    let bad_reply_headers = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::REPLY)),
        Value::Number(1.0),
        Value::Number(200.0),
        Value::list(vec![Value::list(vec![Value::str("only-name")])]),
        Value::Number(0.0),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_reply_headers, &one_view), 2);

    unsafe { (lib.close)(app) };
}

static PROBE_LOCK: Mutex<()> = Mutex::new(());

fn close_bounded(carrier: Carrier) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        carrier.close();
        let _ = tx.send(());
    });
    rx.recv_timeout(LONG)
        .expect("carrier.close() did not finish within limit");
}

fn block_careless(session: &Session) -> Sender<()> {
    let (inside, entered) = channel();
    let (open, gate) = channel::<()>();
    let none = Value::list(vec![]).to_bytes();
    session.carrier.ask("noop", none, vec![], move |_| {
        inside.send(()).unwrap();
        let _ = gate.recv();
    });
    entered.recv_timeout(LONG).unwrap();
    open
}

#[test]
fn close_waits_for_kept_readers_even_when_tasks_are_still_live() {
    let _guard = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Case A: call awaiting an unstructured Task reading a Kept table.
    unsafe { swift_careless_reset_close_probes() };
    let session = careless();
    let table = Table::new(&[0x5a; 4_096]);
    let (_, reader) = session.ask_with("bg kept task", vec![], vec![table]);
    while session.get("bg entered", vec![]) != Ok(Value::Bool(true)) {
        assert!(waits(&reader));
    }
    close_bounded(session.carrier);
    assert_eq!(
        unsafe { swift_careless_bg_status() },
        2,
        "close() returned before unstructured Task finished reading Kept"
    );
    assert!(matches!(value(&reader), Err(Failure::Unavailable(_))));

    // Case B: detached reader holding Kept alongside an uncooperative spinning call.
    unsafe { swift_careless_reset_close_probes() };
    let session2 = careless();
    let table2 = Table::new(&[0x5a; 4_096]);
    let (_, started) = session2.ask_with("bg kept detached", vec![], vec![table2]);
    assert_eq!(value(&started), Ok(Value::Unit));
    while session2.get("bg entered", vec![]) != Ok(Value::Bool(true)) {}
    let stuck = session2.ask("spin uncooperative", vec![]);
    assert_eq!(session2.get("noop", vec![]), Ok(Value::Unit));
    close_bounded(session2.carrier);
    assert_eq!(
        unsafe { swift_careless_bg_status() },
        2,
        "close() skipped waiting for Kept while spin uncooperative was live"
    );
    assert!(matches!(value(&stuck), Err(Failure::Unavailable(_))));
}

#[test]
fn crash_mid_wave_does_not_deadlock_close_or_drop_remaining_jobs() {
    // 1. Notes: `sum(0)` thread running when `crash` and `count` arrive in the same wave.
    let library = unsafe { Library::new(exact_library_notes_swift(&abi::Platform::NONE)) }.unwrap();
    let (table, _) = orders(256);
    let session = Session::new(library);
    let (_, sum) = session.ask_with("sum", vec![Value::Number(0.0)], vec![table]);
    while session.get("reading", vec![]) != Ok(Value::Bool(true)) {
        assert!(waits(&sum));
    }
    let open = session.block();
    let crashed = session.ask("crash", vec![]);
    let counted = session.ask("count", vec![]);
    drop(open);
    let short = Duration::from_secs(3);
    assert!(matches!(
        crashed
            .recv_timeout(short)
            .expect("crash did not deadlock close"),
        Err(Failure::Unavailable(_))
    ));
    assert!(matches!(
        counted
            .recv_timeout(short)
            .expect("count did not deadlock close"),
        Err(Failure::Unavailable(_))
    ));
    assert!(matches!(
        sum.recv_timeout(short).expect("sum ended cleanly"),
        Err(Failure::Unavailable(_))
    ));
    assert_eq!(session.get("count", vec![]), Ok(count(1, true)));
    close_bounded(session.carrier);

    // 2. Careless: `keep and wait` reply arrives in the same wave after `crash`.
    let session2 = careless();
    let (_, kept_wait) = session2.ask_with("keep and wait", vec![], vec![Table::new(&[1; 1024])]);
    let (tok, _) = session2.sent();
    let open2 = block_careless(&session2);
    let crashed2 = session2.ask("crash", vec![]);
    session2.replies.give(tok, ok(200, ""));
    drop(open2);
    assert!(matches!(
        crashed2
            .recv_timeout(short)
            .expect("crash2 did not deadlock"),
        Err(Failure::Unavailable(_))
    ));
    assert!(matches!(
        kept_wait
            .recv_timeout(short)
            .expect("kept_wait ended cleanly"),
        Err(Failure::Unavailable(_))
    ));
    close_bounded(session2.carrier);
}

#[test]
fn close_breaks_stored_continuation_cycle_and_runs_deinit() {
    let _guard = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe { swift_careless_reset_close_probes() };
    let session = careless();
    assert_eq!(session.get("track deinit", vec![]), Ok(Value::Unit));
    let borrowed = session.ask("borrow", vec![]);
    assert_eq!(session.get("noop", vec![]), Ok(Value::Unit));
    close_bounded(session.carrier);
    assert!(matches!(value(&borrowed), Err(Failure::Unavailable(_))));
    assert_eq!(
        unsafe { swift_careless_deinit_count() },
        1,
        "App.deinit must run on close even when a CheckedContinuation was stored on self"
    );
}

#[test]
fn tracked_thread_releases_kept_without_waiting_for_a_later_turn() {
    static RELEASES: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn spy_turn(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        let base = unsafe { &*exact_library_notes_swift(&abi::Platform::NONE) };
        let rc = unsafe { (base.turn)(app, events, work) };
        if rc == 0 {
            let out = unsafe { &*work };
            if out.records.length > 0 && !out.records.data.is_null() {
                let bytes =
                    unsafe { std::slice::from_raw_parts(out.records.data, out.records.length) };
                if let Ok(Value::List(records)) = Value::from_bytes(bytes) {
                    for rec in records.iter() {
                        if let Value::List(fields) = rec {
                            if let Some(Value::Number(kind)) = fields.first() {
                                if *kind == f64::from(abi::work::RELEASE) {
                                    RELEASES.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
            }
        }
        rc
    }
    let base = unsafe { &*exact_library_notes_swift(&abi::Platform::NONE) };
    let wrapped = Box::leak(Box::new(abi::Library {
        turn: spy_turn,
        ..*base
    }));
    RELEASES.store(0, Ordering::Relaxed);

    let (table, expected) = orders(64);
    let session = Session::new(unsafe { Library::new(wrapped) }.unwrap());
    for i in 1..=50u32 {
        let (_, sum) = session.ask_with("sum", vec![Value::Number(1.0)], vec![table.clone()]);
        assert_eq!(value(&sum), Ok(Value::Number(expected.total)));
        assert_eq!(
            RELEASES.load(Ordering::Relaxed),
            i,
            "Kept table must be released in the same turn `sum` answers (iteration {i})"
        );
    }
    close_bounded(session.carrier);
}

#[test]
fn deeply_nested_return_value_fails_only_the_call() {
    let session = careless();
    let deep = session.get("deep", vec![Value::Number(100.0)]);
    assert!(
        matches!(deep, Err(Failure::App { ref code, .. }) if code == "E_TOO_DEEP"),
        "expected E_TOO_DEEP, got {deep:?}"
    );
    // The library stayed open (not restarted after failure) and still answers calls.
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1, 2, 3])]);
    assert_eq!(value(&held), Ok(Value::Number(3.0)));
    // Deeper values also fail cleanly without overflowing the stack during encoding.
    let deeper = session.get("deep", vec![Value::Number(2_000.0)]);
    assert!(
        matches!(deeper, Err(Failure::App { ref code, .. }) if code == "E_TOO_DEEP"),
        "expected E_TOO_DEEP for depth 2000, got {deeper:?}"
    );
    session.carrier.close();
}

#[test]
fn a_dropped_call_leaves_nothing_behind_that_another_waits_for() {
    let session = careless();
    let (lend, _lent) = session.ask_with("lend", vec![], vec![]);
    let (token, _) = session.sent();
    let borrow = session.ask("borrow", vec![]);
    session.carrier.drop_call(lend);
    assert_eq!(session.stopped(), token);
    assert!(matches!(value(&borrow), Err(Failure::App { code, .. }) if code == "E_NETWORK"));
    session.carrier.close();
}

#[test]
fn a_dropped_call_sends_no_more_of_its_requests() {
    let session = careless();
    let (flood, _flooded) = session.ask_with("flood", vec![Value::Number(10_000.0)], vec![]);
    session.sent();
    session.carrier.drop_call(flood);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held), Ok(Value::Number(1.0)));
    session.carrier.close();
    let sent = session
        .heard
        .try_iter()
        .filter(|heard| matches!(heard, Heard::Sent(..)))
        .count();
    assert!(sent < 9_999, "expected dropped flood to stop, sent {sent}");
}

#[test]
fn a_reply_runs_one_of_the_calls_that_wait() {
    let library =
        unsafe { Library::new(exact_library_waiting_swift(&abi::Platform::NONE)) }.unwrap();
    for waiting in [10, 100, 1_000] {
        let session = Session::new(library.clone());
        let calls: Vec<_> = (0..waiting).map(|_| session.ask("any", vec![])).collect();
        let requests: Vec<_> = calls.iter().map(|_| session.sent().0).collect();
        session.replies.give(requests[waiting / 2], ok(200, ""));
        assert_eq!(value(&calls[waiting / 2]), Ok(Value::Unit));
        // Read the exact executor job count of the reply turn (O(1), independent of `waiting`).
        assert_eq!(
            session.get("jobs", vec![]),
            Ok(Value::Number(1.0)),
            "with {waiting} calls"
        );
        close_bounded(session.carrier);
    }
}

#[test]
fn a_reply_takes_one_turn() {
    static TURNS: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn counting_turn(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        TURNS.fetch_add(1, Ordering::Relaxed);
        let base = unsafe { &*exact_library_careless_swift(&abi::Platform::NONE) };
        unsafe { (base.turn)(app, events, work) }
    }
    let base = unsafe { &*exact_library_careless_swift(&abi::Platform::NONE) };
    let wrapped = Box::leak(Box::new(abi::Library {
        turn: counting_turn,
        ..*base
    }));
    TURNS.store(0, Ordering::Relaxed);
    let session = Session::new(unsafe { Library::new(wrapped) }.unwrap());
    let sent = session.ask("send", vec![]);
    for _ in 0..3 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sent), Ok(Value::Number(3.0)));
    session.carrier.close();
    assert_eq!(
        TURNS.load(Ordering::Relaxed),
        4,
        "one for the call and one for each reply"
    );
}

#[test]
fn reopen_off_thread_fails_with_context_error() {
    let session = careless();
    for source in ["reopen off thread", "reopen off task"] {
        let res = session.get(source, vec![]);
        assert!(
            matches!(res, Err(Failure::App { ref code, .. }) if code == "E_CONTEXT"),
            "expected E_CONTEXT for {source}, got {res:?}"
        );
    }
    close_bounded(session.carrier);
}

#[test]
fn read_range_slices_in_place_on_swift() {
    let session = careless();
    let data: Vec<u8> = (0u8..64).collect();
    let expected: usize = data[10..26].iter().map(|b| usize::from(*b)).sum();
    let (_, checked) = session.ask_with("read range", vec![], vec![Table::new(&data)]);
    assert_eq!(
        value(&checked),
        Ok(Value::record(vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Number(expected as f64),
        ]))
    );
    // Out-of-bounds readRange ends only the library (never traps the process).
    let (_, bad) = session.ask_with("bad range", vec![], vec![Table::new(&[1; 16])]);
    assert!(matches!(value(&bad), Err(Failure::Unavailable(_))));
    close_bounded(session.carrier);
}

#[test]
fn thread_errors_fail_only_the_call_with_expected_codes() {
    let session = careless();
    let sibling = session.ask("send", vec![]);
    let (sib_tok, _) = session.sent();

    let panicked = session.get("thread panic", vec![]);
    assert!(
        matches!(panicked, Err(Failure::App { ref code, .. }) if code == "E_PANIC"),
        "expected E_PANIC from non-ExactError in thread, got {panicked:?}"
    );

    let custom = session.get("thread exact error", vec![]);
    assert!(
        matches!(custom, Err(Failure::App { ref code, .. }) if code == "E_CUSTOM"),
        "expected E_CUSTOM from ExactError in thread, got {custom:?}"
    );

    // Sibling call proves the library stayed open.
    session.replies.give(sib_tok, ok(200, ""));
    for _ in 0..2 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sibling), Ok(Value::Number(3.0)));
    close_bounded(session.carrier);
}

#[test]
fn a_table_cannot_be_read_after_its_turn_off_thread_or_while_closing() {
    let _guard = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let session = careless();
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held), Ok(Value::Number(64.0)));

    // Stale read ends the library (matching Rust).
    let stale_read = session.get("read stale", vec![]);
    assert!(
        matches!(stale_read, Err(Failure::Unavailable(_))),
        "expected stale read to end library, got {stale_read:?}"
    );

    // Fresh opening: stale keep also ends the library.
    let (_, held2) = session.ask_with("hold", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held2), Ok(Value::Number(64.0)));
    let stale_keep = session.get("keep stale", vec![]);
    assert!(
        matches!(stale_keep, Err(Failure::Unavailable(_))),
        "expected stale keep to end library, got {stale_keep:?}"
    );

    // Reading a turn Table on a worker thread fails that call with E_PANIC (matching Rust).
    let (_, off_thread) = session.ask_with("read on thread", vec![], vec![Table::new(&[1; 64])]);
    let off_res = value(&off_thread);
    assert!(
        matches!(off_res, Err(Failure::App { ref code, .. }) if code == "E_PANIC"),
        "expected E_PANIC for off-thread Table read, got {off_res:?}"
    );

    let _ = unsafe { swift_careless_take_read_at_close() };
    let (_, held3) = session.ask_with("hold for close", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held3), Ok(Value::Number(64.0)));
    close_bounded(session.carrier);
    assert_eq!(unsafe { swift_careless_take_read_at_close() }, 0);
}

#[test]
fn many_calls_at_once_can_each_send_several_requests() {
    let session = careless();
    let calls: Vec<_> = (0..4_000).map(|_| session.ask("burst", vec![])).collect();
    for _ in 0..5 * calls.len() {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    for call in &calls {
        assert_eq!(value(call), Ok(Value::Number(5.0)));
    }
    session.carrier.close();
}

#[test]
fn swift_platform_main_thread_borrows_host_handles_on_main_thread() {
    use exact_library_carrier::{ServiceOp, ServiceReply};
    struct MainServices {
        replies: Replies,
    }
    impl Services for MainServices {
        fn send(&mut self, token: Token, _: Request) {
            self.replies.give(token, ok(200, ""));
        }
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
            None
        }
        fn service(&mut self, op: ServiceOp) {
            if let ServiceOp::PlatformMain { token, closure } = op {
                let replies = self.replies.clone();
                std::thread::spawn(move || {
                    let mut handles = abi::PlatformHandles::empty(abi::platform_kind::MACOS);
                    handles.macos_window = 0x4242usize as *mut c_void;
                    handles.ios_view_controller = 0x5151usize as *mut c_void;
                    closure.run_with(&handles);
                    replies.give_service(token, ServiceReply::PlatformMain(Ok(())));
                });
            }
        }
    }
    let library =
        unsafe { Library::new(exact_library_careless_swift(&abi::Platform::NONE)) }.unwrap();
    let carrier = Carrier::start(library, |replies| MainServices { replies });
    let (tx, rx) = channel();
    carrier.ask(
        "platform main",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(bytes.bytes()).unwrap(),
        Value::record(vec![
            Value::Bool(true),
            Value::Number(2.0),
            Value::Number(0x4242u32 as f64),
            Value::Number(0x5151u32 as f64),
        ])
    );
    close_bounded(carrier);
}

#[test]
fn serial_executor_fallback_runs_concurrent_fanout_and_keeps_tables() {
    let library =
        unsafe { Library::new(exact_library_notes_serial_swift(&abi::Platform::NONE)) }.unwrap();
    let session = Session::new(library);

    // Concurrent HTTP fan-out through withThrowingTaskGroup + TurnActor hop on macOS 14 / iOS 16–17.
    let fan = session.ask("fanOut", vec![Value::Number(24.0)]);
    let mut tokens = Vec::with_capacity(24);
    for _ in 0..24 {
        tokens.push(session.sent().0);
    }
    for tok in tokens {
        session.replies.give(tok, ok(200, "ok"));
    }
    assert_eq!(value(&fan), Ok(Value::Number(24.0)));

    // Keep table across HTTP wait on serial fallback.
    let raw = [7u8; 64];
    let (_, echoed) = session.ask_with(
        "echoTable",
        vec![Value::Number(1.0)],
        vec![Table::new(&raw)],
    );
    session.replies.give(session.sent().0, ok(200, "ok"));
    match echoed.recv().unwrap() {
        Ok(exact_library_carrier::AnswerValue::Table(got)) => {
            assert_eq!(got.bytes(), &raw);
        }
        other => panic!("expected AnswerValue::Table, got {:?}", other.err()),
    }

    close_bounded(session.carrier);
}

#[test]
fn swift_service_protocol_edge_cases_cleanup_same_batch_and_mismatch() {
    use exact_library_carrier::{
        BgReply, FileChangeEvent, FileReply, LifeTaskReply, ServiceOp, ServiceReply,
    };
    #[cfg(unix)]
    use std::io::Read as _;
    #[cfg(unix)]
    use std::os::unix::{io::IntoRawFd as _, net::UnixStream};

    enum SvcHeard {
        Http(Token),
        Op(ServiceOp),
    }
    struct SvcServer(Sender<SvcHeard>);
    impl Services for SvcServer {
        fn send(&mut self, _: Token, _: Request) {}
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
            None
        }
        fn service(&mut self, op: ServiceOp) {
            let _ = self.0.send(match op {
                ServiceOp::HttpOpen { token, .. } => SvcHeard::Http(token),
                op => SvcHeard::Op(op),
            });
        }
    }

    let library =
        unsafe { Library::new(exact_library_careless_swift(&abi::Platform::NONE)) }.unwrap();
    let (tx, rx) = channel();
    let (rtx, rrx) = channel();
    let carrier = Carrier::start(library, move |replies| {
        rtx.send(replies).unwrap();
        SvcServer(tx)
    });
    let replies = rrx.recv().unwrap();
    let ask = |source: &str| {
        let (atx, arx) = channel();
        let id = carrier.ask(source, Value::list(vec![]).to_bytes(), vec![], move |v| {
            let _ = atx.send(v);
        });
        (id, arx)
    };
    let next_op = || match rx.recv_timeout(LONG).expect("service op") {
        SvcHeard::Op(op) => op,
        SvcHeard::Http(_) => panic!("expected service op, got HTTP"),
    };

    // 1. Early-cancel of Life.beginBackgroundTask -> late LIFE_TASK_BEGUN emits LIFE_END_TASK.
    let (id, _ans) = ask("svc begin task");
    let ServiceOp::LifeBeginTask { token, .. } = next_op() else {
        panic!("expected LifeBeginTask");
    };
    carrier.drop_call(id);
    replies.give_service(
        token,
        ServiceReply::LifeTask(Ok(LifeTaskReply {
            task_id: 77,
            remaining_ms: Some(10_000),
        })),
    );
    let ServiceOp::LifeEndTask { task_id, .. } = next_op() else {
        panic!("expected LifeEndTask after late reply to cancelled beginBackgroundTask");
    };
    assert_eq!(task_id, 77);

    // 2. Early-cancel of Files.openPicked -> late reply emits FILE_CLOSE_PICKED AND closes fd.
    #[cfg(unix)]
    {
        let (mut peer_read, peer_write) = UnixStream::pair().unwrap();
        peer_read
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let raw_fd = peer_write.into_raw_fd();
        let (id, _ans) = ask("svc open picked");
        let ServiceOp::File { token, .. } = next_op() else {
            panic!("expected File op for openPicked");
        };
        carrier.drop_call(id);
        let meta = Value::list(vec![
            Value::Number(88.0),
            Value::some(Value::str("/tmp/picked.txt")),
            Value::some(Value::Number(raw_fd as f64)),
        ])
        .to_bytes();
        replies.give_service(
            token,
            ServiceReply::File(Ok(FileReply { data: None, meta })),
        );
        let ServiceOp::File { req, .. } = next_op() else {
            panic!("expected File close-picked op");
        };
        assert_eq!(req.action, abi::file_action::CLOSE_PICKED);
        assert_eq!(Value::from_bytes(&req.extra), Ok(Value::Number(88.0)));
        // Peer EOF confirms `raw_fd` was genuinely closed by the SDK.
        let mut b = [0u8; 1];
        assert_eq!(peer_read.read(&mut b).unwrap(), 0, "fd should be closed");
    }

    // 3. Early-cancel of Files.watch -> late reply emits FILE_WATCH_STOP.
    let (id, _ans) = ask("svc watch first");
    let ServiceOp::File { token, .. } = next_op() else {
        panic!("expected File watch-start op");
    };
    carrier.drop_call(id);
    replies.give_service(
        token,
        ServiceReply::File(Ok(FileReply {
            data: None,
            meta: Value::Number(99.0).to_bytes(),
        })),
    );
    let ServiceOp::File { req, .. } = next_op() else {
        panic!("expected File watch-stop op");
    };
    assert_eq!(req.action, abi::file_action::WATCH_STOP);
    assert_eq!(Value::from_bytes(&req.extra), Ok(Value::Number(99.0)));

    // 4. Same-batch FILE_WATCH_STARTED + FILE_CHANGED delivers event without loss.
    let (_id, watch_ans) = ask("svc watch first");
    let ServiceOp::File { token, .. } = next_op() else {
        panic!("expected File watch-start op");
    };
    replies.give_service(
        token,
        ServiceReply::File(Ok(FileReply {
            data: None,
            meta: Value::Number(101.0).to_bytes(),
        })),
    );
    replies.push_file_changed(
        token.opening(),
        FileChangeEvent {
            watch_id: 101,
            kind: abi::file_change::MODIFIED,
            path: "hello.txt".into(),
        },
    );
    assert_eq!(value(&watch_ans), Ok(Value::str("modified:hello.txt")));
    // Consume watch-stop emitted on defer close.
    let ServiceOp::File { req, .. } = next_op() else {
        panic!("expected File watch-stop on defer close");
    };
    assert_eq!(req.action, abi::file_action::WATCH_STOP);

    // 5. withTimeout winning early emits TIMER_CLEAR for the unused timer.
    let (_id, fast_ans) = ask("svc with timeout fast");
    let mut http_tok = None;
    let mut timer_id = None;
    for _ in 0..2 {
        match rx.recv_timeout(LONG).expect("timer + http") {
            SvcHeard::Http(t) => http_tok = Some(t),
            SvcHeard::Op(ServiceOp::TimerSet { timer_id: tid, .. }) => timer_id = Some(tid),
            SvcHeard::Op(_) => panic!("unexpected op"),
        }
    }
    replies.give(http_tok.unwrap(), ok(200, "ok"));
    assert_eq!(value(&fast_ans), Ok(Value::Number(7.0)));
    let ServiceOp::TimerClear {
        timer_id: cleared, ..
    } = next_op()
    else {
        panic!("expected TimerClear when withTimeout work finished early");
    };
    assert_eq!(cleared, timer_id.unwrap());

    // 6. Mismatched service reply kind fails the call with E_PROTOCOL.
    let (_id, bad_ans) = ask("svc secrets get");
    let ServiceOp::Secret { token, .. } = next_op() else {
        panic!("expected Secret op");
    };
    replies.give_service(
        token,
        ServiceReply::Bg(Ok(BgReply {
            value: Value::Unit.to_bytes(),
        })),
    );
    assert!(
        matches!(value(&bad_ans), Err(Failure::App { ref code, .. }) if code == "E_PROTOCOL"),
        "expected E_PROTOCOL on mismatched reply kind"
    );

    close_bounded(carrier);
}
