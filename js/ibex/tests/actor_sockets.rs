//! The WebSockets of an actor's module, through the class that a build binds for it. The test is
//! the host and the server.
use exact_engine_api::Reply;
use exact_js_api::{EngineConfig, ExecutionMode, StatelessGrants};
use exact_js_ibex::actor::sockets::{SocketEvent, SocketMessage, SocketRequest, MESSAGE_LIMIT};
use exact_js_ibex::{IbexActorRuntime as Actor, IbexAppCarrier as Carrier};
use exact_js_ibex_compile::compile_module_graph;
use exact_plan::{builder::PlanBuilder, TypeKind, Value};

const NAMES: &str = include_str!("../../ts-build/src/exact-actor.mjs");

const APP: &str = r#"
let log = "", socket;
const note = (text) => { log += text + ";"; };
const caught = (run) => { try { run(); return "ran"; } catch (error) { return error.name; } };
function watch(ws, name) {
  ws.onopen = (event) => note(name + event.type + ws.readyState + ws.protocol);
  ws.addEventListener("message", ({ data }) => note(name + (typeof data === "string" ? data : new Uint8Array(data).join())));
  ws.onmessage = () => note(name + "on");
  ws.onerror = (event) => note(name + "error " + event.message);
  ws.onclose = ({ code, reason, wasClean }) => note(name + "close" + ws.readyState + " " + code + reason + wasClean);
  return ws;
}
export function read() { return log; }
export function open() {
  socket = watch(new WebSocket("wss://a.example.test/live?x=1", ["v2", "v1"]), "");
  return socket.url + socket.readyState + caught(() => socket.send("early"));
}
export function plain() { return watch(new WebSocket(new URL("https://a.example.test")), "p").url; }
export function talk() {
  socket.send("héllo");
  socket.send(new Uint8Array([1, 2, 3]).subarray(1));
  socket.send(new ArrayBuffer(2));
  return socket.bufferedAmount + "/" + WebSocket.OPEN;
}
export function amount() { return "" + socket.bufferedAmount; }
export function close() {
  const refused = [() => socket.close(1001), () => socket.close(3000, "x".repeat(124))].map(caught);
  socket.close("3001", "bye");
  socket.close("1000");
  socket.send("late");
  return refused.join() + socket.readyState;
}
export function denied() { watch(new WebSocket("wss://b.example.test/"), "d"); return log; }
export function crowded() { for (let i = 0; i < 256; i++) setTimeout(() => {}, 1000); return [denied, () => setTimeout(() => {}, 1000)].map(caught).join(); }
export function wrong() {
  return [() => new WebSocket("ftp://a.example.test"), () => new WebSocket("wss://a.example.test/#x"),
    () => new WebSocket("wss://a.example.test", "a b"), () => new WebSocket("wss://a.example.test", ["a", "a"]),
    () => socket.send("x".repeat(1048577))].map(caught).join();
}
export function many() {
  for (let i = 0; i < 8; i++) new WebSocket("wss://a.example.test/" + i);
  return caught(() => new WebSocket("wss://a.example.test/9"));
}
export async function wait() { return await new Promise(done => { socket.onmessage = ({ data }) => done(data); }); }
export function waitClose() {
  return new Promise(done => {
    socket.onerror = () => socket.send("late");
    socket.onclose = ({ code }) => done(String(code));
  });
}
export function broken() { socket.onmessage = () => { throw Error("in a handler"); }; return ""; }
export function __exactLocalPump() { return false; }
"#;

fn app() -> Carrier {
    let mut plan = PlanBuilder::new(0, 0);
    let text = plan.primitive(TypeKind::String);
    for name in [
        "read",
        "open",
        "plain",
        "talk",
        "amount",
        "close",
        "denied",
        "crowded",
        "wrong",
        "many",
        "wait",
        "waitClose",
        "broken",
    ] {
        plan.source(name, &[], text);
    }
    let (names, _) = NAMES.rsplit_once("export {").unwrap();
    let source = format!("{names}const WebSocket = Socket, setTimeout = startTimeout;{APP}");
    let grants = [
        "net.fetch https://b.example.test",
        "net.websocket wss://a.example.test",
    ];
    carrier(plan, &source, &grants)
}

fn carrier(plan: PlanBuilder, source: &str, grants: &[&str]) -> Carrier {
    let grants: Vec<_> = grants.iter().map(|line| line.to_string()).collect();
    let code = compile_module_graph("app.mjs", &[("app.mjs", source)]).unwrap();
    let code = code
        .with_grants(StatelessGrants::BOTH)
        .with_fetch_grants(&grants);
    Carrier::from_plan(plan.finish().unwrap(), code.bytes, EngineConfig::default()).unwrap()
}

struct Host(Actor, Carrier);

impl Host {
    fn new() -> Self {
        Self::of(app())
    }

    fn of(app: Carrier) -> Self {
        let mode = ExecutionMode::StatefulActor;
        let mut actor = Actor::new(EngineConfig::default(), 1, mode, []).unwrap();
        actor.drive_timers(0.);
        Self(actor, app)
    }

    fn start(&mut self, name: &str) {
        let args = Value::list(vec![]).to_bytes();
        let instance = self.0.instance();
        (self.0.start_local_call(&instance, &self.1, name, &args)).unwrap();
    }

    fn call(&mut self, name: &str) -> String {
        self.start(name);
        self.answer()
    }

    fn answer(&mut self) -> String {
        match self.0.take_replies().pop() {
            Some((_, Reply::Called(Ok(bytes)))) => {
                Value::from_bytes(&bytes).unwrap().as_str().unwrap().into()
            }
            other => panic!("{other:?}"),
        }
    }

    /// Open the socket of `open`, and return its number.
    fn opened(&mut self) -> u64 {
        self.call("open");
        let Some((id, SocketRequest::Open { .. })) = self.0.take_sockets().pop() else {
            panic!("no opening")
        };
        self.0.hear_socket(id, SocketEvent::Open("v1".into()));
        id
    }
}

fn text(text: &str) -> SocketMessage {
    SocketMessage::Text(text.into())
}

fn message(message: SocketMessage) -> SocketEvent {
    SocketEvent::Message(message)
}

fn close(code: u16, reason: &str) -> SocketRequest {
    SocketRequest::Close {
        code,
        reason: reason.into(),
    }
}

#[test]
fn failed_actor_initialization_discards_queued_work() {
    let mut plan = PlanBuilder::new(0, 0);
    let text = plan.primitive(TypeKind::String);
    plan.source("read", &[], text);
    let (names, _) = NAMES.rsplit_once("export {").unwrap();
    let source = format!(
        r#"{names}
        new Socket("wss://a.example.test");
        startTimeout(() => {{}}, 1);
        throw Error("initialization failed");
        export function read() {{ return ""; }}
        export function __exactLocalPump() {{ return false; }}"#
    );
    let mut h = Host::of(carrier(
        plan,
        &source,
        &["net.websocket wss://a.example.test"],
    ));
    let args = Value::list(vec![]).to_bytes();
    let batch = h.0.instance();
    let error =
        h.0.start_local_call(&batch, &h.1, "read", &args)
            .unwrap_err();
    assert!(
        error.to_string().contains("initialization failed"),
        "{error}"
    );
    assert!(h.0.take_sockets().is_empty());
    assert_eq!(h.0.next_timer_ms(), None);
    assert_eq!(h.0.live_vm_count(), 0);
    let next =
        h.0.start_local_call(&batch, &h.1, "read", &args)
            .unwrap_err();
    assert!(next.to_string().contains("initialization failed"), "{next}");
    h.1 = app();
    assert_eq!(h.call("read"), "");
}

#[test]
fn a_socket_opens_talks_and_closes() {
    let mut h = Host::new();
    assert_eq!(
        h.call("open"),
        "wss://a.example.test/live?x=10InvalidStateError"
    );
    let open = SocketRequest::Open {
        url: "wss://a.example.test/live?x=1".into(),
        protocols: vec!["v2".into(), "v1".into()],
    };
    assert_eq!(h.0.take_sockets(), [(1, open)]);
    assert!(h.0.hear_socket(1, SocketEvent::Open("v1".into())).is_some());
    assert_eq!(h.call("talk"), "10/1");
    let sent = [
        text("héllo"),
        SocketMessage::Binary(vec![2, 3]),
        SocketMessage::Binary(vec![0, 0]),
    ];
    let sent = sent.map(|message| (1, SocketRequest::Send(message)));
    assert_eq!(h.0.take_sockets(), sent);
    assert!(h.0.hear_socket(1, SocketEvent::Sent(6)).is_none());
    assert_eq!(h.call("amount"), "4");
    h.0.hear_socket(1, message(text("one")));
    h.0.hear_socket(1, message(SocketMessage::Binary(vec![7, 8])));
    assert_eq!(h.call("close"), "InvalidAccessError,SyntaxError2");
    assert_eq!(h.0.take_sockets(), [(1, close(3001, "bye"))]);
    h.0.hear_socket(1, message(text("late")));
    let closed = SocketEvent::Closed {
        code: 3001,
        reason: "bye".into(),
    };
    h.0.hear_socket(1, closed.clone());
    assert!(h.0.hear_socket(1, closed).is_none());
    assert_eq!(h.call("read"), "open1v1;on;one;on;7,8;close3 3001byetrue;");
    assert_eq!(h.call("plain"), "wss://a.example.test/");
    h.0.hear_socket(2, SocketEvent::Failed("offline".into()));
    assert!(h
        .call("read")
        .ends_with("perror offline;pclose3 1006false;"));
    assert_eq!(h.0.take_diagnostics(), []);
}

#[test]
fn an_origin_without_a_grant_fails_inside_the_actor() {
    let mut h = Host::new();
    assert_eq!(h.call("denied"), "");
    assert_eq!(h.0.take_sockets(), []);
    assert!(h.0.run_timer().is_some());
    let why = "derror Add `net.websocket wss://b.example.test` to the grants of app.ts to open this WebSocket;dclose3 1006false;";
    assert_eq!(h.call("read"), why);
    assert_eq!(h.0.take_sockets(), []);
    // It fails also when no timer is left, and leaves no room for another.
    let mut h = Host::new();
    assert_eq!(h.call("crowded"), "ran,RangeError");
    assert!(h.0.run_timer().is_some());
    assert_eq!(h.call("read"), why);
}

#[test]
fn an_actor_that_ends_closes_its_sockets() {
    let mut h = Host::new();
    let id = h.opened();
    h.start("wait");
    assert_eq!(h.0.take_replies(), []);
    h.call("plain");
    h.0.retire();
    // The second one never reached the host.
    assert_eq!(h.0.take_sockets(), [(id, close(1000, ""))]);
    h.0.take_replies();
    for event in [message(text("late")), SocketEvent::Failed("late".into())] {
        assert!(h.0.hear_socket(id, event).is_none());
    }
    assert_eq!(h.call("read"), "");
    let next = h.opened();
    assert!(next > id);
}

#[test]
fn a_call_waits_for_a_message() {
    let mut h = Host::new();
    let id = h.opened();
    h.start("wait");
    assert_eq!(h.0.take_replies(), []);
    h.0.hear_socket(id, message(text("answer")));
    assert_eq!(h.answer(), "answer");
}

#[test]
fn an_error_in_a_handler_belongs_to_no_call() {
    let mut h = Host::new();
    let id = h.opened();
    h.call("broken");
    h.0.hear_socket(id, message(text("m")));
    let [(_, fault)] = h.0.take_diagnostics().try_into().unwrap();
    assert!(fault.to_string().contains("in a handler"), "{fault}");
    // The listener still ran.
    assert_eq!(h.call("read"), "open1v1;m;");
}

#[test]
fn a_failed_socket_still_has_a_close_turn() {
    let mut h = Host::new();
    let id = h.opened();
    h.start("waitClose");
    h.0.hear_socket(id, SocketEvent::Failed("offline".into()));
    assert_eq!(h.answer(), "1006");
    assert!(h.0.take_sockets().is_empty());

    let id = h.opened();
    h.start("wait");
    h.0.hear_socket(id, SocketEvent::Failed("offline".into()));
    let Some((_, Reply::Called(Err(error)))) = h.0.take_replies().pop() else {
        panic!("the message can no longer arrive");
    };
    assert!(error.message.contains("[js:unsettled-microtask]"));
}

#[test]
fn a_socket_has_limits() {
    let mut h = Host::new();
    let id = h.opened();
    let refused = "SyntaxError,SyntaxError,SyntaxError,SyntaxError,RangeError";
    assert_eq!(h.call("wrong"), refused);
    assert_eq!(h.0.take_sockets(), []);
    h.0.hear_socket(id, message(SocketMessage::Binary(vec![0; MESSAGE_LIMIT])));
    h.0.hear_socket(id, SocketEvent::Failed(String::new()));
    h.0.take_diagnostics();
    assert_eq!(h.call("many"), "RangeError");
    assert_eq!(h.0.take_sockets().len(), 8);
}

/// Use the bytecode from the TypeScript compiler's `convex_actor_bytecode` test.
#[test]
#[ignore = "needs the admitted Convex actor at CONVEX_ACTOR"]
fn the_convex_client_reconnects() {
    let bytes = std::fs::read(std::env::var_os("CONVEX_ACTOR").unwrap()).unwrap();
    assert!(bytes.starts_with(exact_js_api::CompiledModule::ACTOR_PROFILE));
    for (answered, shown) in [(false, true), (true, true), (true, false)] {
        replay_write(bytes.clone(), answered, shown);
    }
}

/// `answered`: the write has its answer before the drop. `shown`: the list has one before the write.
fn replay_write(bytes: Vec<u8>, answered: bool, shown: bool) {
    let mut plan = PlanBuilder::new(0, 0);
    let string = plan.primitive(TypeKind::String);
    plan.source("watch", &[], string);
    plan.source("send", &[], string);
    plan.source("act", &[], string);
    let app = Carrier::from_plan(plan.finish().unwrap(), bytes, EngineConfig::default()).unwrap();
    let mut h = Host::of(app);
    let frames = |h: &mut Host| {
        h.0.take_sockets()
            .into_iter()
            .filter_map(|(_, request)| match request {
                SocketRequest::Send(SocketMessage::Text(text)) => {
                    Some(serde_json::from_str::<serde_json::Value>(&text).unwrap())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let ack = r#"{"type":"MutationResponse","requestId":0,"success":true,"result":null,"ts":"AgAAAAAAAAA=","logLines":[]}"#;
    let mut first = None;
    let mut now = 0.;
    let mut waits = Vec::new();
    let mut open = 0;
    assert_eq!(h.call("watch"), "nothing");
    for (attempt, value) in ["7", "7", "7", "9"].into_iter().enumerate() {
        let from = now;
        let id = loop {
            if let Some((id, SocketRequest::Open { url, .. })) = h.0.take_sockets().pop() {
                assert_eq!(url, "wss://a.example.test/api/1.51.0/sync");
                break id;
            }
            now += h.0.next_timer_ms().unwrap();
            assert!(now - from <= 6000., "no reconnect on attempt {attempt}");
            h.0.drive_timers(now);
            h.0.run_timer();
        };
        waits.push(now - from);
        // The second and third connections fail before they open.
        if attempt == 1 || attempt == 2 {
            h.0.hear_socket(id, SocketEvent::Failed("offline".into()));
            continue;
        }
        h.0.hear_socket(id, SocketEvent::Open(String::new()));
        open = id;
        let sent = frames(&mut h);
        assert_eq!(sent[0]["type"], "Connect");
        assert_eq!(sent[1]["modifications"][0]["udfPath"], "widgets:list");
        let session = sent[0]["sessionId"].as_str().unwrap().to_owned();
        if attempt != 0 {
            assert_eq!(first, Some((session.clone(), sent[2].clone())));
            h.0.hear_socket(id, message(text(ack)));
            assert!(h.0.take_replies().is_empty());
        }
        let ts = if attempt == 0 {
            "AQAAAAAAAAA="
        } else {
            "AgAAAAAAAAA="
        };
        let mut start = "AAAAAAAAAAA=";
        if attempt != 0 {
            // A deployment confirms a token this way, before it has run the queries.
            let confirmed = serde_json::json!({
                "type": "Transition",
                "startVersion": {"querySet":0,"ts":start,"identity":0},
                "endVersion": {"querySet":0,"ts":ts,"identity":0},
                "modifications": []
            });
            h.0.hear_socket(id, message(text(&confirmed.to_string())));
            assert!(h.0.take_replies().is_empty(), "answered = {answered}");
            start = ts;
        }
        let reply = serde_json::json!({
            "type": "Transition",
            "startVersion": {"querySet":0,"ts":start,"identity":0},
            "endVersion": {"querySet":1,"ts":ts,"identity":0},
            "modifications": [{"type":"QueryUpdated","queryId":0,"value":[value],"logLines":[],"journal":null}]
        });
        if attempt != 0 || shown {
            h.0.hear_socket(id, message(text(&reply.to_string())));
        }
        now += 1.;
        h.0.drive_timers(now);
        while h.0.run_timer().is_some() {}
        if attempt == 0 {
            assert_eq!(h.call("watch"), if shown { value } else { "nothing" });
            h.start("send");
            let [write] = frames(&mut h).try_into().unwrap();
            assert_eq!(write["udfPath"], "widgets:add");
            assert_eq!(write["requestId"], 0);
            first = Some((session, write));
            if answered {
                h.0.hear_socket(id, message(text(ack)));
            }
            assert!(h.0.take_replies().is_empty());
            h.0.hear_socket(id, SocketEvent::Failed("dropped".into()));
        } else {
            assert_eq!(h.answer(), format!("{value},{value}"));
            assert_eq!(h.call("watch"), value);
        }
    }
    h.start("act");
    let [asked] = frames(&mut h).try_into().unwrap();
    assert_eq!(
        (&asked["type"], &asked["udfPath"]),
        (&"Action".into(), &"widgets:act".into())
    );
    let done = serde_json::json!({"type":"ActionResponse","requestId":asked["requestId"],"success":true,"result":"done","logLines":[]});
    h.0.hear_socket(open, message(text(&done.to_string())));
    assert_eq!(h.answer(), "done");
    println!("waits before each connection, in ms: {waits:?}");
    // The client doubles a second for each retry and moves it by at most half.
    for (retry, wait) in waits[1..].iter().enumerate() {
        let base = 1000. * f64::from(1 << retry);
        assert!((base * 0.5..=base * 1.5).contains(wait), "{waits:?}");
    }
    assert_eq!(h.0.take_diagnostics(), []);
}
