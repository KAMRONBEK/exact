//! The window reports the allocation. The engine selects which aside receives it.
use super::*;
use crate::paint::SidebarHost;
use exact_engine_api::{ContentOwnerId, OwnerSample};

pub(super) struct State {
    host: SidebarHost,
    owner: Option<(ContentOwnerId, OwnerSample)>,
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
    /// GTK gives the pane a separate surface. On Windows it shares the window with the page.
    pub fn set_custom_sidebar(&mut self, sidebar: Option<SidebarHost>) -> Result<(), String> {
        let sidebar = sidebar.filter(|pane| pane.width > 0);
        if self.sidebar_host() == sidebar {
            return Ok(());
        }
        match sidebar {
            Some(host) => match self.sidebar.as_deref_mut() {
                Some(state) => state.host = host,
                None => self.sidebar = Some(Box::new(State { host, owner: None })),
            },
            None => {
                if let Some((id, _)) = self.sidebar.as_ref().and_then(|s| s.owner) {
                    self.withdraw_sidebar(id)?;
                }
                self.sidebar = None;
            }
        }
        let font = self.engine.viewport_sample().font;
        self.layout_sidebar(font)?;
        self.stale = true;
        if self.presented.is_none() {
            if let Some(revision) = self.unshown.take() {
                self.engine.acknowledge(self.acknowledgement(revision));
            }
        }
        self.settle()
    }

    pub fn has_custom_sidebar(&self) -> bool {
        self.companion.custom_sidebar().is_some()
    }

    /// The aside that is beside the page in the page's own window, and the width that it has there.
    pub fn sidebar_beside_page(&self) -> Option<(u32, u32)> {
        let pane = self.sidebar_host().filter(|pane| !pane.separated)?;
        Some((self.companion.custom_sidebar()?, pane.width))
    }

    pub(super) fn sidebar_host(&self) -> Option<SidebarHost> {
        self.sidebar.as_ref().map(|s| s.host)
    }

    fn withdraw_sidebar(&mut self, id: ContentOwnerId) -> Result<(), String> {
        match self.engine.update_owner(id, None) {
            // A removed aside may already have retired with its generation.
            Verdict::Accepted | Verdict::Idle | Verdict::StaleGeneration => Ok(()),
            other => Err(format!("cannot release sidebar {}: {other:?}", id.node)),
        }
    }

    fn sidebar_owner(&self) -> Option<ContentOwnerId> {
        let node = self.companion.custom_sidebar()?;
        let generation = self.snapshot.item(node)?.node.generation;
        Some(ContentOwnerId { node, generation })
    }

    pub(super) fn page_size(&self) -> (u32, u32) {
        let (width, height) = self.size;
        let pane = self.sidebar_host().filter(|_| self.has_custom_sidebar());
        (
            width.saturating_sub(pane.map_or(0, |p| p.width)).max(1),
            height,
        )
    }

    pub(super) fn frame_size(&self) -> (u32, u32) {
        if self.sidebar_host().is_some_and(|s| s.separated) {
            self.page_size()
        } else {
            self.size
        }
    }

    pub(super) fn layout_sidebar(&mut self, font: f32) -> Result<(), String> {
        let next = self.sidebar_host().and_then(|pane| {
            let owner = self.sidebar_owner()?;
            let height = if pane.height == 0 {
                self.size.1
            } else {
                pane.height
            };
            let sample = OwnerSample {
                width: pane.width as f32,
                height: height.max(1) as f32,
                ..Default::default()
            };
            Some((owner, sample))
        });
        let previous = self.sidebar.as_ref().and_then(|s| s.owner);
        if let Some((old, _)) = previous {
            if next.map(|(id, _)| id) != Some(old) {
                self.withdraw_sidebar(old)?;
            }
        }
        // Report against the published tree. Resizing the window can retire this
        // very owner before the next revision reveals its replacement.
        if previous != next {
            if let Some((id, sample)) = next {
                match self.engine.update_owner(id, Some(sample)) {
                    Verdict::Accepted | Verdict::Idle => {}
                    other => return Err(format!("cannot size sidebar {}: {other:?}", id.node)),
                }
            }
            if let Some(state) = self.sidebar.as_deref_mut() {
                state.owner = next;
            }
        }
        let page = Viewport {
            font,
            ..viewport(self.page_size())
        };
        match self.engine.resize_beside_sidebar(page, self.size.0 as f32) {
            Verdict::Accepted | Verdict::Idle => {}
            other => {
                return Err(format!(
                    "cannot resize the page beside the sidebar: {other:?}"
                ))
            }
        }
        Ok(())
    }

    /// Settle the new allocation before showing the revision that changed the owner.
    pub(super) fn sync_custom_sidebar(&mut self) -> Result<bool, String> {
        let Some(state) = self.sidebar.as_ref() else {
            return Ok(false);
        };
        let selected = self.sidebar_owner();
        if state.owner.map(|(id, _)| id) == selected {
            return Ok(false);
        }
        self.layout_sidebar(self.engine.viewport_sample().font)?;
        self.stale = true;
        Ok(true)
    }
}
