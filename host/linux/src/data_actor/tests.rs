//! A window, its actor and a server of the test on this machine.
use super::*;
use crate::event_streams::socket::tests::{accept, listen};
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_secrets::{
    CredentialLease, Flight, LeasedBackend, OAuthMemoryStore, SecretError, TypedBackend,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

#[cfg(feature = "app-code-direct")]
mod app_code;
#[cfg(feature = "services")]
mod packages;

const WAIT: Duration = Duration::from_secs(10);
const RETIRED: &str = "[js:retired]";

/// `reply` runs in the client and `plain` outside it. `live` is a resource of the client.
const APP: &str = r#"routes nav:
  home "/"
component App:
  state reading = false
  state asked = 0
  resource line = live() when reading as shape string else empty()
  mutation told as shape string
  mutation other as shape string
  mutation held as shape string
  action open:
    reading = true
  action hide:
    reading = false
  action hold:
    send held = hold()
  action ask:
    send told = reply()
  action again:
    send told = more()
  action plain:
    send other = plain()
  action reset:
    nav = reset(nav, path("home"))
  view:
    column:
      text line testId="line"
      text (told ?? "none") testId="told"
      text (other ?? "none") testId="other"
      text (match failure(told) { case some(e) => e.message, case none => "none" }) testId="why"
      text (match failure(held) { case some(e) => e.message, case none => "none" }) testId="held"
      button "open" press=open testId="open"
      button "hide" press=hide testId="hide"
      button "hold" press=hold testId="hold"
      button "ask" press=ask testId="ask"
      button "again" press=again testId="again"
      button "plain" press=plain testId="plain"
      button "reset" press=reset testId="reset"
"#;

const NAMES: [&str; 5] = ["live", "reply", "more", "hold", "plain"];

const PUMP: &str = "__exactLocalPump";

/// What a script leaves out.
const REST: &str = r#"
if (!it.live) it.live = () => "";
if (!it.reply) it.reply = () => "";
if (!it.more) it.more = () => "";
if (!it.hold) it.hold = () => new Promise(resolve => startTimeout(() => resolve("late"), 60000));
if (!it.plain) it.plain = () => "";
const { live, reply, more, hold, plain } = it;
"#;

struct Page<C: Calls = Script> {
    host: Host<C>,
    woken: mpsc::Receiver<()>,
}

/// What `dataActor` names.
fn sources() -> Vec<String> {
    ["live", "reply", "more", "hold"].map(String::from).to_vec()
}

/// The bundle that a build makes of `script`, which puts its functions in `it`.
pub(crate) fn module(script: &str, grants: &[String], secrets: &[&str]) -> Vec<u8> {
    let (imports, script) = script.split_once("---").unwrap_or(("", script));
    let (globals, _) = include_str!("../../../../js/ts-build/src/exact-actor.mjs")
        .rsplit_once("export {")
        .unwrap();
    let start = format!("{imports}\n{globals}\nconst it = {{}};\n{script}\n{REST}");
    // What asks a package has the function that hears the reply.
    let pump = script.contains(PUMP).then_some(PUMP);
    let names: Vec<_> = NAMES.into_iter().chain(pump).collect();
    let source = format!("{start}export {{ {} }};", names.join(", "));
    let range = start.len()..source.len();
    let names: Vec<_> = (names.iter())
        .map(|name| (name.to_string(), name.to_string()))
        .collect();
    let mut input = BundleInput::admit(&source, range.clone(), &names).unwrap();
    if imports.contains("exact:http") {
        input = input.with_http();
    }
    if !secrets.is_empty() {
        input = input.with_secrets();
    }
    let secrets: Vec<_> = secrets
        .iter()
        .map(|name| format!("secret.keep {name}"))
        .collect();
    let code = compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let code = code.with_fetch_grants(grants).with_secret_grants(&secrets);
    code.confined_actor().bytes
}

impl Page {
    fn open(module: Vec<u8>) -> Self {
        Self::keeping(module, None)
    }

    fn keeping(module: Vec<u8>, secrets: Option<Arc<dyn SecretStore>>) -> Self {
        Self::on(Network::new(true), module, secrets)
    }

    fn on(network: Network, module: Vec<u8>, secrets: Option<Arc<dyn SecretStore>>) -> Self {
        let plan = contract::compile(APP).unwrap();
        let files = Default::default();
        let calls = Script::open(&plan, module, sources(), files, secrets, network).unwrap();
        Self::with(plan, calls)
    }
}

impl<C: Calls> Page<C> {
    fn with(plan: Plan, calls: C) -> Self {
        let platform = crate::font::platform(&plan).unwrap();
        let links = exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
        let start = (1, "/", |_: &mut exact_core_engine::CoreEngine| {});
        let mut host = Host::start_measured(plan, start, calls, (), (256, 144), links, platform)
            .unwrap_or_else(|e| panic!("{e}"));
        let (wake, woken) = mpsc::channel();
        host.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        host.settle().unwrap();
        host.frame().unwrap();
        Self { host, woken }
    }

    fn press(&mut self, name: &str) {
        self.host.press(self.host.find(name).unwrap()).unwrap();
        self.host.frame().unwrap();
    }

    fn until(&mut self, name: &str, shown: &str) {
        let deadline = Instant::now() + WAIT;
        while self.host.text(name).as_deref() != Some(shown) {
            let left = deadline.saturating_duration_since(Instant::now());
            let woken = self.woken.recv_timeout(left);
            woken.unwrap_or_else(|_| panic!("{name}: {:?}", self.host.text(name)));
            self.host.settle().unwrap();
            self.host.frame().unwrap();
        }
    }

    /// Ask, and wait for an answer that differs from the last one.
    fn asks(&mut self, name: &str, shown: &str) {
        self.press(name);
        self.until("told", shown);
    }
}

fn connection(server: &TcpListener) -> TcpStream {
    server.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + WAIT;
    let stream = loop {
        match server.accept() {
            Ok((stream, _)) => break stream,
            Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock),
        }
        assert!(Instant::now() < deadline, "no request came");
        std::thread::sleep(Duration::from_millis(10));
    };
    stream
}

fn request(server: &TcpListener) -> (TcpStream, String) {
    received(connection(server))
}

/// The first line of a request without a body, once all of it has arrived.
pub(crate) fn received(stream: TcpStream) -> (TcpStream, String) {
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
    let first = lines.next().unwrap();
    lines.take_while(|line| !line.is_empty()).for_each(drop);
    (stream, first)
}

pub(crate) fn answer(stream: &mut TcpStream, body: &str) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all((head + body).as_bytes())
}

/// The client ends the connection.
pub(crate) fn ends(stream: &mut TcpStream) {
    let end = stream.read(&mut [0]);
    let reset = |e: std::io::Error| e.kind() == std::io::ErrorKind::ConnectionReset;
    assert!(end.map_or_else(reset, |n| n == 0));
}

#[test]
fn the_listed_sources_share_one_client_until_a_reset() {
    let script = "let count = 0;
it.reply = () => `ask ${++count}`; it.more = () => `more ${++count}`; it.plain = () => `plain ${++count}`;";
    let mut page = Page::open(module(script, &[], &[]));
    page.asks("ask", "ask 1");
    page.asks("again", "more 2");
    page.press("plain");
    page.until("other", "plain 1");
    page.asks("ask", "ask 3");
    page.press("reset");
    page.asks("ask", "ask 1");
}

#[test]
fn a_reset_retries_a_waiting_read_and_retires_a_waiting_write() {
    let script = "let writes = 0, reads = 0;
it.live = () => writes ? new Promise(() => {}) : `new client, read ${++reads}`;
it.reply = () => `${++writes}`;";
    let mut page = Page::open(module(script, &[], &[]));
    page.asks("ask", "1");
    // The client answers neither.
    page.press("hold");
    page.press("open");
    page.press("reset");
    assert_eq!(page.host.text("held").unwrap(), RETIRED);
    page.until("line", "new client, read 1");
}

#[test]
fn an_iterator_follows_its_client_until_nobody_reads_it() {
    let script = "let client = 0, closed = 0;
it.live = () => {
  let n = 0;
  return {
    async next() {
      if (n === 3) return new Promise(() => {});
      await new Promise(resolve => startTimeout(resolve, 1));
      return { value: `value ${++n} of ${client || 'nobody'}` };
    },
    return() { closed++; return { done: true }; },
  };
};
it.reply = () => client = 'one'; it.more = () => `closed ${closed}`;";
    let mut page = Page::open(module(script, &[], &[]));
    page.asks("ask", "one");
    page.press("open");
    page.until("line", "value 3 of one");
    page.press("reset");
    assert_eq!(page.host.text("line"), None);
    page.press("open");
    page.until("line", "value 3 of nobody");
    page.press("hide");
    page.asks("again", "closed 1");
}

const REFRESH: &str = r#"import { fetch } from "exact:http";---
let refresh, sent = 0;
const read = async () => {
  refresh ??= fetch("http://ADDRESS/refresh", { method: "POST" });
  const { body } = await refresh;
  return `${new TextDecoder().decode(body)} for ${++sent}`;
};
it.live = read; it.reply = read; it.more = () => `sent ${sent}`;"#;

fn refreshing() -> (Page, TcpListener) {
    let (server, address) = listen();
    let grants = [format!("net.fetch http://{address}")];
    let script = REFRESH.replace("ADDRESS", &address);
    (Page::open(module(&script, &grants, &[])), server)
}

#[test]
fn one_deadline_covers_redirects_and_the_body_and_leaves_the_actor_ready() {
    let (server, address) = listen();
    let grants = [format!("net.fetch http://{address}")];
    let script = r#"import { fetch } from "exact:http";---
let calls = 0;
it.reply = async () => {
  const id = ++calls;
  try {
    const exactTimeout = id === 7 ? 30000 : 1000;
    const reply = await fetch("http://ADDRESS/start", { exactTimeout });
    return id + " " + new TextDecoder().decode(reply.body);
  } catch (e) {
    return id + " " + e.kind;
  }
};"#;
    let mut page = Page::open(module(&script.replace("ADDRESS", &address), &grants, &[]));
    let start = |page: &mut Page| {
        page.press("ask");
        let (socket, line) = request(&server);
        assert_eq!(line, "GET /start HTTP/1.1");
        socket
    };
    answer(&mut start(&mut page), "first").unwrap();
    page.until("told", "1 first");

    let head = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n";
    for (id, prefix) in [(2, ""), (3, head), (4, &format!("{head}x"))] {
        let mut socket = start(&mut page);
        socket.write_all(prefix.as_bytes()).unwrap();
        ends(&mut socket);
        page.until("told", &format!("{id} Timeout"));
    }

    let mut socket = start(&mut page);
    // Spend most of the second on the first hop. A fresh second on the next would fail.
    socket
        .set_read_timeout(Some(Duration::from_millis(600)))
        .unwrap();
    let wait = socket.read(&mut [0]).unwrap_err();
    assert!(matches!(
        wait.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    write!(
        socket,
        "HTTP/1.1 302 Found\r\nLocation: http://{address}/next\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let (mut next, line) = request(&server);
    assert_eq!(line, "GET /next HTTP/1.1");
    next.set_read_timeout(Some(Duration::from_millis(800)))
        .unwrap();
    ends(&mut next);
    page.until("told", "5 Timeout");

    answer(&mut start(&mut page), "again").unwrap();
    page.until("told", "6 again");
    // The reset must close this request before its 30-second deadline.
    let mut cancelled = start(&mut page);
    page.press("reset");
    ends(&mut cancelled);
    assert_eq!(page.host.text("why").unwrap(), RETIRED);
}

#[test]
fn two_calls_share_one_request() {
    let (mut page, server) = refreshing();
    page.press("open");
    page.press("ask");
    let (mut stream, line) = request(&server);
    assert_eq!(line, "POST /refresh HTTP/1.1");
    // The client answers other calls while it waits.
    page.asks("again", "sent 0");
    answer(&mut stream, "token").unwrap();
    page.until("line", "token for 1");
    assert!(server.accept().is_err(), "a second request");
}

#[test]
fn a_reset_drops_the_answer_that_already_waits() {
    let (mut page, server) = refreshing();
    page.press("ask");
    let (mut stream, _) = request(&server);
    answer(&mut stream, "late").unwrap();
    page.woken.recv_timeout(WAIT).unwrap();
    page.press("reset");
    assert_eq!(page.host.text("told").unwrap(), "none");
    assert_eq!(page.host.text("why").unwrap(), RETIRED);
}

#[test]
fn a_reset_and_the_end_of_the_window_cancel_the_request() {
    let (mut page, server) = refreshing();
    page.press("ask");
    let (mut old, _) = request(&server);
    page.press("reset");
    assert_eq!(page.host.text("why").unwrap(), RETIRED);
    ends(&mut old);
    let _ = answer(&mut old, "late");
    page.press("ask");
    let (mut new, _) = request(&server);
    answer(&mut new, "new").unwrap();
    page.until("told", "new for 1");
    page.press("reset");
    page.press("ask");
    let (mut last, _) = request(&server);
    drop(page);
    ends(&mut last);
}

/// Shows the text so far of an answer that `exact:fetch` reads in parts.
const PARTS: &str = r#"
it.live = () => {
  const reader = fetch("http://ADDRESS/chat").then(reply => reply.body.getReader());
  let text = "";
  return {
    async next() {
      const part = await (await reader).read();
      if (part.done) return { done: true };
      text += new TextDecoder().decode(part.value);
      return { value: text };
    },
    async return() { await (await reader).cancel(); return { done: true }; },
  };
};"#;

#[test]
fn a_reply_shows_as_it_arrives_until_nobody_reads_it() {
    let (server, address) = listen();
    let grants = [format!("net.fetch http://{address}")];
    let (imports, fetch) = include_str!("../../../../js/ts-build/src/exact-fetch.mjs")
        .split_once("export ")
        .unwrap();
    let script = format!("{imports}---{fetch}{}", PARTS.replace("ADDRESS", &address));
    let mut page = Page::open(module(&script, &grants, &[]));
    // The server says that ten bytes come, and sends five.
    let part = |page: &mut Page| {
        page.press("open");
        let (mut stream, _) = request(&server);
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n";
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(b"first").unwrap();
        page.until("line", "first");
        stream
    };
    let mut whole = part(&mut page);
    whole.write_all(b" last").unwrap();
    page.until("line", "first last");
    page.press("hide");
    let mut left = part(&mut page);
    page.press("hide");
    ends(&mut left);
    let mut reset = part(&mut page);
    page.press("reset");
    ends(&mut reset);
    let mut closed = part(&mut page);
    drop(page);
    ends(&mut closed);
}

pub(crate) const TALK: &str = r#"let socket, heard = "";
const hear = text => { heard += text + "|"; };
it.reply = () => {
  socket = new Socket("ws://ADDRESS/feed", ["v2", "v1"]);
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
it.more = () => { socket.close(3001, "bye"); return "closing"; };"#;

/// A page whose socket opens `url`, where each lookup of its name takes the next of `answers`.
/// `PRIVATE` stands for an address of a private network.
fn dialing(url: &str, grants: &[&str], answers: &[&[&str]], development: bool) -> Page {
    let private = std::net::Ipv4Addr::new(10, 0, 0, 1).to_string();
    let real = |text: &str| text.replace("PRIVATE", &private);
    let url = &real(url);
    let mut grants: Vec<_> = grants
        .iter()
        .map(|g| format!("net.websocket {g}"))
        .collect();
    grants.push(format!("net.websocket {url}"));
    let answers = answers
        .iter()
        .map(|ips| ips.iter().map(|ip| real(ip).parse().unwrap()).collect());
    let answers = Mutex::new(answers.collect::<std::collections::VecDeque<_>>());
    let resolve = move |_: &str| {
        Ok(answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("one more lookup"))
    };
    let network = Network {
        development,
        resolve: Box::new(resolve),
    };
    let script = TALK.replace("ws://ADDRESS", url);
    let mut page = Page::on(network, module(&script, &grants, &[]), None);
    page.press("open");
    page.press("ask");
    page
}

fn talking() -> (Page, TcpListener) {
    let (server, address) = listen();
    let grants = [format!("net.websocket ws://{address}")];
    let script = TALK.replace("ADDRESS", &address);
    (Page::open(module(&script, &grants, &[])), server)
}

#[test]
fn a_socket_does_not_follow_its_name_to_a_private_address() {
    let outside = "error `feed.test` leads to an address outside `grants`|close 1006 |";
    let local = "error the address is on the local network. Add `net.websocket local-network` to `grants`|close 1006 |";
    for (answer, why) in [
        (&["169.254.169.254"][..], outside),
        (&["127.0.0.1"], outside),
        (&["PRIVATE"], local),
        (&["1.1.1.1", "PRIVATE"], local),
    ] {
        dialing("wss://feed.test", &[], &[answer], true).until("line", why);
    }
    let every = ["local-network development"];
    let mut page = dialing("wss://feed.test", &every, &[&["169.254.169.254"]], true);
    page.until("line", outside);
}

#[test]
fn a_socket_without_tls_stays_on_this_device_in_development() {
    let tls = "error A WebSocket needs wss:// or numeric loopback ws://|close 1006 |";
    for url in ["ws://feed.test", "ws://PRIVATE"] {
        dialing(url, &["local-network"], &[], true).until("line", tls);
    }
    let (server, address) = listen();
    let built = "error Use wss:// for a WebSocket. Only `exact dev linux` opens ws://|close 1006 |";
    dialing(&format!("ws://{address}"), &[], &[], false).until("line", built);
    server.set_nonblocking(true).unwrap();
    assert!(server.accept().is_err(), "a connection of a built app");
}

#[test]
fn each_connection_checks_its_address_again_and_none_follows_a_redirect() {
    let (server, address) = listen();
    let port = address.rsplit_once(':').unwrap().1;
    let url = format!("wss://feed.test:{port}");
    let granted = format!("wss://127.0.0.1:{port}");
    let answers = [&["127.0.0.1"][..], &["PRIVATE"]];
    let mut page = dialing(&url, &[&granted], &answers, true);
    // It dials what the lookup answered. A server that leaves bytes unread would reset the connection.
    let mut stream = connection(&server);
    let mut head = [0; 5];
    stream.read_exact(&mut head).unwrap();
    let length = u16::from_be_bytes([head[3], head[4]]);
    stream.read_exact(&mut vec![0; length.into()]).unwrap();
    drop(stream);
    let ended = "error WebSocket closed: 1006|close 1006 |";
    page.until("line", ended);
    page.press("ask");
    page.until("line", &format!("{ended}error the address is on the local network. Add `net.websocket local-network` to `grants`|close 1006 |"));

    let (mut page, server) = talking();
    let (other, elsewhere) = listen();
    page.press("open");
    page.press("ask");
    let (mut stream, _) = request(&server);
    let moved = format!("HTTP/1.1 302 Found\r\nLocation: ws://{elsewhere}/\r\n\r\n");
    stream.write_all(moved.as_bytes()).unwrap();
    page.until(
        "line",
        "error The server answered `HTTP/1.1 302 Found` in place of a WebSocket|close 1006 |",
    );
    other.set_nonblocking(true).unwrap();
    assert!(other.accept().is_err(), "the redirect was followed");
}

pub(crate) const TOOK_V1: &str = "Sec-WebSocket-Protocol: v1\r\n";

#[test]
fn a_socket_talks_until_its_closing_handshake() {
    let (mut page, server) = talking();
    page.press("open");
    page.press("ask");
    let mut peer = accept(&server);
    assert_eq!(peer.asked("Sec-WebSocket-Protocol"), Some("v2, v1"));
    peer.accept(TOOK_V1);
    page.until("line", "open v1|");
    // Longer than a declared source takes.
    let long = "x".repeat(1 << 20);
    peer.send(0x82, &[7; 3]);
    assert_eq!(peer.receive(), (2, vec![7; 3]));
    peer.send(0x81, long.as_bytes());
    assert_eq!(peer.receive(), (1, long.clone().into()));
    page.until("line", &format!("open v1|3 bytes|{long}|"));
    page.press("again");
    assert_eq!(peer.receive(), (8, b"\x0b\xb9bye".into()));
    peer.send(0x88, b"\x0b\xb9so long");
    page.until(
        "line",
        &format!("open v1|3 bytes|{long}|close 3001 so long|"),
    );
}

#[test]
fn a_reset_and_the_end_of_the_window_close_the_socket() {
    let (mut page, server) = talking();
    page.asks("ask", "asked");
    let mut old = accept(&server);
    old.accept(TOOK_V1);
    old.send(0x81, b"first");
    assert_eq!(old.receive(), (1, b"first".into()));
    page.press("reset");
    assert_eq!(old.receive(), (8, b"\x03\xe8".into()));
    let _ = old.stream.write_all(b"\x81\x04late");
    old.ends();
    page.press("ask");
    page.press("open");
    let mut new = accept(&server);
    new.accept(TOOK_V1);
    // Nothing of the old connection.
    page.until("line", "open v1|");
    drop(page);
    // The program can exit now, so the close frame has left.
    new.stream.set_nonblocking(true).unwrap();
    assert_eq!(new.receive(), (8, b"\x03\xe8".into()));
    new.stream.set_nonblocking(false).unwrap();
    new.ends();
}

#[test]
fn a_connection_that_breaks_is_an_error_and_a_close() {
    let (mut page, server) = talking();
    page.press("open");
    page.press("ask");
    let mut peer = accept(&server);
    peer.accept("");
    page.until(
        "line",
        "error The server did not accept the WebSocket subprotocol|close 1006 |",
    );
    page.press("ask");
    let mut peer = accept(&server);
    peer.accept(TOOK_V1);
    page.until(
        "line",
        "error The server did not accept the WebSocket subprotocol|close 1006 |open v1|",
    );
    // The length alone refuses it.
    let length = ((1_u64 << 20) + 1).to_be_bytes();
    peer.stream
        .write_all(&[&[0x82, 127], &length[..]].concat())
        .unwrap();
    assert_eq!(peer.receive(), (8, 1009_u16.to_be_bytes().into()));
}

#[test]
fn a_kept_token_serves_the_next_window_until_it_is_removed() {
    let script = r#"import { read, write, remove } from "exact:secrets";---
it.reply = async () => { await write("session.refresh", "token-1"); return "kept"; };
it.more = async () => {
  const token = await read("session.refresh");
  if (token) await remove("session.refresh");
  return token ? `had ${token.length}` : "had none";
};"#;
    let store: Arc<dyn SecretStore> = Arc::new(Kept::new(|| Ok(OAuthMemoryStore::new())));
    let module = module(script, &[], &["session.refresh"]);
    let window = || Page::keeping(module.clone(), Some(store.clone()));
    window().asks("ask", "kept");
    let mut second = window();
    second.asks("again", "had 7");
    second.asks("again", "had none");
}

/// Takes each write and cannot say that it lasts.
struct Unsure(OAuthMemoryStore);
struct UnsureLease<L>(L);

impl TypedBackend for Unsure {
    fn read_typed(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.0.read_typed(name)
    }
    fn write_typed(&self, name: &str, value: Option<&str>) -> Result<(), SecretError> {
        self.0.write_typed(name, value)
    }
}

impl LeasedBackend for Unsure {
    fn lease(&self) -> Result<impl CredentialLease + '_, SecretError> {
        self.0.lease().map(UnsureLease)
    }
    fn try_lease(&self) -> Result<impl CredentialLease + '_, SecretError> {
        self.0.try_lease().map(UnsureLease)
    }
    fn try_flight(&self, name: &str) -> Result<Flight, SecretError> {
        self.0.try_flight(name)
    }
}

impl<L: CredentialLease> CredentialLease for UnsureLease<L> {
    fn read_credential(&self, name: &str) -> Result<Option<String>, SecretError> {
        self.0.read_credential(name)
    }
    fn write_credential(&self, name: &str, value: Option<&str>) -> Result<(), SecretError> {
        self.0.write_credential(name, value)
    }
    fn write_credential_if(
        &self,
        name: &str,
        value: Option<&str>,
        permit: &mut dyn FnMut() -> bool,
    ) -> Result<bool, SecretError> {
        self.0.write_credential_if(name, value, permit)
    }
    fn confirm_durability(&self) -> Result<(), SecretError> {
        Err(SecretError::DurabilityUnknown("no answer".into()))
    }
}

#[test]
fn a_secret_that_may_not_last_or_has_no_keyring_is_an_error() {
    let script = r#"import { write } from "exact:secrets";---
it.reply = async () => {
  try { await write("session.refresh", "token-1"); return "kept"; } catch (e) { return e.code; }
};"#;
    let module = module(script, &[], &["session.refresh"]);
    let unsure = Kept::new(|| Ok(Unsure(OAuthMemoryStore::new())));
    let none = Kept::<OAuthMemoryStore>::new(|| Err(SecretError::Unavailable("none".into())));
    let stores: [Arc<dyn SecretStore>; 2] = [Arc::new(unsure), Arc::new(none)];
    for store in stores {
        Page::keeping(module.clone(), Some(store)).asks("ask", "SecretUnavailable");
    }
}
