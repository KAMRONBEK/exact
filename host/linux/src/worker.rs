//! One application interpreter per window, off the engine and UI threads.
#[cfg(feature = "app-http")]
use crate::app_files::AppFiles;
use crate::{Answer, Calls};
use exact_engine_api::Reply;
use exact_js_ibex::IbexAppCarrier;
use exact_plan::{Plan, Value};
use exact_service_http::HttpCalls;
use std::{
    fs::File,
    ops::Range,
    path::PathBuf,
    sync::{
        mpsc::{self, SyncSender},
        Arc, Weak,
    },
    thread,
    time::Duration,
};

pub(crate) const QUEUE_CAPACITY: usize = 128;

/// What only the window holds: the calls that it waits for. When it is gone the worker stops, and
/// so does a request that one of them sent.
pub type Owner = HttpCalls<()>;

pub(crate) struct Request {
    pub(crate) source: String,
    pub(crate) args: Vec<u8>,
    pub(crate) answer: Answer,
}

impl Request {
    pub(crate) fn invoke(self, app: &mut IbexAppCarrier) {
        let target = (self.answer.target.as_ref()).map(|(name, kind)| (name.as_str(), *kind));
        if let Reply::Called(reply) = app.reply(target, &self.source, &self.args) {
            self.answer.complete(reply);
        }
    }
}

pub(crate) type Store = Box<dyn FnMut(&str, &[u8]) -> exact_engine_api::Reply + Send>;

/// Whether app.ts can send requests, and the files that they can send. Only a program that names
/// [`AppFiles`] here links an HTTP client.
pub trait Requests: Clone + Send + Sync + 'static {
    const HTTP: bool = false;

    fn connect(self, app: IbexAppCarrier, _: &Weak<Owner>) -> Result<IbexAppCarrier, String> {
        Ok(app)
    }

    /// `app:/data/` names what is below `folder`. An error says why the app has no folder.
    fn keep(&self, _folder: Result<PathBuf, String>) {}

    /// `name` is these bytes of a copy that the window made of a picked file.
    fn pick(&self, _name: &str, _copy: &Arc<File>, _bytes: Range<u64>) {}

    /// End the names of all picked files.
    fn revoke(&self) {}
}

impl Requests for () {}

/// A window's bounded call queue. Only durable providers drain it on close.
pub struct Worker<const DURABLE: bool, S = ()> {
    pub(crate) send: Option<SyncSender<Request>>,
    pub(crate) thread: Option<thread::JoinHandle<()>>,
    pub(crate) owner: Arc<Owner>,
    pub files: S,
}

// Only a durable worker keeps a JoinHandle. The detached variant owns
// just a sender and a lifetime token, never the interpreter or its result.
impl<S> std::panic::UnwindSafe for Worker<false, S> {}

#[cfg(feature = "app-http")]
impl Worker<false, Arc<AppFiles>> {
    /// As [`Worker::verified`], for an app.ts that can send requests.
    pub fn sending(plan: &Plan, module: Vec<u8>) -> Result<Self, String> {
        IbexAppCarrier::verify_sending(plan, &module, &[])?;
        Self::open(plan.clone(), module, None, Default::default())
    }
}

impl Worker<false> {
    /// Check the packaged exports before the first call. The embedding must
    /// route any names in `native` to its own bindings.
    pub fn verified(plan: &Plan, module: Vec<u8>, native: &[String]) -> Result<Self, String> {
        IbexAppCarrier::verify_partition(plan, &module, native)?;
        Self::open(plan.clone(), module, None, ())
    }

    /// Run the declared native functions on the same serial worker as app.ts.
    pub fn with_native(
        plan: &Plan,
        module: Vec<u8>,
        native: Vec<String>,
        mut call: impl FnMut(&str, &[Value]) -> Result<Value, String> + Send + 'static,
    ) -> Result<Self, String> {
        use exact_engine_api::{CallFailure, CallFailureKind};
        IbexAppCarrier::verify_partition(plan, &module, &native)?;
        let invoke = move |name: &str, args: &[u8]| {
            let result = match Value::from_bytes(args) {
                Ok(Value::List(items)) => call(name, items.as_ref()),
                _ => Err("Expected a native argument list".into()),
            };
            Reply::Called(
                result
                    .map(|value| value.to_bytes())
                    .map_err(|message| CallFailure::new(CallFailureKind::Unavailable, message)),
            )
        };
        Self::open(plan.clone(), module, Some((native, Box::new(invoke))), ())
    }
}

#[cfg(all(feature = "app-http", feature = "app-code-direct"))]
impl Worker<false, Arc<AppFiles>> {
    /// Verifies `app.ts` bytecode with compiled app code (`exact:app` and `exact:table`) without
    /// loading the native library or starting a worker thread.
    pub fn verify_sending_with_direct(
        plan: &Plan,
        module: &[u8],
        native: &[String],
    ) -> Result<(), String> {
        IbexAppCarrier::verify_sending_with_direct(plan, module, native, false)
    }

    /// As [`Worker::sending`], sharing compiled app libraries for `exact:app` and `exact:table`.
    pub fn sending_with_libraries(
        plan: &Plan,
        module: Vec<u8>,
        native: &[String],
        libraries: Vec<exact_library_session::Library>,
    ) -> Result<Self, String> {
        IbexAppCarrier::verify_sending_with_direct(plan, &module, native, false)?;
        Self::open_with_libraries(plan.clone(), module, None, Default::default(), libraries)
    }
}

#[cfg(feature = "app-code-direct")]
impl Worker<false> {
    /// As [`Worker::verified`], sharing compiled app libraries for `exact:app` and `exact:table`.
    pub fn verified_with_libraries(
        plan: &Plan,
        module: Vec<u8>,
        native: &[String],
        libraries: Vec<exact_library_session::Library>,
    ) -> Result<Self, String> {
        IbexAppCarrier::verify_sending_with_direct(plan, &module, native, false)?;
        Self::open_with_libraries(plan.clone(), module, None, (), libraries)
    }
}

impl<const DURABLE: bool, S: Requests> Worker<DURABLE, S> {
    pub(crate) fn open(
        plan: Plan,
        module: Vec<u8>,
        native: Option<(Vec<String>, Store)>,
        files: S,
    ) -> Result<Self, String> {
        Self::open_with(plan, module, native, files, Ok)
    }

    /// As [`Worker::open`], with what `keep` gives the interpreter of a session actor.
    pub(crate) fn open_with(
        plan: Plan,
        module: Vec<u8>,
        native: Option<(Vec<String>, Store)>,
        files: S,
        keep: impl FnOnce(IbexAppCarrier) -> Result<IbexAppCarrier, String> + Send + 'static,
    ) -> Result<Self, String> {
        Self::open_inner(
            plan,
            module,
            native,
            files,
            keep,
            #[cfg(feature = "app-code-direct")]
            Vec::new(),
        )
    }

    #[cfg(feature = "app-code-direct")]
    pub(crate) fn open_with_libraries(
        plan: Plan,
        module: Vec<u8>,
        native: Option<(Vec<String>, Store)>,
        files: S,
        libraries: Vec<exact_library_session::Library>,
    ) -> Result<Self, String> {
        Self::open_inner(plan, module, native, files, Ok, libraries)
    }

    fn open_inner(
        plan: Plan,
        module: Vec<u8>,
        mut native: Option<(Vec<String>, Store)>,
        files: S,
        #[cfg_attr(not(feature = "data-actor"), allow(unused))] keep: impl FnOnce(IbexAppCarrier) -> Result<IbexAppCarrier, String>
            + Send
            + 'static,
        #[cfg(feature = "app-code-direct")] libraries: Vec<exact_library_session::Library>,
    ) -> Result<Self, String> {
        let (send, recv) = mpsc::sync_channel::<Request>(QUEUE_CAPACITY);
        let (ready, started) = mpsc::sync_channel(1);
        let owner = Arc::new(Owner::default());
        let window = Arc::downgrade(&owner);
        let sent = files.clone();
        let thread = std::thread::Builder::new()
            .name("exact-app".into())
            .spawn(move || {
                let opened = IbexAppCarrier::from_plan(plan, module, Default::default());
                let opened = opened.and_then(|app| sent.connect(app, &window));
                #[cfg(feature = "data-actor")]
                let opened = opened.and_then(keep);
                #[cfg(feature = "app-code-direct")]
                let opened = opened.and_then(|app| {
                    if libraries.is_empty() {
                        Ok(app)
                    } else {
                        app.with_direct_libraries(libraries)
                    }
                });
                let _ = ready.send(opened.as_ref().map(|_| ()).map_err(Clone::clone));
                let Ok(mut app) = opened else { return };
                while let Some(request) =
                    crate::idle::after_turn(&recv, Duration::from_secs(1), || {
                        app.release_idle_vm();
                    })
                {
                    if !DURABLE && window.upgrade().is_none() {
                        break;
                    }
                    if let Some((_, store)) = native
                        .as_mut()
                        .filter(|(sources, _)| sources.contains(&request.source))
                    {
                        match store(&request.source, &request.args) {
                            exact_engine_api::Reply::Called(result) => {
                                request.answer.complete(result)
                            }
                            _ => request
                                .answer
                                .give(Err("Unexpected native document reply".into())),
                        }
                    } else {
                        let key = request.answer.key();
                        if S::HTTP {
                            HttpCalls::enter(&window, key);
                        }
                        request.invoke(&mut app);
                        if let Some(calls) = window.upgrade().filter(|_| S::HTTP) {
                            calls.finish(std::iter::once(key));
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        started
            .recv()
            .map_err(|_| "The app.ts worker stopped before startup")??;
        Ok(Self {
            send: Some(send),
            thread: DURABLE.then_some(thread),
            owner,
            files,
        })
    }
}

impl<const DURABLE: bool, S> Drop for Worker<DURABLE, S> {
    fn drop(&mut self) {
        self.send.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl<const DURABLE: bool, S: Requests> Calls for Worker<DURABLE, S> {
    fn durable() -> bool {
        DURABLE
    }

    fn cancellable() -> bool {
        S::HTTP
    }

    fn cancel(&mut self, key: u64) {
        if S::HTTP {
            self.owner.finish(std::iter::once(key));
        }
    }

    #[cfg(feature = "app-http")]
    fn picked(&self, name: &str, copy: &Arc<File>, bytes: Range<u64>) {
        self.files.pick(name, copy, bytes);
    }

    #[cfg(feature = "app-http")]
    fn revoke_files(&self) {
        self.files.revoke();
    }

    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer) {
        let mut writer = exact_plan::bytes::Writer::default();
        Value::List(arguments.to_vec().into()).encode(&mut writer);
        self.enqueue(Request {
            source: source.into(),
            args: writer.into_vec(),
            answer,
        });
    }
}

impl<const DURABLE: bool, S: Requests> Worker<DURABLE, S> {
    pub(crate) fn enqueue(&self, request: Request) {
        let queue = self.send.as_ref().unwrap();
        if S::HTTP {
            self.owner.issue(request.answer.key(), ());
        }
        let failed = match queue.try_send(request) {
            Ok(()) => return,
            // Backpressure belongs on the engine thread. A burst of typing
            // must not evict the most recent checkpoint.
            Err(mpsc::TrySendError::Full(request)) if DURABLE => match queue.send(request) {
                Ok(()) => return,
                Err(error) => error.0,
            },
            Err(mpsc::TrySendError::Full(request) | mpsc::TrySendError::Disconnected(request)) => {
                request
            }
        };
        if S::HTTP {
            self.owner.finish(std::iter::once(failed.answer.key()));
        }
        failed
            .answer
            .give(Err("The application worker is busy or unavailable".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answer::{Mail, Mailbox};

    /// The module writes a key that it computes, so its bytecode needs confinement.
    #[test]
    fn a_confined_module_starts_each_call_afresh() {
        let source = "component App:
  resource total = tally(\"tea\") as shape number
  view:
    text `${total}`
";
        let plan = contract::compile(source).unwrap();
        let script = "let calls = 0; const seen = {};
export function tally(word) { seen[word] = ++calls; return Object.keys(seen).length * 10 + calls; }";
        let module = exact_js_ibex_compile::compile_module("app.ts", script).unwrap();
        let module = module.confined_stateless().bytes;
        let mut worker = Worker::verified(&plan, module, &[]).unwrap();
        let mail = Arc::new(Mailbox::default());
        let (notify, ready) = mpsc::channel();
        mail.wake_with(Box::new(move || drop(notify.send(()))));
        for (key, word) in [(1, "tea"), (2, "milk")] {
            worker.call("tally", &[Value::str(word)], Answer::to(key, mail.clone()));
            ready.recv_timeout(Duration::from_secs(30)).unwrap();
            let [Mail::Called(answered, Ok(bytes))]: [Mail; 1] =
                mail.take(true).try_into().ok().expect("one reply")
            else {
                panic!("expected a value of app.ts")
            };
            assert_eq!(answered, key);
            assert_eq!(Value::from_bytes(&bytes).unwrap(), Value::Number(11.0));
        }
    }
}
