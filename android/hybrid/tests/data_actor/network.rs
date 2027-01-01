//! A module of `dataActor` whose requests and WebSockets end in a server of the test.
use super::{boot, press, wire::Mirror};
use exact_android::app_http::Step;
use exact_android::data_actor::{ActorRoute, ActorSockets};
use exact_android::{encode_http_headers, Session};
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_service_sockets::*;
use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);

const APP: &str = r#"routes nav:
  home "/"
component App:
  state reading = false
  resource line = live() when reading as shape string else empty()
  mutation told as shape string
  action open:
    reading = true
  action ask:
    send told = reply()
  action again:
    send told = more()
  action reset:
    nav = reset(nav, path("home"))
  view:
    column:
      text line
      text `told ${told ?? "none"}`
      text (match failure(told) { case some(e) => e.message, case none => "fine" })
      button "open" press=open testId="open"
      button "ask" press=ask testId="ask"
      button "again" press=again testId="again"
      button "reset" press=reset testId="reset"
"#;

const NAMES: [&str; 3] = ["live", "reply", "more"];

/// The bundle that a build makes of `script`, which puts its functions in `it`.
fn module(script: &str, grants: &[&str]) -> Vec<u8> {
    let (imports, script) = script.split_once("---").unwrap_or(("", script));
    let (globals, _) = include_str!("../../../../js/ts-build/src/exact-actor.mjs")
        .rsplit_once("export {")
        .unwrap();
    let start = format!(
        "{imports}\n{globals}\nconst it = {{live: () => '', more: () => ''}};\n{script}\nconst {{ live, reply, more }} = it;\n"
    );
    let source = format!("{start}export {{ {} }};", NAMES.join(", "));
    let range = start.len()..source.len();
    let names = NAMES.map(|name| (name.into(), name.into()));
    let mut input = BundleInput::admit(&source, range.clone(), &names).unwrap();
    if imports.contains("exact:http") {
        input = input.with_http();
    }
    let code = compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let grants: Vec<_> = grants.iter().map(|line| line.to_string()).collect();
    code.with_fetch_grants(&grants).confined_actor().bytes
}

/// What the module asked of the network.
#[derive(Debug, PartialEq)]
enum Asked {
    Request(u64),
    Cancel(u64),
    Connect(u64, Vec<SocketAddr>, Vec<String>),
    Send(u64, WsMessageKind, Vec<u8>),
    Close(u64, u16, String),
    Abort(u64),
    /// The client itself is gone.
    End,
}

#[derive(Default)]
struct State {
    /// `None` is a request without an answer.
    requests: BTreeMap<u64, Option<Vec<u8>>>,
    listening: BTreeMap<u64, OnWsEvent>,
    credits: BTreeMap<u64, u32>,
    on_connect: Vec<WsEvent>,
}

/// Both ends of every connection.
#[derive(Clone)]
struct Server {
    state: Arc<(Mutex<State>, Condvar)>,
    asked: mpsc::Sender<Asked>,
    /// Holding this keeps the worker inside its next wake.
    gate: Arc<Mutex<()>>,
}

impl Server {
    fn step(&self, step: Step, id: u64) -> Option<Vec<u8>> {
        let (state, changed) = &*self.state;
        let mut state = state.lock().unwrap();
        match step {
            Step::Open => {
                state.requests.insert(id, None);
                let _ = self.asked.send(Asked::Request(id));
                None
            }
            Step::Write => Some(Vec::new()),
            Step::Head => {
                let answered = |s: &mut State| matches!(s.requests.get(&id), Some(None));
                let (state, _) = changed.wait_timeout_while(state, WAIT, answered).unwrap();
                state.requests.get(&id)?;
                let status = [(":status".to_owned(), "200".to_owned())];
                Some(encode_http_headers(&status).unwrap())
            }
            Step::Read => Some(std::mem::take(state.requests.get_mut(&id)?.as_mut()?)),
            _ => {
                state.requests.remove(&id);
                changed.notify_all();
                let _ = self.asked.send(Asked::Cancel(id));
                None
            }
        }
    }

    fn answer(&self, id: u64, body: &str) {
        let mut state = self.state.0.lock().unwrap();
        state.requests.insert(id, Some(body.into()));
        self.state.1.notify_all();
    }

    /// Tell the module about a socket.
    fn tell(&self, sink: &OnWsEvent, event: WsEvent) {
        sink(event);
    }

    fn sink(&self, id: u64) -> OnWsEvent {
        self.state.0.lock().unwrap().listening[&id].clone()
    }

    fn credits(&self, id: u64) -> u32 {
        self.state.0.lock().unwrap().credits[&id]
    }
}

struct Client(Server, ActorRoute);

impl AsyncWebSocketClient for Client {
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
        match (self.1)(&req.url) {
            Ok(addresses) => {
                let mut state = self.0.state.0.lock().unwrap();
                for event in state.on_connect.drain(..) {
                    on_event(event);
                }
                state.listening.insert(id, on_event);
                drop(state);
                let asked = Asked::Connect(id, addresses, req.protocols);
                let _ = self.0.asked.send(asked);
            }
            Err(why) => on_event(WsEvent::Failed(WsFailure::new(WsErrorKind::Other, why))),
        }
    }

    fn send(&self, id: u64, seq: u64, frame: WsFrame) {
        let _ = self
            .0
            .asked
            .send(Asked::Send(id, frame.kind, frame.payload));
        if seq != 0 {
            let (ok, reason) = (true, String::new());
            self.0.sink(id)(WsEvent::Sent { seq, ok, reason });
        }
    }

    fn read_batch(&self, _id: u64) {
        unreachable!("the actor reads one message at a time");
    }

    fn read(&self, id: u64, credits: u32) {
        *self
            .0
            .state
            .0
            .lock()
            .unwrap()
            .credits
            .entry(id)
            .or_default() += credits;
    }

    fn close(&self, id: u64, code: u16, reason: String) {
        let _ = self.0.asked.send(Asked::Close(id, code, reason));
    }

    fn drop_socket(&self, id: u64) {
        let _ = self.0.asked.send(Asked::Abort(id));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.asked.send(Asked::End);
    }
}

struct Page {
    session: Session,
    mirror: Mirror,
    woken: mpsc::Receiver<()>,
    asked: mpsc::Receiver<Asked>,
    server: Server,
    now: u64,
}

impl Page {
    fn open(script: &str, grants: &[&str]) -> Self {
        Self::on(script, grants, &[], WAIT)
    }

    /// Each lookup of a name takes the next of `answers`.
    fn on(script: &str, grants: &[&str], answers: &[&[&str]], silence: Duration) -> Self {
        let plan = contract::compile(APP).unwrap();
        let (tx, asked) = mpsc::channel();
        let server = Server {
            state: Arc::default(),
            asked: tx,
            gate: Arc::default(),
        };
        let parse = |ips: &&[&str]| ips.iter().map(|ip| ip.parse().unwrap()).collect();
        let answers: VecDeque<Vec<IpAddr>> = answers.iter().map(parse).collect();
        let answers = Mutex::new(answers);
        let (http, sockets) = (server.clone(), server.clone());
        let http = Arc::new(move |step, id, _: &[u8]| http.step(step, id));
        let sockets = ActorSockets {
            resolve: Arc::new(move |host| match host.parse() {
                Ok(ip) => Ok(vec![ip]),
                Err(_) => Ok(answers
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("one more lookup")),
            }),
            open: Arc::new(move |route| Ok(Arc::new(Client(sockets.clone(), route)))),
            silence,
        };
        let gate = server.gate.clone();
        let held = move || drop(gate.lock());
        let code = module(script, grants);
        let (session, mirror, woken) = boot(&plan, code, &NAMES, http, sockets, held);
        Self {
            session,
            mirror,
            woken,
            asked,
            server,
            now: 0,
        }
    }

    fn press(&mut self, button: &str) {
        self.now += 1;
        press(&mut self.session, &mut self.mirror, button, self.now);
    }

    fn texts(&self) -> Vec<String> {
        self.mirror.texts_under(self.mirror.roots[0])[..3].to_vec()
    }

    fn until(&mut self, at: usize, shown: &str) {
        let deadline = Instant::now() + WAIT;
        while self.texts()[at] != shown {
            let left = deadline.saturating_duration_since(Instant::now());
            let woken = self.woken.recv_timeout(left);
            woken.unwrap_or_else(|_| panic!("{shown}: {:?}", self.texts()));
            self.take();
        }
    }

    fn take(&mut self) {
        self.now += 1;
        self.session.wake_window(self.now);
        if let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
    }

    fn asks(&self) -> Asked {
        self.asked.recv_timeout(WAIT).unwrap()
    }
}

const REFRESH: &str = r#"import { fetch } from "exact:http";---
async function refresh() {
  const response = await fetch("https://127.0.0.1:4433/refresh", { method: "POST" });
  if (response.status !== 200) throw new Error("Refresh failed");
  return new TextDecoder().decode(response.body);
}
let pending, sent = 0;
function token() {
  return pending ??= refresh().finally(() => { pending = undefined; });
}
const read = async () => `${await token()} for ${++sent}`;
it.live = read; it.reply = read; it.more = () => `sent ${sent}`;"#;
const REFRESHES: &[&str] = &["net.fetch https://127.0.0.1:4433"];

#[test]
fn a_reader_gets_each_part_before_the_response_ends() {
    let fetch =
        include_str!("../../../../js/ts-build/src/exact-fetch.mjs").replacen("export ", "", 1);
    let script = r#"---
let reader;
it.reply = async () => {
  const reply = await fetch("https://127.0.0.1:4433/chat");
  reader = reply.body.getReader();
  return it.more();
};
it.more = async () => new TextDecoder().decode((await reader.read()).value);"#;
    let mut page = Page::open(&format!("{fetch}{script}"), REFRESHES);
    page.press("ask");
    assert_eq!(page.asks(), Asked::Request(1));
    page.server.answer(1, "first");
    page.until(0, "told first");
    page.server.answer(1, "second");
    page.press("again");
    page.until(0, "told second");
    page.press("reset");
    assert_eq!(page.asks(), Asked::Cancel(1));
}

#[test]
fn reset_cancels_all_eight_in_flight_requests() {
    let script = r#"import { fetch } from "exact:http";---
it.reply = () => {
  for (let i = 0; i < 8; i++) fetch("https://127.0.0.1:4433/notes", {});
  return "waiting";
};"#;
    let mut page = Page::open(script, REFRESHES);
    page.press("ask");
    for _ in 0..8 {
        assert!(matches!(page.asks(), Asked::Request(_)));
    }
    page.press("reset");
    let mut cancelled = Vec::new();
    for _ in 0..8 {
        let Asked::Cancel(id) = page.asks() else {
            panic!("expected cancellation")
        };
        cancelled.push(id);
    }
    cancelled.sort_unstable();
    assert_eq!(cancelled, [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn two_calls_share_one_request() {
    let mut page = Page::open(REFRESH, REFRESHES);
    page.press("ask");
    page.press("open");
    assert_eq!(page.asks(), Asked::Request(1));
    page.server.answer(1, "token");
    page.until(1, "told token for 1");
    page.until(0, "token for 2");
    assert_eq!(page.asks(), Asked::Cancel(1));
    assert!(page.asked.try_recv().is_err(), "a second request");
}

#[test]
fn a_reset_cancels_the_request_and_drops_the_answer_that_already_waits() {
    let mut page = Page::open(REFRESH, REFRESHES);
    page.press("ask");
    assert_eq!(page.asks(), Asked::Request(1));
    page.press("reset");
    assert_eq!(page.texts()[..2], ["told none", "[js:retired]"]);
    assert_eq!(page.asks(), Asked::Cancel(1));

    page.press("ask");
    assert_eq!(page.asks(), Asked::Request(2));
    page.server.answer(2, "late");
    assert_eq!(page.asks(), Asked::Cancel(2));
    page.woken.recv_timeout(WAIT).unwrap();
    // The answer waits for the session, which resets first.
    page.press("reset");
    page.take();
    assert_eq!(page.texts()[..2], ["told none", "[js:retired]"]);

    // The write leaves again only when the page asks again.
    page.press("ask");
    assert_eq!(page.asks(), Asked::Request(3));
    drop(page.session);
    assert_eq!(page.asked.recv_timeout(WAIT), Ok(Asked::Cancel(3)));
}

const TALK: &str = r#"let socket, heard = "";
const hear = text => { heard += text + "|"; };
it.reply = () => {
  socket = new Socket("wss://feed.test/feed", ["v2", "v1"]);
  socket.onopen = () => hear("open " + socket.protocol);
  socket.onmessage = ({ data }) => {
    hear(typeof data === "string" ? data : `${data.byteLength} bytes`);
    socket.send(data);
  };
  socket.onerror = ({ message }) => hear("error " + message);
  socket.onclose = ({ code, reason }) => hear(`close ${code} ${reason}`);
  return "asked";
};
it.live = () => {
  let last = "";
  return { next: () => new Promise(resolve => {
    const look = () => heard === last ? startTimeout(look, 1) : resolve({ value: last = heard });
    look();
  }) };
};
it.more = () => { socket.close(3001, "bye"); return `left ${socket.bufferedAmount}`; };"#;
const TALKS: &[&str] = &["net.websocket wss://feed.test"];
const PUBLIC: &[&str] = &["1.1.1.1"];

fn opened() -> WsEvent {
    WsEvent::Opened(WsOpened {
        protocol: "v1".into(),
        headers: Vec::new(),
    })
}

fn message(kind: WsMessageKind, payload: &[u8]) -> WsEvent {
    let payload = payload.to_vec();
    WsEvent::Message(WsFrame { kind, payload })
}

/// A page with an open socket of this number.
fn talking(silence: Duration) -> (Page, OnWsEvent) {
    let mut page = Page::on(TALK, TALKS, &[PUBLIC, PUBLIC], silence);
    page.press("open");
    page.press("ask");
    let sink = connects(&page, 1);
    page.until(0, "open v1|");
    (page, sink)
}

fn connects(page: &Page, id: u64) -> OnWsEvent {
    let protocols = ["v2", "v1"].map(String::from).to_vec();
    let address = "1.1.1.1:443".parse().unwrap();
    assert_eq!(page.asks(), Asked::Connect(id, vec![address], protocols));
    let sink = page.server.sink(id);
    page.server.tell(&sink, opened());
    sink
}

#[test]
fn an_abnormal_close_has_no_peer_reason() {
    let (mut page, sink) = talking(WAIT);
    page.server.tell(
        &sink,
        WsEvent::Closed {
            code: 1006,
            reason: "connection closed unexpectedly".into(),
            clean: false,
        },
    );
    page.until(0, "open v1|close 1006 |");
}

#[test]
fn a_socket_talks_until_its_closing_handshake() {
    let (mut page, sink) = talking(WAIT);
    let bytes = vec![7; 3];
    page.server
        .tell(&sink, message(WsMessageKind::Binary, &bytes));
    assert_eq!(page.asks(), Asked::Send(1, WsMessageKind::Binary, bytes));
    page.server
        .tell(&sink, message(WsMessageKind::Text, "zoë".as_bytes()));
    let text = "zoë".as_bytes().to_vec();
    assert_eq!(page.asks(), Asked::Send(1, WsMessageKind::Text, text));
    page.until(0, "open v1|3 bytes|zoë|");
    // One for the open, and one more after each message.
    assert_eq!(page.server.credits(1), 3);
    page.press("again");
    assert_eq!(page.asks(), Asked::Close(1, 3001, "bye".into()));
    page.until(1, "told left 0");
    let (code, reason, clean) = (3001, "so long".to_owned(), true);
    page.server.tell(
        &sink,
        WsEvent::Closed {
            code,
            reason,
            clean,
        },
    );
    page.until(0, "open v1|3 bytes|zoë|close 3001 so long|");
}

#[test]
fn a_reset_and_the_end_of_the_session_close_the_socket() {
    let (mut page, old) = talking(WAIT);
    page.press("reset");
    assert_eq!(page.asks(), Asked::Close(1, 1000, String::new()));
    page.server
        .tell(&old, message(WsMessageKind::Text, b"late"));
    page.press("ask");
    page.press("open");
    let new = connects(&page, 2);
    page.server
        .tell(&old, message(WsMessageKind::Text, b"later"));
    page.server
        .tell(&new, message(WsMessageKind::Text, b"mine"));
    assert_eq!(
        page.asks(),
        Asked::Send(2, WsMessageKind::Text, b"mine".into())
    );
    page.until(0, "open v1|mine|");
    drop(page.session);
    let asked = || page.asked.recv_timeout(WAIT).unwrap();
    assert_eq!(asked(), Asked::Close(2, 1000, String::new()));
    let (code, reason, clean) = (1000, String::new(), true);
    page.server.tell(
        &new,
        WsEvent::Closed {
            code,
            reason,
            clean,
        },
    );
    assert_eq!(asked(), Asked::End);
}

#[test]
fn a_socket_does_not_follow_its_name_to_an_address_outside_the_grants() {
    let private = std::net::Ipv4Addr::new(10, 0, 0, 1).to_string();
    let answers: &[&[&str]] = &[&["127.0.0.1"], &["1.1.1.1", &private]];
    let mut page = Page::on(TALK, TALKS, answers, WAIT);
    page.press("open");
    page.press("ask");
    let first = "error `feed.test` leads to an address outside `grants`|close 1006 |";
    page.until(0, first);
    page.press("ask");
    let local = "error the address is on the local network. Add `net.websocket local-network` to `grants`|close 1006 |";
    page.until(0, &format!("{first}{local}"));
    assert!(page.asked.try_recv().is_err(), "a connection");
}

#[test]
fn a_reset_stops_what_the_running_turn_asks_of_a_socket() {
    for asked in [
        "socket.send('late')",
        "new Socket('wss://feed.test/feed', [])",
        "socket.close(3001, 'late')",
    ] {
        let script = format!("{TALK}\nit.more = () => {{ {asked}; return 'asked'; }};");
        let mut page = Page::on(&script, TALKS, &[PUBLIC, PUBLIC], WAIT);
        page.press("ask");
        connects(&page, 1);
        page.until(0, "told asked");
        page.press("open");
        page.until(0, "open v1|");
        while page.woken.try_recv().is_ok() {}

        // The worker posts its answer before it carries what the same turn asked for.
        let gate = page.server.gate.clone();
        let held = gate.lock().unwrap();
        page.press("again");
        page.woken.recv_timeout(WAIT).unwrap();
        page.press("reset");
        drop(held);
        assert_eq!(page.asks(), Asked::Close(1, 1000, String::new()), "{asked}");
        drop(page.session);
        assert_eq!(page.asked.recv_timeout(WAIT), Ok(Asked::End), "{asked}");
    }
}

#[test]
fn port_zero_opens_nothing_even_under_a_wide_grant() {
    let script = TALK.replace("wss://feed.test/feed", "ws://127.0.0.1:0/feed");
    let grants = &["net.websocket local-network development"];
    let mut page = Page::on(&script, grants, &[], WAIT);
    page.press("open");
    page.press("ask");
    page.until(
        0,
        "error The WebSocket port must be between 1 and 65535|close 1006 |",
    );
    assert!(page.asked.try_recv().is_err(), "a connection");
}

#[test]
fn a_busy_queue_cannot_starve_timers_or_a_silent_socket() {
    let script = r#"let result = "waiting";
it.reply = () => {
  const socket = new Socket("wss://feed.test/feed", ["v1"]);
  let fired = false;
  startTimeout(() => { fired = true; }, 0);
  socket.onclose = () => { result = fired ? "fired" : "starved"; };
  return "asked";
};
it.more = () => result;"#;
    let mut page = Page::on(script, TALKS, &[PUBLIC], Duration::ZERO);
    // Both deadlines fall before the worker can block on its queue. A write is
    // no sign of life from the peer. The final event removes the socket.
    page.server.state.0.lock().unwrap().on_connect = vec![
        opened(),
        WsEvent::Sent {
            seq: 1,
            ok: true,
            reason: String::new(),
        },
        WsEvent::Closed {
            code: 1000,
            reason: String::new(),
            clean: true,
        },
    ];
    page.press("ask");
    assert!(matches!(page.asks(), Asked::Connect(1, ..)));
    page.until(0, "told asked");
    page.press("again");
    page.until(0, "told fired");
    let asks = page.asked.try_iter().collect::<Vec<_>>();
    assert_eq!(
        asks,
        [Asked::Send(1, WsMessageKind::Ping, vec![]), Asked::Abort(1)]
    );
}

#[test]
fn a_silent_connection_is_asked_once_and_then_given_up() {
    let (mut page, sink) = talking(Duration::from_millis(300));
    let ping = || Asked::Send(1, WsMessageKind::Ping, Vec::new());
    assert_eq!(page.asks(), ping());
    page.server.tell(&sink, message(WsMessageKind::Pong, b""));
    assert_eq!(page.asks(), ping());
    assert_eq!(page.asks(), Asked::Abort(1));
    page.until(0, "open v1|error The server does not answer|close 1006 |");
    assert_eq!(page.server.credits(1), 2);
}

#[test]
fn a_message_over_the_limit_ends_the_connection() {
    let (mut page, sink) = talking(WAIT);
    let long = vec![b'x'; (1 << 20) + 1];
    page.server.tell(&sink, message(WsMessageKind::Text, &long));
    assert_eq!(page.asks(), Asked::Close(1, 1009, String::new()));
    page.until(
        0,
        "open v1|error A WebSocket message takes at most 1 MiB|close 1006 |",
    );
}

#[test]
fn a_call_fails_when_the_worker_dies_under_it() {
    let script = r#"it.reply = () => { new Socket("wss://feed.test/feed"); return new Promise(() => {}); };"#;
    // Without an answer left, the lookup panics on the worker.
    let mut page = Page::on(script, TALKS, &[], WAIT);
    page.press("ask");
    page.until(1, "dataActor worker closed");
}
