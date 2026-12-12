//! LLP 1123 D3, D13, D14: each scroller's terms for the presenter's writer
//! (`ScrollInsetsIOS`), which also carry its reach, each other box's reach (`Presenter.setReach`),
//! where each owner's root lies by its own placement (`OwnerBlocks.rootOffsets`) and the scroller
//! each owner registers on its top and bottom (`OwnerBlocks.edgeScrollers`, the insets model's rule
//! 4), sent as they change.

use super::Host;
use crate::batch::Batch;
use exact_kernel::id::IdMap;
use exact_kernel::{Edge, ScrollTerms, ViewId};
use exact_runner::DataSource;

/// What the presenter last heard of each scroller's terms, each native view's terms, each other
/// box's reach and background extension, each owner's root's own placement, content-root clearance,
/// registered scrollers and root additional-inset writes, each candidate holder's reach, and D12
/// scrollport/edge-effect bars.
#[derive(Default)]
pub(super) struct ReachSent {
    terms: IdMap<ViewId, ScrollTerms>,
    native_terms: IdMap<ViewId, ScrollTerms>,
    reach: IdMap<ViewId, [f32; 4]>,
    extensions: IdMap<ViewId, [f32; 4]>,
    holder_reach: IdMap<ViewId, [f32; 4]>,
    offsets: IdMap<ViewId, [f32; 4]>,
    cleared: IdMap<ViewId, [f32; 4]>,
    edges: IdMap<ViewId, [Option<ViewId>; 2]>,
    owner_writes: IdMap<ViewId, ([f32; 4], [f32; 4])>,
    scrollport_bars: Vec<ViewId>,
    bar_edge_effects: Vec<(ViewId, Edge, Option<ViewId>)>,
}

impl ReachSent {
    /// Seeds `extensions` from `old` for views kept across an in-place plan replacement whose
    /// retained `Mirror` still carries `"boxExtension"`, so unchanged extensions emit nothing and
    /// removed ones enter `stale` and clear.
    pub(super) fn seed_extensions(
        &mut self,
        old: &Self,
        mirror: &IdMap<ViewId, Box<super::Mirror>>,
        order: &[ViewId],
    ) {
        for &id in order {
            if mirror
                .get(&id)
                .is_some_and(|m| m.kind.is_some() && m.props.contains_key("boxExtension"))
            {
                self.extensions.insert(
                    id,
                    old.extensions.get(&id).copied().unwrap_or([f32::NAN; 4]),
                );
            }
        }
    }
}

impl<D: DataSource> Host<D> {
    /// Sends each scroller's terms and each other box's reach that changed since the presenter
    /// last heard them, and takes them back from a live box that has them no more. A box whose
    /// style reaches has `Kernel::box_reach`. The `holderReach` op gives each candidate box the
    /// reach it would take with an owner's container mounted in it (`Kernel::holder_reach`), which
    /// only the host that mounts the container there applies, in place of the box's own. A band
    /// or a keyboard moves them with no box moving, and so can a commit or a report that owes no
    /// layout (`Kernel::scroll_terms`), so every batch that goes out carries what changed; while a
    /// layout is withheld none does, and the settled layout's batch carries them with its frames.
    pub(super) fn emit_reach(&mut self, batch: &mut Batch) {
        let kernel = self.runner.kernel();
        if self.layout_withheld {
            return;
        }
        let sent = &mut self.reach_sent;
        let mut terms = IdMap::default();
        for (key, t) in kernel.all_scroll_terms() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            if sent.terms.get(&node.id) != Some(&t) {
                batch.scroll_terms(node.id, Some(&t));
            }
            terms.insert(node.id, t);
        }
        for id in sent.terms.keys() {
            if !terms.contains_key(id) && kernel.node(*id).is_some() {
                batch.scroll_terms(*id, None);
            }
        }
        sent.terms = terms;
        let mut reach = IdMap::default();
        for key in kernel.reaching_boxes() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            let Some(r) = kernel
                .box_reach(key)
                .filter(|r| r.iter().any(|&x| x != 0.0))
            else {
                continue;
            };
            if sent.reach.get(&node.id) != Some(&r) {
                batch.reach(node.id, Some(r));
            }
            reach.insert(node.id, r);
        }
        for id in sent.reach.keys() {
            if !reach.contains_key(id) && kernel.node(*id).is_some() {
                batch.reach(*id, None);
            }
        }
        sent.reach = reach;
        let mut holder_reach = IdMap::default();
        for key in kernel.owner_holders() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            // An answer of none on any edge is sent only to a box whose own reach it replaces
            let Some(r) = kernel
                .holder_reach(key)
                .filter(|r| r.iter().any(|&x| x != 0.0) || sent.reach.contains_key(&node.id))
            else {
                continue;
            };
            if sent.holder_reach.get(&node.id) != Some(&r) {
                batch.holder_reach(node.id, Some(r));
            }
            holder_reach.insert(node.id, r);
        }
        for id in sent.holder_reach.keys() {
            if !holder_reach.contains_key(id) && kernel.node(*id).is_some() {
                batch.holder_reach(*id, None);
            }
        }
        sent.holder_reach = holder_reach;
        // Where each owner's root lies by its own placement, which the host measures it by apart from its
        // clearance (D3), taken back from an owner that is no longer one
        let offsets: IdMap<ViewId, [f32; 4]> = kernel.root_offsets().into_iter().collect();
        for (&id, &o) in &offsets {
            if sent.offsets.get(&id) != Some(&o) {
                batch.root_offset(id, Some(o));
            }
        }
        for id in sent.offsets.keys() {
            if !offsets.contains_key(id) && kernel.node(*id).is_some() {
                batch.root_offset(*id, None);
            }
        }
        sent.offsets = offsets;
        // What the host clears from each owner's allocation edges for its content root (D3, D4, D11),
        // read by `IntoView`'s page alignment (`OwnerBlocks.ownerCleared`), taken back once no longer an owner
        let cleared: IdMap<ViewId, [f32; 4]> = kernel.owner_cleared().into_iter().collect();
        for (&id, &c) in &cleared {
            if sent.cleared.get(&id) != Some(&c) {
                batch.owner_cleared(id, Some(c));
            }
        }
        for id in sent.cleared.keys() {
            if !cleared.contains_key(id) && kernel.node(*id).is_some() {
                batch.owner_cleared(*id, None);
            }
        }
        sent.cleared = cleared;
        // The scroller each owner registers on its top and bottom, taken back from an owner that is no longer one
        let edges: IdMap<ViewId, [Option<ViewId>; 2]> =
            kernel.edge_scrollers().into_iter().collect();
        for (&id, &e) in &edges {
            if sent.edges.get(&id) != Some(&e) {
                batch.edge_scrollers(id, Some(e));
            }
        }
        for id in sent.edges.keys() {
            if !edges.contains_key(id) && kernel.node(*id).is_some() {
                batch.edge_scrollers(*id, None);
            }
        }
        sent.edges = edges;
        // Native views' safe-area terms (LLP 1123 D15)
        let mut native_terms = IdMap::default();
        for (key, t) in kernel.all_native_terms() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            if sent.native_terms.get(&node.id) != Some(&t) {
                batch.native_terms(node.id, Some(&t));
            }
            native_terms.insert(node.id, t);
        }
        for id in sent.native_terms.keys() {
            if !native_terms.contains_key(id) && kernel.node(*id).is_some() {
                batch.native_terms(*id, None);
            }
        }
        sent.native_terms = native_terms;
        // Owner roots' own additionalSafeAreaInsets writes (LLP 1123 D11)
        let mut owner_writes = IdMap::default();
        for (id, additional, padding) in kernel.all_owner_writes() {
            let entry = (additional, padding);
            if sent.owner_writes.get(&id) != Some(&entry) {
                batch.owner_writes(id, Some(entry));
            }
            owner_writes.insert(id, entry);
        }
        for id in sent.owner_writes.keys() {
            if !owner_writes.contains_key(id) && kernel.node(*id).is_some() {
                batch.owner_writes(*id, None);
            }
        }
        sent.owner_writes = owner_writes;
        // Bars mounted on their parent scroller's scrollport (LLP 1123 D12)
        let scrollport_bars = kernel.all_scrollport_bars();
        if sent.scrollport_bars != scrollport_bars {
            batch.scrollport_bars(&scrollport_bars);
            sent.scrollport_bars = scrollport_bars;
        }
        // Authored `edge-effect` bar registrations (LLP 1123 D12)
        let bar_edge_effects = kernel.all_bar_edge_effects();
        if sent.bar_edge_effects != bar_edge_effects {
            batch.bar_edge_effects(&bar_edge_effects);
            sent.bar_edge_effects = bar_edge_effects;
        }
        // Background extensions (`-exact-safe-area-extend`, LLP 1123 D13): tracked like `reach` so
        // band changes update or clear `boxExtension` even when the node's own frame stays fixed.
        let mut next_extensions = IdMap::default();
        let mut changed_extensions: Vec<(ViewId, [f32; 4])> = Vec::new();
        for key in kernel.extending_boxes() {
            let Some(node) = kernel.node_by_key(key) else {
                continue;
            };
            let id = node.id;
            if node.is_inline_run()
                || self.flat.nodes.contains(&id)
                || self.native_protected_id(id)
                || !kernel.can_extend(key)
                || !self.mirror.get(&id).is_some_and(|m| m.kind.is_some())
            {
                continue;
            }
            let Some(ext) = kernel.extension(key).filter(|edges| *edges != [0.0; 4]) else {
                continue;
            };
            if self.reach_sent.extensions.get(&id) != Some(&ext) {
                changed_extensions.push((id, ext));
            }
            next_extensions.insert(id, ext);
        }
        let stale: Vec<ViewId> = self
            .reach_sent
            .extensions
            .keys()
            .copied()
            .filter(|id| {
                !next_extensions.contains_key(id)
                    && kernel.node(*id).is_some()
                    && !self.native_protected_id(*id)
                    && self.mirror.get(id).is_some_and(|m| m.kind.is_some())
            })
            .collect();
        self.reach_sent.extensions = next_extensions;
        let mut prop_buf = String::new();
        for (id, edges) in changed_extensions {
            let Some(mirror) = self.mirror.get_mut(&id) else {
                continue;
            };
            prop_buf.clear();
            for (i, v) in edges.into_iter().enumerate() {
                if i > 0 {
                    prop_buf.push(' ');
                }
                crate::style::push_num(&mut prop_buf, v);
            }
            mirror.derived_prop_str(id, "boxExtension", Some(prop_buf.as_str()), batch);
        }
        for id in stale {
            if let Some(mirror) = self.mirror.get_mut(&id) {
                mirror.derived_prop_str(id, "boxExtension", None, batch);
            }
        }
    }
}

impl Batch {
    /// `{"op":"scrollTerms","id":…,"scrollTerms":{…}}`, a scroller's terms as the agent's `node`
    /// reply carries them (`exact_runner::json::scroll_terms`), or `{"op":"scrollTerms","id":…}`
    /// when it has none.
    pub(crate) fn scroll_terms(&mut self, id: ViewId, terms: Option<&ScrollTerms>) {
        self.terms_op("scrollTerms", id, terms);
    }

    /// `{"op":"nativeTerms","id":…,"scrollTerms":{…}}`, a native view box's safe-area terms (D15),
    /// or `{"op":"nativeTerms","id":…}` when withdrawn.
    pub(crate) fn native_terms(&mut self, id: ViewId, terms: Option<&ScrollTerms>) {
        self.terms_op("nativeTerms", id, terms);
    }

    fn terms_op(&mut self, name: &str, id: ViewId, terms: Option<&ScrollTerms>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"");
            s.push_str(name);
            s.push_str("\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some(t) = terms {
                s.push_str(",\"scrollTerms\":");
                exact_runner::json::scroll_terms(t, s);
            }
            s.push('}');
        });
    }

    /// `{"op":"ownerWrites","id":…,"additional":[…],"padding":[…]}`, an owner root's own
    /// additional safe-area writes (D11), or `{"op":"ownerWrites","id":…}` when cleared to zero.
    pub(crate) fn owner_writes(&mut self, id: ViewId, writes: Option<([f32; 4], [f32; 4])>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"ownerWrites\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some((additional, padding)) = writes {
                s.push_str(",\"additional\":");
                exact_runner::json::edges(additional, s);
                s.push_str(",\"padding\":");
                exact_runner::json::edges(padding, s);
            }
            s.push('}');
        });
    }

    /// `{"op":"scrollportBars","bars":[…]}`, the live bars lying on their parents' scrollports (D12).
    pub(crate) fn scrollport_bars(&mut self, bars: &[ViewId]) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"scrollportBars\",\"bars\":[");
            for (i, &id) in bars.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                crate::style::push_int(s, i64::from(id));
            }
            s.push_str("]}");
        });
    }

    /// `{"op":"barEdgeEffects","bars":[[id,edge,scroller],…]}`, authored `edge-effect` bar
    /// registrations (D12), edge as 0 top, 1 right, 2 bottom, 3 left.
    pub(crate) fn bar_edge_effects(&mut self, bars: &[(ViewId, Edge, Option<ViewId>)]) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"barEdgeEffects\",\"bars\":[");
            for (i, &(id, edge, scroller)) in bars.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push('[');
                crate::style::push_int(s, i64::from(id));
                s.push(',');
                let idx = match edge {
                    Edge::Top => 0,
                    Edge::Right => 1,
                    Edge::Bottom => 2,
                    Edge::Left => 3,
                };
                crate::style::push_int(s, idx);
                s.push(',');
                match scroller {
                    Some(v) => crate::style::push_int(s, i64::from(v)),
                    None => s.push_str("null"),
                }
                s.push(']');
            }
            s.push_str("]}");
        });
    }

    /// `{"op":"edgeScrollers","id":…,"edges":[top,bottom]}`, the scroller an owner registers on its
    /// top and on its bottom, `null` for none (`Kernel::edge_scrollers`), or
    /// `{"op":"edgeScrollers","id":…}` once it is no owner's root.
    pub(crate) fn edge_scrollers(&mut self, id: ViewId, edges: Option<[Option<ViewId>; 2]>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"edgeScrollers\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some([top, bottom]) = edges {
                s.push_str(",\"edges\":[");
                match top {
                    Some(v) => crate::style::push_int(s, i64::from(v)),
                    None => s.push_str("null"),
                }
                s.push(',');
                match bottom {
                    Some(v) => crate::style::push_int(s, i64::from(v)),
                    None => s.push_str("null"),
                }
                s.push(']');
            }
            s.push('}');
        });
    }

    /// `{"op":"rootOffset","id":…,"offset":[…]}`, how far in from each edge of its block an owner's
    /// root lies by its own placement, top right bottom left (`Kernel::root_offsets`), or
    /// `{"op":"rootOffset","id":…}` once it is no owner's root.
    pub(crate) fn root_offset(&mut self, id: ViewId, offset: Option<[f32; 4]>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"rootOffset\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some(o) = offset {
                s.push_str(",\"offset\":");
                exact_runner::json::edges(o, s);
            }
            s.push('}');
        });
    }

    /// `{"op":"ownerCleared","id":…,"cleared":[…]}`, what the host clears from an owner's allocation
    /// edges for its content root, top right bottom left (`Kernel::owner_cleared`), or
    /// `{"op":"ownerCleared","id":…}` once it is no owner's root.
    pub(crate) fn owner_cleared(&mut self, id: ViewId, cleared: Option<[f32; 4]>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"ownerCleared\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some(c) = cleared {
                s.push_str(",\"cleared\":");
                exact_runner::json::edges(c, s);
            }
            s.push('}');
        });
    }

    /// `{"op":"reach","id":…,"reach":[…]}`, how far a box that does not scroll reaches past its
    /// border box, top right bottom left, or `{"op":"reach","id":…}` when it reaches nothing.
    pub(crate) fn reach(&mut self, id: ViewId, reach: Option<[f32; 4]>) {
        self.reach_op("reach", id, reach);
    }

    fn holder_reach(&mut self, id: ViewId, reach: Option<[f32; 4]>) {
        self.reach_op("holderReach", id, reach);
    }

    fn reach_op(&mut self, name: &str, id: ViewId, reach: Option<[f32; 4]>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"");
            s.push_str(name);
            s.push_str("\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some(r) = reach {
                s.push_str(",\"reach\":");
                exact_runner::json::edges(r, s);
            }
            s.push('}');
        });
    }
}
