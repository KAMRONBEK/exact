use super::*;
use crate::host::tests::support;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// What a host double heard: its wakes and releases, counted in its context.
#[derive(Default)]
struct Heard {
    wakes: AtomicUsize,
    released: AtomicUsize,
}

extern "C" fn wake(context: *mut c_void) {
    // SAFETY: the context is a `Heard` the test keeps alive.
    let heard = unsafe { &*context.cast::<Heard>() };
    heard.wakes.fetch_add(1, SeqCst);
}

extern "C" fn release(context: *mut c_void) {
    // SAFETY: as in `wake`.
    let heard = unsafe { &*context.cast::<Heard>() };
    heard.released.fetch_add(1, SeqCst);
}

extern "C" fn authorize(
    _: *mut c_void,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
    _: *mut c_void,
) {
}

#[allow(clippy::too_many_arguments)]
extern "C" fn send(
    _: *mut c_void,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
    _: u64,
    _: *mut c_void,
) {
}

extern "C" fn cancel(_: *mut c_void, _: u64) {}

fn host(heard: &Heard) -> Arc<Host> {
    Arc::new(Host(ExactAccountHost {
        context: std::ptr::from_ref(heard).cast_mut().cast(),
        wake,
        authorize,
        send,
        cancel,
        release,
    }))
}

/// Whether a wake made by `make` still reaches a live host after the origin let its host go,
/// and the host is released once, only after that last wake has gone.
fn owned(heard: &Heard, make: fn(&Arc<Host>) -> Arc<dyn Fn() + Send + Sync>) -> Result<(), String> {
    let host = host(heard);
    let late = make(&host);
    // The origin is freed while a request or a closing partition still holds its wake.
    drop(host);
    let released = heard.released.load(SeqCst);
    late();
    drop(late);
    match (
        released,
        heard.wakes.load(SeqCst),
        heard.released.load(SeqCst),
    ) {
        (0, 1, 1) => Ok(()),
        seen => Err(format!("a late wake reached a released host: {seen:?}")),
    }
}

#[test]
fn a_late_wake_after_the_origin_is_freed_reaches_a_live_host() {
    owned(&Heard::default(), wake_of).unwrap();
}

#[test]
fn seeded_wake_without_its_host_is_refused() {
    // The seed: a wake that keeps only the host's context and callback.
    fn raw(host: &Arc<Host>) -> Arc<dyn Fn() + Send + Sync> {
        let (context, wake) = (host.0.context as usize, host.0.wake);
        Arc::new(move || wake(context as *mut c_void))
    }
    let refused = owned(&Heard::default(), raw);
    assert!(refused.is_err(), "the check passed a wake without its host");
}

#[test]
fn an_answer_carries_its_headers_and_a_redirect_reaches_the_door() {
    let (answered, heard) = std::sync::mpsc::channel();
    let done: SendDone = Box::new(move |answer| answered.send(answer).unwrap());
    let headers = encode_headers(&[("Location".into(), "https://elsewhere.example/".into())]);
    // SAFETY: `done` is boxed as `send` boxes it, and answered once.
    unsafe {
        let pending = Pending {
            done: Some(done),
            #[cfg(feature = "account-actor")]
            proxy: 1234,
            #[cfg(feature = "account-actor")]
            stream: None,
        };
        let done = Box::into_raw(Box::new(CarrierRequest(None, pending))).cast();
        #[cfg(feature = "account-actor")]
        assert_eq!(exact_account_origin_proxy(done), 1234);
        exact_account_origin_answered(done, 307, headers.as_ptr(), headers.len(), b"x".as_ptr(), 1);
    }
    match heard.recv().unwrap() {
        Answer::Response {
            status,
            headers,
            body,
        } => {
            assert_eq!(status, 307);
            assert_eq!(
                headers,
                [(
                    "Location".to_owned(),
                    "https://elsewhere.example/".to_owned()
                )]
            );
            assert_eq!(body, b"x");
        }
        failed => panic!("{failed:?}"),
    }
}

#[test]
fn carrier_failure_codes_keep_their_meanings() {
    for (status, expected) in [
        (-1, FailureKind::Network),
        (-2, FailureKind::Timeout),
        (-3, FailureKind::Refused),
        (-4, FailureKind::Decode),
        (-5, FailureKind::Unsent),
        (-6, FailureKind::Network),
    ] {
        let (answered, heard) = std::sync::mpsc::channel();
        let done = Box::new(CarrierRequest(
            None,
            Pending {
                done: Some(Box::new(move |answer| answered.send(answer).unwrap())),
                #[cfg(feature = "account-actor")]
                proxy: 0,
                #[cfg(feature = "account-actor")]
                stream: None,
            },
        ));
        // SAFETY: the completion transfers once, as in Host::send.
        unsafe {
            exact_account_origin_answered(
                Box::into_raw(done).cast(),
                status,
                std::ptr::null(),
                0,
                b"failed".as_ptr(),
                6,
            );
        }
        match heard.recv().unwrap() {
            Answer::Failed { kind, message } => {
                assert_eq!(kind, expected, "status {status}");
                assert_eq!(message, "failed");
            }
            answer => panic!("{answer:?}"),
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_lease_follows_the_rows_even_with_a_different_home() {
    let app = "com.exact.notes";
    let root = tempfile::tempdir().unwrap();
    let support = root.path().join(app);
    let store = account_store(app, &support, None).unwrap();
    assert_eq!(store.lease_path().parent(), Some(support.as_path()));
}

#[test]
fn a_share_joins_the_apps_turn_and_never_follows_a_new_login() {
    use exact_auth_oauth::{AuthSessionController, LoopbackHttpTransport, Prepared};
    use std::time::Duration;
    let world = support::World::local();
    let mut host = world.launch(crate::Startup::Active);
    host.sign_in("acct-a");
    let store = world.backend();
    let mut app = AuthSessionController::new(world.auth(), &store, LoopbackHttpTransport).unwrap();
    app.load_initial().unwrap();
    let revision = app.committed();
    let record = crate::write_record(&world.auth(), &[]);
    let attempt = |turn, budget| {
        share::refresh(
            &world.backend(),
            &record,
            revision,
            turn,
            host.carrier.clone(),
            Instant::now() + budget,
            std::thread::sleep,
        )
    };
    let Prepared::Send(held) = app.begin_refresh().unwrap() else {
        panic!("expected an exclusive refresh")
    };
    // The app owns this turn until the provider's reply is committed.
    assert!(attempt(0, Duration::from_millis(100)).is_none());
    assert_eq!(world.provider().refreshes(), 0);
    app.complete_refresh(held.send(&LoopbackHttpTransport))
        .result()
        .unwrap();
    let budget = Duration::from_secs(10);
    assert!(attempt(0, budget).is_some());
    assert_eq!(world.provider().refreshes(), 1);
    assert!(attempt(1, budget).is_some());
    assert_eq!(world.provider().refreshes(), 2);
    world.sign_out_elsewhere();
    assert!(attempt(2, budget).is_none());
    assert_eq!(world.provider().refreshes(), 2);
}

#[test]
fn a_share_can_refresh_after_the_apps_request_fails() {
    use exact_auth_test_idp::FaultConfig;
    let world = support::World::new();
    let mut host = world.launch(crate::Startup::Active);
    host.carrier.hold.store(true, SeqCst);
    host.sign_in("acct-a");
    assert!(!host.origin.refreshing());
    world.provider().expire_access();
    host.carrier.release();
    host.carrier.hold_tokens.store(true, SeqCst);
    host.settle();
    assert!(host.origin.refreshing());
    assert_eq!(host.carrier.held_tokens().len(), 1);

    let result = share::refresh(
        &world.backend(),
        &crate::write_record(&world.auth(), &[]),
        host.origin.snapshot().unwrap().generation,
        0,
        host.carrier.clone(),
        Instant::now() + std::time::Duration::from_secs(10),
        |_| {
            // Let the app's refresh fail only once the sheet has joined it.
            assert!(
                host.origin.refreshing(),
                "the app already released its refresh"
            );
            world.provider().set_faults(FaultConfig {
                http_500_token: true,
                ..Default::default()
            });
            host.carrier.release();
            host.settle();
            world.provider().set_faults(Default::default());
        },
    );
    assert!(!host.origin.refreshing());
    assert!(result.is_some());
    assert_eq!(world.provider().refreshes(), 2);
}

#[cfg(all(exact_native, target_os = "ios"))]
#[test]
fn a_start_time_in_the_opening_account_view() {
    use crate::view::*;
    extern "C" fn now() -> f64 {
        50_000.
    }
    let world = support::World::local().with(
        true,
        &[
            (
                "component Notes:",
                "keyframes fade:\n  from opacity=0\n  to opacity=1\n",
            ),
            (
                "        button \"Sign in\"",
                "        box animation=\"fade 1s linear both\" -exact-animation-start-time=250\n",
            ),
        ],
    );
    let mut host = world.begin();
    host.presents = |_| false;
    host.settle();
    unsafe {
        let view = crate::AccountOrigin::view(std::ptr::NonNull::from(&mut host.origin));
        assert!(exact_account_view_live_clock(view, now));
        let frame = exact_account_view_take(view).cast::<exact_scene::Revision>();
        assert!(!frame.is_null());
        let frame = Box::from_raw(frame);
        let origin = exact_account_view_clock_origin(view);
        exact_account_view_free(view);
        assert_eq!((origin, frame.keyframe_anims[0].start), (now(), 250));
    }
}

#[cfg(feature = "account-modules")]
fn take(host: &mut support::Host) -> Vec<exact_apple_session::app_modules::Notice> {
    let mount = host.origin.mount();
    crate::modules::Modules::take(&mut host.origin, mount, &[])
}

#[cfg(feature = "account-modules")]
#[test]
fn call_events_follow_the_committed_login() {
    use crate::modules::{Modules, Operation};
    use exact_apple_session::app_modules::Notice;
    use exact_auth_door::Unheld;
    use std::fs;
    let mut world = support::World::local();
    let fixture = support::root().join("modules/packages/calls/tests/ios");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let mut doc: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.join("app.json")).unwrap()).unwrap();
    doc.as_object_mut().unwrap().remove("intents");
    let auth: serde_json::Value = serde_json::from_slice(
        &fs::read(support::root().join("apps/notes/release/app.json")).unwrap(),
    )
    .unwrap();
    for key in ["auth", "app"] {
        doc[key] = auth[key].clone();
    }
    fs::create_dir_all(app.join("modules/transport/ios")).unwrap();
    for path in [
        "modules/transport/module.contract",
        "modules/transport/ios/Transport.swift",
    ] {
        fs::copy(fixture.join(path), app.join(path)).unwrap();
    }
    let entry = app.join("app.contract");
    for (path, text) in [
        (
            entry.clone(),
            fs::read_to_string(fixture.join("account.contract")).unwrap(),
        ),
        (app.join("app.json"), doc.to_string()),
    ] {
        fs::write(path, text.replace(":8787", &format!(":{}", world.port))).unwrap();
    }
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!()
    };
    world.app = compiled;
    let mut host = world.begin();
    host.settle();
    assert!(host.origin.registration() == Err(Unheld::Moved) && take(&mut host).is_empty());
    host.sign_in("acct-a");
    let first = host.origin.registration().unwrap();
    world.keychain.fail("copy", -50);
    assert_eq!(host.origin.registration(), Err(Unheld::Unreadable));
    assert_eq!(host.origin.registration(), Ok(first.clone()));
    drop(host);
    world.let_go();
    world.keychain.locked.store(true, SeqCst);
    let mut host = world.begin();
    host.settle();
    assert_eq!(host.origin.registration(), Err(Unheld::Unreadable));
    assert!(take(&mut host).is_empty());
    assert_eq!(host.account().0, "locked");
    world.keychain.locked.store(false, SeqCst);
    host.origin.protected_data_available();
    host.settle();
    // A writer took the lease after the first read, just before the view binds.
    let backend = world.backend();
    let lease = exact_secrets::LeasedBackend::lease(&backend).unwrap();
    // SAFETY: The view stays on this thread and is freed before the origin.
    unsafe {
        let view = AccountOrigin::view(NonNull::from(&mut host.origin));
        let mut len = 0;
        let key = crate::view::modules::exact_account_view_registration(view, &mut len);
        crate::view::exact_account_view_free(view);
        assert!(key.is_null(), "a busy view must retry");
    }
    assert_eq!(host.origin.registration(), Err(Unheld::Busy));
    assert!(
        host.origin.deadline().is_some(),
        "no retry for a busy mount"
    );
    assert!(
        take(&mut host).is_empty(),
        "reader dispatched before binding"
    );
    drop(lease);
    host.settle();
    assert_eq!(host.origin.registration(), Ok(first.clone()));
    let calls = take(&mut host);
    let [Notice::Start {
        id, stream: true, ..
    }] = calls.as_slice()
    else {
        panic!("missing reader")
    };
    // The host can retry the start itself before draining the queued retry.
    let lease = exact_secrets::LeasedBackend::lease(&backend).unwrap();
    assert!(!host.origin.perform(*id, Operation::Live));
    drop(lease);
    host.settle();
    assert!(host.origin.perform(*id, Operation::Live));
    assert!(take(&mut host).is_empty());
    let sample = |kind: &str| {
        let (id, token) = if kind == "token" {
            ("", "ff")
        } else {
            ("call", "")
        };
        serde_json::to_vec(&serde_json::json!({
            "kind": kind, "id": id, "displayName": "Desk", "video": false,
            "token": token, "registration": first,
        }))
        .unwrap()
    };
    assert!(host.origin.perform(*id, Operation::Live));
    assert!(host
        .origin
        .perform(*id, Operation::Sample(&sample("token"))));
    host.settle();
    assert_eq!(host.carrier.bearers().len(), 1);
    // An overlapping writer can hold the credential lease between samples.
    let lease = exact_secrets::LeasedBackend::lease(&backend).unwrap();
    assert!(host.origin.perform(*id, Operation::Live));
    assert!(host
        .origin
        .perform(*id, Operation::Sample(&sample("incoming"))));
    assert!(host.origin.perform(*id, Operation::Live));
    assert!(take(&mut host).is_empty());
    drop(lease);
    // The lease is free, but no pump has delivered Incoming yet.
    assert!(host
        .origin
        .perform(*id, Operation::Sample(&sample("answer"))));
    host.settle();
    let sent = take(&mut host);
    let [Notice::Start {
        id: signal, args, ..
    }, Notice::Start { args: answer, .. }] = sent.as_slice()
    else {
        panic!("missing transport call")
    };
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(answer).unwrap()["kind"],
        "answer"
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(args).unwrap()["kind"],
        "incoming"
    );
    assert!(
        matches!(host.engine().slot("history"), Some(exact_plan::Value::List(rows)) if rows.len()==2)
    );
    let lease = exact_secrets::LeasedBackend::lease(&backend).unwrap();
    assert!(!host.origin.perform(*signal, Operation::Live));
    assert!(!host.origin.perform(*signal, Operation::Live));
    assert!(take(&mut host).is_empty());
    drop(lease);
    host.settle();
    assert!(matches!(take(&mut host).as_slice(), [Notice::Start { id, .. }] if id == signal));
    assert!(host.origin.perform(*signal, Operation::Live));
    world.sign_out_elsewhere();
    assert!(host.origin.perform(*id, Operation::Live));
    assert!(!host.origin.perform(*id, Operation::Sample(&sample("end"))));
    host.settle();
    assert_eq!(host.origin.registration(), Err(Unheld::Moved));
    host.sign_in("acct-a");
    assert_ne!(host.origin.registration().unwrap(), first);
    assert!(!host
        .origin
        .perform(*signal, Operation::Reply(true, b"null")));
    assert!(!host.origin.perform(*id, Operation::Sample(&sample("end"))));
    host.settle();
    assert!(
        matches!(host.engine().slot("history"), Some(exact_plan::Value::List(rows)) if rows.len()==2)
    );
    host.press("sign-out");
    host.sign_in("acct-b");
    assert!(
        matches!(host.engine().slot("history"), Some(exact_plan::Value::List(rows)) if rows.is_empty())
    );
}
