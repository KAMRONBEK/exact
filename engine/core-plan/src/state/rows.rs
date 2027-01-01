//! A keyed region that is the root's only content, rendered and kept one occurrence at a
//! time (LLP 1190 C9.2). Each occurrence keeps the item it rendered, the cells it read,
//! the bytes it charged and its rows' slots. A turn renders the occurrences whose reads,
//! item or local state changed and places only their rows. Other occurrences keep their
//! rows, bindings and receipts. A nested keyed region that is a node's only content can
//! replay its enclosing items independently, including in a caller's slot fill. Ordinary
//! rows that need a panel gate or a component call render with their parent. List
//! windows render separately.
use super::*;
use alloc::rc::Rc;
use exact_core::SmallSort;

pub(in crate::state) mod readers;
#[cfg(test)]
use exact_core::keyed::tree::place;
use exact_core::keyed::tree::{Node, Placed};
use exact_core_eval::equivalent;
pub(super) use exact_core_eval::same as identical;
use exact_core_regions::template::{
    address as prefix, Enclosing, Forest, Fresh, Keyed, Occurrence, Occurrences, Rendered, Sole,
    SoleSite,
};

/// A staged order shares the existing index until it changes a position.
type PositionMap = exact_core::Ordered<Rc<str>, usize>;

/// A keyed region kept inside an occurrence: the path of the node its rows stand in, the
/// frames that enclose it from the outermost, its rows and the node's slot once placed.
pub(crate) struct Nested {
    node: String,
    frames: Vec<Enclosing>,
    rows: Rows,
    parent: Option<SlotId>,
}

impl Nested {
    /// Whether the write at `address` is under one of the rows.
    fn owns(&self, address: &str) -> bool {
        address
            .strip_prefix(self.rows.path.as_str())
            .is_some_and(|rest| rest.starts_with(':'))
    }

    fn writes(&self, writes: &LocalWrites<Value>) -> LocalWrites<Value> {
        exact_core::small_map(
            writes
                .iter()
                .filter(|(address, _)| self.owns(address))
                .map(|(address, write)| (address.clone(), write.clone())),
        )
    }
}

/// What an occurrence rendered from, and where its rows are.
pub(crate) struct Kept {
    identity: Rc<str>,
    key: Value,
    item: Value,
    reads: Rc<BTreeSet<usize>>,
    first_else: bool,
    key_bytes: usize,
    /// The key read nothing but the item and its index.
    own: bool,
    bytes: usize,
    slots: Vec<SlotId>,
    nested: Vec<Nested>,
}

/// The kept occurrences of a keyed region.
#[derive(Default)]
pub(crate) struct Rows {
    #[cfg(exact_positions)]
    column: Option<Box<positions::Column>>,
    projection: Option<Box<leaves::Projection>>,
    region: u32,
    /// The children of the same node that stand before the rows. Only a render of the
    /// enclosing occurrence changes their number.
    before: u32,
    depth: u16,
    /// The region's site, which prefixes its frame addresses, and its enclosing context.
    path: String,
    context: Context<Value>,
    /// The nodes every occurrence places at the parent; `None` when they differ.
    width: Option<usize>,
    /// The occurrences in order, and each identity's position among them.
    kept: Vec<Kept>,
    at: PositionMap,
    readers: readers::Readers,
    /// The occurrences whose nested regions read each cell.
    inner: readers::Readers,
    subject: BTreeSet<usize>,
    bytes: usize,
    /// Some body of the plan reads an occurrence's index.
    positions: bool,
    /// Whether any kept occurrence carries a numbered duplicate identity (`d<n>:...`).
    duplicates: bool,
    /// The most bytes the region may charge; a unit test lowers it.
    limit: usize,
    /// Seed: each replacement is checked against the limit while later rows' superseded
    /// charges still count.
    #[cfg(test)]
    eager: bool,
    /// Seed: install stages the readers and the order again after the commit.
    #[cfg(test)]
    stage_late: bool,
    /// Seed: the staged instances copy every index node, as an index that is not
    /// persistent does.
    #[cfg(test)]
    copy_live: bool,
    #[cfg(test)]
    replaced: usize,
}

/// A turn's change to the kept rows, installed when the turn commits.
#[derive(Default)]
pub(crate) struct Patch {
    order: Option<Vec<Rc<str>>>,
    runs: Option<runs::RunPatch>,
    /// Each changed occurrence record or removal, by identity.
    kept: Vec<(Rc<str>, Option<Kept>)>,
    subject: Option<BTreeSet<usize>>,
    bytes: usize,
    replaced: Vec<String>,
    dropped: Vec<SlotId>,
    pub live: Instances<Value>,
    /// The nodes this turn rendered, for the unit tests' work checks.
    #[cfg(test)]
    pub rendered: usize,
    /// A nested region's patch, by its occurrence's identity and its place among them.
    nested: Vec<(String, usize, Patch)>,
    /// What the patch leaves, staged before the commit (see `install`).
    staged: install::Staged,
    /// Every previously kept occurrence was removed (zero survivors).
    all_replaced: bool,
}

impl Patch {
    fn appends_to(&self, kept: &[Kept]) -> bool {
        let len = kept.len();
        if let Some(runs) = &self.runs {
            return runs.len > len && runs.runs == [(0, 0, len)];
        }
        self.order.as_ref().is_some_and(|order| {
            order.len() > len && order[..len].iter().eq(kept.iter().map(|k| &k.identity))
        })
    }
}

pub(crate) enum Failure {
    Trap(Trap),
    Fault(CoreFault),
}
impl From<CoreFault> for Failure {
    fn from(f: CoreFault) -> Self {
        Failure::Fault(f)
    }
}
impl From<Trap> for Failure {
    fn from(t: Trap) -> Self {
        Failure::Trap(t)
    }
}

/// The region's lowered program and the entries that render it one occurrence at a time.
#[derive(Clone, Copy)]
pub(crate) struct Program<'a> {
    pub links: crate::KeptLinks,
    pub program: &'a dyn core::any::Any,
    pub bodies: &'a Bodies,
    /// Staged member deliveries for direct, index-keyed subjects.
    pub member_questions: Option<(
        &'a dyn exact_core_data::Book,
        &'a BTreeMap<usize, exact_core_data::Question>,
    )>,
    pub page_append: Option<append::Link>,
    /// Some body of the plan reads an occurrence's index.
    pub positions: bool,
    /// The publisher of a row's field.
    pub publish: &'a crate::Repeated<'a>,
    pub literals: Option<exact_core::keyed::tree::StyleOf<Value>>,
    pub hook: Option<&'a dyn WindowHook>,
    pub enclosing: &'a [Enclosing],
}

/// Only the window registry schedules and places ports across renders.
pub(crate) trait Placement: Sole {
    fn placed(&mut self, key: &str, id: SlotId) -> bool;
    fn replaced(&mut self, ids: &[SlotId]);
    fn retiring(&mut self, ids: &[SlotId]);
    /// The nodes of occurrences about to render again: their kept regions' charges are
    /// spent before any of them renders.
    fn released(&mut self, ids: &[SlotId]);
    /// Whether kept regions wait to be visited in document order.
    fn schedules(&self) -> bool;
    /// Prepare the windows that come before `node`, or before its child at `child`.
    fn before_kept(
        &mut self,
        plan: &Plan,
        node: SlotId,
        child: Option<u32>,
        scope: &mut dyn Scope,
        turn: &Turn<'_>,
    ) -> Result<(), Trap>;
}

/// Shared by the keyed renderer and its descendant renders within one turn.
pub(crate) trait WindowHook {
    fn borrow(&self) -> core::cell::RefMut<'_, dyn Placement + '_>;
}

impl<S: Placement> WindowHook for core::cell::RefCell<S> {
    fn borrow(&self) -> core::cell::RefMut<'_, dyn Placement + '_> {
        self.borrow_mut()
    }
}

/// The occurrence identity and the remaining path below it. Keys may contain delimiters.
fn owner<'a>(path: &str, address: &'a str) -> Option<(&'a str, &'a str)> {
    let rest = address.strip_prefix(path)?.strip_prefix(':')?;
    let (len, rest) = rest.split_once(':')?;
    if !matches!(len.as_bytes(), [b'0'] | [b'1'..=b'9', ..]) {
        return None;
    }
    let (identity, tail) = rest.split_at_checked(len.parse().ok()?)?;
    (tail.is_empty() || tail.starts_with('/')).then_some((identity, tail))
}

/// The kept-rows entries, reached only through a product's region link, so that a product
/// without a keyed region links none of this module's code.
#[derive(Clone, Copy)]
pub(crate) struct Fns {
    /// Whether other content stands around the rows. The region then renders through its
    /// root's sites, whose reads its subscriptions hold.
    pub around: bool,
    pub whole: Whole,
    pub placed: fn(&mut dyn Any, &Turn<'_>, SlotId),
    pub turn: TurnFn,
    pub install: Install,
    /// The instances a patch leaves, when they differ from those that stand.
    pub staged: fn(&dyn Any) -> Option<&Instances<Value>>,
    pub reads_any: fn(&dyn Any, &BTreeSet<usize>) -> bool,
    /// The nodes a patch evaluated, including individual label refreshes.
    #[cfg(test)]
    pub rendered: fn(&dyn Any) -> usize,
    /// What the kept rows retain, as text; development builds only.
    #[cfg(debug_assertions)]
    pub describe: fn(&dyn Any, &mut String),
}

pub(crate) type Install = fn(
    &mut dyn Any,
    Box<dyn Any>,
    &mut Instances<Value>,
    &mut exact_core::keyed::tree::Subscriptions<Value>,
);
pub(crate) type Whole = fn(
    &Program<'_>,
    &Plan,
    u32,
    &mut dyn Scope,
    &Instances<Value>,
    &LocalWrites<Value>,
    &mut Instances<Value>,
) -> Result<(Vec<Node<Value>>, Box<dyn Any>), Trap>;
pub(crate) type TurnFn = fn(
    &dyn Any,
    &Program<'_>,
    &Plan,
    &mut Turn<'_>,
    SlotId,
    &mut dyn Scope,
    &BTreeSet<usize>,
    &Instances<Value>,
    &LocalWrites<Value>,
) -> Result<Option<Box<dyn Any>>, Failure>;
use core::any::Any;
fn rows(kept: &dyn Any) -> &Rows {
    kept.downcast_ref().expect("kept rows")
}
fn rows_mut(kept: &mut dyn Any) -> &mut Rows {
    kept.downcast_mut().expect("kept rows")
}
pub(crate) const FNS: Fns = Fns {
    around: false,
    whole: |program, p, region, scope, previous, writes, live| {
        let at = (region, "/0".into(), Context::default(), 0, 0);
        let (nodes, rows) = program.whole(p, at, scope, previous, writes, live)?;
        Ok((nodes, Box::new(rows)))
    },
    placed: |kept, turn, parent| rows_mut(kept).placed(turn, parent),
    turn: |kept, program, p, turn, parent, scope, changed, previous, writes| {
        let patch = rows(kept).turn(program, p, turn, parent, scope, changed, previous, writes)?;
        Ok(patch.map(|mut patch| {
            rows(kept).prepare_install(&mut patch, previous, true);
            Box::new(patch) as Box<dyn Any>
        }))
    },
    install: |kept, patch, live, _| {
        let patch = *patch.downcast::<Patch>().expect("a kept-rows patch");
        rows_mut(kept).install(patch, live)
    },
    staged: |patch| patch.downcast_ref::<Patch>()?.staged_instances(),
    reads_any: |kept, changed| rows(kept).reads_any(changed.iter()),
    #[cfg(test)]
    rendered: |patch| patch.downcast_ref::<Patch>().map_or(0, |p| p.rendered),
    #[cfg(debug_assertions)]
    describe: |kept, out| rows(kept).describe(out, 0),
};

/// Keeps the keyed regions that an occurrence's render meets among its nodes' children.
struct Nest<'a> {
    program: &'a Program<'a>,
    previous: &'a Instances<Value>,
    writes: &'a LocalWrites<Value>,
    found: Vec<Nested>,
    /// In a render of the root, its lists that are not kept (see `beside`).
    split: Option<&'a mut BTreeSet<u32>>,
}
impl Sole for Nest<'_> {
    fn keeps(&self, p: &Plan, region: u32, needs_parent: bool) -> bool {
        if let Some(split) = &self.split {
            if split.contains(&region) || beside::pages(p, region) || beside::in_row(p, region) {
                return false;
            }
        }
        !needs_parent || self.keeps_window(region)
    }

    fn roots(&self) -> Option<usize> {
        self.split.as_ref().map(|_| beside::LEAST)
    }

    fn retain(&mut self, _: &str, _: usize) -> bool {
        self.split.is_some()
    }

    fn beside(&self, region: u32) -> bool {
        !self.keeps_window(region)
    }

    fn keeps_window(&self, region: u32) -> bool {
        self.program
            .hook
            .is_some_and(|hook| hook.borrow().keeps_window(region))
    }

    fn surround(&mut self, node: &str, children: &[Node<Value>], footer: bool) {
        if let Some(hook) = self.program.hook {
            hook.borrow().surround(node, children, footer);
        }
    }

    fn windows(&self) -> bool {
        self.program.hook.is_some()
    }

    fn tracks_owned(&self) -> bool {
        false
    }
    fn entered_fill(&self) {}
    fn panel_facts(&mut self, _: Box<dyn Any>) {}
    fn collects_panel_facts(&self) -> bool {
        false
    }
    fn selects_panels(&self) -> bool {
        true
    }

    fn begin(&mut self) {}
    fn charge_outer(&mut self, p: &Plan, bytes: usize) -> Result<(), Trap> {
        if let Some(hook) = self.program.hook {
            hook.borrow().charge_outer(p, bytes)?;
        }
        Ok(())
    }
    fn release_outer(&mut self, _: usize) {}
    fn render(
        &mut self,
        forest: &Forest,
        mut site: SoleSite,
        p: &Plan,
        scope: &mut dyn Scope,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
    ) -> Result<(Vec<Node<Value>>, usize), Trap> {
        if let Some(hook) = self.program.hook {
            let mut hook = hook.borrow();
            if hook.keeps_window(site.region) {
                if !self.program.enclosing.is_empty() {
                    let mut frames = self.program.enclosing.to_vec();
                    frames.append(&mut site.frames);
                    site.frames = frames;
                }
                // The window registry charges mounted rows separately. A kept row's
                // cached charge stays valid when its window moves or edits alone.
                return hook
                    .render(forest, site, p, scope, writes, live)
                    .map(|(nodes, _)| (nodes, 0));
            }
        }
        // The nested region's reads are its own, not its occurrence's.
        let earlier = scope.reads().map(core::mem::take);
        let at = (
            site.region,
            site.path,
            site.context,
            site.depth,
            site.charged,
        );
        let enclosing = self.program.window_frames(&site.frames);
        let program = Program {
            enclosing: &enclosing,
            ..*self.program
        };
        let result = program.whole(p, at, scope, self.previous, self.writes, live);
        if let (Some(now), Some(earlier)) = (scope.reads(), earlier) {
            *now = earlier;
        }
        let (nodes, mut rows) = result?;
        rows.before = site.before;
        let bytes = rows.bytes;
        if let Some(split) = &mut self.split {
            if rows.width.is_none() && !rows.kept.is_empty() {
                split.insert(site.region);
                if let Some(reads) = scope.reads() {
                    rows.cells(None, reads);
                }
                return Ok((nodes, bytes));
            }
        }
        self.found.push(Nested {
            node: site.node,
            frames: site.frames,
            rows,
            parent: None,
        });
        Ok((nodes, bytes))
    }
}

/// Run `f` with the scope's reads recorded apart; returns what `f` read, which the scope
/// keeps as well.
pub(crate) fn reading<T>(
    scope: &mut dyn Scope,
    f: impl FnOnce(&mut dyn Scope) -> Result<T, Trap>,
) -> Result<(T, BTreeSet<usize>), Trap> {
    reading_with(scope, BTreeSet::new(), f)
}

fn reading_with<T>(
    scope: &mut dyn Scope,
    empty: BTreeSet<usize>,
    f: impl FnOnce(&mut dyn Scope) -> Result<T, Trap>,
) -> Result<(T, BTreeSet<usize>), Trap> {
    let earlier = scope.reads().map(|now| core::mem::replace(now, empty));
    let value = f(scope);
    let mine = exact_core_regions::finish_reads(scope, earlier);
    Ok((value?, mine))
}

impl<'a> Program<'a> {
    pub(super) fn forest(&self) -> Option<&Forest> {
        crate::tabs::forest(crate::lists::cells::authored(self.program)).ok()
    }

    pub(super) fn new<const SELECT: u32>(
        state: &'a State,
        links: crate::KeptLinks,
        program: &'a dyn Any,
        positions: bool,
        publish: &'a crate::Repeated<'a>,
    ) -> Self {
        Self {
            links,
            program,
            positions,
            publish,
            literals: state.row_literals::<SELECT>(),
            bodies: &state.bodies,
            member_questions: None,
            page_append: None,
            hook: None,
            enclosing: &[],
        }
    }

    fn window_frames(&self, frames: &[Enclosing]) -> Vec<Enclosing> {
        self.hook.map_or_else(Vec::new, |_| {
            self.enclosing.iter().chain(frames).cloned().collect()
        })
    }

    fn place(
        &self,
        turn: &mut Turn<'_>,
        parent: SlotId,
        edits: Vec<Placed<Value>>,
        previous: &Instances<Value>,
        live: &mut Instances<Value>,
        replaced: &[SlotId],
    ) -> Result<Vec<SlotId>, CoreFault> {
        let mut hook = self.hook.map(|h| h.borrow());
        if let Some(h) = &mut hook {
            h.replaced(replaced);
        }
        exact_core::keyed::tree::place_prepared(
            turn,
            parent,
            edits,
            previous,
            live,
            Value::text,
            crate::held,
            self.publish,
            hook.as_mut()
                .map(|h| move |key: &str, id| h.placed(key, id)),
            self.literals,
        )
    }

    /// Render one occurrence and keep its nested regions.
    #[allow(clippy::too_many_arguments)]
    fn render(
        &self,
        p: &Plan,
        rows: &Rows,
        scope: &mut dyn Scope,
        previous: &Instances<Value>,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
        keyed: &Keyed,
        index: usize,
        charged: usize,
    ) -> Result<(Rendered, Vec<Nested>), Trap> {
        let row = Occurrence {
            plan: p,
            at: (rows.region, &rows.path, &rows.context),
            depth: rows.depth,
            previous,
            writes,
            keyed,
            index,
            charged,
        };
        let mut hook = Nest {
            program: self,
            previous,
            writes,
            found: Vec::new(),
            split: None,
        };
        let r = (self.links.occurrence)(self.program, &row, scope, live, &mut Some(&mut hook))?;
        Ok((r, hook.found))
    }

    /// Render every occurrence, as a whole render does, and keep each; the rows' slots
    /// are kept by [`Rows::placed`] once the nodes are reconciled.
    fn whole(
        &self,
        p: &Plan,
        at: (u32, String, Context<Value>, u16, usize),
        scope: &mut dyn Scope,
        previous: &Instances<Value>,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
    ) -> Result<(Vec<Node<Value>>, Rows), Trap> {
        let (region, path, context, depth, mut charged) = at;
        let fresh = Fresh(charged);
        let (items, subject) = reading(scope, |scope| self.occurrences(p, region, scope, &fresh))?;
        // Every key counts before the first row renders.
        charged += items.keyed.iter().map(|(_, row)| row.bytes).sum::<usize>();
        let mut rows = Rows {
            region,
            path,
            context,
            depth,
            kept: Vec::with_capacity(items.len),
            subject,
            positions: self.positions,
            limit: exact_plan::strings::MAX_STRING,
            ..Rows::default()
        };
        let mut nodes = Vec::new();
        // The node count every occurrence places, while they agree.
        let mut widths: Option<Option<usize>> = None;
        let mut readers = readers::Edits::default();
        let mut inner = readers::Edits::default();
        let mut prev_reads = None;
        for (index, keyed) in items.keyed {
            // The row counts its key itself.
            charged -= keyed.bytes;
            let (r, nested) = self.render(
                p, &rows, scope, previous, writes, live, &keyed, index, charged,
            )?;
            charged += r.bytes;
            rows.bytes += r.bytes;
            let width = r.nodes.len();
            widths = Some(widths.map_or(Some(width), |w| w.filter(|&w| w == width)));
            nodes.extend(r.nodes);
            let identity = keyed.identity;
            readers.change(&identity, &BTreeSet::new(), &r.reads);
            if !nested.is_empty() {
                inner.change(&identity, &BTreeSet::new(), &nested_cells(&nested));
            }
            let reads = share_reads(&mut prev_reads, r.reads);
            rows.duplicates |= identity.starts_with('d');
            rows.at.insert(identity.clone(), index);
            rows.kept.push(Kept {
                identity,
                key: keyed.key,
                item: keyed.item,
                first_else: r.first_else,
                reads,
                key_bytes: keyed.bytes,
                own: keyed.own,
                bytes: r.bytes,
                slots: Vec::with_capacity(width),
                nested,
            });
        }
        readers.apply(&mut rows.readers);
        inner.apply(&mut rows.inner);
        rows.width = widths.flatten();
        Ok((nodes, rows))
    }
}

fn nested_cells(nested: &[Nested]) -> BTreeSet<usize> {
    let mut cells = BTreeSet::new();
    for n in nested {
        n.rows.cells(None, &mut cells);
    }
    cells
}

fn share_reads(
    prev: &mut Option<Rc<BTreeSet<usize>>>,
    reads: BTreeSet<usize>,
) -> Rc<BTreeSet<usize>> {
    if prev.as_deref() != Some(&reads) {
        *prev = Some(Rc::new(reads));
    }
    prev.as_ref().unwrap().clone()
}

/// The kept occurrences as a turn's keys read them, with the count of those read, which a
/// development build keeps.
struct Recurring<'r>(&'r Rows, core::cell::Cell<u64>);
impl Recurring<'_> {
    fn visit(&self) {
        #[cfg(debug_assertions)]
        self.1.set(self.1.get() + 1);
    }
}

impl Kept {
    fn same_keys(&self, turn: &Turn<'_>, parent: SlotId, nodes: &[Node<Value>]) -> bool {
        self.slots.len() == nodes.len()
            && self.slots.iter().zip(nodes).all(|(&slot, node)| {
                matches!(
                    turn.collection(parent).and_then(|c| c.row(slot)).and_then(|r| r.key(0)),
                    Some(exact_core::keyed::Scalar::Utf8(key)) if *key == node.row.key
                )
            })
    }

    /// The occurrence as its key last ran.
    fn keyed(&self) -> Keyed {
        self.with_item(None)
    }

    fn with_item(&self, replacement: Option<&Value>) -> Keyed {
        Keyed {
            identity: self.identity.clone(),
            key: self.key.clone(),
            item: replacement.unwrap_or(&self.item).clone(),
            bytes: self.key_bytes,
            own: self.own && replacement.is_none(),
        }
    }
}

impl Rows {
    /// Every occurrence in order, each whose key stood taken from the one kept there.
    fn every(&self, items: Occurrences, kept: &Recurring<'_>) -> Vec<Keyed> {
        let mut out = Vec::with_capacity(items.len);
        let fill = |out: &mut Vec<Keyed>, to| {
            if out.len() < to {
                out.extend(self.kept[out.len()..to].iter().map(|k| copied(kept, k)));
            }
        };
        for (index, keyed) in items.keyed {
            fill(&mut out, index);
            out.push(keyed);
        }
        fill(&mut out, items.len);
        out
    }

    /// Every cell the rows read, nested regions included, as `patch` leaves them.
    fn cells(&self, patch: Option<&Patch>, into: &mut BTreeSet<usize>) {
        let subject = patch.and_then(|p| p.subject.as_ref());
        into.extend(subject.unwrap_or(&self.subject));
        let staged = patch.map(|p| &p.staged);
        let readers = staged.and_then(|s| s.readers.as_ref());
        let inner = staged.and_then(|s| s.inner.as_ref());
        into.extend(readers.unwrap_or(&self.readers).cells());
        into.extend(inner.unwrap_or(&self.inner).cells());
    }

    /// Keep each occurrence's row slots after a whole render was reconciled at `parent`.
    pub fn placed(&mut self, turn: &Turn<'_>, parent: SlotId) {
        let Some(c) = turn.collection(parent) else {
            return;
        };
        let mut slots = c.iter().skip(self.before as usize);
        let width = self.width.unwrap_or(0);
        for kept in &mut self.kept {
            kept.slots.clear();
            kept.slots.extend(slots.by_ref().take(width));
            nested_placed(turn, parent, &kept.slots, &mut kept.nested);
        }
    }

    /// Whether a change to `cells` reaches anything the rows read.
    pub fn reads_any<'a>(&self, mut cells: impl Iterator<Item = &'a usize>) -> bool {
        cells.any(|c| {
            self.subject.contains(c) || self.readers.contains(*c) || self.inner.contains(*c)
        })
    }

    /// The kept occurrence with this identity.
    fn position(&self, identity: &str) -> usize {
        *self.at.get(identity).expect("indexed occurrence")
    }

    fn get(&self, identity: &str) -> Option<&Kept> {
        self.at.get(identity).map(|&i| &self.kept[i])
    }
    /// The kept occurrence with this identity, which while the order stands is the one
    /// kept at `index`: one comparison in place of a search among every identity.
    fn get_at(&self, index: usize, identity: &str) -> Option<&Kept> {
        match self.kept.get(index) {
            Some(kept) if &*kept.identity == identity => Some(kept),
            _ => self.get(identity),
        }
    }

    /// The region's work for one turn: `Ok(None)` when it must render whole. `changed`
    /// holds every changed cell, the clock among them when it moved.
    #[allow(clippy::too_many_arguments)]
    pub fn turn(
        &self,
        program: &Program<'_>,
        p: &Plan,
        turn: &mut Turn<'_>,
        parent: SlotId,
        scope: &mut dyn Scope,
        changed: &BTreeSet<usize>,
        previous: &Instances<Value>,
        writes: &LocalWrites<Value>,
    ) -> Result<Option<Patch>, Failure> {
        let Some(width) = self.width else {
            return Ok(None);
        };
        let subject_changed = !self.subject.is_disjoint(changed);
        let selected = (!self.duplicates && !subject_changed && self.projection.is_none())
            .then(|| {
                program
                    .forest()?
                    .selected_rows(p, self.region, scope, Some(self.kept.len()))
            })
            .flatten();
        let all_readers_dirty = selected.is_none()
            && !self.kept.is_empty()
            && changed
                .iter()
                .any(|&cell| self.readers.count(cell) == self.kept.len());
        let mut patch = Patch {
            bytes: self.bytes,
            ..Patch::default()
        };
        #[cfg(exact_positions)]
        if let Some(column) = &self.column {
            let stationary = !subject_changed && writes.is_empty() && program.hook.is_none();
            let next = (stationary && all_readers_dirty)
                .then(|| column.refresh(self, program, p, scope))
                .flatten();
            return Ok(next.map(|values| {
                turn.stage_positions(&column.base, values);
                patch
            }));
        }
        let mut dirty = BTreeSet::new();
        // Occurrences whose nested regions a change reaches, with the writes under them.
        let mut inner: BTreeMap<&str, LocalWrites<Value>> = BTreeMap::new();
        if let Some(rows) = selected {
            let keyed = rows.keys.iter().filter_map(|key| self.get(key));
            let ranged = rows.spans.into_iter().flat_map(|span| &self.kept[span]);
            for row in keyed.chain(ranged) {
                if !row.reads.is_disjoint(changed) {
                    dirty.insert(&*row.identity);
                } else if !row.nested.is_empty() {
                    inner.entry(&row.identity).or_default();
                }
            }
        } else {
            for &cell in changed {
                if !all_readers_dirty {
                    dirty.extend(self.readers.ids(cell));
                }
                for id in self.inner.ids(cell) {
                    inner.entry(id).or_default();
                }
            }
        }
        let mut direct = 0..0;
        for (address, write) in writes {
            let Some((id, &idx)) =
                owner(&self.path, address).and_then(|(id, _)| Some((id, self.at.get(id)?)))
            else {
                return Ok(None);
            };
            let kept = &self.kept[idx];
            if kept.nested.iter().any(|n| n.owns(address)) {
                let at = inner.entry(id).or_default();
                at.insert(address.clone(), write.clone());
            } else if writes.len() == 1
                && !subject_changed
                && !all_readers_dirty
                && dirty.is_empty()
                && inner.is_empty()
                && program.hook.is_none()
            {
                // A lone write already located the only row that needs to render.
                direct = idx..idx + 1;
            } else {
                dirty.insert(id);
            }
        }
        // Which occurrences render again, move or go is decided before any nested region
        // turns, so that a nested region of an occurrence rebuilt or removed is not placed.
        let mut pending = Vec::new();
        let mut schedule = |keyed: Keyed, index, render_row: bool| {
            if render_row || inner.contains_key(&*keyed.identity) {
                pending.push(((keyed, index), !render_row));
            }
        };
        let (mut first, mut order_edits) = (Vec::new(), Vec::new());
        let items = program.member_questions.and_then(|(data, questions)| {
            if subject_changed {
                data.indexed_changes(p, self.region, questions)
            } else {
                None
            }
        });
        let stationary =
            !subject_changed && inner.is_empty() && writes.is_empty() && program.hook.is_none();
        let whole = stationary && all_readers_dirty;
        if all_readers_dirty && !whole {
            for &cell in changed {
                dirty.extend(self.readers.ids(cell));
            }
        }
        if !subject_changed || items.is_some() {
            let items = items.unwrap_or_default();
            // Stable membership lets one direct leaf keep its layout fields.
            // A host-only update can also skip the layout publisher.
            if cfg!(exact_leaf_refresh)
                && stationary
                && width == 1
                && (all_readers_dirty || !dirty.is_empty())
                && !self.kept.is_empty()
            {
                if let Ok(forest) = crate::links::forest(program.program) {
                    if all_readers_dirty && program.enclosing.is_empty() {
                        if let Some(updates) =
                            self.retained_styles(forest, p, turn, scope, previous)?
                        {
                            match updates {
                                leaves::Update::Offsets(offsets) => {
                                    patch.staged.offsets = Some(offsets)
                                }
                                leaves::Update::Fields(fields) => self
                                    .publish_styles(fields, turn, previous, program, &mut patch)?,
                            }
                            return Ok(Some(patch));
                        }
                    }
                    let all = all_readers_dirty || dirty.len() == self.kept.len();
                    let dirty_indices = if all {
                        Vec::new()
                    } else {
                        let mut indices: Vec<usize> =
                            dirty.iter().map(|&id| self.position(id)).collect();
                        indices.small_sort();
                        indices
                    };
                    let count = if all {
                        self.kept.len()
                    } else {
                        dirty_indices.len()
                    };
                    let indices = (0..count).map(|pos| if all { pos } else { dirty_indices[pos] });
                    if program.enclosing.is_empty() {
                        if let Some(labels) = self.labels(
                            program,
                            forest,
                            p,
                            turn,
                            parent,
                            scope,
                            previous,
                            indices.clone(),
                        )? {
                            return Ok(Some(labels));
                        }
                    }
                    if let Some(updates) =
                        self.retained_host_styles(forest, p, turn, scope, previous, indices)?
                    {
                        self.publish_host_styles(updates, turn, previous, program, &mut patch)?;
                        return Ok(Some(patch));
                    }
                }
            }
            if !whole {
                // An indexed change and a direct write both render the row. A nested
                // write only turns the inner region unless the row already renders.
                for index in items.keys().copied() {
                    dirty.insert(&self.kept.get(index).ok_or(CoreFault::StaleBase)?.identity);
                }
                for &id in &dirty {
                    let index = self.position(id);
                    schedule(self.kept[index].with_item(items.get(&index)), index, true);
                }
                for &id in inner.keys().filter(|id| !dirty.contains(**id)) {
                    let index = self.position(id);
                    schedule(self.kept[index].keyed(), index, false);
                }
            }
        } else {
            let kept = Recurring(self, Default::default());
            let (items, subject) = reading(scope, |scope| {
                program.occurrences(p, self.region, scope, &kept)
            })?;
            patch.subject = Some(subject);
            turn.table_work().count(|c| {
                c.keys_compared += items.keyed.len() as u64;
                c.rows_visited += kept.1.take();
            });
            if let Some(runs) = items.runs {
                (first, order_edits) = self.structure_runs(
                    turn,
                    &runs,
                    items.len,
                    &items.keyed,
                    &kept,
                    previous.len() != 0,
                    &mut patch,
                );
                let run_patch = patch.runs.as_ref().expect("runs patch");
                for id in dirty
                    .iter()
                    .chain(inner.keys().filter(|id| !dirty.contains(**id)))
                {
                    if items.keyed.iter().any(|(_, k)| &*k.identity == *id) {
                        continue;
                    }
                    let old_idx = self.position(id);
                    let Some(new_idx) = run_patch.map_old(old_idx) else {
                        continue;
                    };
                    schedule(self.kept[old_idx].keyed(), new_idx, dirty.contains(*id));
                }
                for (index, keyed) in items.keyed {
                    let changed = dirty.contains(&*keyed.identity)
                        || self
                            .get(&keyed.identity)
                            .is_none_or(|old| !equivalent(&old.item, &keyed.item));
                    schedule(keyed, index, changed);
                }
                turn.table_work().count(|c| c.rows_visited += kept.1.take());
            } else {
                let same = items.len == self.kept.len()
                    && items
                        .keyed
                        .iter()
                        .all(|(i, k)| &*k.identity == &*self.kept[*i].identity);
                if same {
                    // An occurrence whose key stands is its kept item; it renders when a change
                    // it read or a write under it reaches it.
                    let mut reached = BTreeMap::new();
                    for id in dirty.iter().chain(inner.keys()) {
                        let index = self.position(id);
                        let kept = &self.kept[index];
                        reached.entry(index).or_insert_with(|| kept.keyed());
                    }
                    for (index, keyed) in items.keyed {
                        reached.insert(index, keyed);
                    }
                    for (index, keyed) in reached {
                        let changed = dirty.contains(&*keyed.identity)
                            || !equivalent(&self.kept[index].item, &keyed.item);
                        schedule(keyed, index, changed);
                    }
                } else if width != 1 {
                    return Ok(None);
                } else {
                    // Each occurrence copied into the new order, and each whose item is compared,
                    // is read again. Where a body reads the index, one that moved renders again.
                    let items = self.every(items, &kept);
                    let survivors;
                    (first, order_edits, survivors) =
                        self.structure(turn, &items, previous.len() != 0, &mut patch);
                    for (index, (keyed, old_idx)) in items.into_iter().zip(survivors).enumerate() {
                        let changed = old_idx.is_none_or(|old| {
                            dirty.contains(&*keyed.identity)
                                || (self.positions && old != index)
                                || !equivalent(compared(&kept, &self.kept[old]), &keyed.item)
                        });
                        schedule(keyed, index, changed);
                    }
                    let order = patch.order.as_ref().expect("a new order");
                    turn.table_work()
                        .count(|c| ordered(c, order.len() as u64, kept.1.take()));
                }
            }
        }
        pending.small_sort_by_key(|((_, index), _)| *index);
        let mut before_append = None;
        if let Some(hook) = program.hook {
            // Only an append preserves every kept window's document position.
            if (patch.order.is_some() || patch.runs.is_some()) && hook.borrow().schedules() {
                if !patch.appends_to(&self.kept) {
                    return Ok(None);
                }
                before_append = Some(hook);
            }
            let mut under = Vec::new();
            let render = pending
                .iter()
                .filter_map(|(row, nested_only)| (!nested_only).then_some(row));
            for (keyed, index) in render.clone() {
                let old = self.get_at(*index, &keyed.identity);
                for &id in old.into_iter().flat_map(|k| &k.slots) {
                    subtree(turn, id, &mut under);
                }
            }
            let mut hook = hook.borrow();
            hook.released(&under);
            hook.retiring(&patch.dropped);
            let replaced = render.map(|(keyed, _)| &*keyed.identity);
            let dropped = patch.kept.iter().map(|(id, _)| &**id);
            let bytes = replaced
                .chain(dropped)
                .filter_map(|id| self.get(id))
                .map(|k| k.bytes)
                .sum();
            hook.release_outer(bytes);
        }
        // Without a window hook observing releases, a whole group can also
        // render directly in place order.
        if whole {
            direct = 0..self.kept.len();
        }
        let mut empty_guard = if whole && program.enclosing.is_empty() {
            crate::links::forest(program.program)
                .ok()
                .and_then(|f| f.empty_guard(self.region, p))
        } else {
            None
        };
        let ordered = direct
            .map(|index| ((self.kept[index].keyed(), index), false))
            .chain(pending);
        // Inserted occurrences are placed in index order among the order edits; changed
        // ones are updated in place by slot.
        let mut edits: Vec<Placed<Value>> = first;
        let mut inserted: Vec<(Rc<str>, Kept)> = Vec::new();
        let mut updated = Vec::new();
        let mut moves = order_edits.into_iter().peekable();
        let mut prev_reads = None;
        #[cfg(test)]
        let mut eager = self.bytes;
        // Bound duplicate comparisons to the first changing leaf.
        let mut check_fields = stationary;
        for ((keyed, index), nested_only) in ordered {
            let old = if patch.all_replaced {
                None
            } else {
                self.get_at(index, &keyed.identity)
            };
            if old.is_some_and(|kept| {
                kept.first_else
                    && empty_guard.as_mut().is_some_and(|probe| {
                        probe.unchanged(p, scope, &kept.item, index, &kept.reads)
                    })
            }) {
                continue;
            }
            if nested_only {
                if self.turn_nested(
                    program,
                    p,
                    turn,
                    scope,
                    changed,
                    previous,
                    &inner[&*keyed.identity],
                    &keyed.identity,
                    &mut patch,
                )? {
                    continue;
                }
                if program.hook.is_some() {
                    return Ok(None);
                }
            }
            if let Some((hook, slot)) = program.hook.zip(old.and_then(|k| k.slots.first().copied()))
            {
                hook.borrow().before_kept(p, slot, None, scope, turn)?;
            } else if let Some(hook) = before_append.take() {
                // The first new row has no slot yet. Charge earlier windows before its body runs.
                let at = self.before + index as u32;
                hook.borrow()
                    .before_kept(p, parent, Some(at), scope, turn)?;
            }
            let (r, nested) = program.render(
                p,
                self,
                scope,
                previous,
                writes,
                &mut patch.live,
                &keyed,
                index,
                0,
            )?;
            #[cfg(test)]
            {
                patch.rendered += subtree_size(&r.nodes);
            }
            turn.table_work().count(|c| {
                c.rows_rendered += r.nodes.len() as u64;
                c.bindings_run += super::rendered_fields(&r.nodes);
            });
            if r.nodes.len() != width {
                return Ok(None);
            }
            #[cfg(test)]
            if self.eager {
                eager = eager - old.map_or(0, |k| k.bytes) + r.bytes;
                if eager > self.limit {
                    return Err(Trap::ValueTooLarge { pc: 0 }
                        .at(exact_core_eval::ReadSite::Region(self.region))
                        .into());
                }
            }
            // A row whose key changed, as an `if` flipped to its `else`, is not the row it
            // updates: the region renders whole.
            if old.is_some_and(|old| !old.same_keys(turn, parent, &r.nodes)) {
                return Ok(None);
            }
            // A replacement prefix removes old frames and input sites. Field entries
            // retire by slot even when the occurrence had neither.
            if (!stationary || previous.len() != 0) && !patch.all_replaced {
                patch.replaced.push(prefix(&self.path, &keyed.identity));
            }
            // With a stationary item and key, a field change alone leaves
            // the occurrence record intact. Its nodes still publish below.
            let retained = stationary
                && nested.is_empty()
                && old.is_some_and(|old| {
                    old.nested.is_empty()
                        && old.bytes == r.bytes
                        && *old.reads == r.reads
                        && old.first_else == r.first_else
                });
            let make_record = |identity: Rc<str>, slots| Kept {
                identity,
                key: keyed.key,
                item: keyed.item,
                first_else: r.first_else,
                reads: share_reads(&mut prev_reads, r.reads),
                key_bytes: keyed.bytes,
                own: keyed.own,
                bytes: r.bytes,
                slots,
                nested,
            };
            match old {
                Some(old) => {
                    let before = patch.dropped.len();
                    for (&id, mut node) in old.slots.iter().zip(r.nodes) {
                        if check_fields
                            && !node.fields.is_empty()
                            && node.children.is_empty()
                            && turn.collection(id).is_none()
                        {
                            check_fields = same_fields(previous.fields(id), &node.fields);
                            if check_fields {
                                node.fields.clear();
                                updated.push(Placed::Update { id, node });
                                continue;
                            }
                        }
                        subtree(turn, id, &mut patch.dropped);
                        updated.push(Placed::Update { id, node });
                    }
                    if let Some(hook) = program.hook {
                        hook.borrow().retiring(&patch.dropped[before..]);
                    }
                    if !retained {
                        let id = old.identity.clone();
                        let kept = make_record(id.clone(), old.slots.clone());
                        patch.kept.push((id, Some(kept)));
                    }
                }
                None => {
                    while moves.peek().is_some_and(|(at, _)| *at < index) {
                        edits.push(moves.next().unwrap().1);
                    }
                    for node in r.nodes {
                        edits.push(Placed::Insert {
                            at: self.before + index as u32,
                            node,
                        });
                    }
                    let id = patch
                        .order
                        .as_ref()
                        .and_then(|o| o.get(index))
                        .cloned()
                        .unwrap_or(keyed.identity);
                    let kept = make_record(id.clone(), Vec::new());
                    inserted.push((id, kept));
                }
            }
        }
        edits.extend(moves.map(|(_, e)| e));
        if edits.is_empty() {
            edits = updated;
        } else {
            edits.extend(updated);
        }
        self.charged(&mut patch, &inserted)?;
        if edits.is_empty() && patch.order.is_none() && patch.runs.is_none() {
            return Ok(Some(patch));
        }
        let mut live = core::mem::take(&mut patch.live);
        let slots = program.place(turn, parent, edits, previous, &mut live, &patch.dropped)?;
        patch.live = live;
        for ((identity, mut kept), id) in inserted.into_iter().zip(slots) {
            kept.slots = vec![id];
            patch.kept.push((identity, Some(kept)));
        }
        for kept in patch.kept.iter_mut().filter_map(|(_, k)| k.as_mut()) {
            nested_placed(turn, parent, &kept.slots, &mut kept.nested);
        }
        Ok(Some(patch))
    }

    /// The region's charge once the turn is decided: every superseded charge (an occurrence
    /// removed or rendered again, a nested region turned) is deducted before the candidate
    /// total is checked against the limit, once.
    fn charged(&self, patch: &mut Patch, inserted: &[(Rc<str>, Kept)]) -> Result<(), Failure> {
        let (mut gone, mut fresh) = (0usize, 0usize);
        for (id, kept) in &patch.kept {
            gone += self.get(id).map_or(0, |k| k.bytes);
            fresh += kept.as_ref().map_or(0, |k| k.bytes);
        }
        fresh += inserted.iter().map(|(_, k)| k.bytes).sum::<usize>();
        for (id, k, nested) in &patch.nested {
            gone += self.kept[self.position(id)].nested[*k].rows.bytes;
            fresh += nested.bytes;
        }
        let kept = self
            .bytes
            .checked_sub(gone)
            .ok_or(CoreFault::IntegerOverflow)?;
        let total = kept.checked_add(fresh).ok_or(CoreFault::IntegerOverflow)?;
        if total > self.limit {
            return Err(Trap::ValueTooLarge { pc: 0 }
                .at(exact_core_eval::ReadSite::Region(self.region))
                .into());
        }
        patch.bytes = total;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn subtree_size(nodes: &[Node<Value>]) -> usize {
    nodes.iter().map(|n| 1 + subtree_size(&n.children)).sum()
}

#[cfg(debug_assertions)]
impl Rows {
    /// Every retained fact but the slots, which number differently in two sessions of the
    /// same state: the region's bytes, reads and readers, and each occurrence in order.
    fn describe(&self, out: &mut String, depth: usize) {
        use core::fmt::Write;
        let pad = "  ".repeat(depth);
        let _ = writeln!(
            out,
            "{pad}rows {} at {:?} after {} bytes {} width {:?}",
            self.region, self.path, self.before, self.bytes, self.width
        );
        let _ = writeln!(out, "{pad}subject {:?}", self.subject);
        let _ = writeln!(out, "{pad}readers {:?}", ordered_readers(&self.readers));
        let _ = writeln!(out, "{pad}inner {:?}", ordered_readers(&self.inner));
        for (i, k) in self.kept.iter().enumerate() {
            let _ = writeln!(
                out,
                "{pad}{i} {} key {:?} item {:?} reads {:?} key bytes {} bytes {} slots {} at {:?}",
                k.identity,
                k.key,
                k.item,
                k.reads,
                k.key_bytes,
                k.bytes,
                k.slots.len(),
                self.at.get(&k.identity)
            );
            for n in &k.nested {
                let _ = writeln!(
                    out,
                    "{pad}  nested {} placed {}",
                    n.node,
                    n.parent.is_some()
                );
                n.rows.describe(out, depth + 2);
            }
        }
        if self.at.len() != self.kept.len() {
            let _ = writeln!(
                out,
                "{pad}positions {} for {} occurrences",
                self.at.len(),
                self.kept.len()
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn kept(kept: &mut dyn Any) -> &mut Rows {
    rows_mut(kept)
}
/// Find each nested region's node under an occurrence's rows at `parent` and keep the
/// region's row slots there.
fn nested_placed(turn: &Turn<'_>, parent: SlotId, slots: &[SlotId], nested: &mut [Nested]) {
    for n in nested {
        n.parent = find(turn, parent, slots, &n.node);
        if let Some(at) = n.parent {
            n.rows.placed(turn, at);
        }
    }
}

/// The slot of the node at `path` among `slots` at `parent` and the rows below them.
fn find(turn: &Turn<'_>, parent: SlotId, slots: &[SlotId], path: &str) -> Option<SlotId> {
    let mut queue: Vec<(SlotId, SlotId)> = slots.iter().map(|&s| (parent, s)).collect();
    while let Some((at, id)) = queue.pop() {
        let Some(exact_core::keyed::Scalar::Utf8(key)) = turn
            .collection(at)
            .and_then(|c| c.row(id))
            .and_then(|r| r.key(0))
        else {
            continue;
        };
        if key == path {
            return Some(id);
        }
        if path.starts_with(key.as_str()) {
            if let Some(c) = turn.collection(id) {
                queue.extend(c.iter().map(|child| (id, child)));
            }
        }
    }
    None
}

/// Every slot dropped by `patch` and its nested patches, added to `out`.
fn collect_dropped(patch: &Patch, out: &mut Vec<SlotId>) {
    out.extend_from_slice(&patch.dropped);
    for (_, _, nested) in &patch.nested {
        collect_dropped(nested, out);
    }
}

fn same_fields(old: &[(Field, Option<Value>)], new: &[(Field, Option<Value>)]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|((a, v), (b, w))| {
            a == b
                && v.as_ref()
                    .zip(w.as_ref())
                    .map_or(v.is_none() && w.is_none(), |(v, w)| equivalent(v, w))
        })
}

/// Every slot at or under `id`, through the keyed collections mounted below it, added to
/// `out`.
fn subtree(turn: &Turn<'_>, id: SlotId, out: &mut Vec<SlotId>) {
    let mut at = out.len();
    out.push(id);
    while at < out.len() {
        if let Some(c) = turn.collection(out[at]) {
            out.extend(c.iter());
        }
        at += 1;
    }
}

pub(crate) mod beside;
mod install;
mod leaves;
#[cfg(exact_positions)]
mod positions;
mod remade;
mod runs;
#[cfg(test)]
mod tests;

/// An occurrence copied into a new order, and one's item compared with the reply's: each
/// read of a kept occurrence, counted in a development build.
fn copied(kept: &Recurring<'_>, old: &Kept) -> Keyed {
    kept.visit();
    old.keyed()
}
fn compared<'k>(kept: &Recurring<'_>, old: &'k Kept) -> &'k Value {
    kept.visit();
    &old.item
}
fn ordered(c: &mut exact_core::table_work::TableCounters, keys: u64, read: u64) {
    c.keys_compared += keys;
    c.rows_visited += read;
}

#[cfg(debug_assertions)]
fn ordered_readers(index: &readers::Readers) -> BTreeMap<usize, BTreeSet<&str>> {
    index
        .cells()
        .map(|cell| (cell, index.ids(cell).collect()))
        .collect()
}
