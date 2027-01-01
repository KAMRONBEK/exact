//! All calls into the native kept adapter and its storage boundary stay here.
use super::{server, Input, Point};
use crate::world::{Released, World};
use exact_core_engine::{app::ExactApp, Capability, Compiled, CoreEngine};
use exact_engine_api::{Engine, Event, Reply, Verdict, Work};
use exact_kept::{Phase, Record};
use exact_kept_store::{Memory, Records};
use exact_plan::{builder::PlanBuilder, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

pub(crate) const EPOCH: i64 = 1_800_000_000_000;

pub(crate) fn prepare(mut engine: CoreEngine) -> CoreEngine {
    if engine.plan().has_kept_mutations() {
        let app = ExactApp::new(engine.plan().clone());
        app.set_kept_store(Box::new(Memory::new(17)));
        let thread = std::thread::current();
        engine.attach_app(app, true, move || thread.unpark());
        engine.set_kept_epoch(EPOCH);
    }
    engine
}

pub(super) struct Plans {
    pub original: Compiled,
    pub prefix: Option<super::prefix::Prefix>,
    pub changed: Compiled,
    pub scoped: BTreeSet<String>,
    #[cfg(test)]
    pub seed: std::cell::Cell<Option<super::tests::Fault>>,
}
impl Plans {
    pub fn window(
        &self,
        changed: bool,
        memory: Memory,
        id: u64,
        now: i64,
    ) -> Result<Window, String> {
        let window =
            Window::new(if changed { &self.changed } else { &self.original }, memory, id, now)?;
        #[cfg(test)]
        let window = {
            let mut window = window;
            window.test.seed = self.seed.get();
            window.test.id = id;
            window
        };
        Ok(window)
    }
    pub fn new(engine: &CoreEngine) -> Result<Self, String> {
        let mut builder = PlanBuilder::from_plan(engine.plan().clone());
        let url = builder.str("https://changed.example/changed/{operation}");
        let method = builder.str("PATCH");
        let mut changed = builder.finish().map_err(|e| e.to_string())?;
        for index in 0..changed.fetches.len() {
            if changed.fetch_uses_operation(&changed.fetches[index]) {
                changed.fetches[index].url = url;
                changed.fetches[index].method = method;
            }
        }
        let scoped = engine
            .kept_verification_sources()
            .iter()
            .filter_map(|s| contract_syntax::parse(s).ok())
            .flat_map(|f| f.components)
            .flat_map(|c| c.mutations)
            .filter(|m| m.keep.as_ref().is_some_and(|k| k.owner.is_some()))
            .map(|m| m.name)
            .collect();
        Ok(Self {
            scoped,
            prefix: None,
            #[cfg(test)]
            seed: Default::default(),
            original: engine.kept_verification_plan(engine.plan().clone())?,
            changed: engine.kept_verification_plan(changed)?,
        })
    }
}

#[derive(Default)]
struct Control {
    point: Option<Point>,
    mutation: String,
    paused: bool,
    release: bool,
    fail: bool,
    abort: bool,
    marks: BTreeSet<String>,
    marking: bool,
}
#[derive(Clone)]
pub(super) struct Store {
    pub memory: Memory,
    control: Arc<(Mutex<Control>, Condvar)>,
    wake: mpsc::Sender<()>,
}
impl Store {
    fn new(memory: Memory, wake: mpsc::Sender<()>) -> Self {
        Self { memory, control: Arc::new((Mutex::new(Control::default()), Condvar::new())), wake }
    }
    pub fn arm(&self, point: Point, mutation: &str) {
        let mut control = self.control.0.lock().unwrap();
        control.point = Some(point);
        control.mutation = mutation.into();
    }
    pub fn paused(&self) -> bool {
        self.control.0.lock().unwrap().paused
    }
    pub fn resume(&self, fail: bool) {
        let mut control = self.control.0.lock().unwrap();
        control.fail = fail;
        control.release = true;
        control.paused = false;
        self.control.1.notify_all();
    }
    pub fn abort(&self) {
        let mut control = self.control.0.lock().unwrap();
        control.abort = true;
        control.release = true;
        control.paused = false;
        self.control.1.notify_all();
    }
    pub fn fail_next(&self, mutation: &str) {
        let mut control = self.control.0.lock().unwrap();
        control.fail = true;
        control.mutation = mutation.into();
    }
    fn stop(&self) -> io::Result<()> {
        let mut control = self.control.0.lock().unwrap();
        control.paused = true;
        let _ = self.wake.send(());
        while !control.release && !control.abort {
            control = self.control.1.wait(control).unwrap();
        }
        control.release = false;
        if control.abort || std::mem::take(&mut control.fail) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}
impl Records for Store {
    fn load(&mut self) -> io::Result<Vec<(String, String)>> {
        self.memory.load()
    }
    fn random(&mut self) -> io::Result<[u8; 16]> {
        self.memory.random()
    }
    fn save(&mut self, id: &str, text: &str) -> io::Result<()> {
        let record =
            exact_kept::decode(text).ok_or_else(|| io::Error::other("invalid kept record"))?;
        let point = {
            let mut control = self.control.0.lock().unwrap();
            if control.abort {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let matches = control.mutation == record.mutation
                && match control.point {
                    Some(Point::BeforeSave | Point::AfterSave) => record.phase == Phase::Send,
                    Some(Point::AnswerArrived | Point::AnswerSaved) => record.phase == Phase::Done,
                    _ => false,
                };
            if matches {
                control.point.take()
            } else {
                None
            }
        };
        if matches!(point, Some(Point::BeforeSave | Point::AnswerArrived)) {
            self.stop()?;
        }
        {
            let mut control = self.control.0.lock().unwrap();
            if control.abort
                || control.mutation == record.mutation && std::mem::take(&mut control.fail)
            {
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        let mark = {
            let mut control = self.control.0.lock().unwrap();
            record.may_have && record.phase == Phase::Send && control.marks.insert(id.into())
        };
        if mark {
            self.control.0.lock().unwrap().marking = true;
            self.stop()?;
            self.control.0.lock().unwrap().marking = false;
        }
        self.memory.save(id, text)?;
        if matches!(point, Some(Point::AfterSave | Point::AnswerSaved)) {
            self.stop()?;
        }
        Ok(())
    }
    fn remove(&mut self, id: &str) -> io::Result<()> {
        if self.control.0.lock().unwrap().abort {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.memory.remove(id)
    }
}

pub(super) struct Window {
    pub core: CoreEngine,
    pub app: Arc<ExactApp>,
    pub store: Store,
    pub work: Released<Capability>,
    wakes: Arc<Mutex<mpsc::Receiver<()>>>,
    clock: Arc<std::sync::atomic::AtomicI64>,
    released: Arc<Mutex<BTreeMap<u64, Vec<Record>>>>,
    #[cfg(test)]
    pub test: super::tests::State,
}
impl Window {
    pub fn new(compiled: &Compiled, memory: Memory, id: u64, now: i64) -> Result<Self, String> {
        let (wake, wakes) = mpsc::channel();
        let store = Store::new(memory, wake.clone());
        let app = ExactApp::new(compiled.plan().clone());
        app.set_kept_store(Box::new(store.clone()));
        Self::attach(compiled, app, store, wake, Arc::new(Mutex::new(wakes)), id, now)
    }
    fn attach(
        compiled: &Compiled,
        app: Arc<ExactApp>,
        store: Store,
        wake: mpsc::Sender<()>,
        wakes: Arc<Mutex<mpsc::Receiver<()>>>,
        id: u64,
        now: i64,
    ) -> Result<Self, String> {
        let mut core = CoreEngine::compiled_for_verification(compiled, id)?;
        core.attach_app(app.clone(), true, move || {
            let _ = wake.send(());
        });
        let clock = Arc::new(std::sync::atomic::AtomicI64::new(now));
        let sample = clock.clone();
        core.set_kept_clock(Box::new(move || sample.load(std::sync::atomic::Ordering::Relaxed)));
        let released = Arc::new(Mutex::new(BTreeMap::new()));
        let snapshots = released.clone();
        let disk = store.memory.clone();
        core.kept_verification_release(Box::new(move |work| {
            let records =
                disk.records().iter().filter_map(|(_, t)| exact_kept::decode(t)).collect();
            snapshots.lock().unwrap().insert(work.capability.ticket(), records);
        }));
        Ok(Self {
            core,
            app,
            store,
            work: Released::default(),
            wakes,
            clock,
            released,
            #[cfg(test)]
            test: super::tests::State { id, ..Default::default() },
        })
    }
    pub fn sibling(&self, compiled: &Compiled, id: u64) -> Result<Self, String> {
        Self::attach(
            compiled,
            self.app.clone(),
            self.store.clone(),
            self.store.wake.clone(),
            self.wakes.clone(),
            id,
            self.now(),
        )
    }
    pub fn now(&self) -> i64 {
        self.clock.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn advance(&mut self, now: i64) {
        let by = now.saturating_sub(self.now());
        self.clock.store(now, std::sync::atomic::Ordering::Relaxed);
        crate::walk::post(&mut self.core, Event::Clock { by_ms: Some(by as f64) });
    }
    pub fn next(&self) -> Option<i64> {
        #[cfg(test)]
        if self.test.seed == Some(super::tests::Fault::NeverRests) && self.test.lost {
            return None;
        }
        self.core
            .kept_verification_deadline()
            .map(|d| self.now().saturating_add((d.at_ms - d.now_ms).max(1.) as i64))
    }
    pub fn waits(&self) -> bool {
        self.core.kept_storage_waits()
    }
    pub fn owner(&mut self, index: usize, owner: Option<String>) {
        self.core.kept_verification_owner(index, owner);
    }
    pub fn events(&self) -> Vec<exact_core_engine::KeptEvent> {
        let events = self.core.kept_verification_events();
        #[cfg(test)]
        let events = super::tests::events(self, events);
        events
    }
    pub fn release_records(&self, work: &Work<Capability>) -> Vec<Record> {
        let records = self
            .released
            .lock()
            .unwrap()
            .get(&work.capability.ticket())
            .cloned()
            .unwrap_or_default();
        #[cfg(test)]
        let records = super::tests::release(self, records);
        records
    }
    pub fn pump(&mut self, world: &mut World) -> Result<(), String> {
        // Only ends a hang: a busy machine must not turn a verdict into `unknown`.
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            world.settle_available(&mut self.core, &mut self.work)?;
            #[cfg(test)]
            super::tests::pump(self);
            // The worker can pause a mark between two reads.
            let paused = self.store.paused();
            if paused && self.store.control.0.lock().unwrap().marking {
                self.store.resume(false);
                continue;
            }
            if paused || !self.core.kept_storage_waits() {
                return Ok(());
            }
            let remaining = until.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err("the kept store did not answer".into());
            }
            self.wakes
                .lock()
                .unwrap()
                .recv_timeout(remaining)
                .map_err(|_| "the kept store did not wake the window")?;
        }
    }
    pub fn replay(&mut self, path: &[Input], world: &mut World) -> Result<(), String> {
        world.reset();
        for input in path {
            if !self.input(input)? {
                return Err(format!("grid prefix drops {input}"));
            }
            self.pump(world)?;
        }
        Ok(())
    }
    pub fn replay_present(&mut self, path: &[Input], world: &mut World) -> Result<(), String> {
        world.reset();
        for input in path {
            if !self.input(input)? {
                break;
            }
            self.pump(world)?;
        }
        Ok(())
    }
    pub fn input(&mut self, input: &Input) -> Result<bool, String> {
        if let Input::Press(node) = input {
            let (crate::key::Snapshot::Core(shown) | crate::key::Snapshot::Images(shown, _)) =
                crate::key::Schema::Core.read(&self.core)?;
            if !shown.takes_input(*node) {
                return Ok(false);
            }
        }
        if let Input::Timer(by) = input {
            self.clock.fetch_add(*by as i64, std::sync::atomic::Ordering::Relaxed);
        }
        let verdict = match input {
            Input::Open(url) => {
                self.core.open(url).map(|_| Verdict::Accepted).map_err(|e| e.detail)?
            }
            other => crate::walk::post(&mut self.core, other.event().ok_or("invalid grid input")?),
        };
        if verdict == Verdict::Dropped {
            return Ok(false);
        }
        if verdict != Verdict::Accepted {
            return Err(format!("grid replay refused {input}: {verdict:?}"));
        }
        Ok(true)
    }
    pub fn take(&mut self, target: &str) -> Vec<Work<Capability>> {
        let tickets = self
            .work
            .pending
            .iter()
            .chain(&self.work.retired)
            .filter_map(|(&t, w)| (w.target == target).then_some(t))
            .collect::<Vec<_>>();
        let works = tickets
            .into_iter()
            .filter_map(|t| self.work.pending.remove(&t).or_else(|| self.work.retired.remove(&t)))
            .collect();
        #[cfg(test)]
        let works = super::tests::take(self, target, works);
        works
    }
    pub fn has_work(&self, target: &str) -> bool {
        self.work
            .pending
            .values()
            .chain(self.work.retired.values())
            .any(|work| work.target == target)
    }
    pub fn deliver(&mut self, work: &Work<Capability>, reply: Reply) -> Verdict {
        #[cfg(test)]
        {
            self.test.lost |=
                matches!(reply, Reply::Failed { kind: exact_engine_api::FailureKind::Network, .. });
        }
        self.core.deliver(&work.capability, reply)
    }
    pub fn packet(&self, work: &Work<Capability>, mut reply: Reply) -> Reply {
        if let Reply::Response { status: 200..=299, body, .. } = &mut reply {
            if let Ok((_, saved, _)) = self.saved(work) {
                if let (Some(pointer), Ok(mut value)) =
                    (saved["pointer"].as_str(), serde_json::from_slice::<serde_json::Value>(body))
                {
                    if let Some(path) = pointer.strip_prefix('/') {
                        for token in path.split('/').rev() {
                            let token = token.replace("~1", "/").replace("~0", "~");
                            value =
                                serde_json::Value::Object([(token, value)].into_iter().collect());
                        }
                        *body = serde_json::to_vec(&value).expect("a generated JSON answer");
                    }
                }
            }
        }
        reply
    }
    pub fn read(&self, index: usize) -> Option<(String, Value, Value, Value)> {
        let read = self.core.kept_verification_read(index);
        #[cfg(test)]
        let read = super::tests::read(self, read);
        read
    }
    pub fn records(&self) -> Vec<Record> {
        let records =
            self.store.memory.records().iter().filter_map(|(_, t)| exact_kept::decode(t)).collect();
        #[cfg(test)]
        let records = super::tests::records(self, records);
        records
    }
    pub fn request(&self, work: &Work<Capability>) -> Result<(server::Request, bool), String> {
        let (record, expected, closing) = self.saved(work)?;
        let headers: Vec<(String, String)> =
            serde_json::from_value(expected["headers"].clone()).map_err(|e| e.to_string())?;
        let headers_match = headers.len() == work.headers.len()
            && headers.iter().zip(&work.headers).all(
                |((name, value), (actual_name, actual_value))| {
                    name == actual_name && (value.contains('\u{1}') || value == actual_value)
                },
            );
        if expected["method"].as_str() != Some(&work.method)
            || expected["url"].as_str() != Some(&work.url)
            || expected["body"].as_str().map(str::as_bytes) != Some(work.body.as_slice())
            || !headers_match
        {
            return Err("statement 2: attempt differs from the saved bytes".into());
        }
        let timestamp = record.id.chars().filter(|c| *c != '-').take(12).collect::<String>();
        let since =
            i64::from_str_radix(&timestamp, 16).map_err(|_| "the operation id has no timestamp")?;
        Ok((server::Request { id: record.id, owner: record.owner, since }, closing))
    }
    fn saved(&self, work: &Work<Capability>) -> Result<(Record, serde_json::Value, bool), String> {
        let record = self
            .records()
            .into_iter()
            .find(|r| {
                work.url.contains(&r.id) || work.headers.iter().any(|(_, v)| v.contains(&r.id))
            })
            .ok_or("statement 2: request leaves without its record")?;
        let saved: serde_json::Value =
            serde_json::from_str(&record.request).map_err(|e| e.to_string())?;
        let closing = record
            .closing
            .as_ref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .is_some_and(|r| match self.core.http_owner(&work.capability) {
                Some(exact_core_engine::HttpOwner::Mutation(source)) => {
                    r["source"].as_str() == Some(source)
                }
                _ => {
                    r["url"].as_str() == Some(work.url.as_str())
                        && r["method"].as_str() == Some(work.method.as_str())
                        && r["body"].as_str().map(str::as_bytes) == Some(work.body.as_slice())
                }
            });
        let expected = if closing {
            serde_json::from_str(record.closing.as_deref().unwrap()).map_err(|e| e.to_string())?
        } else {
            saved
        };
        Ok((record, expected, closing))
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // A paused worker must finish before the runtime joins it.
        if self.store.paused() {
            self.store.abort();
        }
    }
}
