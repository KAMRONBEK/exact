//! A test's request for a context menu: where it lands, what hears it, and its record.
use super::menus::names_menu;
use super::*;
use exact_core::scene_delta::TextNode;
use exact_engine_api::{MenuAt, MenuRequest, MouseRelease, PointerType};
use exact_scene::points::Points;

/// Why a person could not ask for a menu there.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuMiss {
    /// A key needs an element that can have the focus.
    Unfocusable,
    /// The point is below or to the right of the window.
    Outside,
    /// Another element takes the pointer there, or a box clips the point away.
    Covered,
    /// The test ignores a style that can move the element.
    Unmeasured(String),
}

/// A place in the window, and the innermost element there, if it is in the one that was asked.
struct Asked {
    client: [f64; 2],
    hit: Option<SlotId>,
    outside: bool,
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether a test can ask for the menu of `node` at this place, or `false` if the input itself
    /// refuses the element. The first ask, before the test has `scrolled` to the node, is only
    /// about the place.
    pub fn menu_reach(&self, node: u32, at: MenuAt, scrolled: bool) -> Result<bool, MenuMiss> {
        // The input reports an element that is not there.
        let Some((session, id)) = self.mounted_node(node) else {
            return Ok(false);
        };
        let reader = session.reader();
        if self.slot_inert(&reader, id)
            || self.view.slot_disabled(&reader, id)
            || self.aria_disabled(&reader, id)
            || self.visible_mount(id).is_none()
        {
            return Ok(false);
        }
        let key = at == MenuAt::Keyboard;
        let id = if key && scrolled {
            self.key_owner(id).ok_or(MenuMiss::Unfocusable)?
        } else {
            id
        };
        let hit = self.menu_hit(id, at);
        let owners = self.menu_owners(hit);
        let record = owners.0.is_some_and(|heard| self.takes_menu_record(heard));
        // The place matters to an action that reads it, and to a step that names it.
        let exact = record || matches!(at, MenuAt::Point(_));
        // A style that moves the content of the element also changes what a click lands on.
        let unmeasured = reader
            .number(hit)
            .and_then(|hit| self.unmeasured_place(hit, !key));
        let sure = unmeasured.is_none();
        if let Some(why) = unmeasured.filter(|_| exact || owners != self.menu_owners(id)) {
            return Err(MenuMiss::Unmeasured(why));
        }
        // The test scrolls to the element before the key moves the focus.
        let at = if key && !scrolled { MenuAt::Middle } else { at };
        let Some(asked) = self.menu_place(id, at) else {
            return if exact {
                Err(MenuMiss::Covered)
            } else {
                Ok(true)
            };
        };
        if asked.outside {
            return if exact || !scrolled {
                Err(MenuMiss::Outside)
            } else {
                Ok(true)
            };
        }
        // A key reaches an element that another one covers.
        let reached = asked.hit.is_some() || scrolled && (key || !sure);
        reached.then_some(true).ok_or(MenuMiss::Covered)
    }

    /// The element that a key for `id` goes to: the one in it that has the focus, or itself.
    pub(super) fn key_owner(&self, id: SlotId) -> Option<SlotId> {
        let reader = self.session.as_ref()?.reader();
        let focused = self.authored_focus();
        let focused = focused.and_then(|node| self.view.numbers.resolve(&reader, node));
        focused
            .filter(|&at| reader.ancestor(at, |slot| slot == id).is_some())
            .or_else(|| self.focus_mount(id).map(|_| id))
    }

    fn takes_menu_record(&self, id: SlotId) -> bool {
        let session = self.session.as_ref();
        let handler = session.and_then(|s| s.handler_row(id, EventKind::Contextmenu));
        handler.is_some_and(|h| self.plan.action(h.action).params.len > h.args.len)
    }

    /// The top left corner of an element in the window and its size. Like a browser, this takes
    /// the upright box around an element that is turned or scaled.
    fn shown_box(&self, points: &Points, row: &TextNode) -> Option<[[f64; 2]; 2]> {
        let [_, _, width, height] = row.frame().map(f64::from);
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for corner in [[0., 0.], [width, 0.], [0., height], [width, height]] {
            let corner = points.placed(row.number, corner)?;
            for i in 0..2 {
                low[i] = low[i].min(corner[i]);
                high[i] = high[i].max(corner[i]);
            }
        }
        Some([low, [high[0] - low[0], high[1] - low[1]]])
    }

    fn menu_place(&self, id: SlotId, at: MenuAt) -> Option<Asked> {
        let reader = self.session.as_ref()?.reader();
        let points = self.points()?;
        let [corner, size] = self.shown_box(&points, &reader.get(id)?)?;
        let window = self.viewport_sample();
        let window = [window.width, window.height].map(f64::from);
        let client = [0, 1].map(|i| match at {
            MenuAt::Point(point) => corner[i] + point[i],
            MenuAt::Middle => corner[i] + size[i] / 2.,
            // Chromium takes the middle of the part that the window shows.
            MenuAt::Keyboard => (corner[i].max(0.) + corner[i] + size[i]) / 2.,
        });
        // To focus an element that ends outside the window, a browser scrolls the page.
        let outside = (0..2).any(|i| {
            client[i] >= window[i] || at == MenuAt::Keyboard && corner[i] + size[i] > window[i]
        });
        // No page scrolls back past its start.
        let hit = Some(client).filter(|at| at.iter().all(|&v| v >= 0.));
        let hit = hit.and_then(|at| points.hit(at));
        let hit = hit.and_then(|hit| self.view.numbers.resolve(&reader, hit));
        let hit = hit.filter(|&hit| reader.ancestor(hit, |slot| slot == id).is_some());
        // A browser rounds the place of a click down to whole pixels.
        let client = client.map(f64::floor);
        Some(Asked {
            client,
            hit,
            outside,
        })
    }

    /// The innermost element that is asked. A key asks the element that has the focus or gets it,
    /// and a click that misses asks `id` itself.
    pub(super) fn menu_hit(&self, id: SlotId, at: MenuAt) -> SlotId {
        if at == MenuAt::Keyboard {
            return self.key_owner(id).unwrap_or(id);
        }
        let asked = self.menu_place(id, at);
        asked.and_then(|asked| asked.hit).unwrap_or(id)
    }

    /// The closest element with a `contextmenu` action, and the closest one that names a menu.
    pub(super) fn menu_owners(&self, hit: SlotId) -> (Option<SlotId>, Option<SlotId>) {
        let Some(session) = self.session.as_ref() else {
            return (None, None);
        };
        let reader = session.reader();
        let near = |wants: &dyn Fn(&TextNode) -> bool| {
            reader.ancestor(hit, |slot| reader.get(slot).is_some_and(|row| wants(&row)))
        };
        (
            near(&|row| session.handler(row.id, EventKind::Contextmenu).is_some()),
            near(&|row| names_menu(&row.properties)),
        )
    }

    /// Run the action that hears the request, then open the menu that it is for.
    pub(super) fn authored_menu(
        &mut self,
        id: SlotId,
        at: MenuAt,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let kind = EventKind::Contextmenu;
        let mut id = id;
        if at == MenuAt::Keyboard {
            let Some(owner) = self.key_owner(id) else {
                return Some(Verdict::Dropped);
            };
            id = owner;
            // A person would reach it with Tab.
            let mount = self.focus_mount(id)?;
            let verdict = self.transfer_focus(Some(mount), writes);
            if verdict != Verdict::Accepted {
                return Some(verdict);
            }
            // A `blur` or `focus` action can take the element away.
            if self.focus_mount(id) != Some(mount) {
                return Some(Verdict::Dropped);
            }
        }
        let reader = self.session.as_ref()?.reader();
        let hit = self.menu_hit(id, at);
        let (heard, owner) = self.menu_owners(hit);
        let menu = match owner {
            Some(owner) => {
                let root = self.context_root(&reader, owner)?;
                if self.slot_inert(&reader, root.id) {
                    return Some(Verdict::Dropped);
                }
                Some((owner, root))
            }
            None => None,
        };
        if let Some(heard) = heard {
            let record = if self.takes_menu_record(heard) {
                match self.authored_menu_record(id, heard, hit, at) {
                    Some(record) => vec![record],
                    None => return Some(Verdict::Dropped),
                }
            } else {
                Vec::new()
            };
            let verdict = self.deliver_action_args(heard, kind, &record, writes);
            if verdict != Verdict::Accepted {
                return Some(verdict);
            }
        } else if menu.is_none() {
            return Some(Verdict::CommitRefused);
        }
        let dev = self.inspect.dev.as_mut().expect("authored test");
        dev.tracks_context = true;
        Some(match menu {
            Some((owner, root)) => self.show_popover(&root, Some(owner), true, writes),
            None => {
                let closed = self.close_popovers(&[Some(hit)], (hit, u32::MAX));
                self.send_toggles(closed, writes)
            }
        })
    }

    /// The `PointerEvent` that a right click or a menu key gives in a browser on Linux, where the
    /// menu is asked for while the button is down.
    fn authored_menu_record(
        &self,
        id: SlotId,
        heard: SlotId,
        hit: SlotId,
        at: MenuAt,
    ) -> Option<Value> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let asked = self.menu_place(id, at)?;
        let client = asked.client;
        let [corner, _] = self.shown_box(&self.points()?, &reader.get(heard)?)?;
        let edge = Self::styled_edge(session, Some(heard));
        let offset = [0, 1].map(|i| client[i] - corner[i] - edge[i]);
        let key = at == MenuAt::Keyboard;
        let request = MenuRequest {
            at: MouseRelease {
                client: client.map(|v| v as f32),
                border: None,
                modifiers: 0,
                detail: 1,
            },
            pointer: PointerType::Mouse,
            buttons: if key { 0 } else { 2 },
            focus: key.then_some(reader.number(id)?),
        };
        Some(self.menu_event(&request, offset, || Some(hit)))
    }
}
