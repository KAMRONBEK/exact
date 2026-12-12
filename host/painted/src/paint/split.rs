//! @ref LLP 1115.004 D16 — Windows list/details.
//! @ref LLP 1115.002 D4 — pane placement, list selection and the empty detail.
use super::stage::Pane;
use super::*;
use crate::presenter::split::{Split, DIVIDER};

impl Painter {
    pub(crate) fn split_changed(&mut self, next: Option<Split>) {
        if self.split != next {
            // Selection and chevrons are host paint, so no authored row changed.
            self.colors_changed();
            self.split = next;
        }
    }

    /// Clip to `rect`, in the space of `ts`, within the walk's `clip`.
    pub(super) fn split_clip(
        &mut self,
        rect: Rect4,
        ts: Transform,
        clip: Option<Rect4>,
    ) -> Option<Rect4> {
        self.backend.push_clip(&Shape::rect(rect), ts);
        let rect = bbox(ts, rect);
        Some(clip.map_or(rect, |c| intersect(c, rect)))
    }

    pub(super) fn has_separate_pass(&self, id: ViewId) -> bool {
        self.staged(id)
            || self
                .split
                .as_ref()
                .is_some_and(|s| s.placeholder == Some(id))
    }

    pub(super) fn node(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip: Option<Rect4>,
    ) {
        if self.has_separate_pass(id) {
            self.row_refuse();
            self.note_native_pass(walk, id, false);
            return;
        }
        let Some(s) = self.split.as_ref() else {
            return self.route_node(walk, id, ts, offset, clip, None);
        };
        if s.chevrons.contains(&id) {
            if self.has_native_output() {
                if let Some(node) = walk.scene.kernel.node(id) {
                    self.unpainted(walk, &node);
                }
            }
            return;
        }
        if id != s.root && !s.routes.contains(&id) {
            return self.route_node(walk, id, ts, offset, clip, None);
        }
        if (walk.scene.hidden)(id) {
            if let Some(node) = walk.scene.kernel.node(id) {
                self.unpainted(walk, &node);
            }
            return;
        }
        let s = s.clone();
        self.row_refuse();
        let pane = s.pane();
        let pane = (
            (f64::from(pane.0) - offset.0) as f32,
            (f64::from(pane.1) - offset.1) as f32,
            pane.2,
            pane.3,
        );
        if id == s.root {
            let list = (
                (f64::from(s.rect.0) - offset.0) as f32,
                (f64::from(s.rect.1) - offset.1) as f32,
                s.list_width,
                s.rect.3,
            );
            let list = Pane {
                rect: list,
                ts,
                ground: None,
            };
            // A list in its column's block lies at its frame in the column, as a detail in its pane
            let at = (-f64::from(list.rect.0), -f64::from(list.rect.1));
            self.route_node(walk, id, ts, at, clip, Some(list));
            self.backend.fill(
                &Shape::rect((pane.0 - DIVIDER, pane.1, DIVIDER, pane.3)),
                look::role("-exact-separator", self.dark),
                ts,
            );
            let clipped = self.split_clip(pane, ts, clip);
            self.backend
                .fill(&Shape::rect(pane), page_color(self.dark), ts);
            if let Some(placeholder) = s.placeholder {
                self.note_native_pass(walk, placeholder, true);
                let prev_field_clip = walk.field_clip;
                walk.field_clip = grid::clip_rect_x(walk.field_clip, pane, ts);
                self.node_at(
                    walk,
                    placeholder,
                    ts,
                    (-f64::from(pane.0), -f64::from(pane.1)),
                    clipped,
                );
                walk.field_clip = prev_field_clip;
            } else if s.detail.is_none() {
                self.split_empty(walk, &s, pane, ts);
            }
            self.backend.pop_clip();
        } else {
            let pane = Pane {
                rect: pane,
                ts,
                ground: Some(page_color(self.dark)),
            };
            let offset = (-f64::from(pane.rect.0), -f64::from(pane.rect.1));
            self.route_node(walk, id, ts, offset, clip, Some(pane));
        }
    }

    fn split_empty(&mut self, walk: &Walk<'_, '_>, s: &Split, pane: Rect4, ts: Transform) {
        if cfg!(windows) {
            return;
        }
        let Some(root) = walk.scene.kernel.node(s.root) else {
            return;
        };
        let mut style = root.computed_style(StyleMask::INHERITED);
        style.font_size = walk.scene.kernel.root_font_size() * 1.25;
        style.font_weight = 400;
        let mut spec = text_spec(&style, "No Selection");
        spec.align = exact_kernel::TextAlign::Center;
        let p = self.text.borrow_mut().paragraph(&spec, Some(pane.2));
        self.backend.text(
            &mut self.text.borrow_mut(),
            &p,
            &[RunPaint {
                source: s.root,
                color: look::role("-exact-secondary-label", self.dark),
            }],
            (pane.0, pane.1 + (pane.3 - p.height) / 2.),
            ts,
        );
    }

    pub(super) fn split_hides_symbol(&self, node: &NodeRef<'_>) -> bool {
        self.split
            .as_ref()
            .is_some_and(|s| node.children().iter().any(|id| s.chevrons.contains(id)))
    }

    pub(super) fn split_parent<'a>(
        &self,
        kernel: &'a Kernel,
        node: &NodeRef<'_>,
    ) -> Option<(NodeRef<'a>, exact_kernel::Frame)> {
        let split = (self.split.as_ref()).and_then(|s| Some((s, s.column(node.id)?)));
        let parent = kernel.node(split.map(|(s, _)| s.within).or(node.parent)?)?;
        let mut frame = parent.frame;
        if let Some((_, column)) = split {
            // Perspective and its origin must use the child's block space.
            frame.x -= column.0;
            frame.y -= column.1;
        }
        Some((parent, frame))
    }

    pub(crate) fn split_port(&self, id: ViewId, mut rect: Rect4) -> Rect4 {
        if let Some(s) = self.split.as_ref().filter(|s| s.root == id) {
            rect.2 = rect.2.min(s.list_width);
        }
        rect
    }
}

pub(super) fn row_background(
    split: Option<&crate::presenter::split::Split>,
    node: &NodeRef<'_>,
    dark: bool,
) -> Option<[u8; 4]> {
    (split.and_then(|s| s.row) == Some(node.id)
        && !node
            .style
            .mask
            .union(node.style.written)
            .has(StyleId::BackgroundColor))
    .then(|| look::role("-exact-tertiary-fill", dark))
}
