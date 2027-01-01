//! Library-owned WebSockets for compiled app libraries (LLP 1279 step 5b, P11, P12).
//!
//! Enforces `net.websocket` grants, header/subprotocol/close-code validation, and literal
//! private/metadata IP checks through [`exact_service_sockets`], and manages one platform
//! [`AsyncWebSocketClient`] per opened library with no fixed socket count cap.

use exact_library_carrier::{abi, Replies, ServiceOp, WsEventWire};
use exact_service_authority::CapSecSession;
use exact_service_sockets::{
    admit_websocket, validate_close, AsyncWebSocketClient, WsEvent, WsFrame, WsMessageKind,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

/// Creates one asynchronous WebSocket client for one opened library.
pub type MakeSocketClient = dyn Fn() -> Result<Arc<dyn AsyncWebSocketClient>, String> + Send + Sync;

/// Cancels and closes every open WebSocket and drops per-opening clients when the session ends.
pub struct SocketCloses(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    closed: bool,
    closed_openings: BTreeSet<u64>,
    clients: BTreeMap<u64, Arc<dyn AsyncWebSocketClient>>,
    active: BTreeMap<(u64, u64), Arc<dyn AsyncWebSocketClient>>,
}

impl Drop for SocketCloses {
    fn drop(&mut self) {
        let (active, clients) = {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            (
                std::mem::take(&mut state.active),
                std::mem::take(&mut state.clients),
            )
        };
        for ((_, socket_id), client) in active {
            client.drop_socket(socket_id);
        }
        drop(clients);
    }
}

pub struct SocketsBackend {
    session: CapSecSession,
    make_client: Arc<MakeSocketClient>,
    replies: Replies,
    state: Arc<Mutex<State>>,
}

fn message(frame: WsFrame) -> (u8, Option<exact_library_carrier::Table>) {
    let kind = match frame.kind {
        WsMessageKind::Text => abi::ws_kind::TEXT,
        WsMessageKind::Binary => abi::ws_kind::BINARY,
        WsMessageKind::Ping => abi::ws_kind::PING,
        WsMessageKind::Pong => abi::ws_kind::PONG,
    };
    let payload =
        (!frame.payload.is_empty()).then(|| exact_library_carrier::Table::from_vec(frame.payload));
    (kind, payload)
}

impl SocketsBackend {
    pub fn validate_grants(grants: &str) -> Result<(), String> {
        let ws_lines: Vec<_> = grants
            .lines()
            .filter(|line| line.split_whitespace().next() == Some("net.websocket"))
            .collect();
        let policy = exact_grants::policy::AppGrantPolicy {
            app: exact_grants::GrantSet::parse(&ws_lines.join("\n"))?,
            ..exact_grants::policy::AppGrantPolicy::empty()
        };
        policy
            .resolve(&Default::default())
            .map(|_| ())
            .map_err(|why| why.join("; "))
    }

    pub fn new(
        grants: &str,
        make_client: Arc<MakeSocketClient>,
        replies: Replies,
    ) -> Result<(Self, SocketCloses), String> {
        let ws_lines: Vec<_> = grants
            .lines()
            .filter(|line| line.split_whitespace().next() == Some("net.websocket"))
            .collect();
        let policy = exact_grants::policy::AppGrantPolicy {
            app: exact_grants::GrantSet::parse(&ws_lines.join("\n"))?,
            ..exact_grants::policy::AppGrantPolicy::empty()
        };
        let policy = policy.resolve(&Default::default());
        let session = CapSecSession::new(Arc::new(policy.map_err(|why| why.join("; "))?));
        let state = Arc::<Mutex<State>>::default();
        let closes = SocketCloses(state.clone());
        Ok((
            Self {
                session,
                make_client,
                replies,
                state,
            },
            closes,
        ))
    }

    pub fn handle_op(&mut self, op: ServiceOp) {
        match op {
            ServiceOp::WsConnect {
                opening,
                socket,
                req,
                ..
            } => {
                let admitted = match admit_websocket(
                    &self.session,
                    exact_grants::policy::APP_PRINCIPAL,
                    &req.url,
                    req.headers,
                    req.protocols,
                ) {
                    Ok(a) => a,
                    Err(err) => {
                        let fail = err.to_failure();
                        self.replies.push_ws(
                            opening,
                            socket,
                            WsEventWire::Failed {
                                kind: fail.kind as u8,
                                reason: fail.message,
                                status: fail.status,
                                headers: fail.headers,
                            },
                        );
                        return;
                    }
                };
                let existing = {
                    let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    if state.closed || state.closed_openings.contains(&opening) {
                        return;
                    }
                    state.clients.get(&opening).cloned()
                };
                let client = match existing {
                    Some(c) => c,
                    None => match (self.make_client)() {
                        Ok(c) => c,
                        Err(why) => {
                            self.replies.push_ws(
                                opening,
                                socket,
                                WsEventWire::Failed {
                                    kind: abi::net_error_kind::OTHER,
                                    reason: why,
                                    status: None,
                                    headers: Vec::new(),
                                },
                            );
                            return;
                        }
                    },
                };
                let chosen = {
                    let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    if state.closed || state.closed_openings.contains(&opening) {
                        return;
                    }
                    let chosen = state.clients.entry(opening).or_insert(client).clone();
                    state.active.insert((opening, socket), chosen.clone());
                    chosen
                };
                let replies = self.replies.clone();
                let shared_state = self.state.clone();
                let (open_req, _lease) = admitted.into_parts();
                chosen.connect(
                    socket,
                    open_req,
                    Arc::new(move |event| {
                        let _keep_lease_alive = &_lease;
                        let wire = match event {
                            WsEvent::Opened(o) => WsEventWire::Opened {
                                protocol: o.protocol,
                                headers: o.headers,
                            },
                            WsEvent::Message(frame) => {
                                let (kind, payload) = message(frame);
                                WsEventWire::Message { kind, payload }
                            }
                            WsEvent::Packed(bytes) => WsEventWire::Message {
                                kind: 0,
                                payload: Some(exact_library_carrier::Table::from_vec(bytes)),
                            },
                            WsEvent::Messages(frames) => {
                                WsEventWire::Messages(frames.into_iter().map(message).collect())
                            }
                            WsEvent::Sent { seq, ok, reason } => {
                                WsEventWire::Sent { seq, ok, reason }
                            }
                            WsEvent::Closed {
                                code,
                                reason,
                                clean,
                            } => {
                                shared_state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .active
                                    .remove(&(opening, socket));
                                WsEventWire::Closed {
                                    code,
                                    reason,
                                    clean,
                                }
                            }
                            WsEvent::Failed(failure) => {
                                shared_state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .active
                                    .remove(&(opening, socket));
                                WsEventWire::Failed {
                                    kind: failure.kind as u8,
                                    reason: failure.message,
                                    status: failure.status,
                                    headers: failure.headers,
                                }
                            }
                        };
                        replies.push_ws(opening, socket, wire);
                    }),
                );
            }
            ServiceOp::WsSend {
                opening,
                socket,
                seq,
                kind,
                payload,
            } => {
                let msg_kind = match kind {
                    abi::ws_kind::TEXT => WsMessageKind::Text,
                    abi::ws_kind::BINARY => WsMessageKind::Binary,
                    abi::ws_kind::PING => WsMessageKind::Ping,
                    abi::ws_kind::PONG => WsMessageKind::Pong,
                    _ => {
                        self.replies.push_ws(
                            opening,
                            socket,
                            WsEventWire::Sent {
                                seq,
                                ok: false,
                                reason: format!("invalid WebSocket frame kind {kind}"),
                            },
                        );
                        return;
                    }
                };
                let client = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active
                    .get(&(opening, socket))
                    .cloned();
                let Some(client) = client else {
                    self.replies.push_ws(
                        opening,
                        socket,
                        WsEventWire::Sent {
                            seq,
                            ok: false,
                            reason: "WebSocket is closed".into(),
                        },
                    );
                    return;
                };
                let bytes = payload.map_or_else(Vec::new, |t| t.bytes().to_vec());
                if matches!(msg_kind, WsMessageKind::Ping | WsMessageKind::Pong)
                    && bytes.len() > 125
                {
                    self.replies.push_ws(
                        opening,
                        socket,
                        WsEventWire::Sent {
                            seq,
                            ok: false,
                            reason: "WebSocket control frame payload exceeds 125 bytes".into(),
                        },
                    );
                    return;
                }
                if msg_kind == WsMessageKind::Text && std::str::from_utf8(&bytes).is_err() {
                    self.replies.push_ws(
                        opening,
                        socket,
                        WsEventWire::Sent {
                            seq,
                            ok: false,
                            reason: "WebSocket text frame is not valid UTF-8".into(),
                        },
                    );
                    return;
                }
                client.send(
                    socket,
                    seq,
                    WsFrame {
                        kind: msg_kind,
                        payload: bytes,
                    },
                );
            }
            ServiceOp::WsRead {
                opening,
                socket,
                credits,
            } => {
                let client = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active
                    .get(&(opening, socket))
                    .cloned();
                if let Some(client) = client {
                    match credits {
                        None => client.read_batch(socket),
                        Some(0) => {}
                        Some(count) => client.read(socket, count),
                    }
                }
            }
            ServiceOp::WsClose {
                opening,
                socket,
                code,
                reason,
            } => {
                if let Err(err) = validate_close(code, &reason) {
                    let removed = self
                        .state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .active
                        .remove(&(opening, socket));
                    if let Some(client) = removed {
                        client.drop_socket(socket);
                    }
                    let fail = err.to_failure();
                    self.replies.push_ws(
                        opening,
                        socket,
                        WsEventWire::Failed {
                            kind: fail.kind as u8,
                            reason: fail.message,
                            status: fail.status,
                            headers: fail.headers,
                        },
                    );
                    return;
                }
                let client = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active
                    .get(&(opening, socket))
                    .cloned();
                if let Some(client) = client {
                    client.close(socket, code, reason);
                }
            }
            _ => {}
        }
    }

    pub fn close_opening(&mut self, opening: u64) {
        let (dropped_sockets, client) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed_openings.insert(opening);
            let dropped: Vec<_> = state
                .active
                .extract_if(.., |(op, _), _| *op == opening)
                .map(|((_, id), c)| (id, c))
                .collect();
            let client = state.clients.remove(&opening);
            (dropped, client)
        };
        for (id, c) in dropped_sockets {
            c.drop_socket(id);
        }
        drop(client);
    }
}

impl crate::services::SocketBackend for SocketsBackend {
    fn handle(&mut self, op: ServiceOp) {
        self.handle_op(op);
    }

    fn close_opening(&mut self, opening: u64) {
        SocketsBackend::close_opening(self, opening);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::ServiceBundle;
    use exact_library_carrier::{abi, AnswerValue, Carrier, Library};
    use exact_service_sockets::{OnWsEvent, SocketOpenRequest, WsOpened};
    use std::cell::RefCell;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };

    #[derive(Default)]
    struct MockWsState {
        connected: Mutex<BTreeMap<u64, (SocketOpenRequest, OnWsEvent)>>,
        credits: Mutex<BTreeMap<u64, u32>>,
        sent: Mutex<Vec<(u64, WsFrame)>>,
        dropped: AtomicUsize,
    }

    struct MockWsClient(Arc<MockWsState>);

    impl AsyncWebSocketClient for MockWsClient {
        fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
            self.0.connected.lock().unwrap().insert(id, (req, on_event));
        }

        fn send(&self, id: u64, seq: u64, frame: WsFrame) {
            self.0.sent.lock().unwrap().push((id, frame));
            if let Some((_, ev)) = self.0.connected.lock().unwrap().get(&id) {
                ev(WsEvent::Sent {
                    seq,
                    ok: true,
                    reason: String::new(),
                });
            }
        }

        fn read_batch(&self, id: u64) {
            self.read(id, 1);
        }

        fn read(&self, id: u64, credits: u32) {
            *self.0.credits.lock().unwrap().entry(id).or_default() += credits;
        }

        fn close(&self, id: u64, code: u16, reason: String) {
            if let Some((_, ev)) = self.0.connected.lock().unwrap().remove(&id) {
                ev(WsEvent::Closed {
                    code,
                    reason,
                    clean: true,
                });
            }
        }

        fn drop_socket(&self, id: u64) {
            self.0.dropped.fetch_add(1, Ordering::SeqCst);
            self.0.connected.lock().unwrap().remove(&id);
        }
    }

    #[test]
    fn one_read_delivers_a_burst_in_one_library_turn() {
        use exact_app::__private::{Answering, App, RawTable, Value};
        use exact_library_carrier::{ClockSample, Request, Services, Token};

        // More messages than the carrier's normal yield interval.
        const COUNT: u32 = 10_000;

        #[derive(Default)]
        struct Reader;
        impl App for Reader {
            fn call(
                self: std::rc::Rc<Self>,
                _: &str,
                _: Vec<Value>,
                _: Vec<RawTable>,
            ) -> Answering {
                Box::pin(async {
                    let socket = exact_app::socket::connect("wss://chat.example.test/live").await?;
                    for number in 0..COUNT {
                        assert_eq!(
                            socket.recv().await?,
                            Some(exact_app::socket::Message::Text(number.to_string()))
                        );
                    }
                    socket.close(1000, "").await?;
                    Ok(Value::Unit.into())
                })
            }
        }

        struct Peer {
            backend: SocketsBackend,
            state: Arc<MockWsState>,
            turn: usize,
            read: Option<usize>,
        }
        impl Services for Peer {
            fn send(&mut self, _: Token, _: Request) {
                unreachable!()
            }
            fn stop(&mut self, _: Token) {
                unreachable!()
            }
            fn close_opening(&mut self, opening: u64) {
                self.backend.close_opening(opening);
            }

            // The carrier samples the host clock once per call of the library.
            fn clock(&mut self) -> Option<ClockSample> {
                self.turn += 1;
                None
            }

            fn service(&mut self, op: ServiceOp) {
                let (id, event) = match &op {
                    ServiceOp::WsConnect { socket, .. } => (
                        *socket,
                        WsEvent::Opened(WsOpened {
                            protocol: String::new(),
                            headers: vec![],
                        }),
                    ),
                    ServiceOp::WsRead {
                        socket, credits, ..
                    } => {
                        assert_eq!(*credits, None);
                        assert_eq!(
                            self.read.replace(self.turn),
                            None,
                            "one grant for the burst"
                        );
                        let mut bytes = Vec::new();
                        for n in 0..COUNT {
                            let text = n.to_string();
                            bytes.push(abi::ws_kind::TEXT);
                            bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
                            bytes.extend_from_slice(text.as_bytes());
                        }
                        (*socket, WsEvent::Packed(bytes))
                    }
                    ServiceOp::WsClose { .. } => {
                        assert_eq!(self.turn, self.read.unwrap() + 1);
                        return self.backend.handle_op(op);
                    }
                    _ => unreachable!(),
                };
                self.backend.handle_op(op);
                let sink = self.state.connected.lock().unwrap()[&id].1.clone();
                sink(event);
            }
        }
        static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
        let lib = LIB.get_or_init(|| {
            exact_app::__private::library::<Reader>(exact_app::__private::exports(&["read"]), &[])
        });
        let mut held = None;
        let carrier = Carrier::start(unsafe { Library::new(lib) }.unwrap(), |replies| {
            let state = Arc::new(MockWsState::default());
            let client = state.clone();
            let (backend, closes) = SocketsBackend::new(
                "net.websocket wss://chat.example.test",
                Arc::new(move || Ok(Arc::new(MockWsClient(client.clone())))),
                replies,
            )
            .unwrap();
            held = Some(closes);
            Peer {
                backend,
                state,
                turn: 0,
                read: None,
            }
        });
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "read",
            exact_plan::Value::list(vec![]).to_bytes(),
            vec![],
            move |answer| {
                tx.send(answer).unwrap();
            },
        );
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap();
        carrier.close();
    }

    #[test]
    fn websocket_outlives_opening_call_enforces_grants_and_credit_backpressure() {
        let ws_state = Arc::new(MockWsState::default());
        let st = ws_state.clone();
        let make_ws: Arc<MakeSocketClient> =
            Arc::new(move || Ok(Arc::new(MockWsClient(st.clone()))));

        #[derive(Default)]
        struct WsApp {
            kept: RefCell<Option<exact_app::socket::Socket>>,
        }
        impl exact_app::__private::App for WsApp {
            fn call(
                self: std::rc::Rc<Self>,
                source: &str,
                _: Vec<exact_app::__private::Value>,
                _: Vec<exact_app::__private::RawTable>,
            ) -> exact_app::__private::Answering {
                let source = source.to_owned();
                Box::pin(async move {
                    match source.as_str() {
                        "denied" => {
                            let err = exact_app::socket::connect("wss://evil.example.test/ws")
                                .await
                                .err()
                                .unwrap();
                            Ok(exact_app::__private::Value::Text(err.message().to_owned()).into())
                        }
                        "open" => {
                            let sock = exact_app::socket::connect("wss://chat.example.test/live")
                                .header("X-Auth", "tok")
                                .protocol("chat.v1")
                                .await?;
                            let proto = sock.protocol().to_owned();
                            *self.kept.borrow_mut() = Some(sock);
                            Ok(exact_app::__private::Value::Text(proto).into())
                        }
                        "open and wait" => {
                            let sock =
                                exact_app::socket::connect("wss://chat.example.test/live").await?;
                            sock.send_text("kept").await?;
                            *self.kept.borrow_mut() = Some(sock);
                            std::future::pending::<()>().await;
                            Ok(exact_app::__private::Value::Unit.into())
                        }
                        "two readers" => {
                            let sock =
                                exact_app::socket::connect("wss://chat.example.test/live").await?;
                            let sock = std::rc::Rc::new(sock);
                            let other = sock.clone();
                            let (tx, mut rx) = exact_app::channel(1);
                            exact_app::spawn(async move {
                                let _ = tx.send(other.recv().await).await;
                            });
                            let second = sock.recv().await?.unwrap();
                            let first = rx.recv().await.unwrap()?.unwrap();
                            Ok(
                                exact_app::__private::Value::Text(format!("{first:?}{second:?}"))
                                    .into(),
                            )
                        }
                        "exchange" => {
                            let sock = self.kept.borrow_mut().take().unwrap();
                            sock.send_text("hi").await?;
                            sock.send_binary(vec![1, 2, 3]).await?;
                            sock.ping(b"p".to_vec()).await?;
                            sock.flush().await?;
                            let m1 = sock.recv().await?.unwrap();
                            let info = sock.close(4001, "done").await?;
                            Ok(exact_app::__private::Value::Text(format!(
                                "{m1:?}:{}:{}",
                                info.code, info.reason
                            ))
                            .into())
                        }
                        _ => Err(exact_app::Error::code("E_UNKNOWN", source)),
                    }
                })
            }
        }
        static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
        let lib = LIB.get_or_init(|| {
            exact_app::__private::library::<WsApp>(
                exact_app::__private::exports(&[
                    "denied",
                    "open",
                    "open and wait",
                    "two readers",
                    "exchange",
                ]),
                &[],
            )
        });
        let library = unsafe { Library::new(lib) }.unwrap();
        let mut ws_closes = None;
        let carrier = Carrier::start(library, |replies| {
            let (backend, closes) = SocketsBackend::new(
                "net.websocket wss://chat.example.test",
                make_ws,
                replies.clone(),
            )
            .unwrap();
            ws_closes = Some(closes);
            ServiceBundle::new(crate::NoNetwork(replies.clone()), replies).with_sockets(backend)
        });

        // 1. Ungranted origin is refused before touching the transport.
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "denied",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        let AnswerValue::Bytes(bytes) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("bytes");
        };
        let denied_msg = exact_plan::Value::from_bytes(&bytes).unwrap();
        assert!(
            denied_msg.as_str().unwrap().contains("denied"),
            "{denied_msg:?}"
        );
        assert!(ws_state.connected.lock().unwrap().is_empty());

        // 2. Open socket in one call and verify it outlives that call!
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "open",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while ws_state.connected.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (sock_id, req, on_ev) = {
            let map = ws_state.connected.lock().unwrap();
            let (&id, (req, ev)) = map.iter().next().unwrap();
            (id, req.clone(), ev.clone())
        };
        assert_eq!(req.headers, vec![("X-Auth".into(), "tok".into())]);
        assert_eq!(req.protocols, vec!["chat.v1".to_owned()]);
        // Zero credits granted before anyone calls recv()!
        assert_eq!(
            ws_state
                .credits
                .lock()
                .unwrap()
                .get(&sock_id)
                .copied()
                .unwrap_or(0),
            0
        );
        on_ev(WsEvent::Opened(WsOpened {
            protocol: "chat.v1".into(),
            headers: Vec::new(),
        }));
        let AnswerValue::Bytes(bytes) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("bytes");
        };
        assert_eq!(
            exact_plan::Value::from_bytes(&bytes).unwrap(),
            exact_plan::Value::str("chat.v1")
        );

        // 3. Second call uses the kept socket: sends text/binary/ping, pulls 1 credit, closes with 4001.
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "exchange",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        while ws_state
            .credits
            .lock()
            .unwrap()
            .get(&sock_id)
            .copied()
            .unwrap_or(0)
            < 1
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Slow reader starts at exactly 1 credit!
        assert_eq!(ws_state.credits.lock().unwrap()[&sock_id], 1);
        on_ev(WsEvent::Message(WsFrame {
            kind: WsMessageKind::Text,
            payload: b"welcome".to_vec(),
        }));
        let AnswerValue::Bytes(bytes) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("bytes");
        };
        assert_eq!(
            exact_plan::Value::from_bytes(&bytes).unwrap(),
            exact_plan::Value::str("Text(\"welcome\"):4001:done")
        );
        assert_eq!(ws_state.sent.lock().unwrap().len(), 3);

        // 4. A socket that is already open outlives a call dropped while it still runs.
        let waiting = carrier.ask(
            "open and wait",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            |_| {},
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while ws_state.connected.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (sock_id, on_ev) = {
            let map = ws_state.connected.lock().unwrap();
            let (&id, (_, ev)) = map.iter().next().unwrap();
            (id, ev.clone())
        };
        on_ev(WsEvent::Opened(WsOpened {
            protocol: String::new(),
            headers: Vec::new(),
        }));
        while ws_state.sent.lock().unwrap().len() < 4 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        carrier.drop_call(waiting);
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "exchange",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        while ws_state.credits.lock().unwrap().get(&sock_id).is_none() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        on_ev(WsEvent::Message(WsFrame {
            kind: WsMessageKind::Text,
            payload: b"still here".to_vec(),
        }));
        let AnswerValue::Bytes(bytes) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("bytes");
        };
        assert_eq!(
            exact_plan::Value::from_bytes(&bytes).unwrap(),
            exact_plan::Value::str("Text(\"still here\"):4001:done")
        );

        // 5. A socket that is still connecting ends with its call, and the host hears so.
        let connecting = carrier.ask(
            "open and wait",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            |_| {},
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while ws_state.connected.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        carrier.drop_call(connecting);
        while !ws_state.connected.lock().unwrap().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "the host still connects a socket that nobody waits for"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        // 6. Two tasks that read one socket each get a message.
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "two readers",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        while ws_state.connected.lock().unwrap().is_empty() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (sock_id, on_ev) = {
            let map = ws_state.connected.lock().unwrap();
            let (&id, (_, ev)) = map.iter().next().unwrap();
            (id, ev.clone())
        };
        on_ev(WsEvent::Opened(WsOpened {
            protocol: String::new(),
            headers: Vec::new(),
        }));
        for (at, text) in ["one", "two"].into_iter().enumerate() {
            while (ws_state.credits.lock().unwrap().get(&sock_id).copied()).unwrap_or(0)
                <= at as u32
            {
                assert!(
                    std::time::Instant::now() < deadline,
                    "no credit for `{text}`"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            on_ev(WsEvent::Message(WsFrame {
                kind: WsMessageKind::Text,
                payload: text.as_bytes().to_vec(),
            }));
        }
        let AnswerValue::Bytes(bytes) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("bytes");
        };
        let read = exact_plan::Value::from_bytes(&bytes).unwrap();
        let read = read.as_str().unwrap();
        assert!(read.contains("one") && read.contains("two"), "{read}");

        drop(ws_closes);
        carrier.close();
    }
}
