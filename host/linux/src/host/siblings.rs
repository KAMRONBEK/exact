//! What one window of an app tells and hears of the others (LLP 1212.000 D3).
use super::*;
pub use exact_engine_api::WindowIntent;

/// Open this window without the pages that its address would have below it.
pub fn root_alone<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>(
    engine: &mut CoreEngine<DATA, EDITS, ROUTES, SELECT>,
) {
    engine.set_rooted(true);
}

/// Whether a window at `url` answers a request to reuse the window of `target`. The policy of the
/// route and an explicit `reuse=true` can name different keys.
pub fn owns(routes: &exact_core_plan::Routes, url: &str, target: &str) -> bool {
    [None, Some(true)].into_iter().any(|policy| {
        let key = routes.entity_key(url, policy, None).ok().flatten();
        key.as_deref() == Some(target)
    })
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// What the page asked of the app's windows since the last call.
    pub fn take_window_intents(&mut self) -> Vec<WindowIntent> {
        self.engine.take_window_intents()
    }

    /// Whether the page asked for another window since the last call, where none can open.
    pub fn opens_window(&mut self) -> bool {
        let mut intents = self.take_window_intents().into_iter();
        intents.any(|intent| matches!(intent, WindowIntent::Open { .. }))
    }

    /// Go to an address that another window asked this one to show.
    pub fn show_address(&mut self, url: &str) -> Result<(), String> {
        use exact_engine_api::Engine;
        let fragment = url.split_once('#').map(|(_, part)| part.to_owned());
        self.engine.open(url).map_err(|e| format!("{e:?}"))?;
        self.finish_link(fragment)
    }
}
