//! A whole scene: its entries, inert nodes and frame documents.
use super::*;

#[inline]
pub(super) fn child_authored_inert(
    snapshot: &Snapshot,
    entry_nodes: &BTreeSet<u32>,
    id: u32,
    parent_inert: bool,
) -> bool {
    snapshot.item(id).is_some_and(|item| {
        item.node.flags & flag::AUTHOREDINERT != 0
            || (parent_inert && (!entry_nodes.contains(&id) || snapshot.authored_inert(id)))
    })
}

pub(super) fn update_inert(sent: &mut BTreeSet<u32>, id: u32, inert: bool) -> bool {
    if inert {
        sent.insert(id)
    } else {
        sent.remove(&id)
    }
}

impl Session {
    #[cfg(all(exact_native, exact_android_frames))]
    pub(super) fn encode_frames(&mut self, buf: &mut Vec<u8>, entries: &[(u32, u8)]) {
        use exact_core_engine::HostCommand::ReloadFrame;
        use exact_core_plan::{node_bindings, vocab::PropId, BindingKey};
        use exact_scene::{Target, WebViewSource};

        let plan = self.engine.plan();
        let header = &self.snapshot.header;
        for &(id, mask) in entries {
            if mask & MASK_META_STR == 0 {
                continue;
            }
            let Some((_, source)) = self.snapshot.row::<WebViewSource>(id) else {
                continue;
            };
            let target = Target::new(
                header.revision,
                id,
                self.snapshot.item(id).unwrap().node.generation,
            );
            let Some(site) = self.engine.webview_policy(header.session, target) else {
                continue;
            };
            let node = plan.node(exact_plan::NodesId(site - 1));
            let scripts = node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::Sandbox) && b.direct_text(plan) == Some("allow-scripts")
            });
            buf.extend_from_slice(b"EXWF");
            push_u32(buf, id);
            let load = node
                .handlers
                .iter()
                .any(|id| plan.handler(id).event == exact_plan::EventKind::Load);
            buf.push(u8::from(scripts) | (u8::from(load) << 1));
            push_str(buf, source);
        }
        self.host_commands.retain(|command| {
            if let ReloadFrame(id) = command {
                buf.extend_from_slice(b"EXWR");
                push_u32(buf, *id);
                return false;
            }
            true
        });
    }

    fn rebuild_sent_inert(&mut self) {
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
            let eff =
                child_authored_inert(&self.snapshot, &self.sent_entry_nodes, id, parent_inert);
            if eff {
                self.sent_inert.insert(id);
            }
            for &cid in item.children.iter().rev() {
                stack.push((cid, eff));
            }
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

    pub(crate) fn encode_tail_only(&mut self, revision: u64, generation: u32) {
        self.encode_nodes(revision, generation, false, None, &[], &[], &[], &[], &[]);
    }
}
