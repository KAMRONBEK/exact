//! Shared service and network factory for compiled app code on Apple hosts (P9, P11, P12).
//!
//! Both windowed sessions (`mac_calls::library`) and windowless background runs
//! (`library_services::run_apple_background`) construct HTTP (including `file_root` and
//! background transfers), WebSockets, and Apple host services through this single module.

#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
            exact_app_http,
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

#[cfg(all(exact_app_library, exact_app_http))]
#[derive(Clone)]
pub(crate) struct AppleHttpInstall {
    pub(crate) hooks: crate::library_http::Hooks,
    pub(crate) data_dir: Option<std::path::PathBuf>,
}

#[cfg(all(exact_app_library, exact_app_http))]
pub(crate) enum AppleHttpSource {
    Direct(AppleHttpInstall),
    Cell(Arc<std::sync::OnceLock<AppleHttpInstall>>),
}

#[cfg(all(exact_app_library, exact_app_http))]
impl AppleHttpSource {
    fn snapshot(&self) -> Option<AppleHttpInstall> {
        match self {
            Self::Direct(install) => Some(install.clone()),
            Self::Cell(cell) => cell.get().cloned(),
        }
    }

    fn into_client_factory(self) -> Arc<exact_library_session::network::MakeClient> {
        match self {
            Self::Direct(install) => Arc::new(move || install.hooks.open_client()),
            Self::Cell(cell) => Arc::new(move || {
                let inst = cell.get().ok_or("the host installed no HTTP pool")?;
                inst.hooks.open_client()
            }),
        }
    }
}

#[cfg(all(exact_app_library, exact_app_sockets))]
pub(crate) enum AppleSocketsSource {
    Direct(crate::library_sockets::ExactLibrarySocketsHooks),
    Cell(Arc<std::sync::OnceLock<crate::library_sockets::ExactLibrarySocketsHooks>>),
}

#[cfg(all(exact_app_library, exact_app_sockets))]
impl AppleSocketsSource {
    fn into_client_factory(self) -> Arc<exact_library_session::sockets::MakeSocketClient> {
        match self {
            Self::Direct(hooks) => Arc::new(move || crate::library_sockets::open_client(hooks)),
            Self::Cell(cell) => Arc::new(move || {
                let hooks = cell.get().ok_or("the host installed no WebSocket pool")?;
                crate::library_sockets::open_client(*hooks)
            }),
        }
    }
}

/// Builds the Apple HTTP `Network` backend (pooled client, `data_dir/private` file root, and
/// optional background transfer manager) for one compiled library opening.
#[cfg(all(exact_app_library, exact_app_http))]
pub(crate) fn build_apple_http(
    grants: &str,
    http: Option<AppleHttpSource>,
) -> Result<
    (
        impl FnOnce(exact_library_session::Replies) -> exact_library_session::network::Network,
        exact_library_session::network::Closes,
    ),
    String,
> {
    let installed = http.as_ref().and_then(AppleHttpSource::snapshot);
    let file_root = installed
        .as_ref()
        .and_then(|i| i.data_dir.as_ref().map(|d| d.join("private")));
    let transfers = installed.as_ref().and_then(|i| {
        let th = i.hooks.transfers?;
        let store_dir = i
            .data_dir
            .as_ref()
            .map(|d| d.join("exact-transfers").to_string_lossy().into_owned())
            .unwrap_or_default();
        crate::library_http::AppleTransferBackend::open(th, "", &store_dir)
            .ok()
            .map(|b| b as Arc<dyn exact_service_http::BackgroundTransferBackend>)
    });
    let make_client: Arc<exact_library_session::network::MakeClient> = match http {
        Some(source) => source.into_client_factory(),
        None => Arc::new(|| Err("the host installed no HTTP pool".to_owned())),
    };
    exact_library_session::network::Network::new_with_options(
        grants,
        make_client,
        file_root,
        transfers,
    )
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
pub(crate) struct AppleBundleInputs {
    #[cfg(all(exact_app_library, exact_app_http))]
    pub(crate) http: Option<AppleHttpSource>,
    #[cfg(all(exact_app_library, exact_app_sockets))]
    pub(crate) sockets: Option<AppleSocketsSource>,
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
    pub(crate) prepared: crate::library_services::PreparedAppleServices,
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

#[cfg(all(exact_app_library, exact_app_http))]
pub(crate) type AppleHttpLayer = exact_library_session::network::Network;
#[cfg(not(all(exact_app_library, exact_app_http)))]
pub(crate) type AppleHttpLayer = exact_library_session::NoNetwork;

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
pub(crate) struct AppleBundleCloses {
    #[cfg(all(exact_app_library, exact_app_http))]
    _http: exact_library_session::network::Closes,
    #[cfg(all(exact_app_library, exact_app_sockets))]
    _sockets: Arc<std::sync::Mutex<Option<exact_library_session::sockets::SocketCloses>>>,
}

/// Composes HTTP (with `file_root` and background transfers), WebSockets, and Apple host services
/// through one factory shared by both windowed sessions and windowless background runs (`P11`).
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
pub(crate) fn build_apple_library_bundle(
    grants: &str,
    inputs: AppleBundleInputs,
) -> Result<
    (
        impl FnOnce(
            exact_library_session::Replies,
        ) -> exact_library_session::services::ServiceBundle<AppleHttpLayer>,
        AppleBundleCloses,
    ),
    String,
> {
    #[cfg(all(exact_app_library, exact_app_http))]
    let (make_http, http_closes) = build_apple_http(grants, inputs.http)?;
    #[cfg(not(all(exact_app_library, exact_app_http)))]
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

    let closes = AppleBundleCloses {
        #[cfg(all(exact_app_library, exact_app_http))]
        _http: http_closes,
        #[cfg(all(exact_app_library, exact_app_sockets))]
        _sockets: ws_closes_keep,
    };
    Ok((make, closes))
}
