use super::*;
use exact_engine_api::{
    ControllerMargins, ScrollMeasurement, SegmentRect, SheetGeometry, WindowFrames,
};

fn measurement(([edges, frame, content], phase): ([[f32; 4]; 3], u8)) -> ScrollMeasurement {
    let rect = |[x, y, w, h]: [f32; 4]| SegmentRect::new(x, y, w, h);
    ScrollMeasurement {
        phase,
        gutters: [0; 2],
        adjusted: insets(edges),
        frame: rect(frame),
        content: rect(content),
    }
}

const NO_BANDS: NativeReport<'static> = NativeReport::chain(&[]);

/// Whether `row` is an authored `aside toolbarPlacement="sidebar"` without `appearance="none"`.
#[cfg(any(
    not(exact_core_no_std),
    all(
        exact_native,
        exact_host_appkit,
        any(not(exact_core_product), exact_custom_sidebar)
    )
))]
pub(crate) fn is_custom_sidebar_aside(row: &exact_core::scene_delta::TextNode) -> bool {
    row.properties
        .string(exact_core::scene_delta::StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "aside")
        && row.properties.carried().is_some_and(|c| {
            matches!(
                c.get(PropId::ToolbarPlacement as u16),
                Some(exact_core::scene_delta::columns::Value::Str(s))
                    if s.with_str(|w| w == "sidebar")
            )
        })
        && !row.layout.is_some_and(|l| l.appearance & 0x0b == 10)
}

/// Walk the published tree in document order, skipping hidden subtrees.
#[cfg(any(
    not(exact_core_no_std),
    all(
        exact_native,
        exact_host_appkit,
        any(not(exact_core_product), exact_custom_sidebar)
    )
))]
pub(crate) fn select_custom_sidebar_aside(
    core: &exact_core::CoreSession,
    numbers: &exact_core::scene_names::NodeNumbers,
    projection: &crate::publication::Projection,
) -> Option<u32> {
    let entries = projection.tables.sides.entries.values();
    let covered = (entries.len() != 0)
        .then(|| exact_scene::Snapshot::covered_entry_roots(entries.map(|(entry, _)| *entry)));
    let reader = core.reader();
    let mut stack: alloc::vec::Vec<u32> = projection.tables.roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        if covered.as_ref().is_some_and(|roots| roots.contains(&id)) {
            continue;
        }
        let Some(slot) = numbers.id(id) else { continue };
        let Some(idx) = projection.rows.index(slot) else {
            continue;
        };
        let Some(row) = reader.get(slot) else {
            continue;
        };
        if row
            .layout
            .is_some_and(|l| l.display == exact_core::style_ir::Display::None)
        {
            continue;
        }
        if is_custom_sidebar_aside(&row) {
            return Some(id);
        }
        stack.extend(projection.tables.items[idx].children.iter().rev().copied());
    }
    None
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Single engine-chosen custom sidebar `aside` for the currently published revision.
    #[cfg(not(exact_core_no_std))]
    pub(crate) fn selected_custom_sidebar(&self) -> Option<u32> {
        if !self.view.sites.custom_sidebar() {
            return None;
        }
        let session = self.session.as_ref()?;
        let projection = self.view.last.as_ref()?;
        select_custom_sidebar_aside(session.core(), &self.view.numbers, projection)
    }

    /// Requested UIKit view measurements. Bit zero selects layout regions,
    /// bit one selects the readable content guide. Bits two through five
    /// restrict regions to the requested families when nonzero. Bit six selects
    /// the arrangement of the pane around the view and bit seven the bar's guide.
    /// Bits eight through ten select size classes, accessory environment and tab presentation.
    pub fn next_view_geometry(&self, cursor: &mut usize) -> Option<(ContentOwnerId, u16)> {
        if self.view.status.in_flight() || self.view.status.recovering() {
            return None;
        }
        let session = self.session.as_ref()?;
        let snapshot = self.view.scene.snapshot();
        while let Some((slot, fields)) = session.next_view_target(cursor) {
            let Some(node) = self.view.numbers.held(slot) else {
                continue;
            };
            let Some(item) = snapshot.item(node) else {
                continue;
            };
            let generation = item.node.generation;
            if session.shown_target(&self.view.numbers, node, generation) == Some(slot) {
                return Some((ContentOwnerId { node, generation }, fields));
            }
        }
        None
    }

    pub fn update_view_geometry(
        &mut self,
        revision: u64,
        owner: ContentOwnerId,
        regions: exact_engine_api::LayoutRegions,
        guide: Option<SafeAreaInsets>,
        bar: Option<SafeAreaInsets>,
        placement: u16,
    ) -> Verdict {
        let [arrangement, classes] = placement.to_le_bytes();
        if (arrangement >> 4) & 7 > 5
            || arrangement & 0xf0 == 0x80
            || classes & 15 > 2
            || (classes >> 4) & 3 > 2
            || classes >> 6 > 2
        {
            return Verdict::AppRefused;
        }
        let bands = regions.units();
        if regions.present && bands.is_none() {
            return Verdict::AppRefused;
        }
        let units = |guide: Option<SafeAreaInsets>| {
            guide.map_or(Some(None), |g| {
                LayoutEnv::edges_units(inset_edges(g)).map(Some)
            })
        };
        let (Some(guide), Some(bar)) = (units(guide), units(bar)) else {
            return Verdict::AppRefused;
        };
        let sample = ViewSample {
            regions: bands,
            guide,
            bar,
            arrangement,
            classes,
        };
        self.report_geometry(revision, owner, 0, |_, session, slot| {
            session.set_view_geometry(slot, owner.generation, sample)
        })
    }

    /// Return only mounted scroll ports requested by a geometry reader.
    pub fn next_scroll_geometry(&self, cursor: &mut usize) -> Option<(ContentOwnerId, u8)> {
        self.next_acknowledged_scroll_geometry(cursor)
            .map(|(id, fields, _)| (id, fields))
    }

    pub fn next_acknowledged_scroll_geometry(
        &self,
        cursor: &mut usize,
    ) -> Option<(ContentOwnerId, u8, Option<ScrollMeasurement>)> {
        if self.view.status.in_flight() || self.view.status.recovering() {
            return None;
        }
        self.next_projected_scroll_geometry(cursor)
    }

    /// The worker pins these identities to its outgoing frame. Reports still
    /// require the matching revision to have been acknowledged.
    pub fn next_projected_scroll_geometry(
        &self,
        cursor: &mut usize,
    ) -> Option<(ContentOwnerId, u8, Option<ScrollMeasurement>)> {
        #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
        if self.reads_scroll_metrics() {
            return self.next_measured_scroller(cursor);
        }
        if !DATA {
            return None;
        }
        let session = self.session.as_ref()?;
        let snapshot = self.view.scene.snapshot();
        while let Some((slot, fields, measured)) = session.next_scroll_target(cursor) {
            let Some(node) = self.view.numbers.held(slot) else {
                continue;
            };
            let Some(item) = snapshot.item(node) else {
                continue;
            };
            let generation = item.node.generation;
            if item.node.flags & exact_scene::flag::SCROLLS != 0
                && session.shown_target(&self.view.numbers, node, generation) == Some(slot)
            {
                let prior = measured.filter(|(stamp, _)| *stamp == generation);
                let prior = prior.map(|(_, values)| measurement(values));
                return Some((ContentOwnerId { node, generation }, fields, prior));
            }
        }
        None
    }

    pub(crate) fn reads_scroll_metrics(&self) -> bool {
        exact_core_plan::SCROLL_METRICS && self.admitted.used().contains_key("stdlib.scrollMetrics")
    }

    /// Whether a reader needs each movement of this scroller.
    pub(crate) fn reads_offsets(&self, _node: u32) -> bool {
        #[cfg(exact_visible_visits)]
        if self.scrolls_pane(_node) {
            return true;
        }
        #[cfg(all(
            exact_native,
            exact_pointer_capture,
            any(exact_pointer_events, exact_host_appkit)
        ))]
        if self.view.sites.pointer == Some(crate::carried::PointerListeners::Capture) {
            return true;
        }
        self.reads_scroll_metrics() || self.reads_places()
    }

    /// Whether an action can ask where an element is in the window, of a host that says what
    /// it moves itself, or what is under a point.
    pub fn reads_places(&self) -> bool {
        cfg!(feature = "placed-boxes") && self.admitted.used().contains_key("stdlib.frame")
            || self.reads_points()
    }

    /// Whether an action can ask what is under a point, or under the pointer.
    pub fn reads_points(&self) -> bool {
        let used = self.admitted.used();
        let mut keys = exact_core_plan::POINT_KEYS.iter();
        let target = |record| {
            self.plan
                .optional_fields(record)
                .any(|field| field == "target")
        };
        exact_core_plan::POINT_READS
            && (keys.any(|key| used.contains_key(*key))
                || cfg!(feature = "pointer-events")
                    && (target("PointerEvent")
                        || exact_core_plan::DOWN_CAPTURE && self.plan.captures_down())
                || cfg!(not(any(exact_native, exact_core_product))) && target("MouseEvent"))
    }

    /// `scrollMetrics` can name any scroller when an action runs, so the host reports the
    /// insets of each, with the fields that a resource reads of the same one.
    #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
    fn next_measured_scroller(
        &self,
        cursor: &mut usize,
    ) -> Option<(ContentOwnerId, u8, Option<ScrollMeasurement>)> {
        const ADJUSTED: u8 = 1;
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let snapshot = self.view.scene.snapshot();
        while let Some(item) = snapshot.item_at(*cursor) {
            *cursor += 1;
            let (node, generation) = (item.node.node, item.node.generation);
            if item.node.flags & exact_scene::flag::SCROLLS == 0 {
                continue;
            }
            let Some(slot) = self.view.numbers.resolve(&reader, node) else {
                continue;
            };
            let current = |stamp: &u32| *stamp == generation;
            let edges = self.view.measured.as_ref();
            let edges = edges.and_then(|measured| measured.insets.get(&slot));
            let edges = edges.filter(|(stamp, _)| current(stamp));
            let (fields, measured) = session.scroll_request(slot).unwrap_or_default();
            let prior = edges.map(|(_, edges)| {
                let values = measured.filter(|(stamp, _)| current(stamp));
                let ([_, frame, content], phase) =
                    values.map(|(_, values)| values).unwrap_or_default();
                measurement(([*edges, frame, content], phase))
            });
            let owner = ContentOwnerId { node, generation };
            return Some((owner, fields | ADJUSTED, prior));
        }
        None
    }

    /// Observe one native layout without changing the port's policy or position.
    pub fn update_scroll_geometry(
        &mut self,
        revision: u64,
        owner: ContentOwnerId,
        sample: Option<ScrollMeasurement>,
    ) -> Verdict {
        let values = if let Some(sample) = sample {
            let edges = inset_edges(sample.adjusted);
            if sample.phase > 4
                || !edges.into_iter().all(f32::is_finite)
                || !sample.frame.is_valid()
                || !sample.content.is_valid()
            {
                return Verdict::AppRefused;
            }
            let rect = |r: SegmentRect| [r.x, r.y, r.width, r.height];
            Some((
                [edges, rect(sample.frame), rect(sample.content)],
                sample.phase,
            ))
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        let mut refused = false;
        let verdict = self.report_geometry(
            revision,
            owner,
            exact_scene::flag::SCROLLS,
            |view, session, slot| {
                #[cfg(not(target_os = "macos"))]
                let resized = false;
                #[cfg(target_os = "macos")]
                let resized = {
                    let gutters = sample.map_or([0; 2], |s| s.gutters);
                    if session.scroll_gutters(slot) != gutters {
                        if session.set_scroll_gutters(slot, gutters).is_err() {
                            refused = true;
                            return false;
                        }
                        true
                    } else {
                        false
                    }
                };
                #[cfg(any(exact_scroll_metrics, not(exact_core_product)))]
                {
                    // A scroller that left its window has no bars around it.
                    let edges = values.map(|([edges, ..], _)| (owner.generation, edges));
                    if view.measured.is_some() || edges.is_some() {
                        let insets = &mut view.measured.get_or_insert_default().insets;
                        let old = match edges {
                            Some(edges) => insets.insert(slot, edges),
                            None => insets.remove(&slot),
                        };
                        if old != edges {
                            insets.retain(|slot, _| view.numbers.held(*slot).is_some());
                            view.forget_frames();
                        }
                    }
                }
                #[cfg(all(exact_core_product, not(exact_scroll_metrics)))]
                let _ = view;
                (DATA && session.set_scroll_geometry(slot, owner.generation, values)) || resized
            },
        );
        #[cfg(target_os = "macos")]
        if refused {
            return Verdict::AppRefused;
        }
        verdict
    }

    fn report_geometry(
        &mut self,
        revision: u64,
        owner: ContentOwnerId,
        flags: u32,
        apply: impl FnOnce(
            &mut PublicationState<SELECT>,
            &mut exact_core_plan::Session<DATA, SELECT>,
            exact_core::SlotId,
        ) -> bool,
    ) -> Verdict {
        if revision == 0 || self.view.status.in_flight() || self.view.status.recovering() {
            return Verdict::Idle;
        }
        let snapshot = self.view.scene.snapshot();
        if revision != snapshot.header.revision
            || !snapshot.item(owner.node).is_some_and(|item| {
                item.node.flags & flags == flags && item.node.generation == owner.generation
            })
        {
            return Verdict::StaleGeneration;
        }
        drop(snapshot);
        let Some(session) = self.session.as_mut() else {
            return Verdict::Idle;
        };
        let Some(slot) = session.shown_target(&self.view.numbers, owner.node, owner.generation)
        else {
            return Verdict::StaleGeneration;
        };
        if !apply(&mut self.view, session, slot) {
            return Verdict::Idle;
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }

    /// Supply a mounted route's allocation, or withdraw it to resume projected sizing.
    pub fn update_owner(&mut self, owner: ContentOwnerId, report: Option<OwnerSample>) -> Verdict {
        #[cfg(exact_host_appkit)]
        let report = report.map(|mut sample| {
            sample.safe_area = window::clearance(sample.safe_area);
            sample
        });
        self.report_owner(owner, report, None, None, None, NO_BANDS)
    }

    /// Accept a sheet's allocation and its presentation hierarchy together.
    pub fn update_sheet(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        g: SheetGeometry,
    ) -> Verdict {
        self.appkit_owner(owner, report, g, None)
    }

    /// An embedded column has a split parent and shares the document window.
    #[cfg(exact_host_appkit)]
    pub fn update_column(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        g: SheetGeometry,
        frames: WindowFrames,
    ) -> Verdict {
        self.appkit_owner(owner, report, g, Some(frames))
    }

    fn appkit_owner(
        &mut self,
        owner: ContentOwnerId,
        mut report: OwnerSample,
        g: SheetGeometry,
        column: Option<WindowFrames>,
    ) -> Verdict {
        use window::band;
        // The sheet's pane is also its content view and window root.
        let (content, root, pane, parent) = match column {
            Some(f) => (f.content, f.content_safe, g.pane_safe, 0),
            None => (g.pane, report.safe_area, report.safe_area, 1),
        };
        let mut chain = [
            band(0, g.pane, Some(pane)),
            band(parent, g.presenter, Some(g.presenter_safe)),
            band(2, g.session, Some(g.session_safe)),
            band(3, content, Some(root)),
            band(4, content, Some(root)),
            band(6, content, Some(g.content)),
            band(7, g.display, (g.has_screen == 1).then_some(g.screen)),
        ];
        if column.is_some() {
            chain[0].kinds = 8;
            chain[1].kinds = 4;
        }
        let native = NativeReport {
            auxiliary: (g.has_screen == 1 && g.reads_auxiliary).then_some(&g.auxiliary),
            ..NativeReport::chain(&chain)
        };
        if g.has_screen > 1 || !native.valid_appkit() {
            return Verdict::AppRefused;
        }
        report.safe_area = window::clearance(report.safe_area);
        let margins = column.map(|_| [0.; 2].into());
        self.report_owner(owner, Some(report), None, margins, None, native)
    }

    /// Report physical occupancy in the mounted controller's own coordinates.
    pub fn update_owner_with_keyboard(
        &mut self,
        owner: ContentOwnerId,
        report: Option<OwnerSample>,
        keyboard: f32,
    ) -> Verdict {
        self.report_owner(owner, report, Some(keyboard), None, None, NO_BANDS)
    }

    /// Install the local margin of an inset list before opening the session.
    pub fn set_grouped_card_floor(&mut self, points: f32) -> Result<(), &'static str> {
        self.host.grouped_card_floor = Some(
            exact_core::layout_seam::point_units(points)
                .map_err(|_| "invalid grouped list margin")?,
        );
        Ok(())
    }

    /// Report one controller's allocation and physical minimum margins atomically.
    pub fn update_controller(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        keyboard: Option<f32>,
        minimum: [f32; 2],
    ) -> Verdict {
        let margins = Some(minimum.into());
        self.report_owner(owner, Some(report), keyboard, margins, None, NO_BANDS)
    }

    /// Submit the measured regions with the same allocation and keyboard sample.
    pub fn update_controller_regions(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        keyboard: Option<f32>,
        minimum: [f32; 2],
        regions: exact_engine_api::LayoutRegions,
    ) -> Verdict {
        self.update_controller_chain(owner, report, keyboard, minimum, regions, &[])
    }

    /// The chain and allocation describe the same mounted controller at the same instant.
    pub fn update_controller_chain(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        keyboard: Option<f32>,
        minimum: [f32; 2],
        regions: exact_engine_api::LayoutRegions,
        chain: &[exact_core_plan::NativeBand],
    ) -> Verdict {
        let native = NativeReport::chain(chain);
        self.update_controller_native(owner, report, keyboard, minimum, regions, native)
    }

    pub fn update_controller_native(
        &mut self,
        owner: ContentOwnerId,
        report: OwnerSample,
        keyboard: Option<f32>,
        minimum: impl Into<ControllerMargins>,
        regions: exact_engine_api::LayoutRegions,
        chain: NativeReport<'_>,
    ) -> Verdict {
        if !chain.valid() {
            return Verdict::AppRefused;
        }
        let bands = regions.units();
        if regions.present && bands.is_none() {
            return Verdict::AppRefused;
        }
        self.report_owner(
            owner,
            Some(report),
            keyboard,
            Some(minimum.into()),
            bands,
            chain,
        )
    }

    fn report_owner(
        &mut self,
        owner: ContentOwnerId,
        report: Option<OwnerSample>,
        keyboard: Option<f32>,
        minimum: Option<ControllerMargins>,
        regions: Option<[[i32; 4]; 5]>,
        chain: NativeReport<'_>,
    ) -> Verdict {
        let next = if let Some(sample) = report {
            if sample.cover > 1 {
                return Verdict::AppRefused;
            }
            let Some(mut block) = exact_core_plan::OwnerBlock::from_points(
                sample.width,
                sample.height,
                inset_edges(sample.safe_area),
                sample.cover == 1,
            ) else {
                return Verdict::AppRefused;
            };
            block.regions = regions;
            if let Some(widths) = chain.bands.first().and_then(|b| b.bar_widths()) {
                block.bar = widths;
            }
            if let Some(height) = keyboard {
                if !height.is_finite() || height < 0. || height > sample.height {
                    return Verdict::AppRefused;
                }
                block.keyboard = Some((f64::from(height) * 64. + 0.5) as i32);
            }
            if let Some(margins) = minimum {
                let sides = [margins.left, margins.right];
                let Ok(top) = exact_core::layout_seam::point_units(margins.first_section_top)
                else {
                    return Verdict::AppRefused;
                };
                block.first_section_top = top;
                if sides
                    .iter()
                    .any(|&v| !v.is_finite() || v < 0. || v > sample.width)
                {
                    return Verdict::AppRefused;
                }
                block.grouped_card_floor = self.host.grouped_card_floor;
                block.minimum_margins = Some(sides.map(|v| (f64::from(v) * 64. + 0.5) as i32));
            }
            Some(block)
        } else {
            None
        };
        let resize_content = keyboard.is_some()
            && matches!(
                self.keyboard_policy(),
                None | Some(KeyboardPolicy::ResizeContent)
            );
        self.drain();
        let Some(session) = &mut self.session else {
            return Verdict::Idle;
        };
        let reader = session.reader();
        // The host still shows a mount until it takes the revision that retires it. A turn that
        // retired it may have run before this report, or in the drain above.
        let Some((slot, row)) = session
            .shown_target(&self.view.numbers, owner.node, owner.generation)
            .and_then(|slot| Some((slot, reader.get(slot)?)))
        else {
            return Verdict::StaleGeneration;
        };
        let snapshot = self.view.scene.snapshot();
        #[cfg(all(exact_native, exact_native_slots))]
        if snapshot
            .parent(owner.node)
            .and_then(|p| snapshot.item(p))
            .is_some_and(|p| p.node.kind == exact_scene::Kind::NativeView as u32)
        {
            let epoch = reader.epoch();
            if let Err(error) = session.offer_slot(slot, next.map(|block| block.size.width)) {
                self.explain_measure(ActionError::Core(error));
                return Verdict::CommitRefused;
            }
            return if session.reader().epoch() != epoch {
                self.view.status.changed(false);
                Verdict::Accepted
            } else {
                Verdict::Idle
            };
        }
        let mounted = row
            .properties
            .string(exact_core::scene_delta::StringProperty::NavigationKey)
            .is_some()
            || (ROUTES && crate::publication::is_split_placeholder(&row));
        #[cfg(exact_native)]
        let dialog = snapshot
            .row::<exact_scene::Dialog>(owner.node)
            .is_some_and(|(row, _)| matches!(row.kind, 1 | 3));
        #[cfg(not(exact_native))]
        let dialog = false;
        #[cfg(all(exact_native, any(not(exact_core_product), exact_sidebar_content)))]
        let sidebar = snapshot
            .row::<exact_scene::TabBarItem>(owner.node)
            .is_some_and(|(item, _)| matches!(item.flags, 1024 | 2048 | 4096));
        #[cfg(not(all(exact_native, any(not(exact_core_product), exact_sidebar_content))))]
        let sidebar = false;
        #[cfg(all(
            exact_native,
            exact_host_appkit,
            any(not(exact_core_product), exact_custom_sidebar)
        ))]
        let custom_sidebar = snapshot
            .row::<exact_scene::TabBarItem>(owner.node)
            .is_some_and(|(item, _)| item.flags == crate::tab_bar::CUSTOM_SIDEBAR_FLAG);
        #[cfg(not(all(
            exact_native,
            exact_host_appkit,
            any(not(exact_core_product), exact_custom_sidebar)
        )))]
        let custom_sidebar = false;
        #[cfg(not(exact_core_no_std))]
        let custom_sidebar = custom_sidebar
            || (self.view.sites.drawn_bars()
                && self.view.sites.custom_sidebar()
                && self.view.last.as_ref().and_then(|projection| {
                    select_custom_sidebar_aside(session.core(), &self.view.numbers, projection)
                }) == Some(owner.node));
        #[cfg(exact_native)]
        let mounted = mounted
            || sidebar
            || custom_sidebar
            || dialog
            || (next.is_none() && session.has_content_owner(slot))
            || crate::carried::controller_child(snapshot, owner.node);
        #[cfg(not(exact_native))]
        let mounted =
            mounted || custom_sidebar || (next.is_none() && session.has_content_owner(slot));
        if !mounted || row.layout.and_then(|l| l.parent).is_none() {
            #[cfg(exact_names_issuers)]
            {
                self.log.measure_error = Some(format!(
                    "node {} is not a mounted route, dialog or pane; report its controller",
                    owner.node
                ));
            }
            return Verdict::AppRefused;
        }
        let epoch = reader.epoch();
        let modal_route = self.view.owner_modal_route(
            &snapshot,
            owner.node,
            #[cfg(all(test, not(exact_native)))]
            &self.tests.entries_read,
        );
        // A transparent bar releases only the top edge of a bound scroller.
        #[cfg(exact_native)]
        let binding = crate::publish::scroll_binding(
            &reader,
            minimum
                .and_then(|_| snapshot.row::<exact_scene::Chrome>(owner.node))
                .map(|(bar, _)| bar),
        );
        #[cfg(not(exact_native))]
        let binding = (None, None);
        drop(snapshot);
        let changed = match session.update_owner(
            slot,
            next,
            modal_route,
            resize_content,
            binding,
            dialog,
            sidebar,
        ) {
            Ok(changed) => changed,
            Err(error) => {
                self.explain_measure(ActionError::Core(error));
                return Verdict::CommitRefused;
            }
        };
        let chain_changed = session.reads_native_chain() && session.set_native_chain(slot, chain);
        if chain_changed
            || (changed && (session.reader().epoch() != epoch || session.reads_geometry()))
        {
            self.view.status.changed(false);
            Verdict::Accepted
        } else {
            Verdict::Idle
        }
    }
}
