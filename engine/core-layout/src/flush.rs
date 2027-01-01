//! Root revalidation and delta emission (`flush_at`) for `CoreLayoutDriver` (split from `lib.rs`
//! to stay under the 1,500-line source cap).
use super::*;
use alloc::borrow::Cow;
#[cfg(exact_native_slots)]
use observations::LAST_STEPS;
use observations::{MEASURED_PASSES, MOST_PASSES};

/// UIKit draws the buttons. A test without a host has its rules.
pub(super) const UIKIT: bool = cfg!(any(target_os = "ios", all(test, not(exact_host_appkit))));

/// The distances on both sides of a button's title, in 1/64 px. AppKit's push cell and UIKit add
/// 24 points to the title's width. From the first accessibility text size on, UIKit adds more,
/// also around a title with a size of its own. `body` is the reader's text size.
pub(super) fn title_insets(body: f32) -> i32 {
    let accessibility = [28., 33., 40., 47., 53.];
    let steps = accessibility.iter().filter(|&&size| body >= size).count() as i32;
    (24 + 4 * steps) * 64
}

// The box already adds authored padding. A UIKit title needs the fallback
// allowance only along axes whose insets the button still owns.
#[derive(Clone, Copy)]
pub(super) struct ButtonChrome {
    pub(super) standard: bool,
    /// The distances beside the title, or 0 where the box adds them.
    horizontal: i32,
    /// The box adds the distance on one side, and `horizontal` still counts both.
    pub(super) one_side: bool,
    vertical: bool,
    pub(super) column: bool,
    pub(super) gap: i32,
    pub(super) symbol_extent: i32,
    /// The host draws a title that is too wide on more lines, so the button grows with them.
    pub(super) wraps: bool,
    #[cfg(exact_host_appkit)]
    fitted_height: i32,
}

impl ButtonChrome {
    pub(super) fn for_title(style: &ComputedStyle, symbol_extent: i32, insets: i32) -> Self {
        use exact_core::style_ir::{StylePropId as P, StyleValue};
        let owns = |a, b| {
            !UIKIT || !(style.authored(P::PADDING) || (style.authored(a) && style.authored(b)))
        };
        let (column, gap) = style.caption_axis();
        let gap = match gap {
            StyleValue::Length(units) => units.max(0),
            StyleValue::Points(bits) => {
                let px = f32::from_bits(bits);
                if px.is_finite() && px > 0.0 {
                    (px * 64.0 + 0.5) as i32
                } else {
                    0
                }
            }
            _ => 0,
        };
        Self {
            standard: style.appearance != 2,
            horizontal: if owns(P::PAD_LEFT, P::PAD_RIGHT) {
                insets
            } else {
                0
            },
            one_side: UIKIT && style.authored(P::PAD_LEFT) != style.authored(P::PAD_RIGHT),
            vertical: owns(P::PAD_TOP, P::PAD_BOTTOM),
            column,
            gap,
            symbol_extent,
            wraps: false,
            #[cfg(exact_host_appkit)]
            fitted_height: 0,
        }
    }

    pub(super) fn dimensions(self, height: i32) -> [i32; 3] {
        #[cfg(exact_host_appkit)]
        if self.fitted_height > 0 {
            return [self.horizontal, 0, self.fitted_height];
        }
        [
            if self.standard { self.horizontal } else { 0 },
            if self.standard && self.vertical {
                12 * 64
            } else {
                0
            },
            if self.vertical { height } else { 0 },
        ]
    }
}

impl CoreLayoutDriver {
    /// Take new distances beside the title of each button. Returns whether a button has them.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn set_title_insets(&mut self, insets: i32) -> bool {
        if self.title_insets == insets {
            return false;
        }
        if self.txn_active {
            self.undo.push(DriverUndo::TitleInsets(self.title_insets));
        }
        self.title_insets = insets;
        let buttons: Vec<_> = self
            .nodes
            .iter()
            .filter(|(_, meta)| meta.kind == LayoutKind::Button)
            .filter_map(|(_, meta)| self.key_to_slot.find(&meta.key?).copied())
            .collect();
        for id in buttons {
            self.mark_button_dirty(id);
        }
        !self.dirty_buttons.is_empty()
    }

    /// Windows and UIKit wrap by default. AppKit wraps on request.
    fn wraps_title(button: &ComputedStyle, caption: Option<&ComputedStyle>) -> bool {
        let wraps = UIKIT || cfg!(windows);
        if !wraps && !cfg!(exact_host_appkit) {
            return false;
        }
        match ComputedStyle::title_line_break(caption, Some(button)) {
            0 => wraps,
            line_break => line_break == 2,
        }
    }

    /// Rebuild dirty native buttons and pop-ups once per flush after installing
    /// the session's `TextSource` (`LLP 1258.003` D1).
    fn flush_dirty_buttons(&mut self) {
        if !self.native_button_sizing || self.dirty_buttons.is_empty() {
            return;
        }
        for id in core::mem::take(&mut self.dirty_buttons) {
            if self.txn_active {
                self.undo.push(DriverUndo::DirtyButton(id, true));
            }
            let Some(button) = self.nodes.find(&slot_key(id)) else {
                continue;
            };
            let Some(key) = button.key.filter(|_| button.owns_caption()) else {
                continue;
            };
            #[cfg(exact_select_control)]
            if button.kind.is_select() {
                self.refresh_select(id, key);
                continue;
            }
            let style = &button.style;
            let mut joined = String::new();
            let mut caption_font = None;
            let mut symbol = None;
            let mut custom_caption = false;
            let first = self.collect_button_caption(
                button,
                &mut joined,
                &mut caption_font,
                &mut symbol,
                &mut custom_caption,
            );
            if joined.is_empty() {
                joined.push_str(button.text.trim());
            }
            let subtitle = if BUTTON_SUBTITLES {
                self.split_subtitle(button, &mut joined, &mut caption_font)
            } else {
                None
            };
            let mut face = symbol.and_then(|child| self.intrinsic.get(&child).copied());
            let mut titles = None;
            if self.looks_for_titles() {
                let mut captions = button.captions.iter().flat_map(|c| c.iter());
                titles = captions.find_map(|id| {
                    let titles = &self.reservations.get(id)?.text;
                    let caption = self.nodes.find(&slot_key(*id))?;
                    Some(match caption.cased(titles) {
                        Cow::Borrowed(_) => titles.clone(),
                        Cow::Owned(cased) => cased.into(),
                    })
                });
            }
            let effective_font =
                caption_font.unwrap_or_else(|| font_size(LayoutKind::Button, style));
            #[cfg(exact_button_metrics)]
            let measured = (!custom_caption && !titles.as_deref().is_some_and(leaf::uncaptured))
                .then(|| leaf::button::configured(style, &self.measurer.borrow()))
                .flatten();
            #[cfg(not(exact_button_metrics))]
            let _ = custom_caption;
            #[cfg(exact_button_metrics)]
            if let Some((configuration, metrics)) = measured {
                let face = symbol
                    .and_then(|id| metrics.symbol_size(&self.nodes.find(&slot_key(id))?.text))
                    .or(face);
                match leaf::button::ButtonLeaf::try_new(
                    configuration,
                    metrics,
                    joined,
                    titles.clone(),
                    face,
                ) {
                    Ok(leaf) => {
                        self.install_button_leaf(id, key, Rc::new(leaf));
                        // A new face can change only the cross size of a column child.
                        if let Some(parent) = self.job.tree().parent(key) {
                            self.job.mark_dirty(parent);
                        }
                        continue;
                    }
                    Err(title) => joined = title,
                }
            }
            let mut kept = None;
            if let (Some((width, _)), Some(id), Some(titles)) = (&mut face, symbol, &titles) {
                let old = self.face_rooms.first().and_then(|rooms| rooms.get(&id));
                let shown = [joined.as_str(), titles];
                let fit = self.fit_face(*width, old.copied(), shown, effective_font, style);
                if let Some((largest, room)) = fit {
                    kept = Some((id, (*width, room)));
                    *width = largest;
                }
            }
            // Keep the last cell measurement across source edits. The worker can
            // coalesce them and AppKit need not report an unchanged face again.
            #[cfg(all(exact_host_appkit, any(not(exact_core_product), exact_canvas_images)))]
            let symbol = symbol.filter(|_| face.is_none());
            let symbol_extent = symbol
                .and_then(|child| self.nodes.find(&slot_key(child)))
                .filter(|meta| meta.text.starts_with("symbol:"))
                .map_or(0, |meta| font_size(meta.kind, &meta.style).units.max(0));
            let insets = self.title_insets;
            #[cfg(exact_text_limit)]
            let insets = insets.min(title_insets(style.most_body()));
            let chrome = ButtonChrome {
                wraps: Self::wraps_title(style, first),
                ..ButtonChrome::for_title(style, symbol_extent, insets)
            };
            #[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
            let (effective_font, chrome) = {
                let size = style.button_configuration()[1];
                let sample = (size != 0 && chrome.standard && subtitle.is_none())
                    .then(|| {
                        self.measurer
                            .borrow()
                            .control_metrics(LayoutKind::Button, size)
                    })
                    .flatten();
                match sample {
                    Some([horizontal, fitted_height, points]) => {
                        let font = if custom_caption || style.text.font() {
                            effective_font
                        } else {
                            effective_font.resized(points, style.text.start)
                        };
                        (
                            font,
                            ButtonChrome {
                                horizontal,
                                fitted_height,
                                ..chrome
                            },
                        )
                    }
                    None => (effective_font, chrome),
                }
            };
            let mut leaf = leaf::CoreLeaf::with_natural(
                LayoutKind::Button,
                DriverText::from_owned(joined),
                titles,
                effective_font,
                face,
                Some(chrome),
                self.measurer.clone(),
                self.asked.clone(),
            );
            if let Some(subtitle) = subtitle {
                leaf.set_subtitle(subtitle);
            }
            let leaf: Rc<dyn MeasureLeaf> = match self.typography {
                Some(attach) => attach(leaf, style),
                None => Rc::new(leaf),
            };
            self.install_button_leaf(id, key, leaf);
            if let Some((symbol, room)) = kept {
                self.set_face_room(symbol, Some(room));
            }
        }
    }

    #[inline(always)]
    fn install_button_leaf(&mut self, id: SlotId, key: NodeKey, leaf: Rc<dyn MeasureLeaf>) {
        self.save_meta(id);
        self.job.txn_set_leaf(key, Some(leaf));
        if let Some(meta) = self.nodes.find_mut(&slot_key(id)) {
            meta.leaf_stale = false;
        }
        self.releafed.push(id);
    }

    pub async fn flush_at(
        &mut self,
        text: &TextSource,
        emit: &mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
        slices: &LayoutCheckpoints,
    ) -> Result<DriverStats, CoreFault> {
        unmounted!(self, "flush");
        self.poll_releases();
        #[cfg(exact_pane_queries)]
        self.refresh_queries(slices).await?;
        self.refresh_tables()?;
        system_spacing! { self.space_columns(text, slices).await?; }
        *self.measurer.borrow_mut() = text.clone();
        self.flush_dirty_buttons();
        self.follow_letters();
        self.summarize_measured_text(slices).await?;
        self.asked.host.set(0);
        let mut root_specs = core::mem::take(&mut self.root_specs);
        // Removing the last slot can clear a height that the card still uses.
        #[cfg(exact_native_slots)]
        let mut fit_slots = self
            .observations
            .as_ref()
            .is_some_and(|s| !s.slot_heights.is_empty());
        for &slot in &self.roots {
            slices.charge().await;
            let Some(meta) = self.nodes.find(&slot_key(slot)) else {
                continue;
            };
            let Some(viewport) = meta.viewport() else {
                continue;
            };
            let space = meta.root_space().unwrap_or_default();
            let w = LayoutUnit::from_raw(space.width);
            let h = LayoutUnit::from_raw(space.height);
            let cs = ConstraintSpace {
                available: [Available::Definite(w), Available::Definite(h)],
                percent_basis: [Some(w), Some(h)],
                writing: self.job.tree().style(viewport).writing,
                env: self.inline_env_revision(),
                ..Default::default()
            };
            #[cfg(exact_native_slots)]
            let cs = if meta.root.as_ref().is_some_and(|r| r.slot_top.is_some()) {
                fit_slots = true;
                let display = self.slot_display(meta.parent);
                if self.job.tree().style(viewport).display != display {
                    let mut style = viewport_style(space);
                    style.display = display;
                    style.size[1] = LengthValue::Auto;
                    self.job.txn_set_shared_style(viewport, Rc::new(style));
                }
                Self::slot_space(cs, w)
            } else {
                cs
            };
            root_specs.push((viewport, cs, Solver::Block));
        }
        let mut dirty_emit: Vec<SlotId> = core::mem::take(&mut self.releafed);
        let mut saved = dirty_emit.len()..dirty_emit.len();
        let mut dirty_seen = FlushMarks(
            core::mem::take(&mut self.dirty_seen),
            self.job.arena().clone(),
        );
        let mut stats = DriverStats::default();
        let (mut released, mut before) = (BTreeMap::new(), BTreeMap::new());
        let (mut again, mut quiet) = (self.starts_measured(), 0);
        #[cfg(exact_view_that_fits)]
        let mut chosen = BTreeMap::new();
        #[cfg(exact_view_that_fits)]
        self.measure_versions(true)?;
        // A box inside a version needs layouts of its own to be measured and to choose.
        // A box that shrinks beside another can offer less after each choice, until the last version.
        #[cfg(exact_view_that_fits)]
        let mut choices = 2 * MEASURED_PASSES * self.choosing_depth();
        #[cfg(exact_view_that_fits)]
        let mut places = Vec::new();
        let (mut pass, mut passes, mut first) = (1, 1, true);
        loop {
            let res = self
                .job
                .txn_revalidate_roots(&root_specs, slices)
                .await
                .map_err(refused)?;

            for index in 0..dirty_emit.len() {
                if index % 32 == 0 {
                    slices.charge().await;
                }
                let slot = dirty_emit[index];
                let key = slot_key(slot);
                if dirty_emit.len() > FlushMarks::LIMIT {
                    dirty_seen.0.insert(key);
                }
                let first = self.nodes.find(&key).and_then(|meta| {
                    let leaf = self.job.tree().measured_leaf(meta.key?)?;
                    let first = leaf.first_line();
                    let is_known = meta.baseline.raw() != BASELINE_NOT_KNOWN;
                    (is_known && meta.first_baseline != first).then_some(first)
                });
                if let Some(first) = first {
                    self.save_meta(slot);
                    self.nodes.find_mut(&key).unwrap().first_baseline = first;
                }
            }
            let mut any_moved = core::mem::take(&mut self.refixed);
            let removals = res.receipts.iter().flat_map(|(_, _, receipt)| &receipt.ops);
            let removals = removals.map(|op| match *op {
                ReceiptOp::Remove { key } => Some(key),
                _ => None,
            });
            let retired = res.retired.iter().copied().map(Some);
            for (i, key) in retired.chain(removals).enumerate() {
                if i % 32 == 0 {
                    slices.charge().await;
                }
                let Some(slot) = key.and_then(|key| self.scene_slot(key)) else {
                    continue;
                };
                self.save_meta(slot);
                if let Some(meta) = self.nodes.find_mut(&slot_key(slot)) {
                    any_moved |= meta.participates;
                    meta.participates = false;
                    meta.size = LayoutSize::default();
                    meta.placed_offset = LayoutPoint::default();
                    meta.placed_parent = None;
                    meta.baseline = LayoutUnit::ZERO;
                    meta.interior = None;
                }
                self.clear_inline_lines(slot);
                self.set_abs(slot, false);
                dirty_seen.push(&mut dirty_emit, slot);
            }
            for (receipt_root, is_layout_root, receipt) in res.receipts.iter() {
                let (receipt_root, is_layout_root) = (*receipt_root, *is_layout_root);
                // Removals are applied first. Where one took the boundary away, a box above it was
                // hidden in the turn, and what changed inside is hidden too.
                let slot = (!is_layout_root).then(|| self.scene_slot((receipt_root, 0)));
                let boundary = slot
                    .flatten()
                    .and_then(|slot| self.nodes.find(&slot_key(slot)));
                if boundary.is_some_and(|meta| !meta.participates) {
                    continue;
                }
                for (i, op) in receipt.ops.iter().enumerate() {
                    if i % 32 == 0 {
                        slices.charge().await;
                    }
                    let (slot, moved) = self.apply_geometry_op(op, receipt_root, is_layout_root);
                    any_moved |= moved;
                    if let Some(slot) = slot {
                        dirty_seen.push(&mut dirty_emit, slot);
                    }
                }
            }
            // The first pass's removals and geometry edits already saved each box.
            // Absolute boxes and observations can queue other slots after this point.
            if core::mem::take(&mut first) {
                saved.end = dirty_emit.len();
            }
            if any_moved {
                for (i, &slot) in self.abs_nodes.iter().enumerate() {
                    if i % 32 == 0 {
                        slices.charge().await;
                    }
                    dirty_seen.push(&mut dirty_emit, slot);
                }
            }

            stats.solver_work += u64::from(res.spent);
            stats.nodes_revalidated += u64::from(res.nodes_revalidated);
            stats.full_roots += u64::from(res.full_roots);
            stats.short_circuits += u64::from(res.short_circuits);
            stats.child_questions += u64::from(res.child_questions);
            #[cfg(debug_assertions)]
            {
                stats.measured_leaf_questions += u64::from(res.measured_leaf_questions);
            }
            // What reads the layout below waits for the versions that stay.
            #[cfg(exact_view_that_fits)]
            if choices > 0 && self.choose_versions(&mut chosen, &mut choices)? {
                if choices > 0 {
                    self.measure_versions(false)?;
                }
                continue;
            }
            if passes == MOST_PASSES {
                debug_assert!(false, "the insets still change after {passes} layouts");
                break;
            }
            #[cfg(exact_native_slots)]
            let resized = fit_slots
                && pass < LAST_STEPS
                && self.fit_slots(&mut root_specs, &mut dirty_emit, &mut dirty_seen);
            #[cfg(not(exact_native_slots))]
            let resized = false;
            // In the last round before the limit, a version that is taken back could not grow to its
            // full width again, and would seem to fit.
            #[cfg(exact_view_that_fits)]
            let resized = resized
                | (!dirty_emit.is_empty()
                    && pass + 1 < MEASURED_PASSES
                    && self.measure_hidden_again(&mut places)?);
            if !self
                .refresh_observations(slices, &mut dirty_emit, &mut released, &mut before, pass)
                .await?
                && !resized
            {
                break;
            }
            // A margin can move its own box out of the inset that it reads, and back without it. The
            // same two rounds then follow until the limit, so go there.
            quiet = if resized { 0 } else { quiet + 1 };
            if quiet > 1 && (3..MEASURED_PASSES).contains(&pass) && self.swings(&before, pass) {
                let skipped = (MEASURED_PASSES - 1 - pass) & !1;
                let known = core::mem::take(&mut before).into_iter();
                before = known
                    .map(|((id, at), had)| ((id, at + skipped), had))
                    .collect();
                pass += skipped;
            }
            if pass == MEASURED_PASSES && core::mem::take(&mut again) {
                self.start_again()?;
                released.clear();
                before.clear();
                #[cfg(exact_view_that_fits)]
                places.clear();
                pass = 0;
            }
            // The widths of versions can follow the insets. While an inset can still get smaller, no
            // choice binds.
            #[cfg(exact_view_that_fits)]
            if pass < MEASURED_PASSES {
                chosen.clear();
                choices = 2 * MEASURED_PASSES * self.choosing_depth();
            }
            #[cfg(exact_view_that_fits)]
            if choices > 0 {
                self.measure_versions(true)?;
            }
            pass += 1;
            passes += 1;
        }
        exact_core::layout_diagnostics! {
            if pass > MEASURED_PASSES {
                self.note_unsettled()?;
            }
        }
        let mut i = 0;
        while let Some(&slot) = dirty_emit.get(i) {
            if i % 32 == 0 {
                slices.charge().await;
            }
            let (at, key) = (i, slot_key(slot));
            i += 1;
            let Some(meta) = self.nodes.find(&key) else {
                continue;
            };
            #[cfg(exact_run_room)]
            if !self.text_runs.is_empty() {
                for image in self.images_of(slot) {
                    dirty_seen.push(&mut dirty_emit, image);
                }
            }
            let left = meta.travel_left().is_some();
            let delta = if meta.participates {
                let offset = self.placed_box_offset(slot, meta);
                let first_line = meta.first_baseline;
                #[cfg(exact_text_fit)]
                let [shrunk, first_line] =
                    crate::leaf::fit::settled(self, meta).unwrap_or([0, first_line]);
                PublishedDelta {
                    rect: Rect {
                        x: offset.x.raw(),
                        y: offset.y.raw(),
                        width: meta.size.width.raw(),
                        height: meta.size.height.raw(),
                    },
                    baseline: meta.baseline.raw(),
                    first_line,
                    #[cfg(exact_text_fit)]
                    shrunk,
                    participates: true,
                    interior: meta.interior.clone(),
                    left,
                }
            } else {
                #[cfg_attr(not(exact_run_room), allow(unused_mut))]
                let mut none = PublishedDelta::default();
                #[cfg(exact_run_room)]
                if meta.kind == LayoutKind::Image {
                    none.rect = self.image_box(slot).unwrap_or_default();
                }
                none
            };
            if meta.last_delta.as_ref() != Some(&delta) {
                // The children of such a scroll container move with the end of its content.
                if left || meta.last_delta.as_ref().is_some_and(|last| last.left) {
                    let boxes = meta.key.map(|key| self.job.tree().children(key));
                    for child in boxes.into_iter().flatten() {
                        if let Some(child) = self.scene_slot((*child, 0)) {
                            dirty_seen.push(&mut dirty_emit, child);
                        }
                    }
                    // A fixed box further inside takes back what a box around it has moved.
                    for &slot in &self.abs_nodes {
                        dirty_seen.push(&mut dirty_emit, slot);
                    }
                }
                let output = delta.to_delta(slot);
                if !saved.contains(&at) {
                    self.save_meta(slot);
                }
                self.nodes.find_mut(&key).unwrap().last_delta = Some(delta);
                emit(output)?;
            }
        }
        self.dirty_seen = core::mem::take(&mut dirty_seen.0);
        self.dirty_seen.reclaim(self.job.arena());
        dirty_emit.clear();
        if dirty_emit.capacity() > 256 {
            dirty_emit.shrink_to(64);
        }
        self.releafed = dirty_emit;
        root_specs.clear();
        self.root_specs = root_specs;
        stats.host_measurements = self.asked.host.get();
        Ok(stats)
    }
}
