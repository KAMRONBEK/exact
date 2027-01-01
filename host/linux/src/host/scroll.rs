//! Scroll offsets, and the moves that input and focus ask for.
use super::*;

/// The saved offset of a scroller before the rows of its list are measured, and the row there.
pub(super) struct Reading {
    pub node: u32,
    pub saved: f32,
    /// The furthest offset that it can show.
    pub most: f32,
    row: Option<(std::rc::Rc<str>, f64)>,
}

/// The furthest offset of a scroller on one axis.
fn furthest(scene: &Snapshot, node: u32, across: bool) -> Option<f32> {
    let owner = &scene.item(node)?.node;
    Some(match across {
        true => crate::paint::scroll_width(scene, owner),
        false => scroll_limit(scene, owner),
    })
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// Stage an unanimated page whose compositor draws its labels from the scene.
    #[cfg(feature = "drawn-elsewhere")]
    pub fn stage_composed_rows<const HARDWARE: bool>(
        &self,
        pixels: Vec<u32>,
        native: &mut impl crate::paint::Native,
        commands: &mut Vec<crate::paint::Quad>,
    ) -> Painted {
        // Index the opening page for its first scroll. An edit invalidates the old
        // geometry, and a page that keeps changing may never scroll again.
        if self.presented.is_some() && self.unshown.is_some() {
            return self.stage_native_layers::<HARDWARE>(pixels, native, Some(commands), |_| {
                Effect::default()
            });
        }
        crate::paint::paint_rows::<HARDWARE>(
            &self.view(),
            self.sampling,
            &self.navigation,
            self.palette(),
            pixels,
            native,
            Some(commands),
            self.presented.as_ref(),
        )
    }

    /// GTK keeps the live offset and reports only travel the engine observes.
    pub fn scroll_quiet_interval(&self, node: u32) -> Option<(f64, f64)> {
        self.engine.scroll_quiet_interval(node)
    }

    pub fn report_scroll(&mut self, node: u32, position: ScrollPosition) -> Result<(), String> {
        if self.has_scroller(node) && self.post_scroll(node, position) {
            self.settle()?;
        }
        Ok(())
    }

    /// The saved place in each scroller, on the axis that the engine reads.
    pub(super) fn readings(&self) -> Vec<Reading> {
        let reading = |across| {
            move |(&node, &saved): (&u32, &f32)| {
                if self.engine.reports_scroll_x(node) != across {
                    return None;
                }
                Some(Reading {
                    node,
                    saved,
                    most: furthest(&self.snapshot, node, across)?,
                    row: self.engine.display_reading_row(node, saved.into()),
                })
            }
        };
        let readings = self.scroll.iter().filter_map(reading(false));
        #[cfg(feature = "pointing")]
        let readings = readings.chain(self.across.iter().filter_map(reading(true)));
        readings.collect()
    }

    /// Take the place of a scroller that opens at its end or follows it. A list has it in the
    /// engine. A sideways `scroll` goes there each time its content becomes wider than its box.
    fn place_at_ends(&mut self) {
        let placed = |&node: &u32| {
            let list = self.engine.list_rows(node);
            list.is_some_and(|list| list.end_slack > 0.) || self.engine.display_opens_at_end(node)
        };
        // Content that fits can have no extent, so the saved offsets are looked at too.
        #[cfg(feature = "pointing")]
        self.across
            .retain(|node, _| furthest(&self.snapshot, *node, true) != Some(0.) || !placed(node));
        let extents = self.snapshot.rows::<exact_scene::ScrollExtent>();
        let ends = extents.values().map(|(extent, _)| extent.node);
        let ends: Vec<_> = ends.filter(placed).collect();
        for node in ends {
            let list = self.engine.holds_window(node);
            // The engine names no axis for a sideways `scroll` that nothing reads.
            #[cfg(feature = "pointing")]
            if !list || self.engine.reports_scroll_x(node) {
                let most = furthest(&self.snapshot, node, true).unwrap_or(0.);
                if most > 0. && !self.across.contains_key(&node) {
                    self.across.insert(node, if list { 0. } else { most });
                    if !list && self.engine.reports_scroll_x(node) {
                        let owner = &self.snapshot.item(node).unwrap().node;
                        let left = crate::paint::from_start(owner, most, most);
                        self.report_offset(node, left, most);
                    }
                }
                continue;
            }
            if list {
                self.scroll.entry(node).or_default();
            }
        }
    }

    /// Drop the offsets of unmounted scrollers, and move that of each list with its rows.
    pub(super) fn follow_lists(&mut self, before: &[Reading]) {
        // GTK owns its live offsets.
        let native = self.native_aim.is_some();
        if !native {
            self.place_at_ends();
        }
        let (engine, scene) = (&self.engine, &self.snapshot);
        let follow = |node: u32, offset: &mut f32, across: bool| {
            let Some(most) = furthest(scene, node, across) else {
                return false;
            };
            if native || engine.reports_scroll_x(node) != across {
                return true;
            }
            // An offset past the end waits for the port to shrink again.
            let at = if *offset <= most {
                engine.display_list_offset(node)
            } else {
                let row = before.iter().find(|list| list.node == node);
                row.and_then(|list| engine.display_reading_offset(node, list.row.as_ref()?))
            };
            if let Some(at) = at {
                *offset = at as f32;
            }
            true
        };
        self.scroll
            .retain(|&node, offset| follow(node, offset, false));
        #[cfg(feature = "pointing")]
        self.across
            .retain(|&node, offset| follow(node, offset, true));
    }

    pub(super) fn has_scroller(&self, node: u32) -> bool {
        self.presented
            .as_ref()
            .is_some_and(|frame| frame.scrollers.iter().any(|s| s.node == node))
    }

    fn moves_observers(&self, _node: u32) -> bool {
        #[cfg(feature = "desktop")]
        return self.engine.scroll_moves_observers(_node);
        #[cfg(not(feature = "desktop"))]
        false
    }

    pub(super) fn post_scroll(&mut self, node: u32, position: ScrollPosition) -> bool {
        // A queued offset can already be covered by the latest refill.
        // A second, shorter step could otherwise retire visible rows.
        if self
            .scroll_quiet_interval(node)
            .is_some_and(|(lo, hi)| (lo..hi).contains(&position.offset))
        {
            // The rows stay, and what reads the offset still follows it.
            let moved = self.engine.move_quiet_window(node, position.offset);
            if moved || !self.moves_observers(node) {
                return false;
            }
        }
        self.engine.post(Event::Scroll {
            node,
            motion: ScrollMotion::Offset(position.offset),
            position: Some(position),
        });
        true
    }

    /// Scroll each scroller above `node` the least that brings `node` into its port. Of a
    /// node longer than the port, the start is shown.
    pub(super) fn reveal(&mut self, node: u32) {
        self.reveal_part(node, None);
    }

    /// A run has no layout box. Put its first painted fragment back in the
    /// unscrolled coordinates used by window_frame.
    #[cfg(feature = "text-links")]
    fn link_frame(&self, node: u32) -> Option<(f32, f32, f32, f32)> {
        let scene = &self.snapshot;
        let parent = scene.parent(node)?;
        if self.kind(parent) != Some(Kind::Text) {
            return None;
        }
        let shown = self.presented()?;
        let r = shown.controls.iter().find(|c| c.node == node)?.rect;
        let (mut x, mut y) = (r.x as f32, r.y as f32);
        for port in &shown.scrollers {
            if self.inside(node, port.node) {
                x += port.across.round();
                y += port.offset.round();
            }
        }
        Some((x, y, r.w as f32, r.h as f32))
    }

    pub(super) fn reveal_part(&mut self, node: u32, caret: Option<[f32; 3]>) {
        let Some((mut left, mut top, mut width, mut height)) = self.shown_frame(node) else {
            return;
        };
        if let Some([x, y, h]) = caret {
            (left, top, width, height) = (left + x, top + y, 1., h);
        }
        self.show(node, [left, top, width, height], None);
    }

    /// Scroll each scroller above `node` to where `align` puts `node`.
    pub(super) fn align(&mut self, node: u32, align: reveal::Align) {
        if let Some((left, top, width, height)) = self.shown_frame(node) {
            self.show(node, [left, top, width, height], Some(align));
        }
    }

    /// The same for a row that `list` shows, in the scrollers around the list.
    #[cfg(feature = "list-seek")]
    pub(super) fn align_row(&mut self, list: u32, aim: reveal::RowAim) {
        let frame = self.snapshot.window_frame(list).zip(self.port(list));
        let Some(((x, y, _, _), (clip, _))) = frame else {
            return;
        };
        let (offset, port) = (self.offset(list), clip.height);
        #[cfg(feature = "pointing")]
        let (offset, port) = match aim.across {
            true => (self.offset_across(list), clip.width),
            false => (offset, port),
        };
        let [start, end] = aim.row.map(|edge| {
            let edge = f64::from_bits(edge) - f64::from(offset);
            edge.clamp(0., port.into()) as f32
        });
        let (x, y) = (x + clip.x, y + clip.y);
        let area = match aim.across {
            true => [x + start, y, end - start, clip.height],
            false => [x, y + start, clip.width, end - start],
        };
        self.show(list, area, Some(aim.around));
    }

    /// Where the page has `node` before any scrolling.
    fn shown_frame(&self, node: u32) -> Option<(f32, f32, f32, f32)> {
        let frame = || self.snapshot.window_frame(node);
        #[cfg(feature = "text-links")]
        let frame = || self.link_frame(node).or_else(frame);
        frame()
    }

    /// Scroll the scrollers above `node` so that `area`, in the coordinates of the page before
    /// any scrolling, rests where `align` puts it. Without one, each moves the least that shows
    /// the area.
    fn show(
        &mut self,
        node: u32,
        [mut _left, mut top, mut _width, mut height]: [f32; 4],
        align: Option<reveal::Align>,
    ) {
        // An open dialog is painted over the page that holds it, which must stay.
        #[cfg(feature = "dialogs")]
        let dialog = crate::paint::open_dialogs(&self.companion).last();
        #[cfg(not(feature = "dialogs"))]
        let dialog = None;
        let mut at = self.snapshot.parent(node).filter(|_| dialog != Some(node));
        while let Some(scroller) = at {
            at = (self.snapshot.parent(scroller)).filter(|_| dialog != Some(scroller));
            let Some((clip, most)) = self.port(scroller) else {
                continue;
            };
            let Some((_x, y, _, _)) = self.snapshot.window_frame(scroller) else {
                continue;
            };
            let rest = |edge: Option<reveal::Edge>, start: f32, length: f32, offset, port| {
                let end = start + length - port;
                match edge {
                    Some(edge) => edge.rest([start, end].map(f64::from), f64::from(offset)) as f32,
                    None if start < offset || length > port => start,
                    None => end.max(offset),
                }
            };
            // What the scroller cuts off does not move the scrollers around it.
            let cut = |start: &mut f32, length: &mut f32, from: f32, port: f32| {
                let end = (*start + *length).clamp(from, from + port);
                *start = start.clamp(from, from + port);
                *length = end - *start;
            };
            let offset = self.offset(scroller);
            let (up, port) = (y + clip.y, clip.height);
            let wanted = rest(align.map(|a| a.block), top - up, height, offset, port);
            #[cfg(feature = "pointing")]
            {
                let across = self.offset_across(scroller);
                let (from, port) = (_x + clip.x, clip.width);
                let leftward = self
                    .snapshot
                    .item(scroller)
                    .is_some_and(|item| item.node.flags & exact_scene::flag::LAYOUTRTL != 0);
                let inline = align.map(|a| a.across(leftward));
                let wanted = rest(inline, _left - from, _width, across, port);
                self.pan_to(scroller, wanted);
                _left -= self.offset_across(scroller);
                if align.is_some() {
                    cut(&mut _left, &mut _width, from, port);
                }
            }
            self.scroll_to(scroller, wanted, most);
            top -= self.offset(scroller);
            if align.is_some() {
                cut(&mut top, &mut height, up, port);
            }
        }
    }

    /// Move the single root scroller to an absolute display position.
    pub fn scroll_root(&mut self, offset: u32) -> Result<(), String> {
        if let &[root] = self.snapshot.roots() {
            if let Some((_, most)) = self.port(root) {
                self.scroll_to(root, offset as f32, most);
                return self.settle();
            }
        }
        Ok(())
    }

    /// The scroller's inner clip and maximum offset.
    pub(super) fn port(&self, node: u32) -> Option<(&ClipRect, f32)> {
        let item = self.snapshot.item(node)?;
        if item.node.flags & flag::SCROLLS == 0 {
            return None;
        }
        let (clip, _) = self.snapshot.row::<ClipRect>(node)?;
        Some((clip, scroll_limit(&self.snapshot, &item.node)))
    }

    /// The offset on display. A resize can leave the saved offset past the end of the content.
    /// Input starts where the content shows. The saved offset stays until the port moves, so
    /// reversing the resize restores the reading position.
    pub(super) fn offset(&self, scroller: u32) -> f32 {
        let saved = self.scroll.get(&scroller).copied().unwrap_or(0.0);
        self.snapshot.item(scroller).map_or(saved, |item| {
            saved.min(scroll_limit(&self.snapshot, &item.node))
        })
    }

    /// The offset across on display, limited in the same way.
    #[cfg(feature = "pointing")]
    pub(super) fn offset_across(&self, scroller: u32) -> f32 {
        let saved = self.across.get(&scroller).copied().unwrap_or(0.0);
        self.snapshot.item(scroller).map_or(saved, |item| {
            let most = crate::paint::scroll_width(&self.snapshot, &item.node);
            crate::paint::from_start(&item.node, saved.min(most), most)
        })
    }

    /// How far the content of a scroller is moved left and up on display.
    #[cfg(feature = "drawn-elsewhere")]
    pub fn scrolled(&self, scroller: u32) -> [f32; 2] {
        [self.offset_across(scroller), self.offset(scroller)].map(f32::round)
    }

    /// The same as [`Self::scroll_to`] for the offset across.
    #[cfg(feature = "pointing")]
    pub(super) fn pan_to(&mut self, scroller: u32, wanted: f32) -> bool {
        let Some(item) = self.snapshot.item(scroller) else {
            return false;
        };
        let most = crate::paint::scroll_width(&self.snapshot, &item.node);
        let next = wanted.clamp(0., most);
        let along = self.engine.reports_scroll_x(scroller);
        let saved = crate::paint::from_start(&item.node, next, most);
        if along {
            self.leave_row(scroller);
        }
        if next == self.offset_across(scroller) {
            return false;
        }
        self.across.insert(scroller, saved);
        self.stale = true;
        #[cfg(feature = "scroll-rests")]
        self.note_move(scroller);
        along && self.report_offset(scroller, next, most)
    }

    /// Any movement of a list ends the wait to correct its place after a keyed reveal.
    fn leave_row(&mut self, _list: u32) {
        #[cfg(feature = "list-seek")]
        self.aimed
            .retain(|aim| !matches!(aim, Aim::Row(_, Some(check)) if check.list.0 == _list));
        #[cfg(feature = "focus-groups")]
        self.aimed
            .retain(|aim| !matches!(aim, Aim::Item(_, list, true) if *list == _list));
    }

    /// Returns whether a scroll report will run on the next turn.
    pub(super) fn scroll_to(&mut self, scroller: u32, wanted: f32, most: f32) -> bool {
        // The engine reads the other axis of a scroller that reports it.
        let along = !self.engine.reports_scroll_x(scroller);
        if along {
            self.leave_row(scroller);
        }
        let next = wanted.clamp(0.0, most);
        let before = self.offset(scroller);
        if next == before {
            return false;
        }
        self.scroll.insert(scroller, next);
        #[cfg(feature = "scroll-rests")]
        self.note_move(scroller);
        // Static rows and their input targets share one rounded translation.
        let same = !self.stale && !self.awaiting_display && before.round() == next.round();
        match &mut self.presented {
            Some(p) if same && p.has_only_readonly_rows() => p.scrollers[0].offset = next,
            _ => self.stale = true,
        }
        along && self.report_offset(scroller, next, most)
    }

    pub(super) fn report_offset(&mut self, scroller: u32, next: f32, most: f32) -> bool {
        #[cfg(feature = "scroll-rests")]
        self.note_report(scroller, next, most);
        if !self.posted
            && self.unshown.is_none()
            && self.engine.move_quiet_window(scroller, f64::from(next))
        {
            return false;
        }
        self.posted = true;
        self.engine.post(Event::Scroll {
            node: scroller,
            motion: ScrollMotion::Offset(f64::from(next)),
            position: Some(ScrollPosition {
                offset: f64::from(next),
                maximum: f64::from(most),
            }),
        }) == Verdict::Queued
    }

    pub(super) fn scroll_step(&self, node: u32, by: impl FnOnce(f32) -> f32) -> Option<(f32, f32)> {
        let (clip, most) = self.port(node)?;
        let before = self.offset(node);
        let next = (before + by(clip.height)).clamp(0.0, most);
        (before != next).then_some((next, most))
    }

    pub(super) fn room(&self, scroller: u32, by: f32) -> bool {
        self.scroll_step(scroller, |_| by).is_some()
    }

    /// Move `scroller` by `by` pixels, as far as its content goes.
    pub(super) fn scroll_node(&mut self, scroller: u32, by: f32) {
        if let Some((_, most)) = self.port(scroller) {
            self.user_scroll(scroller, self.offset(scroller) + by, most);
        }
    }

    /// Bubble a key from the focused pane toward the page. Without focus, use the first visible port.
    pub(super) fn scroll_by(&mut self, by: impl Fn(f32) -> f32) {
        let focus = self.live_focus();
        let mut ports = self.presented.iter().flat_map(|p| &p.scrollers);
        while let Some(s) = match focus {
            Some(_) => ports.next_back(),
            None => ports.next(),
        } {
            let id = s.node;
            let owns = focus.is_none_or(|f| f == id || self.inside(f, id));
            if !owns || s.port.is_empty() || self.inert(id) {
                continue;
            }
            if let Some((next, most)) = self.scroll_step(id, &by) {
                // A list that holds only the rows near its port may not know the next stop.
                #[cfg(feature = "pointing")]
                if self.snaps(id, crate::bars::Axis::Down) && !self.engine.holds_window(id) {
                    let by = by(self.port(id).unwrap().0.height);
                    let Some(rest) = self.destination(id, crate::bars::Axis::Down, by) else {
                        continue;
                    };
                    return self.place(id, crate::bars::Axis::Down, rest);
                }
                return self.user_scroll(id, next, most);
            }
        }
    }
}

/// Keep any motion since the worker's last report. The shifts are cumulative, so
/// even a skipped frame contributes its correction exactly once.
#[cfg(any(test, all(target_os = "linux", feature = "desktop")))]
pub(crate) fn corrected_top(old: Option<f64>, next: Option<f64>, live: f64) -> Option<f64> {
    let (old, next) = old.zip(next)?;
    (next != old).then_some(live + (next - old))
}

#[test]
fn presenter_applies_each_change_in_list_shift_once() {
    let mut previous = None;
    let mut apply = |shift, live| {
        let old = previous.replace(shift);
        corrected_top(old, previous, live).unwrap_or(live)
    };
    let mut top = apply(10., 100.);
    assert_eq!(top, 100.);
    top = apply(26., top + 7.);
    assert_eq!(top, 123.);
    top = apply(19., top);
    assert_eq!(top, 116.);
    assert_eq!(apply(19., top + 3.), 119.);
}
