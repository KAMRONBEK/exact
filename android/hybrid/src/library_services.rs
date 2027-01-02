//! Android native host services for compiled app code (LLP 1279 step 5, P9, P12).
//!
//! Composes per-session `timerfd` timers, Activity lifecycle (`onStart`/`onStop`/`onTrimMemory`,
//! with honest refusal for `begin_background_task` pointing to JobScheduler/foreground service),
//! Android Keystore secrets (arbitrary-size AES-GCM sealed files + `BiometricPrompt` custom words
//! + StrongBox/TEE P-256 keys), app folders + `AssetManager` + SAF detached file descriptors +
//! `inotify` watcher, and JobScheduler headless background execution.

use exact_library_session::{
    abi,
    background::{run_background_task, BackgroundCancel},
    services::{BackgroundBackend, LifeBackend, PlatformMainBackend, ServiceBundle},
    Answer, BgReply, BgRequest, Library, LifeEvent, MainClosure, Replies, ServiceError,
    ServiceReply, Services, Token,
};
use exact_plan::Value;
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

/// Thread-safe handle returned to Kotlin (`LibraryServicesHost`) for delivering OS lifecycle
/// events (`onStart`, `onStop`, `onTrimMemory`) without aliasing `&mut Session`.
pub struct LifePusher {
    targets: Arc<Mutex<Vec<Replies>>>,
}

impl LifePusher {
    pub fn new(targets: Arc<Mutex<Vec<Replies>>>) -> Self {
        Self { targets }
    }

    pub fn push(&self, event: LifeEvent) {
        let list = self.targets.lock().unwrap_or_else(|e| e.into_inner());
        for replies in list.iter() {
            replies.push_life(None, event);
        }
    }
}

/// Exact table refusal sentence for `life::begin_background_task` on Android 12+.
pub const ANDROID_BEGIN_BG_TASK_REFUSAL: &str = "Android 12+ has no silent equivalent to UIApplication.beginBackgroundTask; schedule a JobScheduler task through exact_app::background or use a foreground service for user-visible work.";

/// Android lifecycle backend: lifecycle transitions arrive through `Libraries::push_life`;
/// `begin_background_task` is explicitly refused with JobScheduler / foreground-service guidance.
pub struct AndroidLifeBackend;

impl LifeBackend for AndroidLifeBackend {
    fn begin_task(&mut self, token: Token, _: String, replies: &Replies) {
        replies.give_service(
            token,
            ServiceReply::LifeTask(Err(ServiceError::unsupported(
                ANDROID_BEGIN_BG_TASK_REFUSAL,
            ))),
        );
    }

    fn end_task(&mut self, _: u64, _: u64) {}
    fn close_opening(&mut self, _: u64) {}
}

/// Callback hooks bridging compiled app-code background requests into Android `JobScheduler`
/// (`LibraryServices.kt`).
#[derive(Clone, Default)]
pub struct AndroidBackgroundHooks {
    pub register: Option<
        Arc<
            dyn Fn(&str, &str, &str, Option<u64>, bool, bool) -> Result<(), ServiceError>
                + Send
                + Sync,
        >,
    >,
    pub request: Option<
        Arc<dyn Fn(&str, Option<u64>, bool, bool) -> Result<(), ServiceError> + Send + Sync>,
    >,
    pub unregister: Option<Arc<dyn Fn(&str) -> Result<(), ServiceError> + Send + Sync>>,
}

/// Android JobScheduler background backend enforcing `background.sync` grants and Android's
/// 15-minute minimum recurring floor for periodic work.
pub struct AndroidBackgroundBackend {
    permitted: bool,
    hooks: AndroidBackgroundHooks,
}

impl AndroidBackgroundBackend {
    pub const MIN_RECURRING_INTERVAL_MS: u64 = 900_000;

    pub fn new(grants: &str, hooks: AndroidBackgroundHooks) -> Self {
        let permitted = grants
            .lines()
            .any(|line| line.split_whitespace().next() == Some("background.sync"));
        Self { permitted, hooks }
    }

    fn opt_ms(v: Option<&Value>) -> Option<u64> {
        match v {
            Some(Value::Option(Some(inner))) => match inner.as_ref() {
                Value::Number(n) if *n >= 0.0 => Some(*n as u64),
                _ => None,
            },
            _ => None,
        }
    }
}

impl BackgroundBackend for AndroidBackgroundBackend {
    fn handle(&mut self, token: Token, req: BgRequest, replies: &Replies) {
        use abi::bg_action as act;
        let extra = Value::from_bytes(&req.extra).unwrap_or(Value::Unit);
        let reply = match req.action {
            act::AVAILABILITY => Ok(BgReply {
                value: Value::list(vec![
                    Value::str("system-relaunch"),
                    Value::str(
                        "Android JobScheduler enforces a 15-minute minimum recurring interval",
                    ),
                ])
                .to_bytes(),
            }),
            act::REGISTER => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else if let Value::List(items) = &extra {
                    let kind = items.first().and_then(Value::as_str).unwrap_or("refresh");
                    let source = items.get(1).and_then(Value::as_str).unwrap_or("");
                    let earliest_ms = Self::opt_ms(items.get(2))
                        .map(|ms| ms.max(Self::MIN_RECURRING_INTERVAL_MS));
                    let net = matches!(items.get(3), Some(Value::Bool(true)));
                    let power = matches!(items.get(4), Some(Value::Bool(true)));
                    if source.is_empty() {
                        Err(ServiceError::new(
                            "E_INVALID",
                            "background task requires a source name",
                        ))
                    } else if let Some(cb) = &self.hooks.register {
                        cb(&req.task_id, kind, source, earliest_ms, net, power).map(|()| BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    } else {
                        Ok(BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    }
                } else {
                    Err(ServiceError::new("E_INVALID", "invalid register payload"))
                }
            }
            act::REQUEST => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else if let Value::List(items) = &extra {
                    let earliest_ms = Self::opt_ms(items.first());
                    let net = matches!(items.get(1), Some(Value::Bool(true)));
                    let power = matches!(items.get(2), Some(Value::Bool(true)));
                    if let Some(cb) = &self.hooks.request {
                        cb(&req.task_id, earliest_ms, net, power).map(|()| BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    } else {
                        Ok(BgReply {
                            value: Value::Unit.to_bytes(),
                        })
                    }
                } else {
                    Err(ServiceError::new("E_INVALID", "invalid request payload"))
                }
            }
            act::UNREGISTER => {
                if !self.permitted {
                    Err(ServiceError::new(
                        "E_DENIED",
                        "Add `background.sync` to grants in app.json",
                    ))
                } else if let Some(cb) = &self.hooks.unregister {
                    cb(&req.task_id).map(|()| BgReply {
                        value: Value::Unit.to_bytes(),
                    })
                } else {
                    Ok(BgReply {
                        value: Value::Unit.to_bytes(),
                    })
                }
            }
            other => Err(ServiceError::new(
                "E_INVALID",
                format!("unknown background action {other}"),
            )),
        };
        replies.give_service(token, ServiceReply::Bg(reply));
    }

    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
}

/// Hook installed by `app_library_services.rs` to post compiled closures onto Android's main
/// `Looper` with live `(Application, Activity?, JavaVM, ClassLoader)` handles (LLP 1279 5c).
pub type AndroidPlatformMainHook =
    Arc<dyn Fn(MainClosure, Box<dyn FnOnce(Result<(), ServiceError>) + Send>) + Send + Sync>;

/// Android `exact_app::platform::main_thread` backend forwarding closures asynchronously to
/// Android's main `Handler` without blocking the library's turn thread.
pub struct AndroidPlatformMainBackend {
    hook: Option<AndroidPlatformMainHook>,
    live: Arc<Mutex<BTreeMap<(u64, u64), Arc<AtomicBool>>>>,
}

impl AndroidPlatformMainBackend {
    pub fn new(hook: Option<AndroidPlatformMainHook>) -> Self {
        Self {
            hook,
            live: Arc::default(),
        }
    }
}

impl PlatformMainBackend for AndroidPlatformMainBackend {
    fn run_main(&mut self, token: Token, closure: MainClosure, replies: &Replies) {
        let Some(hook) = &self.hook else {
            drop(closure);
            replies.give_service(
                token,
                ServiceReply::PlatformMain(Err(ServiceError::new(
                    "E_UNAVAILABLE",
                    "Android main looper is unavailable without a host",
                ))),
            );
            return;
        };
        let key = (token.opening(), token.request_id());
        let cancel = closure.cancel_handle();
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, cancel);
        let live = self.live.clone();
        let replies = replies.clone();
        hook(
            closure,
            Box::new(move |res| {
                live.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                replies.give_service(token, ServiceReply::PlatformMain(res));
            }),
        );
    }

    fn stop(&mut self, token: Token) {
        let key = (token.opening(), token.request_id());
        if let Some(cancel) = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key)
        {
            cancel.store(true, Ordering::Release);
        }
    }

    fn close_opening(&mut self, opening: u64) {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&(op, _), cancel| {
                if op == opening {
                    cancel.store(true, Ordering::Release);
                    false
                } else {
                    true
                }
            });
    }
}

pub use exact_library_session::services::{
    CompiledCallReply, CompiledPackageMailbox, CompiledPackageRequest, CompiledSubEvent,
    MailboxPackageBackend,
};

/// Per-session Android Step 5a/5c service configuration (P12).
#[derive(Clone, Default)]
pub struct AndroidServiceConfig {
    pub background: Option<AndroidBackgroundHooks>,
    pub platform_main: Option<AndroidPlatformMainHook>,
    pub packages: Option<(CompiledPackageMailbox, Arc<dyn Fn() + Send + Sync>)>,
    #[cfg(all(exact_app_library, exact_app_library_secrets))]
    pub secrets: Option<Arc<dyn exact_service_secrets::native::NativeSecretStore>>,
    #[cfg(all(exact_app_library, exact_app_library_secrets))]
    pub keys: Option<Arc<dyn exact_service_secrets::native::HardwareKeyStore>>,
    #[cfg(all(exact_app_library, exact_app_files))]
    pub folders: Option<exact_service_files::AppFolders>,
    #[cfg(all(exact_app_library, exact_app_files))]
    pub assets: Option<Arc<dyn exact_service_files::AssetBackend>>,
    #[cfg(all(exact_app_library, exact_app_files))]
    pub picker: Option<Arc<dyn exact_service_files::PickedBackend>>,
}

/// Composes `http` with Android Step 5a services.
pub fn compose_android_services<H: Services>(
    http: H,
    replies: Replies,
    background: Option<(&str, AndroidBackgroundHooks)>,
) -> ServiceBundle<H> {
    let mut bundle = ServiceBundle::new(http, replies.clone()).with_life(AndroidLifeBackend);
    #[cfg(any(test, exact_app_timers))]
    {
        bundle = bundle.with_timers(exact_library_session::services::OsTimerBackend::new(
            replies,
        ));
    }
    if let Some((grants, hooks)) = background {
        bundle = bundle.with_background(AndroidBackgroundBackend::new(grants, hooks));
    }
    bundle
}

/// Validated Android Step 5a/5c service inputs ready to attach without failing inside a carrier start.
#[cfg(any(
    test,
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
pub struct PreparedAndroidServices {
    background: Option<(String, AndroidBackgroundHooks)>,
    platform_main: Option<AndroidPlatformMainHook>,
    packages: Option<(CompiledPackageMailbox, Arc<dyn Fn() + Send + Sync>)>,
    #[cfg(all(exact_app_library, exact_app_library_secrets))]
    granted_secrets: Option<Arc<exact_service_secrets::native::GrantedSecrets>>,
    #[cfg(all(exact_app_library, exact_app_files))]
    folders: Option<exact_service_files::AppFolders>,
    #[cfg(all(exact_app_library, exact_app_files))]
    assets: Option<Arc<dyn exact_service_files::AssetBackend>>,
    #[cfg(all(exact_app_library, exact_app_files))]
    picker: Option<Arc<dyn exact_service_files::PickedBackend>>,
}

#[cfg(any(
    test,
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
impl PreparedAndroidServices {
    pub fn new(grants: &str, config: &AndroidServiceConfig) -> Result<Self, String> {
        let background = if cfg!(exact_app_background) || config.background.is_some() {
            Some((
                grants.to_owned(),
                config.background.clone().unwrap_or_default(),
            ))
        } else {
            None
        };
        #[cfg(all(exact_app_library, exact_app_library_secrets))]
        let granted_secrets = match config.secrets.clone() {
            Some(store) => {
                let keys = config.keys.clone().unwrap_or_else(|| {
                    Arc::new(exact_service_secrets::native::UnsupportedHardwareKeys::new(
                        "Android Keystore hardware key bridge is not attached to this session",
                    ))
                });
                Some(Arc::new(
                    exact_service_secrets::native::GrantedSecrets::new(
                        grants,
                        std::collections::BTreeSet::new(),
                        store,
                        keys,
                    )?,
                ))
            }
            None => None,
        };
        let _ = grants;
        Ok(Self {
            background,
            platform_main: config.platform_main.clone(),
            packages: config.packages.clone(),
            #[cfg(all(exact_app_library, exact_app_library_secrets))]
            granted_secrets,
            #[cfg(all(exact_app_library, exact_app_files))]
            folders: config.folders.clone(),
            #[cfg(all(exact_app_library, exact_app_files))]
            assets: config.assets.clone(),
            #[cfg(all(exact_app_library, exact_app_files))]
            picker: config.picker.clone(),
        })
    }

    pub fn compose<H: Services>(self, http: H, replies: Replies) -> ServiceBundle<H> {
        #[allow(unused_mut)]
        let mut bundle = compose_android_services(
            http,
            replies.clone(),
            self.background
                .as_ref()
                .map(|(g, h)| (g.as_str(), h.clone())),
        );
        #[cfg(any(test, all(exact_app_library, exact_app_platform)))]
        {
            bundle = bundle.with_platform_main(AndroidPlatformMainBackend::new(self.platform_main));
        }
        #[cfg(not(any(test, all(exact_app_library, exact_app_platform))))]
        let _ = self.platform_main;
        #[cfg(any(test, all(exact_app_library, exact_app_packages)))]
        if let Some((mailbox, wake)) = self.packages {
            bundle = bundle.with_packages(MailboxPackageBackend::new(mailbox, wake));
        }
        #[cfg(not(any(test, all(exact_app_library, exact_app_packages))))]
        let _ = self.packages;
        #[cfg(all(exact_app_library, exact_app_library_secrets))]
        if let Some(granted) = self.granted_secrets {
            bundle = bundle.with_secrets(
                exact_library_session::services::NativeSecretBackend::new(granted),
            );
        }
        #[cfg(all(exact_app_library, exact_app_files))]
        if let Some(folders) = self.folders {
            let assets = self.assets.unwrap_or_else(|| {
                Arc::new(exact_service_files::DirAssetBackend::new(
                    folders.assets.clone(),
                ))
            });
            let picker = self.picker.unwrap_or_else(|| {
                Arc::new(exact_service_files::UnsupportedPicker::new(
                    "Android SAF file picker is not attached to this session",
                ))
            });
            bundle = bundle.with_files(exact_library_session::services::NativeFileBackend::new(
                folders, assets, picker, replies,
            ));
        }
        bundle
    }
}

/// Composes `http` with every Android Step 5a/5c service enabled by this build's P9 cfgs.
#[cfg(any(
    test,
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
pub fn compose_android_services_full<H: Services>(
    http: H,
    replies: Replies,
    grants: &str,
    config: &AndroidServiceConfig,
) -> Result<ServiceBundle<H>, String> {
    Ok(PreparedAndroidServices::new(grants, config)?.compose(http, replies))
}

/// Opens a compiled library headlessly for a JobScheduler wake (no Activity, no JS engine), calls
/// `source` with optional `plan` and `args`, honors cancellation on `JobService.onStopJob`, and
/// closes cleanly.
pub fn run_android_background_task<S: Services + 'static>(
    library: Library,
    services: impl FnOnce(Replies) -> S,
    plan: Option<&exact_plan::Plan>,
    source: &str,
    args: &[u8],
    timeout: Duration,
    cancel: Option<BackgroundCancel>,
) -> Answer {
    run_background_task(library, services, plan, source, args, timeout, cancel)
}

#[cfg(test)]
#[path = "library_services_tests.rs"]
mod tests;

#[cfg(all(
    test,
    exact_app_library,
    exact_app_http,
    not(exact_no_library_http),
    exact_app_sockets
))]
#[path = "library_services_network_tests.rs"]
mod network_tests;

#[cfg(test)]
#[path = "library_services_step5c_tests.rs"]
mod step5c_tests;
