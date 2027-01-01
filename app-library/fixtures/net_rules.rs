//! What each language's kit must do when a task waits on the host, stops waiting, or ends
//! (LLP 1279 step 5). A language's test library answers the `rules …` sources, and its tests
//! expand [`net_rules`] with a function that returns that library.

use exact_library_abi as abi;
use exact_library_carrier::{
    Carrier, ClockSample, Failure, HttpStreamEvent, Library, MainClosure, PackageEvent,
    PackageReply, Replies, Request, ServiceError, ServiceOp, ServiceReply, Services, Table, Token,
    WsEventWire,
};
use exact_plan::Value;
use std::{
    sync::mpsc::{channel, Receiver, Sender},
    time::Duration,
};

const LONG: Duration = Duration::from_secs(10);

macro_rules! net_rules {
    ($library:path: $($rule:ident)*) => {
        $(#[test]
        fn $rule() {
            net_rules::$rule(net_rules::Host::start($library()));
        })*
    };
    (optional $library:path: $($rule:ident)*) => {
        $(#[test]
        fn $rule() {
            let Some(library) = $library() else { return; };
            net_rules::$rule(net_rules::Host::start(library));
        })*
    };
}
pub(crate) use net_rules;

struct Ops(Sender<ServiceOp>);

impl Services for Ops {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<ClockSample> {
        None
    }
    fn service(&mut self, op: ServiceOp) {
        let _ = self.0.send(op);
    }
}

pub struct Host {
    carrier: Carrier,
    replies: Replies,
    ops: Receiver<ServiceOp>,
}

/// The number of a call, and where its answer arrives.
struct Asked(u64, Receiver<String>);

impl Asked {
    fn answer(&self) -> String {
        self.1.recv_timeout(LONG).expect("the source never answers")
    }
}

impl Host {
    pub fn start(library: Library) -> Self {
        let (ops_in, ops) = channel();
        let (replies_in, replies) = channel();
        let carrier = Carrier::start(library, move |replies| {
            replies_in.send(replies).unwrap();
            Ops(ops_in)
        });
        Self {
            carrier,
            replies: replies.recv().unwrap(),
            ops,
        }
    }

    fn ask(&self, source: &str) -> Asked {
        self.ask_tables(source, vec![])
    }

    fn ask_tables(&self, source: &str, tables: Vec<Table>) -> Asked {
        let (tx, rx) = channel();
        let args = Value::list(vec![]).to_bytes();
        let id = self.carrier.ask(source, args, tables, move |answer| {
            let _ = tx.send(match answer {
                Ok(answer) => {
                    let value = Value::from_bytes(answer.bytes()).unwrap();
                    value.as_str().unwrap_or_default().to_owned()
                }
                Err(Failure::App { code, message }) => format!("{code}: {message}"),
                Err(other) => format!("{other:?}"),
            });
        });
        Asked(id, rx)
    }

    /// The answer of a language's own source, which is none of the rules.
    #[allow(dead_code)]
    pub fn ask_with(&self, source: &str, tables: Vec<Table>) -> String {
        self.ask_tables(source, tables).answer()
    }

    /// What `source` wants to run on the main thread.
    #[allow(dead_code)]
    pub fn main_closure(&self, source: &str) -> MainClosure {
        let _ = self.ask(source);
        let ServiceOp::PlatformMain { closure, .. } = self.next() else {
            panic!("expected a closure for the main thread")
        };
        closure
    }

    #[allow(dead_code)]
    pub fn close(self) {
        self.carrier.close();
    }

    /// The next thing the library asks for. A timer it clears is not one.
    fn next(&self) -> ServiceOp {
        loop {
            match self.ops.recv_timeout(LONG) {
                Ok(ServiceOp::TimerClear { .. }) => {}
                Ok(op) => return op,
                Err(_) => panic!("the library asks for nothing"),
            }
        }
    }

    /// Waits for a timer and lets its time pass, which ends the read that it limits.
    fn pass_time(&self) {
        let ServiceOp::TimerSet {
            opening, timer_id, ..
        } = self.next()
        else {
            panic!("expected a timer")
        };
        self.replies.fire_timer(opening, timer_id);
    }

    fn connect(&self) -> (u64, u64) {
        let ServiceOp::WsConnect {
            opening, socket, ..
        } = self.next()
        else {
            panic!("expected a WebSocket")
        };
        (opening, socket)
    }

    fn open_socket(&self) -> (u64, u64) {
        let (opening, socket) = self.connect();
        let opened = WsEventWire::Opened {
            protocol: String::new(),
            headers: vec![],
        };
        self.replies.push_ws(opening, socket, opened);
        (opening, socket)
    }

    /// Waits until the library reads from the socket, and sends it `text`.
    fn message(&self, (opening, socket): (u64, u64), text: &str) {
        let ServiceOp::WsRead { .. } = self.next() else {
            panic!("the library reads nothing from the socket")
        };
        let message = WsEventWire::Message {
            kind: abi::ws_kind::TEXT,
            payload: Some(Table::new(text.as_bytes())),
        };
        self.replies.push_ws(opening, socket, message);
    }

    fn request(&self) -> Token {
        let ServiceOp::HttpOpen { token, .. } = self.next() else {
            panic!("expected an HTTP request")
        };
        token
    }

    fn head(&self, token: Token, status: u16) {
        let headers = vec![];
        self.replies
            .push_http(token, HttpStreamEvent::Head { status, headers });
    }

    fn chunk(&self, token: Token, text: &str, done: bool) {
        let bytes = (!text.is_empty()).then(|| Table::new(text.as_bytes()));
        self.replies
            .push_http(token, HttpStreamEvent::Chunk { bytes, done });
    }
}

/// An open socket belongs to the library, not to the call that opened it.
pub fn open_socket_outlives_its_call(host: Host) {
    let asked = host.ask("rules open and keep");
    let socket = host.open_socket();
    // The call sleeps once it has kept the socket.
    let ServiceOp::TimerSet { .. } = host.next() else {
        panic!("expected a timer")
    };
    host.carrier.drop_call(asked.0);
    let asked = host.ask("rules read kept");
    host.message(socket, "still here");
    assert_eq!(asked.answer(), "still here");
}

/// A socket that still connects ends with its call. Only the library can tell the host.
pub fn connecting_socket_closes_with_its_call(host: Host) {
    let asked = host.ask("rules open and keep");
    let (_, connecting) = host.connect();
    host.carrier.drop_call(asked.0);
    let ServiceOp::WsClose { socket, .. } = host.next() else {
        panic!("expected the socket to close")
    };
    assert_eq!(socket, connecting);
}

pub fn two_tasks_read_one_socket(host: Host) {
    let asked = host.ask("rules two socket readers");
    let socket = host.open_socket();
    host.message(socket, "one");
    host.message(socket, "two");
    assert_eq!(asked.answer(), "one two");
}

/// The host gives two tasks a message each in one read. The first one stops the second before it
/// runs, and a third gets the message. Only `kotlinx.coroutines` can stop a task that late.
#[allow(dead_code)]
pub fn stopped_reader_leaves_its_message(host: Host) {
    let asked = host.ask("stoppedReader");
    let (opening, socket) = host.open_socket();
    let ServiceOp::WsRead { .. } = host.next() else {
        panic!("the library reads nothing from the socket")
    };
    let messages = WsEventWire::Message {
        kind: 0,
        payload: Some(Table::new(b"\x01\x03\0\0\0one\x01\x03\0\0\0two")),
    };
    host.replies.push_ws(opening, socket, messages);
    assert_eq!(asked.answer(), "one two");
}

pub fn two_tasks_read_one_reply(host: Host) {
    let asked = host.ask("rules two reply readers");
    let token = host.request();
    host.head(token, 200);
    // The second reader asks for its own chunk after the first has one.
    host.pass_time();
    host.chunk(token, "one", false);
    let ServiceOp::HttpRead { .. } = host.next() else {
        panic!("expected another read")
    };
    host.chunk(token, "two", false);
    assert_eq!(asked.answer(), "one two");
}

/// A read that stops waiting leaves its reply open, and the host hears when the reply goes.
pub fn stopped_read_leaves_the_reply_open(host: Host) {
    let asked = host.ask("rules stopped read");
    let token = host.request();
    host.head(token, 200);
    host.pass_time();
    // The source sleeps after its first read, so that read is over.
    host.pass_time();
    host.chunk(token, "later", false);
    assert_eq!(asked.answer(), "later");
    let ServiceOp::HttpCancel { request, .. } = host.next() else {
        panic!("expected the request to stop")
    };
    assert_eq!(request, token.request_id());
}

/// Bytes that arrive in one turn with the end of a time limit are not lost, whichever came first.
pub fn time_limit_loses_no_bytes(host: Host) {
    let asked = host.ask("rules read in time");
    let token = host.request();
    host.head(token, 200);
    host.pass_time();
    host.chunk(token, "in time", true);
    assert_eq!(asked.answer(), "in time");
}

/// A server may answer before it has read the body. The sender then learns that nobody reads it.
pub fn reply_that_ends_first_ends_the_upload(host: Host) {
    let asked = host.ask("rules refused upload");
    let token = host.request();
    // A sender already waits. It sends what the host asks for, and its rest is never asked for.
    for (max_bytes, part) in [(6, "nobody"), (5, " read")] {
        host.replies
            .push_http(token, HttpStreamEvent::BodyWant { max_bytes });
        let ServiceOp::HttpBodyChunk { bytes, eof, .. } = host.next() else {
            panic!("expected a part of the body")
        };
        assert_eq!(bytes.unwrap().bytes(), part.as_bytes());
        assert!(!eof);
    }
    host.head(token, 413);
    host.chunk(token, "", true);
    assert_eq!(asked.answer(), "413 E_CLOSED E_CLOSED");
}

pub fn closed_upload_ends_a_waiting_send(host: Host) {
    let asked = host.ask("rules closed upload");
    let token = host.request();
    host.head(token, 200);
    let ServiceOp::HttpBodyChunk { eof: true, .. } = host.next() else {
        panic!("expected the end of the body")
    };
    host.chunk(token, "", true);
    assert_eq!(asked.answer(), "200 E_INVALID");
}

/// Bytes travel beside a package's arguments and reply, and `@0` stands for the first of them.
pub fn package_bytes_travel_beside_the_value(host: Host) {
    let asked = host.ask("rules package bytes");
    let ServiceOp::PackageCall { token, req } = host.next() else {
        panic!("expected a package call")
    };
    let args = Value::from_bytes(&req.args).unwrap();
    assert_eq!(args, Value::list(vec![Value::str("@0")]));
    assert_eq!(req.views[0].bytes(), b"to");
    let reply = PackageReply {
        value: Value::str("@0").to_bytes(),
        views: vec![Table::new(b"back")],
    };
    let reply = ServiceReply::Package(Ok(reply));
    host.replies.give_service(token, reply);
    assert_eq!(asked.answer(), "back");
}

fn event(sub_id: u64, kind: u8, text: &str) -> PackageEvent {
    PackageEvent {
        sub_id,
        kind,
        payload: Value::str(text).to_bytes(),
        views: vec![],
        error: (kind == abi::pkg_event::ERROR).then(|| ServiceError::new("E_GONE", text)),
    }
}

/// Events that arrive while nobody reads are kept, and so is the error that ends them.
pub fn package_events_wait_for_a_reader(host: Host) {
    let asked = host.ask("rules package events");
    let ServiceOp::PackageSubscribe {
        opening, sub_id, ..
    } = host.next()
    else {
        panic!("expected a subscription")
    };
    // A first read stops before anything arrives.
    host.pass_time();
    let ServiceOp::PackageCall { token, .. } = host.next() else {
        panic!("expected a package call")
    };
    for (kind, text) in [
        (abi::pkg_event::ITEM, "a"),
        (abi::pkg_event::ITEM, "b"),
        (abi::pkg_event::ERROR, "gone"),
    ] {
        host.replies
            .push_package_event(opening, event(sub_id, kind, text));
    }
    let reply = PackageReply {
        value: Value::Unit.to_bytes(),
        views: vec![],
    };
    host.replies
        .give_service(token, ServiceReply::Package(Ok(reply)));
    assert_eq!(asked.answer(), "a b E_GONE");
}

pub fn stopped_event_read_still_unsubscribes(host: Host) {
    let asked = host.ask("rules stopped event");
    let ServiceOp::PackageSubscribe {
        opening, sub_id, ..
    } = host.next()
    else {
        panic!("expected a subscription")
    };
    host.pass_time();
    host.pass_time();
    host.replies
        .push_package_event(opening, event(sub_id, abi::pkg_event::ITEM, "later"));
    assert_eq!(asked.answer(), "later");
    let ServiceOp::PackageUnsubscribe { sub_id: ended, .. } = host.next() else {
        panic!("expected the subscription to end")
    };
    assert_eq!(ended, sub_id);
}

/// Every language reports one failure with the same code and kind.
pub fn errors_have_the_same_codes(host: Host) {
    let asked = host.ask("rules http error");
    let failed = HttpStreamEvent::Failed {
        kind: abi::net_error_kind::UNSENT,
        reason: "no server has it".into(),
    };
    host.replies.push_http(host.request(), failed);
    assert_eq!(asked.answer(), "E_NETWORK unsent");

    let asked = host.ask("rules socket error");
    let (opening, socket) = host.connect();
    let failed = WsEventWire::Failed {
        kind: abi::net_error_kind::OTHER,
        reason: "refused".into(),
        status: Some(403),
        headers: vec![],
    };
    host.replies.push_ws(opening, socket, failed);
    assert_eq!(asked.answer(), "E_SOCKET http status 403");

    let asked = host.ask("rules transfer error");
    let ServiceOp::Transfer { token, .. } = host.next() else {
        panic!("expected a transfer")
    };
    let denied = ServiceError::new("E_DENIED", "no grant");
    host.replies
        .give_service(token, ServiceReply::Transfer(Err(denied)));
    assert_eq!(asked.answer(), "E_DENIED refused by grant");
}
