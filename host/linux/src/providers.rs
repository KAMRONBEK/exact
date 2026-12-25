//! Module services that a session owns, on Linux and Windows (LLP 1231.000 D29, 1271.008).
use crate::{Answer, Calls};
pub use exact_module_door::CallContext;
pub use exact_module_schema::Target;
use exact_module_schema::{
    local::{linux_access, provider_interface, LinuxAccess, NOTIFICATIONS},
    ExecutionAffinity, ModuleSchema, StreamContract, StreamDecl,
};
use exact_plan::{Plan, Value};
pub use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub use exact_module_door::SessionGrants;
use exact_module_door::{
    lease::{Admission, HostCoordinatorRegistry},
    Binding, CallOrigin, ModuleDoor, PermissionState,
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        mpsc::{sync_channel, SyncSender},
        Mutex,
    },
    thread,
};

pub struct Context {
    pub call: CallContext,
    data_dir: Option<Arc<Path>>,
    cancelled: Arc<AtomicBool>,
    output: Option<Arc<Output>>,
}

impl Context {
    /// The package owns this directory. Merely resolving the path creates no files.
    pub fn data_dir(&self) -> Result<&Path, String> {
        self.data_dir
            .as_deref()
            .ok_or_else(|| "this session has no folder for the app's data".into())
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// The generated adapter passes it to the function that opens a stream.
    #[doc(hidden)]
    pub fn sender<T>(&self) -> Result<Sender<T>, String> {
        let output = self.output.clone().ok_or("this call opens no stream")?;
        Ok(Sender::new(output))
    }
}

pub type Fields = BTreeMap<String, Json>;

/// The generated adapter converts fields to the provider's native argument type.
pub trait Service: Send {
    fn invoke(&mut self, context: &Context, operation: &str, args: &Fields)
        -> Result<Json, String>;
}

pub struct Package {
    pub(crate) schema: ModuleSchema,
    open: Box<dyn FnOnce() -> Box<dyn Service> + Send>,
}

impl Package {
    pub fn linked(
        bytes: &[u8],
        open: impl FnOnce() -> Box<dyn Service> + Send + 'static,
    ) -> Result<Self, String> {
        let schema = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        Ok(Self {
            schema,
            open: Box::new(open),
        })
    }
}

#[cfg(all(target_os = "linux", any(test, feature = "providers")))]
mod commands;
#[cfg(all(target_os = "linux", any(test, feature = "providers")))]
pub(crate) use commands::*;
#[cfg(feature = "notifications")]
pub(crate) mod notifications;
#[cfg(all(test, feature = "notifications"))]
pub(crate) mod portal_tests;
mod stream;
#[cfg(test)]
mod tests;
pub(crate) use stream::Line;
use stream::Output;
pub use stream::Sender;

const CAPACITY: usize = 32;

struct Export {
    data_dir: Option<Arc<Path>>,
    package: String,
    operation: String,
    access: LinuxAccess,
    fields: Vec<String>,
    present: bool,
    result: Option<Arc<[String]>>,
    stream: Option<StreamContract>,
}

impl Export {
    fn arguments(&self, args: &[Value]) -> Result<Fields, String> {
        arguments(&self.fields, args)
    }
}

fn arguments(names: &[String], args: &[Value]) -> Result<Fields, String> {
    let fields: &[Value] = match args {
        [Value::Record(fields)] => fields,
        [] => &[],
        _ => return Err("a module call takes one record".into()),
    };
    if fields.len() != names.len() {
        return Err("module argument count changed".into());
    }
    names
        .iter()
        .zip(fields)
        .map(|(key, v)| {
            #[cfg(feature = "notifications")]
            let v = match v {
                Value::Option(None) => return Ok((key.clone(), Json::Null)),
                Value::Option(Some(value)) => value,
                value => value,
            };
            let value = match v {
                Value::Bool(b) => Json::Bool(*b),
                Value::Number(n) if n.is_finite() => Json::from(*n),
                _ => Json::from(v.as_str().ok_or("expected a scalar module argument")?),
            };
            Ok((key.clone(), value))
        })
        .collect()
}

struct Job {
    key: u64,
    queued: bool,
    superseded: bool,
    context: Context,
    operation: String,
    arguments: Fields,
}

struct Pending {
    id: u64,
    present: bool,
    cancelled: Arc<AtomicBool>,
    answer: Option<Answer>,
    result: Option<Arc<[String]>>,
    line: Option<Arc<Line>>,
}

struct Session {
    door: ModuleDoor,
    leases: HostCoordinatorRegistry,
    pending: BTreeMap<u64, Pending>,
}

impl Session {
    fn admit(
        &mut self,
        export: &Export,
        key: u64,
        arguments: Fields,
        activated: bool,
        foreground: bool,
    ) -> Result<Job, String> {
        if export.present && self.pending.values().any(|p| p.present) {
            return Err("editor busy".into());
        }
        self.door.clear_trace();
        if self.pending.len() >= CAPACITY || self.pending.contains_key(&key) {
            return Err("module workers are busy".into());
        }
        let (call, admission) = self
            .door
            .admit_call(
                &mut self.leases,
                &export.package,
                &export.operation,
                &arguments,
                key,
                CallOrigin::App,
                activated,
                foreground,
                false,
                None,
                export.present.then_some(key),
            )
            .map_err(|e| format!("{e:?}"))?;
        let queued = matches!(admission, Admission::Queued(_)) && export.package == NOTIFICATIONS;
        if !queued && !matches!(admission, Admission::Acquired(_)) {
            self.door.cancel_call(&mut self.leases, call.request_id);
            return Err("the provider could not acquire its lease".into());
        }
        Ok(Job {
            key,
            queued,
            superseded: false,
            context: Context {
                call,
                data_dir: export.data_dir.clone(),
                cancelled: Arc::default(),
                output: None,
            },
            operation: export.operation.clone(),
            arguments,
        })
    }

    /// Whether the window presents it, and its stream to close once nothing holds the session.
    fn retire(&mut self, key: u64) -> (bool, Option<Arc<Line>>) {
        if let Some(p) = self.pending.get_mut(&key) {
            if let Some(answer) = p.answer.take() {
                p.cancelled.store(true, Ordering::Release);
                self.door.cancel_call(&mut self.leases, p.id);
                answer.discard();
                return (p.present, p.line.take());
            }
        }
        (false, None)
    }

    fn finish(
        &mut self,
        key: u64,
        mut result: Result<Json, String>,
    ) -> Option<(Answer, Result<Value, String>)> {
        let p = self.pending.remove(&key)?;
        let answer = p.answer?;
        if let Err(e) = self.door.deliver_reply(&mut self.leases, p.id, &result) {
            self.door.cancel_call(&mut self.leases, p.id);
            result = Err(format!("module reply refused: {e:?}"));
        }
        let value = result.and_then(|value| converted(value, p.result.as_deref()));
        Some((answer, value))
    }
}

/// The page's value of a provider's result. `names` are the fields of a record, in order.
fn converted(value: Json, names: Option<&[String]>) -> Result<Value, String> {
    let Some(names) = names else {
        return scalar(value);
    };
    let Json::Object(mut fields) = value else {
        return Err("expected a record reply".into());
    };
    if fields.len() != names.len() {
        return Err("unexpected field in a module reply".into());
    }
    names
        .iter()
        .map(|name| scalar(fields.remove(name).ok_or("missing reply field")?))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::record)
}

fn scalar(value: Json) -> Result<Value, String> {
    match value {
        Json::Null => Ok(Value::Unit),
        Json::String(s) => Ok(Value::from(s)),
        Json::Bool(b) => Ok(Value::Bool(b)),
        Json::Number(n) => n
            .as_f64()
            .map(Value::Number)
            .ok_or_else(|| "invalid module number".into()),
        _ => Err("unsupported module result".into()),
    }
}

fn complete(shared: &Mutex<Session>, key: u64, result: Result<Json, String>) {
    let finished = shared.lock().unwrap().finish(key, result);
    if let Some((answer, result)) = finished {
        answer.give(result);
    }
}

struct Worker {
    open: Option<Box<dyn FnOnce() -> Box<dyn Service> + Send>>,
    tx: Option<SyncSender<Job>>,
    retired: Arc<AtomicBool>,
}

impl Worker {
    fn dispatch(&mut self, shared: &Arc<Mutex<Session>>, job: Job) {
        let key = job.key;
        let dispatched = self.sender(shared.clone()).and_then(|tx| {
            tx.try_send(job)
                .map_err(|_| "module dispatch unavailable".into())
        });
        if let Err(e) = dispatched {
            complete(shared, key, Err(e));
        }
    }

    fn sender(&mut self, shared: Arc<Mutex<Session>>) -> Result<&SyncSender<Job>, String> {
        if self.retired.load(Ordering::Acquire) {
            return Err("provider retired".into());
        }
        if let Some(open) = self.open.take() {
            let (tx, rx) = sync_channel::<Job>(CAPACITY);
            let retired = self.retired.clone();
            thread::Builder::new()
                .name("module".into())
                .spawn(move || {
                    let mut factory = Some(open);
                    let mut service = None;
                    for job in rx {
                        // Calls to one package run in order. The preceding reply or
                        // cancellation grants the next queued request its lease.
                        let leased = !job.queued
                            || shared
                                .lock()
                                .unwrap()
                                .door
                                .pending_call(job.context.call.request_id)
                                .is_some_and(|call| call.lease.is_some());
                        // A retired call keeps its place until execution or dequeue has ended.
                        let reply = if !leased
                            || job.context.cancelled()
                            || retired.load(Ordering::Acquire)
                        {
                            Err("provider retired".into())
                        } else if job.superseded {
                            Ok(Json::Null)
                        } else {
                            catch_unwind(AssertUnwindSafe(|| {
                                let instance =
                                    service.get_or_insert_with(|| factory.take().unwrap()());
                                instance.invoke(&job.context, &job.operation, &job.arguments)
                            }))
                            .unwrap_or_else(|_| {
                                retired.store(true, Ordering::Release);
                                Err("provider panicked".into())
                            })
                        };
                        // A stream that has begun answers when its last sender is dropped.
                        if reply.is_err() || job.context.output.is_none() {
                            complete(&shared, job.key, reply);
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.tx = Some(tx);
        }
        self.tx
            .as_ref()
            .ok_or_else(|| "provider unavailable".into())
    }
}

/// A queued write loses its owner on the first focus loss, even if focus returns.
#[derive(Default)]
pub struct Foreground(Mutex<Option<Arc<()>>>);

impl Foreground {
    pub fn set(&self, active: bool) {
        let mut current = self.0.lock().unwrap();
        if active != current.is_some() {
            *current = active.then(|| Arc::new(()));
        }
    }

    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn interval(&self) -> Option<std::sync::Weak<()>> {
        self.0.lock().unwrap().as_ref().map(Arc::downgrade)
    }

    fn active(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

/// What the window does for a presentation, on the thread that owns it.
pub enum Notice {
    #[cfg(feature = "clipboard")]
    Write(std::sync::Weak<()>, String),
    Open(Presentation),
    Cancel(u64),
}

/// An operation that a person's press opened in the window.
pub struct Presentation {
    shared: Arc<Mutex<Session>>,
    pub package: String,
    pub operation: String,
    pub access: LinuxAccess,
    pub arguments: Fields,
    pub key: u64,
    cancelled: Arc<AtomicBool>,
    pub retired: Arc<AtomicBool>,
}

impl Presentation {
    pub fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire) && !self.retired.load(Ordering::Acquire)
    }

    pub fn finish(self, result: Result<Json, String>) {
        complete(&self.shared, self.key, result);
    }
}

pub struct Services {
    #[cfg(all(feature = "script", feature = "notifications"))]
    pub(crate) application: Option<crate::worker::Worker<false>>,
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    methods: BTreeMap<String, Method>,
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    pub(crate) mounts: Mounts,
    pub foreground: Arc<Foreground>,
    present: Option<Box<dyn Fn(Notice) -> bool + Send>>,
    shared: Arc<Mutex<Session>>,
    exports: BTreeMap<String, Export>,
    workers: BTreeMap<String, Worker>,
    #[cfg(feature = "notifications")]
    reminders: Vec<Job>,
    #[cfg(feature = "notifications")]
    destinations: Option<Box<Plan>>,
}

impl Services {
    /// Whether a linked package answers `source`.
    pub fn answers(&self, source: &str) -> bool {
        self.exports.contains_key(source)
    }

    /// Give the window what it presents. Without one, a presentation is refused.
    pub fn connect(&mut self, send: Box<dyn Fn(Notice) -> bool + Send>) {
        self.present = Some(send);
    }

    #[cfg(feature = "providers")]
    pub(crate) fn retirement(&self, package: &str) -> Result<Arc<AtomicBool>, String> {
        self.workers
            .get(package)
            .map(|worker| worker.retired.clone())
            .ok_or_else(|| format!("missing Linux owner {package}"))
    }

    /// Link each package that `plan` calls. A package opens at its first call.
    pub fn start(
        plan: &Plan,
        packages: Vec<Package>,
        grants: SessionGrants,
        app_dir: Option<&Path>,
        target: Target,
    ) -> Result<Self, String> {
        let mut exports = BTreeMap::new();
        #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
        let mut methods = BTreeMap::new();
        let mut workers = BTreeMap::new();
        let mut schemas = Vec::new();
        for Package { mut schema, open } in packages {
            let package = &schema.package_id;
            let access = match target {
                Target::Linux => linux_access(&schema)?,
                _ => LinuxAccess::Plain,
            };
            exact_module_schema::local::check_operation_modes(plan, &schema)?;
            let streams = schema.streams.iter().map(StreamDecl::call);
            schema.operations.extend(streams.collect::<Vec<_>>());
            let data_dir = if schema.kind == exact_module_schema::ModuleKind::AppLocal {
                let slug = exact_module_schema::local::slug(package)?;
                app_dir.map(|dir| Arc::<Path>::from(dir.join("modules").join(slug)))
            } else if package == NOTIFICATIONS && exact_module_schema::local::routed_reminders(plan)
            {
                app_dir.map(Arc::from)
            } else {
                None
            };
            if workers.contains_key(package) {
                return Err(format!("invalid module {package}"));
            }
            for row in plan
                .modules
                .iter()
                .filter(|m| provider_interface(plan.str(m.package)) == package)
            {
                let source = plan.str(plan.sources[row.source.0 as usize].name);
                #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
                if let Some((view, name)) = plan.str(row.declared).split_once('.') {
                    let method = Method::link(&schema, view, name, plan.str(row.substitute))?;
                    if row.live || methods.insert(source.to_owned(), method).is_some() {
                        return Err(format!("invalid Linux view command {source}"));
                    }
                    continue;
                }
                let op = schema
                    .operations
                    .iter()
                    .find(|o| o.name == plan.str(row.declared))
                    .ok_or_else(|| format!("unlinked operation {source}"))?;
                let mut fields = op.args.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
                fields.sort();
                let result = match &op.result {
                    exact_module_schema::TypeRef::Named { name } => {
                        let shape = schema
                            .shapes
                            .iter()
                            .find(|s| s.name == *name)
                            .ok_or_else(|| format!("missing result shape {name}"))?;
                        // Contract imports module shapes in field name order.
                        let mut names: Vec<_> =
                            shape.fields.iter().map(|f| f.name.clone()).collect();
                        names.sort();
                        Some(names.into())
                    }
                    _ => None,
                };
                exports.insert(
                    source.to_string(),
                    Export {
                        data_dir: data_dir.clone(),
                        package: package.clone(),
                        operation: op.name.clone(),
                        access,
                        fields,
                        present: op.affinity == ExecutionAffinity::Main,
                        result,
                        stream: schema
                            .streams
                            .iter()
                            .find(|stream| stream.name == op.name)
                            .map(|stream| stream.contract),
                    },
                );
            }
            workers.insert(
                package.clone(),
                Worker {
                    open: Some(open),
                    tx: None,
                    retired: Arc::default(),
                },
            );
            schemas.push(schema);
        }
        let local = plan
            .modules
            .iter()
            .filter(|m| !exact_core_plan::clipboard_module(plan, m));
        let linked = exports.len();
        #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
        let linked = linked + methods.len();
        if linked != local.count() {
            return Err("unlinked or duplicate operation".into());
        }
        let bindings: Vec<_> = schemas
            .iter()
            .map(|schema| {
                let slices = schema.slices.iter().map(|s| s.name.clone()).collect();
                (schema.package_id.clone(), slices)
            })
            .collect();
        let mut door = ModuleDoor::new(1, 1, target, schemas, grants, false)?;
        for (id, slices) in bindings {
            let permission = if id == NOTIFICATIONS {
                PermissionState::Prompt
            } else {
                PermissionState::Granted
            };
            door.bind_package(&id, "default", Binding::Real, slices, true, permission)
                .map_err(|e| format!("{e:?}"))?;
        }
        let shared = Arc::new(Mutex::new(Session {
            door,
            leases: Default::default(),
            pending: BTreeMap::new(),
        }));
        Ok(Self {
            #[cfg(all(feature = "script", feature = "notifications"))]
            application: None,
            foreground: Arc::default(),
            #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
            mounts: Mounts::default(),
            #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
            methods,
            present: None,
            shared,
            exports,
            workers,
            #[cfg(feature = "notifications")]
            reminders: Vec::new(),
            #[cfg(feature = "notifications")]
            destinations: exact_module_schema::local::routed_reminders(plan)
                .then(|| Box::new(plan.clone())),
        })
    }
}

/// A panic that unwinds out of a call ends the session. What a worker shares is behind a
/// mutex, which remembers it.
impl std::panic::UnwindSafe for Services {}

impl Calls for Services {
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn view_command(&self, name: &str, args: &[Value]) -> Option<ViewCommand> {
        let method = self.methods.get(name)?;
        let owner = self.foreground.interval()?;
        let mut fields = arguments(&method.fields, args).ok()?;
        let target = fields.remove("target")?;
        let address = self.mounts.unique(&method.tag, target.as_str()?)?;
        Some(ViewCommand {
            owner,
            address,
            name: method.name.clone(),
            fields,
        })
    }

    #[cfg(feature = "clipboard")]
    fn write_text(&self, text: &str) {
        let owner = self.foreground.interval();
        if let (Some(send), Some(owner)) = (&self.present, owner) {
            send(Notice::Write(owner, text.to_owned()));
        }
    }

    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        let (presented, line) = self.shared.lock().unwrap().retire(key);
        if let Some(line) = line {
            line.close();
        }
        if presented {
            if let Some(send) = &self.present {
                send(Notice::Cancel(key));
            }
        }
    }

    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        #[cfg(all(feature = "script", feature = "notifications"))]
        if !self.exports.contains_key(source) {
            if let Some(worker) = &mut self.application {
                return worker.call(source, args, answer);
            }
        }
        let key = answer.key();
        let prepare = || {
            let export = self.exports.get(source).ok_or("unknown module operation")?;
            let fields = export.arguments(args)?;
            #[cfg(feature = "notifications")]
            if export.package == NOTIFICATIONS {
                notifications::validate(&fields, self.destinations.as_deref())?;
            }
            self.shared
                .lock()
                .unwrap()
                .admit(
                    export,
                    key,
                    fields,
                    answer.activated,
                    self.foreground.active(),
                )
                .map(|job| (export, job))
        };
        let (export, mut job) = match prepare() {
            Ok(request) => request,
            Err(e) => return answer.give(Err(e)),
        };
        let line = export
            .stream
            .map(|policy| Arc::new(Line::new(policy, export.result.clone())));
        job.context.output = line.clone().map(|line| {
            Arc::new(Output {
                line,
                mailbox: answer.mailbox(),
                session: self.shared.clone(),
                key,
            })
        });
        self.shared.lock().unwrap().pending.insert(
            key,
            Pending {
                id: job.context.call.request_id,
                present: export.present,
                cancelled: job.context.cancelled.clone(),
                answer: Some(answer),
                result: export.result.clone(),
                line,
            },
        );
        if export.present {
            let request = Presentation {
                shared: self.shared.clone(),
                package: export.package.clone(),
                access: export.access,
                operation: job.operation,
                arguments: job.arguments,
                key,
                cancelled: job.context.cancelled,
                retired: self.workers[&export.package].retired.clone(),
            };
            if !self
                .present
                .as_ref()
                .is_some_and(|send| send(Notice::Open(request)))
            {
                complete(&self.shared, key, Err("editor unavailable".into()));
            }
            return;
        }
        #[cfg(feature = "notifications")]
        if export.package == NOTIFICATIONS {
            // The portal may acknowledge a post before the desktop assigns it
            // an id. Send only the last valid post or cancellation per id this turn.
            for prior in &mut self.reminders {
                if prior.arguments["id"] == job.arguments["id"] {
                    prior.superseded = true;
                }
            }
            self.reminders.push(job);
            return;
        }
        self.workers
            .get_mut(&export.package)
            .unwrap()
            .dispatch(&self.shared, job);
    }

    #[cfg(feature = "notifications")]
    fn flush_reminders(&mut self) {
        for job in self.reminders.drain(..) {
            self.workers
                .get_mut(NOTIFICATIONS)
                .unwrap()
                .dispatch(&self.shared, job);
        }
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        let mut session = self.shared.lock().unwrap();
        let keys: Vec<_> = session.pending.keys().copied().collect();
        let lines: Vec<_> = keys
            .into_iter()
            .filter_map(|key| session.retire(key).1)
            .collect();
        let Session { door, leases, .. } = &mut *session;
        door.destroy(leases);
        drop(session);
        for line in lines {
            line.close();
        }
    }
}
