//! A mouse over a window: scroll bars, hover, the cursor and sideways travel (LLP 1271.005).
use super::*;
use crate::bars::{bars, Axis};
use crate::paint::{Corner, Target};
use crate::snap::{stops, Stops, QUIET};
use exact_engine_api::Crossing;
use std::time::Instant;

/// One notch of a wheel, which a snapping scroller takes as one step.
const NOTCH: f32 = 48.;

#[derive(Default)]
pub(super) struct Pointing {
    at: Option<(f32, f32)>,
    /// The bar held, and where in its thumb.
    grip: Option<(u32, Axis, f32)>,
    /// Hovered nodes, outermost first.
    over: Vec<Hover>,
    /// Travel that has not yet reached a notch, for a snapping scroller.
    turned: Option<(u32, Axis, f32)>,
    held: Option<Swipe>,
}

/// A swipe that a `scroll-snap-stop="always"` stopped. The rest of its turns move nothing.
#[derive(Clone, Copy)]
struct Swipe {
    node: u32,
    axis: Axis,
    forward: bool,
    /// When its last turn came.
    at: Instant,
}

#[cfg(feature = "scroll-rests")]
impl Pointing {
    /// The scroller whose bar the pointer holds.
    pub(super) fn held_bar(&self) -> Option<u32> {
        self.grip.map(|(node, ..)| node)
    }
}

struct Hover {
    node: u32,
    generation: u32,
    bounds: [f32; 4],
    corner: Corner,
    mouse: Crossing,
}

impl Hover {
    fn crossing(&self, mut mouse: Crossing) -> Crossing {
        let [x, y] = mouse.at.client;
        mouse.at.border = Some(self.corner.offset(x, y));
        mouse
    }

    fn same(&self, other: &Self) -> bool {
        self.node == other.node && self.generation == other.generation
    }
}

/// What the pointer shows over the presented frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Cursor {
    #[default]
    Arrow,
    Link,
    Text,
    Crosshair,
    Move,
    NsResize,
    EwResize,
    NwseResize,
    NeswResize,
    Hidden,
    Help,
    Wait,
    Progress,
    Forbidden,
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// The pointer moved, with or without a button held.
    pub fn pointer_move(&mut self, x: f32, y: f32) -> Result<(), String> {
        self.move_over(
            (x, y),
            Crossing {
                at: crate::Held::default().release([x, y], None, 1),
                buttons: 0,
            },
        )
    }

    pub(super) fn move_over(&mut self, (x, y): (f32, f32), mouse: Crossing) -> Result<(), String> {
        self.pointing.at = Some((x, y));
        #[cfg(feature = "slider")]
        if self.slider_position().is_some() {
            self.drag_slider(x);
            return Ok(());
        }
        if let Some((node, axis, grip)) = self.pointing.grip {
            self.drag_bar(node, axis, (x, y), grip);
            return self.settle();
        }
        self.crossings(Some(mouse))
    }

    /// The pointer left the window.
    pub fn pointer_exit(&mut self) -> Result<(), String> {
        #[cfg(feature = "pointer-events")]
        self.mouse.exit();
        self.pointing.at = None;
        self.settle_hover()
    }

    /// A repaint can end a hover. Entry waits for the next mouse event.
    pub fn settle_hover(&mut self) -> Result<(), String> {
        // A timer or an answer can take the element from a pointer that rests.
        #[cfg(feature = "pointer-events")]
        self.end_lost_pan()?;
        self.crossings(None)
    }

    fn crossings(&mut self, mouse: Option<Crossing>) -> Result<(), String> {
        let before = &self.pointing.over;
        if mouse.is_none() && before.is_empty() {
            return Ok(());
        }
        let mut over = Vec::new();
        if let (Some((x, y)), Some(frame)) = (self.pointing.at, self.presented()) {
            let (x, y) = (x.floor() as i32, y.floor() as i32);
            // Walk from the front so a covering sibling hides the nodes below it.
            let mut top = None;
            for (index, c) in frame.hovers.iter().enumerate().rev() {
                let target = Target::Hover(index);
                if !c.holds(x, y) || !frame.shows(target, x, y) {
                    continue;
                }
                // The pointer is over an element that ignores it only through what is inside it.
                let front = match top {
                    None if c.pointer_ignored => continue,
                    _ => *top.get_or_insert(c.node),
                };
                if front != c.node && !self.inside(front, c.node) || !self.enabled(c.node) {
                    continue;
                }
                if c.cover_only {
                    continue;
                }
                let generation = self.snapshot.item(c.node).unwrap().node.generation;
                let old = before
                    .iter()
                    .find(|h| h.node == c.node && h.generation == generation);
                let Some(mouse) = mouse.or_else(|| old.map(|h| h.mouse)) else {
                    continue;
                };
                let r = c.rect;
                over.push(Hover {
                    node: c.node,
                    generation,
                    bounds: [r.x, r.y, r.w, r.h].map(|v| v as f32),
                    corner: frame.corner(target, r),
                    mouse,
                });
            }
            over.reverse();
        }
        let before = std::mem::take(&mut self.pointing.over);
        for old in before
            .iter()
            .rev()
            .filter(|h| !over.iter().any(|n| n.same(h)))
        {
            if self
                .snapshot
                .item(old.node)
                .is_some_and(|n| n.node.generation == old.generation)
            {
                let at = old.crossing(mouse.unwrap_or(old.mouse));
                self.hover(old.node, None, Some(&at))?;
            }
        }
        for new in over.iter().filter(|h| !before.iter().any(|n| n.same(h))) {
            if self
                .snapshot
                .item(new.node)
                .is_some_and(|n| n.node.generation == new.generation)
            {
                self.hover(new.node, Some(new.bounds), Some(&new.crossing(new.mouse)))?;
            }
        }
        self.pointing.over = over;
        Ok(())
    }

    /// The nodes under the pointer that the app or the painter asks about.
    #[cfg(feature = "drawn-elsewhere")]
    pub fn hovered(&self) -> impl Iterator<Item = u32> + '_ {
        self.pointing.over.iter().map(|h| h.node)
    }

    /// The control that is pressed and the nodes around it, as CSS's `:active` has them.
    #[cfg(any(feature = "drawn-elsewhere", feature = "motion-ends"))]
    pub fn active(&self) -> impl Iterator<Item = u32> + '_ {
        let pressed = self.pressed.filter(|_| !self.click_canceled);
        std::iter::successors(pressed, |&node| self.snapshot.parent(node))
    }

    pub fn cursor(&self) -> Cursor {
        let Some((x, y)) = self.pointing.at.filter(|_| self.pointing.grip.is_none()) else {
            return Cursor::Arrow;
        };
        if self.bar_at(x, y).is_some() {
            return Cursor::Arrow;
        }
        let control = self.hit(x, y).filter(|&n| self.enabled(n));
        #[cfg(feature = "windows-cursor")]
        if let Some((node, _)) = self
            .pointer_target(x, y, |p| p.cursor != exact_schema::Cursor::Auto)
            .filter(|(node, _)| !control.is_some_and(|c| c != *node && self.inside(c, *node)))
        {
            use exact_schema::Cursor as Shape;
            match self.handlers(node).cursor {
                Shape::Auto => (),
                Shape::Default | Shape::ContextMenu => return Cursor::Arrow,
                Shape::None => return Cursor::Hidden,
                Shape::Text | Shape::VerticalText => return Cursor::Text,
                Shape::Crosshair | Shape::Cell => return Cursor::Crosshair,
                Shape::Move | Shape::AllScroll => return Cursor::Move,
                Shape::NsResize | Shape::NResize | Shape::SResize | Shape::RowResize => {
                    return Cursor::NsResize
                }
                Shape::EwResize | Shape::EResize | Shape::WResize | Shape::ColResize => {
                    return Cursor::EwResize
                }
                Shape::NwseResize | Shape::NwResize | Shape::SeResize => return Cursor::NwseResize,
                Shape::NeswResize | Shape::NeResize | Shape::SwResize => return Cursor::NeswResize,
                Shape::Help => return Cursor::Help,
                Shape::Progress => return Cursor::Progress,
                Shape::Wait => return Cursor::Wait,
                Shape::NoDrop | Shape::NotAllowed => return Cursor::Forbidden,
                Shape::Pointer
                | Shape::Grab
                | Shape::Grabbing
                | Shape::Copy
                | Shape::Alias
                | Shape::ZoomIn
                | Shape::ZoomOut => return Cursor::Link,
            }
        }
        match control {
            Some(n) if self.editable(n) => Cursor::Text,
            Some(n)
                if self.text_action(n)
                    && self.kind(n) == Some(Kind::Text)
                    && self.snapshot.parent(n).and_then(|p| self.kind(p)) == Some(Kind::Text) =>
            {
                Cursor::Link
            }
            Some(n)
                if self
                    .companion
                    .nodes
                    .get(&n)
                    .is_some_and(|m| m.href.is_some()) =>
            {
                Cursor::Link
            }
            _ => Cursor::Arrow,
        }
    }

    /// The button or link under the pointer.
    #[cfg(feature = "hints")]
    pub fn pointed(&self) -> Option<u32> {
        let (x, y) = self.pointing.at.filter(|_| self.pointing.grip.is_none())?;
        let free = self.bar_at(x, y).is_none();
        self.hit(x, y).filter(|_| free)
    }

    pub(super) fn bar_at(&self, x: f32, y: f32) -> Option<(u32, Axis, crate::bars::Bar)> {
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        let under = self.ports_at(px, py);
        let top = under.clone().next_back()?.node;
        // A scroller's bar is painted over the scrollers inside it.
        let around = under.filter(|s| s.node == top || self.inside(top, s.node));
        let held = around.flat_map(|port| {
            let shown = bars(&self.snapshot, port).into_iter().flatten();
            let held = shown.filter(|(_, bar)| bar.track.contains(px, py));
            held.map(|(axis, bar)| (port.node, axis, bar))
        });
        // Only the ink of a thumb is drawn, so it goes before the space around it and the tracks.
        held.min_by_key(|(_, _, bar)| {
            let [ink, thumb] = [bar.ink(), bar.thumb].map(|part| part.contains(px, py));
            (!ink, !thumb)
        })
    }

    /// Take a press on a scroll bar before the content under it.
    pub(super) fn grip_bar(&mut self, x: f32, y: f32) -> bool {
        self.pointing.at = Some((x, y));
        let Some((node, axis, bar)) = self.bar_at(x, y) else {
            return false;
        };
        let (at, start, length) = match axis {
            Axis::Down => (y, bar.thumb.y as f32, bar.thumb.h as f32),
            Axis::Across => (x, bar.thumb.x as f32, bar.thumb.w as f32),
        };
        let inside = (start..start + length).contains(&at);
        if inside {
            self.pointing.grip = Some((node, axis, at - start));
        } else {
            // A press beside the thumb moves one page toward the pointer.
            let page = match axis {
                Axis::Down => bar.track.h as f32,
                Axis::Across => bar.track.w as f32,
            };
            let by = if at < start { -page } else { page } * 0.9;
            self.travel(node, axis, by);
        }
        true
    }

    /// Whether the pointer holds a scroll bar.
    #[cfg(feature = "pointer-events")]
    pub(super) fn gripping(&self) -> bool {
        self.pointing.grip.is_some()
    }

    /// A released bar rests on a snap position, when its scroller has some.
    pub(super) fn release_bar(&mut self) -> bool {
        let held = self.pointing.grip.take();
        held.map(|(node, axis, _)| self.rest(node, axis)).is_some()
    }

    /// Move a pane to a place, and rest on the nearest snap position as a released bar does.
    pub fn seek(&mut self, node: u32, axis: Axis, wanted: f32) {
        self.place(node, axis, wanted);
        // A list mounts the rows around another place later, and their stops with them.
        if !self.engine.holds_window(node) {
            self.rest(node, axis);
        }
    }

    fn rest(&mut self, node: u32, axis: Axis) {
        let stops = &stops(&self.snapshot, &self.companion, node)[axis as usize];
        if let Some((from, most, page)) = self.extent(node, axis).filter(|_| !stops.is_empty()) {
            let rest = stops.destination(from.into(), page.into(), (most + page).into());
            self.place(node, axis, rest as f32);
        }
    }

    fn drag_bar(&mut self, node: u32, axis: Axis, (x, y): (f32, f32), grip: f32) {
        let ports = self.presented().map(|p| &p.scrollers);
        let Some(port) = ports.and_then(|all| all.iter().find(|s| s.node == node).copied()) else {
            self.pointing.grip = None;
            return;
        };
        let shown = bars(&self.snapshot, &port).into_iter().flatten();
        let Some((_, bar)) = shown.into_iter().find(|(a, _)| *a == axis) else {
            return;
        };
        let wanted = match axis {
            Axis::Down => bar.offset(y - grip - bar.track.y as f32, bar.track.h, bar.thumb.h),
            Axis::Across => bar.offset(x - grip - bar.track.x as f32, bar.track.w, bar.thumb.w),
        };
        self.place(node, axis, wanted);
    }

    pub(super) fn place(&mut self, node: u32, axis: Axis, wanted: f32) {
        match axis {
            Axis::Down => {
                if let Some((_, most)) = self.port(node) {
                    self.user_scroll(node, wanted.clamp(0., most), most);
                }
            }
            Axis::Across => {
                self.pan_to(node, wanted);
            }
        }
    }

    /// The displayed offset, maximum offset and length of the port on one axis.
    pub fn extent(&self, node: u32, axis: Axis) -> Option<(f32, f32, f32)> {
        let (clip, most) = self.port(node)?;
        Some(match axis {
            Axis::Down => (self.offset(node).min(most), most, clip.height),
            Axis::Across => {
                let item = self.snapshot.item(node)?;
                let most = crate::paint::scroll_width(&self.snapshot, &item.node);
                (self.offset_across(node).min(most), most, clip.width)
            }
        })
    }

    /// Whether the way from `from` ended at an element with `scroll-snap-stop="always"`.
    fn stopped(&self, node: u32, axis: Axis, from: f32) -> bool {
        let stops = &stops(&self.snapshot, &self.companion, node)[axis as usize];
        self.extent(node, axis).is_some_and(|(at, most, page)| {
            stops.stopped(from.into(), at.into(), page.into(), (most + page).into())
        })
    }

    /// Whether the last turn of the wheel stopped at such an element. The next one can belong to it.
    pub(super) fn stopped_swipe(&self) -> bool {
        self.pointing.held.is_some()
    }

    /// Where `by` takes a scroller on one axis, if it moves that way.
    pub(super) fn destination(&self, node: u32, axis: Axis, by: f32) -> Option<f32> {
        self.rests(node, axis, by, Stops::step)
    }

    fn rests(
        &self,
        node: u32,
        axis: Axis,
        by: f32,
        rest: impl Fn(&Stops, f32, f32, f64, f64) -> Option<f32>,
    ) -> Option<f32> {
        let (from, most, page) = self.extent(node, axis)?;
        let wanted = (from + by).clamp(0., most);
        if wanted == from {
            return None;
        }
        let stops = &stops(&self.snapshot, &self.companion, node)[axis as usize];
        if stops.is_empty() {
            return Some(wanted);
        }
        let next = rest(stops, from, wanted, page.into(), (most + page).into());
        // A list that holds only the rows near its port may not know the next stop.
        next.or_else(|| self.engine.holds_window(node).then_some(wanted))
    }

    /// Move one pane by a distance, respecting its snap positions.
    pub fn travel(&mut self, node: u32, axis: Axis, by: f32) {
        if let Some(wanted) = self.destination(node, axis, by) {
            self.place(node, axis, wanted);
        }
    }

    /// Move one pane by the distance that an action asked for.
    pub(super) fn move_by(&mut self, node: u32, axis: Axis, by: f32) {
        if let Some(wanted) = self.rests(node, axis, by, Stops::moved) {
            self.place(node, axis, wanted);
        }
    }

    pub(super) fn snaps(&self, node: u32, axis: Axis) -> bool {
        let snap = self.companion.nodes.get(&node).and_then(|m| m.snap);
        snap.is_some_and(|s| match axis {
            Axis::Across => s.axes.0,
            Axis::Down => s.axes.1,
        })
    }

    /// Bubble a sideways key from the focus toward the page. Without focus, use
    /// the first visible port.
    pub(super) fn pan_by(&mut self, by: f32) {
        let focus = self.live_focus();
        let mut ports = self.presented.iter().flat_map(|p| &p.scrollers);
        let moves = |port: &crate::paint::Scroller| {
            let n = port.node;
            let owns = focus.is_none_or(|f| f == n || self.inside(f, n));
            let live = owns && !port.port.is_empty() && !self.inert(n);
            let wanted = live.then(|| self.destination(n, Axis::Across, by))?;
            Some((n, wanted?))
        };
        let moved = match focus {
            Some(_) => ports.rev().find_map(moves),
            None => ports.find_map(moves),
        };
        if let Some((node, wanted)) = moved {
            self.place(node, Axis::Across, wanted);
        }
    }

    /// Turn the wheel over a point, or swipe a touchpad, in either axis.
    pub fn wheel_turn(&mut self, x: f32, y: f32, axis: Axis, by: f32) -> Result<(), String> {
        self.wheel_turn_at(x, y, axis, by, Instant::now())
    }

    /// As [`Self::wheel_turn`], at a time.
    pub fn wheel_turn_at(
        &mut self,
        x: f32,
        y: f32,
        axis: Axis,
        by: f32,
        at: Instant,
    ) -> Result<(), String> {
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        // A small step aside or back does not end the swipe. The pause does.
        let recent = |swipe: &Swipe| at.saturating_duration_since(swipe.at) < QUIET;
        let last = self.pointing.held.filter(recent);
        self.pointing.held = last;
        let mut hits = self.ports_at(px, py).rev().map(|s| s.node);
        let Some(top) = hits.next() else {
            return Ok(());
        };
        // At its last stop a pane has no room, and still keeps the swipe from the one around it.
        if let Some(swipe) = last.filter(|swipe| {
            (swipe.axis, swipe.forward) == (axis, by > 0.)
                && (swipe.node == top || self.inside(top, swipe.node))
        }) {
            drop(hits);
            self.pointing.held = Some(Swipe { at, ..swipe });
            self.pointing.turned = None;
            return Ok(());
        }
        let room = |n: u32| {
            let around = n == top || self.inside(top, n);
            Some((n, around.then(|| self.destination(n, axis, by))??))
        };
        let Some((node, wanted)) = std::iter::once(top).chain(hits).find_map(room) else {
            return Ok(());
        };
        if self.snaps(node, axis) {
            let before = self.pointing.turned.take();
            let kept = before.filter(|t| (t.0, t.1) == (node, axis) && t.2 * by > 0.);
            let sum = by + kept.map_or(0., |t| t.2);
            if sum.abs() < NOTCH {
                self.pointing.turned = Some((node, axis, sum));
                return Ok(());
            }
            let from = self.extent(node, axis).map_or(0., |(at, ..)| at);
            match kept {
                Some(_) => self.travel(node, axis, sum),
                None => self.place(node, axis, wanted),
            }
            self.pointing.held = self.stopped(node, axis, from).then_some(Swipe {
                node,
                axis,
                forward: by > 0.,
                at,
            });
            return self.settle();
        }
        self.pointing.held = last.filter(|swipe| swipe.axis != axis);
        self.place(node, axis, wanted);
        self.settle()
    }
}
