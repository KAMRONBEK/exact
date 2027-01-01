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

/// Whether the app opens other windows itself. Only then does its program run several, so that a
/// person can ask for one too.
pub(super) fn opens(plan: &exact_plan::Plan) -> bool {
    exact_core_link::plan_opens_windows(plan, &["https://", "http://"])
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

    /// What the page asked of the app's windows, and whether it asked to close its own.
    /// [`Self::take_close`] still says so.
    #[cfg(feature = "commands")]
    pub(crate) fn window_report(&mut self, issued_epoch: u64) -> Vec<WindowIntent> {
        let mut intents = self.take_window_intents();
        if self.closed && !intents.is_empty() {
            intents.push(WindowIntent::Close {
                force: false,
                issued_epoch,
            });
        }
        intents
    }

    /// Whether the page asked for another window since the last call, where none can open.
    pub fn opens_window(&mut self) -> bool {
        let mut intents = self.take_window_intents().into_iter();
        intents.any(|intent| matches!(intent, WindowIntent::Open { .. }))
    }

    /// Open the page of a link in a new window, as a middle click does. It runs no `press` action.
    pub fn open_apart(&mut self, node: u32) -> Result<(), String> {
        if !self.enabled(node) || self.inert(node) || !opens(self.engine.plan()) {
            return Ok(());
        }
        let Some(path) = self.companion.node(node).and_then(|m| m.href.as_deref()) else {
            return Ok(());
        };
        if path.starts_with('/') && !path.starts_with("//") {
            self.engine.open_new_window(path);
        }
        self.settle()
    }

    /// The middle button went down and came up at these points of the frame presented.
    #[cfg(feature = "app-windows")]
    pub fn middle_click(&mut self, down: (f32, f32), up: (f32, f32)) -> Result<(), String> {
        match self.hit(up.0, up.1) {
            Some(node) if self.hit(down.0, down.1) == Some(node) => self.open_apart(node),
            _ => Ok(()),
        }
    }

    /// Go to an address that another window asked this one to show.
    pub fn show_address(&mut self, url: &str) -> Result<(), String> {
        use exact_engine_api::Engine;
        let fragment = url.split_once('#').map(|(_, part)| part.to_owned());
        self.engine.open(url).map_err(|e| format!("{e:?}"))?;
        self.finish_link(fragment)
    }
}
