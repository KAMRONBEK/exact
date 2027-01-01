//! The WebSockets of an actor. The host carries what each one asks, and gives each of its events
//! a turn.
use super::{ActorInstance, IbexActorRuntime, Input};
use crate::capsec::{http_bytes, http_headroom, js_str};
use exact_grants::{origin_of, GrantSet, Operation};
use exact_js_api::RuntimeFault;
use ibex_value::Value;
use ibex_vm::typed_array::alloc_array_buffer_from_box;
use ibex_vm::Vm;
use std::collections::{BTreeMap, VecDeque};

/// The sockets that one actor can have open.
const LIMIT: usize = 8;

/// The longest message in either direction.
pub const MESSAGE_LIMIT: usize = 1 << 20;

/// What a socket holds that the network has not taken yet.
const BUFFER_LIMIT: usize = 16 << 20;

/// The code of a connection that ended without a closing handshake.
/// https://www.rfc-editor.org/rfc/rfc6455#section-7.1.5
pub const ABNORMAL: u16 = 1006;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketMessage {
    Text(String),
    Binary(Vec<u8>),
}

impl SocketMessage {
    pub fn len(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Binary(bytes) => bytes.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What the actor asks of the host for one socket. The grants admit each `Open`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketRequest {
    Open {
        url: String,
        protocols: Vec<String>,
    },
    Send(SocketMessage),
    /// Start the closing handshake. The host answers with `Closed`, unless the actor has ended.
    Close {
        code: u16,
        reason: String,
    },
}

/// What the host heard on one socket. `Closed` or `Failed` comes once, last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketEvent {
    /// The server accepted this subprotocol, or none.
    Open(String),
    Message(SocketMessage),
    /// The network took this many bytes. It is no turn.
    Sent(usize),
    Closed {
        code: u16,
        reason: String,
    },
    /// The connection failed, for this reason.
    Failed(String),
}

#[derive(Default)]
pub(super) struct Sockets {
    grants: GrantSet,
    /// The bytes that the network has not taken, by socket.
    open: BTreeMap<u64, usize>,
    // A failed socket can no longer send, but its close handler can still settle a call.
    close_pending: bool,
    last: u64,
    requests: VecDeque<(u64, SocketRequest)>,
}

impl Sockets {
    pub(super) fn grant(&mut self, lines: &[String]) -> Result<(), String> {
        self.grants = GrantSet::parse(&lines.join("\n"))?;
        Ok(())
    }

    pub(super) fn waiting(&self) -> bool {
        self.close_pending || !self.open.is_empty()
    }

    /// The host closes what it opened for an actor that ended.
    pub(super) fn end(&mut self) {
        for (id, request) in std::mem::take(&mut self.requests) {
            match request {
                SocketRequest::Open { .. } => drop(self.open.remove(&id)),
                // The end of an earlier actor.
                SocketRequest::Close { .. } => self.requests.push_back((id, request)),
                SocketRequest::Send(_) => {}
            }
        }
        for id in std::mem::take(&mut self.open).into_keys() {
            if !self.requests.iter().any(|(closing, _)| *closing == id) {
                let (code, reason) = (1000, String::new());
                self.requests
                    .push_back((id, SocketRequest::Close { code, reason }));
            }
        }
    }

    pub(super) fn call(&mut self, vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, Value> {
        let text = |vm: &Vm, at: usize| {
            let text = args.get(at).and_then(|value| js_str(vm, *value));
            text.map(|text| text.into_owned()).unwrap_or_default()
        };
        if name == "@actor.open" {
            let url = text(vm, 0);
            let granted = origin_of(&url)
                .is_ok_and(|origin| self.grants.permits(&Operation::WebSocket { origin }));
            if !granted {
                return Ok(Value::FALSE);
            }
            if self.open.len() == LIMIT {
                return Err(vm.make_range_error(&format!(
                    "dataActor has {LIMIT} sockets open. Close one before opening another"
                )));
            }
            let protocols = text(vm, 1);
            let protocols = protocols.split(',').filter(|name| !name.is_empty());
            let protocols = protocols.map(str::to_owned).collect();
            self.last += 1;
            self.open.insert(self.last, 0);
            self.requests
                .push_back((self.last, SocketRequest::Open { url, protocols }));
            return Ok(Value::from_f64(self.last as f64));
        }
        let id = args.first().and_then(|id| id.as_f64()).unwrap_or(0.) as u64;
        let Some(&buffered) = self.open.get(&id) else {
            return Ok(Value::from_f64(0.));
        };
        let request = match name {
            "@actor.buffered" => return Ok(Value::from_f64(buffered as f64)),
            "@actor.close" => SocketRequest::Close {
                code: args.get(1).and_then(|code| code.as_f64()).unwrap_or(1000.) as u16,
                reason: text(vm, 2),
            },
            "@actor.send" => {
                let data = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let message = if data.is_string() {
                    SocketMessage::Text(text(vm, 1))
                } else if let Some(bytes) = http_bytes(vm, data) {
                    SocketMessage::Binary(bytes.to_vec())
                } else {
                    return Err(vm.make_type_error("send takes text, an ArrayBuffer or a view"));
                };
                if message.len() > MESSAGE_LIMIT {
                    return Err(vm.make_range_error("A WebSocket message takes at most 1 MiB"));
                }
                if buffered + message.len() > BUFFER_LIMIT {
                    return Err(vm.make_range_error(
                        "16 MiB wait to leave this WebSocket. Read bufferedAmount before you send",
                    ));
                }
                self.open.insert(id, buffered + message.len());
                SocketRequest::Send(message)
            }
            _ => return Err(vm.make_type_error("unknown actor call")),
        };
        self.requests.push_back((id, request));
        Ok(Value::NULL)
    }
}

/// The arguments that the guest's `run` takes for an event.
pub(super) enum Heard {
    Open(String),
    Message(SocketMessage),
    Error(String),
    Close(u16, String),
}

impl Heard {
    /// Push the arguments as roots.
    pub(super) fn push(self, vm: &mut Vm) -> Result<(), RuntimeFault> {
        let full = || RuntimeFault::runtime_error("out of memory");
        let string = |vm: &mut Vm, text: &str| {
            let text = vm.alloc_str(text).map(Value::from_string);
            text.map_err(|_| full())
        };
        let (kind, data, code) = match self {
            Self::Open(protocol) => ("open", string(vm, &protocol)?, 0),
            Self::Message(SocketMessage::Text(text)) => ("message", string(vm, &text)?, 0),
            Self::Message(SocketMessage::Binary(bytes)) => {
                let buffer = alloc_array_buffer_from_box(vm, bytes.into_boxed_slice());
                let buffer = buffer.map_err(|_| full())?;
                ("message", Value::from_object(buffer), 0)
            }
            Self::Error(why) => ("error", string(vm, &why)?, 0),
            Self::Close(code, reason) => ("close", string(vm, &reason)?, code),
        };
        vm.push_root(data);
        let kind = string(vm, kind)?;
        vm.push_root(kind);
        vm.push_root(Value::from_f64(code.into()));
        Ok(())
    }
}

/// Whether the actor has the memory for a message. Running out of it would end the actor.
fn fits(vm: &mut Vm, message: &SocketMessage) -> bool {
    // A character can take two bytes.
    let size = 16 * 1024 + 2 * message.len();
    if size > http_headroom(vm) {
        let _ = vm.collect_major();
    }
    size <= http_headroom(vm)
}

impl IbexActorRuntime {
    /// What the actor asked of its sockets since the last call, also of those it left behind.
    pub fn take_sockets(&mut self) -> Vec<(u64, SocketRequest)> {
        self.sockets.borrow_mut().requests.drain(..).collect()
    }

    /// Give the actor what the host heard on one socket. Returns the instance that ran, or `None`
    /// when no turn did, such as for a socket that ended or belonged to an earlier instance.
    pub fn hear_socket(&mut self, id: u64, mut event: SocketEvent) -> Option<ActorInstance> {
        let mut sockets = self.sockets.borrow_mut();
        let buffered = sockets.open.get_mut(&id)?;
        if let SocketEvent::Sent(bytes) = event {
            *buffered = buffered.saturating_sub(bytes);
            return None;
        }
        if let SocketEvent::Message(message) = &event {
            let engine = self.engine.as_mut()?;
            if !fits(engine.pooled_vm.as_mut()?, message) {
                let (code, reason) = (1009, String::new());
                let close = SocketRequest::Close { code, reason };
                sockets.requests.push_back((id, close));
                event = SocketEvent::Failed("A message exceeds the memory of dataActor".into());
            }
        }
        if matches!(event, SocketEvent::Closed { .. } | SocketEvent::Failed(_)) {
            sockets.open.remove(&id);
            sockets.close_pending = matches!(event, SocketEvent::Failed(_));
        }
        drop(sockets);
        let instance = self.instance();
        let last = match event {
            SocketEvent::Open(protocol) => Heard::Open(protocol),
            SocketEvent::Message(message) => Heard::Message(message),
            SocketEvent::Closed { code, reason } => Heard::Close(code, reason),
            SocketEvent::Failed(why) => {
                self.run_local(Input::Socket(id, Heard::Error(why)));
                self.sockets.borrow_mut().close_pending = false;
                if self.instance != instance {
                    return Some(instance);
                }
                Heard::Close(ABNORMAL, String::new())
            }
            SocketEvent::Sent(_) => return None,
        };
        self.run_local(Input::Socket(id, last));
        Some(instance)
    }
}
