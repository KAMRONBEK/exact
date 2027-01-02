//! The app's machine and each window's ordinary transport and reply turns.
use super::*;
use exact_core_plan::{kept_mutations::Intent, WorkFailure};
use exact_kept::{Call as KeptCall, Effect, End, Input, Machine, Outcome, Record, State};
use exact_kept_store::{
    driver::{Answer, Change, Driver},
    Records,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

mod hold;
#[cfg(exact_engine_development)]
mod verification;
#[cfg(exact_engine_development)]
pub use verification::KeptEvent;

#[derive(Default)]
pub(crate) struct Shared(pub Mutex<Option<Runtime>>);

type Key = (String, String);

pub(crate) struct Runtime {
    machines: BTreeMap<Key, Machine>,
    present: BTreeSet<Key>,
    auth_epoch: u64,
    ids: BTreeMap<String, Key>,
    wakes: BTreeMap<Key, i64>,
    timer_revision: u64,
    load_failed: bool,
    store: Driver,
    pub(super) launched: bool,
    mutations: BTreeSet<String>,
    pub wake: Option<i64>,
    // Window order decides who can take over a reply. Each window consumes new sends once.
    windows: Vec<(u64, BTreeSet<Key>)>,
    window_owners: BTreeMap<u64, BTreeMap<String, String>>,
    carriers: BTreeMap<String, u64>,
    #[cfg(exact_servers)]
    rejections: Vec<(Key, u32, Effect)>,
    removing: BTreeSet<String>,
    tells: BTreeMap<String, Key>,
    pub(super) events: BTreeMap<u64, Vec<Effect>>,
    seed: u64,
    revision: u64,
    storage: usize,
    last_time: i64,
    #[cfg(exact_engine_development)]
    verification: verification::Verification,
}
impl Runtime {
    fn new(
        open: impl FnMut() -> std::io::Result<Box<dyn Records>> + Send + 'static,
        app: &crate::app::ExactApp,
    ) -> Self {
        let mutations = app
            .plan()
            .kept_mutations
            .iter()
            .map(|r| {
                app.plan()
                    .str(app.plan().mutations[r.mutation.0 as usize].name)
                    .to_owned()
            })
            .collect();
        Self {
            machines: BTreeMap::new(),
            present: BTreeSet::new(),
            auth_epoch: app.auth_epoch(),
            ids: BTreeMap::new(),
            wakes: BTreeMap::new(),
            timer_revision: 0,
            load_failed: false,
            store: Driver::retrying(open, app.storage_wake()),
            launched: false,
            mutations,
            wake: None,
            windows: Vec::new(),
            window_owners: BTreeMap::new(),
            carriers: BTreeMap::new(),
            #[cfg(exact_servers)]
            rejections: Vec::new(),
            removing: BTreeSet::new(),
            tells: BTreeMap::new(),
            events: BTreeMap::new(),
            seed: 0,
            revision: 0,
            storage: 0,
            last_time: 0,
            #[cfg(exact_engine_development)]
            verification: Default::default(),
        }
    }
    fn random(&mut self) -> u64 {
        self.seed = self.seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn id(&mut self, now: i64) -> String {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&self.random().to_be_bytes());
        bytes[8..].copy_from_slice(&self.random().to_be_bytes());
        exact_kept_store::uuid(now, bytes)
    }
    fn operations(&self) -> impl Iterator<Item = (&Record, State)> {
        self.machines.values().flat_map(Machine::operations)
    }
    fn snapshot(&mut self, window: u64, accepted: &mut BTreeSet<Key>) -> Vec<(Record, State)> {
        if let Some((_, sends)) = self.windows.iter_mut().find(|(id, _)| *id == window) {
            accepted.append(sends);
        }
        self.operations().map(|(r, s)| (r.clone(), s)).collect()
    }
    fn has_owner(&self, key: &Key) -> bool {
        self.window_owners
            .values()
            .any(|owners| owners.get(&key.0) == Some(&key.1))
    }
    fn carrier(&self, key: &Key, id: &str) -> Option<u64> {
        self.carriers
            .get(id)
            .copied()
            .filter(|w| {
                self.window_owners
                    .get(w)
                    .is_some_and(|o| o.get(&key.0) == Some(&key.1))
            })
            .or_else(|| {
                self.windows.iter().map(|(id, _)| *id).find(|w| {
                    self.window_owners
                        .get(w)
                        .is_some_and(|o| o.get(&key.0) == Some(&key.1))
                })
            })
    }
    fn ensure(&mut self, key: Key, records: Vec<(String, String)>, now: i64) {
        if self.machines.contains_key(&key) {
            return;
        }
        for (id, _) in &records {
            self.ids.insert(id.clone(), key.clone());
        }
        let present = self.has_owner(&key);
        let owner = if present {
            self.present.insert(key.clone());
            key.1.clone()
        } else {
            format!("\0{}", key.1)
        };
        self.machines.insert(key.clone(), Machine::default());
        self.step_for(
            &key,
            Input::Launch {
                records,
                owner,
                now,
            },
        );
    }
    fn activate(&mut self, key: &Key, now: i64) {
        if self.present.insert(key.clone()) {
            self.step_for(
                key,
                Input::Owner {
                    owner: key.1.clone(),
                    now,
                },
            );
        }
    }
    fn set_window(&mut self, window: u64, owners: BTreeMap<String, String>, now: i64) {
        if self.window_owners.insert(window, owners.clone()).is_none() {
            self.windows.push((window, BTreeSet::new()));
        }
        if self.launched {
            for (name, owner) in owners {
                self.ensure((name, owner), Vec::new(), now);
            }
            self.sync_presence(now);
        }
    }
    fn sync_presence(&mut self, now: i64) {
        let keys: Vec<_> = self.machines.keys().cloned().collect();
        for key in keys {
            let present = self.has_owner(&key);
            if present != self.present.contains(&key) {
                if present {
                    self.present.insert(key.clone());
                } else {
                    self.present.remove(&key);
                }
                self.step_for(
                    &key,
                    Input::Owner {
                        owner: if present {
                            key.1.clone()
                        } else {
                            format!("\0{}", key.1)
                        },
                        now,
                    },
                );
            }
        }
        self.route(now);
        let old_wake = self.wake;
        self.machines
            .retain(|key, machine| self.present.contains(key) || !machine.is_empty());
        self.wakes.retain(|key, _| self.machines.contains_key(key));
        self.wake = self.wakes.values().copied().min();
        if old_wake != self.wake {
            self.timer_revision += 1;
        }
        self.ids.retain(|_, key| self.machines.contains_key(key));
        self.carriers
            .retain(|id, _| self.ids.contains_key(id) || self.tells.contains_key(id));
    }
    fn step(&mut self, input: Input) {
        let key = match &input {
            Input::Send { record, .. } => {
                let key = (record.mutation.clone(), record.owner.clone());
                self.ids.insert(record.id.clone(), key.clone());
                Some(key)
            }
            Input::Stored { id, .. } | Input::Ended { id, .. } | Input::Told { id, .. } => {
                self.ids.get(id).cloned()
            }
            Input::Time(_) => {
                for key in self.machines.keys().cloned().collect::<Vec<_>>() {
                    self.step_for(&key, input.clone());
                }
                return;
            }
            _ => unreachable!(),
        };
        if let Some(key) = key {
            self.step_for(&key, input);
        }
    }
    fn step_for(&mut self, key: &Key, input: Input) {
        let released = match &input {
            Input::Stored { id, succeeded, .. } => self
                .removing
                .remove(id)
                .then_some(id.clone())
                .filter(|_| *succeeded),
            _ => None,
        };
        let random = (self.random() >> 11) as f64 / (1u64 << 53) as f64;
        if matches!(input, Input::Time(_)) {
            self.wakes.remove(key);
            self.wake = self.wakes.values().copied().min();
            self.timer_revision += 1;
        }
        let before: Vec<_> = self
            .operations()
            .map(|(r, s)| (r.id.clone(), s, r.attempts))
            .collect();
        let Some(machine) = self.machines.get_mut(key) else {
            return;
        };
        #[cfg(exact_servers)]
        if matches!(input, Input::Forget { .. }) {
            self.rejections.retain(|(owner, ..)| owner != key);
        }
        let effects = machine.step(input, random);
        let after: Vec<_> = self
            .operations()
            .map(|(r, s)| (r.id.clone(), s, r.attempts))
            .collect();
        if !effects.is_empty() || before != after {
            self.revision += 1;
        }
        for effect in effects {
            if let Effect::Tell { id, .. } = &effect {
                self.tells.insert(id.clone(), key.clone());
            }
            match effect {
                Effect::Save(record) => {
                    self.storage += 1;
                    self.store
                        .submit(Change::Save(record.id.clone(), exact_kept::encode(&record)));
                }
                Effect::Remove(id) => {
                    self.removing.insert(id.clone());
                    self.storage += 1;
                    self.store.submit(Change::Remove(id));
                }
                Effect::Wake(at) => {
                    self.wakes.insert(key.clone(), at);
                    self.wake = self.wakes.values().copied().min();
                    self.timer_revision += 1;
                }
                Effect::Unreadable(_) => {}
                effect => {
                    let id = match &effect {
                        Effect::Start { id, .. } | Effect::Tell { id, .. } | Effect::Cancel(id) => {
                            id
                        }
                        _ => unreachable!(),
                    };
                    let window = if matches!(effect, Effect::Cancel(_)) {
                        self.carriers.get(id).copied()
                    } else {
                        self.carrier(key, id)
                    }
                    .unwrap_or(u64::MAX);
                    self.events.entry(window).or_default().push(effect);
                }
            }
        }
        if let Some(id) = released {
            self.carriers.remove(&id);
        }
    }
    fn route(&mut self, now: i64) {
        let events = core::mem::take(&mut self.events);
        let mut unsent = Vec::new();
        for (old, batch) in events {
            for effect in batch {
                if matches!(effect, Effect::Cancel(_)) {
                    if self.window_owners.contains_key(&old) {
                        self.events.entry(old).or_default().push(effect);
                    }
                    continue;
                }
                let id = match &effect {
                    Effect::Start { id, .. } | Effect::Tell { id, .. } => id,
                    _ => unreachable!(),
                };
                let key = self.ids.get(id).or_else(|| self.tells.get(id));
                let window = key.and_then(|key| self.carrier(key, id));
                if let Some(window) = window {
                    self.carriers.insert(id.clone(), window);
                    self.events.entry(window).or_default().push(effect);
                } else if matches!(effect, Effect::Start { .. }) {
                    unsent.push(id.clone());
                }
            }
        }
        for id in unsent {
            self.step(Input::Ended {
                id,
                end: End::Unsent,
                now,
            });
        }
    }
    pub(super) fn poll(&mut self, now: i64, fired: bool) {
        for answer in self.store.answers() {
            match answer {
                Answer::Loaded(Ok((records, seed))) => {
                    self.seed = u64::from_be_bytes(seed[..8].try_into().unwrap());
                    self.load_failed = false;
                    self.launched = true;
                    let mut groups: BTreeMap<Key, Vec<(String, String)>> = BTreeMap::new();
                    for (id, text) in records {
                        if let Some(r) = exact_kept::decode(&text) {
                            if self.mutations.contains(&r.mutation)
                                && serde_json::from_str::<Request>(&r.request)
                                    .is_ok_and(|v| v.version == 1)
                                && r.closing.as_ref().is_none_or(|v| {
                                    serde_json::from_str::<Request>(v).is_ok_and(|v| v.version == 1)
                                })
                            {
                                groups
                                    .entry((r.mutation, r.owner))
                                    .or_default()
                                    .push((id, text));
                            }
                        }
                    }
                    for (key, records) in groups {
                        self.ensure(key, records, now);
                    }
                    for owners in self.window_owners.values().cloned().collect::<Vec<_>>() {
                        for key in owners {
                            self.ensure(key, Vec::new(), now);
                        }
                    }
                }
                Answer::Loaded(Err(_)) => self.load_failed = true,
                Answer::Stored { id, succeeded } => {
                    self.storage = self.storage.saturating_sub(1);
                    self.step(Input::Stored { id, succeeded, now });
                }
            }
        }
        if self.launched && (fired || now < self.last_time || self.wake.is_some_and(|at| at <= now))
        {
            self.step(Input::Time(now));
        }
        self.last_time = now;
    }
    pub(crate) fn leave(&mut self, window: u64, now: i64) {
        self.windows.retain(|(id, _)| *id != window);
        self.window_owners.remove(&window);
        let lost: Vec<_> = self
            .carriers
            .iter()
            .filter(|(_, w)| **w == window)
            .map(|(id, _)| id.clone())
            .collect();
        let tells = self
            .events
            .remove(&window)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| matches!(e, Effect::Tell { .. }));
        self.events.entry(u64::MAX).or_default().extend(tells);
        for id in lost {
            self.step(Input::Ended {
                id,
                end: End::Lost,
                now,
            });
        }
        self.sync_presence(now);
    }
}

impl crate::app::ExactApp {
    /// Native hosts give this app one private folder. Its worker opens and reads it.
    pub fn set_kept_folder(self: &Arc<Self>, folder: impl AsRef<std::path::Path>) {
        let folder = folder.as_ref().to_owned();
        *self.kept_mutations.0.lock().unwrap() = Some(Runtime::new(
            move || Ok(Box::new(exact_kept_store::Store::open(&folder)?) as Box<dyn Records>),
            self,
        ));
    }
    /// Install storage before opening the app's windows. Its worker owns all file operations.
    pub fn set_kept_store(self: &Arc<Self>, store: Box<dyn Records>) {
        let mut store = Some(store);
        *self.kept_mutations.0.lock().unwrap() =
            Some(Runtime::new(move || Ok(store.take().unwrap()), self));
    }
    /// Release a refused app's store off the caller's thread. Later sends fail with storage.
    pub fn release_kept(&self) {
        let unavailable = Runtime::new(|| Ok(Box::new(exact_kept_store::Unavailable)), self);
        let previous = self.kept_mutations.0.lock().unwrap().replace(unavailable);
        std::thread::spawn(move || drop(previous));
    }
}

#[derive(Default)]
pub(crate) struct Local {
    app: Option<Arc<crate::app::ExactApp>>,
    pub busy: bool,
    pub time: bool,
    seen: Option<u64>,
    pending: BTreeMap<Key, bool>,
    tell_retry: Option<f64>,
    pub(super) adopted: bool,
    pub(super) projecting: bool,
    pub(super) input_writes: Option<Vec<Write>>,
    clock: Option<Box<dyn FnMut() -> i64>>,
    epoch: Option<i64>,
    visible: BTreeMap<usize, String>,
    sampled_engine: f64,
    alarm: Option<(u64, f64)>,
    intents: Vec<Queued>,
    calls: BTreeMap<u64, Attempt>,
    out: Vec<Work<Capability>>,
    #[cfg(exact_engine_development)]
    release_observer: Option<Box<dyn Fn(&Work<Capability>)>>,
}
struct Queued {
    intent: Intent,
    since: i64,
    owner: String,
}
struct Attempt {
    id: String,
    index: usize,
    call: KeptCall,
    request: Request,
    cap: Capability,
    // Elapsed milliseconds on this window's clock.
    until: f64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Request {
    version: u32,
    pointer: String,
    graphql: bool,
    mutation: String,
    owner: String,
    source: String,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
    timeout: u32,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedAnswer {
    body: String,
    pointer: String,
    graphql: bool,
}
impl Request {
    fn build(
        plan: &exact_plan::Plan,
        link: exact_core_data::FetchLink,
        source: &str,
        args: &[exact_plan::Value],
    ) -> Result<Self, WorkFailure> {
        let row = plan
            .fetch_named(source)
            .ok_or_else(WorkFailure::unspecified)?;
        let request = (link.request)(plan, row, args, Some(""))?;
        Ok(Self {
            version: 1,
            owner: String::new(),
            mutation: String::new(),
            pointer: plan.str(row.pointer).into(),
            graphql: plan.str(row.body) == "graphql",
            source: source.into(),
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: String::from_utf8(request.body).map_err(|_| WorkFailure::unspecified())?,
            timeout: plan.request_timeout(row.source).unwrap_or(60_000),
        })
    }
    fn saved(&self, id: &str, mutation: &str, owner: &str) -> String {
        let mut request = self.clone();
        request.mutation = mutation.into();
        request.owner = owner.into();
        request.url = request.url.replace("{operation}", id);
        for (_, value) in &mut request.headers {
            *value = value.replace("{operation}", id);
        }
        serde_json::to_string(&request).unwrap()
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub fn set_kept_clock(&mut self, clock: Box<dyn FnMut() -> i64>) {
        self.kept_mutations.clock = Some(clock);
    }
    pub fn set_kept_epoch(&mut self, epoch: i64) {
        self.kept_mutations.epoch = Some(epoch);
    }
    fn kept_now(&mut self) -> i64 {
        if let Some(epoch) = self.kept_mutations.epoch {
            return epoch.saturating_add(self.session.as_ref().map_or(0, |s| s.now() as i64));
        }
        self.kept_mutations.clock.as_mut().map_or_else(
            || {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64
            },
            |clock| clock(),
        )
    }
    pub fn share_kept(&mut self, app: Arc<crate::app::ExactApp>) {
        self.kept_mutations.seen = None;
        self.kept_mutations.app = Some(app);
    }
    fn kept_app(&self) -> Option<Arc<crate::app::ExactApp>> {
        self.kept_mutations
            .app
            .as_ref()
            .or(self.window.app.as_ref())
            .cloned()
    }
    pub(crate) fn retry_kept_read(&self) {
        if let Some(app) = self.kept_app() {
            let guard = app.kept_mutations.0.lock().unwrap();
            if let Some(runtime) = guard.as_ref() {
                if !runtime.launched {
                    runtime.store.retry();
                }
            }
        }
    }
    pub(crate) fn poll_kept(&mut self) {
        if !DATA
            || self.kept_mutations.busy
            || self.plan.kept_mutations.is_empty()
            || self.session.is_none()
        {
            return;
        }
        let app = self.kept_app().unwrap_or_else(|| {
            let app = crate::app::ExactApp::new(self.plan.clone());
            self.kept_mutations.app = Some(app.clone());
            app
        });
        self.kept_mutations.busy = true;
        let now = self.kept_now();
        self.kept_mutations.sampled_engine = self
            .read_live_now()
            .unwrap_or_else(|| self.session.as_ref().unwrap().now());
        let window = self.view.scene.session();
        let mut owners: BTreeMap<_, _> = self
            .plan
            .kept_mutations
            .iter()
            .map(|row| {
                (
                    self.plan
                        .str(self.plan.mutations[row.mutation.0 as usize].name)
                        .to_owned(),
                    self.kept_owner(row.owner),
                )
            })
            .collect();
        let epoch = app.auth_epoch();
        let ready = self.window.app.is_none() || self.window.seen_auth_epoch == epoch;
        let ready = ready && self.session.as_ref().unwrap().kept_accounts_ready() != Some(false);
        owners.retain(|_, owner| owner.is_empty() || ready);
        for (intent, owner) in self.session.as_mut().unwrap().take_owned_kept_intents() {
            #[cfg(exact_engine_development)]
            let owner = self.verified_owner(&intent, owner);
            self.kept_mutations.intents.push(Queued {
                intent,
                since: now,
                owner,
            });
        }
        let waits;
        let mut accepted = BTreeSet::new();
        let (events, operations, changed) = {
            let mut guard = app.kept_mutations.0.lock().unwrap();
            let runtime = guard.get_or_insert_with(|| Runtime::without_store(&app));
            if runtime.auth_epoch != epoch {
                runtime.auth_epoch = epoch;
                for owners in runtime.window_owners.values_mut() {
                    owners.retain(|_, owner| owner.is_empty());
                }
                runtime.sync_presence(now);
            }
            let revision = runtime.revision;
            if !runtime.window_owners.contains_key(&window) {
                runtime.set_window(window, owners.clone(), now);
            }
            let fired = self
                .kept_mutations
                .alarm
                .is_some_and(|(_, at)| at <= self.kept_mutations.sampled_engine);
            runtime.poll(now, fired || core::mem::take(&mut self.kept_mutations.time));
            if self.kept_mutations.alarm.map(|a| a.0) != Some(runtime.timer_revision) {
                self.kept_mutations.alarm = runtime.wake.map(|at| {
                    (
                        runtime.timer_revision,
                        self.kept_mutations.sampled_engine
                            + at.saturating_sub(now).clamp(0, 86_400_000) as f64,
                    )
                });
            }
            waits = !runtime.launched && !runtime.load_failed;
            let queued = core::mem::take(&mut self.kept_mutations.intents);
            if waits {
                self.hold_kept_intents(queued);
            } else {
                self.apply_kept_intents(runtime, queued, window, now);
            }
            // The runtime's revision stands while another window still has this window's last owner.
            let same_owners = runtime.window_owners.get(&window) == Some(&owners);
            runtime.set_window(window, owners.clone(), now);
            #[cfg(exact_servers)]
            runtime.release_rejection(window);
            if !waits
                && same_owners
                && self.kept_mutations.seen == Some(runtime.revision)
                && runtime.events.get(&window).is_none_or(Vec::is_empty)
                && self
                    .kept_mutations
                    .calls
                    .values()
                    .all(|a| a.until > self.kept_mutations.sampled_engine)
            {
                self.kept_mutations.busy = false;
                return;
            }
            self.kept_mutations.seen = Some(runtime.revision);
            let events = runtime.events.remove(&window).unwrap_or_default();
            let operations = runtime.snapshot(window, &mut accepted);
            (events, operations, revision)
        };
        let mut acted = false;
        let mut started = false;
        for effect in events {
            match effect {
                Effect::Start { id, call, request } => {
                    acted = true;
                    let before = self.kept_mutations.out.len();
                    self.start_kept(id, call, request, now);
                    started |= self.kept_mutations.out.len() > before;
                }
                Effect::Cancel(id) => {
                    acted = true;
                    self.cancel_kept(&id);
                }
                Effect::Tell { id, outcome } => {
                    if self
                        .kept_mutations
                        .tell_retry
                        .is_some_and(|at| at > self.kept_mutations.sampled_engine)
                    {
                        if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                            runtime
                                .events
                                .entry(window)
                                .or_default()
                                .push(Effect::Tell { id, outcome });
                        }
                        continue;
                    }
                    self.kept_mutations.tell_retry = None;
                    acted = true;
                    let descriptor = app
                        .kept_mutations
                        .0
                        .lock()
                        .unwrap()
                        .as_ref()
                        .and_then(|r| r.tells.get(&id).cloned());
                    if let Some((mutation, owner)) = descriptor {
                        let Some(index) = self
                            .plan
                            .mutations
                            .iter()
                            .position(|m| self.plan.str(m.name) == mutation)
                        else {
                            continue;
                        };
                        let row = self
                            .plan
                            .kept_mutations
                            .iter()
                            .find(|r| r.mutation.0 as usize == index)
                            .unwrap();
                        let owner_code = row.owner;
                        let actor = self.kept_owner(owner_code);
                        if actor != owner {
                            continue;
                        }
                        #[cfg(exact_engine_development)]
                        self.observe_kept_outcome(&id);
                        #[cfg(exact_engine_development)]
                        let failure = match &outcome {
                            Outcome::Failed(f) => Some(f.code.clone()),
                            _ => None,
                        };
                        let retry = outcome.clone();
                        let answer = match outcome {
                            Outcome::Done(text) => self
                                .decode_kept(index, &text)
                                .ok_or_else(exact_core_plan::WorkFailure::retired),
                            Outcome::Failed(f) => Err(exact_core_plan::WorkFailure::new(
                                &f.code, &f.message, &f.reason,
                            )),
                            Outcome::Lost => Err(exact_core_plan::WorkFailure::retired()),
                        };
                        #[cfg(exact_engine_development)]
                        let handled = answer.is_ok() || failure.is_some();
                        self.project_kept(&operations, &mut accepted);
                        // A retired answer runs no handler, but the server may have applied the
                        // write, so its turn asks the resources of `refreshes` again.
                        let issued = self.session.as_mut().unwrap().prepare_kept_reply(index);
                        let cap = match issued {
                            Ok(cap) => cap,
                            Err(_) => {
                                if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut()
                                {
                                    runtime
                                        .events
                                        .entry(window)
                                        .or_default()
                                        .push(Effect::Tell { id, outcome: retry });
                                }
                                self.kept_mutations.tell_retry =
                                    Some(self.kept_mutations.sampled_engine + 1000.);
                                continue;
                            }
                        };
                        let delivered = self
                            .session
                            .as_mut()
                            .unwrap()
                            .deliver_answer_at(cap, answer, None);
                        if delivered.is_err() {
                            let _ = self
                                .session
                                .as_mut()
                                .unwrap()
                                .kept_transport(None, Some(cap));
                        }
                        match delivered {
                            Ok(receipt) => {
                                let turn = self.recorded();
                                self.record_root_state(Ok(receipt.writes));
                                if let Some((action, error)) = receipt.refused {
                                    let (reason, _) = refusal::Reason::delivery(action, error);
                                    self.log.refused.push((turn, reason));
                                }
                                #[cfg(exact_engine_development)]
                                if handled {
                                    self.observe_kept_handler(&id, index, &actor, failure);
                                }
                            }
                            Err(error) => {
                                self.record_root_state(Err(error));
                            }
                        }

                        self.project_kept(&operations, &mut accepted);
                        if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                            let queued = self
                                .session
                                .as_mut()
                                .unwrap()
                                .take_owned_kept_intents()
                                .into_iter()
                                .map(|(intent, owner)| Queued {
                                    intent,
                                    since: now,
                                    owner,
                                })
                                .collect();
                            self.apply_kept_intents(runtime, queued, window, now);
                            runtime.tells.remove(&id);
                            runtime.step(Input::Told { id, now });
                            let owners = self
                                .plan
                                .kept_mutations
                                .iter()
                                .map(|row| {
                                    let name = self.plan.mutations[row.mutation.0 as usize].name;
                                    let owner =
                                        self.session.as_ref().unwrap().kept_owner(row.owner);
                                    #[cfg(exact_engine_development)]
                                    let owner = runtime.verification_owner(row.owner, owner);
                                    (self.plan.str(name).to_owned(), owner)
                                })
                                .collect();
                            runtime.set_window(window, owners, now);
                        }
                    }
                }
                _ => {}
            }
        }
        let expired: Vec<_> = self
            .kept_mutations
            .calls
            .iter()
            .filter(|(_, a)| a.until <= self.kept_mutations.sampled_engine)
            .map(|(&t, _)| t)
            .collect();
        for ticket in expired {
            self.end_kept(
                ticket,
                Reply::Failed {
                    kind: FailureKind::Timeout,
                    message: "the request took too long".into(),
                },
            );
        }
        let withdrawn: Vec<_> = self
            .kept_mutations
            .out
            .iter()
            .filter_map(|work| {
                let attempt = self.kept_mutations.calls.get(&work.capability.ticket())?;
                let row = self
                    .plan
                    .kept_mutations
                    .iter()
                    .find(|r| r.mutation.0 as usize == attempt.index)?;
                (self.kept_owner(row.owner) != attempt.request.owner)
                    .then_some(work.capability.ticket())
            })
            .collect();
        self.kept_mutations
            .out
            .retain(|work| !withdrawn.contains(&work.capability.ticket()));
        for ticket in withdrawn {
            self.end_kept(
                ticket,
                Reply::Failed {
                    kind: FailureKind::Unsent,
                    message: "the owner changed before sending".into(),
                },
            );
        }
        let (operations, revision, follow_up) = {
            let mut guard = app.kept_mutations.0.lock().unwrap();
            let runtime = guard.as_mut().unwrap();
            #[cfg(exact_servers)]
            let follow_up = self.kept_mutations.tell_retry.is_none()
                && runtime.ready_rejection(window).is_some();
            #[cfg(not(exact_servers))]
            let follow_up = false;
            (
                runtime.snapshot(window, &mut accepted),
                runtime.revision,
                follow_up,
            )
        };
        self.project_kept(&operations, &mut accepted);
        self.kept_mutations.seen = Some(revision);
        self.kept_mutations.busy = false;
        if self.kept_mutations.input_writes.is_none() && (acted || changed != revision) {
            self.kept_mutations.adopted = true;
        }
        if follow_up
            || !waits && !self.kept_mutations.intents.is_empty()
            || (started && self.kept_mutations.input_writes.is_none())
        {
            app.wake_window(window);
        }
        if changed != revision {
            app.wake_siblings(window);
        }
    }
    pub(crate) fn kept_owner(&self, code: exact_plan::Code) -> String {
        let owner = self.session.as_ref().unwrap().kept_owner(code);
        #[cfg(exact_engine_development)]
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_ref() {
                return runtime.verification_owner(code, owner);
            }
        }
        owner
    }
    fn apply_kept_intents(
        &mut self,
        runtime: &mut Runtime,
        queued: Vec<Queued>,
        window: u64,
        now: i64,
    ) {
        for Queued {
            intent,
            since,
            owner,
        } in queued
        {
            let index = match &intent {
                Intent::Send { index, .. } | Intent::Forget(index) => *index,
            };
            let key = (
                self.plan.str(self.plan.mutations[index].name).to_owned(),
                owner.clone(),
            );
            if runtime.launched {
                runtime.ensure(key.clone(), Vec::new(), now);
                runtime.activate(&key, now);
            }
            match intent {
                Intent::Forget(_) if !runtime.launched => {}
                Intent::Forget(_) => {
                    #[cfg(exact_engine_development)]
                    runtime.observe_clear(&key);
                    runtime.step_for(
                        &key,
                        Input::Forget {
                            mutation: key.0.clone(),
                            now,
                        },
                    );
                }
                Intent::Send {
                    index,
                    source,
                    args,
                } => {
                    let row = self
                        .plan
                        .kept_mutations
                        .iter()
                        .find(|r| r.mutation.0 as usize == index)
                        .unwrap();
                    let name = self.plan.str(self.plan.mutations[index].name);
                    let queue = self.plan.mutations[index].mode == exact_plan::MutationMode::Queue;
                    if !queue && self.kept_mutations.pending.get(&key) == Some(&true) {
                        continue;
                    }
                    let id = runtime.id(since);
                    let link = self.admitted.links().fetches.unwrap();
                    let request = if runtime.launched {
                        Request::build(&self.plan, link, self.plan.str(source), &args)
                    } else {
                        Err(WorkFailure::new(
                            "storage",
                            "kept storage could not be read",
                            "",
                        ))
                    };
                    let request = match request {
                        Ok(request) => request.saved(&id, name, &owner),
                        Err(cause) => {
                            runtime.reject(window, id, key, cause, queue);
                            continue;
                        }
                    };
                    let mut record = Record::new(
                        id.clone(),
                        name.into(),
                        owner,
                        since,
                        since.saturating_add(row.keep_ms as i64),
                        request,
                    );
                    if let Some(source) = row.closes {
                        record.closing = Request::build(
                            &self.plan,
                            link,
                            self.plan.str(self.plan.sources[source.0 as usize].name),
                            &[],
                        )
                        .ok()
                        .map(|r| r.saved(&id, name, &record.owner));
                        record.close_until = since.saturating_add(row.within_ms as i64);
                    }
                    #[cfg(exact_engine_development)]
                    let observed = (
                        record.owner.clone(),
                        runtime
                            .operations()
                            .filter(|(r, _)| r.mutation == name && r.owner == record.owner)
                            .map(|(r, _)| r.id.clone())
                            .collect(),
                    );
                    runtime.carriers.insert(id.clone(), window);
                    runtime.step(Input::Send { record, queue, now });
                    let created = runtime.operations().any(|(r, _)| r.id == id);
                    if created {
                        for (id, sends) in &mut runtime.windows {
                            if *id == window
                                || runtime.window_owners[id].get(&key.0) == Some(&key.1)
                            {
                                sends.insert(key.clone());
                            }
                        }
                    }
                    if !created && !runtime.tells.contains_key(&id) {
                        runtime.carriers.remove(&id);
                    } else {
                        #[cfg(exact_engine_development)]
                        if runtime.verification.enabled {
                            runtime.verification.events.push(KeptEvent::Send {
                                id,
                                mutation: name.into(),
                                owner: observed.0,
                                cleared: observed.1,
                            });
                        }
                    }
                }
            }
        }
    }
    fn decode_kept(&self, index: usize, answer: &str) -> Option<exact_plan::Value> {
        let answer: SavedAnswer = serde_json::from_str(answer).ok()?;
        exact_core_fetch::decode_saved(
            &self.plan,
            self.plan.mutations[index].ty,
            answer.body.as_bytes(),
            &answer.pointer,
            answer.graphql,
        )
    }
    fn project_kept(&mut self, operations: &[(Record, State)], accepted: &mut BTreeSet<Key>) {
        use exact_plan::Value;
        let mut resets = Vec::new();
        let mut writes = Vec::new();
        let mut flags = Vec::new();
        let mut pending_updates = Vec::new();
        let session = self.session.as_ref().unwrap();
        for row in &self.plan.kept_mutations {
            let index = row.mutation.0 as usize;
            let mutation = &self.plan.mutations[index];
            let name = self.plan.str(mutation.name);
            let owner = self.kept_owner(row.owner);
            let records: Vec<_> = operations
                .iter()
                .filter(|(r, _)| r.mutation == name && r.owner == owner)
                .collect();
            let chosen = records
                .iter()
                .find(|(_, s)| !matches!(s, State::Done | State::Failed | State::Lost))
                .copied()
                .or_else(|| records.last().copied());
            let answer = chosen
                .filter(|(_, state)| *state == State::Done)
                .and_then(|(r, _)| r.answer.as_ref())
                .and_then(|text| self.decode_kept(index, text));
            let unreadable = matches!(chosen, Some((_, State::Done))) && answer.is_none();
            let value = chosen
                .filter(|(_, s)| !matches!(s, State::Done | State::Failed) || unreadable)
                .map_or(Value::NONE, |(r, state)| {
                    Value::some(Value::Record(
                        [
                            Value::str(&r.id),
                            Value::Number(r.since as f64),
                            Value::Number(r.attempts as f64),
                            Value::str(if unreadable {
                                "lost"
                            } else {
                                match state {
                                    State::Waiting => "waiting",
                                    State::Sending => "sending",
                                    State::Checking => "checking",
                                    State::Closing => "closing",
                                    State::Lost => "lost",
                                    State::Done => "done",
                                    State::Failed => "failed",
                                }
                            }),
                        ]
                        .into(),
                    ))
                });
            let current = chosen.map(|(r, _)| r.id.clone());
            let key = (name.to_owned(), owner);
            let changed = self.kept_mutations.visible.get(&index) != current.as_ref();
            let answer = answer.map(Value::some);
            // A send clears the previous failure. Another window may already have its answer.
            if accepted.contains(&key) {
                resets.push((mutation.slot, answer.unwrap_or(Value::NONE)));
            } else if let Some(value) = answer.or_else(|| changed.then_some(Value::NONE)) {
                if session.slot(mutation.slot) != Some(&value) {
                    writes.push((mutation.slot, value));
                }
            }
            if changed {
                if let Some(id) = current {
                    self.kept_mutations.visible.insert(index, id);
                } else {
                    self.kept_mutations.visible.remove(&index);
                }
            }
            if session.slot(row.operation) != Some(&value) {
                writes.push((row.operation, value));
            }
            let pending = records
                .iter()
                .any(|(_, s)| !matches!(s, State::Done | State::Failed | State::Lost));
            let waits = (self.kept_mutations.intents.iter()).any(|q| q.sends(index, &key.1));
            #[cfg(exact_servers)]
            let waits = waits
                || (self.kept_app()).is_some_and(|app| {
                    let runtime = app.kept_mutations.0.lock().unwrap();
                    runtime.as_ref().is_some_and(|r| r.refused(&key))
                });
            pending_updates.push((key, pending));
            // A waiting send is pending for the app, but it is no operation that refuses a send.
            let pending = pending || waits;
            if session
                .mutation_snapshot(name)
                .is_some_and(|(v, _)| v != Value::Bool(pending))
            {
                flags.push((index, pending));
            }
        }
        accepted.clear();
        let applied = if !writes.is_empty() || !flags.is_empty() || !resets.is_empty() {
            let result = self
                .session
                .as_mut()
                .unwrap()
                .project_kept(writes, flags, resets);
            self.kept_mutations.projecting = true;
            let verdict = self.record_root_state(result);
            self.kept_mutations.projecting = false;
            verdict == Verdict::Accepted
        } else {
            true
        };
        if applied {
            self.kept_mutations.pending.extend(pending_updates);
        }
    }
    fn start_kept(&mut self, id: String, call: KeptCall, saved: String, now: i64) {
        let Ok(request) = serde_json::from_str::<Request>(&saved) else {
            self.unsent_kept(id, now);
            return;
        };
        let Some(index) = self
            .plan
            .mutations
            .iter()
            .position(|m| self.plan.str(m.name) == request.mutation)
        else {
            self.unsent_kept(id, now);
            return;
        };
        let row = self
            .plan
            .kept_mutations
            .iter()
            .find(|r| r.mutation.0 as usize == index);
        let Some(row) = row else {
            self.unsent_kept(id, now);
            return;
        };
        if self.kept_owner(row.owner) != request.owner
            || !self.kept_carries(&request.mutation, &request.owner)
        {
            if let Some(app) = self.kept_app() {
                if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                    runtime.step(Input::Ended {
                        id,
                        end: End::Unsent,
                        now,
                    });
                }
            }
            return;
        }
        let target = exact_core_plan::WorkTarget::Mutation {
            source: self.plan.mutations[index].name,
            index,
            fetch: None,
        };
        let Ok(Some(record)) = self
            .session
            .as_mut()
            .unwrap()
            .kept_transport(Some(target), None)
        else {
            self.unsent_kept(id, now);
            return;
        };
        let mut cap = self.capability(record);
        cap.kept_mutation = true;
        let mut headers = request.headers.clone();
        if let Some(seal) = self.session.as_ref().unwrap().account_seal() {
            for (_, value) in &mut headers {
                let mut text = String::new();
                let mut parts = value.split('\u{1}');
                if let Some(first) = parts.next() {
                    text.push_str(first);
                }
                let mut secret = true;
                for part in parts {
                    if secret {
                        text.push('\u{1}');
                        text.push_str(seal);
                        text.push_str(part);
                        text.push('\u{1}');
                    } else {
                        text.push_str(part);
                    }
                    secret = !secret;
                }
                *value = text;
            }
        }
        self.kept_mutations.calls.insert(
            cap.ticket(),
            Attempt {
                id,
                index,
                call,
                cap: cap.clone(),
                until: self.kept_mutations.sampled_engine + f64::from(request.timeout),
                request: request.clone(),
            },
        );
        self.kept_mutations.out.push(Work {
            capability: cap,
            target: self.plan.str(self.plan.mutations[index].name).into(),
            method: request.method,
            url: request.url,
            headers,
            body: request.body.into_bytes(),
            forced: false,
            cacheable: false,
        });
    }
    fn unsent_kept(&mut self, id: String, now: i64) {
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                runtime.step(Input::Ended {
                    id,
                    end: End::Unsent,
                    now,
                });
            }
            app.wake_window(self.view.scene.session());
        }
    }
    fn kept_carries(&self, name: &str, owner: &str) -> bool {
        self.kept_app().is_some_and(|app| {
            app.kept_mutations
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|r| {
                    r.auth_epoch == app.auth_epoch()
                        && r.window_owners
                            .get(&self.view.scene.session())
                            .is_some_and(|owners| owners.get(name).is_some_and(|v| v == owner))
                })
        })
    }
    fn cancel_kept(&mut self, id: &str) {
        let tickets: Vec<_> = self
            .kept_mutations
            .calls
            .iter()
            .filter(|(_, a)| a.id == id)
            .map(|(&t, _)| t)
            .collect();
        for ticket in tickets {
            if let Some(attempt) = self.kept_mutations.calls.remove(&ticket) {
                let _ = self
                    .session
                    .as_mut()
                    .unwrap()
                    .kept_transport(None, Some(attempt.cap.record));
            }
        }
    }
    pub(crate) fn end_kept(&mut self, ticket: u64, reply: Reply) -> bool {
        let Some(attempt) = self.kept_mutations.calls.remove(&ticket) else {
            return false;
        };
        let now = self.kept_now();
        let end = match reply {
            Reply::Failed {
                kind: FailureKind::Unsent,
                ..
            } => End::Unsent,
            Reply::Response { status, body, .. } if (200..300).contains(&status) => {
                let mutation = &self.plan.mutations[attempt.index];
                let ty = if attempt.call == KeptCall::Closing {
                    self.plan.slot(mutation.slot).ty
                } else {
                    mutation.ty
                };
                let value = exact_core_fetch::decode_saved(
                    &self.plan,
                    ty,
                    &body,
                    &attempt.request.pointer,
                    attempt.request.graphql,
                );
                match value {
                    Some(exact_plan::Value::Option(None)) if attempt.call == KeptCall::Closing => {
                        End::None
                    }
                    Some(_) => String::from_utf8(body)
                        .map(|body| {
                            End::Answer(
                                serde_json::to_string(&SavedAnswer {
                                    body,
                                    pointer: attempt.request.pointer.clone(),
                                    graphql: attempt.request.graphql,
                                })
                                .unwrap(),
                            )
                        })
                        .unwrap_or(End::Lost),
                    None => End::Lost,
                }
            }
            Reply::Response { status, body, .. }
                if (400..500).contains(&status) && !matches!(status, 408 | 409 | 425 | 429) =>
            {
                let reason = self
                    .admitted
                    .links()
                    .fetches
                    .and_then(|l| l.failure)
                    .zip(self.plan.fetch_named(&attempt.request.source))
                    .map_or_else(String::new, |(failure, row)| {
                        (failure.http_reason)(&self.plan, row, &body)
                    });
                End::Refused(exact_kept::Failure {
                    code: if reason.is_empty() {
                        "error".into()
                    } else {
                        reason.clone()
                    },
                    message: format!("{}: HTTP {status}", attempt.request.source),
                    reason,
                })
            }
            _ => End::Lost,
        };
        let _ = self
            .session
            .as_mut()
            .unwrap()
            .kept_transport(None, Some(attempt.cap.record));
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                runtime.step(Input::Ended {
                    id: attempt.id,
                    end,
                    now,
                });
            }
            app.wake_siblings(u64::MAX);
        }
        true
    }
    /// Whether storage still owes an answer, for an isolated test's settling wait.
    pub fn kept_storage_waits(&self) -> bool {
        if !self.plan.has_kept_mutations() {
            return false;
        }
        self.kept_app().is_some_and(|app| {
            app.kept_mutations
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|r| (!r.launched && !r.load_failed) || r.storage != 0)
        })
    }
    pub(crate) fn kept_work(&mut self) -> Vec<Work<Capability>> {
        self.poll_kept();
        let work = core::mem::take(&mut self.kept_mutations.out);
        #[cfg(exact_engine_development)]
        if let Some(observe) = &self.kept_mutations.release_observer {
            for request in &work {
                observe(request);
            }
        }
        work
    }
    pub(crate) fn close_kept(&mut self) {
        let now = self.kept_now();
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                runtime.leave(self.view.scene.session(), now);
            }
            app.unregister_window(self.view.scene.session());
            app.wake_siblings(self.view.scene.session());
        }
    }
    pub(crate) fn kept_deadline(&self) -> Option<Deadline> {
        let wake = self.kept_mutations.alarm.map(|(_, at)| at);
        let at_ms = self
            .kept_mutations
            .calls
            .values()
            .map(|a| a.until)
            .chain(wake)
            .chain(self.kept_mutations.tell_retry)
            .min_by(f64::total_cmp)?;
        let now_ms = self.session.as_ref()?.now();
        Some(Deadline {
            at_ms: at_ms.min(now_ms + 86_400_000.),
            now_ms,
            tolerance_ms: 0.,
        })
    }
    pub(crate) fn kept_source(&self, ticket: u64) -> Option<&str> {
        self.kept_mutations
            .calls
            .get(&ticket)
            .filter(|a| {
                self.plan
                    .kept_mutations
                    .iter()
                    .find(|r| r.mutation.0 as usize == a.index)
                    .is_some_and(|r| {
                        self.kept_owner(r.owner) == a.request.owner
                            && self.kept_carries(&a.request.mutation, &a.request.owner)
                    })
            })
            .map(|a| a.request.source.as_str())
    }
    // An in-flight attempt saves its answer after sign-out; Tell still checks its owner.
    pub(crate) fn kept_admits(&self, cap: &Capability) -> bool {
        cap.is_kept_mutation()
            && self
                .kept_mutations
                .calls
                .get(&cap.ticket())
                .is_some_and(|a| a.cap.same_issue(cap))
    }
    pub(crate) fn kept_limit(&self, ticket: u64) -> Option<u32> {
        self.kept_mutations
            .calls
            .get(&ticket)
            .map(|a| a.request.timeout)
    }
}
