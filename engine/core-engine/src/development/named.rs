//! Accessible names in authored tests.
use super::{CoreEngine, DataPath, EventKind};
use exact_scene::{state, Authored};

fn hidden(scene: &exact_scene::Snapshot, node: u32) -> bool {
    std::iter::successors(Some(node), |&n| scene.parent(n))
        .filter_map(|n| scene.row::<Authored>(n))
        .any(|(role, _)| role.state & state::HIDDEN != 0)
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Read the scene's name even when a control is disabled or has no press action.
    pub fn control_name(&self, node: u32) -> Result<Option<String>, String> {
        let (session, scene) = self.read_scene()?;
        if hidden(&scene, node) || scene.inert(node) {
            return Ok(None);
        }
        let reader = session.reader();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let Some(id) = reader
            .resolve(node)
            .filter(|&id| self.shown_mount(&reader, &shown, id).is_some())
        else {
            return Ok(None);
        };
        if let Some(name) = self.view_name(id, &scene, node) {
            return Ok(Some(name));
        }
        Ok(scene
            .role(node)
            .filter(|role| role.control())
            .and_then(|_| scene.name(node)))
    }

    /// The controls with this accessible name that a person could press now, in reading
    /// order. A press comes from the scene, an explicit handler or a view fixture.
    /// The control is displayed on a visible route,
    /// as a wake holder must be, on the surface the open dialog and the menus leave, and
    /// outside what `inert` or a cover keeps from input. A disabled control is among them:
    /// the press on one is the engine's to refuse.
    pub fn named_controls(&self, name: &str) -> Result<Vec<u32>, String> {
        let (session, scene) = self.read_scene()?;
        let reader = session.reader();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let order = scene.reading_order().into_iter();
        let named = order.filter_map(|node| {
            if name.is_empty() || scene.inert(node) {
                return None;
            }
            let id = reader.resolve(node)?;
            let label = self
                .view_name(id, &scene, node)
                .or_else(|| scene.name(node))?;
            if label != name || hidden(&scene, node) {
                return None;
            }
            let flags = scene.item(node)?.node.flags;
            let pressable = flags & exact_scene::flag::PRESSABLE != 0
                || session.handler(id, EventKind::Press).is_some()
                || self.view_binding(id, EventKind::Press).is_some();
            (pressable && self.shown_mount(&reader, &shown, id).is_some()).then_some(node)
        });
        Ok(named.collect())
    }
}
