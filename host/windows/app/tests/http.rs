//! `exact:http` in app.ts, through the packaged page, to a server of the test (LLP 1209.001 D1).
//! Linux and Windows share the sender and the worker that waits for it.
#![cfg(feature = "script")]
#[path = "http/download.rs"]
mod download;
mod support;
#[path = "http/upload.rs"]
mod upload;
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_windows_api::{describe, App};
use exact_windows_app::Standard;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::mpsc,
    time::Duration,
};
use support::*;

const PAGE: &str = r#"component App:
  state n = 0
  mutation answer as shape string
  resource looked = ask("looked") as shape string else empty()
  action more:
    n = n + 1
  action go(kind: string):
    send answer = ask(kind)
  view:
    column align-items="start":
      button "More" press=more testId="more"
      button "Echo" press=go("echo") testId="echo"
      button "Move" press=go("move") testId="move"
      button "Other" press=go("other") testId="other"
      button "Drop" press=go("drop") testId="drop"
      button "Hold" press=go("hold") testId="hold"
      text `n is ${n}`
      text looked
      text match answer { case some(t) => t, case none => "no answer" }
"#;

const MODULE: &str = r#"import { fetch } from "exact:http";
function ask(kind) {
    const url = (kind === "other" ? "OTHER/" : "ORIGIN/") + kind;
    try {
        if (kind === "move") return "moved to " + fetch(url);
        if (kind !== "echo") return kind + " got " + fetch(url, "POST", "x");
        const body = Uint8Array.from({ length: 256 }, (_, i) => i);
        const r = fetch(url, { method: "PUT", headers: { "x-trace": "a b" }, body });
        const back = new Uint8Array(r.body);
        const same = back.length === 256 && back.every((b, i) => b === 255 - i);
        return ["echo", r.status, r.headers["x-echo"], same].join(" ");
    } catch (e) { return kind + " failed: " + (e.reason || e.message); }
}
export { ask };"#;

fn module(source: &str, origin: &str, other: &str) -> Vec<u8> {
    let source = source.replace("ORIGIN", origin).replace("OTHER", other);
    granted(
        &source,
        &[
            format!("net.fetch {origin}"),
            "fs.read app:/data".into(),
            "fs.write app:/data".into(),
        ],
    )
}

fn granted(source: &str, grants: &[String]) -> Vec<u8> {
    let range = source.rfind("export {").unwrap()..source.len();
    let names = [("ask".to_owned(), "ask".to_owned())];
    let input = BundleInput::admit(source, range.clone(), &names).unwrap();
    let compiled = compile_bundle("app.bundle.mjs", &input.with_http(), Some(range)).unwrap();
    compiled.with_fetch_grants(grants).bytes
}

/// One request that a server read to its end, with the connection that waits for the reply.
struct Asked {
    line: String,
    fields: Vec<String>,
    body: Vec<u8>,
    socket: TcpStream,
}

impl Asked {
    fn read(socket: TcpStream) -> Self {
        let mut reader = BufReader::new(socket);
        let mut lines = std::iter::from_fn(|| {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            Some(line.trim_end().to_ascii_lowercase()).filter(|line| !line.is_empty())
        });
        let line = lines.next().unwrap();
        let fields: Vec<String> = lines.collect();
        let length = fields
            .iter()
            .find_map(|f| f.strip_prefix("content-length: "));
        let mut body = vec![0; length.map_or(0, |n| n.parse().unwrap())];
        reader.read_exact(&mut body).unwrap();
        let socket = reader.into_inner();
        Self {
            line,
            fields,
            body,
            socket,
        }
    }

    fn reply(mut self, head: &str, body: &[u8]) {
        let head = format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\n\r\n", body.len());
        self.socket.write_all(head.as_bytes()).unwrap();
        self.socket.write_all(body).unwrap();
    }

    /// Whether the other side closes the connection without another byte.
    fn closed(mut self) -> bool {
        let limit = Some(Duration::from_secs(20));
        self.socket.set_read_timeout(limit).unwrap();
        // A socket that a shutdown cut off can read as reset.
        let end = self.socket.read(&mut [0]);
        end.map_or_else(
            |e| e.kind() == std::io::ErrorKind::ConnectionReset,
            |n| n == 0,
        )
    }
}

/// Each connection in order, for as long as the test runs.
fn server() -> (String, mpsc::Receiver<Asked>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (send, asked) = mpsc::channel();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            if send.send(Asked::read(socket.unwrap())).is_err() {
                return;
            }
        }
    });
    (origin, asked)
}

struct Test {
    page: Page,
    asked: mpsc::Receiver<Asked>,
    other: mpsc::Receiver<Asked>,
    elsewhere: String,
}

fn open() -> Test {
    open_with(PAGE, MODULE, |_| ())
}

fn open_with(page: &str, source: &str, prepare: impl FnOnce(&mut Standard)) -> Test {
    let (origin, asked) = server();
    let (elsewhere, other) = server();
    let plan = contract::compile(page).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let app = App {
        script: true,
        module: module(source, &origin, &elsewhere),
        ..describe(&root, false).unwrap()
    };
    let page = Page::open(|wake| begin(Path::new("."), app, plan, prepare, wake));
    Test {
        page,
        asked,
        other,
        elsewhere,
    }
}

impl Test {
    fn press(&mut self, name: &str) {
        click(&mut self.page.display, name);
    }

    fn next(&self) -> Asked {
        self.asked.recv_timeout(Duration::from_secs(20)).unwrap()
    }
}

#[test]
fn seeded_a_sent_function_puts_bytes_and_reads_the_status_and_headers() {
    let mut test = open();
    // Reading a resource sends nothing, though the same function answers both.
    test.page.says("looked failed: ");
    test.press("echo");
    let asked = test.next();
    assert_eq!(asked.line, "put /echo http/1.1");
    assert!(
        asked.fields.contains(&"x-trace: a b".into()),
        "{:?}",
        asked.fields
    );
    let body: Vec<u8> = (0..=255).collect();
    assert_eq!(asked.body, body);
    // The page answers a person while its function waits.
    test.press("more");
    test.page.says("n is 1");
    let back: Vec<u8> = body.into_iter().rev().collect();
    asked.reply("201 Created\r\nX-Echo: one\r\nx-echo: two", &back);
    test.page.says("echo 201 one, two true");
    assert!(test.asked.try_recv().is_err());
}

#[test]
fn seeded_another_origin_gets_no_request_not_even_by_a_redirect() {
    let mut test = open();
    test.press("other");
    test.page.says("other failed: ");
    test.press("move");
    test.next().reply("302 Found\r\nLocation: /here", b"");
    let asked = test.next();
    assert_eq!(asked.line, "get /here http/1.1");
    asked.reply("200 OK", b"here");
    test.page.says("moved to here");
    test.press("move");
    let to = format!("302 Found\r\nLocation: {}/stolen", test.elsewhere);
    test.next().reply(&to, b"");
    test.page.says("move failed: ");
    assert!(test.asked.try_recv().is_err());
    assert!(test.other.try_recv().is_err());
}

#[test]
fn seeded_a_lost_reply_is_an_error_and_no_second_request() {
    let mut test = open();
    for _ in 0..2 {
        test.press("drop");
        let asked = test.next();
        assert_eq!(
            (asked.line.as_str(), &asked.body[..]),
            ("post /drop http/1.1", &b"x"[..])
        );
        drop(asked);
        test.page.says("drop failed: ");
        assert!(test.asked.try_recv().is_err());
    }
}

#[test]
fn seeded_a_window_or_an_action_that_waits_no_more_ends_the_request() {
    let mut test = open();
    test.press("hold");
    let held = test.next();
    // The newer call takes the mutation, so nothing waits for the first one.
    test.press("echo");
    show(&mut test.page.display);
    assert!(held.closed());
    test.next().reply("200 OK", b"");
    test.page.says("echo 200  false");

    test.press("hold");
    let held = test.next();
    drop(test.page);
    assert!(held.closed());
}

#[cfg(feature = "pull-refresh")]
#[test]
fn a_pull_asks_once_while_its_request_waits() {
    use exact_windows::{Held, Input, Puller};
    let page = r#"component App:
  mutation entries as shape string
  action reload:
    send entries = ask("entries")
  view:
    scroll height=200 width=200 refresh=reload refreshing=pending(entries) testId="feed":
      text (entries ?? "Nothing yet")
"#;
    let mut test = open_with(page, MODULE, |_| ());
    let pull = |test: &mut Test| {
        let [x, y, w, h] = bounds(&test.page.display, "feed");
        for (by, puller) in [(-160., Puller::Finger), (0., Puller::Lifted)] {
            send(
                &mut test.page.display,
                Input::Pull(x + w / 2, y + h / 2, by, puller),
            );
        }
    };
    pull(&mut test);
    let first = test.next();
    pull(&mut test);
    send(
        &mut test.page.display,
        Input::Stroke("F5", Held::default(), false),
    );
    first.reply("200 OK", b"one");
    test.page.says("entries got one");
    assert!(test.asked.try_recv().is_err());
    pull(&mut test);
    test.next().reply("200 OK", b"two");
    test.page.says("entries got two");
    assert!(test.asked.try_recv().is_err());
}
