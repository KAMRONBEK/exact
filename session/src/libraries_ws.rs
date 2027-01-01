//! Credit-gated hostless `exact test` WebSockets reusing `answer socket` / `expect sent`
//! (LLP 1279 step 5b, P12).

use crate::scripts::sockets::Schedule;
use crate::test_faults::Faults;
use contract_syntax::StreamEvent;
use exact_js_ibex::actor::sockets::SocketMessage;
use exact_service_sockets::{
    AsyncWebSocketClient, OnWsEvent, SocketOpenRequest, WsErrorKind, WsEvent, WsFailure, WsFrame,
    WsMessageKind, WsOpened,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type WsKey = (u64, u64);

enum WsCmd {
    Connect {
        caller: (usize, u64),
        key: WsKey,
        req: SocketOpenRequest,
        on_event: OnWsEvent,
    },
    Send {
        key: WsKey,
        seq: u64,
        frame: WsFrame,
    },
    Read {
        key: WsKey,
        credits: u32,
    },
    Close {
        key: WsKey,
        code: u16,
        reason: String,
    },
    Drop {
        key: WsKey,
    },
}

struct TestWsConn {
    caller: (usize, u64),
    url: String,
    schedule: Arc<Schedule>,
    start_ms: f64,
    next: usize,
    credits: u32,
    pongs: VecDeque<Vec<u8>>,
    on_event: OnWsEvent,
}

#[derive(Default)]
pub(crate) struct TestWsHub {
    next_client: u64,
    cmds: VecDeque<WsCmd>,
    open: BTreeMap<WsKey, TestWsConn>,
}

impl TestWsHub {
    pub fn alloc_client_id(&mut self) -> u64 {
        self.next_client += 1;
        self.next_client
    }

    pub fn clear(&mut self) {
        self.cmds.clear();
        self.open.clear();
    }

    pub fn has_pending(&self, now_ms: f64) -> bool {
        if !self.cmds.is_empty() {
            return true;
        }
        self.open.values().any(|c| {
            if c.credits > 0 && !c.pongs.is_empty() {
                return true;
            }
            let Some((at, ev)) = c.schedule.events.get(c.next) else {
                return false;
            };
            let due = c.start_ms + f64::from(*at) <= now_ms;
            due && (c.credits > 0 || !matches!(ev, StreamEvent::Value(_)))
        })
    }

    pub fn parked_call_ids(&self, now_ms: f64) -> impl Iterator<Item = (usize, u64)> + '_ {
        self.open
            .values()
            .filter(move |c| {
                c.credits > 0
                    && match c.schedule.events.get(c.next) {
                        Some((at, _)) => c.start_ms + f64::from(*at) > now_ms,
                        None => true,
                    }
            })
            .map(|c| c.caller)
    }

    pub fn next_deadline_ms(&self) -> Option<f64> {
        self.open
            .values()
            .filter_map(|c| {
                let (at, ev) = c.schedule.events.get(c.next)?;
                if c.credits == 0 && matches!(ev, StreamEvent::Value(_)) {
                    return None;
                }
                Some(c.start_ms + f64::from(*at))
            })
            .reduce(f64::min)
    }

    pub fn advance(&mut self, now_ms: f64, faults: Option<&Faults>) -> Vec<(OnWsEvent, WsEvent)> {
        let mut out = Vec::new();
        while let Some(cmd) = self.cmds.pop_front() {
            match cmd {
                WsCmd::Connect {
                    caller,
                    key,
                    req,
                    on_event,
                } => {
                    let found = faults.and_then(|f| f.lock().servers.schedule(&req.url).cloned());
                    let url = &req.url;
                    let found = match found {
                        Some(s) if s.deployment.is_some() => Err(format!(
                            "`with convex` answers only sockets that app.ts opens. Give {url} a schedule of messages."
                        )),
                        Some(schedule) => Ok(schedule),
                        None => Err(format!("No server for {url}. Add `answer socket`.")),
                    };
                    let schedule = match found {
                        Ok(schedule) => schedule,
                        Err(why) => {
                            if let Some(f) = faults {
                                f.lock().error(why.clone());
                            }
                            out.push((
                                on_event,
                                WsEvent::Failed(WsFailure::new(WsErrorKind::NoConnection, why)),
                            ));
                            continue;
                        }
                    };
                    let protocol = req.protocols.into_iter().next().unwrap_or_default();
                    self.open.insert(
                        key,
                        TestWsConn {
                            caller,
                            url: req.url,
                            schedule,
                            start_ms: now_ms,
                            next: 0,
                            credits: 0,
                            pongs: VecDeque::new(),
                            on_event: on_event.clone(),
                        },
                    );
                    out.push((
                        on_event,
                        WsEvent::Opened(WsOpened {
                            protocol,
                            headers: Vec::new(),
                        }),
                    ));
                }
                WsCmd::Send { key, seq, frame } => {
                    let Some(conn) = self.open.get_mut(&key) else {
                        continue;
                    };
                    match frame.kind {
                        WsMessageKind::Text => match String::from_utf8(frame.payload) {
                            Ok(text) => {
                                if let Some(f) = faults {
                                    f.lock()
                                        .servers
                                        .record_sent(conn.url.clone(), SocketMessage::Text(text));
                                }
                            }
                            Err(_) => {
                                out.push((
                                    conn.on_event.clone(),
                                    WsEvent::Sent {
                                        seq,
                                        ok: false,
                                        reason: "WebSocket text payload is not valid UTF-8".into(),
                                    },
                                ));
                                continue;
                            }
                        },
                        WsMessageKind::Binary => {
                            if let Some(f) = faults {
                                f.lock().servers.record_sent(
                                    conn.url.clone(),
                                    SocketMessage::Binary(frame.payload),
                                );
                            }
                        }
                        WsMessageKind::Ping => {
                            conn.pongs.push_back(frame.payload);
                        }
                        WsMessageKind::Pong => {}
                    }
                    out.push((
                        conn.on_event.clone(),
                        WsEvent::Sent {
                            seq,
                            ok: true,
                            reason: String::new(),
                        },
                    ));
                }
                WsCmd::Read { key, credits } => {
                    if let Some(conn) = self.open.get_mut(&key) {
                        conn.credits = conn.credits.saturating_add(credits);
                    }
                }
                WsCmd::Close { key, code, reason } => {
                    if let Some(conn) = self.open.remove(&key) {
                        out.push((
                            conn.on_event,
                            WsEvent::Closed {
                                code,
                                reason,
                                clean: true,
                            },
                        ));
                    }
                }
                WsCmd::Drop { key } => {
                    self.open.remove(&key);
                }
            }
        }

        // Adopt updated schedules armed mid-test, matching `scripts/sockets.rs`.
        if let Some(faults) = faults {
            let table = faults.lock();
            for conn in self.open.values_mut() {
                if let Some(given) = table.servers.schedule(&conn.url) {
                    if !Arc::ptr_eq(given, &conn.schedule) {
                        conn.schedule = given.clone();
                        conn.start_ms = now_ms;
                        conn.next = 0;
                    }
                }
            }
        }

        let mut closed = Vec::new();
        for (&key, conn) in &mut self.open {
            while conn.credits > 0 {
                let Some(pong) = conn.pongs.pop_front() else {
                    break;
                };
                conn.credits -= 1;
                out.push((
                    conn.on_event.clone(),
                    WsEvent::Message(WsFrame {
                        kind: WsMessageKind::Pong,
                        payload: pong,
                    }),
                ));
            }
            while let Some((at, ev)) = conn.schedule.events.get(conn.next) {
                if conn.start_ms + f64::from(*at) > now_ms {
                    break;
                }
                match ev {
                    StreamEvent::Value(text) => {
                        if conn.credits == 0 {
                            break;
                        }
                        conn.credits -= 1;
                        conn.next += 1;
                        out.push((
                            conn.on_event.clone(),
                            WsEvent::Message(WsFrame {
                                kind: WsMessageKind::Text,
                                payload: text.as_bytes().to_vec(),
                            }),
                        ));
                    }
                    StreamEvent::Close => {
                        if !conn.pongs.is_empty() {
                            break;
                        }
                        conn.next = conn.schedule.events.len();
                        out.push((
                            conn.on_event.clone(),
                            WsEvent::Closed {
                                code: conn.schedule.code,
                                reason: String::new(),
                                clean: true,
                            },
                        ));
                        closed.push(key);
                        break;
                    }
                    StreamEvent::Error => {
                        conn.next = conn.schedule.events.len();
                        out.push((
                            conn.on_event.clone(),
                            WsEvent::Failed(WsFailure::new(
                                WsErrorKind::NoConnection,
                                "The server dropped the connection",
                            )),
                        ));
                        closed.push(key);
                        break;
                    }
                }
            }
        }
        for key in closed {
            self.open.remove(&key);
        }
        out
    }
}

pub(crate) struct TestWsClient {
    pub owner: usize,
    pub connecting: Arc<AtomicU64>,
    pub client_id: u64,
    pub hub: Arc<Mutex<TestWsHub>>,
    pub owned: Mutex<BTreeSet<u64>>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl AsyncWebSocketClient for TestWsClient {
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent) {
        self.owned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id);
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cmds
            .push_back(WsCmd::Connect {
                caller: (self.owner, self.connecting.load(Ordering::Relaxed)),
                key: (self.client_id, id),
                req,
                on_event,
            });
        (self.wake)();
    }

    fn send(&self, id: u64, seq: u64, frame: WsFrame) {
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cmds
            .push_back(WsCmd::Send {
                key: (self.client_id, id),
                seq,
                frame,
            });
        (self.wake)();
    }

    fn read_batch(&self, id: u64) {
        self.read(id, 1);
    }

    fn read(&self, id: u64, credits: u32) {
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cmds
            .push_back(WsCmd::Read {
                key: (self.client_id, id),
                credits,
            });
        (self.wake)();
    }

    fn close(&self, id: u64, code: u16, reason: String) {
        self.owned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cmds
            .push_back(WsCmd::Close {
                key: (self.client_id, id),
                code,
                reason,
            });
        (self.wake)();
    }

    fn drop_socket(&self, id: u64) {
        self.owned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cmds
            .push_back(WsCmd::Drop {
                key: (self.client_id, id),
            });
        (self.wake)();
    }
}

impl Drop for TestWsClient {
    fn drop(&mut self) {
        let ids = std::mem::take(&mut *self.owned.lock().unwrap_or_else(|e| e.into_inner()));
        let cid = self.client_id;
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        for id in ids {
            hub.open.remove(&(cid, id));
        }
        hub.cmds.retain(|cmd| match cmd {
            WsCmd::Connect { key, .. }
            | WsCmd::Send { key, .. }
            | WsCmd::Read { key, .. }
            | WsCmd::Close { key, .. }
            | WsCmd::Drop { key } => key.0 != cid,
        });
    }
}

#[test]
fn a_convex_deployment_refuses_a_socket_of_compiled_code() {
    use contract_syntax::{SocketAnswer, Span};
    let (mut hub, faults) = (TestWsHub::default(), Faults::default());
    let deployment = SocketAnswer::Convex("{}".into());
    (faults.lock().servers)
        .arm("wss://a.test/", &deployment, Span::point(1, 1))
        .unwrap();
    let url = "wss://a.test/sync";
    hub.cmds.push_back(WsCmd::Connect {
        caller: (0, 1),
        key: (1, 1),
        req: SocketOpenRequest {
            url: url.into(),
            origin: exact_service_http::Origin::new("wss", "a.test", 443),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        on_event: Arc::new(|_| {}),
    });
    let events = hub.advance(0.0, Some(&faults));
    assert!(matches!(&events[..], [(_, WsEvent::Failed(_))]));
    assert!(faults.lock().errors[0]
        .1
        .contains("only sockets that app.ts opens"));
}
