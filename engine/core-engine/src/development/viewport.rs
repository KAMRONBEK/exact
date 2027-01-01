//! The presentation work owed by an authored test without a native view.
use super::*;
use core::cmp::Ordering;
use exact_core::style_ir::literal::scroll_snap_type_axes;
use exact_core_plan::{
    native_tables::scroll_edges, presentation::may_drag_along, range_input, BindingKey,
};
use exact_plan::Value;

#[derive(Clone, Default)]
pub(super) struct Sizes {
    epoch: Option<u64>,
    reported: BTreeMap<Mount, [f64; 2]>,
    /// Whether each text that listens is cut.
    cut: BTreeMap<Mount, bool>,
}

impl DevState {
    pub(crate) fn page_regions<const DATA: bool, const SELECT: u32>(
        &self,
        session: &Session<DATA, SELECT>,
        mut slot: SlotId,
    ) -> Option<Rc<[exact_core_plan::ReservedRegion]>> {
        if self.regions.is_empty() {
            return None;
        }
        let reader = session.reader();
        loop {
            let row = reader.get(slot)?;
            if row
                .properties
                .string(StringProperty::NavigationKey)
                .is_some()
            {
                return self
                    .regions
                    .get(&mount(&row, &session.style_reader()))
                    .cloned();
            }
            slot = row.layout?.parent?;
        }
    }
}

fn reserved_region(row: &str) -> Option<exact_core_plan::ReservedRegion> {
    let mut words = row.split_whitespace();
    let id = words.next()?.parse().ok()?;
    let kind = match words.next()? {
        "division" => 0,
        "occlusion" => 1,
        _ => return None,
    };
    let active = match words.next()? {
        "inactive" => 0,
        "active" => 1,
        _ => return None,
    };
    let mut frame = [0.; 4];
    let mut margins = [0.; 4];
    for point in &mut frame {
        *point = words.next()?.parse().ok()?;
    }
    if words.clone().next().is_some() {
        for point in &mut margins {
            *point = words.next()?.parse().ok()?;
        }
    }
    words
        .next()
        .is_none()
        .then_some(exact_core_plan::ReservedRegion {
            id,
            kind,
            active,
            frame,
            margins,
        })
}

fn aligned(
    current: f64,
    span: f32,
    [low, high]: [f64; 2],
    [before, after]: [f64; 2],
    align: u8,
) -> f64 {
    let span = f64::from(span);
    // As on the native hosts, reduce both clearances proportionally if they cannot fit.
    let spare = (span - (high - low)).max(0.);
    let scale = if before + after > spare {
        spare / (before + after)
    } else {
        1.
    };
    let start = low - before * scale;
    let end = high + after * scale - span;
    match align {
        0 => start,
        1 => (start + end) / 2.,
        2 => end,
        // Chromium's alignment for the focus: the middle if nothing of the element shows.
        4 if high <= current || low >= current + span => (start + end) / 2.,
        _ => current.clamp(start.min(end), start.max(end)),
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn test_reserved_regions(&mut self, target: &str, value: &str) -> Verdict {
        let page = || {
            let slot = self.test_target(target)?;
            let session = self.session.as_ref()?;
            let reader = session.reader();
            let row = reader.get(slot)?;
            row.layout?.parent?;
            row.properties.string(StringProperty::NavigationKey)?;
            Some(mount(&row, &session.style_reader()))
        };
        let Some(key) = page() else {
            return Verdict::InvalidOwner;
        };
        let regions = match value {
            "absent" => None,
            "empty" => Some(Vec::new()),
            _ => {
                let Some(rows) = value
                    .split(',')
                    .map(reserved_region)
                    .collect::<Option<Vec<_>>>()
                else {
                    return Verdict::AppRefused;
                };
                Some(rows)
            }
        };
        if !regions
            .as_deref()
            .is_none_or(exact_core_plan::ReservedRegion::valid_list)
        {
            return Verdict::AppRefused;
        }
        if !self
            .session
            .as_ref()
            .is_some_and(Session::reads_native_chain)
        {
            return Verdict::Idle;
        }
        let Some(dev) = self.inspect.dev.as_mut() else {
            return Verdict::AppRefused;
        };
        if dev.regions.get(&key).map(Rc::as_ref) == regions.as_deref() {
            return Verdict::Idle;
        }
        if let Some(rows) = regions {
            dev.regions.insert(key, rows.into());
        } else {
            dev.regions.remove(&key);
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }

    /// An authored engine leaves editor and window focus requests in action
    /// order. Window opens, including links, have already become intents.
    pub fn unpresented_command(&self) -> Option<&str> {
        let session = self.session.as_ref().filter(|_| self.authored_test())?;
        for (name, args) in session.commands() {
            match name.as_str() {
                "focus" if args.is_empty() => return Some("focus()"),
                "format" => return Some("format"),
                method @ ("setSelectionRange" | "setRangeText") => return Some(method),
                _ => {}
            }
        }
        self.window.intents.iter().find_map(|intent| match intent {
            WindowIntent::Open { .. } => Some("openWindow"),
            WindowIntent::Close { .. } => None,
        })
    }

    /// The last text that an authored test's actions put on the clipboard. No host takes it.
    pub fn copied_text(&self) -> Option<&str> {
        let session = self.session.as_ref().filter(|_| self.authored_test())?;
        let copy = |name: &str| exact_core_plan::clipboard_command(&self.plan, name);
        let (name, args) = session.commands().iter().rfind(|(name, _)| copy(name))?;
        crate::data::clipboard_text(&self.plan, name, args)
    }

    /// Resize, scroll and focus handlers can mount more listeners. Settle their
    /// writes and outgoing work before recording the turn so they replay together.
    pub(crate) fn present_authored(
        &mut self,
        verdict: Verdict,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if verdict != Verdict::Accepted || self.session.is_none() || !self.authored_test() {
            return verdict;
        }
        let refusal = self.settle_authored(writes).err();
        refusal.unwrap_or(Verdict::Accepted)
    }

    fn settle_authored(&mut self, writes: &mut Vec<Write>) -> Result<(), Verdict> {
        let mut image_rounds = 0;
        let mut followed = Vec::new();
        // Allow even a chain that mounts one listener at each level. A cyclic
        // size binding must fail the test instead of hanging the test worker.
        for _ in 0..=exact_core::layout_seam::MAX_LAYOUT_DEPTH {
            if self.run_close_actions(writes) {
                continue;
            }
            self.settle_offline_images(writes, &mut image_rounds)?;
            self.reveal_rows(&mut followed);
            self.forget_removed_dialogs();
            if let Some(mut sizes) = self.inspect.dev.as_mut().unwrap().sizes.take() {
                let resized = self.resize_listeners(&mut sizes, writes);
                self.inspect.dev.as_mut().unwrap().sizes = Some(sizes);
                if resized? {
                    continue;
                }
            }
            let session = self.session.as_mut().expect("open test");
            let commands = session.drain_command_overloads(|name, n| {
                name == "scrollIntoView" && n == 4 || name.starts_with(exact_plan::REVEAL_THEN)
            });
            if commands.is_empty()
                && followed.is_empty()
                && !self.settle_popovers(writes)?
                && !self.settle_focus(writes)?
            {
                self.hold_captures();
                #[cfg(exact_motion_results)]
                self.play_motions();
                return Ok(());
            }
            self.reveal_elements(commands, &mut followed, writes)?;
        }
        self.log.refused.push((
            self.recorded(),
            refusal::Reason::Named("resize, scroll, focus and close handlers did not settle"),
        ));
        Err(Verdict::AppRefused)
    }

    fn hold_captures(&mut self) {
        let commands = self
            .session
            .as_mut()
            .unwrap()
            .drain_named_commands("captureScreenshot");
        for args in commands {
            let Some((id, args)) = args.split_first() else {
                continue;
            };
            let (Some(id), Some(capture)) = (id.as_str(), CanvasCapture::new(args)) else {
                continue;
            };
            let Some(target) = self.command_targets().remove(id) else {
                continue;
            };
            let Some(generation) = self.slot_generation(target.slot) else {
                continue;
            };
            self.inspect.dev.as_mut().unwrap().captures.push((
                (target.slot, generation),
                id.into(),
                capture,
            ));
        }
    }

    pub(crate) fn authored_capture(
        &mut self,
        reply: &exact_engine_api::CaptureReply,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.authored_test() {
            return Verdict::AppRefused;
        }
        let session = self.session.as_ref().unwrap();
        // Compared as numbers, because an app's arithmetic can give -0.
        let clip = reply.clip.map(|rect| rect.map(|side| side as f32));
        let captures = &self.inspect.dev.as_ref().unwrap().captures;
        let Some(index) = captures
            .iter()
            .position(|((slot, generation), id, capture)| {
                *id == reply.id
                    && capture.path == reply.path
                    && capture.clip.map(|rect| rect.map(f32::from_bits)) == clip
                    && self.slot_generation(*slot) == Some(*generation)
                    && session.handler(*slot, EventKind::Capture).is_some()
            })
        else {
            return Verdict::Dropped;
        };
        let ((slot, _), _, capture) = self.inspect.dev.as_mut().unwrap().captures.remove(index);
        let record = crate::canvas_capture::frame_capture(
            &capture.path,
            reply.width,
            reply.height,
            &reply.error,
            &reply.message,
        );
        self.deliver_action(slot, EventKind::Capture, Some(record), writes)
    }

    fn resize_listeners(
        &mut self,
        sizes: &mut Sizes,
        writes: &mut Vec<Write>,
    ) -> Result<bool, Verdict> {
        let session = self.session.as_ref().unwrap();
        if sizes.epoch == Some(session.core().scene_base().head) {
            return Ok(false);
        }
        let reader = session.reader();
        let core = session.core();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let mut next = BTreeMap::new();
        let mut cuts = BTreeMap::new();
        let mut changes = Vec::new();
        for (row, _) in reader.preorder(&self.view.sites.roots).flatten() {
            let id = row.id;
            let handler = session.handler_row(id, EventKind::Resize);
            let tells = session.handler(id, EventKind::Truncationchange).is_some();
            if handler.is_none() && !tells {
                continue;
            }
            let displayed = self
                .judge_wake(&reader, &shown, id)
                .is_some_and(|r| r.eligible);
            let target = mount(&row, &session.style_reader());
            if tells {
                let cut = displayed && core.layout_driver().is_some_and(|d| d.cuts_text(id));
                cuts.insert(target, cut);
                if sizes.cut.get(&target) != Some(&cut) {
                    let args = vec![Value::Bool(cut)];
                    changes.push((target, row.number, EventKind::Truncationchange, args));
                }
            }
            let Some(handler) = handler.filter(|_| displayed) else {
                continue;
            };
            let [_, _, width, height] = row.frame().map(f64::from);
            let [t, r, b, l] = core
                .layout_driver()
                .map(|d| d.scroll_padding(id).0)
                .unwrap_or_default()
                .map(|v| f64::from(v) / 64.);
            let [bt, br, bb, bl] = reader
                .extended(id)
                .unwrap_or_default()
                .border
                .widths
                .map(|bits| f64::from(f32::from_bits(bits)));
            let w = (width - l - r - bl - br).max(0.);
            let h = (height - t - b - bt - bb).max(0.);
            let size = [w, h];
            next.insert(target, size);
            if sizes.reported.get(&target) == Some(&size) {
                continue;
            }
            let mut args = vec![Value::Number(w), Value::Number(h)];
            let params = self.plan.action(handler.action).params.len;
            if params.checked_sub(handler.args.len) == Some(3) {
                args.push(Value::record(
                    [l, t, w, h, t, l + w, t + h, l].map(Value::Number).into(),
                ));
            }
            changes.push((target, row.number, EventKind::Resize, args));
        }
        sizes.epoch = Some(reader.epoch());
        sizes.reported = next;
        sizes.cut = cuts;
        let changed = !changes.is_empty();
        for ((id, generation), node, event, args) in changes {
            // An earlier listener can remove or replace a later one.
            let session = self.session.as_ref().unwrap();
            if session.shown_target(&self.view.numbers, node, generation) != Some(id) {
                continue;
            }
            let verdict = self.deliver_action_args(id, event, &args, writes);
            if verdict != Verdict::Accepted {
                return Err(verdict);
            }
        }
        Ok(changed)
    }

    /// The scrollers that a reveal moved, or `None` for a target that is not shown.
    pub(super) fn reveal_element(
        &mut self,
        args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Result<Option<Vec<SlotId>>, Verdict> {
        let [name, block, inline, _] = args else {
            return Err(Verdict::AppRefused);
        };
        let name = name.as_str().ok_or(Verdict::AppRefused)?;
        let [block, inline] = crate::host_commands::alignment(block, inline);
        let session = self.session.as_ref().unwrap();
        let reader = session.reader();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let target = reader
            .preorder(&self.view.sites.roots)
            .flatten()
            .find(|(row, _)| {
                row.properties
                    .string(StringProperty::Id)
                    .is_some_and(|id| id == name)
                    && self.shown_mount(&reader, &shown, row.id).is_some()
            });
        let Some((row, _)) = target else {
            return Ok(None);
        };
        self.reveal_mount(row.id, block, inline, writes).map(Some)
    }

    /// The axis along which a plain drag scrolls this box, or `None` if a finger does not scroll it.
    pub fn test_scroll_horizontal(&self, node: u32) -> Option<bool> {
        let (session, id) = self.mounted_node(node).filter(|_| self.authored_test())?;
        let style = session.core().computed_style(id)?;
        let horizontal = Self::scroll_axis_x(session, id, || true);
        // Any other box scrolls by its `overflow`, once its content is larger.
        if !session.core().is_scroller(id) {
            let port = session.core().scroll_port(id)?;
            // Layout places a row from the right edge of such a box, which its offsets do not count from.
            let right = horizontal && style.scrolls_left();
            if right || port.horizontal_maximum.max(port.maximum) <= 0. {
                return None;
            }
        }
        style.scrollable_axes(session.core().is_scroller(id))[usize::from(!horizontal)]
            .then_some(horizontal)
    }

    /// Whether a test's drag scrolls this node: a `scroll`, a `list` or a box whose `overflow`
    /// scrolls.
    pub(crate) fn test_scrolls(&self, node: u32) -> bool {
        self.test_scroll_horizontal(node).is_some()
    }

    /// How far a finger that moves this far drags the content, or `None` if it leaves it in place
    /// or only a host can tell.
    pub fn test_scroll_by(&self, node: u32, by: [f64; 2]) -> Option<[f64; 2]> {
        let main = usize::from(!self.test_scroll_horizontal(node)?);
        let mut by = by.map(|by| if by.is_finite() { by } else { 0. });
        let cross = self.test_scrolls_across(node, main == 0);
        if by[1 - main] != 0. {
            let (session, id) = self.mounted_node(node)?;
            if cross && session.core().computed_style(id)?.scrolls_left() {
                return None;
            }
            if !cross {
                by[1 - main] = 0.;
            }
        }
        (by != [0.; 2]).then_some(by)
    }

    /// Whether a scroller has content to scroll to beside the axis `horizontal` along which it
    /// scrolls.
    fn test_scrolls_across(&self, node: u32, horizontal: bool) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let core = session.core();
        let Some((style, port)) = core.computed_style(id).zip(core.scroll_port(id)) else {
            return false;
        };
        if session.observed_window_position(id).is_some() {
            return false;
        }
        let range = if horizontal {
            Self::authored_bottom(session, id, port.maximum).1
        } else {
            port.horizontal_maximum
        };
        range > 0. && style.scrollable_axes(core.is_scroller(id))[usize::from(horizontal)]
    }

    /// Whether a finger on this node touches it, and not what lies behind.
    pub fn test_takes_finger(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let reader = session.reader();
        let mut passes = false;
        reader.ancestor(id, |slot| {
            let style = session.core().computed_style(slot);
            let own = style.and_then(|style| style.interactive());
            passes = own == Some(false);
            own.is_some()
        });
        !passes && self.visible_mount(id).is_some() && !self.slot_inert(&reader, id)
    }

    /// Whether this node answers a drag `by` this far that crosses it. `depth` orders it against
    /// the box to scroll: a node outside the box only hears events.
    pub fn test_answers_drag(&self, node: u32, by: [f64; 2], depth: Ordering) -> bool {
        let axis = |horizontal| self.answers_drag_along(node, horizontal, depth);
        by[0] != 0. && axis(true) || by[1] != 0. && axis(false)
    }

    fn answers_drag_along(&self, node: u32, horizontal: bool, depth: Ordering) -> bool {
        use exact_core_plan::vocab::{NodeType, StyleId};
        let Some((session, id)) = self.mounted_node(node) else {
            return true;
        };
        let hears = |events: &[EventKind]| events.iter().any(|&e| session.handler(id, e).is_some());
        if hears(&[
            EventKind::Pointerdown,
            EventKind::Pointermove,
            EventKind::Pointerup,
            EventKind::Pointercancel,
            EventKind::Pan,
            EventKind::Panrelease,
            EventKind::Pancancel,
            EventKind::Refresh,
            EventKind::Scrolldragstart,
            EventKind::Scrolldragend,
            EventKind::Scrollsnapchange,
        ]) || horizontal
            && hears(&[
                EventKind::Swipeleft,
                EventKind::Swiperight,
                EventKind::Historyswipe,
            ])
        {
            return true;
        }
        if depth == Ordering::Less {
            return false;
        }
        // A windowed list also mounts nodes of its own, which the plan does not have.
        let site = session.node_site(id);
        let Some(site) = site.and_then(|site| self.plan.nodes.get(site.0 as usize)) else {
            return false;
        };
        let bound = site.bindings.iter().any(|binding| {
            let binding = self.plan.binding(binding);
            binding.is_style(StyleId::TouchAction)
                || [
                    PropId::KeyboardDismissMode,
                    PropId::ReorderFor,
                    PropId::HeightDragFor,
                    PropId::TransformDragFor,
                ]
                .iter()
                .any(|&prop| binding.is_prop(prop))
        });
        let kind = NodeType::from_wire(site.node_type);
        let takes_all = matches!(
            kind,
            Some(NodeType::NativeView | NodeType::Canvas | NodeType::WebView)
        ) || horizontal && range_input(&self.plan, &site);
        let moves = if depth == Ordering::Equal {
            let snap = session.core().computed_style(id).map_or(0, |s| s.snap());
            let (x, y, _) = scroll_snap_type_axes(snap);
            x || y
        } else {
            self.test_scroll_horizontal(node) == Some(horizontal)
                || self.test_scrolls_across(node, !horizontal)
        };
        bound || takes_all || moves || may_drag_along(&self.plan, &site, horizontal)
    }

    /// Scroll a box along both axes. Its scroll actions run once, for the two together.
    pub(crate) fn authored_pan(
        &mut self,
        node: u32,
        by: [f64; 2],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let horizontal = self.test_scroll_horizontal(node);
        let Some((horizontal, by)) = horizontal.zip(self.test_scroll_by(node, by)) else {
            return Verdict::AppRefused;
        };
        let (session, id) = self.mounted_node(node).expect("a scroller");
        if self.covers(id, node) {
            return Verdict::Dropped;
        }
        let port = session.core().scroll_port(id).expect("a scroller");
        let ([along, across], range) = match horizontal {
            true => (by, Self::authored_bottom(session, id, port.maximum).1),
            false => ([by[1], by[0]], port.horizontal_maximum),
        };
        let numbers = &mut self.view.numbers;
        let from = numbers.crossed(id);
        let to = (from - across).clamp(0., range);
        if to != from {
            numbers.cross(id, to);
            numbers.remember_offsets(id, numbers.scroll_offset(id), f64::NAN);
            self.view.forget_frames();
        }
        self.scroll_event(node, ScrollMotion::By(-along), false, writes)
            .map_or_else(|v| v, |_| Verdict::Accepted)
    }

    /// Whether this node is in a row that a virtualized list inside another has scrolled away.
    /// Such a list mounts every row here, but a browser mounts only those around its viewport.
    pub(crate) fn beyond_inner_list(&self, id: SlotId) -> bool {
        let Some(session) = self.session.as_ref().filter(|s| s.hostless_lists()) else {
            return false;
        };
        let core = session.core();
        let (mut child, mut beyond) = (id, false);
        let around = session.reader().ancestor(id, |slot| {
            let row = std::mem::replace(&mut child, slot);
            let site = session.node_site(slot);
            let list = site.is_some_and(|site| {
                (site.0 as usize) < self.plan.nodes.len()
                    && exact_core_plan::lists::enabled(&self.plan, site)
            });
            if slot == id || !list {
                return false;
            }
            if beyond {
                return true;
            }
            let row = core.layout_output(row);
            if let Some((row, port)) = row.zip(core.scroll_port(slot)) {
                let [y, height] = [row.rect.y, row.rect.height].map(|v| f64::from(v) / 64.);
                let page = f64::from(port.height);
                let top =
                    y - f64::from(port.top) - Self::travel(session, &self.view.numbers, slot)[1];
                let window = session.observed_window_position(slot);
                beyond = window.is_none() && (top + height <= -page || top >= 2. * page);
            }
            false
        });
        around.is_some()
    }

    pub(crate) fn authored_reveal(
        &mut self,
        node: u32,
        to: RevealTo,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !self.authored_test() {
            return Verdict::AppRefused;
        }
        let reader = self.session.as_ref().unwrap().reader();
        let Some(id) = reader
            .resolve(node)
            .filter(|&id| self.visible_mount(id).is_some())
        else {
            return Verdict::Dropped;
        };
        // Nearest alignment on both axes leaves an already visible target in place.
        let (id, align) = match to {
            RevealTo::Nearest => (id, 3),
            RevealTo::Middle => (id, 1),
            RevealTo::Key => match self.key_owner(id) {
                Some(id) => (id, 4),
                None => return Verdict::Dropped,
            },
        };
        self.reveal_mount(id, align, align, writes)
            .map_or_else(|v| v, |_| Verdict::Accepted)
    }

    fn reveal_mount(
        &mut self,
        id: SlotId,
        block: u8,
        inline: u8,
        writes: &mut Vec<Write>,
    ) -> Result<Vec<SlotId>, Verdict> {
        let mut moved = Vec::new();
        let session = self.session.as_ref().unwrap();
        let reader = session.reader();
        let row = reader.get(id).ok_or(Verdict::Dropped)?;
        let [mut x, mut y, w, h] = row.frame().map(f64::from);
        let [mt, mr, mb, ml] =
            scroll_edges(session.core(), row.id, true).map(|v| f64::from(v) / 64.);
        let mut parent = row.layout.and_then(|l| l.parent);
        while let Some(id) = parent {
            let session = self.session.as_ref().unwrap();
            let core = session.core();
            let Some(layout) = core.layout_output(id) else {
                break;
            };
            parent = layout.parent;
            let scroller = matches!(self.view.sites.site(core, id), Some((Kind::Scroll, _)))
                || reader
                    .number(id)
                    .is_some_and(|node| self.test_scrolls(node));
            if scroller {
                let port = layout.scroll_port(core.layout_extended(id));
                let [pt, pr, pb, pl] = scroll_edges(core, id, false).map(|v| f64::from(v) / 64.);
                let Some(node) = reader.number(id) else {
                    break;
                };
                let horizontal = Self::scroll_axis_x(session, id, || true);
                let [left, top] = Self::travel(session, &self.view.numbers, id);
                let offset = if horizontal {
                    let low = x - f64::from(port.left);
                    let leftward = core.computed_style(id).is_some_and(|s| s.scrolls_left());
                    let inline = match inline {
                        0 | 2 if leftward => 2 - inline,
                        _ => inline,
                    };
                    aligned(left, port.width, [low - ml, low + w + mr], [pl, pr], inline)
                } else {
                    let low = y - f64::from(port.top);
                    aligned(top, port.height, [low - mt, low + h + mb], [pt, pb], block)
                };
                let motion = ScrollMotion::Offset(offset);
                let Some(pos) = self.scroll_event(node, motion, false, writes)? else {
                    break;
                };
                if pos.offset != if horizontal { left } else { top } {
                    moved.push(id);
                }
                // The frame is local to the document. Only the actual clamped movement
                // of this clip changes the rectangle its parent must reveal.
                if horizontal {
                    (x, y) = (x - pos.offset, y - top);
                } else {
                    (x, y) = (x - left, y - pos.offset);
                }
            }
            x += f64::from(layout.rect.x) / 64.;
            y += f64::from(layout.rect.y) / 64.;
        }
        Ok(moved)
    }
}
