//! Pull to refresh, for a host that follows the pull itself in the engine's process.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether a pull of this scroller runs an action now, and whether its `refreshing` is true.
    pub fn pull_state(&self, node: u32) -> PullState {
        let Some((session, id)) = self.mounted_node(node) else {
            return PullState::default();
        };
        let row = session.reader().get(id);
        let busy = row.is_some_and(|r| r.properties.flag(PropId::Refreshing as u16) == Some(true));
        PullState {
            busy,
            pulls: !busy
                && session.handler(id, EventKind::Refresh).is_some()
                && !self.covers(id, node),
        }
    }

    /// The state of each scroller in the scene, in the order of the scene.
    pub fn pull_states(&self, scene: &exact_scene::Snapshot) -> Vec<(u32, PullState)> {
        let ports = scene.rows::<exact_scene::ClipRect>();
        let ports = ports.values().map(|(port, _)| port.node);
        ports.map(|node| (node, self.pull_state(node))).collect()
    }

    /// Run the `refresh` action of a scroller once. One that is already refreshing drops it.
    pub fn terminal_refresh(&mut self, node: u32) -> Result<(), String> {
        match self.pull_state(node).pulls {
            true => self.companion_event(node, EventKind::Refresh, None),
            false => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PullState {
    pub pulls: bool,
    pub busy: bool,
}
