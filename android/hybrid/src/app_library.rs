//! Compiled app code loaded by an Android session (LLP 1279).
//! Uses the shared [`exact_library_session::Libraries`] carrier and routes requests through
//! Android's per-opening pooled HTTP client ([`crate::library_http`]) when the app holds a
//! `net.fetch` grant.

use crate::Session;
use exact_core_engine::Capability;
use exact_engine_api::{Call, Engine};
#[cfg(not(any(exact_local_calls, exact_rust_sources)))]
use exact_engine_api::{CallFailure, CallFailureKind, Reply};
#[cfg(all(exact_app_http, not(exact_no_library_http)))]
use exact_library_session::network::MakeClient;
#[cfg(exact_app_sockets)]
use exact_library_session::sockets::MakeSocketClient;
pub use exact_library_session::{abi, AppLibraries, Libraries};
use std::sync::Arc;
#[cfg(any(all(exact_app_http, not(exact_no_library_http)), exact_app_sockets))]
use std::sync::OnceLock;

#[cfg(all(exact_app_http, not(exact_no_library_http)))]
use crate::library_factory::AndroidHttpInstall;
#[cfg(all(exact_app_http, not(exact_no_library_http)))]
pub use crate::library_factory::MakeTransfers;

enum State {
    /// Initial calls released while the window opened, before `install_app_libraries` ran.
    Pending(Vec<(Call<Capability>, u64)>),
    Ready(Libraries<Capability>),
}

/// Per-session state of compiled app libraries.
/// `wake` is declared before `state` so closing a session drops the strong wake handle before
/// the libraries close and answers arriving during teardown cannot wake a dead owner.
pub(crate) struct AppLibraryState {
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(all(exact_app_http, not(exact_no_library_http)))]
    http: Arc<OnceLock<AndroidHttpInstall>>,
    #[cfg(exact_app_sockets)]
    sockets: Arc<OnceLock<Arc<MakeSocketClient>>>,
    #[cfg(any(
        exact_app_timers,
        exact_app_life,
        exact_app_library_secrets,
        exact_app_files,
        exact_app_background,
        exact_app_packages,
        exact_app_platform,
        exact_app_streams,
        exact_app_refresh
    ))]
    services: Arc<std::sync::OnceLock<crate::library_services::AndroidServiceConfig>>,
    #[cfg(any(
        exact_app_timers,
        exact_app_life,
        exact_app_library_secrets,
        exact_app_files,
        exact_app_background,
        exact_app_packages,
        exact_app_platform,
        exact_app_streams,
        exact_app_refresh
    ))]
    life_targets: Arc<std::sync::Mutex<Vec<exact_library_session::Replies>>>,
    #[cfg(any(test, exact_app_packages))]
    pub(crate) packages_mailbox: crate::library_services::CompiledPackageMailbox,
    #[cfg(any(test, exact_app_packages))]
    packages_dirty: Arc<std::sync::atomic::AtomicBool>,
    epoch: u64,
    account: Option<String>,
    state: State,
}

impl Default for AppLibraryState {
    fn default() -> Self {
        Self {
            wake: None,
            #[cfg(all(exact_app_http, not(exact_no_library_http)))]
            http: Arc::new(OnceLock::new()),
            #[cfg(exact_app_sockets)]
            sockets: Arc::new(OnceLock::new()),
            #[cfg(any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            ))]
            services: Arc::default(),
            #[cfg(any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            ))]
            life_targets: Arc::default(),
            #[cfg(any(test, exact_app_packages))]
            packages_mailbox: Arc::default(),
            #[cfg(any(test, exact_app_packages))]
            packages_dirty: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            epoch: 0,
            account: None,
            state: State::Pending(Vec::new()),
        }
    }
}

impl Drop for AppLibraryState {
    fn drop(&mut self) {
        #[cfg(any(
            exact_app_timers,
            exact_app_life,
            exact_app_library_secrets,
            exact_app_files,
            exact_app_background,
            exact_app_packages,
            exact_app_platform,
            exact_app_streams,
            exact_app_refresh
        ))]
        self.life_targets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

impl AppLibraryState {
    #[cfg(all(exact_app_http, not(exact_no_library_http)))]
    pub(crate) fn set_http(&self, install: AndroidHttpInstall) {
        let _ = self.http.set(install);
    }

    #[cfg(exact_app_sockets)]
    pub(crate) fn set_sockets(&self, make_ws: Arc<MakeSocketClient>) {
        let _ = self.sockets.set(make_ws);
    }

    #[cfg(all(
        exact_app_http,
        exact_app_direct,
        feature = "ibex-carrier",
        exact_local_calls
    ))]
    pub(crate) fn direct_libraries(&self) -> Vec<exact_library_session::Library> {
        match &self.state {
            State::Ready(libraries) => libraries.libraries(),
            State::Pending(_) => Vec::new(),
        }
    }
}

#[cfg(not(any(exact_local_calls, exact_rust_sources)))]
fn unavailable_reply() -> Reply {
    Reply::Called(Err(CallFailure::new(
        CallFailureKind::Unavailable,
        "app code is not installed",
    )))
}

impl Session {
    /// Installs the per-opening pooled HTTP client factory for compiled app libraries.
    #[cfg(all(exact_app_http, not(exact_no_library_http)))]
    pub fn install_library_http(&mut self, make_client: Arc<MakeClient>) {
        self.app_libraries.set_http(AndroidHttpInstall {
            make_client,
            data_dir: None,
            make_transfers: None,
        });
    }

    /// Installs the per-opening pooled HTTP client factory together with file root and
    /// background transfer backend factory.
    #[cfg(all(exact_app_http, not(exact_no_library_http)))]
    pub fn install_library_http_with_options(
        &mut self,
        make_client: Arc<MakeClient>,
        data_dir: Option<std::path::PathBuf>,
        make_transfers: Arc<MakeTransfers>,
    ) {
        self.app_libraries.set_http(AndroidHttpInstall {
            make_client,
            data_dir,
            make_transfers: Some(make_transfers),
        });
    }

    /// Installs the per-opening NIO WebSocket pool factory for compiled app libraries.
    #[cfg(exact_app_sockets)]
    pub fn install_library_sockets(&mut self, make_ws: Arc<MakeSocketClient>) {
        self.app_libraries.set_sockets(make_ws);
    }

    /// Installs per-session Android Step 5a/5c services and returns a thread-safe lifecycle pusher.
    #[cfg(any(
        exact_app_timers,
        exact_app_life,
        exact_app_library_secrets,
        exact_app_files,
        exact_app_background,
        exact_app_packages,
        exact_app_platform,
        exact_app_streams,
        exact_app_refresh
    ))]
    pub fn install_library_services(
        &mut self,
        config: crate::library_services::AndroidServiceConfig,
    ) -> crate::library_services::LifePusher {
        let _ = self.app_libraries.services.set(config);
        crate::library_services::LifePusher::new(self.app_libraries.life_targets.clone())
    }

    #[cfg(any(test, exact_app_packages))]
    pub(crate) fn take_compiled_package_requests(
        &self,
    ) -> Vec<crate::library_services::CompiledPackageRequest> {
        self.app_libraries
            .packages_dirty
            .store(false, std::sync::atomic::Ordering::Release);
        std::mem::take(
            &mut *self
                .app_libraries
                .packages_mailbox
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// Opens the compiled libraries of `app` with `platform`, waking the owner through `wake`
    /// whenever an answer arrives, and dispatches any calls queued during window open.
    ///
    /// # Safety
    /// `app` is what the build linked or packed for this app, and `platform` remains valid until
    /// the process ends.
    pub unsafe fn install_app_libraries(
        &mut self,
        app: &AppLibraries,
        platform: &abi::Platform,
        wake: Arc<dyn Fn() + Send + Sync>,
        now_ms: u64,
    ) -> Result<(), String> {
        let weak = Arc::downgrade(&wake);
        let mut libraries = Libraries::new(move || {
            if let Some(wake) = weak.upgrade() {
                wake();
            }
        });
        #[cfg(any(
            exact_app_timers,
            exact_app_life,
            exact_app_library_secrets,
            exact_app_files,
            exact_app_background,
            exact_app_packages,
            exact_app_platform,
            exact_app_streams,
            exact_app_refresh,
            exact_app_sockets
        ))]
        {
            #[cfg(all(exact_app_http, not(exact_no_library_http)))]
            let http = self.app_libraries.http.clone();
            #[cfg(exact_app_sockets)]
            let sockets_cell = self.app_libraries.sockets.clone();
            #[cfg(any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            ))]
            #[cfg_attr(not(any(test, exact_app_packages)), allow(unused_mut))]
            let mut config = self
                .app_libraries
                .services
                .get()
                .cloned()
                .unwrap_or_default();
            #[cfg(any(test, exact_app_packages))]
            if config.packages.is_none() {
                let weak_wake = Arc::downgrade(&wake);
                let dirty = self.app_libraries.packages_dirty.clone();
                let pkg_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    dirty.store(true, std::sync::atomic::Ordering::Release);
                    if let Some(wake) = weak_wake.upgrade() {
                        wake();
                    }
                });
                config.packages = Some((self.app_libraries.packages_mailbox.clone(), pkg_wake));
            }
            #[cfg(any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            ))]
            let staged_targets: Arc<
                std::sync::Mutex<Vec<exact_library_session::Replies>>,
            > = Arc::default();
            libraries.install(app, platform, |grants| {
                #[cfg(any(
                    exact_app_timers,
                    exact_app_life,
                    exact_app_library_secrets,
                    exact_app_files,
                    exact_app_background,
                    exact_app_packages,
                    exact_app_platform,
                    exact_app_streams,
                    exact_app_refresh
                ))]
                let prepared =
                    crate::library_services::PreparedAndroidServices::new(grants, &config)?;
                crate::library_factory::build_android_library_bundle(
                    grants,
                    crate::library_factory::AndroidBundleInputs {
                        #[cfg(all(exact_app_http, not(exact_no_library_http)))]
                        http: Some(crate::library_factory::AndroidHttpSource::Cell(
                            http.clone(),
                        )),
                        #[cfg(exact_app_sockets)]
                        sockets: Some(crate::library_factory::AndroidSocketsSource::Cell(
                            sockets_cell.clone(),
                        )),
                        #[cfg(any(
                            exact_app_timers,
                            exact_app_life,
                            exact_app_library_secrets,
                            exact_app_files,
                            exact_app_background,
                            exact_app_packages,
                            exact_app_platform,
                            exact_app_streams,
                            exact_app_refresh
                        ))]
                        prepared,
                        #[cfg(any(
                            exact_app_timers,
                            exact_app_life,
                            exact_app_library_secrets,
                            exact_app_files,
                            exact_app_background,
                            exact_app_packages,
                            exact_app_platform,
                            exact_app_streams,
                            exact_app_refresh
                        ))]
                        life_targets: Some(staged_targets.clone()),
                    },
                )
            })?;
            #[cfg(any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            ))]
            {
                let new_targets =
                    std::mem::take(&mut *staged_targets.lock().unwrap_or_else(|e| e.into_inner()));
                *self
                    .app_libraries
                    .life_targets
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = new_targets;
            }
        }
        #[cfg(not(any(
            exact_app_timers,
            exact_app_life,
            exact_app_library_secrets,
            exact_app_files,
            exact_app_background,
            exact_app_packages,
            exact_app_platform,
            exact_app_streams,
            exact_app_refresh,
            exact_app_sockets
        )))]
        {
            #[cfg(all(exact_app_http, not(exact_no_library_http)))]
            {
                let http = self.app_libraries.http.clone();
                libraries.install(app, platform, |grants| {
                    crate::library_factory::build_android_http(
                        grants,
                        Some(crate::library_factory::AndroidHttpSource::Cell(
                            http.clone(),
                        )),
                    )
                })?;
            }
            #[cfg(any(not(exact_app_http), exact_no_library_http))]
            libraries.install(app, platform, |_| {
                Ok((exact_library_session::NoNetwork, ()))
            })?;
        }
        libraries.set_plan(self.engine.plan());
        #[cfg(all(exact_app_direct, feature = "ibex-carrier"))]
        if let Some(ibex) = self.ibex.take() {
            self.ibex = Some(ibex.with_direct_libraries(libraries.libraries())?);
        }

        let queued = match std::mem::replace(&mut self.app_libraries.state, State::Ready(libraries))
        {
            State::Pending(queued) => queued,
            State::Ready(_) => Vec::new(),
        };
        self.app_libraries.epoch = self.engine.navigation_epoch();
        self.app_libraries.account = self.engine.account_seal().map(str::to_owned);
        self.app_libraries.wake = Some(wake);
        self.dispatch_parked_app_calls(queued, now_ms);
        Ok(())
    }

    /// Closes open compiled libraries (stopping their requests and failing waiting calls) when
    /// an auth fence, navigation reset, or account change occurs.
    pub(crate) fn sync_app_libraries_account(&mut self, fenced: bool) {
        let epoch = self.engine.navigation_epoch();
        let account = self.engine.account_seal();
        let changed = fenced
            || epoch != self.app_libraries.epoch
            || self.app_libraries.account.as_deref() != account;
        self.app_libraries.epoch = epoch;
        self.app_libraries.account = account.map(str::to_owned);
        if changed {
            if let State::Ready(libraries) = &mut self.app_libraries.state {
                libraries.reset("the account changed");
            }
        }
    }

    /// Marks the session as having no compiled app libraries and delivers any parked calls to
    /// remaining carriers.
    pub fn install_no_app_libraries(&mut self, now_ms: u64) {
        let libraries = Libraries::new(|| {});
        let queued = match std::mem::replace(&mut self.app_libraries.state, State::Ready(libraries))
        {
            State::Pending(queued) => queued,
            State::Ready(_) => Vec::new(),
        };
        self.app_libraries.wake = None;
        self.dispatch_parked_app_calls(queued, now_ms);
    }

    /// Delivers ready answers, non-latest streams, refreshes, and package wakes from compiled app
    /// libraries. `latest-value` stream samples stay buffered until [`Self::wake_app_libraries_frame`].
    pub fn wake_app_libraries(&mut self, now_ms: u64) -> bool {
        let fenced = self.sync_auth_fence_at(now_ms);
        let answered = self.drain_app_libraries(false);
        if answered {
            self.pump_loader(now_ms);
        }
        #[cfg(any(test, exact_app_packages))]
        let pkg_dirty = self
            .app_libraries
            .packages_dirty
            .load(std::sync::atomic::Ordering::Acquire);
        #[cfg(not(any(test, exact_app_packages)))]
        let pkg_dirty = false;
        fenced || answered || pkg_dirty
    }

    /// Flushes coalesced `latest-value` stream samples on a display frame (Choreographer tick or
    /// hidden fallback) (LLP 1279 step 5c).
    pub fn wake_app_libraries_frame(&mut self, now_ms: u64) -> bool {
        let fenced = self.sync_auth_fence_at(now_ms);
        let answered = self.drain_app_libraries(true);
        if answered {
            self.pump_loader(now_ms);
        }
        fenced || answered
    }

    /// Whether any `latest-value` stream has an undelivered sample waiting for the next frame.
    pub fn has_pending_latest_streams(&self) -> bool {
        match &self.app_libraries.state {
            State::Pending(_) => false,
            State::Ready(libraries) => libraries.has_pending_latest_streams(),
        }
    }

    pub fn app_libraries_idle(&self) -> bool {
        match &self.app_libraries.state {
            State::Pending(queued) => queued.is_empty(),
            State::Ready(libraries) => libraries.idle(),
        }
    }

    /// Broadcasts an Android Activity/process lifecycle transition (`onStart`, `onStop`,
    /// `onTrimMemory`) to installed compiled libraries.
    pub fn push_app_libraries_life(&self, event: exact_library_session::LifeEvent) {
        if let State::Ready(libraries) = &self.app_libraries.state {
            libraries.push_life(event);
        }
    }

    pub(crate) fn drain_app_libraries(&mut self, flush_latest: bool) -> bool {
        self.sync_app_libraries_account(false);
        let mut progressed = false;
        #[cfg(any(test, exact_app_streams))]
        enum StreamOp {
            Opened(Capability, bool),
            Sample(Capability, u64, exact_library_session::StreamSampleData),
            Ended(Capability),
            Failed(Capability, exact_engine_api::CallFailure),
        }
        #[cfg(any(test, exact_app_streams))]
        let stream_ops = {
            let mut ops = Vec::new();
            if let State::Ready(libraries) = &mut self.app_libraries.state {
                let engine = &self.engine;
                libraries.retain(|cap| engine.check_reply_admitted(cap).is_ok());
                libraries.drain_streams(flush_latest, |notice| {
                    ops.push(match notice {
                        exact_library_session::StreamNotice::Opened { cap, lossless } => {
                            StreamOp::Opened(cap.clone(), lossless)
                        }
                        exact_library_session::StreamNotice::Sample {
                            cap,
                            sequence,
                            sample,
                        } => StreamOp::Sample(cap.clone(), sequence, sample),
                        exact_library_session::StreamNotice::Ended { cap } => StreamOp::Ended(cap),
                        exact_library_session::StreamNotice::Failed { cap, failure } => {
                            StreamOp::Failed(cap, failure)
                        }
                    });
                });
            }
            ops
        };
        #[cfg(any(test, exact_app_streams))]
        for op in stream_ops {
            let fenced = self.engine.sync_auth_fence();
            self.sync_app_libraries_account(fenced);
            if fenced {
                progressed = true;
                break;
            }
            use exact_library_session::StreamSampleData;
            match op {
                StreamOp::Opened(cap, lossless) => {
                    if self.engine.open_stream_read(&cap, lossless)
                        == exact_engine_api::Verdict::AppRefused
                    {
                        let rejected = cap.info().ticket;
                        if let State::Ready(libraries) = &mut self.app_libraries.state {
                            libraries.retain(|live| live.info().ticket != rejected);
                        }
                        let _ = self.engine.deliver(
                            &cap,
                            exact_engine_api::Reply::Called(Err(exact_engine_api::CallFailure::new(
                                exact_engine_api::CallFailureKind::Unavailable,
                                "compiled source opened a stream, which this caller cannot receive",
                            ))),
                        );
                        progressed = true;
                    }
                }
                StreamOp::Sample(cap, seq, sample) => {
                    match sample {
                        StreamSampleData::Bytes(b) => {
                            let _ = self.engine.publish_stream_value_bytes(&cap, seq, &b);
                        }
                        StreamSampleData::Table(t) => {
                            let _ = self.engine.publish_stream_table(&cap, seq, &t);
                        }
                        StreamSampleData::RawBytes(b) => {
                            let _ = self.engine.publish_stream_bytes(&cap, seq, &b);
                        }
                    }
                    progressed = true;
                }
                StreamOp::Ended(cap) => {
                    let _ = self.engine.finish_actor_read(&cap);
                    progressed = true;
                }
                StreamOp::Failed(cap, failure) => {
                    let _ = self
                        .engine
                        .deliver(&cap, exact_engine_api::Reply::Called(Err(failure)));
                    progressed = true;
                }
            }
        }
        #[cfg(any(test, exact_app_refresh))]
        {
            let refreshes = if let State::Ready(libraries) = &mut self.app_libraries.state {
                libraries.take_refreshes()
            } else {
                Vec::new()
            };
            if !refreshes.is_empty() {
                let refs: Vec<&str> = refreshes.iter().map(String::as_str).collect();
                if self.engine.refresh_terminal_sources(&refs).unwrap_or(false) {
                    progressed = true;
                }
            }
        }
        let answers = {
            let State::Ready(libraries) = &mut self.app_libraries.state else {
                return progressed;
            };
            let engine = &self.engine;
            libraries.retain(|cap| engine.check_reply_admitted(cap).is_ok());
            libraries.answers()
        };
        if answers.is_empty() {
            return progressed;
        }
        for (cap, reply) in answers {
            let fenced = self.engine.sync_auth_fence();
            self.sync_app_libraries_account(fenced);
            if !fenced {
                let _ = self.engine.deliver(&cap, reply);
            }
        }
        true
    }

    /// Hands `call` to a compiled library if it belongs to one, or parks it until libraries install.
    /// Returns `Some(call)` when libraries are ready and none owns `call.source`.
    pub(crate) fn route_app_library(
        &mut self,
        call: Call<Capability>,
        activation: u64,
    ) -> Option<Call<Capability>> {
        match &mut self.app_libraries.state {
            State::Pending(queued) => {
                queued.push((call, activation));
                None
            }
            State::Ready(libraries) => {
                let mut one = vec![call];
                libraries.take(&mut one, |cap| cap.info().ticket);
                one.pop()
            }
        }
    }

    fn dispatch_parked_app_calls(&mut self, queued: Vec<(Call<Capability>, u64)>, now_ms: u64) {
        if queued.is_empty() {
            return;
        }
        let mut progressed = false;
        for (call, activation) in queued {
            if self.engine.sync_auth_fence() {
                progressed = true;
                break;
            }
            if self.engine.check_reply_admitted(&call.capability).is_err() {
                continue;
            }
            let Some(call) = self.route_app_library(call, activation) else {
                continue;
            };
            #[cfg(exact_rust_sources)]
            {
                self.source_calls.pending.push(call);
                progressed = true;
                continue;
            }
            #[cfg(all(exact_local_calls, not(exact_rust_sources)))]
            {
                if self.answer_by_script(call, activation) {
                    progressed = true;
                }
            }
            #[cfg(not(any(exact_local_calls, exact_rust_sources)))]
            {
                let reply = self.answer_non_library_call(&call);
                if !self.engine.sync_auth_fence() {
                    let _ = self.engine.deliver(&call.capability, reply);
                }
                progressed = true;
            }
        }
        if progressed {
            self.pump_loader(now_ms);
            #[cfg(exact_rust_sources)]
            if !self.source_calls.pending.is_empty() {
                self.dispatch_sources(now_ms);
            }
        }
    }

    #[cfg(not(any(exact_local_calls, exact_rust_sources)))]
    fn answer_non_library_call(&mut self, call: &Call<Capability>) -> Reply {
        #[cfg(feature = "ibex-carrier")]
        if let Some(carrier) = self.ibex.as_mut() {
            return carrier.answer(call, call.capability.info().kind());
        }
        let _ = call;
        unavailable_reply()
    }

    #[cfg(not(exact_local_calls))]
    pub(crate) fn pump_with_app_libraries(&mut self, now_ms: u64) {
        for _ in 0..16 {
            let fenced = self.engine.sync_auth_fence();
            self.sync_app_libraries_account(fenced);
            let mut progressed = self.drain_app_libraries(false);
            let _ = self.loader.pump(
                crate::core_engine::core(&mut self.engine),
                &mut self.transport,
                now_ms,
            );
            let calls = self.engine.released_calls();
            for call in calls {
                if self.engine.sync_auth_fence() {
                    self.sync_app_libraries_account(true);
                    progressed = true;
                    break;
                }
                if self.engine.check_reply_admitted(&call.capability).is_err() {
                    continue;
                }
                let Some(call) = self.route_app_library(call, 0) else {
                    continue;
                };
                #[cfg(exact_rust_sources)]
                {
                    self.source_calls.pending.push(call);
                    continue;
                }
                #[cfg(not(exact_rust_sources))]
                {
                    let reply = self.answer_non_library_call(&call);
                    if !self.engine.sync_auth_fence() {
                        let _ = self.engine.deliver(&call.capability, reply);
                    } else {
                        self.sync_app_libraries_account(true);
                    }
                    progressed = true;
                }
            }
            #[cfg(exact_rust_sources)]
            if !self.source_calls.pending.is_empty() && self.dispatch_sources(now_ms) {
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
    }
}
