//! The app's compiled code (LLP 1279). A call whose source a library offers goes to that library's
//! thread. The other calls stay with the worker.
use super::{Answers, Batch, Ticket, Wake};
use crate::Interim;
use exact_engine_api::Engine;
pub use exact_library_session::AppLibraries;
#[cfg(not(exact_app_http))]
use exact_library_session::NoNetwork;
use exact_library_session::{abi, Libraries as SessionLibraries};
use std::sync::Arc;

#[cfg(exact_app_http)]
use crate::library_factory::AppleHttpInstall;

pub(super) struct Libraries {
    inner: SessionLibraries<Ticket>,
    epoch: u64,
    account: Option<String>,
    /// The session's own, because the thread of the other calls can end earlier.
    _wake: Arc<Wake>,
    #[cfg(exact_app_http)]
    http: Arc<std::sync::OnceLock<AppleHttpInstall>>,
    #[cfg(exact_app_sockets)]
    sockets: Arc<std::sync::OnceLock<crate::library_sockets::ExactLibrarySocketsHooks>>,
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
    services: Arc<std::sync::OnceLock<crate::library_services::AppleServiceConfig>>,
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
    packages_mailbox: crate::library_services::CompiledPackageMailbox,
}

impl Libraries {
    pub fn new(wake: &Arc<Wake>) -> Self {
        let weak = Arc::downgrade(wake);
        Self {
            inner: SessionLibraries::new(move || {
                if let Some(wake) = weak.upgrade() {
                    wake.post(false);
                }
            }),
            epoch: 0,
            account: None,
            _wake: wake.clone(),
            #[cfg(exact_app_http)]
            http: Arc::default(),
            #[cfg(exact_app_sockets)]
            sockets: Arc::default(),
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
        }
    }

    /// An empty sibling sharing this instance's wake target, HTTP/WebSocket pool hooks, and
    /// service configuration, used to stage installation and roll back automatically on failure.
    pub fn sibling(&self) -> Self {
        Self {
            inner: SessionLibraries::new({
                let weak = Arc::downgrade(&self._wake);
                move || {
                    if let Some(wake) = weak.upgrade() {
                        wake.post(false);
                    }
                }
            }),
            epoch: self.epoch,
            account: self.account.clone(),
            _wake: self._wake.clone(),
            #[cfg(exact_app_http)]
            http: self.http.clone(),
            #[cfg(exact_app_sockets)]
            sockets: self.sockets.clone(),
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
            services: self.services.clone(),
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
            life_targets: self.life_targets.clone(),
            #[cfg(any(test, exact_app_packages))]
            packages_mailbox: self.packages_mailbox.clone(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    #[cfg(exact_app_direct)]
    pub fn libraries(&self) -> Vec<exact_library_session::Library> {
        self.inner.libraries()
    }

    pub fn set_plan(&mut self, plan: &exact_plan::Plan) {
        self.inner.set_plan(plan);
    }

    pub fn has_plan(&self) -> bool {
        self.inner.has_plan()
    }

    /// # Safety
    /// `app` is what the build linked for this app.
    pub unsafe fn install(&mut self, app: &AppLibraries) -> Result<(), String> {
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
            #[cfg(exact_app_http)]
            let http = self.http.clone();
            #[cfg(exact_app_sockets)]
            let sockets_cell = self.sockets.clone();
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
            let mut config = self.services.get().cloned().unwrap_or_default();
            #[cfg(any(test, exact_app_packages))]
            if config.packages.is_none() {
                let weak_wake = Arc::downgrade(&self._wake);
                let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    if let Some(wake) = weak_wake.upgrade() {
                        wake.post(false);
                    }
                });
                config.packages = Some((self.packages_mailbox.clone(), wake));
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
            self.inner.install(app, &abi::Platform::NONE, |grants| {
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
                    crate::library_services::PreparedAppleServices::new(grants, &config)?;
                crate::library_factory::build_apple_library_bundle(
                    grants,
                    crate::library_factory::AppleBundleInputs {
                        #[cfg(exact_app_http)]
                        http: Some(crate::library_factory::AppleHttpSource::Cell(http.clone())),
                        #[cfg(exact_app_sockets)]
                        sockets: Some(crate::library_factory::AppleSocketsSource::Cell(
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
                *self.life_targets.lock().unwrap_or_else(|e| e.into_inner()) = new_targets;
            }
            Ok(())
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
            #[cfg(exact_app_http)]
            {
                let http = self.http.clone();
                self.inner.install(app, &abi::Platform::NONE, |grants| {
                    crate::library_factory::build_apple_http(
                        grants,
                        Some(crate::library_factory::AppleHttpSource::Cell(http.clone())),
                    )
                })
            }
            #[cfg(not(exact_app_http))]
            {
                self.inner
                    .install(app, &abi::Platform::NONE, |_| Ok((NoNetwork, ())))
            }
        }
    }

    #[cfg(exact_app_http)]
    pub fn send_with(
        &self,
        hooks: crate::library_http::Hooks,
        data_dir: Option<String>,
        _caches_dir: Option<String>,
    ) {
        let _ = self.http.set(AppleHttpInstall {
            hooks,
            data_dir: data_dir.map(std::path::PathBuf::from),
        });
    }

    #[cfg(exact_app_sockets)]
    pub fn sockets_with(&self, hooks: crate::library_sockets::ExactLibrarySocketsHooks) {
        let _ = self.sockets.set(hooks);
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
    pub fn install_services(
        &self,
        config: crate::library_services::AppleServiceConfig,
    ) -> crate::library_services::bridge::LifePusher {
        let _ = self.services.set(config);
        crate::library_services::bridge::LifePusher::new(self.life_targets.clone())
    }

    /// Clears shared lifecycle delivery targets when the owning session closes.
    pub fn clear_life_targets(&self) {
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

    #[cfg(any(test, exact_app_packages))]
    pub fn take_package_requests(&self) -> Vec<crate::library_services::CompiledPackageRequest> {
        std::mem::take(
            &mut *self
                .packages_mailbox
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    #[cfg(any(test, exact_app_streams))]
    pub fn drain_streams(
        &mut self,
        flush_latest: bool,
        visit: impl FnMut(exact_library_session::StreamNotice<'_, Ticket>),
    ) {
        self.inner.drain_streams(flush_latest, visit);
    }

    #[cfg(any(test, exact_app_streams))]
    pub fn has_pending_latest_streams(&self) -> bool {
        self.inner.has_pending_latest_streams()
    }

    #[cfg(any(test, exact_app_refresh))]
    pub fn take_refreshes(&mut self) -> Vec<String> {
        self.inner.take_refreshes()
    }

    /// Asks the libraries for the calls that are theirs, and leaves the others in `calls`.
    pub fn take(&mut self, calls: &mut Batch) {
        self.inner.take(calls, |cap| Interim::info(cap).ticket);
    }

    pub fn answers(&mut self) -> Answers {
        self.inner.answers()
    }

    pub fn retain(&mut self, live: impl Fn(&Ticket) -> bool) {
        self.inner.retain(live);
    }

    pub fn init_account(&mut self, epoch: u64, account: Option<&str>) {
        self.epoch = epoch;
        self.account = account.map(str::to_owned);
    }

    pub fn sync_account(&mut self, epoch: u64, account: Option<&str>, fenced: bool) {
        let changed = fenced || epoch != self.epoch || self.account.as_deref() != account;
        self.epoch = epoch;
        self.account = account.map(str::to_owned);
        if changed {
            self.inner.reset("the account changed");
        }
    }

    pub fn idle(&self) -> bool {
        self.inner.idle()
    }
}

impl super::Worker {
    pub(super) fn sync_library(&mut self, engine: &Interim, fenced: bool) {
        if !self.libraries.has_plan() {
            self.libraries.set_plan(engine.plan());
            self.libraries
                .init_account(engine.navigation_epoch(), engine.account_seal());
        } else {
            self.libraries
                .sync_account(engine.navigation_epoch(), engine.account_seal(), fenced);
        }
        self.libraries.retain(|cap| engine.accepts_reply(cap));
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
