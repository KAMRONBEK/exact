//! The root's lists that stand among other content (LLP 1190 C9.2). Each is kept as a list
//! nested in an occurrence is: a turn that reaches its rows alone renders those. The other
//! content renders as the root's sibling sites, and a list whose site stands keeps its rows
//! while its neighbours render. Short lists usually render by site within each row.
//! A list read directly from a resource can keep independent rows at any length.
use super::*;
use exact_core::keyed::tree::{reconcile_siblings, Siblings, Subscriptions};
use exact_core::SmallSort;
use exact_plan::RegionKind;

/// Keep even rows that share inputs from this length on. Below it, sites let a change
/// to a shared value render only part of each row (`Forest::short`).
pub(in crate::state) const LEAST: usize = 64;

/// The root's kept lists. Those of one node are in document order.
#[derive(Default)]
struct Root {
    lists: Vec<List>,
    /// The bytes that the root's sites charge, the lists among them.
    bytes: usize,
    /// The lists that are not kept, since their rows differ in shape: each row is a site.
    split: BTreeSet<u32>,
}

struct List {
    at: Nested,
    /// The rows and bytes that the root's sites count for the list.
    counted: (usize, usize),
}

/// A turn's change to the root.
struct Change {
    /// Each list that stands.
    lists: Vec<Standing>,
    /// The content's sites and the lists rendered with it, where the content rendered.
    around: Option<(Subscriptions<Value>, Vec<List>)>,
    live: Option<Instances<Value>>,
    bytes: usize,
    split: BTreeSet<u32>,
    refreshed: Refreshes,
    #[cfg(test)]
    rendered: usize,
}

struct Standing {
    list: usize,
    before: u32,
    counted: (usize, usize),
    patch: Option<Patch>,
}

pub(crate) const FNS: Fns = Fns {
    around: true,
    whole: |program, p, _, scope, previous, writes, live| {
        *sites(scope)?.0 = Siblings::default();
        let mut root = Root::default();
        let (nodes, now, lists) = render(program, p, scope, previous, writes, &mut root.split)?;
        *live = now;
        root.lists = lists;
        root.bytes = sites(scope)?.0.bytes();
        Ok((nodes, Box::new(root)))
    },
    placed: |kept, turn, parent| {
        for list in &mut root_mut(kept).lists {
            list.at.place(turn, parent);
        }
    },
    turn: |kept, program, p, turn, parent, scope, changed, previous, writes| {
        let root = kept.downcast_ref::<Root>().expect("the root's lists");
        let mut split = root.split.clone();
        let parts = sites(scope)?.0;
        parts.retain_writes(|at| !root.lists.iter().any(|list| list.at.owns(at)));
        let mut change = root.turn(
            program, p, turn, parent, scope, changed, previous, writes, &mut split,
        )?;
        if change.is_none() {
            // Every site renders again.
            let (parts, reads) = sites(scope)?;
            *parts = Siblings::default();
            reads.clear();
            change = root.turn(
                program, p, turn, parent, scope, changed, previous, writes, &mut split,
            )?;
        }
        Ok(Some(Box::new(change.ok_or(CoreFault::InvalidPlan)?)))
    },
    install: |kept, change, live, reads| {
        let root = root_mut(kept);
        let change = *change.downcast::<Change>().expect("a change to the root");
        let mut stands = vec![false; root.lists.len()];
        for standing in change.lists {
            stands[standing.list] = true;
            let list = &mut root.lists[standing.list];
            if let Some(patch) = standing.patch {
                list.at.rows.install(patch, live);
            }
            list.at.rows.before = standing.before;
            list.counted = standing.counted;
        }
        if let Some((sites, lists)) = change.around {
            *reads = sites;
            let mut stands = stands.into_iter();
            root.lists.retain(|_| stands.next() == Some(true));
            root.lists.extend(lists);
            root.lists.small_sort_by_key(|list| list.at.rows.region);
        }
        if let Some(now) = change.live {
            *live = now;
        }
        live.install_refreshed(change.refreshed);
        root.bytes = change.bytes;
        root.split = change.split;
    },
    staged: |change| change.downcast_ref::<Change>()?.live.as_ref(),
    reads_any: |kept, changed| {
        let root = kept.downcast_ref::<Root>().expect("the root's lists");
        root.lists
            .iter()
            .any(|list| list.at.rows.reads_any(changed.iter()))
    },
    #[cfg(test)]
    rendered: |change| change.downcast_ref::<Change>().map_or(0, |c| c.rendered),
    #[cfg(debug_assertions)]
    describe: |kept, out| {
        use core::fmt::Write;
        let root = kept.downcast_ref::<Root>().expect("the root's lists");
        let _ = writeln!(out, "root {} bytes split {:?}", root.bytes, root.split);
        for list in &root.lists {
            let _ = writeln!(out, "  list in {:?}", list.at.node);
            list.at.rows.describe(out, 2);
        }
    },
};

/// Whether the region repeats over the router, whose rows are pages. A turn renders the
/// parts of a page that a change reaches, so each page is a site and its lists are the root's.
pub(in crate::state) fn pages(p: &Plan, region: u32) -> bool {
    crate::code::route_loop(p, region).is_some()
}

/// Whether the region stands inside a row of another that does not repeat over the router.
pub(in crate::state) fn in_row(p: &Plan, region: u32) -> bool {
    let around = |r: &u32| Some(p.arm(p.regions[*r as usize].arm?).region.0);
    core::iter::successors(around(&region), around)
        .any(|r| p.regions[r as usize].kind == RegionKind::Each && !pages(p, r))
}

/// Whether the root has a list, wherever its content places it.
pub(in crate::state) fn has_lists(p: &Plan) -> bool {
    (0..p.regions.len() as u32)
        .any(|r| p.regions[r as usize].kind == RegionKind::Each && !pages(p, r) && !in_row(p, r))
}

/// Whether the root keeps any list now.
pub(in crate::state) fn keeps(kept: &dyn Any) -> bool {
    kept.downcast_ref::<Root>()
        .is_some_and(|root| !root.lists.is_empty())
}

fn root_mut(kept: &mut dyn Any) -> &mut Root {
    kept.downcast_mut().expect("the root's lists")
}

/// The root's sites and what the content among them reads.
fn sites(scope: &mut dyn Scope) -> Result<(&mut Siblings<Value>, &mut BTreeSet<usize>), Trap> {
    scope.siblings().ok_or(Trap::Malformed { pc: 0 })
}

/// The nodes and instances of the root's sites, and its lists among them.
type Content = (Vec<Node<Value>>, Instances<Value>, Vec<List>);

/// Render the root's sites that do not stand, keeping each list among them.
fn render(
    program: &Program<'_>,
    p: &Plan,
    scope: &mut dyn Scope,
    previous: &Instances<Value>,
    writes: &LocalWrites<Value>,
    split: &mut BTreeSet<u32>,
) -> Result<Content, Trap> {
    let forest = program.forest().ok_or(Trap::Malformed { pc: 0 })?;
    let mut nest = Nest {
        program,
        previous,
        writes,
        found: Vec::new(),
        split: Some(split),
    };
    let (mut nodes, live) = forest.render(p, scope, previous, writes, &mut Some(&mut nest))?;
    crate::lists::cells::pad(program.program, &mut nodes);
    let lists = nest.found.into_iter().map(|at| List {
        counted: at.rows.size(None),
        at,
    });
    Ok((nodes, live, lists.collect()))
}

impl Root {
    /// Render the content around the lists where a change or a write reaches it, and turn
    /// each list that stands in it. `Ok(None)` where a list has no turn of its own, or a
    /// whole render could refuse the turn at another place.
    #[allow(clippy::too_many_arguments)]
    fn turn(
        &self,
        program: &Program<'_>,
        p: &Plan,
        turn: &mut Turn<'_>,
        parent: SlotId,
        scope: &mut dyn Scope,
        changed: &BTreeSet<usize>,
        previous: &Instances<Value>,
        writes: &LocalWrites<Value>,
        split: &mut BTreeSet<u32>,
    ) -> Result<Option<Change>, Failure> {
        let parts = sites(scope)?.0;
        let mut around = !parts.stand();
        let reached = |list: &List| {
            list.at.rows.reads_any(changed.iter()) || writes.keys().any(|at| list.at.owns(at))
        };
        for list in &self.lists {
            list.count(parts, list.counted, list.at.rows.size(None));
            // An empty list keeps no shape that its first rows could have.
            if list.at.rows.width.is_none() && reached(list) {
                parts.renew(&list.at.rows.path);
                around = true;
            }
        }
        let mut change = Change {
            lists: Vec::with_capacity(self.lists.len()),
            around: None,
            live: None,
            bytes: self.bytes,
            split: BTreeSet::new(),
            refreshed: Default::default(),
            #[cfg(test)]
            rendered: 0,
        };
        let mut content = None;
        if around {
            let apart = !sites(scope)?.0.is_empty() && self.lists.iter().any(reached);
            match render(program, p, scope, previous, writes, split) {
                Ok(rendered) => content = Some((rendered, core::mem::take(sites(scope)?.1))),
                // A list that stands before the refused site could be refused first.
                Err(_) if apart => return Ok(None),
                Err(_) if restarts(scope) => return Ok(None),
                Err(trap) => return Err(trap.into()),
            }
        }
        // From the last list to the first: a list edits its rows where they stand, before an
        // earlier one of the same node grows.
        for (index, list) in self.lists.iter().enumerate().rev() {
            let rows = &list.at.rows;
            let moved = match around {
                true => sites(scope)?.0.moved(&list.at.node, &rows.path),
                false => Some(0),
            };
            let Some(moved) = moved else { continue };
            let mut patch = None;
            if reached(list) {
                let at = list.at.parent.ok_or(CoreFault::InvalidPlan)?;
                let own = list.at.writes(writes);
                let turned =
                    exact_core_regions::template::within(&list.at.frames, scope, |scope| {
                        rows.turn(program, p, turn, at, scope, changed, previous, &own)
                    });
                let turned = match turned {
                    // The content before the rows can meet the string limit first.
                    Err(Failure::Trap(_)) => return Ok(None),
                    turned => turned?,
                };
                let Some(mut turned) = turned else {
                    // Conditions around a list leave its rows no sites of their own.
                    if list
                        .at
                        .frames
                        .iter()
                        .all(|frame| frame.index.is_some() && pages(p, frame.region))
                    {
                        split.insert(rows.region);
                    }
                    return Ok(None);
                };
                let live = change.live.as_ref().unwrap_or(previous);
                rows.prepare_install(&mut turned, live, false);
                change.live = turned.take_instances().or(change.live);
                #[cfg(test)]
                {
                    change.rendered += turned.rendered;
                }
                patch = Some(turned);
            }
            let (old, new) = (rows.size(None), rows.size(patch.as_ref()));
            change.bytes = change.bytes - old.1 + new.1;
            if around {
                list.count(sites(scope)?.0, old, new);
            }
            for later in &mut change.lists {
                if self.lists[later.list].at.node == list.at.node {
                    let grown = new.0 as i32 - old.0 as i32;
                    later.before = later.before.wrapping_add_signed(grown);
                }
            }
            change.lists.push(Standing {
                list: index,
                before: rows.before.wrapping_add_signed(moved as i32),
                counted: if around { new } else { list.counted },
                patch,
            });
        }
        if let Some(((nodes, mut live, mut lists), reads)) = content {
            let parts = sites(scope)?.0;
            change.bytes = parts.bytes();
            turn.table_work().count(|c| {
                c.rows_rendered += nodes.len() as u64;
                c.bindings_run += rendered_fields(&nodes);
            });
            #[cfg(test)]
            {
                change.rendered += subtree_size(&nodes);
            }
            reconcile_siblings(
                Some(parts),
                turn,
                parent,
                nodes,
                change.live.as_ref().unwrap_or(previous),
                &mut live,
                Value::text,
                crate::held,
                program.publish,
                program.literals,
            )?;
            for list in &mut lists {
                let rows = &mut list.at.rows;
                rows.before += parts.standing_before(&list.at.node, &rows.path) as u32;
                list.at.place(turn, parent);
            }
            change.refreshed = refreshes(turn, Some(parts));
            let parts = Box::new(core::mem::take(parts));
            change.around = Some((Subscriptions::new(reads, Some(parts)), lists));
            change.live = Some(live);
        }
        if change.bytes > exact_plan::strings::MAX_STRING {
            return Ok(None);
        }
        change.split = split.clone();
        Ok(Some(change))
    }
}

impl List {
    /// Count the list's rows and bytes at its site as `new`, where it counts `old`.
    fn count(&self, parts: &mut Siblings<Value>, old: (usize, usize), new: (usize, usize)) {
        let more = |old: usize, new: usize| new as isize - old as isize;
        if old != new {
            let path = &self.at.rows.path;
            parts.count(&self.at.node, path, more(old.0, new.0), more(old.1, new.1));
        }
    }
}

impl Nested {
    /// Find the node that holds a list of the root's at `root`, and the list's row slots.
    fn place(&mut self, turn: &Turn<'_>, root: SlotId) {
        self.parent = if self.node.is_empty() {
            Some(root)
        } else {
            let slots: Vec<SlotId> =
                (turn.collection(root)).map_or_else(Vec::new, |c| c.iter().collect());
            find(turn, root, &slots, &self.node)
        };
        if let Some(at) = self.parent {
            self.rows.placed(turn, at);
        }
    }
}

impl Rows {
    /// The rows that stand after `patch`, which agree on a width, and the bytes they charge.
    fn size(&self, patch: Option<&Patch>) -> (usize, usize) {
        let len = patch.and_then(|p| match (&p.runs, &p.order) {
            (Some(runs), _) => Some(runs.len),
            (_, order) => Some(order.as_ref()?.len()),
        });
        let rows = self.width.unwrap_or(0) * len.unwrap_or(self.kept.len());
        (rows, patch.map_or(self.bytes, |p| p.bytes))
    }
}
