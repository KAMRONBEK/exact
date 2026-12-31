//! Pooled asynchronous streaming HTTP, background transfer, and WebSocket clients for compiled
//! app code on Linux and Windows (LLP 1279, step 2 & step 5b).
//!
//! Each opened library owns one client, closed when that opening or the session ends, with no
//! process-wide mutable state (P12). Redirects are never followed by the client; `services/http`
//! enforces grants, credential stripping, method-override write rules, and literal private-IP
//! rules on every hop.

use exact_service_http::{AsyncHttpClient, BackgroundTransferBackend};
use exact_service_sockets::AsyncWebSocketClient;
use std::{path::PathBuf, sync::Arc};

#[cfg(test)]
mod bench;
#[cfg(test)]
mod repair_tests;
#[cfg(target_os = "linux")]
pub mod soup;
#[cfg(target_os = "linux")]
mod soup_ffi;
#[cfg(all(test, target_os = "linux"))]
mod soup_h2_bench;
#[cfg(target_os = "linux")]
mod soup_io;
#[cfg(target_os = "linux")]
mod soup_read;
#[cfg(all(test, target_os = "linux"))]
mod soup_review_tests;
#[cfg(target_os = "linux")]
mod soup_upload;
pub mod staging;
#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
mod tests;
pub mod transfers;
#[cfg(target_os = "windows")]
pub mod winhttp;
#[cfg(target_os = "windows")]
mod winhttp_ca;
#[cfg(target_os = "windows")]
mod winhttp_ffi;
#[cfg(target_os = "windows")]
mod winhttp_handles;
pub mod ws;
mod ws_dial;

/// Opens one pooled asynchronous streaming HTTP client for a single library opening on the
/// current desktop host.
pub fn open_client() -> Result<Arc<dyn AsyncHttpClient>, String> {
    #[cfg(target_os = "linux")]
    {
        soup::open_client()
    }
    #[cfg(target_os = "windows")]
    {
        winhttp::open_client()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err("desktop pooled HTTP client is only available on Linux and Windows".into())
    }
}

/// Opens one multiplexed asynchronous WebSocket client for a single library opening on the
/// current desktop host.
pub fn open_ws_client() -> Result<Arc<dyn AsyncWebSocketClient>, String> {
    ws::open_ws_client()
}

/// Opens the persisted desktop background HTTP transfer backend stored in `store_dir`.
pub fn open_transfers(store_dir: PathBuf) -> Result<Arc<dyn BackgroundTransferBackend>, String> {
    open_transfers_with_grants(store_dir, "")
}

/// Opens the persisted desktop background HTTP transfer backend enforcing `grants` on redirects.
pub fn open_transfers_with_grants(
    store_dir: PathBuf,
    grants: &str,
) -> Result<Arc<dyn BackgroundTransferBackend>, String> {
    transfers::DesktopTransferBackend::open_with_grants(store_dir, grants, Arc::new(open_client))
        .map(|b| b as Arc<dyn BackgroundTransferBackend>)
}

/// Per-app private state directory on desktop hosts, keyed by `(app.id, dev)` through the
/// shared `exact_linux_api::app_dir` folder rule so HTTP private files and transfer journals match
/// the rest of the app and do not move with the executable path.
pub fn app_state_dir(identity: &crate::app_code::AppIdentity) -> PathBuf {
    crate::app_code_services::app_data_dir(identity)
}
