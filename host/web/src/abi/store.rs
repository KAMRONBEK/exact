//! The page's store snapshot and cross-tab refresh exports (LLP 1018 D2, D6).

use super::Bridge;
use exact_runner::DataSource;

impl<D: DataSource> Bridge<D> {
    /// The page's snapshot of the app's kept secrets and persisted states
    /// (LLP 1018 D6): the input buffer's first `len` bytes (`page_snapshot`),
    /// taken by the next `boot` or `boot_plan` (a `boot_plan` beside a running
    /// host carries its store instead). False, taking nothing, when they are
    /// not a snapshot.
    pub fn store(&mut self, len: usize) -> bool {
        let snapshot = page_snapshot(&self.input[..len.min(self.input.len())]);
        let read = snapshot.is_some();
        self.snapshot = snapshot.unwrap_or_default();
        read
    }

    /// A peer tab changed `localStorage`, or with `window` another frame of
    /// this tab changed `sessionStorage` (LLP 1018 D2, LLP 1126.001 WP12):
    /// adopt that area as the page holds it now. The input buffer's first
    /// `len` bytes are JSON `[named, pairs]`: the runner's name for the key
    /// the `storage` event named, null when it named none (a `clear()`), and
    /// the area as `page_snapshot` reads it.
    pub fn store_changed(&mut self, len: usize, window: bool) -> u32 {
        let bytes = &self.input[..len.min(self.input.len())];
        let Ok((named, pairs)) = serde_json::from_slice::<(Option<String>, _)>(bytes) else {
            return self.refuse("store changed: expected [name or null, [[name, value], …]]");
        };
        let snapshot = snapshot_of(pairs);
        let out = self.host.as_mut().map_or_else(
            || exact_runner::json::error("not booted"),
            |h| h.store_changed(snapshot, window, named.as_deref()),
        );
        self.emit(out)
    }
}

/// What the page holds, as a JSON array of `[name, value]` strings: `None`
/// when `bytes` are not one.
pub(crate) fn page_snapshot(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    serde_json::from_slice(bytes).ok().map(snapshot_of)
}

/// The page's `[name, value]` pairs as the runner's store holds them.
/// `localStorage` holds text, so a kept answer's bytes are base64 there
/// (`Batch::store`); one that is not (an older build's hex) is kept empty,
/// so it is never used and the runner can still forget it.
fn snapshot_of(pairs: Vec<(String, String)>) -> Vec<(String, Vec<u8>)> {
    (pairs.into_iter())
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, value)| {
            let value = if name.starts_with(exact_runner::Store::KEPT) {
                exact_runner::agent::unbase64(&value).unwrap_or_default()
            } else {
                value.into_bytes()
            };
            (name, value)
        })
        .collect()
}

/// Store exports, invoked inside [`crate::host!`].
#[macro_export]
macro_rules! store_exports {
    () => {
        /// The page's snapshot of the app's kept secrets and persisted states
        /// (LLP 1018 D6), from the input buffer's first `len` bytes (JSON
        /// `[name, value]` pairs), for the next `exact_boot`: 0 when taken, 1
        /// when they are not a snapshot.
        #[no_mangle]
        pub extern "C" fn exact_store(len: u32) -> u32 {
            EXACT_BRIDGE.with(|b| u32::from(!b.borrow_mut().store(len as usize)))
        }

        /// Adopt `localStorage` as a peer tab left it, or with `window` != 0
        /// `sessionStorage` as another frame of this tab left it (LLP 1018 D2),
        /// from the input buffer's first `len` bytes (JSON `[named, pairs]`).
        #[no_mangle]
        pub extern "C" fn exact_store_changed(len: u32, window: u32) -> u32 {
            EXACT_BRIDGE.with(|b| b.borrow_mut().store_changed(len as usize, window != 0))
        }
    };
}
