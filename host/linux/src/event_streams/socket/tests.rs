use super::super::tests::{Page, WAIT};
use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

/// A connection as the server has it.
pub(crate) struct Peer<S> {
    pub stream: S,
    head: Vec<String>,
}

impl<S: Read + Write> Peer<S> {
    fn new(mut stream: S) -> Self {
        // One byte at a time, because the frames that follow belong to `receive`.
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let head = head.lines().map(str::to_owned).collect();
        Self { stream, head }
    }

    pub fn asked(&self, name: &str) -> Option<&str> {
        let mut fields = self.head.iter().filter_map(|line| line.split_once(": "));
        fields.find_map(|(n, value)| (n == name).then_some(value))
    }

    pub fn accept(&mut self, extra: &str) {
        let proof = proof(self.asked("Sec-WebSocket-Key").unwrap());
        self.answer(&proof, extra);
    }

    fn answer(&mut self, proof: &str, extra: &str) {
        let head = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Accept: {proof}\r\n{extra}\r\n");
        self.stream.write_all(head.as_bytes()).unwrap();
    }

    /// Send a frame whose first byte is `first`, without a mask.
    pub fn send(&mut self, first: u8, body: &[u8]) {
        self.stream.write_all(&plain(first, body)).unwrap();
    }

    pub fn receive(&mut self) -> (u8, Vec<u8>) {
        let mut head = [0; 2];
        self.stream.read_exact(&mut head).unwrap();
        assert!(
            head[0] & 0x80 != 0 && head[1] & 0x80 != 0,
            "whole and masked"
        );
        let mut number = |length: usize| {
            let mut bytes = [0; 8];
            self.stream.read_exact(&mut bytes[8 - length..]).unwrap();
            u64::from_be_bytes(bytes) as usize
        };
        let length = match head[1] & 0x7f {
            126 => number(2),
            127 => number(8),
            length => length.into(),
        };
        let mut mask = [0; 4];
        self.stream.read_exact(&mut mask).unwrap();
        let mut body = vec![0; length];
        self.stream.read_exact(&mut body).unwrap();
        for (at, byte) in body.iter_mut().enumerate() {
            *byte ^= mask[at % 4];
        }
        (head[0] & 0x0f, body)
    }

    pub fn ends(&mut self) {
        // A socket that a shutdown cut off can read as reset.
        let end = self.stream.read(&mut [0]);
        let cut = [ErrorKind::ConnectionReset, ErrorKind::UnexpectedEof];
        assert!(end.map_or_else(|e| cut.contains(&e.kind()), |n| n == 0));
    }
}

fn plain(first: u8, body: &[u8]) -> Vec<u8> {
    let length = body.len();
    let mut frame = vec![first];
    match length {
        ..=125 => frame.push(length as u8),
        ..=65_535 => {
            frame.push(126);
            frame.extend((length as u16).to_be_bytes());
        }
        _ => {
            frame.push(127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    [frame, body.into()].concat()
}

pub(crate) fn listen() -> (TcpListener, String) {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = server.local_addr().unwrap().to_string();
    (server, address)
}

pub(crate) fn accept(server: &TcpListener) -> Peer<TcpStream> {
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    Peer::new(stream)
}

/// The authority that signed the server of [`accept_secure`], for `SSL_CERT_FILE`.
pub(crate) const AUTHORITY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tls/local-ca.pem"
);

/// As [`accept`], over TLS.
pub(crate) fn accept_secure(server: &TcpListener) -> Peer<Server> {
    const CERTIFICATE: &[u8] = include_bytes!("../../../tests/fixtures/tls/local-leaf.der");
    const KEY: &[u8] = include_bytes!("../../../tests/fixtures/tls/local-leaf-key.der");
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let session = rustls::ServerConnection::new(serving(CERTIFICATE, KEY)).unwrap();
    Peer::new(Server::new(session, stream))
}

/// A connection without an engine, which asks for each message as soon as it has the last one.
struct Client {
    socket: Socket,
    mailbox: Arc<Mailbox>,
    woken: mpsc::Receiver<()>,
}

impl Client {
    fn open(address: &str, idle: Duration, protocol: Option<&str>) -> Self {
        let mailbox = Arc::new(Mailbox::default());
        let (wake, woken) = mpsc::channel();
        mailbox.wake_with(Box::new(move || {
            let _ = wake.send(());
        }));
        let headers = protocol.map(|p| ("Sec-WebSocket-Protocol".into(), p.into()));
        let url = format!("ws://{address}/feed?room=a");
        let times = (idle, Duration::ZERO);
        let socket = stream(1, url, Vec::from_iter(headers), times, &mailbox, |_| {}).unwrap();
        Self {
            socket,
            mailbox,
            woken,
        }
    }

    /// Everything up to the end of the connection, in words.
    fn story(&self) -> Vec<String> {
        let mut story = Vec::new();
        loop {
            self.woken.recv_timeout(WAIT).expect("an end");
            for mail in self.mailbox.take(true) {
                let Mail::Streamed(1, heard) = mail else {
                    panic!("other mail")
                };
                story.push(match heard {
                    Heard::Open(101, _) => "open".into(),
                    Heard::Message(text) => {
                        self.socket.read();
                        text
                    }
                    Heard::Sent(left) => format!("sent {left}"),
                    Heard::Closed => "closed".into(),
                    Heard::Idle => "idle".into(),
                    Heard::Refused(why) => format!("refused: {why}"),
                    Heard::Failed(why) => format!("failed: {why}"),
                    _ => panic!("not of a WebSocket"),
                });
                let last = story.last().unwrap();
                if ["closed", "idle", "refused", "failed"]
                    .iter()
                    .any(|end| last.starts_with(end))
                {
                    return story;
                }
            }
        }
    }
}

const CUT: &str = "failed: WebSocket closed: 1006";

/// What the server sends, what the app gets after `open`, and the frames that the server gets.
type Case = (&'static str, Vec<u8>, Vec<String>, Vec<(u8, Vec<u8>)>);

fn cases() -> Vec<Case> {
    let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let bye = |code: u16| (CLOSE, code.to_be_bytes().to_vec());
    let broken = |what: &str| vec![format!("failed: WebSocket protocol error: {what}")];
    let long = "x".repeat(LONGEST);
    let mut masked = plain(0x81, b"");
    masked[1] |= 0x80;
    masked.extend([0; 4]);
    vec![
        (
            "a text in three fragments, one of which cuts a character",
            [
                plain(0x01, b"a\xc3"),
                plain(0x00, b"\xa9"),
                plain(0x80, b"b"),
            ]
            .concat(),
            words(&["aéb", CUT]),
            vec![bye(1000)],
        ),
        (
            "a ping between fragments",
            [plain(0x01, b"a"), plain(0x89, b"there?"), plain(0x80, b"b")].concat(),
            words(&["ab", CUT]),
            vec![(PONG, b"there?".into()), bye(1000)],
        ),
        (
            "a pong that nobody asked for, and an empty text",
            [plain(0x8a, b""), plain(0x81, b"")].concat(),
            words(&["", CUT]),
            vec![bye(1000)],
        ),
        (
            "two texts in one packet and a clean close",
            [
                plain(0x81, b"1"),
                plain(0x81, b"2"),
                plain(0x88, b"\x03\xe8bye"),
            ]
            .concat(),
            words(&["1", "2", "closed"]),
            vec![bye(1000)],
        ),
        (
            "a close with another code",
            plain(0x88, &4001_u16.to_be_bytes()),
            words(&["failed: WebSocket closed: 4001"]),
            vec![bye(4001)],
        ),
        (
            "a close without a code",
            plain(0x88, b""),
            words(&["failed: WebSocket closed: 1005"]),
            vec![(CLOSE, Vec::new())],
        ),
        (
            "a close with a code that no frame can have",
            plain(0x88, &1006_u16.to_be_bytes()),
            broken("a close frame without a valid code"),
            vec![bye(1002)],
        ),
        (
            "half a code",
            plain(0x88, b"\x03"),
            broken("a close frame without a valid code"),
            vec![bye(1002)],
        ),
        (
            "a close whose reason is not UTF-8",
            plain(0x88, b"\x03\xe8\xff"),
            broken("a close reason that is not UTF-8"),
            vec![bye(1002)],
        ),
        (
            "a masked frame",
            masked,
            broken("a masked frame"),
            vec![bye(1002)],
        ),
        (
            "a reserved bit",
            plain(0xc1, b"a"),
            broken("an unknown frame"),
            vec![bye(1002)],
        ),
        (
            "a reserved opcode",
            plain(0x83, b"a"),
            broken("an unknown frame"),
            vec![bye(1002)],
        ),
        (
            "a ping in parts",
            plain(0x09, b"a"),
            broken("a control frame in parts"),
            vec![bye(1002)],
        ),
        (
            "a ping over 125 bytes",
            plain(0x89, &[0; 126]),
            broken("a control frame in parts"),
            vec![bye(1002)],
        ),
        (
            "a fragment that continues nothing",
            plain(0x80, b"a"),
            broken("a frame out of order"),
            vec![bye(1002)],
        ),
        (
            "a text inside another one",
            [plain(0x01, b"a"), plain(0x81, b"b")].concat(),
            broken("a frame out of order"),
            vec![bye(1002)],
        ),
        (
            "a binary message",
            plain(0x82, b"a"),
            words(&["refused: Binary WebSocket message"]),
            vec![bye(1003)],
        ),
        (
            "bytes that are not UTF-8",
            plain(0x81, b"\xff"),
            words(&["failed: The WebSocket text is not UTF-8"]),
            vec![bye(1007)],
        ),
        (
            "the longest text",
            plain(0x81, long.as_bytes()),
            words(&[&long, CUT]),
            vec![bye(1000)],
        ),
        (
            // The length alone refuses it.
            "a frame over the bound",
            plain(0x81, &[b'x'; LONGEST + 1])[..10].into(),
            words(&["refused: Event exceeds 64 KiB"]),
            vec![bye(1009)],
        ),
        (
            "fragments over the bound",
            [plain(0x01, long.as_bytes()), plain(0x80, b"x")].concat(),
            words(&["refused: Event exceeds 64 KiB"]),
            vec![bye(1009)],
        ),
        (
            "control frames after a fragment that fills the bound",
            [
                plain(0x01, long.as_bytes()),
                plain(0x89, b"there?"),
                plain(0x88, &4001_u16.to_be_bytes()),
            ]
            .concat(),
            words(&["failed: WebSocket closed: 4001"]),
            vec![(PONG, b"there?".into()), bye(4001)],
        ),
        (
            "a frame that the connection cuts",
            plain(0x81, b"abc")[..3].into(),
            words(&[CUT]),
            vec![bye(1000)],
        ),
    ]
}

#[test]
fn each_frame_reads_as_rfc_6455_says() {
    for (name, sent, mut told, gets) in cases() {
        let (server, address) = listen();
        let client = Client::open(&address, WAIT, None);
        let mut peer = accept(&server);
        assert_eq!(peer.head[0], "GET /feed?room=a HTTP/1.1");
        assert_eq!(peer.asked("Host"), Some(address.as_str()));
        assert_eq!(peer.asked("Sec-WebSocket-Version"), Some("13"));
        // The first frame can come with the answer.
        peer.accept("");
        peer.stream.write_all(&sent).unwrap();
        peer.stream.shutdown(Shutdown::Write).unwrap();
        told.insert(0, "open".into());
        assert_eq!(client.story(), told, "{name}");
        for frame in gets {
            assert_eq!(peer.receive(), frame, "{name}");
        }
        peer.ends();
    }
}

#[test]
fn a_connection_opens_only_for_the_answer_to_its_own_request() {
    // The example of section 1.3.
    let example = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
    assert_eq!(proof("dGhlIHNhbXBsZSBub25jZQ=="), example);
    let invalid = "failed: The server's WebSocket handshake is not valid";
    let protocol = "failed: The server did not accept the WebSocket subprotocol";
    let taken = "Sec-WebSocket-Protocol: prices\r\n";
    let cases = [
        (None, Some(example), "", invalid),
        (
            None,
            None,
            "Sec-WebSocket-Extensions: permessage-deflate\r\n",
            invalid,
        ),
        (None, None, "", CUT),
        (Some("prices"), None, taken, CUT),
        (Some("prices"), None, "", protocol),
        (None, None, taken, protocol),
    ];
    for (asked, wrong, extra, end) in cases {
        let (server, address) = listen();
        let client = Client::open(&address, WAIT, asked);
        let mut peer = accept(&server);
        assert_eq!(peer.asked("Sec-WebSocket-Protocol"), asked);
        match wrong {
            Some(proof) => peer.answer(proof, extra),
            None => peer.accept(extra),
        }
        peer.stream.shutdown(Shutdown::Write).unwrap();
        let opened = (end == CUT).then_some("open");
        let told: Vec<_> = opened.into_iter().chain([end]).collect();
        assert_eq!(client.story(), told, "{extra}");
    }
    let (server, address) = listen();
    let client = Client::open(&address, WAIT, None);
    let mut peer = accept(&server);
    let moved = b"HTTP/1.1 302 Found\r\nLocation: /other\r\n\r\n";
    peer.stream.write_all(moved).unwrap();
    let story = client.story();
    assert!(
        story.len() == 1 && story[0].contains("302 Found"),
        "{story:?}"
    );
    let (server, address) = listen();
    let client = Client::open(&address, WAIT, None);
    let mut peer = accept(&server);
    let _ = peer.stream.write_all(&[b'x'; LONGEST_HEAD + 4096]);
    assert_eq!(
        client.story(),
        ["failed: The answer of the server is too long"]
    );
}

#[test]
fn an_upgrade_needs_http_1_1() {
    let (server, address) = listen();
    let client = Client::open(&address, WAIT, None);
    let mut peer = accept(&server);
    let proof = proof(peer.asked("Sec-WebSocket-Key").unwrap());
    write!(peer.stream, "JUNK 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {proof}\r\n\r\n").unwrap();
    peer.stream.shutdown(Shutdown::Write).unwrap();
    let story = client.story();
    assert!(
        story.len() == 1 && story[0].contains("JUNK 101"),
        "{story:?}"
    );
}

#[test]
fn a_pong_must_answer_the_outstanding_ping() {
    let (server, address) = listen();
    let client = Client::open(&address, Duration::from_millis(600), None);
    let mut peer = accept(&server);
    peer.accept("");
    let (kind, first) = peer.receive();
    assert_eq!(kind, PING);
    peer.send(0x8a, &first);
    assert_eq!(peer.receive().0, PING);
    peer.send(0x8a, &first);
    assert_eq!(peer.receive().0, CLOSE);
    assert_eq!(client.story(), ["open", "idle"]);
}

#[test]
fn closing_during_connect_retires_the_reader_without_waiting_for_the_system() {
    let line = Arc::new(Line::default());
    let opening = line.clone();
    let (started, ready) = mpsc::channel();
    let (resume, blocked) = mpsc::channel();
    let (ended, retired) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let result = opening.connect(Instant::now() + WAIT, move |_| {
            started.send(()).unwrap();
            blocked.recv_timeout(WAIT).unwrap();
            Err(ErrorKind::ConnectionRefused.into())
        });
        ended.send(result.unwrap_err().kind()).unwrap();
    });
    let socket = Socket {
        line,
        reader,
        interrupt: |_| {},
        next: mpsc::channel().0,
    };
    ready.recv_timeout(WAIT).unwrap();
    let start = Instant::now();
    drop(socket);
    let result = retired.recv_timeout(GOODBYE);
    resume.send(()).unwrap();
    assert_eq!(result, Ok(ErrorKind::Interrupted));
    assert!(start.elapsed() < GOODBYE);
}

/// The app can close a connection between the system's answer and the first byte.
#[test]
fn closing_as_the_system_connects_reports_the_end() {
    let hit = (0..1000).any(|_| {
        let (server, address) = listen();
        let request = Request {
            url: format!("wss://{address}/"),
            route: Arc::new(declared),
            headers: Vec::new(),
            connect: WAIT,
            idle: WAIT,
            wait: Duration::ZERO,
            longest: LONGEST,
            binary: false,
        };
        let (tell, told) = mpsc::channel();
        let tell = move |event| tell.send(event).ok();
        let socket = Socket::open(request, Arc::new(tell), |_| {}).unwrap();
        let _peer = server.accept().unwrap();
        // The reader takes `connected` some time before it sets `wire`.
        let deadline = Instant::now() + WAIT;
        let mut connected = false;
        let between = loop {
            let mut state = socket.line.state();
            connected |= state.connected.is_some();
            if state.wire.is_some() {
                break false;
            }
            if connected && state.connected.is_none() {
                state.close = Some((1000, String::new()));
                state.closing = true;
                break true;
            }
            drop(state);
            assert!(Instant::now() < deadline);
        };
        if between {
            let end = told.recv_timeout(WAIT);
            assert!(
                matches!(end, Ok(Told::End(Why::Failed(_)))),
                "no end was reported"
            );
        }
        between
    });
    assert!(hit, "never closed in between");
}

#[test]
fn an_opening_write_obeys_the_deadline_even_when_the_peer_stops_reading() {
    let (server, address) = listen();
    let tcp = TcpStream::connect(&address).unwrap();
    let (peer, _) = server.accept().unwrap();
    let uri = format!("ws://{address}/").parse().unwrap();
    let wire = Wire::new(tcp, None, &uri).unwrap();
    let (done, result) = mpsc::channel();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let headers = [("X-Data".into(), "x".repeat(16 << 20))];
            let deadline = Instant::now() + Duration::from_millis(500);
            let mut inbox = Inbox::of(&wire, deadline);
            let End(why, _) = inbox.upgrade(&uri, &headers).unwrap_err();
            assert!(Instant::now() >= deadline);
            done.send(matches!(why, Some(Why::Idle))).unwrap();
        });
        let timed_out = result.recv_timeout(Duration::from_secs(3));
        drop(peer);
        assert_eq!(timed_out, Ok(true));
    });
}

#[test]
fn a_stalled_send_fails_even_while_the_reader_is_paused() {
    let (server, address) = listen();
    let client = Client::open(&address, Duration::from_millis(500), None);
    let mut peer = accept(&server);
    peer.accept("");
    peer.send(0x81, b"pause");
    for _ in 0..2 {
        client.woken.recv_timeout(WAIT).unwrap();
    }
    for _ in 0..16 {
        client.socket.send(Message::Text("x".repeat(1 << 20)));
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        client
            .woken
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("a failed send");
        if client
            .mailbox
            .take(true)
            .iter()
            .any(|m| matches!(m, Mail::Streamed(1, Heard::Sent(false))))
        {
            break;
        }
    }
}

#[test]
fn a_quiet_server_stays_connected_for_as_long_as_it_answers_pings() {
    let idle = Duration::from_millis(600);
    let (server, address) = listen();
    let client = Client::open(&address, idle, None);
    let mut peer = accept(&server);
    peer.accept("");
    let opened = Instant::now();
    for _ in 0..4 {
        let (kind, token) = peer.receive();
        assert_eq!(kind, PING);
        peer.send(0x8a, &token);
    }
    assert!(
        opened.elapsed() >= 2 * idle,
        "each ping waits half of the limit"
    );
    // The next one gets no answer. The server's own pings are none.
    assert_eq!(peer.receive().0, PING);
    peer.send(0x89, b"");
    assert_eq!(peer.receive().0, PONG);
    assert_eq!(client.story(), ["open", "idle"]);
    assert_eq!(peer.receive(), (CLOSE, 1000_u16.to_be_bytes().into()));
    peer.ends();
}

#[test]
fn a_server_that_does_not_read_keeps_neither_its_messages_nor_the_end_waiting() {
    let (server, address) = listen();
    let client = Client::open(&address, WAIT, None);
    let mut peer = accept(&server);
    peer.accept("");
    // Wait for the start of a single frame too large for the sockets to hold.
    client.socket.send(Message::Text("x".repeat(16 << 20)));
    assert_eq!(peer.stream.peek(&mut [0]).unwrap(), 1);
    peer.send(0x81, b"news");
    let deadline = Instant::now() + WAIT;
    let mut read = false;
    while !read {
        let left = deadline.saturating_duration_since(Instant::now());
        client.woken.recv_timeout(left).expect("the message");
        read = (client.mailbox.take(true).iter())
            .any(|mail| matches!(mail, Mail::Streamed(1, Heard::Message(text)) if text == "news"));
    }
    let line = client.socket.line.clone();
    let stopped = Instant::now();
    drop(client);
    assert!(stopped.elapsed() < GOODBYE / 2, "the host does not wait");
    let state = line.state();
    let ended = line
        .changed
        .wait_timeout_while(state, 3 * GOODBYE, |state| state.writing);
    assert!(
        !ended.unwrap().1.timed_out(),
        "the writer outlived shutdown"
    );
}

#[test]
fn the_next_message_waits_until_the_engine_asks() {
    let (server, address) = listen();
    let client = Client::open(&address, WAIT, None);
    let mut peer = accept(&server);
    peer.accept("");
    let two = [plain(0x81, b"1"), plain(0x81, b"2")].concat();
    peer.stream.write_all(&two).unwrap();
    for _ in ["open", "1"] {
        client.woken.recv_timeout(WAIT).unwrap();
    }
    let early = client.woken.recv_timeout(Duration::from_millis(100));
    assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
    client.socket.read();
    client.woken.recv_timeout(WAIT).unwrap();
}

const APP: &str = r#"type Edit = { text: string }
source edits(room: string, token: string) -> Edit:
  url "ws://ADDRESS/{room}"
  header "X-Token" "{token}"
source say(text: string) -> bool:
  socket edits
  body json
component App:
  state live = true
  state log = ""
  mutation said as shape bool queue then left
    on failed(e):
      log = log + e.message + "|"
  resource event = edits("general", "secret") when live as shape Edit else empty()
  action left:
    log = log + "sent|"
  action opened:
    log = log + "open|"
    send said = say("hello")
  action record:
    log = log + event.text + "|"
  action closed:
    log = log + "end|"
  action toggle:
    live = !live
  action speak:
    send said = say("more")
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      button "Speak" press=speak testId="speak"
      text log testId="log"
      text (pending(event) ? "waiting" : "current") testId="pending"
      text match failure(event) { case some(f) => `${f.code} ${f.message}`, case none => "none" } testId="why"
"#;

/// Take the next connection, after which the page shows `log`.
fn greeted(page: &mut Page, log: &str) -> Peer<TcpStream> {
    let mut peer = accept(&page.server);
    assert_eq!(peer.asked("X-Token"), Some("secret"));
    peer.accept("");
    page.until("log", log);
    assert_eq!(peer.receive(), (TEXT, br#"{"text":"hello"}"#.into()));
    peer
}

#[test]
fn an_app_subscribes_on_each_connection_and_closes_it_with_its_gate() {
    let mut page = Page::of(APP, 60_000, true, "socket");
    let mut peer = greeted(&mut page, "open|sent|");
    peer.send(0x81, br#"{"text":"one"}"#);
    peer.send(0x81, br#"{"text":"two"}"#);
    page.until("log", "open|sent|one|two|");
    assert_eq!(page.host.text("pending").unwrap(), "current");
    page.press("speak");
    assert_eq!(peer.receive(), (TEXT, br#"{"text":"more"}"#.into()));
    page.until("log", "open|sent|one|two|sent|");
    // The server drops the connection. A message in between has none to leave on.
    let dropped = Instant::now();
    drop(peer);
    page.until("pending", "waiting");
    page.press("speak");
    page.until("log", "open|sent|one|two|sent|InvalidStateError|");
    let log = "open|sent|one|two|sent|InvalidStateError|open|sent|";
    let mut peer = greeted(&mut page, log);
    assert!(dropped.elapsed() >= Duration::from_secs(1));
    page.toggle();
    assert_eq!(peer.receive(), (CLOSE, 1000_u16.to_be_bytes().into()));
    peer.ends();
    page.host.settle().unwrap();
    assert_eq!(page.host.text("log").unwrap(), log);
    page.toggle();
    let mut peer = greeted(&mut page, &format!("{log}open|sent|"));
    drop(page);
    assert_eq!(peer.receive(), (CLOSE, 1000_u16.to_be_bytes().into()));
}

#[test]
fn a_message_that_no_connection_can_repair_ends_the_stream() {
    let mut page = Page::of(APP, 60_000, true, "socket");
    let mut peer = greeted(&mut page, "open|sent|");
    peer.send(0x82, b"\x00");
    page.until("log", "open|sent|end|");
    assert_eq!(
        page.host.text("why").unwrap(),
        "error Binary WebSocket message"
    );
    assert_eq!(peer.receive(), (CLOSE, 1003_u16.to_be_bytes().into()));
}

/// The certificate of the test server, which is not signed by anyone.
#[derive(Debug)]
struct Pinned(Vec<u8>, Arc<rustls::crypto::CryptoProvider>);

mod pinned {
    use super::Pinned;
    use rustls::client::danger::*;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, Error, SignatureScheme};

    impl ServerCertVerifier for Pinned {
        fn verify_server_cert(
            &self,
            cert: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            name: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            assert_eq!(name.to_str(), "127.0.0.1");
            assert_eq!(cert.as_ref(), self.0);
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            signed: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            let known = &self.1.signature_verification_algorithms;
            rustls::crypto::verify_tls12_signature(message, cert, signed, known)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            signed: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            let known = &self.1.signature_verification_algorithms;
            rustls::crypto::verify_tls13_signature(message, cert, signed, known)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.1.signature_verification_algorithms.supported_schemes()
        }
    }
}

pub(crate) type Server = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

fn serving(certificate: &'static [u8], key: &'static [u8]) -> Arc<rustls::ServerConfig> {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ServerConfig::builder_with_provider(provider);
    let builder = builder.with_safe_default_protocol_versions().unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(key).into();
    let builder = builder.with_no_client_auth();
    Arc::new(
        builder
            .with_single_cert(vec![certificate.into()], key)
            .unwrap(),
    )
}

fn secure_pair(trust: bool) -> (Wire, Server, Uri) {
    const CERTIFICATE: &[u8] = include_bytes!("../../../tests/fixtures/tls/cert.der");
    const KEY: &[u8] = include_bytes!("../../../tests/fixtures/tls/key.der");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = serving(CERTIFICATE, KEY);
    let (server, address) = listen();
    let uri: Uri = format!("wss://{address}/").parse().unwrap();
    let tcp = TcpStream::connect(address).unwrap();
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let server = Server::new(rustls::ServerConnection::new(config).unwrap(), stream);
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone());
    let builder = builder.with_safe_default_protocol_versions().unwrap();
    let pinned = Arc::new(Pinned(CERTIFICATE.into(), provider));
    let trusting = builder.dangerous().with_custom_certificate_verifier(pinned);
    let client = if trust {
        Arc::new(trusting.with_no_client_auth())
    } else {
        wire::config().unwrap()
    };
    (Wire::new(tcp, Some(client), &uri).unwrap(), server, uri)
}

#[test]
fn the_server_gets_finished_before_the_first_request() {
    let (wire, mut server, _) = secure_pair(true);
    std::thread::scope(|threads| {
        let client = threads.spawn(|| wire.shake_hands(Instant::now() + WAIT));
        server.conn.complete_io(&mut server.sock).unwrap();
        assert!(!server.conn.is_handshaking());
        client.join().unwrap().unwrap();
    });
}

#[test]
fn a_quiet_tls_client_answers_a_key_update() {
    let (wire, mut server, _) = secure_pair(true);
    let deadline = Instant::now() + WAIT;
    std::thread::scope(|threads| {
        threads.spawn(|| {
            server.read_exact(&mut [0]).unwrap();
            server.conn.refresh_traffic_keys().unwrap();
            server.flush().unwrap();
            // Wait for the TLS reply before sending any more data.
            assert!(server.conn.read_tls(&mut server.sock).unwrap() > 0);
            assert_eq!(
                server
                    .conn
                    .process_new_packets()
                    .unwrap()
                    .plaintext_bytes_to_read(),
                0
            );
            server.write_all(b"ok").unwrap();
        });
        wire.shake_hands(deadline).unwrap();
        wire.write(b"x", deadline).unwrap();
        let mut received = Vec::new();
        wire.read(&mut received, deadline).unwrap();
        assert_eq!(received, b"ok");
    });
}

#[test]
fn what_arrived_is_read_even_when_the_key_update_cannot_be_answered() {
    let (wire, mut server, _) = secure_pair(true);
    let deadline = Instant::now() + WAIT;
    std::thread::scope(|threads| {
        threads.spawn(|| {
            server.read_exact(&mut [0]).unwrap();
            server.conn.refresh_traffic_keys().unwrap();
            server.write_all(b"ok").unwrap();
        });
        wire.shake_hands(deadline).unwrap();
        wire.write(b"x", deadline).unwrap();
        wire.shutdown(Shutdown::Write);
        let mut received = Vec::new();
        wire.read(&mut received, deadline).unwrap();
        assert_eq!(received, b"ok");
    });
}

#[test]
fn a_secure_connection_carries_both_directions_at_once() {
    let (wire, server, uri) = secure_pair(true);
    let deadline = Instant::now() + WAIT;
    let text = "x".repeat(LONGEST);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let mut peer = Peer::new(server);
            peer.accept("");
            for _ in 0..32 {
                // The text comes under new keys, and asks the client for its own (RFC 8446, 4.6.3).
                peer.stream.conn.refresh_traffic_keys().unwrap();
                peer.send(0x81, text.as_bytes());
                assert_eq!(peer.receive(), (TEXT, text.clone().into()));
            }
            peer.stream.conn.send_close_notify();
            peer.stream.flush().unwrap();
            // A close with unread key updates would reset the connection under the last text.
            let _ = peer.stream.read(&mut [0]);
        });
        wire.shake_hands(deadline).unwrap();
        let mut inbox = Inbox::of(&wire, deadline);
        if let Err(End(Some(Why::Failed(why)), _)) = inbox.upgrade(&uri, &[]) {
            panic!("{why}");
        }
        threads.spawn(|| {
            for _ in 0..32 {
                wire.write(&frame(TEXT, text.clone().into()).unwrap(), deadline)
                    .unwrap();
            }
        });
        let line = Line::default();
        let rules = Request {
            url: String::new(),
            route: Arc::new(declared),
            headers: Vec::new(),
            connect: WAIT,
            idle: WAIT,
            wait: Duration::ZERO,
            longest: LONGEST,
            binary: false,
        };
        for _ in 0..32 {
            let message = inbox.message(&line, &rules);
            assert!(matches!(message, Ok(Message::Text(got)) if got == text));
        }
        let end = inbox.message(&line, &rules);
        assert!(matches!(end, Err(End(Some(Why::Failed(why)), _)) if why.ends_with("1006")));
        wire.shutdown(Shutdown::Both);
    });
}

#[test]
fn refusing_a_certificate_sends_an_alert() {
    let (wire, mut server, _) = secure_pair(false);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let error = server.read(&mut [0]).unwrap_err();
            assert!(
                matches!(
                    error
                        .get_ref()
                        .and_then(|e| e.downcast_ref::<rustls::Error>()),
                    Some(rustls::Error::AlertReceived(_))
                ),
                "{error:?}"
            );
        });
        let refused = wire
            .shake_hands(Instant::now() + WAIT)
            .unwrap_err()
            .to_string();
        assert!(refused.contains("certificate"), "{refused}");
    });
}
