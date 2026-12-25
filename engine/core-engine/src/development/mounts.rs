//! The mounted nodes of the current scene, and what keeps a declared node out of it.

use super::*;
use contract::resolved_use::{EnclosingArm, ResolvedNode, UseViews};
use contract::DevelopmentLocation;
use exact_plan::{Opcode, RegionKind};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Every node of the current scene, in tree order; none without the source map.
    pub fn scene(&self) -> Vec<Mounted> {
        self.mounts::<false, _>(|_| true, |mount, _, _| mount)
    }

    /// The current scene's mounts in tree order with their mounted ancestry.
    pub fn selection_scene(&self) -> Vec<SelectionMount> {
        self.mounts::<true, _>(|_| true, |mount, parent, outer| (mount, parent, outer))
    }

    /// Every node of the current scene that one of the plan sites `sites` made, in tree
    /// order, each with the keys of the rows it is in; none without the source map.
    pub fn mounted(&self, sites: &[u64]) -> Vec<Mounted> {
        self.mounts::<false, _>(|site| sites.contains(&site), |mount, _, _| mount)
    }

    /// The declarations and mounted nodes made by a public source position.
    pub fn mounted_at(
        &self,
        file: &str,
        line: u32,
        col: u32,
    ) -> Option<(DevelopmentLocation, Vec<u64>, Vec<Mounted>)> {
        let (table, _) = self.development_locations()?;
        let declared = table.nodes_at(file, line, col);
        let location = declared.first()?.1.clone();
        let sites: Vec<_> = declared.into_iter().map(|(site, _)| site).collect();
        let nodes = self.mounted(&sites);
        Some((location, sites, nodes))
    }

    /// The plain mount identities for a plan without shared uses.
    pub fn plain_mounts(&self) -> Option<Vec<(u64, Vec<String>)>> {
        if !self.plan().component_uses.is_empty() {
            return None;
        }
        Some(self.mounts::<false, _>(
            |_| true,
            |mount, _, _| (mount.site, mount.keys.unwrap_or_default()),
        ))
    }

    fn mounts<const ANCESTRY: bool, T>(
        &self,
        keep: impl Fn(u64) -> bool,
        read: impl Fn(Mounted, Option<Node>, Vec<u32>) -> T,
    ) -> Vec<T> {
        let Some(dev) = self.inspect.dev.as_ref() else {
            return Vec::new();
        };
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let core = session.core();
        let reader = session.reader();
        let mut stack: Vec<(exact_core::SlotId, Option<Node>)> = self
            .view
            .sites
            .roots
            .iter()
            .rev()
            .copied()
            .map(|id| (id, None))
            .collect();
        let mut out = Vec::new();
        while let Some((id, parent)) = stack.pop() {
            let Some(row) = reader.get(id) else {
                continue;
            };
            #[cfg(debug_assertions)]
            dev.visits.set(dev.visits.get() + 2);
            let mut next_parent = parent;
            if let Some((_, site)) = self.view.sites.site(core, id) {
                if site.declaration != exact_core_plan::lists::VIEW {
                    let node = self.view.numbers.held(id).or_else(|| reader.number(id));
                    let site_id = u64::from(site.declaration);
                    if keep(site_id) {
                        let keys = crate::style_snapshot::row_keys_for(core, id);
                        let mut outer = session.component_use_chain(id);
                        let use_id = outer.pop();
                        let test_id = row.properties.owned(StringProperty::TestId).ok().flatten();
                        out.push(read(
                            Mounted {
                                use_id,
                                site: site_id,
                                keys: Some(keys),
                                node,
                                test_id,
                            },
                            if ANCESTRY { parent } else { None },
                            outer,
                        ));
                    }
                    if ANCESTRY {
                        next_parent = node.or(parent);
                    }
                }
            }
            let order = reader.child_order(id);
            for i in (0..order.len()).rev() {
                if let Some(child) = order.get(i) {
                    stack.push((child, next_parent));
                }
            }
        }
        let _ = dev;
        out
    }

    /// For each plan node whose test id is the literal `test_id`, the outermost region on
    /// its path whose arm is inactive; none when the plan declares no such node.
    pub fn excluded(&self, test_id: &str) -> Option<Vec<Exclusion>> {
        let dev = self.inspect.dev.as_ref()?;
        let plan = self.plan();
        let views = UseViews::new(plan);
        let declared: Vec<_> = views
            .nodes()
            .filter(|n| n.test_id().as_deref() == Some(test_id))
            .collect();
        if declared.is_empty() {
            return None;
        }
        let live = self
            .style_snapshot()
            .ok()
            .map_or_else(BTreeSet::new, |snap| snap.active_regions().clone());
        let mut out = Vec::new();
        for node in declared {
            let mut frame_reads = Vec::new();
            for (depth, scope) in node.arms().iter().enumerate() {
                let arm = scope.id;
                let region = plan.arm(arm).region;
                let r = plan.region(region);
                let index = r.arms.iter().position(|a| a == arm).unwrap_or(0);
                let reads =
                    subject_reads(plan, &node, r.subject, &node.arms()[..depth], &frame_reads);
                if live.contains(&(region, index, scope.use_id)) {
                    frame_reads.push(match r.kind {
                        RegionKind::Each | RegionKind::Match => reads,
                        RegionKind::When => Vec::new(),
                    });
                    continue;
                }
                let (kind, now) = match (r.kind, index) {
                    (RegionKind::When, 0) => ("condition", "false"),
                    (RegionKind::When, _) => ("condition", "true"),
                    (RegionKind::Each, _) => ("list", "empty"),
                    (RegionKind::Match, 0) => ("match", "none"),
                    (RegionKind::Match, _) => ("match", "some"),
                };
                let caller = node.use_id.and_then(|id| {
                    let (path, [start, end]) = if let Some(uses) = &dev.locations.uses {
                        uses.get(id)?
                    } else {
                        let site = dev.locations.table.component_use(id)?;
                        (Path::new(&site.path), site.range)
                    };
                    Some((path.to_str()?.to_owned(), start..end))
                });
                out.push(Exclusion {
                    site: u64::from(node.node.0),
                    use_id: node.use_id.map(|id| id.0),
                    caller,
                    region: u64::from(region.0),
                    kind,
                    now,
                    reads,
                });
                break;
            }
        }
        Some(out)
    }
}

/// State paths read by a subject, including the sources of its lexical bindings.
fn subject_reads(
    plan: &Plan,
    node: &ResolvedNode<'_, '_>,
    code: exact_plan::Code,
    scopes: &[EnclosingArm],
    frames: &[Vec<String>],
) -> Vec<String> {
    let caller_depth = scopes
        .iter()
        .take_while(|scope| scope.use_id.is_none())
        .count();
    let (mut out, mut seen, mut todo) =
        (BTreeSet::new(), BTreeSet::new(), vec![(code, frames.len())]);
    while let Some((code, depth)) = todo.pop() {
        let Ok(code) =
            exact_plan::bytecode::instructions(&plan.code_at(code)).collect::<Result<Vec<_>, _>>()
        else {
            continue;
        };
        for i in code {
            let at = i.args[0] as usize;
            match i.op {
                Opcode::LoadSlot => {
                    out.extend(plan.slots.get(at).map(|s| plan.str(s.name).to_string()))
                }
                op if exact_core_eval::reads_resource(op) => {
                    out.extend(plan.resources.get(at).map(|r| plan.str(r.name).to_string()))
                }
                Opcode::PendingMutation | Opcode::FailedMutation | Opcode::FailureMutation => {
                    out.extend(plan.mutations.get(at).map(|m| plan.str(m.name).to_string()))
                }
                Opcode::LoadDerive if seen.insert(at) => {
                    if let Some((_, code)) = node.argument(at as u32) {
                        todo.push((code, caller_depth));
                    } else if let Some(derive) = plan.derives.get(at) {
                        let owner = scopes
                            .iter()
                            .position(|scope| Some(scope.id) == derive.owner);
                        todo.push((derive.body, owner.map_or(0, |index| index + 1)));
                    }
                }
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    if let Some(frame) = depth.checked_sub(at + 1).and_then(|i| frames.get(i)) {
                        out.extend(frame.iter().cloned());
                    }
                }
                _ => {}
            }
        }
    }
    out.into_iter().collect()
}
