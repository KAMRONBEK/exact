//! What a recognized gesture, a reorder or a hover tells the app.
use super::*;

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub fn reorders(&self) -> Vec<exact_core_engine::ReorderPart> {
        self.engine.terminal_reorders()
    }

    pub fn gesture(
        &mut self,
        node: u32,
        generation: u32,
        kind: exact_motion::gesture::GestureCommitKind,
    ) -> Result<(), String> {
        use exact_motion::gesture::GestureCommitKind::*;
        if !kind.is_valid() {
            return Ok(());
        }
        if self.companion.nodes.get(&node).is_some_and(|m| {
            (m.has_gesture || matches!(kind, ReorderDrop(_))) && !m.pointer_ignored
        }) && self.snapshot().item(node).is_some_and(|n| {
            n.node.generation == generation && n.node.flags & exact_scene::flag::DISABLED == 0
        }) && !self.inert(node)
        {
            if matches!(kind, ReorderDrop(_)) {
                self.engine
                    .terminal_reorder(node, generation, &kind.format_payload())?;
                return self.settle();
            }
            use exact_plan::{EventKind as Event, Value::Number};
            let (event, args): (_, &[exact_plan::Value]) = match kind {
                SwipeLeft => (Event::Swipeleft, &[]),
                SwipeRight => (Event::Swiperight, &[]),
                DoubleTap { x, y } => (
                    Event::Dblclick,
                    &[exact_plan::Value::record(vec![Number(x), Number(y)])],
                ),
                TransformRelease {
                    x,
                    y,
                    scale,
                    vx,
                    vy,
                    vscale,
                } if [x, y, scale].iter().all(|&a| (a as f32).is_finite()) && scale as f32 > 0. => {
                    (
                        Event::Transformrelease,
                        &[x, y, scale, vx, vy, vscale].map(Number),
                    )
                }
                LongPress => (Event::Longpress, &[]),
                PanRelease {
                    vx,
                    vy,
                    dx,
                    dy,
                    clause,
                } => {
                    let e = [dx, dy, clause.into()].map(Number).to_vec();
                    let e = exact_plan::Value::record(e);
                    (Event::Panrelease, &[Number(vx), Number(vy), e])
                }
                HeightRelease { height, velocity } => {
                    (Event::Heightrelease, &[Number(height), Number(velocity)])
                }
                DetentRelease { target, velocity } if (target as f32).is_finite() => {
                    (Event::Detentrelease, &[Number(target), Number(velocity)])
                }
                _ => return Ok(()),
            };
            self.engine.terminal_gesture(node, event, args)?;
            self.settle()?;
        }
        Ok(())
    }

    pub fn hover(
        &mut self,
        node: u32,
        bounds: Option<[f32; 4]>,
        mouse: Option<&exact_engine_api::Crossing>,
    ) -> Result<(), String> {
        if self.companion.nodes.get(&node).is_some_and(|m| m.has_hover)
            && (bounds.is_none() || !self.inert(node))
        {
            self.engine.terminal_hover(node, bounds, mouse)?;
            self.settle()?;
        }
        Ok(())
    }
}
