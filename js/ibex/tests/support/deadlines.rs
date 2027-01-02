use serde_json::{json, Value};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Server {
    listener: TcpListener,
    pub origin: String,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            listener,
        }
    }

    fn next(&self, seconds: u64) -> (String, TcpStream) {
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut socket = loop {
            match self.listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("waiting for request: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            socket.read_exact(&mut b).unwrap();
            bytes.push(b[0]);
            assert!(bytes.len() < 16384);
        }
        let request = String::from_utf8(bytes).unwrap();
        let path = request.split_whitespace().nth(1).unwrap();
        eprintln!("received {path}");
        (path.to_owned(), socket)
    }

    fn accept(&self, path: &str) -> TcpStream {
        let (got, socket) = self.next(10);
        assert_eq!(got, path);
        socket
    }

    fn pair(&self, a: &str, b: &str) -> [TcpStream; 2] {
        let (path, socket) = self.next(10);
        let pair = if path == a {
            [socket, self.accept(b)]
        } else {
            assert_eq!(path, b);
            [self.accept(a), socket]
        };
        // A second request started after the first expired would also give two timeouts.
        for socket in &pair {
            socket.set_nonblocking(true).unwrap();
            let state = socket.peek(&mut [0]);
            socket.set_nonblocking(false).unwrap();
            assert!(
                matches!(&state, Err(e) if e.kind() == ErrorKind::WouldBlock),
                "{a} and {b} must both be pending: {state:?}"
            );
        }
        pair
    }

    fn answer(mut socket: TcpStream, body: &str) {
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    fn aborted(socket: &mut TcpStream) {
        match socket.read(&mut [0]) {
            Ok(0) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                ) => {}
            result => panic!("client did not close the socket: {result:?}"),
        }
    }
}

pub const ACTIONS: &str = r#"  mutation result as shape string
  action check:
    send result = probe("start")
  action verify:
    send result = probe("verify")
  action retire:
    nav = reset(nav, path("home"))
"#;

pub const VIEW: &str = r#"      button "Probe" press=check testId="probe"
      text (result ?? "Waiting") testId="status"
      button "Retire" press=retire testId="retire"
      button "Verify" press=verify testId="verify"
"#;

pub fn install(dir: &Path) -> Server {
    let server = Server::new();
    let path = dir.join("app.json");
    let mut manifest: Value = if path.exists() {
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap()
    } else {
        let app = format!(
            r#"routes nav:
  home "/"
component App:
{ACTIONS}  view:
    column gap=8:
{VIEW}"#
        );
        fs::write(dir.join("app.contract"), app).unwrap();
        json!({"app":{"id":"dev.exact.deadlines","name":"Deadlines"}})
    };
    manifest["dataActor"] = json!({"scope":"session-reset","sources":["probe"]});
    fs::write(path, manifest.to_string()).unwrap();
    fs::write(
        dir.join("app.ts"),
        r#"import { fetch } from "exact:http"
export const grants = "net.fetch ORIGIN"
async function get(path: string, exactTimeout = 5000): Promise<string> {
  try {
    const reply = await fetch("ORIGIN/" + path, { exactTimeout })
    return new TextDecoder().decode(reply.body)
  } catch (e) {
    return (e as {kind: string}).kind
  }
}
export async function probe(step: string): Promise<string> {
  if (step === "verify") return await get("verify", 10000)
  if (await get("first") !== "first") return "First failed"
  for (const path of ["silent", "headers", "body", "redirect"]) {
    const result = await get(path)
    if (result !== "Timeout") return path + " " + result
  }
  const left = get("left")
  const right = get("right")
  if (await left !== "Timeout" || await right !== "Timeout") return "Pair failed"
  if (await get("again") !== "again") return "Recovery failed"
  get("cancel", 30000)
  return await get("ready")
}
"#
        .replace("ORIGIN", &server.origin),
    )
    .unwrap();
    server
}

pub fn serve(server: Server) {
    let (path, first) = server.next(120);
    assert_eq!(path, "/first");
    Server::answer(first, "first");
    let head = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n";
    for (path, prefix) in [
        ("/silent", ""),
        ("/headers", head),
        ("/body", &format!("{head}x")),
    ] {
        let mut socket = server.accept(path);
        socket.write_all(prefix.as_bytes()).unwrap();
        Server::aborted(&mut socket);
    }
    // Spend three seconds of the five before the redirect. A fresh five seconds would fail.
    let mut redirect = server.accept("/redirect");
    std::thread::sleep(Duration::from_secs(3));
    write!(
        redirect,
        "HTTP/1.1 302 Found\r\nLocation: {}/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        server.origin
    )
    .unwrap();
    let mut next = server.accept("/next");
    next.write_all(format!("{head}x").as_bytes()).unwrap();
    next.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    Server::aborted(&mut next);
    let [mut left, mut right] = server.pair("/left", "/right");
    Server::aborted(&mut left);
    Server::aborted(&mut right);
    Server::answer(server.accept("/again"), "again");
    // The driver waits for this reply before it resets navigation.
    let [mut cancel, ready] = server.pair("/cancel", "/ready");
    Server::answer(ready, "Ready to retire");
    cancel
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    Server::aborted(&mut cancel);
    Server::answer(server.accept("/verify"), "Retired");
}
