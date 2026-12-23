//! Applies a live `SlotDelta` in proportion to the slots it patches (`P1`): the region writes and
//! the C ABI records only the patched nodes, not the screen around them.

use crate::remote_runtime::{reconcile_islands_pure, validate_patchable_slot, RemoteRegion};
use crate::scene_project::{slot_field, write_changed_fields, ProjectedScene, SlotField};
use exact_core::sub_arena::{SubArenaProfile, SubArenaQuota, SubArenaTable};
use exact_core::CoreSession;
use exact_sdui_wire::{NodeKind, ScalarValue, WireError, MAX_SLOT_DELTA_PATCHES};
use std::collections::{BTreeMap, BTreeSet};

impl RemoteRegion {
    /// Commit one live delta, answering whether it advanced the stream's sequence.
    pub(crate) fn apply_live_slot_delta(
        &mut self,
        session: &mut CoreSession,
        arenas: &mut SubArenaTable,
        skeleton_id: u64,
        seq: u64,
        patches: Vec<(u16, ScalarValue)>,
        next_rev: &mut impl FnMut() -> u32,
    ) -> Result<bool, WireError> {
        if !self.has_skeleton || skeleton_id != self.skeleton_id {
            return Err(WireError::InvalidTag);
        }
        if patches.len() > MAX_SLOT_DELTA_PATCHES {
            return Err(WireError::BudgetExceeded);
        }
        if seq <= self.last_seq {
            return Ok(false);
        }
        for (slot_idx, _) in &patches {
            validate_patchable_slot(&self.nodes, *slot_idx)?;
        }
        if patches
            .iter()
            .any(|(idx, val)| self.slot_values.get(idx) != Some(val))
        {
            let rev = next_rev();
            // A component registered since the last projection can show or hide any node.
            if self.components_changed {
                self.rebuild_with_patches(session, arenas, rev, patches)?;
            } else {
                self.commit_patched_nodes(session, arenas, rev, patches)?;
            }
        }
        self.last_seq = seq;
        Ok(true)
    }

    fn commit_patched_nodes(
        &mut self,
        session: &mut CoreSession,
        arenas: &mut SubArenaTable,
        revision: u32,
        patches: Vec<(u16, ScalarValue)>,
    ) -> Result<(), WireError> {
        let mut staged = BTreeMap::new();
        let mut patches_island_child = false;
        for (slot_idx, value) in &patches {
            let parent = self.nodes[usize::from(*slot_idx)].parent;
            patches_island_child |= self
                .nodes
                .get(usize::from(parent))
                .is_some_and(|node| node.kind == NodeKind::ComponentIsland);
            // A hidden fallback keeps its slot value and has no projected node.
            let nodes = &self.projected.nodes;
            if let Ok(pos) = nodes.binary_search_by_key(slot_idx, |node| node.node_idx) {
                let node = staged.entry(pos).or_insert_with(|| nodes[pos].clone());
                match slot_field(node.kind) {
                    Some(SlotField::Text) => node.text = value.to_display(),
                    Some(SlotField::Label) => node.label = Some(value.to_display()),
                    None => {}
                }
            }
        }
        arenas
            .run_turn(
                session,
                self.arena_id,
                SubArenaProfile::FirstParty,
                |turn| {
                    turn.set_quota(SubArenaQuota::FIRST_PARTY_DEFAULT)?;
                    for (&pos, node) in &staged {
                        let prev = &self.projected.nodes[pos];
                        write_changed_fields(turn, node.slot_id, Some(prev), node)?;
                    }
                    Ok(())
                },
            )
            .map_err(|_| WireError::BudgetExceeded)?;
        if let Some(changed) = &mut self.changed_nodes {
            changed.extend(staged.keys());
        }
        for (pos, node) in staged {
            self.projected.nodes[pos] = node;
        }
        self.projected.revision = revision;
        self.revision = revision;
        self.slot_values.extend(patches);
        if patches_island_child {
            (self.islands, self.degraded_islands) = reconcile_islands_pure(
                &self.islands,
                &self.registered_components,
                &self.nodes,
                &self.slot_values,
            );
        }
        Ok(())
    }

    fn rebuild_with_patches(
        &mut self,
        session: &mut CoreSession,
        arenas: &mut SubArenaTable,
        revision: u32,
        patches: Vec<(u16, ScalarValue)>,
    ) -> Result<(), WireError> {
        let mut slot_values = self.slot_values.clone();
        slot_values.extend(patches);
        let (islands, degraded_islands) = reconcile_islands_pure(
            &self.islands,
            &self.registered_components,
            &self.nodes,
            &slot_values,
        );
        let (slots, projected) = self.stage_commit_projection(
            session,
            arenas,
            self.skeleton_id,
            revision,
            &self.nodes,
            &slot_values,
            &self.style_presets,
        )?;
        self.slot_values = slot_values;
        self.adopt_projection(revision, islands, degraded_islands, slots, projected);
        Ok(())
    }
}

/// The scene last recorded for one arena, and the one before it as the base of a `PRJ1` delta.
pub(crate) struct RecordedScene {
    cur: ProjectedScene,
    prev: Option<ProjectedScene>,
    /// Positions where `cur` may differ from `prev`; `None` when any node may.
    changed: Option<BTreeSet<usize>>,
}

impl RecordedScene {
    pub(crate) fn new(scene: ProjectedScene) -> Self {
        Self {
            cur: scene,
            prev: None,
            changed: None,
        }
    }

    pub(crate) fn scene(&self) -> &ProjectedScene {
        &self.cur
    }

    pub(crate) fn replace(&mut self, scene: ProjectedScene) {
        self.prev = Some(std::mem::replace(&mut self.cur, scene));
        self.changed = None;
    }

    /// Record `scene`, which differs from the recorded one only at `changed`.
    pub(crate) fn patch(&mut self, scene: &ProjectedScene, changed: &BTreeSet<usize>) {
        match (&mut self.prev, &self.changed) {
            (Some(prev), Some(behind)) => copy_nodes(prev, &self.cur, behind),
            _ => self.prev = Some(self.cur.clone()),
        }
        copy_nodes(&mut self.cur, scene, changed);
        self.changed = Some(changed.clone());
    }

    pub(crate) fn to_prj1_bytes(&self, since_revision: u32) -> Result<Vec<u8>, WireError> {
        self.cur
            .encode_prj1(self.prev.as_ref(), since_revision, self.changed.as_ref())
    }
}

fn copy_nodes(to: &mut ProjectedScene, from: &ProjectedScene, positions: &BTreeSet<usize>) {
    for &pos in positions {
        to.nodes[pos] = from.nodes[pos].clone();
    }
    to.revision = from.revision;
}
