use super::*;
use crate::abi::{Bridge, Hooks};
use crate::link::{IoLinks, Links};
use exact_plan::Value;
use exact_runner::request::{Preload as Baked, PreloadPart, PreloadWhen};
use exact_runner::{Answer, DataError, Outcome, Store};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
const HANG: Duration = Duration::from_secs(10);
#[path = "launch_store_tests.rs"]
mod store;

#[test]
fn request_ticket_order_keeps_ties_and_all_ticket_bits() {
    for n in [0, 1, 16, 21, 64, 257] {
        let tickets = [0, 1, 1 << 63, u64::MAX];
        let mut requests: Vec<_> = (0..n)
            .map(|i| exact_runner::RequestOut {
                completion: None,
                ticket: tickets[(i * 17 + i / 5) % tickets.len()],
                target: i.to_string(),
                request: exact_runner::Request::get("https://example.invalid/"),
                class: exact_runner::RequestClass::Read,
                forced: false,
            })
            .collect();
        let expected: Vec<_> = tickets
            .into_iter()
            .flat_map(|ticket| {
                requests
                    .iter()
                    .filter(move |request| request.ticket == ticket)
                    .map(|request| (request.ticket, request.target.clone()))
            })
            .collect();
        sort_requests(&mut requests);
        assert_eq!(
            requests
                .iter()
                .map(|request| (request.ticket, request.target.clone()))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

struct Server {
    address: std::net::SocketAddr,
    requests: Receiver<String>,
    releases: Vec<Sender<()>>,
    count: Arc<AtomicUsize>,
    thread: Option<std::thread::JoinHandle<()>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}
impl Server {
    fn new(replies: usize) -> Self {
        Self::responding(vec![b"HTTP/1.1 503 Unavailable\r\nContent-Length: 7\r\nConnection: close\r\n\r\ncontent".to_vec(); replies])
    }
    fn responding(responses: Vec<Vec<u8>>) -> Self {
        let replies = responses.len();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (send, requests) = channel();
        let (releases, held): (Vec<_>, Vec<_>) = (0..replies).map(|_| channel()).unzip();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut clients = Vec::new();
            let mut held = held.into_iter().zip(responses);
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                let (held, response) = held.next().expect("unexpected duplicate request");
                let send = send.clone();
                let seen = seen.clone();
                clients.push(std::thread::spawn(move || {
                    socket.set_read_timeout(Some(HANG)).unwrap();
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        if socket.read(&mut byte).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    seen.fetch_add(1, Ordering::AcqRel);
                    send.send(String::from_utf8(head).unwrap()).unwrap();
                    let _ = held.recv_timeout(HANG);
                    let _ = socket.write_all(&response);
                }));
            }
            for client in clients {
                client.join().unwrap();
            }
        });
        Self {
            address,
            requests,
            releases,
            count,
            thread: Some(thread),
            stop,
        }
    }
    fn request(&self) -> String {
        self.requests.recv_timeout(HANG).unwrap()
    }
    fn release(&self, i: usize) {
        let _ = self.releases[i].send(());
    }
    fn source(&self, when: PreloadWhen, secret: bool) -> Source {
        let url: &'static str = Box::leak(
            format!("http://{}/private-path?private-query", self.address).into_boxed_str(),
        );
        let url = Box::leak(vec![PreloadPart::Literal(url)].into_boxed_slice());
        let definitions = Box::leak(
            vec![Baked {
                name: "feed",
                method: "GET",
                url,
                headers: if secret {
                    &[("Authorization", &[PreloadPart::Secret("session")])]
                } else {
                    &[]
                },
                body: None,
                timeout_ms: None,
                when,
                secrets: if secret { &["session"] } else { &[] },
            }]
            .into_boxed_slice(),
        );
        Source {
            definitions,
            grants: format!("net.fetch http://{}\nsecret.keep session", self.address),
            parsed: Arc::new(AtomicUsize::new(0)),
            activated: Arc::new(AtomicUsize::new(0)),
            forget: false,
            reask: false,
            first_unloaded: false,
            order: Arc::default(),
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.releases.clear();
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.address);
        self.thread.take().unwrap().join().unwrap();
    }
}
#[derive(Clone)]
struct Source {
    definitions: &'static [Baked],
    grants: String,
    parsed: Arc<AtomicUsize>,
    activated: Arc<AtomicUsize>,
    forget: bool,
    reask: bool,
    first_unloaded: bool,
    order: Arc<Mutex<Vec<String>>>,
}
impl DataSource for Source {
    fn preloads(&self) -> &[Baked] {
        self.definitions
    }
    fn grants(&self) -> &str {
        &self.grants
    }
    fn activate(&mut self) -> Result<(), DataError> {
        self.activated.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("launch evaluated {name}")
    }
    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        _: &[Value],
    ) -> Result<Answer, DataError> {
        if source == "rotate" {
            if self.forget {
                store.forget("session").unwrap();
            } else {
                store.set("session", "new").unwrap();
            }
            return Ok(Answer::Now(Value::record(vec![Value::str("changed")])));
        }
        if source == "first" && self.first_unloaded {
            let url = self.definitions[0].fill(|_| None, preload_url).unwrap().url;
            return Ok(Answer::Later(exact_runner::Request::get(&format!(
                "{url}/first"
            ))));
        }
        if source == "named" {
            return Ok(Answer::Later(
                self.definitions[0]
                    .fill(|_| None, preload_url)
                    .unwrap()
                    .header("X-Trace", "new")
                    .preload("feed")
                    .unwrap(),
            ));
        }
        Ok(Answer::Later(
            self.definitions[usize::from(source == "after")]
                .fill(|_| Some("present-secret".into()), preload_url)
                .unwrap(),
        ))
    }
    fn parse(
        &mut self,
        _: &mut Store,
        source: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        let Outcome::Response(reply) = outcome else {
            panic!("{outcome:?}")
        };
        self.order.lock().unwrap().push(source.into());
        let previous = self.parsed.fetch_add(1, Ordering::AcqRel);
        if self.reask {
            assert_eq!(
                previous, 0,
                "boot settled a request produced by a fulfillment"
            );
            return Ok(Answer::Later(
                self.definitions[0].fill(|_| None, preload_url).unwrap(),
            ));
        }
        if source == "timeline" {
            return Ok(Answer::Now(Value::list(vec![Value::record(vec![
                Value::Number(1000.),
                Value::record(vec![Value::str("timeline")]),
            ])])));
        }
        Ok(Answer::Now(Value::record(vec![Value::str(
            &String::from_utf8(reply.body).unwrap(),
        )])))
    }
}
thread_local! { static ASYNCHRONOUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn start_io(
    bindings: Option<ibex2::host::Bindings>,
    grants: &str,
    wake: Option<(crate::executor::WakeFn, *mut std::ffi::c_void)>,
) -> Box<dyn Io> {
    Box::new(crate::executor::Executor::test_start(
        ASYNCHRONOUS.with(|v| v.get()),
        bindings,
        grants,
        wake,
    ))
}
thread_local! { static LOCAL: std::cell::RefCell<Option<LaunchPreloads>> = const { std::cell::RefCell::new(None) }; }
fn local() -> Option<LaunchPreloads> {
    LOCAL.with(|l| l.borrow().clone())
}
fn linked() -> Option<Box<dyn LaunchWork>> {
    local().map(|launch| Box::new(launch) as Box<dyn LaunchWork>)
}
fn fixture() -> LaunchPreloads {
    crate::store::PLATFORM
        .with(|p| *p.borrow_mut() = Some(Arc::new(ibex2::secrets::MemoryStore::new())));
    let launch = LaunchPreloads::default();
    *launch.0.reader.lock().unwrap() = Some(Arc::new(|grants, _, definitions| {
        let bindings = memory_endow(grants, "", false).bindings.unwrap();
        crate::store::read_launch_secrets(&bindings, grants, definitions)
    }));
    let bindings = memory_endow("secret.keep session", "", false)
        .bindings
        .unwrap();
    *launch.0.backend.lock().unwrap() = Some(Arc::new(crate::store::launch_backend_in(
        bindings.secrets,
        None,
    )));
    LOCAL.with(|l| *l.borrow_mut() = Some(launch.clone()));
    launch
}
fn factory(source: &Source) -> impl FnOnce() -> Source + Send + 'static {
    let source = source.clone();
    move || source
}
fn ready(launch: &LaunchPreloads) {
    launch.0.set.get().unwrap().control.wait_ready(1);
}
fn memory_endow(grants: &str, _: &str, fresh: bool) -> crate::store::Endowed {
    store::count(grants, fresh);
    let grants = format!(
        "{}\nstorage.kv {}\nstorage.kv exact.state\nstorage.kv exact.watch",
        exact_runner::io_grants(grants),
        crate::store::KEPT
    );
    let bindings = ibex2::host::Host::new()
        .with_secret_store(Box::new(ibex2::secrets::MemoryStore::new()))
        .with_kv_store(Box::new(ibex2::kv::MemoryStore::new()))
        .endow(ibex2::grant::GrantSet::parse(&grants).unwrap());
    let secrets = crate::store::Platform::of(&bindings)
        .with_namespace(exact_data::secrets::Namespace::memory());
    crate::store::Endowed {
        bindings: Some(bindings),
        snapshot: Vec::new(),
        unread_kept: Vec::new(),
        secrets: Some(Box::new(secrets)),
        ..crate::store::Endowed::none()
    }
}
struct Driven {
    bridge: Bridge<Source>,
    _wake: Box<Sender<()>>,
}
impl std::ops::Deref for Driven {
    type Target = Bridge<Source>;
    fn deref(&self) -> &Self::Target {
        &self.bridge
    }
}
impl std::ops::DerefMut for Driven {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.bridge
    }
}
fn boot(source: Source, plan: &[u8], candidate: bool, wakes: Sender<()>) -> (Driven, String) {
    let mut bridge = Bridge::with_links(Links {
        io: Some(IoLinks {
            preloads: linked,
            endow: memory_endow,
            start: start_io,
            ..IoLinks::LINKED
        }),
        ..Links::ALL
    });
    extern "C" fn wake(ctx: *mut std::ffi::c_void) {
        // SAFETY: the caller keeps this sender alive until the bridge is dropped.
        #[allow(unsafe_code)]
        let send = unsafe { &*ctx.cast::<Sender<()>>() };
        let _ = send.send(());
    }
    let sender = Box::new(wakes);
    let hooks = Hooks {
        wake: Some(wake),
        wake_ctx: (&*sender as *const Sender<()>).cast_mut().cast(),
        ..Hooks::none()
    };
    let len = if candidate {
        bridge.input_write(plan);
        bridge.prepare_plan(plan.len(), source, hooks, 100., 100.);
        assert_eq!(
            local().unwrap().mark(0).unwrap().1.committed,
            0.,
            "a prepared candidate has not carried content"
        );
        bridge.commit_plan()
    } else {
        bridge.boot_selected(plan.to_vec().leak(), || source.clone(), hooks, 100., 100.)
    };
    let batch = String::from_utf8(bridge.output_bytes(len as usize).to_vec()).unwrap();
    assert!(!batch.contains("\"error\":\""), "{batch}");
    (
        Driven {
            bridge,
            _wake: sender,
        },
        batch,
    )
}
fn plan() -> Vec<u8> {
    contract::compile("shape Reply\n  value: string\ncomponent App\n  resource feed = read() as shape Reply\n  view\n    text feed.value\n").unwrap().encode()
}

#[test]
fn filled_headers_follow_fetch_and_invalid_requests_do_not_expose_values() {
    for (value, invalid_url, accepted) in [
        ("ok\nX-Other: yes", false, false),
        ("bad\rvalue", false, false),
        ("\rvalue", false, true),
        ("nul\0byte", false, false),
        (" leading", false, true),
        ("trailing\t", false, true),
        ("secret-value", true, false),
    ] {
        let server = Server::new(1);
        let mut source = server.source(PreloadWhen::Start, true);
        if invalid_url {
            source.definitions = Box::leak(
                vec![Baked {
                    url: &[
                        PreloadPart::Literal("http://["),
                        PreloadPart::Secret("session"),
                    ],
                    headers: &[],
                    ..source.definitions[0]
                }]
                .into_boxed_slice(),
            );
        }
        let launch = fixture();
        *launch.0.reader.lock().unwrap() = Some(Arc::new(move |_, _, _| {
            BTreeMap::from([("session".into(), value.into())])
        }));
        launch.begin(false, factory(&source));
        launch.0.set.get().unwrap().control.wait_definitions();
        if accepted {
            let sent = server.request().to_ascii_lowercase();
            let normalised = ibex2::stdlib::fetch::normalize_value(value);
            assert!(
                sent.contains(&format!("authorization: {normalised}\r\n")),
                "{sent}"
            );
            server.release(0);
            ready(&launch);
            assert!(!format!("{:?}", launch.journal()).contains(normalised));
            assert_eq!(server.count.load(Ordering::Acquire), 1);
            continue;
        }
        let facts = launch.journal();
        assert_eq!(facts.len(), 1, "{facts:?}");
        assert_eq!(facts[0].name, "feed");
        assert_eq!(
            format!("{:?}", facts[0].outcome),
            if invalid_url {
                "InvalidUrl"
            } else {
                "InvalidHeader"
            }
        );
        assert!(!format!("{facts:?}").contains(value));
        assert_eq!(server.count.load(Ordering::Acquire), 0);
        assert_eq!(launch.mark(0).unwrap().1.handed, 0.);
    }
}

#[test]
fn begin_fetches_without_a_runner_and_ready_content_is_in_the_first_batch() {
    for candidate in [false, true] {
        let server = Server::new(1);
        let source = server.source(PreloadWhen::Start, false);
        let launch = fixture();
        launch.begin(false, factory(&source));
        assert!(server.request().contains("private-path?private-query"));
        assert_eq!(
            source.activated.load(Ordering::Acquire),
            0,
            "no engine or source activation at launch"
        );
        assert_eq!(
            source.parsed.load(Ordering::Acquire),
            0,
            "no runner at launch"
        );
        server.release(0);
        ready(&launch);
        let (wake, _) = channel();
        let (_bridge, batch) = boot(source.clone(), &plan(), candidate, wake);
        assert!(batch.contains("\"text\":\"content\""), "{batch}");
        assert_eq!(source.parsed.load(Ordering::Acquire), 1);
        assert_eq!(server.count.load(Ordering::Acquire), 1);
        let (_, mark) = launch.mark(0).unwrap();
        assert!(
            mark.handed > 0. && mark.completed >= mark.handed && mark.committed >= mark.completed
        );
        assert!(mark.sequence > 0);
        for fact in launch.journal() {
            assert_eq!(fact.origin, format!("http://{}", server.address));
        }
    }
}

#[test]
fn a_ready_preload_settles_a_dependent_boot_read_in_the_same_first_batch() {
    let server = Server::new(2);
    let mut source = server.source(PreloadWhen::Start, false);
    let second = server.source(PreloadWhen::Start, false);
    let mut definition = second.definitions[0];
    definition.name = "dependent";
    definition.url = Box::leak(
        vec![PreloadPart::Literal(Box::leak(
            format!("http://{}/dependent", server.address).into_boxed_str(),
        ))]
        .into_boxed_slice(),
    );
    source.definitions = Box::leak(vec![source.definitions[0], definition].into_boxed_slice());
    let launch = fixture();
    launch.begin(false, factory(&source));
    server.request();
    server.request();
    server.release(0);
    server.release(1);
    launch.0.set.get().unwrap().control.wait_ready(2);
    let plan = contract::compile("shape Reply\n  value: string\ncomponent App\n  resource first = read() as shape Reply\n  resource second = after(first.value) as shape Reply\n  view\n    text second.value\n").unwrap().encode();
    let (wake, _) = channel();
    let (_bridge, batch) = boot(source.clone(), &plan, false, wake);
    assert!(batch.contains("\"text\":\"content\""), "{batch}");
    assert_eq!(source.parsed.load(Ordering::Acquire), 2);
    assert_eq!(server.count.load(Ordering::Acquire), 2);
    assert!(launch.mark(1).unwrap().1.committed > 0.);
}

#[test]
fn discarding_a_prepared_batch_does_not_mark_an_unrelated_reply_as_preload_content() {
    let server = Server::new(2);
    let mut source = server.source(PreloadWhen::Start, false);
    let launch = fixture();
    launch.begin(false, factory(&source));
    server.request();
    server.release(0);
    ready(&launch);
    let thread = Box::new(std::thread::current());
    let mut bridge = Bridge::with_links(Links {
        io: Some(IoLinks {
            preloads: linked,
            endow: memory_endow,
            start: start_io,
            ..IoLinks::LINKED
        }),
        ..Links::ALL
    });
    extern "C" fn wake(ctx: *mut std::ffi::c_void) {
        // SAFETY: thread outlives the bridge and its retired callbacks.
        #[allow(unsafe_code)]
        unsafe { &*ctx.cast::<std::thread::Thread>() }.unpark();
    }
    let hooks = Hooks {
        wake: Some(wake),
        wake_ctx: (&*thread as *const std::thread::Thread).cast_mut().cast(),
        ..Hooks::none()
    };
    let plan = plan();
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), source.clone(), hooks, 100., 100.);
    bridge.discard_plan();
    assert_eq!(launch.mark(0).unwrap().1.committed, 0.);
    let mut different = source.definitions[0];
    different.url = Box::leak(
        vec![PreloadPart::Literal(Box::leak(
            format!("http://{}/other", server.address).into_boxed_str(),
        ))]
        .into_boxed_slice(),
    );
    source.definitions = Box::leak(vec![different].into_boxed_slice());
    bridge.boot(&plan, source.clone(), hooks, 100., 100.);
    server.request();
    server.release(1);
    let deadline = std::time::Instant::now() + HANG;
    while source.parsed.load(Ordering::Acquire) < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "the unrelated reply did not land"
        );
        std::thread::park_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
        bridge.pump(0.);
    }
    assert_eq!(
        launch.mark(0).unwrap().1.committed,
        0.,
        "the accepted reply used another URL"
    );
    drop(bridge);
}

#[test]
fn a_held_reply_does_not_delay_the_first_batch_and_delivers_without_a_second_request() {
    let server = Server::new(1);
    let source = server.source(PreloadWhen::Start, false);
    let launch = fixture();
    launch.begin(false, factory(&source));
    server.request();
    let (wake, wakes) = channel();
    let (mut bridge, batch) = boot(source.clone(), &plan(), false, wake);
    assert!(!batch.contains("\"text\":\"content\""));
    assert_eq!(source.parsed.load(Ordering::Acquire), 0);
    let len = bridge.input_write(br#"{"op":"outstanding"}"#);
    let len = bridge.agent(len);
    assert!(String::from_utf8_lossy(bridge.output_bytes(len as usize)).contains("feed"));
    assert_eq!(launch.mark(0).unwrap().1.committed, 0.);
    server.release(0);
    while source.parsed.load(Ordering::Acquire) == 0 {
        wakes.recv_timeout(HANG).unwrap();
        bridge.pump(0.);
    }
    assert_eq!(server.count.load(Ordering::Acquire), 1);
    assert!(launch.mark(0).unwrap().1.committed > 0.);
}

#[test]
fn prewarming_and_reordered_entry_points_send_each_definition_once_without_an_engine() {
    for order in [
        vec![0, 0, 1, 1, 2, 2],
        vec![1, 1, 0, 2, 0],
        vec![2, 2, 1, 0, 0],
    ] {
        let server = Server::new(1);
        let source = server.source(PreloadWhen::Start, false);
        let launch = fixture();
        for (i, op) in order.into_iter().enumerate() {
            match op {
                0 => launch.begin(true, factory(&source)),
                1 => launch.signal(false, factory(&source)),
                _ => launch.signal(true, factory(&source)),
            }
            if i == 0 && op == 0 {
                assert!(
                    launch.0.set.get().is_none(),
                    "prewarming starts no launch thread"
                );
            }
        }
        server.request();
        server.release(0);
        ready(&launch);
        assert_eq!(server.count.load(Ordering::Acquire), 1);
        assert_eq!(source.activated.load(Ordering::Acquire), 0);
    }
    let server = Server::new(1);
    let source = server.source(PreloadWhen::Start, false);
    let launch = fixture();
    launch.begin(false, factory(&source));
    launch.begin(false, factory(&source));
    launch.signal(false, factory(&source));
    launch.signal(false, factory(&source));
    server.request();
    server.release(0);
    ready(&launch);
    assert_eq!(server.count.load(Ordering::Acquire), 1);
}

#[test]
fn foreground_waits_for_opened_and_can_start_after_adoption() {
    let server = Server::new(1);
    let source = server.source(PreloadWhen::Foreground, false);
    let launch = fixture();
    launch.begin(false, factory(&source));
    launch.signal(false, factory(&source));
    launch.0.set.get().unwrap().control.wait_definitions();
    assert_eq!(server.count.load(Ordering::Acquire), 0);
    let (wake, _) = channel();
    let empty = contract::compile("component App\n  view\n    text \"empty\"\n")
        .unwrap()
        .encode();
    let (_bridge, _) = boot(source.clone(), &empty, false, wake);
    launch.journal();
    launch.signal(true, factory(&source));
    launch.signal(true, factory(&source));
    server.request();
    server.release(0);
    assert_eq!(server.count.load(Ordering::Acquire), 1);
    assert!(launch
        .journal()
        .iter()
        .any(|fact| fact.outcome == crate::executor::PreloadEvent::Sent));
}

#[test]
fn exclusions_do_not_even_construct_the_data_source() {
    const CHILD: &str = "EXACT_PRELOAD_EXCLUSION_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let launch = LaunchPreloads::default();
        launch.begin(false, || -> Source { panic!("excluded factory") });
        launch.signal(false, || -> Source { panic!("excluded factory") });
        launch.signal(true, || -> Source { panic!("excluded factory") });
        assert!(launch.0.set.get().is_none());
        return;
    }
    for exclusion in EXCLUSIONS {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "launch_preloads::tests::exclusions_do_not_even_construct_the_data_source",
            ])
            .env(CHILD, "1")
            .env(exclusion, "")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{exclusion}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

struct LaunchSecret {
    reads: Arc<AtomicUsize>,
    caller: std::thread::ThreadId,
    mode: u8,
}
impl ibex2::secrets::SecretStore for LaunchSecret {
    fn get(&self, _: &str) -> Result<Option<String>, ibex2::boundary::HostError> {
        assert_ne!(self.caller, std::thread::current().id());
        self.reads.fetch_add(1, Ordering::AcqRel);
        match self.mode {
            1 => Ok(None),
            2 => Err(ibex2::boundary::HostError::Failed(
                "locked before first unlock".into(),
            )),
            _ => Ok(Some("present-secret".into())),
        }
    }
    fn set(&self, _: &str, _: &str) -> Result<(), ibex2::boundary::HostError> {
        unreachable!()
    }
    fn forget(&self, _: &str) -> Result<(), ibex2::boundary::HostError> {
        unreachable!()
    }
}
fn secret_reader(launch: &LaunchPreloads, mode: u8, reads: Arc<AtomicUsize>) {
    let caller = std::thread::current().id();
    *launch.0.reader.lock().unwrap() = Some(Arc::new(move |grants, _, defs| {
        let backend = ibex2::host::Host::new().with_secret_store(Box::new(LaunchSecret {
            reads: reads.clone(),
            caller,
            mode,
        }));
        let bindings =
            backend.endow(ibex2::grant::GrantSet::parse(&exact_runner::io_grants(grants)).unwrap());
        crate::store::read_launch_secrets(&bindings, grants, defs)
    }));
}

#[test]
fn secrets_are_read_once_off_the_caller_and_unavailable_definitions_are_named_without_request_bytes(
) {
    let server = Server::new(1);
    let source = server.source(PreloadWhen::Start, true);
    let launch = fixture();
    let reads = Arc::new(AtomicUsize::new(0));
    secret_reader(&launch, 0, reads.clone());
    launch.begin(false, factory(&source));
    assert!(server.request().contains("present-secret"));
    server.release(0);
    ready(&launch);
    assert_eq!(reads.load(Ordering::Acquire), 1);
    let facts = launch.journal();
    assert_eq!(facts[0].name, "feed");
    let text = format!("{facts:?}");
    for private in [
        "private-path",
        "private-query",
        "Authorization",
        "present-secret",
    ] {
        assert!(!text.contains(private), "{text}");
    }

    for unavailable in [1, 2, 3] {
        let launch = fixture();
        let mut source = source.clone();
        if unavailable == 3 {
            source.grants.push_str(" user-presence");
        }
        let reads = Arc::new(AtomicUsize::new(0));
        secret_reader(&launch, unavailable, reads.clone());
        launch.begin(false, factory(&source));
        launch.0.set.get().unwrap().control.wait_definitions();
        assert_eq!(reads.load(Ordering::Acquire), usize::from(unavailable != 3));
        let facts = launch.journal();
        assert!(
            facts
                .iter()
                .any(|f| f.name == "feed"
                    && f.outcome == crate::executor::PreloadEvent::MissingSecret)
        );
        assert_eq!(server.count.load(Ordering::Acquire), 1);
    }
}

#[test]
fn a_boot_during_the_secret_read_adopts_before_dispatch_and_does_not_send_twice() {
    let server = Server::new(1);
    let source = server.source(PreloadWhen::Start, true);
    let launch = fixture();
    let (entered, entering) = channel();
    let (release, released) = channel();
    let released = Mutex::new(released);
    *launch.0.reader.lock().unwrap() = Some(Arc::new(move |_, _, _| {
        entered.send(()).unwrap();
        released.lock().unwrap().recv_timeout(HANG).unwrap();
        BTreeMap::from([("session".into(), "present-secret".into())])
    }));
    launch.begin(false, factory(&source));
    entering.recv_timeout(HANG).unwrap();
    let (wake, wakes) = channel();
    let (mut bridge, batch) = boot(source.clone(), &plan(), false, wake);
    assert!(!batch.contains("\"text\":\"content\""));
    assert_eq!(server.count.load(Ordering::Acquire), 0);
    release.send(()).unwrap();
    server.request();
    server.release(0);
    while source.parsed.load(Ordering::Acquire) == 0 {
        wakes.recv_timeout(HANG).unwrap();
        bridge.pump(0.);
    }
    assert_eq!(server.count.load(Ordering::Acquire), 1);
}

#[test]
fn setting_or_forgetting_a_secret_drops_inflight_and_ready_preloads_before_and_after_adoption() {
    for adopted in [false, true] {
        for complete in [false, true] {
            for forget in [false, true] {
                let server = Server::new(1);
                let mut source = server.source(PreloadWhen::Start, true);
                source.forget = forget;
                let launch = fixture();
                *launch.0.reader.lock().unwrap() = Some(Arc::new(|_, _, _| {
                    BTreeMap::from([("session".into(), "present-secret".into())])
                }));
                launch.begin(false, factory(&source));
                server.request();
                if complete {
                    server.release(0);
                    ready(&launch);
                }
                let (wake, _) = channel();
                let text = if adopted {
                    "shape Reply\n  value: string\ncomponent App\n  mutation result as shape Reply\n  action change\n    send result = rotate()\n  view\n    button press=change testId=\"change\"\n      text \"change\"\n"
                } else {
                    "shape Reply\n  value: string\ncomponent App\n  resource result = rotate() as shape Reply\n  view\n    text result.value\n"
                };
                let bytes = contract::compile(text).unwrap().encode();
                let (mut bridge, batch) = boot(source, &bytes, false, wake);
                if adopted {
                    let json: serde_json::Value = serde_json::from_str(&batch).unwrap();
                    let id = json["ops"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|op| op["kind"] == "button" || op["props"]["testId"] == "change")
                        .and_then(|op| op["id"].as_u64())
                        .expect("button in first batch") as u32;
                    bridge.dispatch(id, 0, 0, 0.);
                }
                server.release(0);
                let journal = launch.journal();
                // The host may already have drained it into the runner's journal.
                let len = bridge.input_write(br#"{"op":"logs"}"#);
                let len = bridge.agent(len);
                let logs = String::from_utf8_lossy(bridge.output_bytes(len as usize));
                assert!(
                    journal
                        .iter()
                        .any(|f| f.outcome == crate::executor::PreloadEvent::DroppedBySecret)
                        || logs.contains("DroppedBySecret"),
                    "{journal:?} {logs}"
                );
                assert_eq!(server.count.load(Ordering::Acquire), 1);
            }
        }
    }
}

#[test]
fn boot_stops_at_the_first_unresolved_ticket_and_the_executor_delivers_on_completion() {
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        let server = Server::new(2);
        let mut source = server.source(PreloadWhen::Start, false);
        source.first_unloaded = true;
        let launch = fixture();
        launch.begin(false, factory(&source));
        server.request();
        server.release(0);
        ready(&launch);
        let plan = contract::compile("shape Reply\n  value: string\ncomponent App\n  resource first = first() as shape Reply\n  resource second = read() as shape Reply\n  view\n    column\n      text first.value\n      text second.value\n").unwrap().encode();
        let (wake, wakes) = channel();
        let (mut bridge, batch) = boot(source.clone(), &plan, false, wake);
        assert!(!batch.contains("\"text\":\"content\""), "{batch}");
        assert_eq!(source.parsed.load(Ordering::Acquire), 0);
        assert!(server.request().contains("/first"));
        // The adopted ready preload settles on completion while `/first` is still held (LLP 1162 §8 Q2).
        while source.parsed.load(Ordering::Acquire) < 1 {
            wakes.recv_timeout(HANG).unwrap();
            bridge.pump(0.);
        }
        assert_eq!(*source.order.lock().unwrap(), ["read"]);
        server.release(1);
        while source.parsed.load(Ordering::Acquire) < 2 {
            wakes.recv_timeout(HANG).unwrap();
            bridge.pump(0.);
        }
        assert_eq!(*source.order.lock().unwrap(), ["read", "first"]);
        assert_eq!(server.count.load(Ordering::Acquire), 2);
    }
}

#[test]
fn boot_fulfills_a_reasking_source_once_and_hands_its_next_ask_to_the_executor() {
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        let server = Server::new(1);
        let mut source = server.source(PreloadWhen::Start, false);
        source.reask = true;
        let launch = fixture();
        launch.begin(false, factory(&source));
        server.request();
        server.release(0);
        ready(&launch);
        let (wake, _) = channel();
        let (mut bridge, batch) = boot(source.clone(), &plan(), false, wake);
        assert!(!batch.contains("\"error\":\""), "{batch}");
        assert_eq!(source.parsed.load(Ordering::Acquire), 1);
        assert!(launch.0.set.get().unwrap().owner.lock().unwrap().is_none());
        let size = bridge.input_write(br#"{"op":"outstanding"}"#);
        let size = bridge.agent(size);
        assert!(String::from_utf8_lossy(bridge.output_bytes(size as usize)).contains("feed"));
        assert_eq!(server.count.load(Ordering::Acquire), 1);
    }
}

#[test]
fn begin_with_no_definitions_starts_no_preload_workers_and_adopts_without_holding_reads() {
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        let server = Server::new(1);
        let source = server.source(PreloadWhen::Start, false);
        let mut empty = source.clone();
        empty.definitions = &[];
        let launch = fixture();
        launch.begin(false, factory(&empty));
        let control = &launch.0.set.get().unwrap().control;
        control.wait_definitions();
        assert_eq!(control.thread_count(), 0);
        let (wake, wakes) = channel();
        let (mut bridge, _) = boot(source.clone(), &plan(), false, wake);
        assert!(launch.0.set.get().unwrap().owner.lock().unwrap().is_none());
        server.request();
        server.release(0);
        while source.parsed.load(Ordering::Acquire) == 0 {
            wakes.recv_timeout(HANG).unwrap();
            bridge.pump(0.);
        }
        assert_eq!(control.thread_count(), 0);
    }
}

#[test]
fn definitions_wait_ends_at_one_second_while_the_secret_read_is_held() {
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        let server = Server::new(2);
        let source = server.source(PreloadWhen::Start, true);
        let launch = fixture();
        let (entered, entering) = channel();
        let (release, released) = channel();
        let released = Mutex::new(released);
        *launch.0.reader.lock().unwrap() = Some(Arc::new(move |_, _, _| {
            entered.send(()).unwrap();
            released.lock().unwrap().recv_timeout(HANG).unwrap();
            BTreeMap::from([("session".into(), "present-secret".into())])
        }));
        launch.begin(false, factory(&source));
        entering.recv_timeout(HANG).unwrap();
        let control = &launch.0.set.get().unwrap().control;
        let now = Arc::new(Mutex::new(std::time::Instant::now()));
        let clock = now.clone();
        control.test_clock(Arc::new(move || *clock.lock().unwrap()));
        control.definitions_pending(true);
        let (wake, wakes) = channel();
        let (mut bridge, _) = boot(source.clone(), &plan(), false, wake);
        *now.lock().unwrap() += Duration::from_millis(999);
        control.test_tick();
        assert_eq!(server.count.load(Ordering::Acquire), 0);
        *now.lock().unwrap() += Duration::from_millis(1);
        control.test_tick();
        server.request();
        server.release(0);
        while source.parsed.load(Ordering::Acquire) == 0 {
            wakes.recv_timeout(HANG).unwrap();
            bridge.pump(0.);
        }
        release.send(()).unwrap();
        server.request();
        server.release(1);
        assert_eq!(
            server.count.load(Ordering::Acquire),
            2,
            "late definitions still start"
        );
    }
}

fn widget_plan() -> Vec<u8> {
    let widget = contract::Widget {
        requires_secrets: false,
        kind: "feed-widget".into(),
        title: None,
        description: None,
        families: vec!["systemSmall".into()],
        watch_families: vec![],
        component: "Card".into(),
        props: "Props".into(),
        refresh: "timeline".into(),
        preview: serde_json::json!({"title":"preview"}),
        configuration: None,
    };
    let snapshot = contract::snapshot::compile("shape Props\n  title: string\ncomponent App\n  view\n    text \"app\"\ncomponent Card\n  props\n    title: string\n  view\n    text title\n", &widget).unwrap();
    snapshot.encode()
}

#[test]
fn a_timeline_leaves_launch_preloads_for_the_app_boot() {
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        let server = Server::new(2);
        let source = server.source(PreloadWhen::Start, false);
        let launch = fixture();
        launch.begin(false, factory(&source));
        server.request();
        server.release(0);
        ready(&launch);
        server.release(1);
        let bytes = widget_plan();
        let mut entry = Bridge::with_links(Links {
            io: Some(IoLinks {
                preloads: linked,
                endow: memory_endow,
                start: start_io,
                ..IoLinks::LINKED
            }),
            ..Links::ALL
        });
        entry.input_write(&[bytes.as_slice(), b"feed-widget"].concat());
        entry.boot_entry(
            bytes.len(),
            "feed-widget".len(),
            0,
            0,
            source.clone(),
            Hooks::none(),
            100.,
            100.,
        );
        let size = entry.entry_timeline(1000.);
        let result = String::from_utf8(entry.output_bytes(size as usize).to_vec()).unwrap();
        assert!(result.contains("timeline"), "{result}");
        assert!(launch.0.set.get().unwrap().owner.lock().unwrap().is_some());
        server.request();
        let (wake, _) = channel();
        let (_bridge, batch) = boot(source.clone(), &plan(), false, wake);
        assert!(batch.contains("\"text\":\"content\""), "{batch}");
        assert!(launch.0.set.get().unwrap().owner.lock().unwrap().is_none());
        assert_eq!(server.count.load(Ordering::Acquire), 2);
    }
}

#[path = "launch_rust_tests.rs"]
mod rust_launch;

#[test]
fn a_plan_only_selection_disables_named_taking_before_the_first_batch_and_dispatch() {
    static SELECTED: crate::delivery::Hooks = crate::delivery::Hooks {
        selected_plan: || Some(("plan-only".into(), named_plan())),
        selected_module: || Ok(None),
        candidate_delivery: |_, _| None,
        boot_started: || {},
        entry_refused: |_, why| panic!("{why}"),
        status_into: |_| {},
        take_note: || None,
        last_line: || None,
    };
    fn named_plan() -> Vec<u8> {
        contract::compile("shape Reply\n  value: string\ncomponent App\n  resource feed = named() as shape Reply\n  view\n    text feed.value\n").unwrap().encode()
    }
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        for selected in [false, true] {
            let server = Server::new(if selected { 2 } else { 1 });
            let source = server.source(PreloadWhen::Start, false);
            let launch = fixture();
            launch.begin(false, factory(&source));
            server.request();
            server.release(0);
            ready(&launch);
            let mut bridge = Bridge::with_links(Links {
                io: Some(IoLinks {
                    preloads: linked,
                    endow: memory_endow,
                    start: start_io,
                    ..IoLinks::LINKED
                }),
                ..Links::ALL
            });
            if selected {
                bridge.set_delivery(Some(&SELECTED));
            }
            let len = bridge.boot_selected(
                named_plan().leak(),
                || source.clone(),
                Hooks::none(),
                100.,
                100.,
            );
            let batch = String::from_utf8_lossy(bridge.output_bytes(len as usize));
            assert_eq!(batch.contains("\"text\":\"content\""), !selected, "{batch}");
            if selected {
                assert!(server.request().contains("x-trace: new"));
                server.release(1);
            }
            assert_eq!(
                server.count.load(Ordering::Acquire),
                if selected { 2 } else { 1 }
            );
        }
    }
}

#[test]
fn prepared_generations_disable_names_before_settlement_but_keep_equal_preloads() {
    #[derive(Clone)]
    struct Named {
        base: Source,
        body: &'static [u8],
    }
    impl DataSource for Named {
        fn grants(&self) -> &str {
            self.base.grants()
        }
        fn preloads(&self) -> &[Baked] {
            self.base.preloads()
        }
        fn replacement(&self, _: &[u8], _: &str, _: Vec<u8>) -> Result<Self, DataError> {
            Ok(self.clone())
        }
        fn query(&mut self, name: &str, args: &[Value]) -> Result<Value, DataError> {
            self.base.query(name, args)
        }
        fn answer(&mut self, _: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
            let mut request = self.base.definitions[0]
                .fill(|_| None, preload_url)
                .unwrap();
            request.body = self.body.to_vec();
            Ok(Answer::Later(request.preload("feed").unwrap()))
        }
        fn parse(
            &mut self,
            store: &mut Store,
            name: &str,
            args: &[Value],
            outcome: Outcome,
        ) -> Result<Answer, DataError> {
            self.base.parse(store, name, args, outcome)
        }
    }
    let plan = plan();
    let empty = contract::compile("component App\n  view\n    text \"empty\"\n")
        .unwrap()
        .encode();
    for asynchronous in [false, true] {
        ASYNCHRONOUS.with(|v| v.set(asynchronous));
        for carried in [false, true] {
            for equal in [false, true] {
                for path in [
                    "baked",
                    "plan",
                    "plan-delivery",
                    "carried",
                    "module",
                    "module-delivery",
                    "boot-plan",
                    "direct",
                ] {
                    let takes = path == "baked" || equal;
                    let server = Server::new(if takes { 1 } else { 2 });
                    let mut base = server.source(PreloadWhen::Start, false);
                    let mut definition = base.definitions[0];
                    definition.method = "POST";
                    definition.body = Some(&[PreloadPart::Literal("A")]);
                    base.definitions = Box::leak(vec![definition].into_boxed_slice());
                    let source = Named {
                        base,
                        body: if equal { b"A" } else { b"B" },
                    };
                    let launch = fixture();
                    let mut bridge = Bridge::with_links(Links {
                        io: Some(IoLinks {
                            preloads: linked,
                            endow: memory_endow,
                            start: start_io,
                            ..IoLinks::LINKED
                        }),
                        ..Links::ALL
                    });
                    if carried {
                        bridge.boot_selected(
                            empty.clone().leak(),
                            || source.clone(),
                            Hooks::none(),
                            100.,
                            100.,
                        );
                        bridge.data_ready();
                    }
                    let initial = source.clone();
                    launch.begin(false, move || initial);
                    assert!(server.request().starts_with("POST "));
                    server.release(0);
                    ready(&launch);
                    bridge.input_write(&plan);
                    let length = match path {
                        "baked" => bridge.boot_selected(
                            plan.clone().leak(),
                            || source.clone(),
                            Hooks::none(),
                            100.,
                            100.,
                        ),
                        "direct" => bridge.boot(&plan, source, Hooks::none(), 100., 100.),
                        "plan" => {
                            bridge.prepare_plan(plan.len(), source, Hooks::none(), 100., 100.)
                        }
                        "plan-delivery" => bridge.prepare_plan_with_delivery(
                            plan.len(),
                            source,
                            Hooks::none(),
                            100.,
                            100.,
                            Some(Default::default()),
                        ),
                        "carried" => bridge.prepare_plan_carried(
                            plan.len(),
                            source,
                            Hooks::none(),
                            100.,
                            100.,
                            None,
                            None,
                            None,
                            crate::abi::TreeBase::Live,
                        ),
                        "module" => bridge.prepare_module(
                            [plan.len(), 0, 0],
                            source,
                            Hooks::none(),
                            100.,
                            100.,
                        ),
                        "module-delivery" => bridge.prepare_module_with_delivery(
                            [plan.len(), 0, 0],
                            source,
                            Hooks::none(),
                            100.,
                            100.,
                            Some(Default::default()),
                            false,
                        ),
                        "boot-plan" => {
                            bridge.boot_plan(plan.len(), source, Hooks::none(), 100., 100.)
                        }
                        _ => unreachable!(),
                    };
                    let batch = String::from_utf8_lossy(bridge.output_bytes(length as usize));
                    assert!(!batch.contains("\"error\":\""), "{path}: {batch}");
                    assert_eq!(
                        batch.contains("\"text\":\"content\""),
                        takes,
                        "{path}, carried={carried}, equal={equal}: {batch}"
                    );
                    if !matches!(path, "baked" | "direct" | "boot-plan") {
                        bridge.commit_plan();
                    }
                    if !takes {
                        assert!(server.request().starts_with("POST "));
                        server.release(1);
                    }
                    assert_eq!(
                        server.count.load(Ordering::Acquire),
                        if takes { 1 } else { 2 }
                    );
                }
            }
        }
    }
}

#[test]
fn empty_launch_journal_drains_take_no_lock_and_late_facts_are_not_lost() {
    let launch = LaunchPreloads::default();
    {
        let journal = launch.0.journal.lock().unwrap();
        let reader = launch.clone();
        let (done, drained) = channel();
        let thread = std::thread::spawn(move || {
            for _ in 0..100 {
                assert!(reader.journal().is_empty());
            }
            done.send(()).unwrap();
        });
        let result = drained.recv_timeout(HANG);
        drop(journal);
        thread.join().unwrap();
        result.expect("an empty drain waited for the journal lock");
    }
    let writer = launch.clone();
    let thread = std::thread::spawn(move || {
        for i in 0..1000 {
            writer.record_fact(PreloadFact {
                name: i.to_string(),
                origin: String::new(),
                outcome: crate::executor::PreloadEvent::DroppedBySecret,
            });
        }
    });
    let mut facts = Vec::new();
    while !thread.is_finished() {
        facts.extend(launch.journal());
        std::thread::yield_now();
    }
    thread.join().unwrap();
    facts.extend(launch.journal());
    assert_eq!(facts.len(), 1000);
    assert!(facts
        .iter()
        .enumerate()
        .all(|(i, fact)| fact.name == i.to_string()));
    assert!(launch.journal().is_empty());
}

#[test]
fn manifest_settings_leave_at_launch_and_equal_reads_take_the_reply() {
    const TEST: &str =
        "launch_preloads::tests::manifest_settings_leave_at_launch_and_equal_reads_take_the_reply";
    let Ok(case) = std::env::var("EONE_APPLE_CASE") else {
        for case in ["unset", "empty", "launch", "grant", "header"] {
            let server = Server::new(1);
            let build = format!("http://{}/build", server.address);
            let value = format!("http://{}/launch", server.address);
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args([TEST, "--exact", "--nocapture"])
                .env("EONE_APPLE_CASE", case)
                .env("EONE_APPLE_BUILD", &build)
                .env_remove("EONE_APPLE_URL")
                .env_remove("EONE_APPLE_HEADER")
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            if case == "empty" {
                command.env("EONE_APPLE_URL", "");
            }
            if case == "launch" {
                command.env("EONE_APPLE_URL", &value);
            }
            if case == "grant" {
                command.env("EONE_APPLE_URL", "https://denied.example");
            }
            if case == "header" {
                command.env("EONE_APPLE_HEADER", "bad\nheader");
            }
            let child = command.spawn().unwrap();
            if !matches!(case, "grant" | "header") {
                assert!(server.request().contains(if case == "launch" {
                    "/launch/feed"
                } else {
                    "/build/feed"
                }));
                server.release(0);
            }
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{case}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                server.count.load(Ordering::Acquire),
                usize::from(!matches!(case, "grant" | "header"))
            );
        }
        return;
    };
    let server = Server::new(1);
    let mut source = server.source(PreloadWhen::Start, false);
    let build: &'static str = std::env::var("EONE_APPLE_BUILD").unwrap().leak();
    source.definitions = vec![Baked {
        url: vec![
            PreloadPart::Env("EONE_APPLE_URL", build),
            PreloadPart::Literal("/feed"),
        ]
        .leak(),
        headers: &[("X-Note", &[PreloadPart::Env("EONE_APPLE_HEADER", "built")])],
        ..source.definitions[0]
    }]
    .leak();
    source.grants = format!(
        "net.fetch {}\nenv.launch EONE_APPLE_URL\nenv.launch EONE_APPLE_HEADER",
        url::Url::parse(build)
            .unwrap()
            .origin()
            .ascii_serialization()
    );
    let launch = fixture();
    launch.begin(false, factory(&source));
    launch.0.set.get().unwrap().control.wait_definitions();
    if matches!(case.as_str(), "grant" | "header") {
        let facts = if case == "header" {
            launch.journal()
        } else {
            launch.0.set.get().unwrap().control.handed();
            launch.journal()
        };
        assert_eq!(facts.len(), 1, "{facts:?}");
        assert_eq!(
            facts[0].outcome,
            if case == "header" {
                crate::executor::PreloadEvent::InvalidHeader
            } else {
                crate::executor::PreloadEvent::RefusedGrant
            }
        );
        assert_eq!(
            facts[0].origin,
            if case == "grant" {
                "https://denied.example".into()
            } else {
                url::Url::parse(build)
                    .unwrap()
                    .origin()
                    .ascii_serialization()
            }
        );
        return;
    }
    ready(&launch);
    let value = if case == "launch" {
        std::env::var("EONE_APPLE_URL").unwrap()
    } else {
        build.into()
    };
    let mut request = exact_runner::Request::get(&format!("{value}/feed"));
    request.headers = vec![("X-Note".into(), "built".into())];
    // The app's own read, as the runner stamps it.
    request.reach.origin = exact_runner::CallOrigin::App;
    let out = exact_runner::RequestOut {
        completion: None,
        ticket: 1,
        target: "feed".into(),
        request,
        class: exact_runner::RequestClass::Read,
        forced: false,
    };
    let (reply, timing) = launch
        .answer(&out, &source.grants)
        .expect("equal read takes held reply");
    assert!(timing.cached);
    assert!(matches!(reply, Outcome::Response(r) if r.body == b"content"));
    assert!(launch
        .journal()
        .iter()
        .any(|fact| fact.outcome == crate::executor::PreloadEvent::Taken));
}

#[test]
fn unconditional_root_declared_get_source_preloads_automatically() {
    let body = br#"[{"title":"hello"}]"#;
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes()
    .into_iter()
    .chain(body.iter().copied())
    .collect();
    let server = Server::responding(vec![resp]);
    let src = format!(
        "shape Row\n  title: string\nsource feed() as shape Row[]\n  url \"http://{}/items\"\ncomponent App\n  resource items = feed() as shape Row[] else empty()\n  view\n    text \"ok\"\n",
        server.address
    );
    let plan: &'static [u8] =
        Box::leak(contract::compile(&src).unwrap().encode().into_boxed_slice());
    let launch = fixture();
    launch.begin_with_plan(false, plan, exact_runner::GrantsData::default);
    assert!(server.request().starts_with("GET /items HTTP/1.1"));
    server.release(0);
    ready(&launch);
    let mut runner = exact_runner::Runner::boot(
        exact_plan::Plan::decode(plan).unwrap(),
        exact_runner::GrantsData::default(),
        exact_kernel::Kernel::new(Box::new(exact_kernel::MonospaceMeasurer::default())),
        exact_runner::Viewport::default(),
        "/",
    )
    .unwrap();
    let (pending, fulfilled) = (&launch as &dyn LaunchWork).settle(&mut runner).unwrap();
    assert!(pending.is_empty());
    assert_eq!(fulfilled, vec![PreloadId(0)]);
    assert_eq!(launch.mark(0).unwrap().0, "feed");
}
