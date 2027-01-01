//! Out-of-flow native modal dialog containing blocks (`HostBlock { width: Is(W), height: Fit(H) }`).
use super::*;
use crate::convert::POSITION;
use exact_core::style_ir::StyleValue;

/// The box a root is laid out in: its viewport, positioned so that it is the containing
/// block of a box with no positioned box above it.
pub(crate) fn viewport_style(space: Constraints) -> BoxStyle {
    let px = |units: i32| LengthValue::Px(units as f32 / 64.);
    BoxStyle {
        display: Display::Block,
        position: Position::Relative,
        size: [px(space.width), px(space.height)],
        ..Default::default()
    }
}

impl CoreLayoutDriver {
    pub(crate) fn viewport_box_style(&mut self, space: Constraints) -> Rc<BoxStyle> {
        if space == Constraints::default() {
            self.default_viewport
                .get_or_insert_with(|| Rc::new(viewport_style(space)))
                .clone()
        } else {
            Rc::new(viewport_style(space))
        }
    }

    pub(crate) fn document(&self, mut id: SlotId) -> Option<(SlotId, Constraints)> {
        loop {
            let meta = self.nodes.find(&slot_key(id))?;
            match meta.parent {
                Some(parent) => id = parent,
                None => return Some((id, meta.root_space().unwrap_or_default())),
            }
        }
    }

    /// Dialogs fit the block axis. Popovers fit both axes.
    pub(crate) fn fit_top_layer(
        &self,
        out: &mut BoxStyle,
        kind: LayoutKind,
        space: Constraints,
    ) -> Result<(), CoreFault> {
        if !OUT_OF_FLOW {
            return Err(CoreFault::LayoutRefused(LayoutRefusalKey::UnlinkedSolver));
        }
        let positioned = out.position == Position::Absolute;
        let dialog = kind == LayoutKind::Dialog;
        if !dialog {
            out.position = Position::Absolute;
        } else if out.position == Position::Static {
            out.position = Position::Relative;
        }
        // Pin both edges so an absolute Android sheet fills its viewport before
        // measuring its children. The solver still applies margins and max-width.
        #[cfg(exact_dialogs)]
        if dialog
            && out.position == Position::Absolute
            && out.size[0] == LengthValue::Auto
            && out.inset[1] == LengthValue::Auto
            && out.inset[3] == LengthValue::Auto
        {
            out.inset[1] = LengthValue::Px(0.);
            out.inset[3] = LengthValue::Px(0.);
        }
        let calc = self.job.tree().calc_table();
        let width = LayoutUnit::from_raw(space.width);
        let height = LayoutUnit::from_raw(space.height);
        for (axis, basis) in [width, height].into_iter().enumerate() {
            if axis == 0 && dialog {
                continue;
            }
            let sides = if axis == 0 { [1, 3] } else { [0, 2] };
            // Explicit insets and auto margins place the box in its document viewport.
            if positioned
                && sides
                    .iter()
                    .any(|&side| out.inset[side] != LengthValue::Auto)
            {
                continue;
            }
            for side in sides {
                out.inset[side] = LengthValue::Auto;
                if matches!(out.margin[side], LengthValue::Auto) {
                    out.margin[side] = LengthValue::Px(0.);
                }
            }
            if out.size[axis] == LengthValue::Auto {
                let edges = if out.box_sizing == BoxSizing::ContentBox {
                    pad_and_edges(&out.padding, out.border, Some(width), calc)
                        .map_err(|_| CoreFault::OutOfBounds)?
                        .1[axis]
                } else {
                    LayoutUnit::ZERO
                };
                let limit = (basis - edges).max(LayoutUnit::ZERO);
                let own = if out.max_size[axis].is_intrinsic_keyword() {
                    // An automatic width is already at most its max-content width, and an
                    // automatic height is its content's. Only min-content is a smaller limit.
                    if axis == 0 && out.max_size[0] == LengthValue::Keyword(SizeKeyword::MinContent)
                    {
                        out.size[0] = out.max_size[0];
                    }
                    limit
                } else {
                    resolve_length(out.max_size[axis], Some(basis), calc)
                        .map_err(|_| CoreFault::OutOfBounds)?
                        .unwrap_or(limit)
                };
                out.max_size[axis] =
                    LengthValue::Px(own.clamp(LayoutUnit::ZERO, limit).to_f64() as f32);
            }
        }
        Ok(())
    }

    pub(crate) fn styled_for(
        &mut self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) -> Result<(Rc<ComputedStyle>, Rc<BoxStyle>), CoreFault> {
        let space = kind
            .is_top_layer()
            .then(|| self.nodes.find(&slot_key(id)).and_then(|m| m.root_space()))
            .flatten()
            .unwrap_or_default();
        self.styled(id, kind, style, space)
    }

    pub(crate) fn apply_covered(&mut self, id: SlotId, covered: bool) -> Result<(), CoreFault> {
        if !set_member(&mut self.covered, id, covered) {
            return Ok(());
        }
        if self.txn_active {
            self.undo.push(DriverUndo::Covered(id, !covered));
        }
        self.restyle_slot(id)?;
        system_spacing! { self.mark_spacing(id); }
        Ok(())
    }

    pub(crate) fn set_viewport_space(&mut self, space: Constraints) {
        if self.viewport_space != space {
            if self.txn_active && self.viewport_space_before.is_none() {
                self.viewport_space_before = Some(self.viewport_space);
            }
            self.viewport_space = space;
        }
        if let Some(held) = self.env.as_deref_mut() {
            let vp = [space.width as f32 / 64., space.height as f32 / 64.];
            if held.viewport != vp {
                if self.txn_active && self.env_before.is_none() {
                    self.env_before = Some(Some(Box::new(*held)));
                }
                held.viewport = vp;
            }
        }
    }

    // The document size stays available for a fit-content height and for withdrawal.
    pub(super) fn dialog_size(&self, id: SlotId, space: Constraints) -> Constraints {
        let inner = self
            .observations
            .as_ref()
            .and_then(|s| s.containers.get(&id));
        inner.map_or(space, |&(width, height)| Constraints {
            width,
            height: height.unwrap_or(space.height),
        })
    }

    pub(super) fn resize_viewport(&mut self, viewport: NodeKey, size: Constraints) {
        // A viewport that fits its content or is shared gets a whole style.
        let pixels = [size.width, size.height].map(|units| units as f32 / 64.);
        if !self.job.txn_resize_root(viewport, pixels) {
            let style = self.viewport_box_style(size);
            self.job.txn_set_shared_style(viewport, style);
        }
        debug_assert!(*self.job.tree().style(viewport) == viewport_style(size));
    }

    /// The document and its top-layer boxes each have a solver viewport.
    pub(crate) fn resize_root(&mut self, id: SlotId, space: Constraints) -> Result<(), CoreFault> {
        self.save_meta(id);
        let meta = self
            .nodes
            .find_mut(&slot_key(id))
            .ok_or(CoreFault::StaleSlot)?;
        meta.root_mut().space = Some(space);
        let is_top = meta.kind.is_top_layer();
        if let Some(viewport) = meta.viewport() {
            let size = if is_top {
                self.dialog_size(id, space)
            } else {
                space
            };
            self.resize_viewport(viewport, size);
        }
        if is_top {
            self.restyle_slot(id)?;
        }
        Ok(())
    }

    /// Reparent a mounted non-root box when its kind enters or leaves a top-layer kind.
    pub(crate) fn reparent_modal(
        &mut self,
        id: SlotId,
        key: NodeKey,
        old_kind: LayoutKind,
        new_kind: LayoutKind,
    ) -> Result<(), CoreFault> {
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(());
        };
        let Some(parent) = meta.parent else {
            return Ok(());
        };
        if !old_kind.is_top_layer() && new_kind.is_top_layer() {
            let space = self.document(parent).ok_or(CoreFault::StaleSlot)?.1;
            let vp = self.viewport_box_style(space);
            let viewport = self.job.txn_insert_shared(None, vp);
            self.job.txn_reparent(key, viewport, 0);
            let meta = self.nodes.find_mut(&slot_key(id)).unwrap();
            meta.root = NodeMeta::root(Some(space), Some(viewport), false);
            if !self.roots.contains(&id) {
                self.top_layer.push(id);
                self.roots.push(id);
                if self.txn_active {
                    self.undo.push(DriverUndo::RootAdded(id));
                }
            }
        } else if old_kind.is_top_layer() && !new_kind.is_top_layer() {
            let old_vp = meta.viewport();
            let parent_key = self.key_of(parent).ok_or(CoreFault::StaleSlot)?;
            let at = self.job.tree().children(parent_key).len();
            self.job.txn_reparent(key, parent_key, at);
            if let Some(vp) = old_vp {
                self.job.txn_remove_begin(vp);
                let removed = self.job.txn_remove_step();
                debug_assert!(removed, "a modal viewport holds one box");
            }
            self.nodes.find_mut(&slot_key(id)).unwrap().root = None;
            if let Some(at) = self.roots.iter().position(|&r| r == id) {
                self.roots.remove(at);
                if self.txn_active {
                    self.undo.push(DriverUndo::RootRemoved { slot: id, at });
                }
            }
        }
        self.refit_canvas(parent)
    }

    pub(super) fn dom_offset(&self, slot: SlotId, meta: &NodeMeta) -> LayoutPoint {
        let Some(parent) = meta.parent else {
            return meta.placed_offset;
        };
        let owners = self.observations.as_ref().map(|o| &o.owners);
        let owner = |slot| owners?.get(&slot);
        let find = |slot: Option<SlotId>| Some((slot?, self.nodes.find(&slot_key(slot?))?));
        if meta.viewport().is_some() {
            let mut at = meta.placed_offset;
            #[cfg(exact_native_slots)]
            if let Some(top) = meta.root.as_ref().and_then(|r| r.slot_top) {
                at.y = at.y + top;
                return at;
            }
            if let Some(owner) = owner(slot) {
                let [top, _, _, left] = owner.clearance();
                at.x = at.x + LayoutUnit::from_raw(left);
                at.y = at.y + LayoutUnit::from_raw(top);
                return at;
            }
            let mut cur = find(Some(parent));
            while let Some((p, pm)) = cur {
                // A hidden box has no place to subtract. Nested top-layer boxes
                // share the document viewport, even when a sheet reports its own insets.
                if !pm.participates || pm.kind.is_top_layer() {
                    return meta.placed_offset;
                }
                let step = self.placed_box_offset(p, pm);
                at.x = at.x - step.x;
                at.y = at.y - step.y;
                cur = find(pm.parent.filter(|_| pm.viewport().is_none()));
            }
            return at;
        }
        let (placed_parent, at) = self.placement_past_tables(meta);
        // A mounted controller already places the pane. Subtracting intervening
        // static boxes again moves its content outside the controller.
        if placed_parent == self.key_of(parent) || owner(slot).is_some() {
            return at;
        }
        // The place of a box in its parent, both where the layout has them.
        let laid_out = |meta: &NodeMeta, parent| {
            let (placed_parent, mut at) = self.placement_past_tables(meta);
            let mut cur = find(Some(parent));
            while let Some((p, pm)) = cur.filter(|(_, pm)| pm.key != placed_parent) {
                let (next_parent, mut step) = self.placement_past_tables(pm);
                let mut above = next_parent.and_then(|key| self.key_to_slot.find(&key).copied());
                if pm.parent.is_none() || pm.viewport().is_some() {
                    step = self.dom_offset(p, pm);
                    above = None;
                }
                at.x = at.x - step.x;
                at.y = at.y - step.y;
                if next_parent == placed_parent {
                    break;
                }
                cur = find(above.or(pm.parent));
            }
            at
        };
        let mut at = laid_out(meta, parent);
        // A reported page is published away from its place in the layout. A fixed box goes with it
        // along an axis without an inset and keeps to its container along one with an inset.
        let kept = |meta: &NodeMeta| {
            let fixed = POSITION[usize::from(meta.style.position)] == Position::Fixed;
            let inset = meta.style.insets.map(|v| fixed && v != StyleValue::Auto);
            [inset[1] || inset[3], inset[0] || inset[2]]
        };
        let [mut x, mut y] = kept(meta);
        let mut cur = find(Some(parent)).filter(|_| owners.is_some_and(|o| !o.is_empty()));
        while let Some((p, pm)) = cur.filter(|(_, pm)| (x || y) && pm.key != placed_parent) {
            if let Some(up) = pm.parent.filter(|_| owner(p).is_some()) {
                let (to, from) = (laid_out(pm, up), self.placement_past_tables(pm).1);
                at.x = if x { at.x + to.x - from.x } else { at.x };
                at.y = if y { at.y + to.y - from.y } else { at.y };
            } else {
                // A fixed box around this one that keeps to the same container ends the search.
                let [kept_x, kept_y] = kept(pm);
                (x, y) = (x && !kept_x, y && !kept_y);
            }
            cur = find(pm.parent);
        }
        at
    }

    pub(crate) fn scene_slot(&self, key: SceneKey) -> Option<SlotId> {
        let named = key.1 == 0 && !key.0.is_anonymous_text();
        named.then(|| self.key_to_slot.find(&key.0).copied())?
    }

    pub(crate) fn apply_geometry_op(
        &mut self,
        op: &ReceiptOp,
        root: NodeKey,
        layout_root: bool,
    ) -> (Option<SlotId>, bool) {
        // A boundary receipt changes its contents. Its placement belongs to the parent.
        let place = |key: SceneKey| layout_root || key.0 != root;
        let (key, shown, placement) = match op {
            ReceiptOp::Insert {
                key,
                shown,
                placement,
            } => (
                *key,
                Some(shown),
                place(*key).then_some((placement.parent, placement.offset)),
            ),
            ReceiptOp::Update { key, shown } => (*key, Some(shown), None),
            ReceiptOp::Replace {
                key,
                parent,
                offset,
            } if place(*key) => (*key, None, Some((*parent, *offset))),
            _ => return (None, false),
        };
        let Some(slot) = self.scene_slot(key) else {
            let moved = self.table_record_anon_placement(key.0, placement.map(|(_, o)| o));
            return (None, moved && placement.is_some());
        };
        self.save_meta(slot);
        if let Some(meta) = self.nodes.find_mut(&slot_key(slot)) {
            if let Some(shown) = shown {
                meta.participates = true;
                meta.size = shown.size;
                let first = shown.first_baseline;
                let is_unread = Baselines::is_unread(first);
                let is_leaf = Self::is_measured_leaf(meta.kind);
                // The layout of a box of boxes can have an old baseline.
                meta.baseline = if is_unread || !is_leaf {
                    LayoutUnit::from_raw(BASELINE_NOT_KNOWN)
                } else {
                    first.clamp(LayoutUnit::ZERO, shown.size.height)
                };
                let next_interior = box_interior(shown, self.job.arena(), meta.kind);
                if meta.interior.as_deref().copied() != next_interior {
                    meta.interior = next_interior.map(Rc::new);
                }
                meta.first_baseline = if !is_leaf {
                    0
                } else if is_unread {
                    BASELINE_NOT_KNOWN
                } else {
                    meta.key
                        .and_then(|key| self.job.tree().measured_leaf(key))
                        .map_or(0, |leaf| leaf.first_line())
                };
            }
            if let Some((parent, offset)) = placement {
                let placed = parent.map(|(key, _)| key);
                meta.placed_parent = placed;
                meta.placed_offset = offset;
                let dom = meta.parent;
                self.set_abs(slot, dom.is_some_and(|p| self.key_of(p) != placed));
            }
        }
        if let Some(shown) = shown {
            let lines = shown.scrolls_or_has_lines && self.inline.is_some();
            let lines = lines.then(|| self.job.arena().with(shown.layout, |f| f.lines));
            self.record_inline_lines(slot, lines.flatten());
        }
        (Some(slot), placement.is_some())
    }
}

fn box_interior(
    shown: &ShownBox,
    arena: &FragmentArena,
    kind: LayoutKind,
) -> Option<LayoutInterior> {
    let field = cfg!(any(exact_native, feature = "field-insets"))
        && matches!(kind, LayoutKind::Field | LayoutKind::TextArea);
    let has_insets = matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
        || field
        || cfg!(all(exact_native, exact_select_control)) && kind.is_select();
    let reported = if has_insets {
        // Where fields have margins of their own, the engine tells a written zero from none.
        field && FIELD_MARGINS || shown.has_edges
    } else {
        shown.scrolls_or_has_lines
    };
    if !reported {
        return None;
    }
    arena.with(shown.layout, |f| {
        let (p, b) = (f.padding, f.border);
        if has_insets {
            let edges = [
                p.top + b.top,
                p.right + b.right,
                p.bottom + b.bottom,
                p.left + b.left,
            ];
            return Some(LayoutInterior::FieldInsets(edges.map(LayoutUnit::raw)));
        }
        let padding = [p.top.raw(), p.right.raw(), p.bottom.raw(), p.left.raw()];
        scroll_bounds(f.scroll.as_deref().copied(), padding).map(LayoutInterior::Scroll)
    })
}

fn scroll_bounds(scroll: Option<ScrollGeometry>, padding: [i32; 4]) -> Option<ScrollBounds> {
    scroll.map(|s| ScrollBounds {
        left: s.port.x.raw(),
        top: s.port.y.raw(),
        width: s.port.width.raw(),
        height: s.port.height.raw(),
        overflow_width: s.overflow.width.raw(),
        overflow_height: s.overflow.height.raw(),
        overflow_bottom: s.overflow.y.raw().saturating_add(s.overflow.height.raw()),
        padding,
    })
}

/// A solver's refusal under the name the author reads.
pub(crate) fn refused(refusal: LayoutRefusal) -> CoreFault {
    use LayoutRefusalKey as Key;
    CoreFault::LayoutRefused(match refusal {
        LayoutRefusal::GridTrackLimit { .. } => Key::GridTrackLimit,
        LayoutRefusal::UnsupportedWritingMode => Key::WritingMode,
        LayoutRefusal::UnlinkedSolver("flex") => Key::UnlinkedFlex,
        LayoutRefusal::UnlinkedSolver("grid") => Key::UnlinkedGrid,
        LayoutRefusal::UnlinkedSolver("inline" | "shaping") => Key::UnlinkedInline,
        LayoutRefusal::UnlinkedSolver("columns") => Key::UnlinkedColumns,
        LayoutRefusal::UnlinkedSolver(_) => Key::UnlinkedSolver,
        LayoutRefusal::UnsupportedSpace | LayoutRefusal::Busy => Key::Space,
        LayoutRefusal::UnsupportedFragmentation(_) => Key::Fragmentation,
        // A sizing keyword only a flex container reads, on a box none reads it for, is a
        // size the box cannot take. The core's styles carry no such keyword.
        LayoutRefusal::InvalidLength(_) | LayoutRefusal::MisplacedFlexItemKeywords => Key::Length,
        LayoutRefusal::Leaf(_) => Key::Leaf,
        LayoutRefusal::UnknownNode => Key::Node,
    })
}

#[test]
fn reversed_vertical_travel_is_independent_of_horizontal_overflow() {
    let px = |n| LayoutUnit::from_raw(n * 64);
    let port = LayoutRect {
        width: px(200),
        height: px(100),
        ..Default::default()
    };
    let overflow = LayoutRect {
        y: px(-80),
        width: px(300),
        height: px(180),
        ..Default::default()
    };
    let bounds = scroll_bounds(Some(ScrollGeometry { port, overflow }), [0; 4]).unwrap();
    assert_eq!(bounds.overflow_bottom, px(100).raw());
    assert_eq!(bounds.travel(), (100., 80.));
}

/// A window that is resized gives its viewport, and that of a dialog over it, their new size
/// without a new style. The boxes are those of a page opened at that size.
#[test]
fn a_resized_window_keeps_the_styles_of_its_viewports() {
    use exact_core::style_ir::StyleValue;
    let slot = |slot| SlotId {
        slot,
        generation: 1,
    };
    let ids @ [page, _, dialog, _] = [1, 2, 3, 4].map(slot);
    let space = |width, height| Constraints::new(width * 64, height * 64);
    let flush = |driver: &mut CoreLayoutDriver, boxes: &mut [Rect; 4]| {
        driver
            .flush_sync(&TextSource::default(), &mut |delta| {
                boxes[ids.iter().position(|&id| id == delta.id).unwrap()] = delta.rect;
                Ok(())
            })
            .unwrap();
    };
    let opened = |space| {
        let mut solvers = SolverRegistry::new(exact_layout_block::block_factory);
        solvers.register_measured_leaves();
        let mut driver = CoreLayoutDriver::new(solvers);
        let mut half = ComputedStyle::default();
        (half.width, half.height) = (StyleValue::Percent(5000), StyleValue::Percent(5000));
        driver.begin();
        for (id, parent, kind) in [
            (page, None, LayoutKind::Container),
            (ids[1], Some(page), LayoutKind::Container),
            (dialog, Some(page), LayoutKind::Dialog),
            (ids[3], Some(dialog), LayoutKind::Container),
        ] {
            let space = parent.is_none().then_some(space);
            assert!(driver.mount(id, parent, kind, &half, "", space).unwrap());
        }
        let mut boxes = [Rect::default(); 4];
        flush(&mut driver, &mut boxes);
        while !driver.commit() {}
        (driver, boxes)
    };
    let styles = |driver: &CoreLayoutDriver| {
        [page, dialog].map(|id| {
            let viewport = driver
                .nodes
                .find(&slot_key(id))
                .unwrap()
                .viewport()
                .unwrap();
            core::ptr::from_ref(driver.job.tree().style(viewport))
        })
    };
    let first = space(320, 480);
    let (mut driver, mut boxes) = opened(first);
    let before = styles(&driver);
    for undone in [false, true] {
        for size in [space(200, 480), space(500, 480), space(500, 300), first] {
            let (space_before, boxes_before) = (driver.viewport_space, boxes);
            driver.begin();
            driver.constrain_root(page, size).unwrap();
            assert_eq!(styles(&driver), before);
            flush(&mut driver, &mut boxes);
            assert_eq!(boxes, opened(size).1, "{size:?}");
            if undone {
                while driver.rollback().is_none() {}
                boxes = boxes_before;
                let viewport = driver
                    .nodes
                    .find(&slot_key(page))
                    .unwrap()
                    .viewport()
                    .unwrap();
                assert!(*driver.job.tree().style(viewport) == viewport_style(space_before));
            } else {
                while !driver.commit() {}
            }
        }
    }
}
