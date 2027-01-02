//! Ordinary and panel renders share the same forest walk. Only the panel
//! link supplies a gate that can defer children until selection (LLP 1190 C4).
use super::{
    address, address_tag, push_decimal, reads_later, single_node, sole, Enclosing, Forest, Hook,
    Link, Occurrence, Rendered, ScopePath, Sole, SoleSite,
};
use crate::{Item, Run};
use alloc::borrow::Cow;
use alloc::{rc::Rc, string::String, vec::Vec};
use exact_core::keyed::instances::{Context, Instances, LocalWrites};
use exact_core::keyed::schedule::{Group, Site, MAX_KEYED_DEPTH};
use exact_core::keyed::tree::{
    Leaves, Node, Refreshed, COMPONENT_CALLS, REFRESHES, TAB_STACK_READS,
};
use exact_core_eval::{ReadSite, Scope, Trap};
use exact_plan::{ArmsId, NodesId, Opcode, Plan, RegionKind, Value};

#[path = "gated_lists.rs"]
mod lists;

/// How a node stands at a gate.
#[derive(Clone, Copy, PartialEq)]
pub enum Stand {
    /// No node of the gate's.
    Free,
    /// The gate's node, its children rendered.
    Open,
    /// The gate's node, its children held back.
    Held,
}

/// Whether a node's children render where it stands.
pub trait Gate {
    /// Ordinary rows can reuse a stored expression across adjacent fields.
    /// Panel renders account for each field separately.
    fn reuse_fields(&self) -> bool {
        false
    }

    /// A panel gate can collect the nested sites separately from the row's own sites.
    fn nested<T>(
        &mut self,
        keep: &mut dyn Sole,
        site: SoleSite,
        render: impl FnOnce(&mut dyn Sole, SoleSite) -> Result<T, Trap>,
    ) -> Result<T, Trap>
    where
        Self: Sized,
    {
        render(keep, site)
    }

    /// Whether a region's rows can be kept beside other children of their node. A panel
    /// gate reads a kept region in place of all its node's children.
    fn beside(&self) -> bool {
        false
    }

    /// Whether the rows of `site` may stand as their last render left them. A panel gate
    /// renders again each site that its selection reads.
    fn may_stand(&self, _: Site) -> bool {
        true
    }

    /// How the node declared `id` stands at `path`.
    fn holds(
        &mut self,
        id: u32,
        path: &str,
        previous: &Instances<Value>,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
    ) -> Stand;
}

pub(super) struct Ungated;
impl Gate for Ungated {
    fn reuse_fields(&self) -> bool {
        true
    }

    fn beside(&self) -> bool {
        true
    }

    fn holds(
        &mut self,
        _: u32,
        _: &str,
        _: &Instances<Value>,
        _: &LocalWrites<Value>,
        _: &mut Instances<Value>,
    ) -> Stand {
        Stand::Free
    }
}

/// The prefix includes the position of the site and its length-delimited key.
struct Arm {
    region: u32,
    branch: usize,
    prefix: String,
    subject_pc: usize,
}

struct Walk<'a, G> {
    forest: &'a Forest,
    p: &'a Plan,
    previous: &'a Instances<Value>,
    writes: &'a LocalWrites<Value>,
    live: &'a mut Instances<Value>,
    gate: &'a mut G,
    inside_panel: bool,
    depth: u16,
    first_branch: Option<usize>,
    row_region: Option<u32>,
    /// The key length of the node whose children the walk appends, while a keyed region
    /// among them, or in the conditions among them, can be kept. A node keeps one region,
    /// so the children before its rows change only when the node renders again, unless the
    /// hook keeps each ([`Sole::keeps_each`]). The root holds a region where the hook keeps
    /// the root's lists.
    holder: Option<usize>,
    /// Whether the hook keeps windows ([`Sole::windows`]).
    windows: bool,
    /// The windowed loop that alone fills the only slot of the node being rendered. The node
    /// keeps it as it keeps a loop of its own.
    filling: Option<u32>,
    /// How many rows a list of the root has at least when the hook keeps it. The root keeps
    /// each such list ([`Sole::roots`]).
    least: Option<usize>,
    /// The list that fills the part being rendered, while only conditions enclose it.
    list: Option<List>,
    /// The loops over the tabs whose row kept its children under another stack.
    edited: Vec<u32>,
    /// Render every site: a call that depends on such a stack encloses them.
    every: bool,
}

#[derive(Default)]
struct List {
    /// The list as the part's last render left it.
    prior: Option<Rc<Leaves<Value>>>,
    next: Option<(Leaves<Value>, Option<Refreshed<Value>>)>,
}

/// A whole render, as [`Forest::render`], through `gate`.
pub fn render<G: Gate>(
    forest: &Forest,
    p: &Plan,
    scope: &mut dyn Scope,
    previous: &Instances<Value>,
    writes: &LocalWrites<Value>,
    gate: &mut G,
    hook: &mut Hook<'_>,
) -> Result<(Vec<Node<Value>>, Instances<Value>), Trap> {
    let least = hook.as_deref().and_then(Sole::roots);
    let windows = hook.as_deref().is_some_and(Sole::windows);
    let (mut live, mut rows, mut run) = (Instances::default(), Vec::new(), Run::new(hook));
    let mut walk = Walk {
        forest,
        p,
        previous,
        writes,
        live: &mut live,
        gate,
        inside_panel: false,
        depth: 0,
        first_branch: None,
        row_region: None,
        holder: least.map(|_| 0),
        windows,
        filling: None,
        least,
        list: None,
        edited: Vec::new(),
        every: false,
    };
    walk.append(
        (forest.tree.root, Cow::Borrowed("")),
        scope,
        &Context::default(),
        &mut rows,
        &mut run,
        ScopePath::default(),
    )?;
    Ok((rows, live))
}

/// One occurrence of the keyed region `region`, as [`Forest::occurrence`] renders it,
/// through `gate`. A nested row renders with the panel or component it belongs to.
pub fn occurrence<G: Gate>(
    forest: &Forest,
    row: &Occurrence<'_>,
    scope: &mut dyn Scope,
    live: &mut Instances<Value>,
    gate: &mut G,
    hook: &mut Hook<'_>,
) -> Result<Rendered, Trap> {
    let (region, path, context) = row.at;
    let p = row.plan;
    let keyed = row.keyed;
    let row_region = hook
        .as_deref_mut()
        .and_then(|h| h.row_style(region))
        .map(|_| region);
    let windows = hook.as_deref().is_some_and(Sole::windows);
    let mut walk = Walk {
        forest,
        p,
        previous: row.previous,
        writes: row.writes,
        live,
        gate,
        inside_panel: false,
        depth: row.depth,
        first_branch: None,
        row_region,
        holder: None,
        windows,
        filling: None,
        least: None,
        list: None,
        edited: Vec::new(),
        every: false,
    };
    let earlier = scope.reads().map(core::mem::take);
    let mut frame = Item {
        context: context.clone(),
        ..Item::row(scope, Some(region), &keyed.item, row.index)
    };
    let (mut rows, mut run) = (Vec::new(), Run::new(hook));
    let result = (|| {
        run.budget.0 = row.charged;
        run.charge(p, keyed.bytes, 0)?;
        let subject_pc = forest.region_exec(p, region)?.subject.return_pc();
        let at = Arm {
            region,
            branch: 0,
            prefix: address(path, &keyed.identity),
            subject_pc,
        };
        walk.arm(
            at,
            &mut frame,
            context,
            &mut rows,
            &mut run,
            ScopePath::default(),
        )
    })();
    let reads = crate::finish_reads(scope, earlier);
    result.map_err(|e| e.at(ReadSite::Region(region)))?;
    Ok(Rendered {
        first_else: walk.first_branch == Some(1),
        nodes: rows,
        reads,
        bytes: run.budget.0 - row.charged,
    })
}

pub(super) fn binding_value(
    result: Result<Value, Trap>,
    text: bool,
    pc: usize,
) -> Result<Option<Value>, Trap> {
    match result {
        Ok(v) if !text => Ok(Some(exact_core_eval::one_nan(v))),
        Ok(v) if v.is_str() => Ok(Some(v)),
        Err(e) if text && e.refused() => Ok(None),
        result => Err(result.err().unwrap_or(Trap::TypeMismatch {
            pc,
            op: Opcode::Return,
        })),
    }
}

impl<G: Gate> Walk<'_, G> {
    // Admission visits a shared arm once. Its depth at another call or
    // slot outlet depends on the branches selected for this render.
    fn descend(
        &mut self,
        clear_row: bool,
        f: impl FnOnce(&mut Self) -> Result<(), Trap>,
    ) -> Result<(), Trap> {
        if self.depth >= MAX_KEYED_DEPTH {
            return Err(super::store::DEPTH_TRAP);
        }
        self.depth += 1;
        let saved = self.row_region;
        if clear_row {
            self.row_region = None;
        }
        let out = f(self);
        self.row_region = saved;
        self.depth -= 1;
        out
    }

    /// Whether no changed stack of a tab reaches `site`, or the content of an arm.
    fn unedited(&self, site: Result<Site, u32>) -> bool {
        if !TAB_STACK_READS {
            return true;
        }
        let reads = |&tabs: &u32| self.forest.reads_tab(self.p, tabs, site);
        !self.every && !self.edited.iter().any(reads)
    }

    /// One branch of a region at `path`, keyed `key`, in its frame: the arm's state and
    /// its nodes, appended to `rows`.
    fn arm(
        &mut self,
        at: Arm,
        frame: &mut Item<'_>,
        context: &Context<Value>,
        rows: &mut Vec<Node<Value>>,
        run: &mut Run<'_, '_>,
        slots: ScopePath<'_>,
    ) -> Result<(), Trap> {
        let (forest, p) = (self.forest, self.p);
        frame.track_owned = run.hook.as_deref().is_some_and(Sole::tracks_owned);
        let Some(arm) = p.regions[at.region as usize].arms.iter().nth(at.branch) else {
            return Ok(());
        };
        forest.check_arm(p, arm.0)?;
        let prefix = at.prefix;
        run.charge(p, prefix.len(), at.subject_pc)?;
        // Checks replay in the row frame. Even a stateless branch shifts item depth.
        let nested = self.row_region != Some(at.region) || !forest.arm_slots(arm.0).is_empty();
        self.descend(nested, |this| {
            frame.context = if forest.scoped(arm.0 as usize) {
                this.live.enter_in(
                    this.previous,
                    this.writes,
                    context,
                    &prefix,
                    frame.value.cloned(),
                    frame.index,
                    Some(at.region),
                    || forest.initialize_arm(arm.0, p, frame),
                )?
            } else {
                context.clone()
            };
            let context = frame.context.clone();
            // The enclosing frames are recorded only for a render that keeps nested regions.
            let link = run.hook.is_some().then(|| Link {
                frame: Enclosing {
                    region: at.region,
                    value: frame.value.cloned(),
                    index: frame.index,
                    context: context.clone(),
                    lazy: None,
                },
                up: slots.chain,
            });
            let next_slots = ScopePath {
                chain: link.as_ref(),
                ..slots
            };
            this.append(
                (Group::Arm(arm.0), Cow::Owned(prefix)),
                frame,
                &context,
                rows,
                run,
                next_slots,
            )
        })
    }

    fn node(
        &self,
        declaration: u32,
        path: String,
        scope: &mut dyn Scope,
        run: &mut Run<'_, '_>,
    ) -> Result<Node<Value>, Trap> {
        let (forest, p) = (self.forest, self.p);
        let reuse = self.gate.reuse_fields();
        let mut last_expr: Option<(exact_plan::Code, Value)> = None;
        forest.evaluate_node(p, declaration, path, |entry, steps| {
            let (field, bid) = (entry.field, entry.binding);
            let expr = p.binding(bid).expr;
            let text = field.unsets_on_refusal();
            if !text && reuse {
                if let Some((_, value)) = last_expr.as_ref().filter(|(e, _)| *e == expr) {
                    if let Some(keep) = run.hook.as_deref_mut() {
                        keep.charge_outer(p, value.text_len())
                            .map_err(|e| e.at(ReadSite::Binding(bid)))?;
                    }
                    return Ok(Some(value.clone()));
                }
            }
            let (value, pc) = match steps {
                Some(steps) => (
                    run.evaluate(steps, p, scope, self.row_region),
                    steps.return_pc(),
                ),
                None => (super::eval_literal(p, expr), expr.len as usize - 1),
            };
            #[cfg(all(
                not(exact_core_no_std),
                any(not(exact_core_product), exact_core_dynamic)
            ))]
            if let Err(e) = &value {
                if e.refused() {
                    e.report_unset_href(p, field, declaration);
                }
            }
            let Some(value) =
                binding_value(value, text, pc).map_err(|e| e.at(ReadSite::Binding(bid)))?
            else {
                return Ok(None);
            };
            run.charge(p, value.text_len(), pc)
                .map_err(|e| e.at(ReadSite::Binding(bid)))?;
            if !text && reuse {
                last_expr = Some((expr, value.clone()));
            }
            Ok(Some(value))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_node(
        &mut self,
        id: u32,
        path: String,
        scope: &mut dyn Scope,
        context: &Context<Value>,
        rows: &mut Vec<Node<Value>>,
        run: &mut Run<'_, '_>,
        slots: ScopePath<'_>,
    ) -> Result<(), Trap> {
        let p = self.p;
        if reads_later(p, &p.node(NodesId(id))) {
            self.live.bind(&path, id, context);
        }
        run.charge(p, path.len(), 0)?;
        let mut node = self.node(id, path, scope, run)?;
        let stand = self
            .gate
            .holds(id, &node.row.key, self.previous, self.writes, self.live);
        let group = Group::Node(id);
        self.descend(stand != Stand::Free, |this| {
            if stand == Stand::Held {
                return Ok(());
            }
            let holder = this.holder.replace(node.row.key.len());
            let inside = this.inside_panel;
            this.inside_panel |= stand == Stand::Open;
            let result = this.append(
                (group, Cow::Borrowed(&node.row.key)),
                scope,
                context,
                &mut node.children,
                run,
                slots,
            );
            this.inside_panel = inside;
            this.holder = holder;
            result
        })?;
        rows.push(node);
        Ok(())
    }

    /// Render the keyed region at `path` through the hook that keeps its rows, or return the
    /// path where they render with their node, and the subject where it is known.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &mut self,
        (region, path, sole): (u32, String, bool),
        scope: &mut dyn Scope,
        context: &Context<Value>,
        rows: &mut Vec<Node<Value>>,
        run: &mut Run<'_, '_>,
        slots: ScopePath<'_>,
    ) -> Result<Option<(String, Option<Value>)>, Trap> {
        let (forest, p) = (self.forest, self.p);
        let needs_parent = slots.call.is_some() || self.inside_panel;
        let (holder, least) = (self.holder, self.least);
        let each = run.hook.as_deref().is_some_and(Sole::keeps_each);
        self.holder = holder.filter(|_| each || least.is_some());
        let refreshes = least.is_some() && self.refreshes(region, run);
        let keep = run.hook.as_deref_mut().filter(|keep| {
            holder.is_some()
                && !refreshes
                && keep.keeps(p, region, needs_parent)
                && (sole || (each || self.gate.beside()) && keep.beside(region))
        });
        let asked = least.filter(|_| keep.is_some());
        let subject = asked.and_then(|least| forest.short(region, least, p, scope));
        let kept = keep.zip(holder).filter(|_| subject.is_none());
        let Some((keep, holder)) = kept else {
            return Ok(Some((path, subject)));
        };
        // The site no longer has a part for each of its rows.
        if let Some((parts, _)) = least.and_then(|_| scope.siblings()) {
            parts.clear();
        }
        let node = String::from(&path[..holder]);
        let place = (node, path, rows.len() as u32, run.budget.0);
        let site = slots.site(region, place, context, self.depth);
        let mut render =
            |keep: &mut dyn Sole, site| keep.render(forest, site, p, scope, self.writes, self.live);
        let (mut kept, bytes) = match sole {
            true => self.gate.nested(keep, site, &mut render),
            false => render(keep, site),
        }?;
        run.budget
            .charge_pc(bytes, 0)
            .map_err(|e| e.at(ReadSite::Region(region)))?;
        if sole && (!super::LIST_MARKS || rows.is_empty()) {
            *rows = kept;
        } else {
            rows.append(&mut kept);
        }
        Ok(None)
    }

    fn append(
        &mut self,
        (at, mut prefix): (Group, Cow<'_, str>),
        scope: &mut dyn Scope,
        context: &Context<Value>,
        rows: &mut Vec<Node<Value>>,
        run: &mut Run<'_, '_>,
        slots: ScopePath<'_>,
    ) -> Result<(), Trap> {
        let (forest, p) = (self.forest, self.p);
        let children = forest.tree.children(at);
        let window_children = self.windows
            && match children {
                [only] => COMPONENT_CALLS && matches!(only.unpack(), Site::Slot(_)),
                _ => super::LIST_MARKS && children.len() > 1,
            }
            && matches!(at, Group::Node(id) if {
                let node = p.node(NodesId(id));
                node.node_type == exact_schema::NodeType::List as u8
                    && node.bindings.iter().any(|id| {
                        let b = p.binding(id);
                        b.kind == exact_plan::BindingKind::Prop
                            && b.id == exact_schema::PropId::Virtualized as u16
                            && super::store::literal(&p.code_at(b.expr)) == Some((Opcode::Bool, 1))
                    })
            });
        let marked = super::LIST_MARKS && window_children && children.len() > 1;
        if marked {
            self.holder = Some(prefix.len());
        }
        // An empty arm must still retire the children it had before.
        // The window owns the rows. Reusing the slot alone would skip its
        // window hook and reconcile an empty slot against the mounted rows.
        // A fixed footer also needs the window to count the rows before it.
        let parts = (!window_children && (!children.is_empty() || matches!(at, Group::Arm(_))))
            .then(|| scope.siblings())
            .flatten();
        let split = parts.is_some();
        // A static child list belongs to its node. An arm appends to the
        // surrounding list, and a split render may reuse children.
        if !split
            && matches!(at, Group::Node(_))
            && (1..4).contains(&children.len())
            && children
                .iter()
                .all(|site| matches!(site.unpack(), Site::Node(_)))
        {
            rows.reserve_exact(children.len());
        }
        if let (Group::Arm(_), Some((parts, _))) = (at, parts) {
            parts.enter_arm(&prefix);
        }
        let enclosing = match at {
            Group::Node(_) if REFRESHES => self.list.take(),
            _ => None,
        };
        for (position, &packed) in children.iter().enumerate() {
            // Only the final sibling can extend the arm address in place.
            let mut path = match &mut prefix {
                Cow::Owned(s) if position + 1 == children.len() => core::mem::take(s),
                s => {
                    let mut path = String::with_capacity(s.len() + 4);
                    path.push_str(s);
                    path
                }
            };
            path.push('/');
            push_decimal(&mut path, position);
            let site = packed.unpack();
            let list = match site {
                Site::Branch(i) if p.regions[i as usize].kind == RegionKind::Each => Some(i),
                _ => None,
            };
            let condition = list.is_none() && matches!(site, Site::Branch(_));
            // One of the root's lists is a site among its siblings: it can stand as they do.
            let among = split && list.is_some() && self.least.is_some();
            let gate = self.gate.may_stand(site);
            let unedited = self.unedited(Ok(site));
            let stands = gate && unedited;
            let mut subject = None;
            if among {
                let Some(parts) = run.begin(scope, position, &path, rows.len(), false, stands)
                else {
                    continue;
                };
                self.enter(parts, position);
            }
            if let Some(region) = list {
                let sole = (children.len() == 1
                    || marked && run.hook.as_deref().is_some_and(|h| h.keeps_window(region)))
                    && (matches!(at, Group::Node(_)) || self.filling.take() == Some(region));
                match self.keep((region, path, sole), scope, context, rows, run, slots)? {
                    Some(unkept) => (path, subject) = unkept,
                    None => {
                        if among {
                            self.list = None;
                            run.finish(scope, position, rows.len(), false);
                        }
                        continue;
                    }
                }
            }
            if split && !among {
                let Some(parts) = run.begin(scope, position, &path, rows.len(), false, stands)
                else {
                    continue;
                };
                self.enter(parts, position);
            }
            // Only a condition's contents stand among the node's own children.
            let holder = self.holder;
            let alone = self.windows
                && (children.len() == 1 || marked)
                && matches!((at, site), (Group::Node(_), Site::Slot(_)));
            if !condition && !alone {
                self.holder = None;
            }
            // The body of a call reads the stack through its arguments.
            let every = self.every;
            self.every |= !unedited && matches!(site, Site::Use(_) | Site::Slot(_));
            match site {
                Site::Node(id) => self.emit_node(id, path, scope, context, rows, run, slots)?,
                Site::Branch(i) => forest
                    .region_exec(p, i)
                    .and_then(|region| {
                        let start = (run.budget.0, rows.len());
                        let mut list = subject.take();
                        let mut leaves = None;
                        if self.leaves(i, run) {
                            let items = match list.take() {
                                Some(items) => items,
                                None => region.subject(p, scope, &mut run.scratch)?,
                            };
                            if self.refresh(i, &region, &path, &items, scope, context, run)? {
                                return Ok(());
                            }
                            run.budget.0 = start.0;
                            leaves = Some(items.clone());
                            list = Some(items);
                        }
                        let subject_pc = region.subject.return_pc();
                        let split_rows = split && region.key.is_some();
                        let mut selected = None;
                        let mut guard = split_rows.then(|| forest.empty_guard(i, p)).flatten();
                        let spec = &p.regions[i as usize];
                        let is_when = spec.kind == RegionKind::When;
                        let forward =
                            split && (condition || forest.forwards(ArmsId(spec.arms.start)));
                        let watch_row = is_when.then_some(self.row_region).flatten();
                        let rows_stand =
                            gate && (unedited || split_rows && self.unedited(Err(spec.arms.start)));
                        region.visit(
                            p,
                            scope,
                            (i, &path, watch_row, list),
                            run,
                            |branch, prefix, frame, run| {
                                let row = frame.index.filter(|_| split_rows);
                                // A nested row's empty arm says nothing about the enclosing row.
                                let enclosing = self.first_branch;
                                let mut edited = false;
                                if let Some(index) = row {
                                    if index == 0
                                        && frame
                                            .outer
                                            .siblings()
                                            .is_some_and(|(parts, reads)| parts.can_select(reads))
                                    {
                                        selected = forest.selected_keys(p, i, frame.outer);
                                    }
                                    let unchanged = selected.as_ref().is_some_and(|keys| {
                                        let mut ids = super::occurrences(&prefix[path.len()..]);
                                        ids.next().is_some_and(|id| {
                                            !id.starts_with('d')
                                                && !keys.iter().any(|key| key == id)
                                        })
                                    }) || guard
                                        .as_mut()
                                        .is_some_and(|g| g.still_empty(p, frame, index));
                                    let Some(parts) = run.begin(
                                        frame.outer,
                                        index,
                                        &prefix,
                                        rows.len(),
                                        unchanged,
                                        rows_stand,
                                    ) else {
                                        return Ok(());
                                    };
                                    edited = TAB_STACK_READS && parts.edited(index);
                                    self.first_branch = None;
                                } else {
                                    self.first_branch.get_or_insert(branch);
                                }
                                if forward && spec.kind == RegionKind::Match {
                                    let (parts, _) = frame.outer.siblings().unwrap();
                                    parts.bind_match(
                                        position,
                                        frame.value,
                                        exact_core_eval::equivalent,
                                    );
                                }
                                frame.forward_siblings = forward;
                                let at = Arm {
                                    region: i,
                                    branch,
                                    prefix,
                                    subject_pc,
                                };
                                if edited {
                                    self.edited.push(i);
                                }
                                self.arm(at, frame, context, rows, run, slots)?;
                                if edited {
                                    self.edited.pop();
                                }
                                if let Some(index) = row {
                                    run.finish(
                                        frame.outer,
                                        index,
                                        rows.len(),
                                        self.first_branch == Some(1),
                                    );
                                    self.first_branch = enclosing;
                                }
                                Ok(())
                            },
                        )?;
                        if let Some(items) = leaves {
                            let spent = run.budget.0 - start.0;
                            self.hold(i, &path, items, spent, &rows[start.1..]);
                        }
                        Ok(())
                    })
                    .map_err(|e| e.at(ReadSite::Region(i)))?,
                Site::Use(_) | Site::Slot(_) if !COMPONENT_CALLS => {
                    return Err(Trap::Constraint("components.unlinked"));
                }
                Site::Use(id) => self.descend(true, |this| {
                    let caller = run.caller(context, scope);
                    let mut call = forest.enter_component(
                        p,
                        (id, &path, slots),
                        caller,
                        this.previous,
                        this.writes,
                        this.live,
                        run,
                    )?;
                    let child = call.frame.context.clone();
                    let next_slots = ScopePath::enter(&call.link);
                    call.frame.forward_siblings = split && call.can_split;
                    if call.frame.forward_siblings {
                        if let crate::Props::Captured(values) = &call.frame.props {
                            if !values.is_empty() {
                                // A handler can capture a prop without displaying it. Renew
                                // every child when any captured argument changes.
                                let args = Value::record(values.to_vec());
                                let (parts, _) = call.frame.outer.siblings().unwrap();
                                parts.bind_match(
                                    position,
                                    Some(&args),
                                    exact_core_eval::equivalent,
                                );
                            }
                        }
                    }
                    let result = this.append(
                        (call.body, Cow::Owned(call.path)),
                        &mut call.frame,
                        &child,
                        rows,
                        run,
                        next_slots,
                    );
                    if let super::super::Props::Lazy { mut cache, .. } = call.frame.props {
                        cache.clear();
                        run.props = cache;
                    }
                    result
                })?,
                Site::Slot(slot_idx) => {
                    let sl = &p.component_slots[slot_idx as usize];
                    if let Some((context, fill_arm, caller_path)) =
                        slots.fill(sl.def.0, run.hook.as_deref())
                    {
                        forest.check_arm(p, fill_arm)?;
                        if alone {
                            let hook = run.hook.as_deref();
                            self.filling = sole(&forest.tree, p, Group::Arm(fill_arm))
                                .filter(|&i| hook.is_some_and(|hook| hook.keeps_window(i)));
                            if self.filling.is_none() {
                                self.holder = None;
                            }
                        }
                        let slot_path = address_tag(&path, b's', slot_idx);
                        let mut caller = run.caller(context, scope);
                        self.descend(true, |this| {
                            this.append(
                                (Group::Arm(fill_arm), Cow::Owned(slot_path)),
                                &mut caller,
                                context,
                                rows,
                                run,
                                caller_path,
                            )
                        })?;
                    }
                }
            }
            self.every = every;
            if !condition {
                self.holder = holder;
            }
            if split {
                run.finish(scope, position, rows.len(), false);
                let held = self.list.take().filter(|_| REFRESHES);
                if let Some((leaves, refreshed)) = held.and_then(|l| l.next) {
                    let (parts, _) = scope.siblings().unwrap();
                    parts.hold(position, leaves, refreshed);
                }
            }
        }
        if marked {
            if let Some(hook) = run.hook.as_deref_mut() {
                let footer = matches!(children.last().unwrap().unpack(), Site::Node(_));
                hook.surround(&prefix, rows, footer);
            }
        }
        if enclosing.is_some() {
            self.list = enclosing;
        }
        Ok(())
    }
}
