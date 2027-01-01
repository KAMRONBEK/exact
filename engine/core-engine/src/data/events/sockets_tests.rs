use super::*;
use crate::failure_tests::Host;
use crate::kept_tests::booted;

const APP: &str = r#"type Book = { price: number }
source book() -> Book:
  url "wss://stream.example/ws"
source subscribe(method: string) -> bool:
  socket book
  body json
component App:
  state live = true
  state log = ""
  mutation joined as shape bool queue then taken
    on failed(e):
      log = log + e.message + "|"
  resource last = book() when live as shape Book?
  action taken:
    log = log + "sent|"
  action opened:
    send joined = subscribe("SUBSCRIBE")
  action record:
    log = log + (match last { case some(b) => b.price.toString(), case none => "none" }) + "|"
  action closed:
    log = log + (match failure(last) { case some(f) => f.code + " " + f.message, case none => "end" }) + "|"
  action ask:
    send joined = subscribe("ASK")
  action again:
    refresh last
  action move:
    send joined = subscribe("MOVE")
    refresh last
  action leave:
    send joined = subscribe("LEAVE")
    live = false
  view:
    column:
      button "Ask" press=ask testId="ask"
      button "Again" press=again testId="again"
      button "Move" press=move testId="move"
      button "Leave" press=leave testId="leave"
      text log
"#;

const SUBSCRIBE: &str = r#"{"method":"SUBSCRIBE"}"#;
const ASK: &str = r#"{"method":"ASK"}"#;

struct Socket {
    host: Host,
    id: u64,
}

impl Socket {
    fn new(reconnect: bool) -> Self {
        let mut host = booted(&contract::compile(APP).unwrap());
        let rows = format!(
            "last record opened closed 60000 {} socket",
            u8::from(reconnect)
        );
        host.engine.declare_event_streams(&rows);
        let mut socket = Self { host, id: 0 };
        socket.press("again");
        socket.sent();
        socket
    }

    fn press(&mut self, name: &str) {
        let node = self.host.node(name);
        self.host.engine.post(Event::Press { node });
        assert_eq!(self.host.engine.run(), Verdict::Accepted);
    }

    /// Poll as the host does until nothing is left. Follow a new connection, and return what
    /// goes to each.
    fn sent(&mut self) -> Vec<(u64, String)> {
        let mut sent = Vec::new();
        loop {
            self.host.engine.take_cancelled();
            assert!(self.host.engine.take_work().is_empty());
            let turn = self.host.engine.next_turn_index();
            let commands = self.host.engine.take_stream_commands();
            if commands.is_empty() && turn == self.host.engine.next_turn_index() {
                return sent;
            }
            for command in commands {
                match command {
                    StreamCommand::Start { id, headers, .. } => {
                        assert_eq!(headers, []);
                        self.id = id;
                    }
                    StreamCommand::Send(id, text) => sent.push((id, text)),
                    _ => {}
                }
            }
        }
    }

    fn input(&mut self, input: StreamInput<'_>) {
        self.host.engine.stream_input(self.id, input, 0.);
    }

    /// Open the connection, whose first message is the subscription.
    fn open(&mut self) {
        self.input(StreamInput::Open(101, ""));
        assert_eq!(self.sent(), [(self.id, SUBSCRIBE.into())]);
    }

    fn log(&self) -> String {
        let engine = &self.host.engine;
        let at = (engine.plan.slots.iter())
            .position(|s| engine.plan.str(s.name) == "log")
            .unwrap();
        let session = engine.session.as_ref().unwrap();
        let log = session.slot(exact_plan::SlotsId(at as u32)).unwrap();
        log.as_str().unwrap().into()
    }
}

#[test]
fn an_opened_socket_subscribes_and_each_message_is_a_turn() {
    let mut socket = Socket::new(false);
    socket.open();
    assert_eq!(socket.log(), "");
    socket.input(StreamInput::Sent(true));
    let turns = socket.host.engine.next_turn_index();
    for price in [r#"{"price":10}"#, r#"{"price":11}"#] {
        socket.input(StreamInput::Message(price));
        let commands = socket.host.engine.take_stream_commands();
        assert_eq!(commands, [StreamCommand::Read(socket.id)]);
    }
    assert_eq!(socket.host.engine.next_turn_index(), turns + 2);
    assert_eq!(socket.log(), "sent|10|11|");
}

#[test]
fn a_send_needs_the_connection_that_was_open_when_it_was_made() {
    // Before it opens, and in the turn that retires it.
    let mut socket = Socket::new(false);
    socket.press("ask");
    assert_eq!(socket.sent(), []);
    assert_eq!(socket.log(), "InvalidStateError|");
    for action in ["move", "leave"] {
        let mut socket = Socket::new(false);
        socket.open();
        socket.input(StreamInput::Sent(true));
        socket.press(action);
        assert_eq!(socket.sent(), [], "{action}");
        assert_eq!(socket.log(), "sent|InvalidStateError|", "{action}");
    }
}

#[test]
fn a_queued_send_never_reaches_the_next_connection() {
    for reconnect in [false, true] {
        let mut socket = Socket::new(reconnect);
        socket.open();
        socket.press("ask");
        assert_eq!(socket.sent(), [], "the first message is still under way");
        let old = socket.id;
        if reconnect {
            socket.input(StreamInput::Failed("lost"));
        } else {
            socket.press("again");
        }
        assert_eq!(socket.sent(), []);
        assert_ne!(socket.id, old);
        assert_eq!(socket.log(), "InvalidStateError|InvalidStateError|");
        // The host can still report on the connection that it closes.
        for late in [
            StreamInput::Sent(true),
            StreamInput::Message(r#"{"price":9}"#),
        ] {
            let turn = socket.host.engine.next_turn_index();
            socket.host.engine.stream_input(old, late, 0.);
            assert_eq!(socket.host.engine.next_turn_index(), turn);
        }
        socket.open();
    }
}

#[test]
fn a_message_sent_while_the_next_connection_is_open_waits_its_turn() {
    let mut socket = Socket::new(false);
    socket.open();
    socket.press("ask");
    socket.press("ask");
    assert_eq!(socket.sent(), []);
    for left in [2, 1] {
        socket.input(StreamInput::Sent(true));
        assert_eq!(socket.sent(), [(socket.id, ASK.into())], "{left}");
    }
    socket.input(StreamInput::Sent(false));
    assert_eq!(socket.sent(), []);
    assert_eq!(socket.log(), "sent|sent|InvalidStateError|");
}

#[test]
fn a_refused_message_does_not_outlive_its_session() {
    let mut socket = Socket::new(false);
    socket.press("ask");
    socket.host.engine.take_work();
    let live = &mut socket.host.engine.calls.live;
    assert_eq!(live.refused.len(), 1);
    live.reset();
    assert!(live.refused.is_empty());
}

#[test]
fn a_full_connection_refuses_another_message() {
    let mut socket = Socket::new(false);
    socket.input(StreamInput::Open(101, ""));
    let live = &mut socket.host.engine.calls.live;
    live.open.get_mut(&socket.id).unwrap().sends.bytes = WAITING_BYTES + 1;
    assert_eq!(socket.sent(), []);
    assert_eq!(socket.log(), "QuotaExceededError|");
}

#[test]
fn a_message_that_the_app_cannot_read_ends_a_socket_for_good() {
    for (input, why) in [
        (StreamInput::Message("{}"), "error Invalid stream event|"),
        (
            StreamInput::Refused("Binary WebSocket message"),
            "error Binary WebSocket message|",
        ),
    ] {
        let mut socket = Socket::new(true);
        socket.open();
        socket.input(StreamInput::Sent(true));
        let id = socket.id;
        socket.input(input);
        socket.input(StreamInput::Idle);
        assert_eq!(socket.log(), format!("sent|{why}"));
        socket.sent();
        assert_eq!(socket.id, id, "no other connection opens");
    }
}

#[test]
fn sibling_login_withdraws_a_message_before_the_host_takes_it() {
    let mut socket = Socket::new(false);
    let app = crate::ExactApp::new(contract::compile(APP).unwrap());
    socket.host.engine.attach_app(app.clone(), true, || {});
    socket.input(StreamInput::Open(101, ""));
    let engine = &mut socket.host.engine;
    assert!(engine.take_work().is_empty());
    assert_eq!(engine.calls.live.open[&socket.id].sends.under_way.len(), 1);
    app.broadcast_fence(99, "/".into());
    assert!(engine.sync_auth_fence());
    assert!(!engine
        .take_stream_commands()
        .iter()
        .any(|cmd| matches!(cmd, StreamCommand::Send(..))));
    assert!(!engine.calls.live.open.contains_key(&socket.id));
    assert_eq!(socket.log(), "Login changed|");
}
