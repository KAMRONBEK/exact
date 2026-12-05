//! LLP 1123 D3, D13, D14: under the owner layout, each scroller's terms for the presenter's writer
//! (`ScrollInsetsIOS`), which also carry its reach, each other box's reach (`Presenter.setReach`),
//! where each owner's root lies by its own placement (`OwnerBlocks.rootOffsets`) and the scroller
//! each owner registers on its top and bottom (`OwnerBlocks.edgeScrollers`, the insets model's rule
//! 4), sent as they change.

use super::Host;
use crate::batch::Batch;
use exact_kernel::id::IdMap;
use exact_kernel::{ScrollTerms, ViewId};
use exact_runner::DataSource;

/// What the presenter last heard of each scroller's terms, each other box's reach, each owner's
/// root's own placement, content-root clearance and registered scrollers, and each candidate
/// holder's reach.
#[derive(Default)]
pub(super) struct ReachSent {
    terms: IdMap<ViewId, ScrollTerms>,
    reach: IdMap<ViewId, [f32; 4]>,
    holder_reach: IdMap<ViewId, [f32; 4]>,
    offsets: IdMap<ViewId, [f32; 4]>,
    cleared: IdMap<ViewId, [f32; 4]>,
    edges: IdMap<ViewId, [Option<ViewId>; 2]>,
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
    /// Under the owner layout alone, which alone gives a box a band to reach.
    pub(super) fn emit_reach(&mut self, batch: &mut Batch) {
        let kernel = self.runner.kernel();
        if self.layout_withheld || !kernel.owner_layout() {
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
    }
}

impl Batch {
    /// `{"op":"scrollTerms","id":…,"scrollTerms":{…}}`, a scroller's terms as the agent's `node`
    /// reply carries them (`exact_runner::json::scroll_terms`), or `{"op":"scrollTerms","id":…}`
    /// when it has none.
    pub(crate) fn scroll_terms(&mut self, id: ViewId, terms: Option<&ScrollTerms>) {
        self.ops.write_with(|s| {
            s.push_str("{\"op\":\"scrollTerms\",\"id\":");
            crate::style::push_int(s, i64::from(id));
            if let Some(t) = terms {
                s.push_str(",\"scrollTerms\":");
                exact_runner::json::scroll_terms(t, s);
            }
            s.push('}');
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
