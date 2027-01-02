//! Scene delta wire encoding for [`Session`].

use exact_scene::{
    flag, ClipRect, Font, Heading, Kind, Label, Paint, Revision, Snapshot, Table, Text, TextColour,
    TextStyle,
};
#[cfg(exact_native)]
use exact_scene::{ButtonFace, Effect, Gesture, ScrollPosition, SnapArea, SnapPort};
#[cfg(exact_canvas_images)]
use exact_scene::{ImageSource, ImageStyle};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[cfg(any(
    exact_dynamic_colours,
    all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
))]
use crate::dynamic_colours;
#[cfg(exact_native)]
use crate::{fields::uses_insets, material};
use crate::{Session, AX_VALUE_MAX, AX_VALUE_TAIL_MAGIC};

use bytes::{push_f32, push_floats, push_ids, push_records, push_row_str, push_u16};
pub(crate) use bytes::{push_str, push_u32};
use extent::scroll_extent;
pub(crate) use positions::SentGeom;
pub use positions::POSN_MAGIC;
use whole::update_inert;

pub use wire::*;

/// A computed filter can contain entries that the compiler would reject in a literal.
#[cfg(all(exact_native, exact_file_input))]
fn file_accept(list: &str) -> String {
    filtered_accept(list, |_warning| {
        #[cfg(any(test, exact_android_diagnostics))]
        crate::log_warning(Some(_warning));
    })
}

#[cfg(all(test, exact_native, exact_file_input))]
#[test]
fn invalid_accept_entries_are_named_in_android_warnings() {
    let mut warnings = Vec::new();
    let list = filtered_accept("bad, .csv, x\0y", |line| warnings.push(line));
    assert_eq!(list, ".csv");
    assert_eq!(
        warnings,
        [
            "A file input ignores `bad` in `accept`.",
            "A file input ignores `x�y` in `accept`.",
        ]
    );
}

#[cfg(all(exact_native, exact_file_input))]
fn filtered_accept(list: &str, mut warn: impl FnMut(String)) -> String {
    list.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .filter(|token| {
            let valid = exact_schema::control::file_filter(token);
            if cfg!(any(test, exact_android_diagnostics)) && !valid {
                let token = token.replace('\0', "�");
                warn(format!("A file input ignores `{token}` in `accept`."));
            }
            valid
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl Session {
    fn scroll_feedback(&self, id: u32) -> (f32, f32, bool) {
        let across = self.engine().reports_scroll_x(id);
        let (lo, hi) = (self.quiet_interval(id)).unwrap_or((f32::INFINITY, f32::NEG_INFINITY));
        (lo, hi, across)
    }

    pub(crate) fn encode_delta_with_ids(
        &mut self,
        rev: &Revision,
        renewed: &[u32],
        renamed: &[u32],
        force_whole: bool,
        rev_has_pos_only_move: bool,
    ) {
        let whole = rev.header.whole != 0 || force_whole;
        let removed: Vec<u32> = rev
            .removals
            .iter()
            .filter(|r| r.table == Table::Node as u32)
            .map(|r| r.key as u32)
            .collect();
        let mut inert_toggled: BTreeMap<u32, bool> = BTreeMap::new();
        #[cfg(all(exact_native, exact_scene_admission))]
        let had_sent_scopes = !whole && !self.sent_scopes.is_empty();
        let mut gesture_updates = Vec::new();
        let mut node_entries = Vec::new();
        if whole {
            node_entries = self.whole_entries(&mut gesture_updates);
        } else {
            let was_inert = !self.sent_inert.is_empty();
            for &id in &removed {
                self.sent_nodes.remove(&id);
                self.sent_geom.remove(&id);
                self.test_ids.remove(&id);
                self.sent_children.remove(&id);
                // A same-ID replacement needs the old inert and scope state of its subtree.
                if self.snapshot.item(id).is_none() {
                    self.sent_inert.remove(&id);
                    self.sent_entry_nodes.remove(&id);
                    #[cfg(all(exact_native, exact_scene_admission))]
                    self.sent_scopes.remove(&id);
                }
                self.prev_quiet.remove(&id);
            }
            for n in &rev.nodes {
                if n.flags & flag::SCROLLS != 0 {
                    self.prev_quiet.entry(n.node).or_default();
                } else {
                    self.prev_quiet.remove(&n.node);
                }
            }
            #[cfg(all(
                exact_native,
                exact_dialogs,
                any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))
            ))]
            let changed_panels = std::mem::take(&mut self.dialogs.changed_panels);
            let inert_active = self.snapshot.has_authored_inert() || was_inert;
            if inert_active {
                let mut record_inert = |id| {
                    let inert = self.snapshot.authored_inert(id);
                    if update_inert(&mut self.sent_inert, id, inert) {
                        inert_toggled.insert(id, inert);
                    }
                };
                let entries_touched = !rev.entries.is_empty()
                    || rev.removals.iter().any(|r| r.table == Table::Entry as u32);
                if entries_touched || !was_inert {
                    let cur_entries: BTreeSet<u32> = self
                        .snapshot
                        .entries()
                        .into_iter()
                        .map(|(e, _)| e.node)
                        .collect();
                    if was_inert {
                        for &id in self.sent_entry_nodes.union(&cur_entries) {
                            if self.snapshot.item(id).is_some() {
                                record_inert(id);
                            }
                        }
                    }
                    self.sent_entry_nodes = cur_entries;
                }
                #[cfg(all(
                    exact_native,
                    exact_dialogs,
                    any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))
                ))]
                for id in changed_panels {
                    if self.snapshot.item(id).is_some() {
                        record_inert(id);
                    }
                }
                // `Snapshot::apply` requires every reparented node to carry a record in `rev.nodes`
                // (`E17`), so checking `rev.nodes` catches both flag toggles and moved subtrees.
                #[cfg(exact_native)]
                for d in &rev.dialogs {
                    record_inert(d.node);
                }
                #[cfg(exact_native)]
                for r in &rev.removals {
                    if r.table == Table::Dialog as u32 {
                        record_inert(r.key as u32);
                    }
                }
                for n in &rev.nodes {
                    record_inert(n.node);
                }
            }
        }

        #[allow(unused_mut)]
        let mut covered = self.snapshot.cover_roots().collect();
        #[cfg(all(exact_native, exact_dialogs))]
        let flipped_dialogs = self.follow_windows(Some(rev), whole, &mut covered);
        let snapshot = &self.snapshot;
        let mut masks: HashMap<u32, u8> = HashMap::with_capacity(rev.nodes.len() + 16);
        let mut order: Vec<u32> = Vec::with_capacity(rev.nodes.len() + 16);
        let mut add_mask = |id: u32, bit: u8| {
            let Some(_item) = snapshot.item(id) else {
                return;
            };
            let entry = masks.entry(id).or_insert_with(|| {
                order.push(id);
                0
            });
            *entry |= bit;
            // Geometry carries the button role and state. The radio radius also follows its size.
            #[cfg(exact_native)]
            if crate::core_engine::CHOICES
                && bit & MASK_GEOM != 0
                && _item.node.kind == Kind::Button as u32
            {
                *entry |= MASK_PAINT;
            }
            // The state and `disabled` choose the colour that a toggle or slider is drawn in.
            let kind = _item.node.kind;
            if bit & MASK_GEOM != 0 && (crate::fields::toggle(kind) || crate::fields::slider(kind))
            {
                *entry |= MASK_TEXT_STYLE;
            }
            // A named or unitless line height changes the hint's pitch with the editor's style.
            #[cfg(all(
                exact_native,
                exact_field_sizing,
                any(exact_hint_size, not(target_os = "android"))
            ))]
            if bit & MASK_TEXT_STYLE != 0
                && kind == Kind::Field as u32
                && snapshot
                    .row::<exact_scene::FieldHints>(id)
                    .is_some_and(|(h, _)| h.content_sizing != 0)
            {
                *entry |= MASK_META_STR;
            }
            // The host names a date or time button from its ISO value and bounds, also in a new
            // language, and a file input's button in place of its `accept`.
            #[cfg(all(exact_native, any(exact_date_input, exact_file_input)))]
            if bit & (MASK_TEXT_STR | MASK_META_STR | MASK_TEXT_STYLE) != 0
                && crate::fields::named_by_host(snapshot, id)
            {
                *entry |= MASK_META_STR | MASK_TEXT_STR;
            }
            #[cfg(all(exact_native, exact_select_control))]
            if let Some(select) = crate::fields::changed_select(snapshot, id, bit) {
                *masks.entry(select).or_insert_with(|| {
                    order.push(select);
                    0
                }) |= MASK_META_STR | MASK_TEXT_STR;
            }
        };

        if !whole {
            for &id in self.cover_roots.symmetric_difference(&covered) {
                add_mask(id, MASK_GEOM);
            }
            #[cfg(all(exact_native, exact_native_views))]
            if (!self.live_native_views.is_empty()
                || !rev.native_views.is_empty()
                || rev.nodes.iter().any(|n| n.kind == Kind::NativeView as u32))
                && (self.cover_roots != covered
                    || !inert_toggled.is_empty()
                    || crate::native_views::rev_touches_native_view_paths(
                        snapshot,
                        &self.live_native_views,
                        &self.live_native_view_flags,
                        rev,
                    ))
            {
                for id in crate::native_views::collect_native_view_flag_updates(
                    snapshot,
                    &covered,
                    Some(rev),
                    &self.live_native_views,
                    &self.live_native_view_flags,
                ) {
                    add_mask(id, MASK_GEOM);
                }
            }
            #[cfg(all(exact_native, exact_dialogs))]
            for id in flipped_dialogs {
                add_mask(id, MASK_GEOM);
            }
            for &id in renewed {
                add_mask(id, MASK_ALL);
            }
            for &id in renamed {
                add_mask(id, MASK_META_STR);
            }
            // Only re-encode scrollables whose descendants changed, after removals, or when quiet
            // intervals shifted; avoids walking unchanged subtrees on unrelated single-node edits.
            let mut touched_scrolls = if removed.is_empty() {
                extent::scrolls_around(snapshot, rev)
            } else {
                BTreeSet::new()
            };
            #[cfg(any(
                exact_keyboard_dismissal,
                exact_scroll_drags,
                not(target_os = "android")
            ))]
            for row in &rev.scroll_extents {
                add_mask(row.node, MASK_GEOM);
            }
            touched_scrolls.extend(rev.scroll_extents.iter().map(|row| row.node));
            let mut feedback = std::mem::take(&mut self.prev_quiet);
            for (&id, previous) in &mut feedback {
                let current = self.scroll_feedback(id);
                if previous.2 != current.2 {
                    add_mask(id, MASK_GEOM);
                }
                if !removed.is_empty() || *previous != current || touched_scrolls.contains(&id) {
                    add_mask(id, MASK_SCROLL);
                }
                *previous = current;
            }
            self.prev_quiet = feedback;
            for n in &rev.nodes {
                add_mask(n.node, MASK_GEOM | MASK_CHILDREN);
                #[cfg(all(exact_native, exact_dynamic_colours))]
                if n.kind == Kind::Button as u32 && snapshot.row::<ButtonFace>(n.node).is_some() {
                    add_mask(n.node, MASK_PAINT | MASK_TEXT_STYLE);
                }
            }
            whole::propagate_inert(snapshot, &mut self.sent_inert, inert_toggled, |id| {
                add_mask(id, MASK_GEOM)
            });
            if self.sent_inert.is_empty() && !snapshot.has_authored_inert() {
                self.sent_entry_nodes.clear();
            }
            macro_rules! mark_rows {
                ($table:ident, $mask:expr) => {
                    for row in &rev.$table {
                        add_mask(row.node, $mask);
                    }
                };
            }
            #[cfg(exact_native)]
            mark_rows!(scroll_positions, MASK_GEOM);
            #[cfg(exact_native)]
            if crate::core_engine::SNAP {
                mark_rows!(snapports, MASK_GEOM);
                mark_rows!(snapareas, MASK_GEOM);
            }
            mark_rows!(roles, MASK_GEOM);
            // Another element can take or leave the keys of a listbox or a tree.
            #[cfg(exact_choice_keys)]
            if crate::focus::published::references_changed(rev) {
                for (row, _) in snapshot.rows::<exact_scene::ComboReference>().values() {
                    add_mask(row.node, MASK_GEOM);
                }
            }
            #[cfg(all(exact_native, any(exact_pull_refresh, not(target_os = "android"))))]
            mark_rows!(refreshes, MASK_GEOM | MASK_TEXT_STYLE);
            #[cfg(exact_native)]
            if crate::core_engine::TABS {
                #[cfg(feature = "material-tabs")]
                material::tab_changes(rev, snapshot, &mut add_mask);
                mark_rows!(tab_bar_items, MASK_PAINT);
            }
            #[cfg(all(exact_native, any(feature = "status-bar", not(target_os = "android"))))]
            mark_rows!(system_bars, MASK_META_STR);
            #[cfg(all(exact_native, any(feature = "box-shadows", not(target_os = "android"))))]
            mark_rows!(shadows, MASK_META_STR);
            #[cfg(all(
                exact_native,
                any(feature = "border-patterns", not(target_os = "android"))
            ))]
            mark_rows!(border_patterns, MASK_META_STR);
            #[cfg(all(exact_native, any(feature = "image-blur", not(target_os = "android"))))]
            mark_rows!(foreground_blurs, MASK_META_STR);
            #[cfg(all(exact_native, any(feature = "press", not(target_os = "android"))))]
            mark_rows!(press_feedback, MASK_META_STR);
            #[cfg(all(
                exact_native,
                any(
                    exact_hover_look,
                    not(any(target_os = "android", exact_no_scene_colours))
                )
            ))]
            mark_rows!(hover_feedback, MASK_META_STR);
            mark_rows!(paints, MASK_PAINT);
            mark_rows!(colours, MASK_TEXT_STYLE);
            mark_rows!(fonts, MASK_TEXT_STYLE);
            mark_rows!(headings, MASK_TEXT_STYLE);
            mark_rows!(typography, MASK_TEXT_STYLE);
            #[cfg(any(
                exact_text_language,
                not(any(target_os = "android", exact_no_scene_colours))
            ))]
            mark_rows!(text_languages, MASK_TEXT_STYLE);
            #[cfg(any(
                exact_text_line_ink,
                not(any(target_os = "android", exact_no_scene_colours))
            ))]
            mark_rows!(text_line_inks, MASK_TEXT_STYLE);
            #[cfg(any(
                exact_scroll_zoom,
                not(any(target_os = "android", exact_no_scene_colours))
            ))]
            mark_rows!(scroll_zooms, MASK_GEOM | MASK_SCROLL);
            #[cfg(any(
                exact_image_fade,
                not(any(target_os = "android", exact_no_scene_colours))
            ))]
            mark_rows!(image_stand_ins, MASK_META_STR);
            #[cfg(exact_native)]
            mark_rows!(effects, MASK_TEXT_STYLE);
            #[cfg(exact_native)]
            mark_rows!(materials, MASK_PAINT);
            #[cfg(exact_native)]
            mark_rows!(button_faces, MASK_PAINT | MASK_META_STR | MASK_TEXT_STYLE);
            #[cfg(all(exact_native, exact_scene_admission))]
            let track_scopes =
                had_sent_scopes || !self.sent_scopes.is_empty() || !rev.scopes.is_empty();
            #[cfg(not(all(exact_native, exact_scene_admission)))]
            let track_scopes = false;
            #[cfg(any(
                exact_dynamic_colours,
                all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
            ))]
            let has_surface = !self.dynamic_colours.accent_text_nodes.is_empty();
            #[cfg(not(any(
                exact_dynamic_colours,
                all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
            )))]
            let has_surface = false;
            let _reparented_roots = {
                let mut moved: Vec<u32> = Vec::new();
                if !self.sent_nodes.is_empty() && (track_scopes || has_surface) {
                    // Treat the root list as the children of a virtual parent.
                    let mut collect_moved = |prev: &[u32], next: &[u32]| {
                        if prev == next {
                            return;
                        }
                        let prior: Option<std::collections::HashSet<u32>> =
                            (prev.len() > 8).then(|| prev.iter().copied().collect());
                        for &id in next {
                            let retained = match &prior {
                                Some(set) => set.contains(&id),
                                None => prev.contains(&id),
                            };
                            if !retained
                                && snapshot.item(id).is_some_and(|item| {
                                    self.sent_nodes
                                        .get(&id)
                                        .is_some_and(|s| s.0 == item.node.generation)
                                })
                            {
                                moved.push(id);
                            }
                        }
                    };
                    let root_count = (rev.header.roots as usize).min(rev.children.len());
                    collect_moved(&self.roots, &rev.children[..root_count]);
                    for n in &rev.nodes {
                        if let Some(item) = snapshot.item(n.node) {
                            let prev = self.sent_children.get(&n.node).map(Vec::as_slice);
                            collect_moved(prev.unwrap_or_default(), &item.children);
                        }
                    }
                }
                moved
            };
            #[cfg(not(all(exact_native, exact_scene_admission)))]
            let _scope_changed: [u32; 0] = [];
            #[cfg(all(exact_native, exact_scene_admission))]
            let _scope_changed = {
                let scope_reparent = if track_scopes {
                    _reparented_roots.as_slice()
                } else {
                    &[]
                };
                let inv = material::collect_scope_invalidations(
                    snapshot,
                    rev,
                    scope_reparent,
                    &mut self.sent_scopes,
                );
                #[cfg(exact_caret_color)]
                for id in inv.caret {
                    #[cfg(exact_dynamic_colours)]
                    dynamic_colours::update_surface_chain(snapshot, id, &mut self.dynamic_colours);
                    add_mask(id, MASK_META_STR);
                }
                for &id in &inv.scheme {
                    #[cfg(exact_dialogs)]
                    if self.dialogs.has_own_window(id) {
                        self.dialogs.projection_dirty = true;
                    }
                    add_mask(id, MASK_PAINT | MASK_TEXT_STYLE | MASK_META_STR);
                }
                #[cfg(exact_dynamic_colours)]
                for &id in &inv.accent {
                    add_mask(id, MASK_PAINT | MASK_TEXT_STYLE | MASK_META_STR);
                }
                let scheme = inv.scheme;
                #[cfg(exact_dynamic_colours)]
                let scheme = scheme.into_iter().chain(inv.accent);
                scheme
            };
            #[cfg(any(
                exact_dynamic_colours,
                all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
            ))]
            for (id, mask) in dynamic_colours::collect_role_invalidations(
                snapshot,
                rev,
                _scope_changed,
                &_reparented_roots,
                &mut self.dynamic_colours,
            ) {
                add_mask(id, mask);
            }
            #[cfg(exact_canvas_images)]
            mark_rows!(images, MASK_META_STR | MASK_TEXT_STYLE);
            #[cfg(all(exact_native, any(exact_date_input, exact_file_input)))]
            for row in &rev.form_controls {
                if crate::fields::named_by_host(snapshot, row.node) {
                    add_mask(row.node, MASK_META_STR);
                }
            }
            #[cfg(all(exact_native, exact_android_slider))]
            for row in &rev.form_controls {
                let item = snapshot.item(row.node);
                if item.is_some_and(|item| crate::fields::slider(item.node.kind)) {
                    add_mask(row.node, MASK_META_STR);
                }
            }
            #[cfg(all(exact_native, exact_context_events))]
            mark_rows!(context_menus, MASK_META_STR);
            #[cfg(all(exact_native, any(exact_pointer_events, not(target_os = "android"))))]
            mark_rows!(pointer_targets, MASK_META_STR);
            mark_rows!(clips, MASK_CLIP);
            #[cfg(any(
                exact_scroll_clip,
                not(any(target_os = "android", exact_no_scene_colours))
            ))]
            mark_rows!(scroll_clips, MASK_CLIP);
            mark_rows!(texts, MASK_TEXT_STR);
            mark_rows!(labels, MASK_META_STR);
            #[cfg(all(exact_native, any(exact_access_actions, not(target_os = "android"))))]
            mark_rows!(access_actions, MASK_META_STR);
            #[cfg(exact_access_sets)]
            mark_rows!(access_sets, MASK_META_STR);
            #[cfg(exact_interest)]
            mark_rows!(invocations, MASK_META_STR);
            #[cfg(any(exact_access_options, exact_advisory))]
            mark_rows!(advisory_titles, MASK_META_STR);
            #[cfg(all(exact_native, any(exact_android_shortcuts, not(target_os = "android"))))]
            mark_rows!(shortcuts, MASK_META_STR);
            #[cfg(all(exact_native, exact_android_frames))]
            mark_rows!(webview_sources, MASK_META_STR);
            #[cfg(exact_native)]
            mark_rows!(fields, MASK_META_STR);
            #[cfg(exact_native)]
            for row in &rev.field_insets {
                if uses_insets(snapshot, row.node) {
                    add_mask(row.node, MASK_META_STR);
                }
            }
            #[cfg(exact_canvas_images)]
            mark_rows!(imagery, MASK_TEXT_STYLE);
            #[cfg(any(exact_android_child_order, not(target_os = "android")))]
            children::restack(snapshot, rev, &mut self.sent_children, &mut add_mask);
            for r in &rev.removals {
                let id = r.key as u32;
                let bit = match Table::of(r.table) {
                    Some(Table::Authored) => MASK_GEOM,
                    #[cfg(all(exact_native, feature = "material-tabs"))]
                    Some(Table::TabBar) if crate::core_engine::TABS => MASK_GEOM,
                    #[cfg(exact_native)]
                    Some(Table::TabBarItem) if crate::core_engine::TABS => MASK_PAINT,
                    #[cfg(exact_native)]
                    Some(Table::ScrollPosition) => MASK_GEOM,
                    Some(Table::ScrollExtent) if self.prev_quiet.contains_key(&id) => {
                        #[cfg(any(
                            exact_keyboard_dismissal,
                            exact_scroll_drags,
                            not(target_os = "android")
                        ))]
                        add_mask(id, MASK_GEOM);
                        MASK_SCROLL
                    }
                    #[cfg(all(exact_native, any(exact_pull_refresh, not(target_os = "android"))))]
                    Some(Table::Refresh) => MASK_GEOM | MASK_TEXT_STYLE,
                    #[cfg(exact_native)]
                    Some(Table::SnapPort | Table::SnapArea) if crate::core_engine::SNAP => {
                        MASK_GEOM
                    }
                    #[cfg(all(
                        exact_native,
                        any(feature = "status-bar", not(target_os = "android"))
                    ))]
                    Some(Table::SystemBars) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(feature = "box-shadows", not(target_os = "android"))
                    ))]
                    Some(Table::BoxShadow) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(feature = "border-patterns", not(target_os = "android"))
                    ))]
                    Some(Table::BorderPattern) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(feature = "image-blur", not(target_os = "android"))
                    ))]
                    Some(Table::ForegroundBlur) => MASK_META_STR,
                    #[cfg(all(exact_native, any(feature = "press", not(target_os = "android"))))]
                    Some(Table::PressFeedback) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(
                            exact_hover_look,
                            not(any(target_os = "android", exact_no_scene_colours))
                        )
                    ))]
                    Some(Table::HoverFeedback) => MASK_META_STR,
                    #[cfg(all(exact_native, exact_context_events))]
                    Some(Table::ContextMenu) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(exact_pointer_events, not(target_os = "android"))
                    ))]
                    Some(Table::PointerTarget) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(exact_access_actions, not(target_os = "android"))
                    ))]
                    Some(Table::AccessActions) => MASK_META_STR,
                    #[cfg(exact_access_sets)]
                    Some(Table::AccessSet) => MASK_META_STR,
                    #[cfg(exact_interest)]
                    Some(Table::Invocation) => MASK_META_STR,
                    #[cfg(any(exact_access_options, exact_advisory))]
                    Some(Table::AdvisoryTitle) => MASK_META_STR,
                    #[cfg(all(
                        exact_native,
                        any(exact_android_shortcuts, not(target_os = "android"))
                    ))]
                    Some(Table::Shortcut) => MASK_META_STR,
                    Some(Table::Paint) => MASK_PAINT,
                    Some(Table::TextColour | Table::Font | Table::Heading | Table::TextStyle) => {
                        MASK_TEXT_STYLE
                    }
                    #[cfg(any(
                        exact_text_language,
                        not(any(target_os = "android", exact_no_scene_colours))
                    ))]
                    Some(Table::TextLanguage) => MASK_TEXT_STYLE,
                    #[cfg(any(
                        exact_text_line_ink,
                        not(any(target_os = "android", exact_no_scene_colours))
                    ))]
                    Some(Table::TextLineInk) => MASK_TEXT_STYLE,
                    #[cfg(any(
                        exact_scroll_zoom,
                        not(any(target_os = "android", exact_no_scene_colours))
                    ))]
                    Some(Table::ScrollZoom) => MASK_GEOM | MASK_SCROLL,
                    #[cfg(any(
                        exact_image_fade,
                        not(any(target_os = "android", exact_no_scene_colours))
                    ))]
                    Some(Table::ImageStandIn) => MASK_META_STR,
                    #[cfg(exact_native)]
                    Some(Table::Effect) => MASK_TEXT_STYLE,
                    #[cfg(exact_native)]
                    Some(Table::Material) => MASK_PAINT,
                    #[cfg(exact_native)]
                    Some(Table::ButtonFace) => MASK_PAINT | MASK_META_STR | MASK_TEXT_STYLE,
                    #[cfg(exact_dynamic_colours)]
                    Some(Table::ColourRoles) => MASK_PAINT | MASK_TEXT_STYLE,
                    #[cfg(exact_canvas_images)]
                    Some(Table::ImageStyle) => MASK_TEXT_STYLE,
                    Some(Table::ClipRect) => MASK_CLIP,
                    #[cfg(any(
                        exact_scroll_clip,
                        not(any(target_os = "android", exact_no_scene_colours))
                    ))]
                    Some(Table::ScrollClip) => MASK_CLIP,
                    Some(Table::Text) => MASK_TEXT_STR,
                    Some(Table::Label) => MASK_META_STR,
                    #[cfg(exact_choice_keys)]
                    Some(Table::ComboReference) => MASK_GEOM,
                    #[cfg(exact_native)]
                    Some(Table::FieldHints) => MASK_META_STR,
                    #[cfg(exact_native)]
                    Some(Table::FieldInsets) if uses_insets(snapshot, id) => MASK_META_STR,
                    #[cfg(all(exact_native, any(exact_date_input, exact_file_input)))]
                    Some(Table::FormControl) => MASK_META_STR,
                    #[cfg(exact_canvas_images)]
                    Some(Table::ImageSource) => MASK_META_STR | MASK_TEXT_STYLE,
                    _ => continue,
                };
                add_mask(id, bit);
            }
        }
        self.cover_roots = covered;

        let root_count = (rev.header.roots as usize).min(rev.children.len());
        let next_roots = &rev.children[..root_count];
        let roots_changed = self.roots.as_slice() != next_roots;
        if roots_changed {
            self.roots.clear();
            self.roots.extend_from_slice(next_roots);
        }

        if !whole {
            node_entries.reserve(order.len());
            #[cfg(test)]
            let force_full = self.seed_force_full_delta;
            #[cfg(not(test))]
            let force_full = false;
            for id in order {
                let Some(item) = self.snapshot.item(id) else {
                    continue;
                };
                let mut mask = masks.get(&id).copied().unwrap_or(0);
                let (generation, disabled) = sent_state(&item.node);
                let sent = self.sent_nodes.get(&id);
                let is_new = sent.map(|s| s.0) != Some(generation);
                if force_full || is_new {
                    mask = MASK_ALL;
                } else {
                    if mask & MASK_CHILDREN != 0
                        && self.sent_children.get(&id).map(Vec::as_slice)
                            == Some(item.children.as_slice())
                    {
                        mask &= !MASK_CHILDREN;
                    }
                    if item.node.flags & flag::SCROLLS != 0 {
                        mask |= MASK_SCROLL;
                    }
                    // A disabled box's fade is in its opacity.
                    if sent.is_some_and(|s| s.1 != disabled) {
                        mask |= MASK_TEXT_STYLE;
                    }
                    #[cfg(exact_native)]
                    if (mask & MASK_GEOM) != 0
                        && self
                            .snapshot
                            .row::<ButtonFace>(id)
                            .is_some_and(|(face, _)| {
                                (face.corner_style == 5
                                    || cfg!(exact_dynamic_colours)
                                        && matches!(face.style, 2..=4 | 6..=8))
                                    && (face.flags & (1 << 5)) == 0
                            })
                    {
                        mask |= MASK_PAINT;
                    }
                }
                if mask != 0 {
                    node_entries.push((id, mask));
                }
            }
        }

        #[allow(unused_mut)]
        let mut removed_gestures: Vec<u32> = Vec::new();
        #[cfg(exact_native)]
        if !whole {
            let mut g_seen: BTreeSet<u32> = BTreeSet::new();
            for row in &rev.gestures {
                if g_seen.insert(row.node) {
                    if let Some((_, spec)) = self.snapshot.row::<Gesture>(row.node) {
                        gesture_updates.push((row.node, spec.clone()));
                    }
                }
            }
            for &(id, mask) in &node_entries {
                if mask == MASK_ALL && g_seen.insert(id) {
                    if let Some((_, spec)) = self.snapshot.row::<Gesture>(id) {
                        if !spec.is_empty() {
                            gesture_updates.push((id, spec.clone()));
                        }
                    }
                }
            }
            for r in &rev.removals {
                if r.table == Table::Gesture as u32 {
                    let id = r.key as u32;
                    if self.snapshot.row::<Gesture>(id).is_none() {
                        removed_gestures.push(id);
                    }
                }
            }
        }

        #[cfg(test)]
        let force_full = self.seed_force_full_delta;
        #[cfg(not(test))]
        let force_full = false;
        if !whole
            && !force_full
            && self.try_encode_positions_only(
                rev.header.revision,
                rev.header.generation,
                rev,
                roots_changed,
                &removed,
                renewed,
                &node_entries,
                &gesture_updates,
                &removed_gestures,
                rev_has_pos_only_move,
            )
        {
            return;
        }

        self.encode_nodes(
            rev.header.revision,
            rev.header.generation,
            whole,
            Some(rev),
            &removed,
            renewed,
            &node_entries,
            &gesture_updates,
            &removed_gestures,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_nodes(
        &mut self,
        revision: u64,
        generation: u32,
        whole: bool,
        _rev: Option<&Revision>,
        removed: &[u32],
        renewed: &[u32],
        node_entries: &[(u32, u8)],
        gesture_updates: &[(u32, String)],
        removed_gestures: &[u32],
    ) {
        let host_dark = self.dark;
        #[cfg(test)]
        let ignore_colour_scope = self.seed_ignore_colour_scope;
        #[cfg(not(test))]
        let ignore_colour_scope = false;
        let mut buf = std::mem::take(&mut self.delta_buf);
        buf.clear();
        buf.extend_from_slice(&revision.to_le_bytes());
        push_u32(&mut buf, generation);
        buf.push(u8::from(whole));
        #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
        self.encode_leaving(whole, &mut buf);

        #[cfg(exact_motion_results)]
        if !self.awaited.is_empty() {
            push_u32(&mut buf, crate::AWAITED_MAGIC);
            push_u32(&mut buf, self.awaited.len() as u32);
            for &(ticket, node) in &self.awaited {
                push_u32(&mut buf, ticket);
                push_u32(&mut buf, node);
            }
        }
        push_ids(&mut buf, &self.roots);
        push_ids(&mut buf, removed);
        push_ids(&mut buf, renewed);

        push_u32(&mut buf, node_entries.len() as u32);
        #[cfg(all(exact_native, any(exact_material_backdrop, not(target_os = "android"))))]
        let mut backdrops = Vec::new();
        let mut valued_entries = Vec::new();
        for &(id, mask) in node_entries {
            let Some(item) = self.snapshot.item(id) else {
                continue;
            };
            let n = &item.node;
            self.sent_nodes.insert(id, sent_state(n));
            if mask & MASK_CHILDREN != 0 {
                self.sent_children.insert(id, item.children.clone());
            }

            if whole && n.flags & flag::SCROLLS != 0 {
                self.prev_quiet.insert(id, self.scroll_feedback(id));
            }
            let feedback = (n.flags & flag::SCROLLS != 0).then(|| {
                let prior = self.prev_quiet.get(&id).copied();
                prior.unwrap_or_else(|| self.scroll_feedback(id))
            });
            push_u32(&mut buf, id);
            buf.push(mask);
            let dark = if mask & (MASK_PAINT | MASK_TEXT_STYLE | MASK_META_STR) != 0 {
                #[cfg(exact_native)]
                {
                    material::effective_dark(&self.snapshot, id, host_dark, ignore_colour_scope)
                }
                #[cfg(not(exact_native))]
                {
                    let _ = ignore_colour_scope;
                    host_dark
                }
            } else {
                host_dark
            };

            let shade = |light, night| if dark { night } else { light };
            let bare = n.flags & flag::FIELDBARE != 0;
            if mask & MASK_GEOM != 0 {
                let (sg, valued, ax_value) = self.node_sent_geom(id, n, feedback);
                push_u32(&mut buf, sg.generation);
                buf.push(sg.wire_kind);
                buf.push(sg.role);
                push_u32(&mut buf, sg.wire_flags);
                push_u32(&mut buf, sg.parent);
                push_floats(&mut buf, [n.x, n.y, n.width, n.height]);
                #[cfg(exact_native)]
                let flags_at = buf.len();
                buf.push(sg.geometry);
                if !self.sent_geom.is_empty() {
                    self.sent_geom.insert(id, sg);
                }
                #[cfg(exact_native)]
                if let Some((request, _)) =
                    feedback.and_then(|_| self.snapshot.row::<ScrollPosition>(id))
                {
                    buf[flags_at] |= (request.axes as u8) << 2;
                    if request.axes & 1 != 0 {
                        push_f32(&mut buf, request.left);
                    }
                    if request.axes & 2 != 0 {
                        push_f32(&mut buf, request.top);
                    }
                }
                #[cfg(exact_native)]
                if crate::core_engine::SNAP {
                    if let Some((p, runs)) = self.snapshot.row::<SnapPort>(id) {
                        buf[flags_at] |= 1 << 5;
                        buf.extend([
                            p.axes as u8,
                            p.mandatory as u8 | (u8::from(!runs.is_empty()) << 1),
                        ]);
                        push_floats(
                            &mut buf,
                            [
                                p.padding_top,
                                p.padding_right,
                                p.padding_bottom,
                                p.padding_left,
                            ],
                        );
                        if !runs.is_empty() {
                            push_str(&mut buf, runs);
                        }
                    }
                    if let Some((a, _)) = self.snapshot.row::<SnapArea>(id) {
                        buf[flags_at] |= 1 << 6;
                        push_u32(&mut buf, a.owner);
                        buf.extend([a.x_align as u8, a.y_align as u8, a.stop_always as u8]);
                        push_floats(&mut buf, [a.x, a.y, a.width, a.height]);
                    }
                }
                if valued {
                    valued_entries.push([id, ax_value.min(AX_VALUE_MAX)]);
                }
            }

            if mask & MASK_PAINT != 0 {
                let p = self
                    .snapshot
                    .row::<Paint>(id)
                    .map_or_else(Paint::default, |(p, _)| *p);
                let mut bg = shade(p.background_light, p.background_dark);
                #[allow(unused_mut)]
                let mut widths = [p.top, p.right, p.bottom, p.left];
                #[allow(unused_mut)]
                let mut borders = [
                    shade(p.top_light, p.top_dark),
                    shade(p.right_light, p.right_dark),
                    shade(p.bottom_light, p.bottom_dark),
                    shade(p.left_light, p.left_dark),
                ];
                #[allow(unused_mut)]
                let mut corners = [
                    p.top_left_x,
                    p.top_right_x,
                    p.bottom_right_x,
                    p.bottom_left_x,
                ];
                let across = corners;
                #[cfg(exact_dynamic_colours)]
                {
                    let mut channels = dynamic_colours::PaintChannels { bg, borders };
                    dynamic_colours::apply_paint_roles(
                        &self.snapshot,
                        id,
                        dark,
                        host_dark,
                        self.dynamic_colours.palette.as_ref(),
                        &mut channels,
                    );
                    bg = channels.bg;
                    borders = channels.borders;
                }
                #[cfg(exact_native)]
                let _blur = material::apply_paint_fallbacks(
                    &self.snapshot,
                    id,
                    n,
                    dark,
                    &mut bg,
                    &mut widths,
                    &mut borders,
                    &mut corners,
                );
                if (bg & 0xFF) == 0 && !bare && crate::fields::field_surface(n.kind) {
                    #[cfg(exact_dynamic_colours)]
                    let fallback = self.dynamic_colours.palette.map(|p| {
                        dynamic_colours::argb_to_rgba(
                            p.role(dynamic_colours::MaterialRole::SurfaceContainerHighest, dark),
                        )
                    });
                    #[cfg(not(exact_dynamic_colours))]
                    let fallback: Option<u32> = None;
                    bg = fallback.unwrap_or(if dark { 0x1E29_3BFF } else { 0xF1F5_F9FF });
                }
                #[cfg(exact_native)]
                if crate::core_engine::CHOICES {
                    self.apply_choice_paint(
                        n,
                        dark,
                        &mut bg,
                        &mut corners,
                        &mut widths[2],
                        &mut borders[2],
                    );
                }
                #[cfg(all(exact_native, any(exact_material_backdrop, not(target_os = "android"))))]
                if _blur > 0.0 && (1..255).contains(&(bg & 0xff)) {
                    let solid = self.glass_surface(id, dark, host_dark);
                    backdrops.push([id, _blur.to_bits(), solid]);
                }
                push_u32(&mut buf, rgba_to_argb(bg));
                push_floats(&mut buf, widths);
                for color in borders {
                    push_u32(&mut buf, rgba_to_argb(color));
                }
                bytes::push_corners(&mut buf, &p, corners, across);
            }

            if mask & MASK_TEXT_STYLE != 0 {
                self.encode_text_style(&mut buf, id, n, dark, host_dark, shade);
            }

            if mask & MASK_CLIP != 0 {
                let clip = self.snapshot.row::<ClipRect>(id);
                // Bit 1 announces how far past the edges a scroller draws.
                let past = sparse::scroll_clip(&self.snapshot, id);
                buf.push(u8::from(clip.is_some()) | (u8::from(past.is_some()) << 1));
                push_floats(
                    &mut buf,
                    clip.map_or([0.; 4], |(c, _)| [c.x, c.y, c.width, c.height]),
                );
                if let Some(past) = past {
                    push_floats(&mut buf, past);
                }
            }

            if mask & MASK_SCROLL != 0 {
                let scroll = if let Some((lo, hi, _)) = feedback {
                    let (ew, eh) = scroll_extent(&self.snapshot, item);
                    [ew.max(n.width), eh.max(n.height), lo, hi]
                } else {
                    [0.0, 0.0, f32::INFINITY, f32::NEG_INFINITY]
                };
                push_floats(&mut buf, scroll);
                if let Some(zoom) = sparse::scroll_zoom(&self.snapshot, id) {
                    push_floats(&mut buf, zoom);
                }
            }

            if mask & MASK_CHILDREN != 0 {
                #[cfg(any(exact_android_child_order, not(target_os = "android")))]
                children::encode(&mut buf, &self.snapshot, &item.children);
                #[cfg(all(target_os = "android", not(exact_android_child_order)))]
                push_ids(&mut buf, &item.children);
            }

            if mask & MASK_TEXT_STR != 0 {
                #[cfg(all(exact_native, exact_select_control))]
                let chosen = crate::fields::chosen_title(&self.snapshot, id);
                #[cfg(not(all(exact_native, exact_select_control)))]
                let chosen = None::<String>;
                match chosen {
                    Some(title) => push_str(&mut buf, &title),
                    #[cfg(all(exact_native, exact_file_input))]
                    None if n.kind == Kind::File as u32 => {
                        let list = self
                            .snapshot
                            .row::<Text>(id)
                            .map_or("", |(_, s)| s.as_str());
                        push_str(&mut buf, &file_accept(list));
                    }
                    None => push_row_str(&mut buf, self.snapshot.row::<Text>(id)),
                }
            }

            if mask & MASK_META_STR != 0 {
                push_row_str(&mut buf, self.snapshot.row::<Label>(id));
                let name = self.engine.test_identifier(id);
                push_str(&mut buf, name.unwrap_or_default());
                if let Some(name) = name {
                    self.test_ids.insert(id, name.to_owned());
                } else {
                    self.test_ids.remove(&id);
                }
                #[cfg(exact_canvas_images)]
                let image_url = match self.snapshot.row::<ImageSource>(id) {
                    Some((src, s)) => crate::symbols::source(src, s),
                    None => "".into(),
                };
                #[cfg(not(exact_canvas_images))]
                let image_url = "";
                push_str(&mut buf, &image_url);
                #[cfg(exact_native)]
                push_str(&mut buf, self.placeholder(id));
                #[cfg(not(exact_native))]
                push_str(&mut buf, "");
                // Optional paint records precede the field tag (0..=7). Missing records
                // clear earlier values, including when only the effective scheme changed.
                #[cfg(all(exact_native, any(feature = "status-bar", not(target_os = "android"))))]
                if let Some((bars, _)) = self.snapshot.row::<exact_scene::SystemBars>(id) {
                    for (tag, style) in [(0x40, bars.style & 3), (0x42, bars.style >> 2)] {
                        let light = match style {
                            1 => dark,
                            2 => true,
                            3 => false,
                            _ => continue,
                        };
                        buf.push(tag | u8::from(light));
                    }
                }
                #[cfg(exact_native)]
                self.encode_box_paint(&mut buf, id, shade);
                sparse::push_stand_in(&mut buf, &self.snapshot, id);
                #[cfg(all(exact_native, any(feature = "hit-slop", not(target_os = "android"))))]
                if let Some((s, _)) = self.snapshot.row::<exact_scene::Slop>(id) {
                    buf.push(0x20);
                    push_floats(&mut buf, [s.top, s.right, s.bottom, s.left]);
                }
                #[cfg(all(exact_native, exact_context_events))]
                if let Some((acts, menu)) = crate::context::asks(&self.snapshot, id) {
                    buf.push(0x24 | u8::from(acts));
                    push_u32(&mut buf, menu);
                }
                #[cfg(all(exact_native, any(exact_pointer_events, not(target_os = "android"))))]
                if let Some((hears, _)) = self.snapshot.row::<exact_scene::PointerTarget>(id) {
                    // A capture-only listener yields the contact to an ordinary listener.
                    let capture = exact_core_plan::DOWN_CAPTURE
                        && hears.down == 2
                        && hears.motion | hears.up == 0;
                    buf.push(if capture {
                        0x2f
                    } else {
                        0x2a | hears.motion as u8
                    });
                }
                #[cfg(exact_native)]
                self.encode_looks(&mut buf, id, dark);
                #[cfg(all(exact_native, any(exact_access_actions, not(target_os = "android"))))]
                if let Some((_, buttons)) = self.snapshot.row::<exact_scene::AccessActions>(id) {
                    buf.push(0x23);
                    let buttons = buttons.split(' ').flat_map(str::parse).collect::<Vec<_>>();
                    push_ids(&mut buf, &buttons);
                }
                #[cfg(exact_access_sets)]
                if let Some((set, role)) = self.snapshot.row::<exact_scene::AccessSet>(id) {
                    buf.push(0x28);
                    for value in [
                        set.position,
                        set.size,
                        set.rows,
                        set.columns,
                        set.row,
                        set.column,
                        set.multiselectable,
                    ] {
                        push_u32(&mut buf, value);
                    }
                    push_str(&mut buf, role);
                }
                #[cfg(exact_interest)]
                if let Some((inv, _)) = self.snapshot.row::<exact_scene::Invocation>(id) {
                    if inv.interest != 0 {
                        buf.push(0x2d);
                        push_u32(&mut buf, inv.interest);
                    }
                }
                #[cfg(exact_advisory)]
                if let Some((_, row)) = self.snapshot.row::<exact_scene::AdvisoryTitle>(id) {
                    // The other settings of the element follow, each after U+0001.
                    let text = row.split('\u{1}').next().unwrap_or_default();
                    if !text.is_empty() {
                        buf.push(0x2c);
                        push_str(&mut buf, text);
                    }
                }
                #[cfg(all(exact_native, any(exact_shared_elements, not(target_os = "android"))))]
                if let Some(name) = self.engine.shared_element(id).filter(|n| !n.is_empty()) {
                    buf.push(0x26);
                    push_str(&mut buf, &name);
                }
                #[cfg(all(exact_native, any(exact_android_shortcuts, not(target_os = "android"))))]
                if let Some((_, chords)) = self.snapshot.row::<exact_scene::Shortcut>(id) {
                    crate::shortcuts::encode(&mut buf, chords);
                }
                crate::fields::encode_field_hints(
                    &mut buf,
                    &self.snapshot,
                    id,
                    dark,
                    false,
                    #[cfg(all(exact_native, any(exact_hint_size, not(target_os = "android"))))]
                    || {
                        self.engine
                            .placeholder_metrics(id, cfg!(exact_field_sizing))
                    },
                    #[cfg(all(exact_native, exact_android_slider))]
                    || self.engine.slider_parts(id),
                    #[cfg(exact_dynamic_colours)]
                    host_dark,
                    #[cfg(exact_dynamic_colours)]
                    self.dynamic_colours.palette.as_ref(),
                );
            }
        }

        #[cfg(exact_native)]
        motion::encode_motion(
            &mut buf,
            &self.snapshot,
            if whole { None } else { _rev },
            node_entries,
            #[cfg(any(test, exact_android_animation_start))]
            self.deadline.clock.origin_ms(),
            |id| material::effective_dark(&self.snapshot, id, host_dark, ignore_colour_scope),
        );
        crate::gestures::encode_gesture_tail(
            &mut buf,
            whole,
            removed,
            gesture_updates,
            removed_gestures,
            &mut self.gesture_nodes,
            &mut self.prev_gesture_styles,
            &self.snapshot,
        );
        #[cfg(any(exact_back_fence, not(target_os = "android")))]
        if !self.snapshot.entries().is_empty() {
            #[cfg(not(exact_native))]
            let selected_orders = self.snapshot_selected_orders.clone();
            #[cfg(exact_native)]
            let selected_orders = None;
            let mut entry_rows = crate::entries_delta::extract_entries_with(
                &self.snapshot,
                &self.snapshot_col_rects,
                selected_orders,
                self.snapshot_back_top,
            );
            #[cfg(all(exact_native, exact_dialogs))]
            for r in &mut entry_rows {
                if r.node_id != 0 && self.dialogs.has_own_window(r.node_id) {
                    r.is_back_top = false;
                }
            }
            #[cfg(exact_native)]
            if let Some(top) = entry_rows.iter_mut().find(|r| r.is_back_top) {
                top.back_guarded = self.snapshot_back_guarded;
            }
            #[cfg(exact_native)]
            let tabbed = self
                .snapshot
                .entries()
                .iter()
                .any(|(e, _)| e.stack().is_some());
            #[cfg(not(exact_native))]
            let tabbed = self.snapshot_selected_orders.is_some();
            crate::entries_delta::mark_back_incoming(
                &mut entry_rows,
                &self.snapshot_back_popped,
                &self.snapshot_col_rects,
                tabbed,
            );
            #[cfg(all(exact_native, exact_dialogs))]
            for r in &mut entry_rows {
                if r.node_id != 0 && self.dialogs.has_own_window(r.node_id) {
                    r.is_back_incoming = false;
                }
            }
            crate::entries_delta::encode_entries_tail(&mut buf, &entry_rows);
            #[cfg(exact_native)]
            crate::entries_delta::encode_route_sources(&mut buf, &self.snapshot);
            #[cfg(all(exact_native, any(exact_page_keyframes, not(target_os = "android"))))]
            crate::page_motion::encode(&mut buf, &self.snapshot_page_motion);
        }
        push_records(&mut buf, AX_VALUE_TAIL_MAGIC, &valued_entries);
        #[cfg(all(exact_native, any(exact_material_backdrop, not(target_os = "android"))))]
        push_records(&mut buf, u32::from_le_bytes(*b"BLUR"), &backdrops);
        #[cfg(all(exact_native, exact_android_file_drops))]
        if whole
            || !removed.is_empty()
            || _rev.is_some_and(|r| {
                !r.drop_targets.is_empty()
                    || r.removals
                        .iter()
                        .any(|row| row.table == Table::DropTarget as u32)
            })
        {
            let targets = self.snapshot.rows::<exact_scene::DropTarget>();
            push_u32(&mut buf, u32::from_le_bytes(*b"DROP"));
            let count = buf.len();
            push_u32(&mut buf, 0);
            let mut total = 0u32;
            for (row, value) in targets.values() {
                let filter = &value[..row.type_end as usize];
                if exact_core_plan::file_drop_filter(filter) {
                    push_u32(&mut buf, row.node);
                    push_str(&mut buf, filter);
                    total += 1;
                }
            }
            buf[count..count + 4].copy_from_slice(&total.to_le_bytes());
        }
        #[cfg(all(feature = "tier2-text", exact_tier2_text))]
        crate::tier2_text::encode_glyph_lines_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            &self.engine,
            &node_entries,
            &mut self.tier2_delta,
        );
        #[cfg(all(exact_native, exact_video))]
        crate::video::encode_video_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            &node_entries,
            &mut self.live_videos,
            |id| crate::player::flags(&self.engine, &self.snapshot, id),
        );
        #[cfg(all(exact_native, exact_audio))]
        self.encode_audio_tail(&mut buf, whole);
        #[cfg(exact_media_seek)]
        self.encode_seeks(&mut buf);
        #[cfg(exact_video_picture)]
        self.encode_picture(&mut buf);
        #[cfg(all(exact_native, exact_canvas_capture))]
        self.encode_captures(&mut buf);
        #[cfg(exact_show_picker)]
        self.encode_pickers(&mut buf);
        #[cfg(all(exact_native, exact_android_frames))]
        self.encode_frames(&mut buf, node_entries);
        #[cfg(exact_vectors)]
        crate::vectors::encode_vector_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            node_entries,
            host_dark,
            ignore_colour_scope,
            &mut self.live_vectors,
        );
        #[cfg(all(exact_native, exact_transforms))]
        crate::transforms::encode_transform_tail(
            &mut buf,
            whole,
            _rev,
            &self.snapshot,
            node_entries,
            &mut self.live_transforms,
        );
        #[cfg(all(exact_native, exact_gradients))]
        self.encode_gradient_tail(&mut buf, whole, _rev, node_entries, ignore_colour_scope);
        #[cfg(all(exact_native, any(exact_markdown_labels, exact_field_decorations)))]
        {
            let changes = crate::schemed_rows::Changes {
                whole,
                rev: _rev,
                nodes: node_entries,
                dark: self.dark,
                ignore_colour_scope,
            };
            #[cfg(exact_markdown_labels)]
            self.encode_atom_tail(&mut buf, &changes);
            #[cfg(exact_field_decorations)]
            self.encode_decoration_tail(&mut buf, &changes);
        }
        #[cfg(all(exact_native, exact_backdrop_blur))]
        self.encode_backdrop_tail(&mut buf, whole);
        #[cfg(all(exact_native, exact_dialogs))]
        crate::dialogs::encode_dialog_tail(
            &self.engine,
            &mut buf,
            whole,
            &self.snapshot,
            &self.test_ids,
            &mut self.dialogs,
            self.dark,
        );
        #[cfg(exact_motion_transaction)]
        if std::mem::take(&mut self.still) {
            buf.extend(crate::STILL_TAIL_MAGIC.to_le_bytes());
        }
        #[cfg(any(exact_list_reveals, exact_field_commands))]
        commands::encode(&mut buf, &mut self.host_commands);
        #[cfg(all(exact_native, exact_android_placement))]
        self.encode_placements(&mut buf);
        #[cfg(all(exact_native, exact_native_views))]
        {
            let at = buf.len();
            let live_set_changed = crate::native_views::encode_native_views_tail(
                &mut buf,
                whole,
                _rev,
                &self.snapshot,
                node_entries,
                &mut self.live_native_views,
            );
            if whole {
                self.native_view_colours.clear();
            }
            crate::native_views::encode_native_colours(
                &mut buf,
                at,
                &self.snapshot,
                host_dark,
                ignore_colour_scope,
                &self.live_native_views,
                &mut self.native_view_colours,
            );
            if self.live_native_views.is_empty() {
                self.live_native_view_flags.clear();
            } else {
                let nv_flags_need_refresh = whole
                    || live_set_changed
                    || self.live_native_view_flags.is_empty()
                    || node_entries.iter().any(|(id, mask)| {
                        mask & MASK_GEOM != 0 && self.live_native_view_flags.contains_key(id)
                    })
                    || _rev.is_some_and(|r| {
                        crate::native_views::rev_touches_native_view_paths(
                            &self.snapshot,
                            &self.live_native_views,
                            &self.live_native_view_flags,
                            r,
                        )
                    });
                if nv_flags_need_refresh {
                    crate::native_views::record_native_view_path_flags(
                        &self.snapshot,
                        &self.cover_roots,
                        &self.live_native_views,
                        &mut self.live_native_view_flags,
                    );
                }
            }
        }
        self.delta_buf = buf;
    }
}

mod bytes;
#[cfg(any(exact_android_child_order, not(target_os = "android")))]
mod children;
#[cfg(any(exact_list_reveals, exact_field_commands))]
mod commands;
mod extent;
#[cfg(exact_native)]
mod looks;
#[cfg(exact_native)]
mod motion;
mod positions;
mod sparse;
mod text_style;
#[cfg(all(exact_native, any(test, exact_android_drag_timelines)))]
mod timelines;
mod whole;
mod wire;
