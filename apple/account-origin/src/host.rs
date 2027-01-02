//! The Apple host's account origin (LLP 1172.026.006 §8, LLP 1172.009 E5, E11, E15). One value
//! per session controller owns the credential store, the account door over it and everything
//! the door hands the host (P12). It never blocks the pumping thread (P2): the envelope and the
//! store's handle are read on the origin's own start thread, which also makes the door's first
//! read of the store, so the pumping thread opens the door with no Security call; after an
//! unlock the store is read again on a thread of its own before the door reloads; the store's
//! lease is only tried on the pumping thread ([`Trying`]); the door's partition starts and
//! closes on its writer's thread, the sheet answers on the host's main thread, every request
//! is sent by the host's carrier, and a token request waits on a thread of its own.
//!
//! The pump that lands such a read only opens or reloads the door from it, and wakes the host:
//! the pump after it reads the store itself, so every request is handed off under the login
//! as it stands then, never as a read made before another handle signed out.
//!
//! A cold launch with a kept login opens that account's partition with no network; signed out,
//! the engine runs outside any partition and no directory is made; before first unlock the
//! account reads `locked` and the store is left as it is, and once protected data is available
//! the door reads it again and opens the account; a notice heard before the door opened is
//! kept until it has. While the system prewarms the app nothing is read: the door opens when
//! the app becomes active.
//!
//! The scene's controller owns its origin, and so its own handle on the credential store, as
//! another process would: the store's lease fences every write across handles, and a door
//! follows a login another handle changed at its next pump, which the host runs at every
//! activation. An app with one window has an origin for its scene. An app with several has one
//! origin for them all ([`Many`]), because a second one could not open the partition, and its
//! window would show the account's rows after a sign-out in the first (LLP 1172.009.001).
//!
//! The door retires its engine at every change of login, whoever made it. The origin counts
//! the engines it has shown: each new one is a new mount, and the host shows it in a fresh
//! session view, so nothing a person typed under one account reaches another. A view of an
//! earlier mount is refused. A partition's engine is mounted once its writer answered its first
//! read, whatever a refresh or a request waits on, so its first presented revision already
//! shows the account's rows. In an app with several windows a change of login ends the mounts
//! of all of them, and nothing answers it until the host has taken every view out.
//!
//! Every request the origin hands the carrier has an id, a token request's included. When the
//! shown engine cancels a request, the login that asked for it retires, or the sign-in attempt
//! a token exchange is for is no longer the open one, the origin tells the carrier to cancel
//! it: the carrier stops the transfer and answers it once, as refused. So it does for every
//! request in flight when the origin goes.
use crate::carrier::{Answer, Carrier, Completion, ExchangeGate, HostTransport, Inbox};
use crate::launch::Launch;
use crate::startup::{prime, Answers, Start, Trying};
use crate::windows::Shows;
use exact_apple_auth::answer;
use exact_auth_door::{AccountDoor, AccountEngine, Many, One, Phase};
use exact_auth_door::{Proof, SharedStore, SignInStep, SignInTicket};
use exact_auth_oauth::{AccountSnapshot, AccountState, AuthConfig, AuthError};
use exact_engine_api::{CallFailure, CallFailureKind, Reply, Verdict};
use exact_secrets::LeasedBackend;
use exact_store_api::StoreDirectory;
use exact_store_file_host::NativeDirectory;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Whether the system is prewarming the app (`ActivePrewarm=1`): no credential or partition is
/// read until it becomes active (LLP 1192 §S3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    Active,
    Prewarming,
}

/// What the origin's start thread prepares: the envelope's bytes, the store's handle and the
/// sign-in configuration the door's first read of the store is made for.
pub struct Prepared<B> {
    #[cfg(feature = "app-sources")]
    pub script: Option<Vec<u8>>,
    #[cfg(feature = "account-actor")]
    pub actor: Vec<String>,
    pub envelope: Vec<u8>,
    pub backend: B,
    pub auth: AuthConfig,
}

/// Launches the door from the envelope the start thread read, on the pumping thread.
pub type Launcher<D> = Box<dyn FnOnce(Vec<u8>) -> Result<Launch<D>, String>>;

struct Landed<B> {
    envelope: Vec<u8>,
    backend: Arc<B>,
    answers: Answers,
    #[cfg(feature = "app-sources")]
    script: Option<Vec<u8>>,
    #[cfg(feature = "account-actor")]
    actor: Vec<String>,
}

/// A request the carrier has not answered: the login generation that asked, and the shown
/// engine's request or the sign-in attempt it is for. A refresh is for neither.
struct Flight<A> {
    generation: u64,
    asked: Option<A>,
    #[cfg(feature = "account-actor")]
    actor: Option<(u64, std::sync::Weak<()>)>,
    attempt: Option<SignInTicket>,
    gate: Option<Arc<ExchangeGate>>,
}

/// The account origin of one session controller, or of all the windows of an app.
pub struct AccountOrigin<B, D = NativeDirectory, W = One>
where
    B: LeasedBackend + 'static,
    D: StoreDirectory + 'static,
    W: Shows,
{
    #[cfg(feature = "account-modules")]
    pub(crate) providers: Box<crate::modules::Providers>,
    /// Declared before `store`, which it borrows, so it is dropped first.
    pub(crate) door: Option<AccountDoor<'static, Trying<B>, D, W>>,
    /// Boxed so its address holds while the origin moves. Set once, never replaced or moved
    /// out.
    store: Option<Box<SharedStore<Trying<B>>>>,
    launch: Option<Launch<D>>,
    /// The start thread's work and what launches the door once it lands.
    starting: Option<(Start<Landed<B>>, Launcher<D>)>,
    /// The store read again after an unlock, on a thread of its own.
    unlocking: Option<Start<Answers>>,
    /// Protected data became available before the door opened: it is read again once it has.
    pending_unlock: bool,
    /// The sign-in configuration the store is read for.
    auth: Option<AuthConfig>,
    /// Whether the app is active, so the door opens once the store and launch are prepared.
    active: bool,
    profile: Option<(String, url::Url)>,
    #[cfg(feature = "app-sources")]
    app: Option<crate::app::App<W>>,
    #[cfg(exact_app_library)]
    pub(crate) libraries: crate::app_code::Libraries,
    #[cfg(feature = "account-sockets")]
    pub(crate) sockets: Option<exact_apple_session::actor_sockets::Transport>,
    carrier: Arc<dyn Carrier>,
    inbox: Arc<Inbox>,
    shown: W::Mounts,
    /// The engines shown so far.
    mounts: u64,
    /// Completions refused because their engine had retired.
    stale: u64,
    /// The last request id handed out; token requests are numbered with the rest.
    requests: u64,
    /// Each request the carrier has not answered, by id.
    in_flight: HashMap<u64, Flight<W::Asked>>,
    /// Requests the origin told the carrier to cancel.
    cancelled: u64,
    /// Why the origin could not begin or its door could not open.
    failure: Option<String>,
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Shows> AccountOrigin<B, D, W> {
    /// An origin over `backend`, launched by `launch`, whose sheet and requests `carrier`
    /// carries; `wake` asks the host to pump, from any thread. Nothing is read while
    /// `startup` is `Prewarming`.
    pub fn new(
        backend: B,
        launch: Launch<D>,
        carrier: Arc<dyn Carrier>,
        wake: Arc<dyn Fn() + Send + Sync>,
        startup: Startup,
    ) -> Self {
        let mut origin = Self::starting(carrier, wake);
        origin.active = startup == Startup::Active;
        origin.prepared(backend, launch);
        origin
    }

    /// An active origin whose `prepare` runs on the origin's own start thread, which then makes
    /// the door's first read of the store and wakes the host. The pump after that launches the
    /// door with `launch`, its first read answered from what the start thread heard.
    pub fn begin(
        carrier: Arc<dyn Carrier>,
        wake: Arc<dyn Fn() + Send + Sync>,
        prepare: impl FnOnce() -> Result<Prepared<B>, String> + Send + 'static,
        launch: Launcher<D>,
    ) -> Self {
        let start = Start::spawn(
            move || {
                let prepared = prepare()?;
                let backend = Arc::new(prepared.backend);
                let answers = prime(&backend, prepared.auth);
                Ok(Landed {
                    envelope: prepared.envelope,
                    backend,
                    answers,
                    #[cfg(feature = "app-sources")]
                    script: prepared.script,
                    #[cfg(feature = "account-actor")]
                    actor: prepared.actor,
                })
            },
            wake.clone(),
        );
        let mut origin = Self::starting(carrier, wake);
        origin.starting = Some((start, launch));
        origin
    }

    /// An active origin whose store and launch are still being prepared off the pumping
    /// thread: it shows nothing until [`Self::prepared`], or [`Self::refused`].
    pub fn starting(carrier: Arc<dyn Carrier>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            #[cfg(feature = "account-modules")]
            providers: Box::default(),
            door: None,
            profile: None,
            #[cfg(feature = "app-sources")]
            app: None,
            #[cfg(exact_app_library)]
            libraries: crate::app_code::Libraries::new(wake.clone()),
            #[cfg(feature = "account-sockets")]
            sockets: None,
            store: None,
            launch: None,
            starting: None,
            unlocking: None,
            pending_unlock: false,
            auth: None,
            active: true,
            carrier,
            inbox: Inbox::new(wake),
            shown: Default::default(),
            mounts: 0,
            stale: 0,
            requests: 0,
            in_flight: HashMap::new(),
            cancelled: 0,
            failure: None,
        }
    }

    /// The store and launch are prepared: the door opens now when the app is active.
    pub fn prepared(&mut self, backend: B, launch: Launch<D>) {
        self.install(Trying::new(backend), launch);
    }

    fn install(&mut self, store: Trying<B>, launch: Launch<D>) -> bool {
        if self.store.is_some() {
            return false;
        }
        self.auth = Some(launch.config.auth.clone());
        self.store = Some(Box::new(SharedStore::new(store)));
        self.launch = Some(launch);
        self.active && self.open()
    }

    /// The store or launch could not be prepared: the origin shows nothing, and says why.
    pub fn refused(&mut self, why: String) {
        self.failure = Some(why);
    }

    /// The app is active: open the door once its store and launch are prepared.
    pub fn activate(&mut self) {
        self.active = true;
        self.open();
    }

    /// The store, for the door that borrows it.
    fn shared(&self) -> Option<&'static SharedStore<Trying<B>>> {
        let store = self.store.as_deref()?;
        // SAFETY: `store` is boxed, set once, never moved out or replaced, and outlives
        // `door`, which is declared before it and dropped first; no `&mut` to the door leaves
        // this value.
        Some(unsafe { &*(store as *const _) })
    }

    /// Open the door once, reading the kept login with no network and without waiting for
    /// the store's lease, and start the account's partition when it is signed in. The load is
    /// answered from the start thread's read, when it made one.
    fn open(&mut self) -> bool {
        let Some(store) = self.shared() else {
            return false;
        };
        let Some(launch) = self.launch.take() else {
            return false;
        };
        let wake = self.inbox.clone();
        let wake = Arc::new(move || wake.wake());
        let Launch {
            config,
            product,
            directories,
            user_info,
        } = launch;
        self.profile = user_info.map(|url| (config.auth.issuer.clone(), url));
        // The windows that wait open here too: the primed read goes with the scope.
        let opened = store.backend().trying(|| {
            let mut door = W::launch(config, product, store, directories, wake)?;
            #[cfg(all(target_vendor = "apple", exact_root_settings))]
            door.set_account_settings(exact_apple_session::account_settings);
            W::opened(&mut door, &self.shown);
            Ok(door)
        });
        match opened {
            Ok(door) => self.door = Some(door),
            Err(why) => self.failure = Some(why),
        }
        self.loaded()
    }

    /// The door opened or reloaded from a read of the store, whose answers went with it: ask
    /// for the pump that reads the store itself. An unlock heard while the door opened is read
    /// now, when the door reads `locked`, and that read's wake asks for the pump instead, so
    /// the door reloads from it off the pumping thread.
    fn loaded(&mut self) -> bool {
        let locked = self
            .snapshot()
            .is_some_and(|s| s.state == AccountState::Locked);
        match std::mem::take(&mut self.pending_unlock) && locked {
            true => self.protected_data_available(),
            false => self.wake(),
        }
        self.follow_engine()
    }

    /// Whether the door has opened.
    pub fn active(&self) -> bool {
        self.door.is_some()
    }

    /// Protected data became available: read the store again, so a login that was `locked`
    /// before first unlock opens its partition.
    ///
    /// The store is read on a thread of the origin's own, which wakes the host; the pump after
    /// it reloads the door from that read, with no Security call on the pumping thread. Heard
    /// before the door opened, it is kept until the door has.
    pub fn protected_data_available(&mut self) {
        let (Some(_), Some(store), Some(auth)) = (&self.door, self.shared(), &self.auth) else {
            self.pending_unlock = self.door.is_none();
            return;
        };
        let (inner, auth) = (store.backend().inner(), auth.clone());
        let wake = self.inbox.clone();
        let wake = Arc::new(move || wake.wake());
        self.unlocking = Some(Start::spawn(move || Ok(prime(&inner, auth)), wake));
    }

    /// Land the start or the unlock read when it is done, opening or reloading the door from
    /// it; otherwise deliver what landed, pump the door, hand its sign-in steps, refreshes and
    /// requests to the host, and answer the app calls it does not take. Whether a new engine
    /// is shown, or the shown one went away: the host then mounts [`Self::mount`].
    pub fn pump(&mut self) -> bool {
        if let Some(landed) = self.starting.as_ref().and_then(|(start, _)| start.take()) {
            let (_, launch) = self.starting.take().expect("the start lands once");
            let launched = landed.and_then(|read| {
                #[cfg(exact_app_library)]
                if let Ok(plan) = AccountEngine::running_plan(&read.envelope) {
                    self.libraries.set_plan(&plan);
                }
                #[cfg(feature = "app-sources")]
                if let Some(script) = read.script {
                    self.app = Some(crate::app::App::new(
                        &read.envelope,
                        script,
                        #[cfg(feature = "account-actor")]
                        read.actor,
                    )?);
                }
                Ok((
                    Trying::primed(read.backend, Some(read.answers)),
                    launch(read.envelope)?,
                ))
            });
            return match launched {
                Ok((store, launch)) => self.install(store, launch),
                Err(why) => {
                    self.refused(why);
                    false
                }
            };
        }
        if let Some(read) = self.unlocking.as_ref().and_then(Start::take) {
            self.unlocking = None;
            if let (Ok(answers), Some(store), Some(door)) = (read, self.shared(), &mut self.door) {
                store.backend().prime(answers);
                store.backend().trying(|| door.retry_unlock());
                return self.loaded();
            }
        }
        self.receive();
        self.dispatch()
    }

    #[cfg(all(exact_app_library, exact_app_streams))]
    /// A probe asks whether to schedule a frame. A flush reports whether this view can take it.
    pub(crate) fn compiled_frame(&mut self, window: u64, flush: bool) -> bool {
        let Some(door) = &mut self.door else {
            return false;
        };
        if door.contended() || !self.libraries.pending(window) {
            return false;
        }
        if !flush {
            return true;
        }
        let generation = door.generation();
        self.libraries.drain(door, Some(window));
        // Dispatch work the sample released, or arm the retry if this frame lost the lease.
        self.inbox.wake();
        !door.contended() && door.generation() == generation
    }

    fn receive(&mut self) {
        let Some(door) = self.door.as_mut() else {
            return;
        };
        #[cfg(exact_app_library)]
        for (capability, reply) in self.libraries.answers() {
            let verdict = door.deliver(&capability, reply);
            if verdict == Verdict::StaleGeneration {
                self.stale += 1;
            }
        }
        let completions = self.inbox.take();
        #[cfg(feature = "app-sources")]
        let completions = {
            let mut all = completions;
            if let Some(app) = &self.app {
                for inbox in app.inboxes() {
                    if all.is_empty() {
                        all = inbox.take();
                    } else {
                        all.extend(inbox.take());
                    }
                }
            }
            all
        };
        for completion in completions {
            let verdict = match completion {
                Completion::Authorized(ticket, proof) => door.proved(&ticket, proof),
                Completion::Exchanged(id, ticket, done) => {
                    self.in_flight.remove(&id);
                    door.exchanged(&ticket, done)
                }
                Completion::Unsent(id) => {
                    self.in_flight.remove(&id);
                    continue;
                }
                Completion::Refreshed(id, ticket, done) => {
                    self.in_flight.remove(&id);
                    door.refreshed(&ticket, done)
                }
                #[cfg(feature = "app-sources")]
                Completion::Called(capability, reply) => door.deliver(&capability, reply),
                #[cfg(feature = "account-actor")]
                Completion::Read(capability, ticket, read) => {
                    let opens = matches!(read, exact_auth_door::ActorRead::Open);
                    let next = self
                        .app
                        .as_mut()
                        .unwrap()
                        .reader(&capability, ticket, opens);
                    door.actor_read(&capability, read, next)
                }
                #[cfg(feature = "account-actor")]
                Completion::Fetch(capability, request, fetch) => {
                    door.actor_fetch(
                        capability,
                        request.method.to_string(),
                        request.url,
                        request.headers,
                        request.body,
                        fetch,
                    );
                    continue;
                }
                #[cfg(feature = "account-sockets")]
                Completion::Open(opening) => {
                    opening.connect(door, self.sockets);
                    continue;
                }
                Completion::Answered(id, capability, reply) => {
                    self.in_flight.remove(&id);
                    door.deliver(&capability, reply)
                }
            };
            if verdict == Verdict::StaleGeneration {
                self.stale += 1;
            }
        }
        door.pump();
        #[cfg(all(exact_app_library, exact_app_streams))]
        if !door.contended() && !self.libraries.retired(door.generation()) {
            self.libraries.drain(door, None);
        }
    }

    fn dispatch(&mut self) -> bool {
        let Some(door) = self.door.as_mut() else {
            return false;
        };
        let auth = self
            .auth
            .as_ref()
            .expect("an open door has a configuration");
        #[cfg(all(exact_app_library, exact_app_streams))]
        let deferred = door.contended();
        for work in door.take_sign_in() {
            let ticket = work.ticket().clone();
            match work.step() {
                step @ (SignInStep::Authorize { .. } | SignInStep::Password) => {
                    let password = matches!(step, SignInStep::Password);
                    let url = if let SignInStep::Authorize { url } = step {
                        url
                    } else {
                        &auth.token_endpoint
                    };
                    let inbox = self.inbox.clone();
                    inbox.owe();
                    self.carrier.authorize(
                        url,
                        &auth.callback_uri,
                        Box::new(move |end, text| {
                            let proof = answer(end, &text).and_then(|value| {
                                if !password {
                                    return Ok(Proof::Callback(value));
                                }
                                let (username, password) = value
                                    .split_once('\0')
                                    .ok_or(AuthError::AuthorizationRefused)?;
                                Ok(Proof::Password(exact_auth_oauth::Credentials {
                                    username: username.into(),
                                    password: password.into(),
                                }))
                            });
                            inbox.push(Completion::Authorized(ticket, proof));
                        }),
                    );
                }
                SignInStep::Exchange { .. } => {
                    self.requests += 1;
                    let id = self.requests;
                    let gate = Arc::new(ExchangeGate::default());
                    let flight = Flight {
                        generation: door.generation(),
                        asked: None,
                        #[cfg(feature = "account-actor")]
                        actor: None,
                        attempt: Some(ticket.clone()),
                        gate: Some(gate.clone()),
                    };
                    self.in_flight.insert(id, flight);
                    let inbox = self.inbox.clone();
                    self.requests += u64::from(self.profile.is_some());
                    let transport =
                        HostTransport::gated(self.carrier.clone(), id, gate, self.profile.clone())
                            .configured(auth);
                    inbox.owe();
                    off_main(move || match work.exchange_with(&transport) {
                        Some(done) => inbox.push(Completion::Exchanged(id, ticket, done)),
                        None => inbox.push(Completion::Unsent(id)),
                    });
                }
            }
        }
        for step in door.take_refresh() {
            self.requests += 1;
            let id = self.requests;
            let gate = Arc::new(ExchangeGate::default());
            let flight = Flight {
                generation: door.generation(),
                asked: None,
                #[cfg(feature = "account-actor")]
                actor: None,
                attempt: None,
                gate: Some(gate.clone()),
            };
            self.in_flight.insert(id, flight);
            let inbox = self.inbox.clone();
            self.requests += u64::from(self.profile.is_some());
            let transport =
                HostTransport::gated(self.carrier.clone(), id, gate, self.profile.clone())
                    .configured(auth);
            inbox.owe();
            off_main(move || {
                let done = step.refresh_with(&transport);
                inbox.push(Completion::Refreshed(id, step.ticket().clone(), done));
            });
        }
        #[cfg(exact_picture_cache)]
        self.carrier.observe_pictures(door.snapshot());
        for work in door.take_work() {
            let (inbox, carrier) = (self.inbox.clone(), self.carrier.clone());
            let capability = work.capability().clone();
            let asked = W::asked(&capability);
            let generation = capability.generation();
            let id = self.requests + 1;
            // The carrier only takes the request: the door holds the store's lease while it
            // does, and nothing waits for the answer here.
            let owed = inbox.clone();
            let picture = work.picture().cloned();
            #[cfg(feature = "account-actor")]
            let peers = work.actor_addresses();
            #[cfg(feature = "account-actor")]
            let stream = work.actor_stream().map(|body| {
                let task = BodyTask(Arc::downgrade(&carrier), id);
                (body, Box::new(task) as Box<dyn Send>)
            });
            let sent = door.dispatch(&work, move |out| {
                owed.owe();
                let request = crate::Request {
                    picture,
                    #[cfg(feature = "account-actor")]
                    peers,
                    #[cfg(feature = "account-actor")]
                    stream,
                    id,
                    method: out.method.into(),
                    url: out.url.into(),
                    headers: out.headers.to_vec(),
                    body: out.body.to_vec(),
                };
                #[cfg(feature = "account-actor")]
                let bearer = request.peers.as_ref().and_then(|_| {
                    request.headers.iter().find_map(|(name, value)| {
                        (name == "Authorization")
                            .then(|| value.strip_prefix("Bearer "))
                            .flatten()
                            .map(str::to_owned)
                    })
                });
                let done = move |answer: Answer| {
                    #[cfg(feature = "account-actor")]
                    let answer = answer.without_bearer(bearer.as_deref());
                    inbox.push(Completion::Answered(id, capability, answer.reply()));
                };
                carrier.send(request, Box::new(done));
            });
            if sent.is_ok() {
                self.requests = id;
                let flight = Flight {
                    generation,
                    asked: Some(asked),
                    #[cfg(feature = "account-actor")]
                    actor: work.actor_owner(),
                    attempt: None,
                    gate: None,
                };
                self.in_flight.insert(id, flight);
            }
        }
        let cancelled = W::cancelled(door, &self.shown);
        #[cfg_attr(not(exact_app_library), allow(unused_mut))]
        let mut calls = door.take_calls();
        #[cfg(feature = "account-modules")]
        self.providers.collect(door, &mut calls);
        #[cfg(all(exact_app_library, exact_app_streams))]
        if self.libraries.retired(door.generation()) {
            // Dispatch can discover a new login. Count old samples before dropping their tickets.
            self.libraries.drain(door, None);
        } else if deferred && !door.contended() && self.libraries.buffered() {
            // A later lease check cleared the deadline. A nonempty queue gets no second wake.
            self.inbox.wake();
        }
        #[cfg(any(feature = "app-sources", exact_app_library))]
        let scope = (door.generation(), door.snapshot().generation);
        #[cfg(exact_app_library)]
        {
            self.libraries.follow(scope);
            self.libraries.retain(|cap| door.module_admitted(cap));
            self.libraries.take(&mut calls, &mut self.requests);
        }
        #[cfg(feature = "app-sources")]
        if let Some(app) = &mut self.app {
            app.follow(scope, door);
        }
        for call in calls {
            #[cfg(feature = "app-sources")]
            if let Some(app) = &mut self.app {
                app.ask(
                    scope,
                    #[cfg(feature = "account-actor")]
                    W::navigation_epoch(door, call.capability.window()),
                    call,
                    &self.inbox,
                    #[cfg(feature = "account-files")]
                    door.account_files(),
                );
                continue;
            }
            let failure = CallFailure::new(
                CallFailureKind::Unavailable,
                format!(
                    "the Apple account host answers no app call `{}`",
                    call.source
                ),
            );
            door.deliver(&call.capability, Reply::Called(Err(failure)));
        }
        self.cancel(|_host, flight| {
            #[cfg(feature = "account-actor")]
            if let Some((issued, owner)) = &flight.actor {
                let id = W::window(flight.asked.as_ref().unwrap());
                return owner.strong_count() == 0
                    || *issued != W::navigation_epoch(_host.door.as_ref().unwrap(), id);
            }
            (flight.asked.as_ref()).is_some_and(|asked| cancelled.contains(asked))
        });
        self.cancel_ended_exchange();
        self.follow_engine()
    }

    /// A token exchange for an attempt that ended, or that another replaced, stops.
    fn cancel_ended_exchange(&mut self) {
        let door = self.door.as_ref();
        let open = door.and_then(|door| door.attempt().cloned());
        self.cancel(|_, flight| flight.attempt.is_some() && flight.attempt != open);
    }

    /// Count a new mount for each window whose engine the door replaced, or took away:
    /// whether the host mounts again.
    fn follow_engine(&mut self) -> bool {
        let Some(door) = self.door.as_mut() else {
            return false;
        };
        let changed = W::follow(door, &mut self.shown, &mut self.mounts);
        // Every request of a retired login stops: its answer would be refused anyway.
        let generation = door.generation();
        self.cancel(|_, flight| flight.generation != generation);
        changed
    }

    /// Tell the carrier to cancel each request in flight that `stops`. Each leaves the flight
    /// then, and the carrier answers it once, refused.
    fn cancel(&mut self, stops: impl Fn(&Self, &Flight<W::Asked>) -> bool) {
        let mut ids: Vec<u64> = self
            .in_flight
            .iter()
            .filter(|(_, flight)| stops(self, flight))
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        for id in ids {
            let flight = self.in_flight.remove(&id);
            self.cancelled += 1;
            let request = flight
                .and_then(|f| f.gate)
                .map_or(Some(id), |gate| gate.cancel());
            if let Some(request) = request {
                self.carrier.cancel(request);
            }
        }
    }

    /// Requests the origin told the carrier to cancel.
    pub fn cancelled(&self) -> u64 {
        self.cancelled
    }

    #[cfg(feature = "account-modules")]
    pub(crate) fn window_of(&self, mount: u64) -> u64 {
        W::showing(&self.shown, mount)
    }

    /// The engine shown as `mount`, when it still is: a view of an earlier mount is refused,
    /// so what it posts never reaches another login's engine.
    pub fn engine_for(&mut self, mount: u64) -> Result<&mut AccountEngine, String> {
        let door = self.door.as_mut();
        door.and_then(|door| W::shown(door, &self.shown, mount))
            .ok_or_else(|| "StaleGeneration; the account changed: show the view now mounted".into())
    }

    #[cfg(any(test, exact_restoration_state, feature = "account-streams"))]
    pub(crate) fn inside(&self) -> bool {
        self.phase() == Some(exact_auth_door::Phase::Inside)
            && self.door.as_ref().is_some_and(|d| !d.leaving())
    }

    #[cfg(any(test, exact_restoration_state))]
    pub(crate) fn waiting_for_login(&self) -> bool {
        let Some(door) = &self.door else { return false };
        match door.snapshot().state {
            AccountState::Locked | AccountState::Unavailable => true,
            AccountState::SignedOut => false,
            AccountState::SignedIn => door
                .refused_start()
                .is_some_and(|why| why.retry() == exact_origin_start::Retry::Later),
        }
    }

    #[cfg(feature = "account-streams")]
    pub(crate) fn connect_stream(
        &mut self,
        mount: u64,
        request: &crate::view::streams::Request,
        stop: std::rc::Weak<dyn Fn()>,
        open: &mut dyn FnMut(Vec<(String, String)>),
    ) -> Result<(), exact_auth_door::Unopened> {
        use exact_auth_door::Unopened;
        if !self.inside() {
            return Err(Unopened::Retired);
        }
        let door = self.door.as_mut().ok_or(Unopened::Retired)?;
        let target = grant_url(&request.url)?;
        door.open_window_stream(
            door.generation(),
            |door| W::shown(door, &self.shown, mount),
            target.as_str(),
            request.headers.clone(),
            open,
        )?;
        door.retire_stream(stop);
        Ok(())
    }

    pub fn snapshot(&self) -> Option<&AccountSnapshot> {
        self.door.as_ref().map(|door| door.snapshot())
    }

    pub fn phase(&self) -> Option<Phase> {
        self.door.as_ref().map(|door| door.phase())
    }

    pub fn generation(&self) -> u64 {
        self.door.as_ref().map_or(0, |door| door.generation())
    }

    /// The account key whose partition is starting or open.
    pub fn partition(&self) -> Option<String> {
        self.door.as_ref()?.partition().map(str::to_owned)
    }

    /// A token exchange with no sign-in ticket owns a refresh until its answer lands.
    pub(crate) fn refreshing(&self) -> bool {
        self.in_flight
            .values()
            .any(|flight| flight.gate.is_some() && flight.attempt.is_none())
    }

    /// Whether nothing waits on a writer, a retry, a refresh, a read of the store or the host:
    /// every step and request handed out has answered and been delivered.
    pub fn settled(&self) -> bool {
        let door = self.door.as_ref().is_none_or(|door| door.settled());
        let reading = self.starting.is_some() || self.unlocking.is_some();
        door && !reading && self.outstanding() == 0
    }

    /// How many sheets, token requests, refreshes and requests handed to the host have not
    /// answered yet.
    pub fn outstanding(&self) -> usize {
        let count = self.inbox.outstanding();
        #[cfg(feature = "app-sources")]
        let count = count
            + self.app.as_ref().map_or(0, |app| {
                app.inboxes().map(Inbox::outstanding).sum::<usize>()
            });
        count
    }

    /// When the host pumps again with no wake.
    pub fn deadline(&self) -> Option<Instant> {
        let retry = self.door.as_ref()?.deadline();
        // A later step in this pump may have acquired the lease and cleared
        // its deadline after a socket returned to the inbox.
        #[cfg(feature = "account-sockets")]
        if retry.is_none()
            && self
                .app
                .as_ref()
                .is_some_and(|app| app.inboxes().any(Inbox::has_landed))
        {
            return Some(Instant::now());
        }
        retry
    }

    /// Nanoseconds from `now` until the host pumps again with no wake, or `u64::MAX` while
    /// it waits for one.
    pub fn wait_ns(&self, now: Instant) -> u64 {
        wait_ns(self.settled(), self.deadline(), now)
    }

    /// Completions refused because the engine that asked had retired.
    pub fn stale(&self) -> u64 {
        #[cfg(all(exact_app_library, exact_app_streams))]
        if let Some(door) = &self.door {
            return self.stale + door.stale_compiled_reads();
        }
        self.stale
    }

    /// Why the door did not open or no engine did.
    pub fn failure(&self) -> Option<String> {
        let door = self.door.as_ref().and_then(|door| door.failure());
        self.failure.clone().or(door.map(str::to_owned))
    }

    /// Why the origin could not begin or its door could not open: it shows nothing.
    pub fn begin_failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Why the last partition start was refused, until one succeeds.
    pub fn refusal(&self) -> Option<String> {
        Some(self.door.as_ref()?.refusal()?.message())
    }

    /// Ask the host to pump.
    pub(crate) fn wake(&self) {
        self.inbox.wake();
    }

    /// The credential store this origin's door reads, once it is prepared.
    pub fn store(&self) -> Option<&SharedStore<Trying<B>>> {
        self.store.as_deref()
    }
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountOrigin<B, D> {
    /// The engine shown now, counted from 1; 0 while none is.
    pub fn mount(&self) -> u64 {
        self.shown.id
    }

    /// The shown engine, whichever mount it is.
    pub fn engine(&mut self) -> Option<&mut AccountEngine> {
        self.door.as_mut()?.engine()
    }
}

/// The origin of an app with several windows. When [`Self::pump`] says that the host mounts
/// again, the host asks for [`Self::mount_in`] each window. When the login changed it is 0 in
/// every window, and [`Self::leaving`] says so: the host takes every window's view out in the
/// same turn, with all that the view presents, and then calls [`Self::views_gone`].
impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static> AccountOrigin<B, D, Many> {
    /// Open window `id` at `url`. An id never names a second window.
    pub fn open_window(&mut self, id: u64, url: &str) {
        self.shown.open(id, url);
        if let Some(door) = &mut self.door {
            door.open_window(id, url);
        }
        self.wake();
    }

    /// Window `id` closed: its own requests and its own sign-in end, and its edits are still
    /// saved.
    pub fn close_window(&mut self, id: u64) {
        self.shown.close(id);
        #[cfg(feature = "account-modules")]
        self.providers.close(id);
        #[cfg(feature = "app-sources")]
        if let Some(app) = &mut self.app {
            app.close(id);
        }
        if let Some(door) = &mut self.door {
            door.close_window(id);
        }
        #[cfg(test)]
        if self.shown.seed == tests::Seed::KeepsRequests {
            return;
        }
        self.cancel(|_, flight| (flight.asked.as_ref()).is_some_and(|(window, _)| *window == id));
        self.cancel_ended_exchange();
        self.wake();
    }

    /// The engine that window `id` shows now, counted from 1 for the whole app; 0 while it
    /// shows none.
    pub fn mount_in(&self, id: u64) -> u64 {
        self.shown.mount(id)
    }

    /// Whether the login changed and its answers wait for [`Self::views_gone`].
    pub fn leaving(&self) -> bool {
        self.door.as_ref().is_some_and(|door| door.leaving())
    }

    /// No window has a view of the login that ended any more.
    pub fn views_gone(&mut self) {
        if let Some(door) = &mut self.door {
            door.views_gone();
        }
        self.wake();
    }

    /// The window that asked for the sign-in now open, whose sheet opens over it; 0 without one.
    pub fn signing_in(&self) -> u64 {
        let door = self.door.as_ref();
        door.and_then(|door| door.signing_in()).unwrap_or(0)
    }

    /// The app quits: close every window and wait, for `within` at most, until the admitted
    /// edits are saved and the partition has closed.
    pub fn finish(&mut self, within: std::time::Duration) {
        for id in self.shown.ids() {
            self.close_window(id);
        }
        let end = Instant::now() + within;
        while matches!(self.phase(), Some(Phase::Inside | Phase::Closing)) && Instant::now() < end {
            if self.leaving() {
                self.views_gone();
            }
            self.pump();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl<B: LeasedBackend + 'static, D: StoreDirectory + 'static, W: Shows> Drop
    for AccountOrigin<B, D, W>
{
    /// Every request in flight stops with the origin.
    fn drop(&mut self) {
        self.cancel(|_, _| true);
    }
}

/// How long the host waits before it pumps with no wake: until the door's deadline, or for a
/// wake when it has none. Whatever is in flight, a sheet, a request or a commit, wakes the
/// host when it answers, so nothing in flight asks for a pump of its own.
pub fn wait_ns(settled: bool, deadline: Option<Instant>, now: Instant) -> u64 {
    match (settled, deadline) {
        (false, Some(at)) => at.saturating_duration_since(now).as_nanos() as u64,
        (false, None) | (true, _) => u64::MAX,
    }
}

/// Run `work` on a thread of its own: a token request may wait for its answer.
fn off_main(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name("exact-account-token".into())
        .spawn(work)
        .expect("a token thread starts");
}

#[cfg(test)]
#[path = "windows_tests.rs"]
pub(crate) mod tests;

#[cfg(any(feature = "account-streams", feature = "account-sockets"))]
pub(crate) fn grant_url(address: &str) -> Result<url::Url, exact_auth_door::Unopened> {
    use exact_auth_door::Unopened;
    let mut target =
        url::Url::parse(address).map_err(|_| Unopened::Refused("Invalid stream address".into()))?;
    let scheme = match target.scheme() {
        "ws" | "http" => "http",
        "wss" | "https" => "https",
        _ => return Err(Unopened::Refused("Invalid stream scheme".into())),
    };
    target
        .set_scheme(scheme)
        .map_err(|_| Unopened::Refused("Invalid stream scheme".into()))?;

    Ok(target)
}

#[cfg(all(test, feature = "account-streams"))]
#[test]
fn sockets_use_the_corresponding_http_grant() {
    for (socket, fetch) in [
        ("ws://127.0.0.1:8080/a", "http://127.0.0.1:8080/a"),
        ("wss://feed.example:8443/b", "https://feed.example:8443/b"),
    ] {
        assert_eq!(grant_url(socket).unwrap().as_str(), fetch);
    }
    assert!(grant_url("file:///feed").is_err());
}

// The door finishes a streaming request at its headers. The reader takes over
// cancellation until EOF, including when the login worker drops during a read.
#[cfg(feature = "account-actor")]
struct BodyTask(std::sync::Weak<dyn Carrier>, u64);

#[cfg(feature = "account-actor")]
impl Drop for BodyTask {
    fn drop(&mut self) {
        if let Some(carrier) = self.0.upgrade() {
            carrier.cancel(self.1);
        }
    }
}
