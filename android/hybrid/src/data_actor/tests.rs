use super::*;
use exact_js_api::{EngineConfig, ExecutionMode};

#[test]
fn rejected_value_cancels_once_and_reset_forgets_a_closed_worker() {
    intercept(false);
}

#[test]
fn failed_pull_closes_the_worker() {
    intercept(true);
}

fn reader() -> Vec<u8> {
    use exact_js_ibex_compile::compile_module;
    compile_module(
        "app.ts",
        r#"
export function notes() {
  return {
    next() { return {value: "row"}; },
    return() { throw Error("cleanup"); }
  };
}
"#,
    )
    .unwrap()
    .bytes
}

fn reader_plan() -> exact_plan::Plan {
    contract::compile(
        r#"
component App:
  resource line = notes() as shape string else empty()
  view:
    text line
"#,
    )
    .unwrap()
}

fn waiting_session(plan: exact_plan::Plan, code: Vec<u8>, wake: OwnerWake) -> Session {
    use exact_engine_api::{SafeAreaInsets, Viewport};
    let session = Session::boot_with_inputs(
        &plan.encode(),
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        crate::FixedMeasure,
        crate::BootInputs {
            ibc: Some(code),
            data_actor: Some((vec!["notes".into()], wake)),
            ..Default::default()
        },
    )
    .unwrap();
    #[cfg(exact_app_library)]
    let session = {
        let mut session = session;
        session.install_no_app_libraries(0);
        session
    };
    session
}

fn boot_fixture((plan, code): (exact_plan::Plan, Vec<u8>)) -> Session {
    let session = waiting_session(plan, code, Arc::new(|| {}));
    #[cfg(exact_app_http)]
    let session = {
        let mut session = session;
        session.install_app_http(Arc::new(|_, _, _| None), Arc::new(|| {}));
        session
    };
    // Without requests, the sockets start the worker.
    #[cfg(all(exact_actor_sockets, not(exact_app_http)))]
    let session = {
        let mut session = session;
        assert!(session
            .data_actor
            .as_ref()
            .unwrap()
            .worker
            .as_ref()
            .unwrap()
            .idle
            .is_some());
        session.install_actor_sockets(ActorSockets {
            resolve: Arc::new(|_| unreachable!()),
            open: Arc::new(|_| Err("offline".into())),
            silence: Duration::MAX,
        });
        session
    };
    session
}

#[cfg(exact_app_http)]
#[test]
fn failure_to_start_wakes_the_owner_of_a_boot_call() {
    let (tx, rx) = mpsc::channel();
    let mut session = waiting_session(
        reader_plan(),
        reader(),
        Arc::new(move || tx.send(()).unwrap()),
    );
    let actor = session.data_actor.as_mut().unwrap();
    let worker = actor.worker.as_mut().unwrap();
    assert_eq!(worker.pending.len(), 1);
    worker.start(&actor.host, |_, _| {
        Err(std::io::ErrorKind::WouldBlock.into())
    });
    assert_eq!(rx.try_recv(), Ok(()));
    assert!(session.wake_window(1));
    assert!(session.data_actor.as_ref().unwrap().worker.is_none());
}

fn intercept(disconnect: bool) {
    let mut session = boot_fixture((reader_plan(), reader()));
    let actor = session.data_actor.as_mut().unwrap();
    let worker = actor.worker.as_mut().unwrap();
    let mut batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    let Event::Read(id, ticket, ActorRead::Open) = batch.pop().unwrap() else {
        panic!("expected an iterator");
    };
    // Intercept the pulls and supply a malformed sample after the open.
    let (jobs, pulls) = mpsc::channel();
    worker.jobs = jobs;
    let (tx, events) = mpsc::channel();
    worker.events = events;
    tx.send(vec![Event::Read(id, ticket.clone(), ActorRead::Open)])
        .unwrap();
    if disconnect {
        drop(pulls);
        actor.drain(&mut session.engine, &mut session.local_calls);
        assert!(actor.worker.is_none());
        return;
    }
    actor.drain(&mut session.engine, &mut session.local_calls);
    assert!(matches!(pulls.try_recv(), Ok(Job::Pull(_, false))));
    tx.send(vec![Event::Read(id, ticket, ActorRead::Value(vec![]))])
        .unwrap();
    actor.drain(&mut session.engine, &mut session.local_calls);
    assert!(matches!(pulls.try_recv(), Ok(Job::Pull(_, true))));
    actor.drain(&mut session.engine, &mut session.local_calls);
    assert!(pulls.try_recv().is_err());

    drop(pulls);
    actor.worker.as_mut().unwrap().epoch ^= 1;
    assert!(actor.reset(&mut session.engine));
    assert!(actor.worker.is_none());
}

#[cfg(all(exact_app_secrets, exact_actor_sockets))]
#[test]
fn actor_keeps_only_granted_secrets() {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let dir = tempfile::tempdir().unwrap();
    let (writes, written) = mpsc::channel();
    let (opens, opened) = mpsc::channel();
    let wait = Duration::from_secs(10);
    let (entered, blocked) = mpsc::channel();
    let (resume, proceed) = mpsc::channel();
    let proceed = std::sync::Mutex::new(proceed);
    // The Android store calls the Keystore through this boundary.
    crate::kept_secrets::install(
        dir.path().into(),
        Arc::new(move |seal, name, bytes| {
            if seal {
                writes.send(()).unwrap();
            }
            if (name == "slow.token" && bytes == b"read") || (seal && bytes == b"late") {
                entered.send(()).unwrap();
                proceed.lock().unwrap().recv_timeout(wait).unwrap();
            }
            Ok(Some(bytes.to_vec()))
        }),
    );
    let source = r#"import { read, write, remove } from "exact:secrets";
async function notes() {
  const results = [];
  let slow;
  try { slow = await read("slow.token"); } catch (error) { results.push(error.code); }
  if (slow !== null) {
    try { await write("notes.token", "late"); } catch (error) { results.push(error.code); }
    try { await read("other.token"); } catch (error) { results.push(error.code); }
    try { await remove("other.token"); } catch (error) { results.push(error.code); }
    return results.join(",");
  }
  __exact_turn_host("@actor.open", "wss://feed.test/", "", () => {});
  await write("notes.token", "saved");
  const saved = await read("notes.token");
  await remove("notes.token");
  if (saved !== "saved" || await read("notes.token") !== null) return "wrong token";
  try { await read("denied.token"); return "wrong grant"; }
  catch (error) { return error.code; }
}
export { notes };"#;
    let range = source.find("export {").unwrap()..source.len();
    let names = [("notes".into(), "notes".into())];
    let input = BundleInput::admit(source, range.clone(), &names)
        .unwrap()
        .with_secrets();
    let module = compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.websocket wss://feed.test".into()])
        .with_secret_grants(&[
            "secret.keep notes.token".into(),
            "secret.keep slow.token".into(),
            "secret.keep other.token".into(),
        ])
        .confined_actor();
    // Reset after queuing the boot call, before the launcher supplies the transport.
    let mut session = waiting_session(reader_plan(), module.bytes.clone(), Arc::new(|| {}));
    let actor = session.data_actor.as_mut().unwrap();
    actor.worker.as_mut().unwrap().epoch ^= 1;
    assert!(actor.reset(&mut session.engine));
    session.pump_loader(0);
    session.install_actor_sockets(ActorSockets {
        resolve: Arc::new(|_| unreachable!()),
        open: Arc::new(move |_| {
            opens.send(()).unwrap();
            Err("offline".into())
        }),
        silence: Duration::MAX,
    });
    #[cfg(exact_app_http)]
    session.install_app_http(Arc::new(|_, _, _| None), Arc::new(|| {}));
    let worker = session
        .data_actor
        .as_ref()
        .unwrap()
        .worker
        .as_ref()
        .unwrap();
    let mut batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    let Some(Event::Answer(_, reply)) = batch.pop() else {
        panic!("expected a reply")
    };
    opened.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        (1 + opened.try_iter().count(), written.try_iter().count()),
        (1, 1),
        "only the retry may connect or write"
    );
    assert_eq!(
        reply,
        Reply::Called(Ok(exact_plan::Value::str("CAP_DENIED").to_bytes()))
    );

    // Pause in the read, then in the seal with the lease already held. Keep
    // the old reply channel to check each refusal in the running turn.
    for (pause, count) in [("read", 4), ("seal", 3)] {
        std::fs::write(dir.path().join("k-slow.token"), pause).unwrap();
        let other = dir.path().join("k-other.token");
        std::fs::write(&other, "next").unwrap();
        let mut session = boot_fixture((reader_plan(), module.bytes.clone()));
        blocked.recv_timeout(wait).unwrap();
        let actor = session.data_actor.as_mut().unwrap();
        let worker = actor.worker.as_mut().unwrap();
        let old = std::mem::replace(&mut worker.events, mpsc::channel().1);
        worker.epoch ^= 1;
        assert!(actor.reset(&mut session.engine));
        resume.send(()).unwrap();
        let mut batch = old.recv_timeout(wait).unwrap();
        let Some(Event::Answer(_, reply)) = batch.pop() else {
            panic!("expected a reply")
        };
        assert!(!dir.path().join("k-notes.token").exists(), "late write");
        assert_eq!(std::fs::read_to_string(other).unwrap(), "next");
        assert!(!dir.path().join(".staged-k-notes.token").exists());
        let denied = vec!["CAP_DENIED"; count].join(",");
        assert_eq!(
            reply,
            Reply::Called(Ok(exact_plan::Value::str(&denied).to_bytes()))
        );
    }
}

#[test]
fn reset_drains_reader_cleanup_faults() {
    let plan = reader_plan();
    let code = reader();
    let app = IbexAppCarrier::from_plan(plan, code, EngineConfig::default()).unwrap();
    let mut vm =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let args = exact_plan::Value::list(vec![]).to_bytes();
    vm.start_local_call(&vm.instance(), &app, "notes", &args)
        .unwrap();
    assert!(matches!(vm.take_reads().as_slice(), [(_, ActorRead::Open)]));
    assert!(vm.take_diagnostics().is_empty());
    retire(&mut vm);
    assert!(vm.take_requests().is_empty());
    assert!(vm.take_sockets().is_empty());
    assert!(vm.take_diagnostics().is_empty());
}

fn module_fixture() -> (exact_plan::Plan, Vec<u8>) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let plan = contract::compile_path_source(
        &path,
        r#"
use read from "local/counter"
component App:
  resource line = notes() as shape string else empty()
  mutation result as shape string
  action link:
    send result = read(label="linked")
  view:
    text line
"#,
    )
    .unwrap();
    let code = exact_js_ibex_compile::compile_module(
        "app.ts",
        r#"
export function notes() {
  __exact_turn_host("local/counter#read", '{"label":"test"}');
  return new Promise(() => {});
}
"#,
    )
    .unwrap();
    (plan, code.bytes)
}

#[cfg(all(test, exact_no_actor_modules))]
#[test]
fn an_unlinked_module_request_retires_the_realm() {
    let mut session = boot_fixture(module_fixture());
    let actor = session.data_actor.as_mut().unwrap();
    let worker = actor.worker.as_mut().unwrap();
    let batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(
        batch[..],
        [Event::Answer(_, Reply::Called(Err(_)))]
    ));
}

#[cfg(all(test, not(exact_no_actor_modules)))]
#[test]
fn a_failed_dispatch_retires_earlier_calls_and_discards_this_turn() {
    let (plan, code) = module_fixture();
    let app = IbexAppCarrier::from_plan(plan, code, EngineConfig::default()).unwrap();
    let mut vm =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let args = exact_plan::Value::list(vec![]).to_bytes();
    let mut modules = ModuleRequests::default();
    let instance = vm.instance();
    vm.start_local_call(&instance, &app, "notes", &args)
        .unwrap();
    let mut batch = Vec::new();
    modules.finish_turn(&BTreeMap::new(), &mut vm, 0, &mut batch, Ok(()));
    assert!(matches!(batch[..], [Event::Request(..)]));
    batch.clear();
    vm.start_local_call(&instance, &app, "notes", &args)
        .unwrap();
    modules.finish_turn(
        &BTreeMap::new(),
        &mut vm,
        0,
        &mut batch,
        Err(std::io::ErrorKind::WouldBlock.into()),
    );
    assert!(matches!(batch[..], [Event::Ended]));
}

#[cfg(all(test, not(exact_no_actor_modules)))]
#[test]
fn a_disconnected_worker_refuses_the_module_reply() {
    let mut session = boot_fixture(module_fixture());
    let actor = session.data_actor.as_mut().unwrap();
    let worker = actor.worker.as_mut().unwrap();
    let batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
    let (tx, events) = mpsc::channel();
    worker.events = events;
    tx.send(batch).unwrap();
    actor.drain(&mut session.engine, &mut session.local_calls);
    let bytes = session.take_local_calls();
    let ticket = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
    let worker = session
        .data_actor
        .as_mut()
        .unwrap()
        .worker
        .as_mut()
        .unwrap();
    worker.jobs = mpsc::channel().0;
    assert!(!session.complete_local_call(ticket, None, 1));
    assert!(session.data_actor.as_ref().unwrap().worker.is_none());
}

#[cfg(not(exact_no_actor_modules))]
impl Actor {
    /// Leave the next pull in the owner's inbox after its worker has gone.
    pub(crate) fn disconnect_after_pull(&mut self, cancelled: bool) {
        let worker = self.worker.as_mut().unwrap();
        let batch = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(
            matches!(&batch[..], [Event::Request(_, request, _)] if request.operation == exact_js_ibex::carrier::NEXT)
        );
        if cancelled {
            worker.operations.clear();
        }
        let (tx, events) = mpsc::channel();
        tx.send(batch).unwrap();
        worker.events = events;
        worker.jobs = mpsc::channel().0;
    }

    pub(crate) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }
}
