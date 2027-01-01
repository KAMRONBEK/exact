//! A whole scene: its entries and inert nodes.
use super::*;

pub(super) fn update_inert(sent: &mut BTreeSet<u32>, id: u32, inert: bool) -> bool {
    if inert {
        sent.insert(id)
    } else {
        sent.remove(&id)
    }
}

pub(super) fn propagate_inert(
    snapshot: &Snapshot,
    sent: &mut BTreeSet<u32>,
    inert_toggled: BTreeMap<u32, bool>,
    mut mark: impl FnMut(u32),
) {
    if !inert_toggled.is_empty() {
        let mut visited: BTreeSet<u32> = inert_toggled.keys().copied().collect();
        for (&root, &root_inert) in &inert_toggled {
            mark(root);
            let mut stack = vec![(root, root_inert)];
            while let Some((cur, cur_inert)) = stack.pop() {
                if let Some(item) = snapshot.item(cur) {
                    for &cid in &item.children {
                        if !visited.insert(cid) {
                            continue;
                        }
                        let Some(child) = snapshot.item(cid) else {
                            continue;
                        };
                        let cid_inert = snapshot.authored_in_walk(child, cur_inert);
                        if update_inert(sent, cid, cid_inert) {
                            mark(cid);
                            stack.push((cid, cid_inert));
                        }
                    }
                }
            }
        }
    }
}

impl Session {
    fn rebuild_sent_inert(&mut self) {
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))
        ))]
        self.dialogs.changed_panels.clear();
        self.sent_inert.clear();
        self.sent_entry_nodes.clear();
        if !self.snapshot.has_authored_inert() {
            return;
        }
        for (e, _) in self.snapshot.entries() {
            self.sent_entry_nodes.insert(e.node);
        }
        let mut stack: Vec<(u32, bool)> = self
            .snapshot
            .roots()
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, parent_inert)) = stack.pop() {
            let Some(item) = self.snapshot.item(id) else {
                continue;
            };
            let eff = self.snapshot.authored_in_walk(item, parent_inert);
            if eff {
                self.sent_inert.insert(id);
            }
            for &cid in item.children.iter().rev() {
                stack.push((cid, eff));
            }
        }
    }

    /// The colour of a text or a symbol that names none. The uniform renderer has them black or white, and
    /// what the host draws of its page has to look the same.
    pub(crate) fn default_ink_argb(&self, dark: bool) -> u32 {
        match (cfg!(feature = "uniform"), dark) {
            (false, _) => self.default_on_surface_argb(dark),
            (true, true) => 0xFFFFFFFF,
            (true, false) => 0xFF000000,
        }
    }

    #[inline]
    pub(crate) fn default_on_surface_argb(&self, dark: bool) -> u32 {
        #[cfg(exact_dynamic_colours)]
        if let Some(p) = self.dynamic_colours.palette {
            return p.role(dynamic_colours::MaterialRole::OnSurface, dark);
        }
        if dark {
            0xFFF8FAFC
        } else {
            0xFF0F172A
        }
    }

    // A theme refresh and a full revision use the same scene order and metadata.
    pub(super) fn whole_entries(&mut self, _gestures: &mut Vec<(u32, String)>) -> Vec<(u32, u8)> {
        self.sent_nodes.clear();
        self.clear_sent_geom();
        self.sent_children.clear();
        self.test_ids.clear();
        self.prev_quiet.clear();
        #[cfg(all(exact_native, exact_scene_admission))]
        self.sent_scopes.clear();
        #[cfg(any(
            exact_dynamic_colours,
            all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
        ))]
        self.dynamic_colours.clear_accent_text();
        self.rebuild_sent_inert();
        let snapshot = &self.snapshot;
        let order = snapshot.all_reading_order();
        let mut node_ids = Vec::with_capacity(order.len());
        for id in order {
            node_ids.push((id, MASK_ALL));
            #[cfg(exact_native)]
            if let Some((_, spec)) = snapshot.row::<Gesture>(id) {
                if !spec.is_empty() {
                    _gestures.push((id, spec.clone()));
                }
            }
            #[cfg(all(exact_native, exact_scene_admission))]
            material::record_whole_scope(snapshot, id, &mut self.sent_scopes);
            #[cfg(any(
                exact_dynamic_colours,
                all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
            ))]
            dynamic_colours::update_surface_chain(snapshot, id, &mut self.dynamic_colours);
        }
        node_ids
    }

    pub(crate) fn encode_whole_from_snapshot(&mut self, rev: u64, generation: u32) {
        self.cover_roots = self.snapshot.cover_roots().collect();
        let mut gestures = Vec::new();
        let ids = self.whole_entries(&mut gestures);
        #[cfg(all(exact_native, exact_dialogs))]
        self.follow_all_windows();
        self.encode_nodes(rev, generation, true, None, &[], &[], &ids, &gestures, &[]);
    }

    /// Encode a delta that no scene revision caused.
    pub(crate) fn encode_tail_only(&mut self, revision: u64, generation: u32) {
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(exact_popovers, all(exact_android_canvas, not(exact_core_product)))
        ))]
        if !self.dialogs.changed_panels.is_empty() {
            // A new presentation can change the inertness of the panel's nodes.
            let rev = Revision {
                header: exact_scene::Header {
                    whole: 0,
                    roots: self.roots.len() as u32,
                    ..self.snapshot.header
                },
                children: self.roots.clone(),
                ..Default::default()
            };
            self.encode_delta_with_ids(&rev, &[], &[], false, false);
            return;
        }
        self.encode_nodes(revision, generation, false, None, &[], &[], &[], &[], &[]);
    }
}
