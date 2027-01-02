//! `exactTimeout` beside a device-local collection (LLP 1209.001 D1). An answer becomes a row, so a
//! late one would show in the list and in the next launch.
use super::*;
use crate::data_actor::tests::{answer, ends, received};
use std::io::{ErrorKind, Write};
use std::net::{TcpListener, TcpStream};

/// `reply` gives its request two seconds, and `more` gives it thirty.
const SCRIPT: &str = r#"import { fetch } from "exact:http";---
const get = async (path, exactTimeout) => {
  let reply;
  try { reply = await fetch("http://ADDRESS/" + path, { exactTimeout }); }
  catch (e) { throw new Error(path + " " + e.kind); }
  return path + " " + new TextDecoder().decode(reply.body);
};
it.reply = () => get("short", 2000); it.more = () => get("long", 30000);"#;

const SHORT: &str = "GET /short HTTP/1.1";
const LONG: &str = "GET /long HTTP/1.1";

const APP: &str = r#"routes nav:
  home "/"
type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component App:
  state draft = ""
  mutation short as shape string then keepShort
  mutation long as shape string then keepLong
  action edit(v: string):
    draft = v
  action add:
    write added = notes.add(Note(title=draft))
  action ask:
    send short = reply()
  action both:
    send short = reply()
    send long = more()
  action keepShort:
    write kept = notes.add(Note(title=short ?? "nothing"))
  action keepLong:
    write keptLong = notes.add(Note(title=long ?? "nothing"))
  action leave:
    write left = notes.add(Note(title=draft))
    nav = reset(nav, path("home"))
  view:
    column:
      input value=draft input=edit aria-label="Title"
      button "Add" press=add
      button "Ask" press=ask
      button "Both" press=both
      button "Leave" press=leave
      text (match failure(short) { case some(e) => e.message, case none => "no failure" })
      list virtualized=true height=400 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title testId="note"
"#;

const PROMISED: &str = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n";

struct Window<'a> {
    input: &'a Sender<Action>,
    pages: &'a mut Pages,
    server: &'a TcpListener,
    edits: u64,
}

fn rows(frame: &Frame) -> Vec<&str> {
    let notes = |c: &&worker::Control| c.meta.test_id.as_deref() == Some("note");
    let mut rows: Vec<_> = (frame.controls.iter().filter(notes))
        .map(|c| c.name.as_str())
        .collect();
    rows.sort_unstable();
    rows
}

impl Window<'_> {
    fn until(&mut self, ready: impl Fn(&Frame) -> bool) -> Frame {
        let frame = wait_for(self.input, self.pages, ready);
        self.send(Action::Presented(frame.receipt.id));
        frame
    }

    fn send(&self, action: Action) {
        self.input.send(action).unwrap();
    }

    fn press(&mut self, frame: &Frame, name: &str) {
        self.send(Action::Press(target(frame, name).unwrap()));
    }

    /// Press a button that saves the title `title`.
    fn save(&mut self, frame: &Frame, button: &str, title: &str) {
        self.edits += 1;
        let field = target(frame, "Title").unwrap();
        self.send(Action::Edit(field, self.edits, title.into()));
        self.press(frame, button);
    }

    /// The next request. The window acts on a press once its newest frame shows.
    fn request(&mut self) -> (TcpStream, String) {
        let end = Instant::now() + Duration::from_secs(20);
        self.server.set_nonblocking(true).unwrap();
        loop {
            match self.server.accept() {
                Ok((socket, _)) => return received(socket),
                Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock),
            }
            assert!(Instant::now() < end, "the app sent no request");
            while let Ok(Some(frame)) = self.pages.try_next() {
                self.send(Action::Presented(frame.unwrap().receipt.id));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn start(&mut self, frame: &Frame, button: &str, line: &str) -> TcpStream {
        self.press(frame, button);
        let (socket, got) = self.request();
        assert_eq!(got, line);
        socket
    }

    /// Save a row while `socket` waits, and see the limit end the request without one.
    fn expires(&mut self, frame: &Frame, mut socket: TcpStream) -> Frame {
        self.save(frame, "Add", "before");
        let over = self.until(|f| timed_out(f) && rows(f) == ["before"]);
        ends(&mut socket);
        // The server answers all the same.
        let _ = answer(&mut socket, "late");
        self.save(&over, "Add", "later");
        self.until(|f| rows(f) == ["before", "later"])
    }
}

fn timed_out(frame: &Frame) -> bool {
    let mut controls = frame.controls.iter();
    controls.any(|c| c.name.contains("Error: short Timeout"))
}

/// Run `check` in a window. The next launch of the app has the rows `kept` and no others.
fn lasts(kept: &[&str], check: impl FnOnce(&mut Window, Frame)) {
    let (server, address) = listen();
    let grants = [format!("net.fetch http://{address}")];
    let module = module(&SCRIPT.replace("ADDRESS", &address), &grants, &[]);
    let root = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).unwrap();
    write("app.contract", APP);
    write("app.ts", "export {};");
    write(
        "app.json",
        r#"{"app":{"id":"org.example.limits","name":"Limits"},"dataActor":{"scope":"session-reset","sources":["reply","more"]}}"#,
    );
    let (input, mut pages, handle) = open(root.path(), &module);
    let mut window = Window {
        input: &input,
        pages: &mut pages,
        server: &server,
        edits: 0,
    };
    let first = window.until(|f| target(f, "Ask").is_some() && target(f, "Title").is_some());
    check(&mut window, first);
    input.send(Action::End).unwrap();
    handle.join().unwrap().unwrap();

    let (input, mut pages, handle) = open(root.path(), &module);
    wait_for(&input, &mut pages, |f| rows(f) == kept);
    input.send(Action::End).unwrap();
    handle.join().unwrap().unwrap();
}

/// The server sends `part` of an answer and then nothing.
fn stalls(part: &str) {
    lasts(&["before", "later"], |window, first| {
        let mut socket = window.start(&first, "Ask", SHORT);
        socket.write_all(part.as_bytes()).unwrap();
        window.expires(&first, socket);
    });
}

#[test]
fn a_silent_server_adds_no_row() {
    stalls("");
}

#[test]
fn headers_without_a_body_add_no_row() {
    stalls(PROMISED);
}

#[test]
fn half_a_body_adds_no_row() {
    stalls(&format!("{PROMISED}la"));
}

#[test]
fn a_redirect_gets_no_new_limit() {
    lasts(&["before", "later"], |window, first| {
        let mut socket = window.start(&first, "Ask", SHORT);
        // Use more than half of the limit. A fresh one would outlast the next read.
        std::thread::sleep(Duration::from_millis(1200));
        socket
            .write_all(
                b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        let (next, line) = window.request();
        assert_eq!(line, "GET /next HTTP/1.1");
        next.set_read_timeout(Some(Duration::from_millis(1600)))
            .unwrap();
        window.expires(&first, next);
    });
}

#[test]
fn the_same_client_saves_the_next_answer() {
    lasts(&["before", "later", "short again"], |window, first| {
        let socket = window.start(&first, "Ask", SHORT);
        let over = window.expires(&first, socket);
        answer(&mut window.start(&over, "Ask", SHORT), "again").unwrap();
        window.until(|f| rows(f) == ["before", "later", "short again"]);
    });
}

#[test]
fn of_two_requests_only_the_one_within_its_limit_adds_a_row() {
    lasts(&["before", "later", "long answer"], |window, first| {
        window.press(&first, "Both");
        let (one, line) = window.request();
        let (two, other) = window.request();
        let (short, mut long) = match (line.as_str(), other.as_str()) {
            (SHORT, LONG) => (one, two),
            (LONG, SHORT) => (two, one),
            lines => panic!("{lines:?}"),
        };
        window.expires(&first, short);
        answer(&mut long, "answer").unwrap();
        window.until(|f| rows(f) == ["before", "later", "long answer"]);
    });
}

#[test]
fn a_reset_before_the_limit_leaves_only_what_was_saved() {
    lasts(&["before", "later", "left"], |window, first| {
        window.press(&first, "Both");
        let mut sockets = [window.request().0, window.request().0];
        window.save(&first, "Add", "before");
        let saved = window.until(|f| rows(f).contains(&"before"));
        window.save(&saved, "Leave", "left");
        let fresh =
            window.until(|f| rows(f) == ["before", "left"] && target(f, "[js:retired]").is_some());
        // Only the reset can end the request with thirty seconds.
        for socket in &mut sockets {
            ends(socket);
            let _ = answer(socket, "late");
        }
        window.save(&fresh, "Add", "later");
        window.until(|f| rows(f) == ["before", "later", "left"]);
    });
}
