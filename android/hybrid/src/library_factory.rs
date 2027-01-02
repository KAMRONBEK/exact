//! Shared service and network factory for compiled app code on Android (P9, P11, P12).
//!
//! Both windowed sessions (`app_library::Session::install_app_libraries`) and headless
//! `JobScheduler` runs (`jni::app_library_services::Java_exact_android_LibraryServicesNative_runBackground`)
//! construct HTTP (including `file_root` and background transfers), WebSockets, and Android host
//! services through this single module.

#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
            all(exact_app_http, not(exact_no_library_http)),
            exact_app_sockets,
            exact_app_timers,
            exact_app_life,
            exact_app_library_secrets,
            exact_app_files,
            exact_app_background,
            exact_app_packages,
            exact_app_platform,
            exact_app_streams,
            exact_app_refresh
        )
    )
))]
use std::sync::Arc;

#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
pub type MakeTransfers =
    dyn Fn(&str) -> Option<Arc<dyn exact_service_http::BackgroundTransferBackend>> + Send + Sync;

#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
#[derive(Clone)]
pub(crate) struct AndroidHttpInstall {
    pub(crate) make_client: Arc<exact_library_session::network::MakeClient>,
    pub(crate) data_dir: Option<std::path::PathBuf>,
    pub(crate) make_transfers: Option<Arc<MakeTransfers>>,
}

#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
pub(crate) enum AndroidHttpSource {
    #[cfg(any(test, target_os = "android"))]
    Direct(AndroidHttpInstall),
    Cell(Arc<std::sync::OnceLock<AndroidHttpInstall>>),
}

#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
impl AndroidHttpSource {
    fn snapshot(&self) -> Option<AndroidHttpInstall> {
        match self {
            #[cfg(any(test, target_os = "android"))]
            Self::Direct(install) => Some(install.clone()),
            Self::Cell(cell) => cell.get().cloned(),
        }
    }

    fn into_client_factory(self) -> Arc<exact_library_session::network::MakeClient> {
        match self {
            #[cfg(any(test, target_os = "android"))]
            Self::Direct(install) => install.make_client,
            Self::Cell(cell) => Arc::new(move || {
                let inst = cell
                    .get()
                    .ok_or_else(|| "the Android HTTP pool is not installed".to_owned())?;
                (inst.make_client)()
            }),
        }
    }
}

#[cfg(all(exact_app_library, exact_app_sockets))]
pub(crate) enum AndroidSocketsSource {
    #[cfg(any(test, target_os = "android"))]
    Direct(Arc<exact_library_session::sockets::MakeSocketClient>),
    Cell(Arc<std::sync::OnceLock<Arc<exact_library_session::sockets::MakeSocketClient>>>),
}

#[cfg(all(exact_app_library, exact_app_sockets))]
impl AndroidSocketsSource {
    fn into_client_factory(self) -> Arc<exact_library_session::sockets::MakeSocketClient> {
        match self {
            #[cfg(any(test, target_os = "android"))]
            Self::Direct(make) => make,
            Self::Cell(cell) => Arc::new(move || {
                let make = cell
                    .get()
                    .ok_or_else(|| "the Android WebSocket pool is not installed".to_owned())?;
                make()
            }),
        }
    }
}

/// Builds the Android HTTP `Network` backend (pooled client, `data_dir/private` file root, and
/// optional background transfer manager) for one compiled library opening.
#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
pub(crate) fn build_android_http(
    grants: &str,
    http: Option<AndroidHttpSource>,
) -> Result<
    (
        impl FnOnce(exact_library_session::Replies) -> exact_library_session::network::Network,
        exact_library_session::network::Closes,
    ),
    String,
> {
    let installed = http.as_ref().and_then(AndroidHttpSource::snapshot);
    let file_root = installed
        .as_ref()
        .and_then(|i| i.data_dir.as_ref().map(|d| d.join("private")));
    let transfers = installed
        .as_ref()
        .and_then(|i| i.make_transfers.as_ref())
        .and_then(|f| f(grants));
    let make_client: Arc<exact_library_session::network::MakeClient> = match http {
        Some(source) => source.into_client_factory(),
        None => Arc::new(|| Err("the Android HTTP pool is not installed".to_owned())),
    };
    exact_library_session::network::Network::new_with_options(
        grants,
        make_client,
        file_root,
        transfers,
    )
}

#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
pub(crate) type AndroidHttpLayer = exact_library_session::network::Network;
#[cfg(not(all(exact_app_library, exact_app_http, not(exact_no_library_http))))]
pub(crate) type AndroidHttpLayer = exact_library_session::NoNetwork;

#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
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
        )
    )
))]
pub(crate) struct AndroidBundleInputs {
    #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
    pub(crate) http: Option<AndroidHttpSource>,
    #[cfg(all(exact_app_library, exact_app_sockets))]
    pub(crate) sockets: Option<AndroidSocketsSource>,
    #[cfg(any(
        test,
        all(
            exact_app_library,
            any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            )
        )
    ))]
    pub(crate) prepared: crate::library_services::PreparedAndroidServices,
    #[cfg(any(
        test,
        all(
            exact_app_library,
            any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            )
        )
    ))]
    pub(crate) life_targets: Option<Arc<std::sync::Mutex<Vec<exact_library_session::Replies>>>>,
}

#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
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
        )
    )
))]
pub(crate) struct AndroidBundleCloses {
    #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
    _http: exact_library_session::network::Closes,
    #[cfg(all(exact_app_library, exact_app_sockets))]
    _sockets: Arc<std::sync::Mutex<Option<exact_library_session::sockets::SocketCloses>>>,
}

/// Composes HTTP (with `file_root` and background transfers), WebSockets, and Android host
/// services through one factory shared by both windowed sessions and headless jobs (`P11`).
#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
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
        )
    )
))]
pub(crate) fn build_android_library_bundle(
    grants: &str,
    inputs: AndroidBundleInputs,
) -> Result<
    (
        impl FnOnce(
            exact_library_session::Replies,
        ) -> exact_library_session::services::ServiceBundle<AndroidHttpLayer>,
        AndroidBundleCloses,
    ),
    String,
> {
    #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
    let (make_http, http_closes) = build_android_http(grants, inputs.http)?;
    #[cfg(not(all(exact_app_library, exact_app_http, not(exact_no_library_http))))]
    let make_http = exact_library_session::NoNetwork;

    #[cfg(all(exact_app_library, exact_app_sockets))]
    let (grants_owned, ws_factory, ws_closes_slot, ws_closes_keep) = {
        let slot: Arc<std::sync::Mutex<Option<exact_library_session::sockets::SocketCloses>>> =
            Arc::default();
        let ws_factory = match inputs.sockets {
            Some(source) => {
                exact_library_session::sockets::SocketsBackend::validate_grants(grants)?;
                Some(source.into_client_factory())
            }
            None => None,
        };
        let keep = slot.clone();
        (grants.to_owned(), ws_factory, slot, keep)
    };
    let _ = grants;

    #[cfg(any(
        test,
        all(
            exact_app_library,
            any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            )
        )
    ))]
    let (prepared, targets) = (inputs.prepared, inputs.life_targets);

    let make = move |replies: exact_library_session::Replies| {
        #[cfg(any(
            test,
            all(
                exact_app_library,
                any(
                    exact_app_timers,
                    exact_app_life,
                    exact_app_library_secrets,
                    exact_app_files,
                    exact_app_background,
                    exact_app_packages,
                    exact_app_platform,
                    exact_app_streams,
                    exact_app_refresh
                )
            )
        ))]
        if let Some(targets) = targets {
            targets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(replies.clone());
        }
        let base = make_http(replies.clone());
        #[cfg(any(
            test,
            all(
                exact_app_library,
                any(
                    exact_app_timers,
                    exact_app_life,
                    exact_app_library_secrets,
                    exact_app_files,
                    exact_app_background,
                    exact_app_packages,
                    exact_app_platform,
                    exact_app_streams,
                    exact_app_refresh
                )
            )
        ))]
        #[allow(unused_mut)]
        let mut bundle = prepared.compose(base, replies.clone());
        #[cfg(not(any(
            test,
            all(
                exact_app_library,
                any(
                    exact_app_timers,
                    exact_app_life,
                    exact_app_library_secrets,
                    exact_app_files,
                    exact_app_background,
                    exact_app_packages,
                    exact_app_platform,
                    exact_app_streams,
                    exact_app_refresh
                )
            )
        )))]
        #[allow(unused_mut)]
        let mut bundle = exact_library_session::services::ServiceBundle::new(base, replies.clone());

        #[cfg(all(exact_app_library, exact_app_sockets))]
        if let Some(make_ws) = ws_factory {
            if let Ok((ws_backend, ws_closes)) =
                exact_library_session::sockets::SocketsBackend::new(&grants_owned, make_ws, replies)
            {
                *ws_closes_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(ws_closes);
                bundle = bundle.with_sockets(ws_backend);
            }
        }
        bundle
    };

    let closes = AndroidBundleCloses {
        #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
        _http: http_closes,
        #[cfg(all(exact_app_library, exact_app_sockets))]
        _sockets: ws_closes_keep,
    };
    Ok((make, closes))
}

/// Optional network inputs passed to a headless Android background job (`P9`, `P11`).
#[cfg(all(
    any(test, target_os = "android"),
    any(
        test,
        all(
            exact_app_library,
            any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            )
        )
    )
))]
#[derive(Default)]
pub(crate) struct AndroidBackgroundNet {
    #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
    pub(crate) http: Option<AndroidHttpInstall>,
    #[cfg(all(exact_app_library, exact_app_sockets))]
    pub(crate) sockets: Option<Arc<exact_library_session::sockets::MakeSocketClient>>,
}

/// Runs an opened compiled library headlessly on Android through the same service and network
/// factory as an open Activity window (`P11`).
#[cfg(all(
    any(test, target_os = "android"),
    any(
        test,
        all(
            exact_app_library,
            any(
                exact_app_timers,
                exact_app_life,
                exact_app_library_secrets,
                exact_app_files,
                exact_app_background,
                exact_app_packages,
                exact_app_platform,
                exact_app_streams,
                exact_app_refresh
            )
        )
    )
))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_android_background_with_factory(
    library: exact_library_session::Library,
    grants: &str,
    config: &crate::library_services::AndroidServiceConfig,
    net: AndroidBackgroundNet,
    plan: Option<&exact_plan::Plan>,
    source: &str,
    args: &[u8],
    timeout: std::time::Duration,
    cancel: Option<exact_library_session::background::BackgroundCancel>,
) -> Result<exact_library_session::Answer, String> {
    let prepared = crate::library_services::PreparedAndroidServices::new(grants, config)?;
    let _ = &net;
    let (make_services, _closes) = build_android_library_bundle(
        grants,
        AndroidBundleInputs {
            #[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
            http: net.http.map(AndroidHttpSource::Direct),
            #[cfg(all(exact_app_library, exact_app_sockets))]
            sockets: net.sockets.map(AndroidSocketsSource::Direct),
            prepared,
            life_targets: None,
        },
    )?;
    Ok(crate::library_services::run_android_background_task(
        library,
        make_services,
        plan,
        source,
        args,
        timeout,
        cancel,
    ))
}
