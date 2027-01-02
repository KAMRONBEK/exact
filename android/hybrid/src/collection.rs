//! The records an app keeps on the device (LLP 1172.026.006 §9).
//!
//! The owner thread runs the collection's engine, and `exact.partition` opens, reads and syncs
//! the store. A session of any other app holds the core engine alone.

use crate::core_engine::CoreEngine;
use crate::window::AndroidApp;
use exact_collection_door::{CollectionReply, CollectionWork, Collections};
use exact_core_engine::ExactApp;
use exact_engine_api::{Engine, Event, KeptAnswers, Refusal, Verdict, Viewport};
use exact_engine_origin::{Collecting, CollectionCapability, CollectionLinks, Origin};
use exact_origin_home::{
    threads::{self, Remote, Said, Seat, Tally},
    Home,
};
use exact_origin_start::{Collection, ProductLinks, Progress, StartRefused, Started, Why};
use exact_origin_start::{Ended, Launched};
use exact_origin_state::Draws;
use exact_partition_writer::{ProjectedOrigin, Refused};
use exact_plan::collection::{Admission, CollectionPlan};
use exact_store_file_host::{collection_partition, NativeDirectory};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// How long a start or an end waits for the store.
const LIMIT: Duration = Duration::from_secs(10);
/// How long a start waits for the last window to close the store.
const PATIENCE: Duration = Duration::from_secs(1);

/// The declaration of the app's collection, and the folder of its records.
pub(crate) struct Kept {
    envelope: Vec<u8>,
    path: PathBuf,
    store: Mutex<Option<Store>>,
}

impl AndroidApp {
    /// Keep the collection of `envelope` in `files`, the app's own folder. Bind it before the
    /// first window opens.
    pub fn keep_collection(&self, envelope: &[u8], files: &Path) -> Result<(), String> {
        let plan = CollectionPlan::decode(envelope, Admission::Open).map_err(|e| e.to_string())?;
        if plan.plan().encode() != self.app.plan().encode() {
            return Err("app.collection is of another app.plan. Rebuild the APK.".into());
        }
        self.collection.get_or_init(|| {
            Arc::new(Kept {
                envelope: envelope.into(),
                store: Mutex::default(),
                path: files.join("exact").join(&plan.plan().app_id),
            })
        });
        Ok(())
    }
}

/// The core engine, alone or below the engine of a collection.
#[allow(clippy::large_enum_variant)]
pub(crate) enum ActiveEngine {
    Core(CoreEngine),
    Kept(Box<Device>),
}

pub(crate) struct Device {
    started: Started<Local, Seat<CollectionCapability>>,
    kept: Arc<Kept>,
    /// The first turn that the collection has not settled.
    unsettled: u64,
}

impl From<CoreEngine> for ActiveEngine {
    fn from(engine: CoreEngine) -> Self {
        Self::Core(engine)
    }
}

impl Deref for ActiveEngine {
    type Target = CoreEngine;
    fn deref(&self) -> &CoreEngine {
        match self {
            Self::Core(engine) => engine,
            Self::Kept(device) => device.started.engine.0.engine(),
        }
    }
}

impl DerefMut for ActiveEngine {
    fn deref_mut(&mut self) -> &mut CoreEngine {
        match self {
            Self::Core(engine) => engine,
            Self::Kept(device) => device.started.engine.0.engine_mut(),
        }
    }
}

/// These hide the core engine's own, so that each turn is settled before the next one.
impl ActiveEngine {
    pub(crate) fn run(&mut self) -> Verdict {
        self.settle();
        let verdict = Engine::run(&mut **self);
        self.settle();
        verdict
    }

    pub(crate) fn post(&mut self, event: Event) -> Verdict {
        match self {
            Self::Core(engine) => engine.post(event),
            Self::Kept(device) => device.started.engine.0.post(event),
        }
    }

    pub(crate) fn open(&mut self, url: &str) -> Result<String, Refusal> {
        self.settle();
        match self {
            Self::Core(engine) => engine.open(url),
            Self::Kept(device) => {
                let opened = device.started.engine.0.open(url);
                device.settled();
                opened
            }
        }
    }

    pub(crate) fn open_kept(&mut self, url: &str, kept: &[u8]) -> Result<String, Refusal> {
        self.settle();
        match self {
            Self::Core(engine) => engine.open_kept(url, kept),
            Self::Kept(device) => {
                let opened = device.started.engine.0.open_kept(url, kept);
                device.settled();
                opened
            }
        }
    }

    /// Take what the turns since the last call did, and post what they wrote to the store.
    pub(crate) fn settle(&mut self) {
        if let Self::Kept(device) = self {
            device.started.engine.0.settle(device.unsettled);
            device.settled();
        }
    }

    /// Take the store's answers. When this is true, the host drains the session.
    pub(crate) fn take_answers(&mut self) -> bool {
        self.settle();
        let Self::Kept(device) = self else {
            return false;
        };
        let answered = device.started.pump() > 0;
        device.settled();
        answered
    }

    pub(crate) fn awaiting_records(&self) -> bool {
        matches!(self, Self::Kept(device) if device.started.outstanding > 0)
    }
}

#[cfg(all(exact_native, any(exact_select_control, exact_android_toggles)))]
impl crate::Session {
    /// Each handler needs its own engine turn so the next one sees the write.
    pub(crate) fn collection_control(
        &mut self,
        target: exact_scene::Target,
        value: &str,
        now_ms: u64,
    ) -> bool {
        use exact_scene::NativeEvent::{ControlChange, ControlInput};
        let mut delivered = false;
        for kind in [ControlInput, ControlChange] {
            let event = Event::Native {
                target,
                kind,
                request: 0,
                value: value.into(),
            };
            delivered |= self.run_displayed(
                target.revision,
                target.generation,
                event.into(),
                now_ms,
                false,
            );
        }
        delivered
    }
}

impl Device {
    fn settled(&mut self) {
        self.unsettled = self.started.engine.0.next_turn_index();
        self.started.post_released();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        report(self.started.end(LIMIT));
        self.kept.leave();
    }
}

pub(crate) struct Local(Collecting, Tally<CollectionCapability>);

impl Collection for Local {
    type Capability = CollectionCapability;
    fn opening(&mut self) -> Option<CollectionWork<CollectionCapability>> {
        self.0.opening()
    }
    fn take_collection_work(&mut self) -> Vec<CollectionWork<CollectionCapability>> {
        if self.1.reads_again() {
            self.0.read_again();
        }
        self.1.count(self.0.unsaved());
        self.0.take_collection_work()
    }
    fn deliver_collection(
        &mut self,
        capability: &CollectionCapability,
        reply: CollectionReply,
    ) -> Verdict {
        self.1.settle(&reply);
        self.0.deliver_collection(capability, reply)
    }
    fn close_served(&mut self) {
        self.0.close_served()
    }
    fn unsaved(&self) -> usize {
        self.0.unsaved()
    }
    fn unconfirmed(&self) -> usize {
        self.0.unconfirmed()
    }
    fn rollbacks_owed(&self) -> usize {
        self.0.rollbacks_owed()
    }
    fn unstored_replies(&self) -> usize {
        self.0.unstored_replies()
    }
    fn unshown_refusals(&self) -> usize {
        self.0.unshown_refusals()
    }
}

type Message = Said<CollectionCapability>;

/// The first activity starts the home. Its thread owns the writer until the last
/// activity leaves, even if the activity that started it has already closed.
struct Store {
    launched: Launched,
    said: mpsc::Sender<Message>,
    thread: std::thread::JoinHandle<Option<Ended>>,
    windows: usize,
}

impl Store {
    fn open(kept: Arc<Kept>, app: Arc<ExactApp>) -> Result<Self, String> {
        let (said, heard) = mpsc::channel();
        let wake = said.clone();
        let (ready, launch) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("exact.collection".into())
            .spawn(move || {
                let until = Instant::now() + PATIENCE;
                let mut started = loop {
                    match attempt(&kept, app.clone(), wake.clone(), &heard) {
                        Ok(started) => break started,
                        Err(why) if busy(&why) && Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        Err(why) => {
                            let _ = ready.send(Err(why.message()));
                            return None;
                        }
                    }
                };
                started.engine.close(0);
                let launched = Launched {
                    app_id: app.plan().app_id.clone(),
                    epoch: started.engine.epoch(),
                };
                drop(kept);
                ready.send(Ok(launched)).ok()?;
                Some(threads::serve(started, &heard, LIMIT))
            })
            .map_err(|e| e.to_string())?;
        let launched = launch.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            launched,
            said,
            thread,
            windows: 0,
        })
    }
}

impl Kept {
    /// Serialize a new start with the last close on activity owner threads.
    fn leave(&self) {
        let mut slot = self.store.lock().unwrap();
        let store = slot.as_mut().unwrap();
        store.windows -= 1;
        if store.windows == 0 {
            let store = slot.take().unwrap();
            let _ = store.said.send(Said::End);
            match store.thread.join() {
                Ok(Some(ended)) => report(ended),
                _ => eprintln!("The collection stopped before it could close."),
            }
        }
    }
}

fn report(ended: Ended) {
    if ended.unsaved > 0 || ended.unconfirmed > 0 || ended.store_close.is_some() {
        eprintln!("The collection closed with changes not saved: {ended:?}");
    }
}

pub(crate) fn start(
    app: &AndroidApp,
    kept: &Arc<Kept>,
    session: u64,
    viewport: Viewport,
    inner: impl FnOnce(exact_plan::Plan) -> Result<CoreEngine, String>,
) -> Result<ActiveEngine, String> {
    let plan =
        CollectionPlan::decode(&kept.envelope, Admission::Open).map_err(|e| e.to_string())?;
    let selection = CollectionLinks::for_admitted_plan(&plan).select(plan)?;
    let launch = {
        let mut slot = kept.store.lock().unwrap();
        if slot.is_none() {
            *slot = Some(Store::open(kept.clone(), app.app.clone())?);
        }
        let store = slot.as_mut().unwrap();
        store.windows += 1;
        store.launched.clone()
    };
    let origin = Origin {
        app_id: launch.app_id,
        epoch: launch.epoch,
        draws: Draws::Live(Box::new(|| {
            let mut key = [0; 16];
            getrandom::fill(&mut key).expect("system randomness for a record's key");
            key
        })),
    };
    let engine =
        Collecting::opened_selected(selection, session, viewport, origin, |plan, _| inner(plan))
            .inspect_err(|_| kept.leave())?;
    let slot = kept.store.lock().unwrap();
    let (seat, tally, answers) =
        threads::join(session, app.app.clone(), &slot.as_ref().unwrap().said);
    Ok(ActiveEngine::Kept(Box::new(Device {
        unsettled: engine.next_turn_index(),
        started: Started::over(Local(engine, tally), seat, answers),
        kept: kept.clone(),
    })))
}

fn busy(refused: &StartRefused) -> bool {
    matches!(
        refused.why,
        Why::Store(Refused::Store(exact_store_api::Refusal::Busy))
    )
}

fn attempt(
    kept: &Kept,
    app: Arc<ExactApp>,
    wake: mpsc::Sender<Message>,
    answers: &mpsc::Receiver<Message>,
) -> Result<Started<Home<Remote<CollectionCapability>>>, StartRefused> {
    let plan = CollectionPlan::decode(&kept.envelope, Admission::Open)
        .map_err(|e| StartRefused::envelope(&kept.path, e))?;
    let partition = collection_partition(&plan.plan().app_id, &plan.declaration().name);
    let collection = CollectionLinks::for_admitted_plan(&plan);
    let writer = match collection.has_projected_order() {
        true => ProjectedOrigin::LINKS,
        false => None,
    };
    let name = plan.declaration().name.clone();
    let mut starting = exact_origin_start::start_admitted(
        plan,
        ProductLinks { collection, writer },
        kept.path.clone(),
        move || NativeDirectory::new(partition, Default::default()),
        exact_engine_origin::descriptor,
        LIMIT,
        move || {
            let _ = wake.send(Said::Wake);
        },
        move |launch, selection| {
            let mut home = Home::new(app, selection.plan(), launch.epoch)?;
            home.attach(0, Remote::opener(launch.app_id, name));
            Ok(home)
        },
    )?
    .joining();
    loop {
        starting = match starting.pump() {
            Progress::Waiting(next) => next,
            Progress::Ready(started) => return Ok(started),
            Progress::Refused(why) => return Err(why),
        };
        let left = starting
            .deadline()
            .saturating_duration_since(Instant::now());
        let _ = answers.recv_timeout(left);
    }
}
