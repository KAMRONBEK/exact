//! One account at a time (LLP 1172.026 §1.2, LLP 1172.009 E5, E11, E15). The door owns the
//! login (an [`AuthSessionController`]) and the engine that shows it. Signed out, locked or
//! unavailable, the engine runs outside any partition: its collection never opens and a write
//! is refused. Signed in, the account's partition starts through `exact-origin-start` in the
//! account's own directory, and the engine opens over it.
//!
//! Every change of login retires the engine, whichever session over the credential store
//! made it. Any session's write of the committed record, through any handle and in any
//! process, passes the engine's fences at once, on the writer's thread too, before this door
//! has seen it ([`crate::Committed`]). The door reads the record again at each pump, dispatch
//! and delivery, without waiting for the store's lease; a record it cannot read retires the
//! engine like a sign-out, and while another holder has the lease, account work waits:
//! nothing is dispatched or delivered and nothing is handed out. The door's generation rises
//! at once; the writer refuses whatever the old engine posts after it, and the partition's
//! store refuses any commit after it on the writer's thread; the partition closes without
//! waiting (`keep-sealed`: its files stay); and a fresh engine opens for the login that is
//! now committed. A capability the door handed out carries the generation and the committed
//! login it was handed out under, and a reply or a dispatch under an older one is refused.
//!
//! An app with several windows ([`Many`]) has an engine for each, over one partition
//! (LLP 1172.009.001). Every window's view leaves before a change of login is answered.
//!
//! The door answers `exactAccount`, `exactSignIn` and `exactSignOut` itself, one operation at
//! a time, and never waits: a sign-in's browser and token steps are the host's to run. A host
//! pumps it after each wake and after each call into its engine, dispatches the HTTP work it
//! hands out, runs its sign-in steps and answers the app calls it passes on.
use crate::fence::{Fence, Fenced, FencedDirectory};
use crate::kept_file::{account_root, read_account_kept, write_account_kept};
use crate::refresh::{RefreshWork, Refreshes, Resend};
use crate::sign_in::{Attempt, Deferred, Kept, SignInWork, Slot};
use crate::streams::Delivery;
#[cfg(test)]
use crate::windows::tests::Seed;
use crate::windows::{asking, Account, Asked, Engines, Many, One, Windows};
use crate::{account, Committed, DoorWork, SharedStore, Unheld};
use exact_auth_oauth::AuthSessionController;
use exact_auth_oauth::{AccountSnapshot, AccountState, AuthError, AuthOutcome};
use exact_collection_api::origin::StoreWhy;
use exact_collection_door::{
    CollectionOp, CollectionReply, Collections, EditDelivery, EditReply, OriginRefusal,
    ReplaceRefusal,
};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Calls, Engine as _};
use exact_engine_api::{Reply, Verdict};
use exact_engine_origin::SelectedCollection;
use exact_engine_origin::{descriptor, Capability, Collecting, CollectionLinks};
use exact_origin_start::{AccountDirectory, CloseProgress, Closing, Ended, Launched};
use exact_origin_start::{ProductLinks, Progress, StartRefused, Started, Starting, Why};
use exact_partition_writer::{ProjectedOrigin, Refused};
use exact_plan::collection::{Admission, CollectionPlan, Error as PlanError};
use exact_plan::{Plan, TypesId, Value};
use exact_secrets::LeasedBackend;
use exact_store_api::{Refusal, StoreDirectory};
use exact_store_file_host::{account_collection_partition, NativeDirectory};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

/// How long a start refused for a lease this door's last writer still holds waits before it
/// is tried again, and how many times it is.
const RETRY: Duration = Duration::from_millis(20);
const RETRIES: u32 = 100;

/// The engine a plan with an account partition runs.
pub type AccountEngine = Collecting;

/// Builds the engine for a checked selection at a writer's epoch, or at epoch 0 outside any
/// partition: the host's measure, viewport, links and draws.
pub type Opener = Rc<dyn Fn(SelectedCollection, Launched) -> Result<AccountEngine, String>>;

/// Makes the store directory of an account's partition, on the partition's writer thread.
pub type Directories<D> = Arc<dyn Fn(u128) -> D + Send + Sync>;

/// What the door is given once.
pub struct DoorConfig {
    pub auth: exact_auth_oauth::AuthConfig,
    /// Client ID and resource for a second API at the same issuer.
    pub second_client: Option<(String, String)>,
    /// The account envelope, as the build emitted it.
    pub envelope: Vec<u8>,
    /// The product's reader of the inner origin.
    pub read: fn(&[u8], Admission) -> Result<CollectionPlan, PlanError>,
    /// The app's data directory: each account's partition is under `Accounts/<key>/Origin`.
    pub base: PathBuf,
    /// The secrets the app keeps (`secret.keep`, and the manifest's `auth.secret`).
    pub grants: Vec<String>,
    /// Where the engine of an app with one window opens.
    pub url: String,
    /// How long a partition's writer may stay silent before its start is refused.
    pub silent: Duration,
}

/// A capability the door handed out, under the door's generation and the committed login
/// generation it was handed out under. Only the door makes one, and only that door admits it.
#[derive(Clone, Debug)]
pub struct DoorCapability {
    pub(crate) door: u128,
    pub(crate) generation: u64,
    pub(crate) login: u64,
    pub(crate) credentialed: bool,
    pub(crate) inner: Capability,
    #[cfg(feature = "account-actor")]
    pub(crate) epoch: Option<u64>,
    #[cfg(feature = "account-actor")]
    pub(crate) actor: Option<String>,
    #[cfg(feature = "account-actor")]
    pub(crate) fetch: Option<crate::work::ActorFetch>,
    /// A request carrying the login's OAuth credential, sent for the first time: what it is
    /// sent again as after a refresh, once.
    pub(crate) resend: Option<Resend>,
}

impl DoorCapability {
    #[cfg(feature = "account-actor")]
    pub fn bind_actor(&mut self, source: &str) {
        self.actor = Some(source.to_owned());
    }

    /// A reset may overtake an actor call before dispatch or while its reply waits for the lease.
    #[cfg(feature = "account-actor")]
    pub fn retired_actor(&self, epoch: u64) -> Option<Reply> {
        let source = self.actor.as_ref()?;
        (self.epoch != Some(epoch)).then(|| {
            Reply::Called(Err(CallFailure::new(
                CallFailureKind::Unavailable,
                format!("{source}: [js:retired]"),
            )))
        })
    }

    #[cfg(feature = "account-actor")]
    pub fn is_actor(&self) -> bool {
        self.actor.is_some()
    }

    /// The identity of the door that handed it out ([`AccountDoor::id`]).
    pub fn door_id(&self) -> u128 {
        self.door
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The committed login generation it was handed out under.
    pub fn login(&self) -> u64 {
        self.login
    }

    /// The session of the window that asked.
    pub fn window(&self) -> u64 {
        asking(&self.inner)
    }

    /// The engine's own capability, for a host's record.
    pub fn engine(&self) -> &Capability {
        &self.inner
    }
}

/// Work ready for the host at one door generation. Send each request through
/// [`AccountDoor::dispatch`], which checks the login again at handoff.
#[derive(Default)]
#[must_use]
pub struct Outbound {
    pub sign_in: Vec<SignInWork>,
    pub refresh: Vec<RefreshWork>,
    pub requests: Vec<DoorWork>,
    pub calls: Vec<Call<DoorCapability>>,
}

/// Where the door is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No partition: signed out, locked or unavailable, or the partition refused to start.
    Outside,
    /// The account's partition is starting.
    Starting,
    /// The account's partition is open.
    Inside,
    /// The previous login's partition is closing.
    Closing,
    /// No engine opened; [`AccountDoor::failure`] says why.
    Failed,
}

/// The login an engine outside any partition shows: its state, error and generation, and
/// whether its partition's start was refused.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Under {
    state: AccountState,
    error: String,
    login: u64,
    refused: bool,
}

pub(crate) enum Stage<W: Windows> {
    /// With no window open there is no engine here, whatever the login is.
    Outside(Box<W::Outside>, Under),
    Starting(Starting<W::Inside>, String),
    /// A start refused while this door's last writer of the account still held its lease,
    /// tried again at [`AccountDoor::deadline`].
    Retrying(String),
    Inside(Box<Started<W::Inside, Fenced<Asked<W>>>>, String),
    Closing(Closing<W::Inside, Fenced<Asked<W>>>),
    Failed,
}

impl<W: Windows> Engines for Stage<W> {
    fn asked(&mut self, capability: &Capability) -> Option<&mut AccountEngine> {
        match self {
            Stage::Outside(engines, _) => engines.asked(capability),
            Stage::Inside(started, _) => started.engine.asked(capability),
            _ => None,
        }
    }
    fn each(&mut self, call: impl FnMut(&mut AccountEngine)) {
        match self {
            Stage::Outside(engines, _) => engines.each(call),
            Stage::Inside(started, _) => started.engine.each(call),
            _ => {}
        }
    }
}

/// The account link's door: the login, its partition and the engine over it, or the engines of
/// an app's windows.
pub struct AccountDoor<'a, B, D = NativeDirectory, W = One>
where
    B: LeasedBackend + 'static,
    D: StoreDirectory + 'static,
    W: Windows,
{
    pub(crate) controller: AuthSessionController<'a, SharedStore<B>, Deferred>,
    pub(crate) backend: &'a SharedStore<B>,
    /// The committed login as the backing store persists it, read under its lease.
    pub(crate) committed: Arc<dyn Committed>,
    /// This door's own identity, which every sign-in ticket it issues carries.
    pub(crate) id: u128,
    pub(crate) config: DoorConfig,
    pub(crate) windows: W,
    #[cfg(exact_root_settings)]
    settings: Option<crate::windows::OpenSettings>,
    directories: Directories<D>,
    pub(crate) wake: Arc<dyn Fn() + Send + Sync>,
    /// The inner plan: the shapes of the account sources' rows.
    plan: Plan,
    name: String,
    /// The door's generation, which every fence of the shown engine reads.
    live: Arc<AtomicU64>,
    #[cfg(feature = "stream-retirement")]
    pub(crate) streams: Vec<std::rc::Weak<dyn Fn()>>,
    /// The committed login generation the shown engine opened under.
    login: u64,
    /// The committed record's persisted revision as of which the controller's snapshot was
    /// last read whole, and the one the shown engine opened under.
    pub(crate) verified: u64,
    pub(crate) opened: u64,
    signed_out: Option<u64>,
    /// The last read of the record found the store's lease held: account work waits.
    pub(crate) contended: bool,
    /// Replies delivered while the lease was held, delivered once the record reads again.
    replies: Vec<(DoorCapability, Delivery)>,
    pub(crate) stage: Stage<W>,
    /// The login changed and the windows still show the old one: what answers the calls that
    /// changed it, held until [`AccountDoor::views_gone`].
    leaving: Option<Vec<(Capability, Reply)>>,
    calls: Vec<Call<DoorCapability>>,
    pub(crate) work: Vec<DoorWork>,
    /// The token exchange's hand-off with the controller.
    pub(crate) slot: Rc<RefCell<Slot>>,
    pub(crate) attempt: Option<Attempt>,
    pub(crate) attempts: u64,
    pub(crate) steps: Vec<SignInWork>,
    /// An exchange that failed in a way a retry may mend: its callback, its nonce and the
    /// token endpoint's answer when the endpoint answered.
    pub(crate) kept: Option<Kept>,
    /// Bearer requests waiting on a refresh, and the refresh step.
    pub(crate) refresh: Refreshes,
    refused: Option<StartRefused>,
    writer_wake: std::sync::Weak<Arc<dyn Fn() + Send + Sync>>,
    /// When a start refused for this door's own held lease is tried again, and how often
    /// it was.
    retry: Option<Instant>,
    retries: u32,
    /// The account whose writer this door let go of and which may still hold its lease: a
    /// close in progress, or a dropped start's writer closing by itself.
    released: Option<String>,
    failure: Option<String>,
    ended: Option<Ended>,
    #[cfg(test)]
    pub(crate) seed: crate::windows::tests::Seed,
}

impl<'a, B: LeasedBackend + 'static> AccountDoor<'a, B> {
    /// Load the committed login, with no network, and open its engine: inside the account's
    /// partition, in the native store directory, when signed in; outside any otherwise.
    /// `wake` asks the host to pump after a writer answers or a call releases more work.
    pub fn open(
        config: DoorConfig,
        backend: &'a SharedStore<B>,
        opener: Opener,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let native = Arc::new(|partition| NativeDirectory::new(partition, Default::default()));
        Self::open_in(config, backend, native, opener, wake)
    }
}

impl<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountDoor<'a, B, D> {
    /// [`AccountDoor::open`], each account's partition in the directory `directories` makes.
    pub fn open_in(
        config: DoorConfig,
        backend: &'a SharedStore<B>,
        directories: Directories<D>,
        opener: Opener,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let url = config.url.clone();
        Self::shown_by(config, backend, directories, One { opener, url }, wake)
    }

    /// Inspect the current scene without driving the engine or pumping the door.
    pub fn engine_ref(&self) -> Option<&AccountEngine> {
        match &self.stage {
            Stage::Inside(started, _) => Some(&started.engine.0),
            Stage::Outside(engine, _) => Some(engine),
            _ => None,
        }
    }

    /// The engine shown now; none while a partition starts or closes.
    pub fn engine(&mut self) -> Option<&mut AccountEngine> {
        match &mut self.stage {
            Stage::Inside(started, _) => Some(&mut started.engine.0),
            Stage::Outside(engine, _) => Some(engine),
            _ => None,
        }
    }
}

/// The door of an app with several windows.
///
/// A change of login ends every window before anything answers it, whoever made the change.
/// The host asks [`Self::leaving`] after each call into the door. When it says so, the host
/// takes every window's view out in the same turn, with all that the view presents, and then
/// calls [`Self::views_gone`].
impl<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountDoor<'a, B, D, Many> {
    /// Load the committed login, with no network and no window open yet.
    pub fn open_windows(
        config: DoorConfig,
        backend: &'a SharedStore<B>,
        directories: Directories<D>,
        windows: Many,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::shown_by(config, backend, directories, windows, wake)
    }

    /// Open window `id`, a session of the app that never was one before, at `url`. The host
    /// then pumps. The window has an engine at once, or once the partition has started.
    pub fn open_window(&mut self, id: u64, url: &str) {
        let first = self.windows.vacant();
        let wake = self.wake.clone();
        self.windows.app().register_window(id, None, move || wake());
        self.windows.open.insert(id, url.into());
        if self.leaving() {
            return;
        }
        if first || matches!(self.stage, Stage::Failed) {
            // The last window's partition may still be closing: the login's stage opens after.
            if !matches!(self.stage, Stage::Closing(_)) {
                self.stage = self.enter_stage();
                self.advance();
            }
            return;
        }
        let select = || select(&self.config);
        let opened = match &mut self.stage {
            Stage::Inside(started, key) => {
                let kept = read_account_kept(&self.config.base, key);
                let account = Account {
                    key,
                    kept: &kept,
                    #[cfg(exact_root_settings)]
                    settings: self.settings,
                };
                self.windows.inside(&mut started.engine, &select, &account)
            }
            Stage::Outside(engines, _) => {
                let engine = self.windows.one_outside(id, url, &select);
                engine.map(|engine| drop(engines.insert(id, engine)))
            }
            _ => Ok(()),
        };
        if let Err(why) = opened {
            self.failure = Some(why);
        }
    }

    /// Window `id` closed: what it asked for ends with it, its sign-in too, and its admitted
    /// edits are still saved. When it was the last, the partition closes once they are; the
    /// login stays.
    pub fn close_window(&mut self, id: u64) {
        if self.windows.open.remove(&id).is_none() {
            return;
        }
        self.windows.app().unregister_window(id);
        self.forget(id);
        match &mut self.stage {
            Stage::Inside(started, _) => started.engine.close(id),
            Stage::Outside(engines, _) => drop(engines.remove(&id)),
            _ => {}
        }
        if self.windows.vacant() && !self.leaving() {
            #[cfg(test)]
            if self.seed == Seed::FencesLast {
                self.raise_generation();
            }
            self.leave();
        }
    }

    /// Drop what window `id` asked for and no answer reached.
    fn forget(&mut self, id: u64) {
        #[cfg(test)]
        if self.seed == Seed::KeepsWork {
            return;
        }
        self.work.retain(|work| work.capability.window() != id);
        self.calls.retain(|call| call.capability.window() != id);
        self.refresh.forget(id);
        if (self.attempt.as_ref()).is_some_and(|attempt| asking(&attempt.call) == id) {
            self.drop_sign_in();
        }
    }

    /// The engine of window `id`, to inspect; none while it has none open.
    pub fn window(&self, id: u64) -> Option<&AccountEngine> {
        match &self.stage {
            Stage::Inside(started, _) => started.engine.window(id).map(|engine| &engine.0),
            Stage::Outside(engines, _) => engines.get(&id),
            _ => None,
        }
    }

    /// The engine of window `id`, to call into; none while it has none open, or shows a login
    /// that ended.
    pub fn window_mut(&mut self, id: u64) -> Option<&mut AccountEngine> {
        match &mut self.stage {
            _ if self.leaving.is_some() => None,
            Stage::Inside(started, _) => started.engine.engine(id).map(|engine| &mut engine.0),
            Stage::Outside(engines, _) => engines.get_mut(&id),
            _ => None,
        }
    }

    /// [`Self::read_landed`] for window `id` alone.
    pub fn window_read_landed(&self, id: u64) -> bool {
        matches!(&self.stage, Stage::Inside(started, _) if started.engine.read_landed(id))
    }

    /// No window shows the login that ended any more: answer the calls that changed it, whose
    /// engines nothing else follows from, and open each window on the login that is now
    /// committed.
    pub fn views_gone(&mut self) {
        if let Some(answers) = self.leaving.take() {
            // The place a window was opened for belongs to the login that ended.
            for url in self.windows.open.values_mut() {
                *url = "/".into();
            }
            for (call, reply) in answers {
                self.hand(&call, reply);
            }
            self.leave();
        }
    }
}

impl<'a, B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Windows>
    AccountDoor<'a, B, D, W>
{
    fn shown_by(
        config: DoorConfig,
        backend: &'a SharedStore<B>,
        directories: Directories<D>,
        windows: W,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let opened =
            CollectionPlan::decode_with_account(&config.envelope, Admission::Open, config.read)
                .map_err(|e| e.to_string())?;
        if opened.account_partition().is_none() {
            return Err("the account link opens only an envelope that declares `partition account keep-sealed`".into());
        }
        let slot = Rc::new(RefCell::new(Slot::Record(None)));
        let transport = Deferred(slot.clone());
        let mut controller = AuthSessionController::new(config.auth.clone(), backend, transport)
            .map_err(|e| e.to_string())?;
        if let Some((client, resource)) = &config.second_client {
            controller = controller
                .with_second_client(client, resource)
                .map_err(|e| e.to_string())?;
        }
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| AuthError::RandomUnavailable.to_string())?;
        // A store that cannot be read is reported by kind in the snapshot (E11).
        let _ = controller.load_initial();
        let verified = controller.committed();
        let mut door = Self {
            controller,
            backend,
            committed: backend.committed(),
            replies: Vec::new(),
            id: u128::from_ne_bytes(id),
            verified,
            opened: verified,
            signed_out: None,
            contended: false,
            plan: opened.plan().clone(),
            name: opened.declaration().name.clone(),
            config,
            windows,
            #[cfg(exact_root_settings)]
            settings: None,
            directories,
            wake,
            live: Arc::new(AtomicU64::new(0)),
            #[cfg(feature = "stream-retirement")]
            streams: Vec::new(),
            login: 0,
            stage: Stage::Failed,
            leaving: None,
            calls: Vec::new(),
            work: Vec::new(),
            slot,
            attempt: None,
            attempts: 0,
            steps: Vec::new(),
            kept: None,
            refresh: Refreshes::default(),
            refused: None,
            writer_wake: std::sync::Weak::new(),
            retry: None,
            retries: 0,
            released: None,
            failure: None,
            ended: None,
            #[cfg(test)]
            seed: Default::default(),
        };
        door.stage = door.enter_stage();
        Ok(door)
    }

    /// Select a store for each partition before pumping or opening any windows.
    #[cfg(exact_root_settings)]
    pub fn set_account_settings(&mut self, open: crate::windows::OpenSettings) {
        self.settings = Some(open);
    }

    pub fn snapshot(&self) -> &AccountSnapshot {
        self.controller.snapshot()
    }

    /// The door's own identity, drawn at random when it opened: no two doors share one.
    pub fn id(&self) -> u128 {
        self.id
    }

    /// Whether the login changed and the windows still show the old one. Until
    /// [`AccountDoor::views_gone`] the door hands nothing out and answers nothing.
    pub fn leaving(&self) -> bool {
        W::LEAVES_FIRST && self.leaving.is_some()
    }

    /// The door's generation: every capability handed out before it last rose is refused.
    pub fn generation(&self) -> u64 {
        self.live.load(SeqCst)
    }

    pub fn phase(&self) -> Phase {
        match self.stage {
            Stage::Outside(..) => Phase::Outside,
            Stage::Starting(..) | Stage::Retrying(_) => Phase::Starting,
            Stage::Inside(..) => Phase::Inside,
            Stage::Closing(_) => Phase::Closing,
            Stage::Failed => Phase::Failed,
        }
    }

    /// The account key whose partition is starting or open.
    pub fn partition(&self) -> Option<&str> {
        match &self.stage {
            Stage::Starting(_, key) | Stage::Retrying(key) | Stage::Inside(_, key) => Some(key),
            _ => None,
        }
    }

    /// A directory and lease tied to the currently mounted account. A queued
    /// operation must hold this fence while it touches the file system.
    pub fn account_files(&self) -> Option<(PathBuf, Fence)> {
        let Stage::Inside(_, key) = &self.stage else {
            return None;
        };
        Some((account_root(&self.config.base, key)?, self.fence()))
    }

    /// Stop accepting input and drain the partition's writer without changing the login.
    pub fn begin_close(mut self) -> Option<Closing<W::Inside, Fenced<Asked<W>>>> {
        self.drop_sign_in();
        match std::mem::replace(&mut self.stage, Stage::Failed) {
            Stage::Inside(started, _) => {
                let wake = self.wake.clone();
                Some(started.begin_close(move || wake()))
            }
            Stage::Closing(closing) => Some(closing),
            _ => None,
        }
    }

    /// Why the last partition start was refused, until a start succeeds.
    pub fn refusal(&self) -> Option<&StartRefused> {
        self.refused.as_ref()
    }

    /// Why no engine opened, when none did.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// What the last partition's close left.
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }

    /// Whether another holder had the store's lease at the last read of the record. The door then
    /// withholds what the engine asks.
    pub fn contended(&self) -> bool {
        self.contended
    }

    /// The generation that the app's own last `exactSignOut` ended. A login that ended in
    /// another way, such as in another process, leaves this as it was.
    pub fn signed_out(&self) -> Option<u64> {
        self.signed_out
    }

    /// Whether nothing waits on a writer or a retry: a host waits for a wake, or until
    /// [`Self::deadline`], only while this is false.
    pub fn settled(&self) -> bool {
        if self.contended || self.leaving() || self.refresh.waiting() {
            return false;
        }
        match &self.stage {
            Stage::Outside(..) | Stage::Failed => true,
            Stage::Inside(started, _) => started.outstanding == 0,
            Stage::Starting(..) | Stage::Retrying(_) | Stage::Closing(_) => false,
        }
    }

    /// Whether the shown partition's writer has answered everything posted to it, its first
    /// read included, whatever a refresh or a held lease waits on: a host shows a partition's
    /// engine from then, so its first presented revision holds the account's rows.
    pub fn read_landed(&self) -> bool {
        matches!(&self.stage, Stage::Inside(started, _) if started.outstanding == 0)
    }

    /// When the host pumps again with no wake: a start's bound for a silent writer, the
    /// retry of a start refused for this door's own held lease, or the next read of a record
    /// whose lease was held.
    pub fn deadline(&self) -> Option<Instant> {
        let retry = match self.contended {
            true => Some(Instant::now() + RETRY),
            false => [self.retry, self.refresh.deadline()]
                .into_iter()
                .flatten()
                .min(),
        };
        match &self.stage {
            Stage::Starting(starting, _) => {
                Some(retry.map_or(starting.deadline(), |at| at.min(starting.deadline())))
            }
            _ => retry,
        }
    }

    /// The refusal keeping the current login outside its partition.
    pub fn refused_start(&self) -> Option<&StartRefused> {
        match &self.stage {
            Stage::Outside(_, under) if under.refused => self.refusal(),
            _ => None,
        }
    }

    /// A prompt belongs to one generation of this door. A timed-out writer
    /// can still hold the lease until its last callback is dropped.
    pub fn retry_start(&mut self, generation: u64) {
        self.follow();
        if !self.contended
            && self.generation() == generation
            && self.writer_wake.strong_count() == 0
            && self
                .refused_start()
                .is_some_and(|why| why.retry() == exact_origin_start::Retry::Later)
        {
            self.retry_unlock();
        }
    }

    /// Ask the store again after a lock, an unavailable store or a refused start; the engine
    /// follows.
    pub fn retry_unlock(&mut self) {
        let _ = self.controller.retry_unlock();
        if let Stage::Outside(_, under) = &mut self.stage {
            under.refused = false;
        }
        self.reconcile();
    }

    /// Follow the store, move each start and close on, take the engine's work and calls,
    /// answer the account calls, and only then post the engine's collection work and
    /// deliver the writer's answers: a write admitted before a sign-out in the same pump is
    /// fenced. Never waits: a sign-in's steps run on the host's threads, and a record whose
    /// lease another holder has is read again at the next pump, account work waiting.
    pub fn pump(&mut self) {
        self.follow();
        if self.leaving() {
            return;
        }
        if self.contended {
            return self.advance();
        }
        let mut replies = std::mem::take(&mut self.replies).into_iter();
        for (capability, reply) in replies.by_ref() {
            self.hand_delivery(&capability, reply);
            if self.contended {
                break;
            }
        }
        self.replies.extend(replies);
        self.land_held();
        if self.contended {
            return self.advance();
        }
        if self.retry.is_some_and(|at| Instant::now() >= at) {
            self.retry = None;
            if let Stage::Retrying(_) = self.stage {
                self.stage = self.enter_stage();
            }
        }
        self.advance();
        let shares = true;
        #[cfg(test)]
        let shares = shares && self.seed != Seed::SharesNothing;
        if shares {
            W::share(&mut self.stage);
        }
        // Answering a call can deliver to the engine and release more work and calls.
        loop {
            self.collect_work();
            let answered = self.answer_calls();
            // The engines of a login that ended are asked nothing more.
            let ended = self.leaving();
            #[cfg(test)]
            let ended = ended && self.seed != Seed::AsksOn;
            if ended {
                return;
            }
            if !answered {
                break;
            }
        }
        match &mut self.stage {
            Stage::Inside(started, _) => {
                started.pump();
            }
            Stage::Outside(engines, _) => engines.each(refuse_outside),
            _ => {}
        }
        self.advance();
        self.advance_refresh();
    }

    /// Pump once and collect every outbound queue. A busy store withholds them
    /// all until the host retries at [`Self::deadline`].
    pub fn take_outbound(&mut self) -> Outbound {
        self.pump();
        if self.contended || self.leaving() {
            return Outbound::default();
        }
        // A writer answer or a newly opened partition can release work after
        // the pump's last scan. Answer late calls before the host sleeps. If
        // an answer releases another turn, yield to the host between turns.
        self.collect_work();
        if self.answer_calls() && !self.contended {
            (self.wake)();
        }
        Outbound {
            sign_in: self.drain_sign_in(),
            refresh: self.drain_refresh(),
            requests: self.drain_work(),
            calls: self.drain_calls(),
        }
    }

    #[cfg(feature = "account-modules")]
    pub fn module_plan(&self) -> &Plan {
        &self.plan
    }

    /// A push registration survives a restart and a token refresh, but even
    /// signing in as the same subject again changes the persisted revision.
    #[cfg(feature = "account-modules")]
    pub fn call_registration(&mut self) -> Result<String, Unheld> {
        if matches!(
            self.snapshot().state,
            AccountState::Locked | AccountState::Unavailable
        ) {
            return Err(Unheld::Unreadable);
        }
        if self.phase() != Phase::Inside
            || self.leaving()
            || self.snapshot().state != AccountState::SignedIn
            || self.verified != self.opened
        {
            return Err(Unheld::Moved);
        }
        if self.contended {
            return Err(Unheld::Busy);
        }
        if let Err(why) = self.committed.holding(self.opened, false, &mut || {}) {
            if why == Unheld::Busy {
                self.contended = true;
                (self.wake)();
            }
            return Err(why);
        }
        Ok(exact_auth_oauth::account_key(
            self.partition().ok_or(Unheld::Moved)?,
            &self.opened.to_string(),
        ))
    }

    /// Whether the login and requesting window still accept this call.
    pub fn module_admitted(&mut self, cap: &DoorCapability) -> bool {
        self.is_live(cap) && self.admitted(cap)
    }

    /// Whether the provider can start the call now. One that answers for the `device` needs no
    /// login.
    #[cfg(feature = "account-modules")]
    pub fn accepts_module(&mut self, cap: &DoorCapability, device: bool) -> bool {
        self.follow();
        !self.contended
            && (device || self.phase() == Phase::Inside)
            && !self.leaving()
            && self.module_admitted(cap)
    }

    #[cfg(feature = "account-modules")]
    pub fn module_issuer(&mut self, cap: &DoorCapability) -> Option<&str> {
        let Capability::Engine(inner) = &cap.inner else {
            return None;
        };
        self.stage.asked(&cap.inner)?.engine().issuer(inner)
    }

    #[cfg(feature = "account-modules")]
    pub fn module_sample(
        &mut self,
        cap: &DoorCapability,
        sequence: u64,
        value: exact_plan::Value,
    ) -> Verdict {
        self.deliver_step(cap, Delivery::Module(sequence, value))
    }

    /// The app calls the door does not answer, for the host's carrier.
    pub fn take_calls(&mut self) -> Vec<Call<DoorCapability>> {
        self.pump();
        self.drain_calls()
    }

    fn drain_calls(&mut self) -> Vec<Call<DoorCapability>> {
        if self.contended {
            return Vec::new();
        }
        let mut calls = std::mem::take(&mut self.calls);
        calls.retain(|call| self.module_admitted(&call.capability));
        calls
    }

    /// Deliver a reply to work or a call the door handed out: refused when its generation
    /// or its login has passed, whichever engine is shown now and whoever signed out (E15).
    /// A credentialed request's failure is told in the door's own words. While another
    /// holder has the store's lease the reply is held (`Queued`), and a pump delivers it, or
    /// refuses it, once the record reads again. A 401 to a request that carried the login's
    /// OAuth credential for the first time is held too (`Queued`): the request waits on a
    /// refresh and is handed out again once ([`crate::RefreshWork`]); a second answer to it
    /// is refused (`StaleGeneration`).
    pub fn deliver(&mut self, capability: &DoorCapability, reply: Reply) -> Verdict {
        self.deliver_step(capability, Delivery::Reply(reply))
    }

    pub(crate) fn deliver_step(&mut self, capability: &DoorCapability, reply: Delivery) -> Verdict {
        // A lease can become available between samples, before the scheduled pump.
        if cfg!(any(feature = "account-modules", feature = "account-actor"))
            && !self.replies.is_empty()
        {
            self.pump();
        } else {
            self.follow();
        }
        if self.contended {
            self.replies.push((capability.clone(), reply));
            return Verdict::Queued;
        }
        let verdict = self.hand_delivery(capability, reply);
        self.pump();
        verdict
    }

    /// Hand a reply to the shown engine, when it is live, holding the store's lease while it
    /// goes in, under which the persisted login must still be the one the engine opened
    /// under: another session's write since the door last read the record, through any
    /// handle, discards the reply and retires the engine. So does a record that cannot be
    /// read then, even once it reads again unmoved: an engine that lost a reply never takes
    /// another. While another holder has the lease the reply waits, queued, for a later pump.
    pub(crate) fn hand_reply(&mut self, capability: &DoorCapability, reply: Reply) -> Verdict {
        self.hand_delivery(capability, Delivery::Reply(reply))
    }

    fn hand_delivery(&mut self, capability: &DoorCapability, reply: Delivery) -> Verdict {
        if !self.is_live(capability) {
            return Verdict::StaleGeneration;
        }
        let reply = match reply {
            Delivery::Reply(reply) => {
                if let Some(verdict) = self.intercept(capability, &reply) {
                    return verdict;
                }
                Delivery::Reply(match reply {
                    Reply::Failed { kind, .. } if capability.credentialed => Reply::Failed {
                        kind,
                        message: crate::work::scrubbed(kind),
                    },
                    reply => reply,
                })
            }
            #[cfg(any(feature = "account-actor", feature = "account-modules"))]
            read => read,
        };
        let (committed, opened) = (&self.committed, self.opened);
        let key = self.partition().map(str::to_owned);
        let Some(engine) = self.stage.asked(&capability.inner) else {
            return Verdict::StaleGeneration;
        };
        let (mut reply, mut verdict) = (Some(reply), Verdict::StaleGeneration);
        let held = committed.holding(opened, false, &mut || {
            if let Some(reply) = reply.take() {
                verdict = reply.land(engine, capability);
                #[cfg(feature = "account-actor")]
                if capability.fetch.is_some() {
                    return;
                }
                let kept = (verdict == Verdict::Accepted).then(|| engine.take_kept());
                if let (Some(bytes), Some(key)) = (kept.flatten(), &key) {
                    write_account_kept(&self.config.base, key, &bytes);
                }
            }
        });
        match (held, reply) {
            (Ok(()), _) => {
                if let Some(resend) = &capability.resend {
                    resend.answered();
                }
                verdict
            }
            (Err(Unheld::Busy), Some(reply)) => {
                self.contended = true;
                self.replies.push((capability.clone(), reply));
                Verdict::Queued
            }
            _ => {
                let generation = self.generation();
                self.follow();
                if self.generation() == generation {
                    self.retire();
                }
                Verdict::StaleGeneration
            }
        }
    }

    /// Whether `capability` was handed out by this door under its generation and the login
    /// that is committed now, and no session wrote the record since the shown engine opened.
    pub(crate) fn is_live(&self, capability: &DoorCapability) -> bool {
        capability.door == self.id
            && capability.generation == self.generation()
            && capability.login == self.controller.snapshot().generation
            && self.verified == self.opened
    }

    /// Whether the shown engine still admits an answer to `capability`'s request: one it
    /// cancelled or superseded, under the same login and generation, it does not.
    pub(crate) fn admitted(&mut self, capability: &DoorCapability) -> bool {
        let engine = self.stage.asked(&capability.inner);
        #[cfg(feature = "account-actor")]
        if let Some(fetch) = &capability.fetch {
            return fetch.owner.strong_count() != 0
                && engine.is_some_and(|e| capability.epoch == Some(e.navigation_epoch()));
        }
        engine.is_some_and(|engine| engine.admit(&capability.inner).is_ok())
    }

    /// Makes the capabilities the door hands out now.
    pub(crate) fn capabilities(
        &self,
    ) -> impl Fn(Capability, bool) -> DoorCapability + use<B, D, W> {
        let (door, generation) = (self.id, self.generation());
        let login = self.controller.snapshot().generation;
        move |inner, credentialed| DoorCapability {
            door,
            generation,
            login,
            credentialed,
            inner,
            resend: None,
            #[cfg(feature = "account-actor")]
            epoch: None,
            #[cfg(feature = "account-actor")]
            actor: None,
            #[cfg(feature = "account-actor")]
            fetch: None,
        }
    }

    /// Read the committed record again: when another session over the same store signed
    /// out, or in again even as the same subject, or the store cannot be read, the shown
    /// engine retires before anything else it asked for is answered, sent or written.
    pub(crate) fn follow(&mut self) {
        let moved = self.verify();
        if !self.contended && (moved != Ok(false) || self.opened != self.verified) {
            self.reconcile();
        }
    }

    /// Read the record without waiting for its lease. `Ok` says whether it moved, and the
    /// snapshot is then current as of `verified`, the persisted revision it read; an
    /// unreadable store's state is in the snapshot; a held lease sets `contended`.
    fn verify(&mut self) -> Result<bool, AuthError> {
        let moved = self.controller.try_follow_store();
        self.contended = moved == Err(AuthError::StorageBusy);
        if moved.is_ok() {
            self.verified = self.controller.committed();
        }
        moved
    }

    /// Answer the account calls the engine released; whether there were any.
    fn answer_calls(&mut self) -> bool {
        let generation = self.generation();
        let mut calls = Vec::new();
        self.stage
            .each(|engine| calls.append(&mut engine.take_calls()));
        let answered = !calls.is_empty();
        for call in calls {
            // An earlier call of this batch retired the engine that asked: the rest are fenced.
            if self.generation() != generation {
                break;
            }
            match call.source.as_str() {
                "exactAccount" => {
                    let snapshot = self.shown();
                    let reply =
                        self.reply(&call.source, |p, t| account::account_value(p, t, &snapshot));
                    self.hand(&call.capability, reply);
                }
                "exactSignIn" => self.begin_sign_in(call.capability),
                "exactSignOut" => {
                    let outcome = self.controller.sign_out();
                    // A sign-out ends the open sign-in: the controller dropped it. A refused
                    // one leaves it as it was, for its steps to finish.
                    if outcome.is_ok() {
                        self.end_sign_in();
                    }
                    if W::LEAVES_FIRST {
                        self.follow_failed(&outcome);
                    }
                    let own = outcome.is_ok();
                    let outcome = outcome.unwrap_or_else(AuthOutcome::from);
                    self.conclude(&call.source, &call.capability, &outcome);
                    if own && self.generation() != generation {
                        self.signed_out = Some(generation);
                    }
                }
                _ => {
                    let capability = self.capabilities()(call.capability, false);
                    #[cfg(feature = "account-actor")]
                    let capability = DoorCapability {
                        epoch: self
                            .stage
                            .asked(&capability.inner)
                            .and_then(|engine| engine.actor_epoch(&capability.inner)),
                        ..capability
                    };
                    self.calls.push(Call {
                        capability,
                        target: call.target,
                        source: call.source,
                        args: call.args,
                    });
                }
            }
        }
        answered
    }

    /// The login the account record shows: a signed-in login whose partition was refused
    /// says why in its `error`, which names the collection and no file.
    fn shown(&self) -> std::borrow::Cow<'_, AccountSnapshot> {
        match (&self.stage, &self.refused) {
            (Stage::Outside(_, under), Some(refused)) if under.refused => {
                let mut snapshot = self.controller.snapshot().clone();
                snapshot.error = refused.message();
                std::borrow::Cow::Owned(snapshot)
            }
            _ => std::borrow::Cow::Borrowed(self.controller.snapshot()),
        }
    }

    /// Answer an account operation's `call` with `outcome`. A changed login raises the
    /// generation before the asking engine hears it: nothing it posts from then on reaches
    /// the old partition.
    pub(crate) fn conclude(&mut self, source: &str, call: &Capability, outcome: &AuthOutcome) {
        let moving = self.moving();
        if moving {
            self.raise_generation();
        }
        let reply = self.reply(source, |p, t| account::outcome_value(p, t, outcome));
        #[cfg(test)]
        if self.seed == Seed::AnswersFirst {
            self.hand(call, reply.clone());
        }
        if W::LEAVES_FIRST && moving {
            self.depart();
        }
        if let Some(answers) = self.leaving.as_mut().filter(|_| W::LEAVES_FIRST) {
            return answers.push((call.clone(), reply));
        }
        self.hand(call, reply);
        if moving {
            self.leave();
        }
    }

    /// A sign-out that failed can have written the record before it did: the record decides
    /// whether the windows stay. One refused for the store's lease wrote nothing. While the
    /// record cannot be read, the windows leave, and open again on the login it then shows.
    fn follow_failed(&mut self, outcome: &Result<AuthOutcome, AuthError>) {
        #[cfg(test)]
        if self.seed == Seed::ByOutcome {
            return;
        }
        if outcome
            .as_ref()
            .is_err_and(|why| *why != AuthError::StorageBusy)
        {
            let _ = self.verify();
            if self.contended {
                self.raise_generation();
                self.depart();
            }
        }
    }

    /// Wait for the host to take every window's view out. Nothing the engines asked for is
    /// handed out meanwhile.
    fn depart(&mut self) {
        self.drop_sign_in();
        self.refresh.detach();
        self.leaving.get_or_insert_default();
    }

    /// The record the plan's row for `source` declares, as a call's answer.
    fn reply(
        &self,
        source: &str,
        value: impl FnOnce(&Plan, TypesId) -> Result<Value, String>,
    ) -> Reply {
        let row = self
            .plan
            .sources
            .iter()
            .find(|row| self.plan.str(row.name) == source);
        let value = match row {
            Some(row) => value(&self.plan, row.ty),
            None => Err(format!("the plan declares no source `{source}`")),
        };
        let failure = |message: String| CallFailure::new(CallFailureKind::Unavailable, message);
        Reply::Called(value.map(|v| v.to_bytes()).map_err(failure))
    }

    /// Answer the engine shown now, which asked.
    fn hand(&mut self, capability: &Capability, reply: Reply) {
        if let Some(engine) = self.stage.asked(capability) {
            engine.deliver(capability, reply);
        }
    }

    /// Retire the engine when the committed login is not the one it shows.
    fn reconcile(&mut self) {
        if !self.leaving() && self.moving() {
            self.retire();
        }
    }

    fn raise_generation(&mut self) {
        self.live.fetch_add(1, SeqCst);
        #[cfg(feature = "stream-retirement")]
        for stop in self.streams.drain(..).filter_map(|weak| weak.upgrade()) {
            stop();
        }
    }

    /// Retire the shown engine. The generation rises before anything else: whatever the old
    /// engine posts, is answered or sends from now on is refused, on the writer's thread too.
    fn retire(&mut self) {
        self.raise_generation();
        if W::LEAVES_FIRST {
            return self.depart();
        }
        self.refresh.detach();
        self.leave();
    }

    /// Whether the committed login is not the one the engine shows: another account, the
    /// same account under another login generation, or a record written since the engine
    /// opened, even with the same login (a write that failed after it began, say): an engine
    /// outside is then opened again under the revision read, so its work is not left fenced.
    fn moving(&self) -> bool {
        if self.windows.vacant() {
            return false;
        }
        let snapshot = self.controller.snapshot();
        let wanted = (snapshot.state == AccountState::SignedIn).then_some(&snapshot.account_key);
        match &self.stage {
            Stage::Inside(_, key) | Stage::Starting(_, key) | Stage::Retrying(key) => {
                wanted != Some(key)
                    || snapshot.generation != self.login
                    || self.opened != self.verified
            }
            // A refused start stays outside until the login changes or a retry is asked.
            Stage::Outside(_, under) if under.refused => {
                (snapshot.state, snapshot.generation) != (under.state, under.login)
                    || self.opened != self.verified
            }
            Stage::Outside(_, under) => {
                wanted.is_some()
                    || (snapshot.state, &snapshot.error, snapshot.generation)
                        != (under.state, &under.error, under.login)
                    || self.opened != self.verified
            }
            Stage::Closing(_) => false,
            Stage::Failed => true,
        }
    }

    /// Leave the retired engine: close its partition, or open the committed login's stage.
    /// An open sign-in ends with it.
    fn leave(&mut self) {
        self.drop_sign_in();
        self.retries = 0;
        self.stage = match std::mem::replace(&mut self.stage, Stage::Failed) {
            Stage::Inside(started, key) => {
                self.released = Some(key);
                let wake = self.wake.clone();
                Stage::Closing(started.begin_close(move || wake()))
            }
            Stage::Closing(closing) => Stage::Closing(closing),
            // A dropped start's writer closes by itself.
            Stage::Starting(_, key) | Stage::Retrying(key) => {
                self.released = Some(key);
                self.retry = None;
                self.enter_stage()
            }
            Stage::Outside(..) | Stage::Failed => {
                self.retry = None;
                self.enter_stage()
            }
        };
        self.advance();
    }

    fn advance(&mut self) {
        loop {
            self.stage = match std::mem::replace(&mut self.stage, Stage::Failed) {
                Stage::Starting(starting, key) => match starting.pump() {
                    Progress::Waiting(starting) => Stage::Starting(starting, key),
                    Progress::Ready(started) => self.inside(started, key),
                    Progress::Refused(why) => self.refused(why, key),
                },
                Stage::Closing(closing) => match closing.pump() {
                    CloseProgress::Closing(closing) => Stage::Closing(closing),
                    CloseProgress::Closed(ended) => {
                        // The writer let its lease go: a refusal from now on is another's.
                        self.released = None;
                        self.ended = Some(ended);
                        self.stage = self.enter_stage();
                        continue;
                    }
                },
                other => other,
            };
            return;
        }
    }

    fn inside(&mut self, started: Started<W::Inside>, key: String) -> Stage<W> {
        let fence = self.fence();
        let mut started = started.with_door(move |writer| Fenced::new(writer, fence));
        let account = Account {
            #[cfg(exact_root_settings)]
            settings: self.settings,
            kept: &read_account_kept(&self.config.base, &key),
            key: &key,
        };
        let select = || select(&self.config);
        let opened = self.windows.inside(&mut started.engine, &select, &account);
        if let Err(why) = opened {
            self.failure = Some(why);
        }
        started.post_released();
        (self.retries, self.refused, self.released) = (0, None, None);
        Stage::Inside(Box::new(started), key)
    }

    /// A fence for what opens now: the door's generation and the login revision the shown
    /// engine opens under.
    fn fence(&self) -> Fence {
        Fence::new(self.live.clone(), self.committed.clone(), self.opened)
    }

    /// The stage the committed login asks for, read again: its partition when signed in.
    fn enter_stage(&mut self) -> Stage<W> {
        let _ = self.verify();
        let snapshot = self.controller.snapshot().clone();
        let renews = snapshot.generation != self.login;
        #[cfg(test)]
        let renews = renews && self.seed != Seed::KeepsSettings;
        if renews {
            self.windows.renew();
        }
        (self.login, self.opened) = (snapshot.generation, self.verified);
        if snapshot.state == AccountState::SignedIn && !self.windows.vacant() {
            if W::LEAVES_FIRST && self.contended {
                // The login may have ended: its rows wait until the record reads again.
                self.retry = Some(Instant::now() + RETRY);
                return Stage::Retrying(snapshot.account_key);
            }
            match self.start(&snapshot) {
                Ok(starting) => return Stage::Starting(starting, snapshot.account_key),
                Err(why) => return self.refused(why, snapshot.account_key),
            }
        }
        self.outside(false)
    }

    /// A refused start. Only a lease this door's own last writer of the account still holds
    /// is waited for: tried again shortly, a bounded number of times, with no engine shown.
    /// Any other refusal (another session holds the partition, the disk is full, the files
    /// are denied, the writer was silent) goes outside, and the account record says why.
    fn refused(&mut self, why: StartRefused, key: String) -> Stage<W> {
        let busy = matches!(why.why, Why::Store(Refused::Store(Refusal::Busy)));
        let own = busy && self.released.as_deref() == Some(key.as_str());
        self.refused = Some(why);
        if own && self.retries < RETRIES {
            self.retries += 1;
            self.retry = Some(Instant::now() + RETRY);
            return Stage::Retrying(key);
        }
        if own {
            self.released = None;
        }
        self.retries = 0;
        self.outside(true)
    }

    fn outside(&mut self, refused: bool) -> Stage<W> {
        let snapshot = self.controller.snapshot();
        let under = Under {
            state: snapshot.state,
            error: snapshot.error.clone(),
            login: snapshot.generation,
            refused,
        };
        match self.windows.outside(&|| select(&self.config)) {
            Ok(engines) => Stage::Outside(Box::new(engines), under),
            Err(why) => {
                self.failure = Some(why);
                Stage::Failed
            }
        }
    }

    /// Start the account's partition. Its directory refuses every commit once this login's
    /// generation has passed, so the writer's thread fences what was posted before it rose.
    fn start(&mut self, snapshot: &AccountSnapshot) -> Result<Starting<W::Inside>, StartRefused> {
        let account = AccountDirectory::new(&self.config.base, &snapshot.account_key)?;
        let plan = decode(&self.config).map_err(|error| StartRefused {
            name: self.name.clone(),
            path: account.path().into(),
            why: Why::Envelope(error.to_string()),
        })?;
        let app_id = plan.plan().app_id.clone();
        let partition =
            account_collection_partition(&app_id, &snapshot.issuer, &snapshot.subject, &self.name);
        // The collection's declared order is kept by the writer's projected entries.
        let writer = plan.projected_order().and(ProjectedOrigin::LINKS);
        let links = ProductLinks {
            collection: CollectionLinks::for_admitted_plan(&plan),
            writer,
        };
        // The door keeps its own wake for future starts. Track just this
        // writer's copies, including one held past a startup timeout.
        let wake = Arc::new(self.wake.clone());
        self.writer_wake = Arc::downgrade(&wake);
        let (directories, fence) = (self.directories.clone(), self.fence());
        exact_origin_start::start_account(
            plan,
            links,
            account,
            move || FencedDirectory::new(directories(partition), fence),
            descriptor,
            self.config.silent,
            move || wake(),
            self.windows.start(),
        )
    }
}

fn decode(config: &DoorConfig) -> Result<CollectionPlan, PlanError> {
    CollectionPlan::decode_with_account(&config.envelope, Admission::Open, config.read)
}

fn select(config: &DoorConfig) -> Result<SelectedCollection, String> {
    let plan = decode(config).map_err(|error| error.to_string())?;
    CollectionLinks::for_admitted_plan(&plan).select(plan)
}

/// Outside any partition a write has nowhere to go: refuse each, as a writer that must recover
/// refuses it. The opening stays unanswered, so the collection shows pending, not failed.
fn refuse_outside(engine: &mut AccountEngine) {
    loop {
        let work = Collections::take_collection_work(engine);
        if work.is_empty() {
            return;
        }
        for work in work {
            let recover = OriginRefusal::RecoveryRequired;
            let reply = match work.op {
                CollectionOp::Open { .. } => continue,
                CollectionOp::Replace { .. } => {
                    CollectionReply::Replaced(Err(ReplaceRefusal::Port(recover)))
                }
                CollectionOp::CommitPage(_) => CollectionReply::Paged(Box::new(Err(
                    exact_collection_door::PageRefused::Replace(ReplaceRefusal::Port(recover)),
                ))),
                CollectionOp::Read { .. } => {
                    CollectionReply::Read(Err(OriginRefusal::Store(StoreWhy::RetryWhenAvailable)))
                }
                CollectionOp::Edit(edit) => {
                    CollectionReply::Edited(EditDelivery::Answer(EditReply::Refused {
                        op: edit.op,
                        why: recover,
                    }))
                }
            };
            Collections::deliver_collection(engine, &work.capability, reply);
        }
    }
}

impl<B, D, W> Drop for AccountDoor<'_, B, D, W>
where
    B: LeasedBackend + 'static,
    D: StoreDirectory + 'static,
    W: Windows,
{
    /// A door that goes away lets the store's sign-in go with it.
    fn drop(&mut self) {
        self.backend.logins().release(self.id);
    }
}
