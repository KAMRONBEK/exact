//! Measure the webview bridge in a publication (LLP 1210.000 D7).

use crate::sdui::brotli_size;
pub use exact_web_sdui::WEBVIEW_BRIDGE_MJS;

pub const WEBVIEW_BRIDGE_MAX_BROTLI: usize = 410;

pub fn webview_bridge_brotli_bytes() -> usize {
    brotli_size(WEBVIEW_BRIDGE_MJS)
}

#[test]
fn seeded_webview_bridge_fits_410b_brotli() {
    let br = webview_bridge_brotli_bytes();
    assert!(
        br <= WEBVIEW_BRIDGE_MAX_BROTLI,
        "webview-bridge.mjs is {br} B Br, ceiling {WEBVIEW_BRIDGE_MAX_BROTLI} B"
    );
}
