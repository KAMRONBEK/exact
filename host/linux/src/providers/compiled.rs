//! Compiled app-code package bridge over the desktop `Gate` (LLP 1279 step 5c, P11, P12).
//!
//! Routes every compiled-code package call and stream subscription through the exact same
//! `Gate::admit` + `Gate::dispatch` + `ModuleDoor` path as `app.ts`, without linking a JS engine.
use super::{stream::NO_VALUE, Gate};
use crate::{
    answer::{Mail, Mailbox},
    app_code::DesktopPackageHost,
    Answer,
};
use exact_library_session::{
    abi, PackageCallRequest, PackageEvent, PackageReply, PackageSubscribeRequest, Replies,
    ServiceError, ServiceReply, Token,
};
use exact_module_schema::{local::provider_interface, FieldDecl, ModuleSchema, TypeRef};
use exact_plan::Value;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
};

/// Disjoint key namespace for compiled-code package calls (engine uses low integers; script uses
/// bit 63).
const FROM_COMPILED: u64 = 1 << 62;

enum RelayMsg {
    Wake,
    Stop,
}

enum PendingCompiled {
    Call {
        opening: u64,
        req_id: u64,
        token: Token,
        replies: Replies,
    },
    Sub {
        opening: u64,
        sub_id: u64,
        replies: Replies,
    },
}

#[derive(Default)]
struct RelayState {
    by_key: BTreeMap<u64, PendingCompiled>,
    call_keys: BTreeMap<(u64, u64), u64>,
    sub_keys: BTreeMap<(u64, u64), u64>,
}

struct RelayHandle {
    mailbox: Arc<Mailbox>,
    wake: mpsc::Sender<RelayMsg>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        let _ = self.wake.send(RelayMsg::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

pub(super) struct GatePackageHost {
    gate: Arc<Gate>,
    next_key: AtomicU64,
    state: Arc<Mutex<RelayState>>,
    relay: Mutex<Option<RelayHandle>>,
}

impl GatePackageHost {
    pub(super) fn new(gate: Arc<Gate>) -> Self {
        Self {
            gate,
            next_key: AtomicU64::new(0),
            state: Arc::default(),
            relay: Mutex::new(None),
        }
    }

    fn ensure_mailbox(&self) -> Result<Arc<Mailbox>, String> {
        let mut slot = self.relay.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = slot.as_ref() {
            return Ok(handle.mailbox.clone());
        }
        let mailbox = Arc::<Mailbox>::default();
        let (tx, rx) = mpsc::channel();
        let wake = tx.clone();
        mailbox.wake_with(Box::new(move || {
            let _ = wake.send(RelayMsg::Wake);
        }));
        let mb_thread = mailbox.clone();
        let state = self.state.clone();
        let gate = self.gate.clone();
        let handle = thread::Builder::new()
            .name("exact-pkg-relay".into())
            .spawn(move || relay_loop(rx, mb_thread, state, gate))
            .map_err(|e| format!("package relay thread: {e}"))?;
        *slot = Some(RelayHandle {
            mailbox: mailbox.clone(),
            wake: tx,
            thread: Some(handle),
        });
        Ok(mailbox)
    }

    fn decode_args(
        &self,
        export: &super::Export,
        raw: &[u8],
        views: &[exact_library_session::Table],
    ) -> Result<(Vec<Value>, Vec<Vec<u8>>), String> {
        let decoded = Value::from_bytes(raw).map_err(|e| e.to_string())?;
        let takes_raw = super::TAKES_BYTES && !export.bytes.is_empty();
        let (value, given) = if !views.is_empty() && !takes_raw {
            (
                substitute_typed_views(&export.schema, &export.operation, &decoded, views)?,
                Vec::new(),
            )
        } else {
            (decoded, views.iter().map(|t| t.bytes().to_vec()).collect())
        };
        let args = match value {
            Value::List(items) => items.to_vec(),
            Value::Unit => Vec::new(),
            other => vec![other],
        };
        Ok((args, given))
    }
}

impl Drop for GatePackageHost {
    fn drop(&mut self) {
        let keys: Vec<u64> = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.call_keys.clear();
            state.sub_keys.clear();
            let keys = state.by_key.keys().copied().collect();
            state.by_key.clear();
            keys
        };
        for key in keys {
            self.gate.cancel(key);
        }
        *self.relay.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl DesktopPackageHost for GatePackageHost {
    fn call(&self, token: Token, req: PackageCallRequest, replies: &Replies) {
        let interface = provider_interface(&req.package);
        let export = self
            .gate
            .exports
            .values()
            .find(|e| e.package == interface && e.operation == req.operation);
        let Some(export) = export else {
            replies.give_service(
                token,
                ServiceReply::Package(Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    format!(
                        "unknown package operation `{}.{}`",
                        req.package, req.operation
                    ),
                ))),
            );
            return;
        };
        let mailbox = match self.ensure_mailbox() {
            Ok(mb) => mb,
            Err(msg) => {
                replies.give_service(
                    token,
                    ServiceReply::Package(Err(ServiceError::new("E_UNAVAILABLE", msg))),
                );
                return;
            }
        };
        let (args, given) = match self.decode_args(export, &req.args, &req.views) {
            Ok(pair) => pair,
            Err(msg) => {
                replies.give_service(
                    token,
                    ServiceReply::Package(Err(ServiceError::new("E_INVALID", msg))),
                );
                return;
            }
        };
        let key = FROM_COMPILED | (self.next_key.fetch_add(1, Ordering::Relaxed) + 1);
        let opening = token.opening();
        let req_id = token.request_id();
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.call_keys.insert((opening, req_id), key);
            state.by_key.insert(
                key,
                PendingCompiled::Call {
                    opening,
                    req_id,
                    token,
                    replies: replies.clone(),
                },
            );
        }
        let mut answer = Answer::to(key, mailbox);
        // Native desktop code needs no press for OS APIs (only the browser requires user activation).
        answer.activated = true;
        if let Some((package, job)) = self.gate.admit(Some(export), &args, given, answer) {
            self.gate.dispatch(package, job);
        }
    }

    fn stop(&self, token: Token) {
        let key = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let key = state
                .call_keys
                .remove(&(token.opening(), token.request_id()));
            if let Some(k) = key {
                state.by_key.remove(&k);
            }
            key
        };
        if let Some(key) = key {
            self.gate.cancel(key);
        }
    }

    fn subscribe(
        &self,
        opening: u64,
        sub_id: u64,
        req: PackageSubscribeRequest,
        replies: &Replies,
    ) {
        let interface = provider_interface(&req.package);
        let export = self
            .gate
            .exports
            .values()
            .find(|e| e.package == interface && e.operation == req.event && e.stream.is_some());
        let Some(export) = export else {
            replies.push_package_event(
                opening,
                PackageEvent {
                    sub_id,
                    kind: abi::pkg_event::ERROR,
                    payload: Vec::new(),
                    views: Vec::new(),
                    error: Some(ServiceError::new(
                        "E_UNAVAILABLE",
                        format!("unknown package stream `{}.{}`", req.package, req.event),
                    )),
                },
            );
            return;
        };
        let mailbox = match self.ensure_mailbox() {
            Ok(mb) => mb,
            Err(msg) => {
                replies.push_package_event(
                    opening,
                    PackageEvent {
                        sub_id,
                        kind: abi::pkg_event::ERROR,
                        payload: Vec::new(),
                        views: Vec::new(),
                        error: Some(ServiceError::new("E_UNAVAILABLE", msg)),
                    },
                );
                return;
            }
        };
        let (args, given) = match self.decode_args(export, &req.args, &req.views) {
            Ok(pair) => pair,
            Err(msg) => {
                replies.push_package_event(
                    opening,
                    PackageEvent {
                        sub_id,
                        kind: abi::pkg_event::ERROR,
                        payload: Vec::new(),
                        views: Vec::new(),
                        error: Some(ServiceError::new("E_INVALID", msg)),
                    },
                );
                return;
            }
        };
        let key = FROM_COMPILED | (self.next_key.fetch_add(1, Ordering::Relaxed) + 1);
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.sub_keys.insert((opening, sub_id), key);
            state.by_key.insert(
                key,
                PendingCompiled::Sub {
                    opening,
                    sub_id,
                    replies: replies.clone(),
                },
            );
        }
        let mut answer = Answer::to(key, mailbox);
        // Native desktop code needs no press for OS APIs (only the browser requires user activation).
        answer.activated = true;
        if let Some((package, job)) = self.gate.admit(Some(export), &args, given, answer) {
            self.gate.dispatch(package, job);
        }
    }

    fn unsubscribe(&self, opening: u64, sub_id: u64) {
        let key = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let key = state.sub_keys.remove(&(opening, sub_id));
            if let Some(k) = key {
                state.by_key.remove(&k);
            }
            key
        };
        if let Some(key) = key {
            self.gate.cancel(key);
        }
    }

    fn close_opening(&self, opening: u64) {
        let keys: Vec<u64> = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let mut out = Vec::new();
            state.call_keys.retain(|&(op, _), &mut k| {
                if op == opening {
                    out.push(k);
                    false
                } else {
                    true
                }
            });
            state.sub_keys.retain(|&(op, _), &mut k| {
                if op == opening {
                    out.push(k);
                    false
                } else {
                    true
                }
            });
            for k in &out {
                state.by_key.remove(k);
            }
            out
        };
        for key in keys {
            self.gate.cancel(key);
        }
    }
}

fn relay_loop(
    rx: mpsc::Receiver<RelayMsg>,
    mailbox: Arc<Mailbox>,
    state: Arc<Mutex<RelayState>>,
    gate: Arc<Gate>,
) {
    while let Ok(msg) = rx.recv() {
        if matches!(msg, RelayMsg::Stop) {
            break;
        }
        for mail in mailbox.take(true) {
            match mail {
                Mail::Sent(key, line) => {
                    let target = {
                        let guard = state.lock().unwrap_or_else(|e| e.into_inner());
                        match guard.by_key.get(&key) {
                            Some(PendingCompiled::Sub {
                                opening,
                                sub_id,
                                replies,
                            }) => Some((*opening, *sub_id, replies.clone())),
                            _ => None,
                        }
                    };
                    let Some((opening, sub_id, replies)) = target else {
                        continue;
                    };
                    let (_first, values) = line.take();
                    for item in values {
                        match item {
                            Ok(val) => replies.push_package_event(
                                opening,
                                PackageEvent {
                                    sub_id,
                                    kind: abi::pkg_event::ITEM,
                                    payload: val.to_bytes(),
                                    views: Vec::new(),
                                    error: None,
                                },
                            ),
                            Err(msg) => {
                                {
                                    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                                    guard.by_key.remove(&key);
                                    guard.sub_keys.remove(&(opening, sub_id));
                                }
                                gate.cancel(key);
                                replies.push_package_event(
                                    opening,
                                    PackageEvent {
                                        sub_id,
                                        kind: abi::pkg_event::ERROR,
                                        payload: Vec::new(),
                                        views: Vec::new(),
                                        error: Some(ServiceError::new("E_UNAVAILABLE", msg)),
                                    },
                                );
                                break;
                            }
                        }
                    }
                }
                Mail::Called(key, result) => {
                    let entry = {
                        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                        let entry = guard.by_key.remove(&key);
                        match &entry {
                            Some(PendingCompiled::Call {
                                opening, req_id, ..
                            }) => {
                                guard.call_keys.remove(&(*opening, *req_id));
                            }
                            Some(PendingCompiled::Sub {
                                opening, sub_id, ..
                            }) => {
                                guard.sub_keys.remove(&(*opening, *sub_id));
                            }
                            None => {}
                        }
                        entry
                    };
                    match entry {
                        Some(PendingCompiled::Call { token, replies, .. }) => {
                            let reply = match result {
                                Ok(bytes) => Ok(PackageReply {
                                    value: bytes,
                                    views: Vec::new(),
                                }),
                                Err(failure) => {
                                    let code = failure
                                        .source_code
                                        .unwrap_or_else(|| "E_UNAVAILABLE".to_owned());
                                    Err(ServiceError::new(code, failure.message))
                                }
                            };
                            replies.give_service(token, ServiceReply::Package(reply));
                        }
                        Some(PendingCompiled::Sub {
                            opening,
                            sub_id,
                            replies,
                        }) => {
                            let event = match result {
                                Ok(_) => PackageEvent {
                                    sub_id,
                                    kind: abi::pkg_event::END,
                                    payload: Vec::new(),
                                    views: Vec::new(),
                                    error: None,
                                },
                                Err(failure) if failure.message == NO_VALUE => PackageEvent {
                                    sub_id,
                                    kind: abi::pkg_event::END,
                                    payload: Vec::new(),
                                    views: Vec::new(),
                                    error: None,
                                },
                                Err(failure) => {
                                    let code = failure
                                        .source_code
                                        .unwrap_or_else(|| "E_UNAVAILABLE".to_owned());
                                    PackageEvent {
                                        sub_id,
                                        kind: abi::pkg_event::ERROR,
                                        payload: Vec::new(),
                                        views: Vec::new(),
                                        error: Some(ServiceError::new(code, failure.message)),
                                    }
                                }
                            };
                            replies.push_package_event(opening, event);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
    }
}

fn substitute_typed_views(
    schema: &ModuleSchema,
    operation: &str,
    value: &Value,
    views: &[exact_library_session::Table],
) -> Result<Value, String> {
    let op = schema
        .operations
        .iter()
        .find(|op| op.name == operation)
        .ok_or_else(|| format!("unknown module operation `{operation}`"))?;
    let Value::List(items) = value else {
        return Err("expected a module argument list".into());
    };
    let out = items
        .iter()
        .map(|item| substitute_record(schema, &op.args, item, views))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::list(out))
}

fn substitute_record(
    schema: &ModuleSchema,
    fields: &[FieldDecl],
    value: &Value,
    views: &[exact_library_session::Table],
) -> Result<Value, String> {
    let mut sorted: Vec<_> = fields.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let Value::Record(values) = value else {
        return Err("expected a module argument record".into());
    };
    if values.len() != sorted.len() {
        return Err("module argument record field count mismatch".into());
    }
    let out = sorted
        .iter()
        .zip(values.iter())
        .map(|(field, val)| substitute_type(schema, &field.ty, val, views))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::record(out))
}

fn substitute_type(
    schema: &ModuleSchema,
    ty: &TypeRef,
    value: &Value,
    views: &[exact_library_session::Table],
) -> Result<Value, String> {
    use base64::Engine as _;
    match (ty, value) {
        (TypeRef::Option { inner }, Value::Option(Some(inner_val))) => Ok(Value::Option(Some(
            std::rc::Rc::new(substitute_type(schema, inner, inner_val, views)?),
        ))),
        (TypeRef::Bytes { .. }, val) => {
            if let Some(s) = val.as_str() {
                if let Some(rest) = s.strip_prefix('@') {
                    if let Some(table) = rest.parse::<usize>().ok().and_then(|idx| views.get(idx)) {
                        return Ok(Value::str(
                            &base64::engine::general_purpose::STANDARD.encode(table.bytes()),
                        ));
                    }
                }
            }
            Ok(val.clone())
        }
        (TypeRef::List { item, .. }, Value::List(items)) => {
            let out = items
                .iter()
                .map(|v| substitute_type(schema, item, v, views))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::list(out))
        }
        (TypeRef::Named { name }, Value::Record(_)) => {
            let shape = schema
                .shapes
                .iter()
                .find(|s| s.name == *name)
                .ok_or_else(|| format!("unknown module shape `{name}`"))?;
            substitute_record(schema, &shape.fields, value, views)
        }
        _ => Ok(value.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_module_schema::{FieldDecl, ModuleKind, ModuleSchema, OperationDecl, TypeRef};

    #[test]
    fn compiled_package_args_preserve_text_at_zero_and_only_substitute_bytes_fields() {
        let schema = ModuleSchema {
            package_id: "local/uploader".into(),
            kind: ModuleKind::AppLocal,
            version: "1.0.0".into(),
            doc: String::new(),
            allowed_profiles: vec![],
            coordinators: vec![],
            shapes: vec![],
            enums: vec![],
            slices: vec![],
            providers: vec![],
            operations: vec![OperationDecl::reading(
                "upload",
                "core",
                vec![
                    FieldDecl {
                        name: "data".into(),
                        ty: TypeRef::Bytes { max_bytes: None },
                        optional: false,
                        doc: String::new(),
                    },
                    FieldDecl {
                        name: "label".into(),
                        ty: TypeRef::String { max_bytes: None },
                        optional: false,
                        doc: String::new(),
                    },
                ],
                TypeRef::Unit,
            )],
            published_values: vec![],
            streams: vec![],
            views: vec![],
            activation_roots: vec![],
        };
        let value = Value::list(vec![Value::record(vec![
            Value::str("@0"),
            Value::str("@0"),
        ])]);
        let views = vec![exact_library_session::Table::from_vec(b"PNGDATA".to_vec())];
        let out = substitute_typed_views(&schema, "upload", &value, &views).unwrap();
        let Value::List(items) = out else {
            panic!("expected list");
        };
        let Value::Record(fields) = &items[0] else {
            panic!("expected record");
        };
        // data (bytes) was substituted; label (string) MUST remain "@0".
        assert_eq!(fields[0].as_str(), Some("UE5HREFUQQ=="));
        assert_eq!(
            fields[1].as_str(),
            Some("@0"),
            "text field literally containing @0 must NOT be replaced with bytes"
        );
    }

    #[test]
    fn compiled_package_call_runs_activation_operation_without_press() {
        use super::super::{Context, Fields, Package, Service, Services};
        use crate::app_code::abi;
        use exact_library_session::services::{PackageBackend, ServiceBundle};
        use exact_library_session::{AppLibraries, Libraries, NoNetwork, Replies};
        use exact_module_door::SessionGrants;
        use exact_module_schema::{local, Target};
        use std::ffi::c_void;
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        struct EchoSvc;
        impl Service for EchoSvc {
            fn invoke(
                &mut self,
                _: &Context,
                _: &str,
                _: &Fields,
            ) -> Result<serde_json::Value, String> {
                Ok(serde_json::json!("clipboard-text"))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let module_dir = root.join("modules/clip");
        std::fs::create_dir_all(module_dir.join("linux")).unwrap();
        std::fs::write(module_dir.join("linux/lib.rs"), "// double").unwrap();
        std::fs::write(
            module_dir.join("module.contract"),
            "module:\n  present readClip() -> string\n",
        )
        .unwrap();
        std::fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"test.clip","name":"Clip"},"packages":["local/clip"]}"#,
        )
        .unwrap();
        let path = root.join("app.contract");
        std::fs::write(
            &path,
            "use readClip from \"local/clip\"\ncomponent App:\n  mutation out as shape string\n  action run:\n    send out = readClip()\n  view:\n    button \"Go\" press=run\n",
        )
        .unwrap();
        let plan =
            exact_plan::Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap();
        let mut schema = local::load(root, "local/clip", Target::Linux).unwrap();
        assert!(schema.operations[0].requires_user_activation);
        schema.operations[0].requires_foreground = false;
        schema.operations[0].affinity = exact_module_schema::ExecutionAffinity::Pool;
        let package = Package {
            schema,
            open: Box::new(|| Box::new(EchoSvc)),
        };
        let services = Services::start(
            &plan,
            vec![package],
            SessionGrants::default(),
            None,
            Target::Linux,
        )
        .unwrap();
        let pkg_host = services.package_host();

        unsafe extern "C" fn open_c(_: *const abi::Host) -> *mut c_void {
            Box::into_raw(Box::new(Vec::<u8>::new())).cast()
        }
        unsafe extern "C" fn turn_c(
            app: *mut c_void,
            events: *const abi::Batch,
            work_out: *mut abi::Batch,
        ) -> i32 {
            let buf = &mut *app.cast::<Vec<u8>>();
            buf.clear();
            let ev = &*events;
            let bytes = if ev.records.data.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(ev.records.data, ev.records.length)
            };
            let mut work = Vec::new();
            if let Ok(Value::List(list)) = Value::from_bytes(bytes) {
                for ev in list.iter() {
                    let Value::List(rec) = ev else { continue };
                    let tag = match rec.first() {
                        Some(Value::Number(n)) => *n as u8,
                        _ => continue,
                    };
                    if tag == abi::event::CALL {
                        let id = match rec.get(1) {
                            Some(Value::Number(n)) => *n,
                            _ => continue,
                        };
                        work.push(Value::list(vec![
                            Value::Number(f64::from(abi::work::PACKAGE_CALL)),
                            Value::Number(id),
                            Value::Number(1.0),
                            Value::str("local/clip"),
                            Value::str("readClip"),
                            Value::list(vec![Value::record(vec![])]),
                            Value::list(vec![]),
                        ]));
                    } else if tag == abi::event::PACKAGE_RESULT {
                        let ok = matches!(rec.get(2), Some(Value::Bool(true)));
                        if ok {
                            work.push(Value::list(vec![
                                Value::Number(f64::from(abi::work::ANSWER)),
                                Value::Number(1.0),
                                rec.get(3).cloned().unwrap_or(Value::Unit),
                            ]));
                        } else {
                            work.push(Value::list(vec![
                                Value::Number(f64::from(abi::work::FAIL)),
                                Value::Number(1.0),
                                rec.get(5).cloned().unwrap_or_else(|| Value::str("E_FAIL")),
                                rec.get(6).cloned().unwrap_or_else(|| Value::str("failed")),
                            ]));
                        }
                    }
                }
            }
            *buf = Value::list(work).to_bytes();
            (*work_out).records = abi::Bytes {
                data: buf.as_ptr(),
                length: buf.len(),
            };
            (*work_out).views = std::ptr::null();
            (*work_out).view_count = 0;
            0
        }
        unsafe extern "C" fn rel_c(_: *mut c_void) {}
        unsafe extern "C" fn close_c(app: *mut c_void) {
            drop(Box::from_raw(app.cast::<Vec<u8>>()));
        }
        extern "C" fn entry_c(_: *const abi::Platform) -> *const abi::Library {
            static EXP: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
            let exp = EXP.get_or_init(|| {
                Value::list(vec![Value::list(vec![
                    Value::Number(f64::from(abi::export::SOURCE)),
                    Value::str("run"),
                    Value::str(""),
                ])])
                .to_bytes()
            });
            static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
            LIB.get_or_init(|| abi::Library {
                version: abi::VERSION,
                size: std::mem::size_of::<abi::Library>() as u32,
                exports: abi::Bytes {
                    data: exp.as_ptr(),
                    length: exp.len(),
                },
                functions: std::ptr::null(),
                function_count: 0,
                open: open_c,
                turn: turn_c,
                release: rel_c,
                close: close_c,
                drop_view: None,
            })
        }
        static ENTRIES: [abi::Entry; 1] = [entry_c];
        let app_libs: &'static AppLibraries =
            Box::leak(Box::new(AppLibraries::linked(&ENTRIES, "")));
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let mut libs = Libraries::<u64>::new(move || {
            let _ = wake_tx.send(());
        });
        struct Wrap(Arc<dyn crate::app_code::DesktopPackageHost>);
        impl PackageBackend for Wrap {
            fn call(
                &mut self,
                token: crate::app_code::Token,
                req: crate::app_code::PackageCallRequest,
                replies: &Replies,
            ) {
                self.0.call(token, req, replies);
            }
            fn stop(&mut self, token: crate::app_code::Token) {
                self.0.stop(token);
            }
            fn subscribe(
                &mut self,
                opening: u64,
                _: u64,
                sub_id: u64,
                req: crate::app_code::PackageSubscribeRequest,
                replies: &Replies,
            ) {
                self.0.subscribe(opening, sub_id, req, replies);
            }
            fn unsubscribe(&mut self, opening: u64, sub_id: u64) {
                self.0.unsubscribe(opening, sub_id);
            }
            fn close_opening(&mut self, opening: u64) {
                self.0.close_opening(opening);
            }
        }
        unsafe {
            libs.install(app_libs, &abi::Platform::NONE, |_| {
                let h = pkg_host.clone();
                Ok((
                    move |replies: Replies| {
                        ServiceBundle::new(NoNetwork(replies.clone()), replies)
                            .with_packages(Wrap(h))
                    },
                    (),
                ))
            })
            .unwrap();
        }
        assert!(libs.ask(1, 1, "run", Value::list(vec![]).to_bytes()));
        let mut got = None;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Some((_, reply)) = libs.answers().into_iter().next() {
                got = Some(reply);
                break;
            }
            let _ = wake_rx.recv_timeout(Duration::from_millis(20));
        }
        let reply = got.expect("compiled package call timed out");
        assert!(
            matches!(reply, exact_engine_api::Reply::Called(Ok(_))),
            "native compiled package call must run activation: true op without a press (got {reply:?})"
        );
    }
}
