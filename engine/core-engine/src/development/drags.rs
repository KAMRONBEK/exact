//! What a drag in an authored test does to an element with `pan` and to a list whose rows move,
//! without a host's gesture recognizer.

use crate::carried::owned_text as carried_str;
use crate::*;
use alloc::vec::Vec;
use exact_core_plan::{
    literal_value,
    presentation::{open_pans, pan_start, PAN_STOP},
    vocab::StyleId,
    BindingKey,
};
use exact_plan::{EventKind, Value};
use exact_scene::ReorderDropPayload;

/// The farthest that a finger moves before some host starts a pan, in points: UIKit's distance,
/// which is the longest.
const SLOP: f64 = 10.;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether a finger on this element that moves `by` pans it on every host. A browser takes each
    /// direction that `touch-action` does not close, even where nothing scrolls.
    pub fn test_pans(&self, node: u32, by: [f64; 2]) -> bool {
        let Some((session, id)) = self.mounted_node(node).filter(|_| self.authored_test()) else {
            return false;
        };
        let site = session.node_site(id);
        let Some(site) = site.and_then(|site| self.plan.nodes.get(site.0 as usize)) else {
            return false;
        };
        let bindings = || {
            site.bindings
                .iter()
                .map(|binding| self.plan.binding(binding))
        };
        // A `gesture`, a place where a pan can start and a pan that is off are in the dataset.
        let pans = session.handler(id, EventKind::Pan).is_some();
        if !pans
            || bindings().any(|b| b.is_prop(PropId::Dataset))
            || self.visible_mount(id).is_none()
        {
            return false;
        }
        // The bits of `open_pans`: a finger that moves left scrolls the page right. Either axis
        // can win a drag that moves as far along both.
        let [across, down] = by.map(f64::abs);
        if across.hypot(down) <= SLOP {
            return false;
        }
        let mut ways = 0;
        if across >= down {
            ways |= if by[0] < 0. { 2 } else { 1 };
        }
        if down >= across {
            ways |= if by[1] < 0. { 8 } else { 4 };
        }
        const ALL: u32 = 15;
        let open = |binding| {
            let value = literal_value(&self.plan, &binding);
            match value.as_ref().and_then(Value::as_str) {
                Some("none") => 0,
                Some(words) => open_pans(words).unwrap_or(ALL),
                None => ALL,
            }
        };
        let page = bindings()
            .filter(|b| b.is_style(StyleId::TouchAction))
            .map(open)
            .reduce(|a, b| a | b)
            .unwrap_or(ALL);
        page & ways == 0
    }

    /// Whether this node keeps a finger on it from a `pan` around it.
    pub fn test_stops_pan(&self, node: u32) -> bool {
        self.mounted_node(node).is_some_and(|(session, id)| {
            let row = session.reader().get(id);
            let data = row.and_then(|row| carried_str(&row.properties, PropId::Dataset));
            data.is_some_and(|data| pan_start(&data, false) == PAN_STOP)
        })
    }

    /// The finger moves an element with `pan` and lifts at rest. `AppRefused` says that the pan left
    /// its element unable to take a finger, where hosts end the drag differently.
    pub(crate) fn authored_drag(
        &mut self,
        node: u32,
        by: [f64; 2],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.test_pans(node, by) {
            return Verdict::Dropped;
        }
        let (_, id) = self.mounted_node(node).expect("an element that pans");
        let moved = self.deliver_action_args(id, EventKind::Pan, &by.map(Value::Number), writes);
        // No lift reaches an element that the pan unmounted.
        let Some((session, id)) = self
            .mounted_node(node)
            .filter(|_| moved == Verdict::Accepted)
        else {
            return moved;
        };
        let hears = |kind| session.handler(id, kind).is_some();
        let lifts = hears(EventKind::Panrelease);
        if (lifts || hears(EventKind::Pancancel)) && self.focusable_mount(id).is_none() {
            return Verdict::AppRefused;
        }
        if !lifts {
            return moved;
        }
        let still = [0.; 2].map(Value::Number);
        self.deliver_action_args(id, EventKind::Panrelease, &still, writes)
    }

    /// A grip moves its row to the place of another.
    pub(crate) fn authored_drop(
        &mut self,
        grip: u32,
        onto: u32,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.authored_test() {
            return Verdict::AppRefused;
        }
        let drop = self.test_drop(grip, onto);
        let drop = drop.and_then(|(list, mount, drop)| self.prepare_drop(list, mount, drop));
        drop.map_or(Verdict::Dropped, |(id, args)| {
            self.deliver_action_args(id, EventKind::Reorderdrop, &args, writes)
        })
    }

    /// Whether a `reorderFor` handle, also a disabled one, holds this node. Another kind of drag can
    /// start on anything else.
    pub fn test_in_grip(&self, node: u32) -> bool {
        self.mounted_node(node).is_some_and(|(session, id)| {
            let reader = session.reader();
            let names = |slot| {
                let row = reader.get(slot);
                row.is_some_and(|row| carried_str(&row.properties, PropId::ReorderFor).is_some())
            };
            reader.ancestor(id, names).is_some()
        })
    }

    /// The list that the row lands in, the generation of its mount and what moves.
    fn test_drop(&self, grip: u32, onto: u32) -> Option<(u32, u32, ReorderDropPayload)> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let shown = |node| {
            reader
                .resolve(node)
                .filter(|&id| self.visible_mount(id).is_some())
        };
        let (grip, from_list_id) = crate::reorder::enabled_grip(&reader, shown(grip)?)?;
        let onto = shown(onto)?;
        let source = reader.ancestor(grip, |slot| {
            (reader.get(slot)).is_some_and(|row| crate::reorder::named(&row, &from_list_id))
        })?;
        let target = reader.ancestor(onto, |slot| {
            session.handler(slot, EventKind::Reorderdrop).is_some()
        })?;
        let list = reader.get(target)?;
        let to_list_id = list
            .properties
            .string(StringProperty::Id)?
            .with_str(|id| String::from(id));
        let core = session.style_reader();
        let rows = |list, id: &str| {
            let (_, site) = self.view.sites.site(session.core(), list)?;
            crate::reorder::rows(&core, &reader, list, site.declaration, id)
        };
        let holding = |rows: &[(SlotId, String)], inner| {
            let row = reader.ancestor(inner, |slot| rows.iter().any(|row| row.0 == slot))?;
            rows.iter().position(|(at, _)| *at == row)
        };
        let (from, to) = (rows(source, &from_list_id)?, rows(target, &to_list_id)?);
        let (at, place) = (holding(&from, grip)?, holding(&to, onto)?);
        // A row that moves down lands after the row whose place it takes.
        let before_key = if source == target && at < place {
            // A windowed list also has rows after its last mounted one.
            match session.list_row_after(target, &format!("s:{}", to[place].1)) {
                Some(next) => Some(next.strip_prefix("s:")?.into()),
                None => to.get(place + 1).map(|row| row.1.clone()),
            }
        } else {
            Some(to[place].1.clone())
        };
        let drop = ReorderDropPayload {
            item_key: from[at].1.clone(),
            copy: false,
            before_key,
            from_list_id,
            to_list_id,
        };
        let mount = core.list_generation(target);
        Some((list.number, mount.unwrap_or(list.mount_generation), drop))
    }
}
