//! One expansion of a fill for the places that differ only in which arm of its component they are.
//!
//! The fill's nodes, scope and providers are those of the call, so a later draw differs from the
//! first only in what stands around it. When that says nothing to the fill, the later draw holds
//! the lists of nodes of the first ([`crate::Nodes`]), with its names, tags and instances. Two
//! draws that one instance can show at the same time are never one, because a check can compare
//! the states of both. A later draw can be deeper, as in the arms of an `elif`, if the fill also
//! fits there. Lowering needs an instance for each place. It expands such a page again
//! ([`Expanded::repeats`]).
//!
//! In an expansion for the checks, a fill can also declare requests and tasks or take private IDs
//! ([`work`]).

use super::owned::{framed_row, keyed_mount};
use super::{arms::Places, Ctx, Expanded, Gate, Owner};
use crate::{Node, Span};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;
use work::{Lengths, Work};

pub(super) mod work;

/// The draws of one call's fill, by the slot's name.
pub(super) type Draws = RefCell<BTreeMap<Option<String>, Vec<Rc<Drawn>>>>;

/// The most draws of a fill that a later place is compared with. Arms with a link, a box and a
/// list around the fill need one each.
const DRAWS: usize = 4;

/// What an expansion reads of the place where it draws a fill.
#[derive(PartialEq)]
pub(super) struct Place {
    wrapper_parent: super::vnext::WrapperParent,
    flags: [bool; 11],
    /// The outlet arm around it, and whether the fill is directly in it.
    visit: Option<(String, u32, usize, bool)>,
    /// The owner of what the fill declares, if a request shares that owner.
    asks: Option<Owner>,
}

/// How much an expansion has of what a place can refuse or move.
#[derive(PartialEq)]
struct Placed([usize; 8]);

/// The first draw of a fill.
pub(super) struct Drawn {
    place: Place,
    /// The paths of the places that hold these nodes. Each two [`exclude`] each other.
    paths: RefCell<Vec<Path>>,
    depth: (u32, usize),
    /// [`Ctx::deepest`] in this draw.
    deepest: (u32, usize),
    /// [`Drawing::reads_parent`].
    reads_parent: bool,
    nodes: Vec<Node>,
    tags: u32,
    /// How many numbers of names came before this draw, whose own are `names` more.
    pub(super) named_from: u32,
    pub(super) names: u32,
    sites: usize,
    /// The instances that this draw made.
    pub(super) instances: Range<usize>,
    /// How often each instance stands in this draw. A fill drawn in it can hold the nodes, and so
    /// the instances, of a draw before it.
    pub(super) times: Vec<(usize, usize)>,
    /// [`Expanded::use_parents`] of the calls that these nodes retain.
    pub(super) use_parents: Vec<u32>,
    /// [`Drawing::states`].
    pub(super) states: bool,
    branches: Option<Box<super::counts::Branches>>,
    pub(super) copies: BTreeMap<Span, usize>,
    /// [`Drawing::scopes`].
    pub(super) scopes: BTreeSet<(u32, Span)>,
    /// [`Drawing::stands`].
    pub(super) stands: BTreeSet<(Span, Span)>,
    pub(super) work: Option<Box<Work>>,
}

/// A draw that later ones can repeat.
pub(super) struct Drawing {
    place: Place,
    pub(super) owner: Owner,
    /// Whether `owner` also owns a state that this draw declares.
    pub(super) states: bool,
    /// Whether a wrapper in this draw depends on the element around it.
    pub(super) reads_parent: bool,
    /// [`Ctx::deepest`] before this draw.
    deepest: (u32, usize),
    placed: Placed,
    work: Lengths,
    tags: u32,
    names: u32,
    sites: usize,
    /// The first instance that this draw makes.
    instance: usize,
    /// How often this draw repeats each instance before that one.
    older: BTreeMap<usize, usize>,
    /// The first call that it retains.
    call: usize,
    /// How many copies of each fill another such draw would add.
    copies: BTreeMap<Span, usize>,
    pub(super) branches: Option<Box<super::counts::Branches>>,
    /// The instances before this draw in whose scope it draws a fill, with that fill.
    scopes: BTreeSet<(u32, Span)>,
    /// Each span in this draw that stands for another, with that one.
    pub(super) stands: BTreeSet<(Span, Span)>,
}

/// The arms around a place, each with whether it is one of an `if` or a `match`.
type Path = Vec<(Owner, bool)>;

/// How many arms are around both places.
fn common(first: &Path, path: &Path) -> usize {
    let around = first.iter().zip(path).take_while(|(a, b)| a.0 == b.0);
    around.count()
}

/// Whether two places are in different arms of one region, with no list between it and them.
/// What a fill declares then stands in the same rows at both.
fn exclude(first: &Path, path: &Path) -> bool {
    let common = common(first, path);
    let (a, b) = (&first[common..], &path[common..]);
    let (Some((Owner::Arm { tag, .. }, _)), Some((Owner::Arm { tag: other, .. }, _))) =
        (a.first(), b.first())
    else {
        return false;
    };
    let chosen = a.iter().chain(b).all(|&(_, chosen)| chosen);
    tag == other && (a.len() == 1 && b.len() == 1 || chosen)
}

/// Count a draw in the draws around it. It is a copy in a repeated one, unless its own scope
/// begins there and this is the first draw in that scope.
pub(super) fn count(drawing: &mut [Drawing], instance: u32, span: Span, first: bool) {
    for draw in drawing {
        let older = (instance as usize) < draw.instance;
        if older {
            draw.scopes.insert((instance, span));
        }
        if !first || older {
            *draw.copies.entry(span).or_default() += 1;
        }
    }
}

impl Ctx<'_> {
    /// Whether a draw can hold the nodes of an earlier one in this expansion.
    pub(super) fn repeats_fill(&self, name: &str) -> bool {
        self.mode.places() != Places::Own && self.parts_fill(name)
    }

    /// What owns a state that is declared here.
    pub(super) fn owner(&self) -> Owner {
        self.arms.last().copied().unwrap_or(Owner::Instance)
    }

    pub(super) fn place(&self) -> Place {
        let owner = self.owner();
        Place {
            wrapper_parent: self.wrapper_parent,
            flags: [
                self.in_element,
                self.popover_child,
                self.first_root,
                self.tabs,
                self.virtual_panel,
                self.row_blocked,
                self.row.is_some(),
                self.gates.is_empty(),
                self.fixed_panel(),
                keyed_mount(self),
                framed_row(self),
            ],
            visit: self.route_entry.as_ref().map(|visit| {
                let direct = visit.depth == self.gates.len();
                let entry = visit.entry.clone();
                (entry, visit.parent_instance, visit.depth, direct)
            }),
            asks: self.asks().then_some(owner),
        }
    }

    /// [`Self::place`] for a component that asks nothing of the visit around it.
    pub(super) fn place_of_call(&self) -> Place {
        Place {
            visit: None,
            ..self.place()
        }
    }

    /// Whether a request has the owner of what is declared here.
    pub(super) fn asks(&self) -> bool {
        let owner = self.owner();
        self.requests.values().any(|&(of, _)| of == owner)
    }

    fn path_of_arms(&self) -> Path {
        let chosen = |gate: &Gate| matches!(gate, Gate::Shown(_) | Gate::Option);
        let arms = self.arms.iter().zip(&self.gates);
        arms.map(|(&arm, gate)| (arm, chosen(gate))).collect()
    }

    /// Two rows can show both places. Give what the first declares to the region around
    /// both that tells their rows apart, once the second has taken its nodes.
    fn own_between(&mut self, drawn: &Drawn, at: usize) {
        let first = &drawn.paths.borrow()[0];
        let between = first[at].0;
        let deeper = &first[at + 1..];
        let owns = |owner: &Owner| deeper.iter().any(|(arm, _)| arm == owner);
        let made = |at: u32| drawn.instances.contains(&(at as usize));
        let states =
            (self.extra_states).partition_point(|&(.., at)| (at as usize) < drawn.instances.start);
        for (_, owner, _) in (self.extra_states[states..].iter_mut())
            .take_while(|(.., at)| made(*at))
            .filter(|(_, owner, _)| owns(owner))
        {
            *owner = between;
        }
        if drawn.work.is_some() {
            let requests = self.requests.values_mut();
            for (owner, _) in requests.filter(|(owner, at)| made(*at) && owns(owner)) {
                *owner = between;
            }
        }
        if let (true, Owner::Arm { tag, .. }) = (drawn.states, between) {
            self.shared.regions.insert(tag);
        }
    }

    /// The calls and sites around the deepest node of `drawn` if it is drawn here, or `None` if
    /// that passes a limit on nesting.
    fn deepest_of(&self, drawn: &Drawn) -> Option<(u32, usize)> {
        let calls = drawn.deepest.0 - drawn.depth.0 + self.depth;
        let sites = drawn.deepest.1 - drawn.depth.1 + self.site_depth;
        (calls <= super::MAX_CALL_DEPTH && sites <= super::MAX_SITE_DEPTH).then_some((calls, sites))
    }

    /// Note a node below so many calls and sites, which count the node if it is a site.
    pub(super) fn reach_depth(&mut self, (calls, sites): (u32, usize)) {
        let (most_calls, most_sites) = self.deepest;
        self.deepest = (most_calls.max(calls), most_sites.max(sites));
    }

    /// Note that what is expanded here depends on the element around it.
    pub(super) fn read_parent(&mut self) {
        for draw in &mut self.drawing {
            draw.reads_parent = true;
        }
    }

    fn placed(&self) -> Placed {
        let writes = if self.mode.places() == Places::Sources {
            self.extra_states.len() + self.extra_actions.len()
        } else {
            0
        };
        Placed([
            self.visits.len() + writes,
            self.visit_tasks.len(),
            self.task_frames.len(),
            self.errors.len(),
            self.refused,
            self.missing_injects.len(),
            self.shown.len(),
            self.bodies.len(),
        ])
    }

    /// Draw a fill as one of `draws` did, unless this place differs for it.
    #[inline(never)]
    pub(super) fn repeat(
        &mut self,
        draws: &Draws,
        slot: &Option<String>,
        out: &mut Vec<Node>,
    ) -> bool {
        let draws = draws.borrow();
        let mut draws = draws.get(slot).into_iter().flatten();
        draws.any(|drawn| self.repeat_draw(drawn, out))
    }

    fn repeat_draw(&mut self, drawn: &Drawn, out: &mut Vec<Node>) -> bool {
        let mut place = self.place();
        if !drawn.reads_parent {
            place.wrapper_parent = drawn.place.wrapper_parent;
        }
        if place != drawn.place {
            return false;
        }
        let path = self.path_of_arms();
        let paths = drawn.paths.borrow();
        if !paths.iter().all(|p| exclude(p, &path)) {
            return false;
        }
        let first = &paths[0];
        let at = common(first, &path);
        let move_owner = first.len() > at + 1 && first[..at].iter().any(|&(_, chosen)| !chosen);
        drop(paths);
        // An earlier draw can own part of the fill. Its owner must stay where it is.
        if (move_owner && drawn.times.len() != drawn.instances.len())
            || !self.works_alike(drawn, at)
        {
            return false;
        }
        let Some(held) = self.hold(drawn, &drawn.copies, &[], out) else {
            return false;
        };
        if held {
            if move_owner {
                self.own_between(drawn, at);
            }
            drawn.paths.borrow_mut().push(path);
            self.hold_work(drawn);
            self.times.resize(self.instances.len(), 1);
            for &(at, more) in &drawn.times {
                self.times[at] += more;
                for draw in self.drawing.iter_mut().filter(|draw| at < draw.instance) {
                    *draw.older.entry(at).or_default() += more;
                }
            }
            self.use_parents.extend_from_slice(&drawn.use_parents);
            self.stand_in(drawn.stands.iter().copied());
            if self.sites >= self.count_at {
                self.count(self.instances[self.instance as usize].call);
            }
        }
        true
    }

    /// Take the nodes of `drawn`, and count what another expansion of them would. `None` if that
    /// passes a limit: the page is expanded further, so that it stops where it would without
    /// this. `false` if the page was refused. Each of `scopes` is a fill with the instance that
    /// wrote it, and what `copies` has of it includes a first draw there.
    pub(super) fn hold(
        &mut self,
        drawn: &Drawn,
        copies: &BTreeMap<Span, usize>,
        scopes: &[(u32, Span)],
        out: &mut Vec<Node>,
    ) -> Option<bool> {
        let deepest = self.deepest_of(drawn)?;
        if self.copies.passes(copies) {
            return None;
        }
        let ahead = self.sites <= super::ahead::LOOK_AHEAD
            && self.sites + drawn.sites > super::ahead::LOOK_AHEAD;
        if ahead && self.look_ahead() {
            return Some(false);
        }
        self.reach_depth(deepest);
        if drawn.reads_parent {
            self.read_parent();
        }
        if let Some(branches) = &drawn.branches {
            for (&key, branch) in branches.iter() {
                self.add_branch(key, branch);
            }
        }
        self.copies.add(copies);
        for draw in &mut self.drawing {
            for (&span, copies) in copies {
                *draw.copies.entry(span).or_default() += copies;
            }
        }
        for &(instance, span) in scopes {
            let first = self.copies.begin(instance, span);
            for draw in &mut self.drawing {
                if (instance as usize) < draw.instance {
                    draw.scopes.insert((instance, span));
                } else if first {
                    *draw.copies.entry(span).or_default() -= 1;
                }
            }
        }
        self.repeats = true;
        self.sites += drawn.sites;
        self.repeated += drawn.sites;
        self.next_tag += drawn.tags;
        *self.counter += drawn.names;
        out.extend_from_slice(&drawn.nodes);
        Some(true)
    }

    #[inline(never)]
    pub(super) fn begin_draw(&mut self) {
        let here = (self.depth, self.site_depth);
        let drawing = Drawing {
            reads_parent: false,
            deepest: std::mem::replace(&mut self.deepest, here),
            place: self.place(),
            owner: self.owner(),
            states: false,
            placed: self.placed(),
            work: self.lengths(),
            tags: self.next_tag,
            names: *self.counter,
            sites: self.sites,
            instance: self.instances.len(),
            older: BTreeMap::new(),
            call: self.use_parents.len(),
            copies: BTreeMap::new(),
            branches: None,
            scopes: BTreeSet::new(),
            stands: BTreeSet::new(),
        };
        self.drawing.push(drawing);
    }

    /// Leave out the draws that began since `before` of them had.
    pub(super) fn drop_draws(&mut self, before: usize) {
        for draw in self.drawing.split_off(before) {
            self.reach_depth(draw.deepest);
        }
    }

    /// The draw that [`Self::begin_draw`] began, if another place can repeat it.
    #[inline(never)]
    pub(super) fn end_draw(&mut self, nodes: &[Node]) -> Option<Rc<Drawn>> {
        let draw = self.drawing.pop().expect("a draw began");
        let deepest = self.deepest;
        self.reach_depth(draw.deepest);
        if self.copies.over || draw.placed != self.placed() {
            return None;
        }
        let work = self.work_since(draw.work);
        if work.is_some() && !self.shares_work() {
            return None;
        }
        self.times.resize(self.instances.len(), 1);
        let instances = draw.instance..self.instances.len();
        let own = instances.clone().map(|at| (at, self.times[at]));
        Some(Rc::new(Drawn {
            place: draw.place,
            paths: RefCell::new(vec![self.path_of_arms()]),
            depth: (self.depth, self.site_depth),
            deepest,
            reads_parent: draw.reads_parent,
            nodes: nodes.to_vec(),
            tags: self.next_tag - draw.tags,
            named_from: draw.names,
            names: *self.counter - draw.names,
            sites: self.sites - draw.sites,
            instances,
            times: draw.older.into_iter().chain(own).collect(),
            use_parents: self.use_parents[draw.call..].to_vec(),
            states: draw.states,
            copies: draw.copies,
            branches: draw.branches,
            scopes: draw.scopes,
            stands: draw.stands,
            work,
        }))
    }

    /// Keep `drawn` for the later places of its slot.
    pub(super) fn keep_draw(draws: &Draws, slot: Option<String>, drawn: Rc<Drawn>) {
        let mut draws = draws.borrow_mut();
        let kept = draws.entry(slot).or_default();
        if kept.len() == DRAWS {
            kept.remove(0);
        }
        kept.push(drawn);
    }
}

/// The most thunks that an expansion for the checks keeps. Each holds its expression with every
/// argument and derived value written out, so in a large page they can take as much memory as
/// the view.
const CHECKED_THUNKS: usize = 4_096;

impl Ctx<'_> {
    /// Whether to record another thunk ([`Expanded::thunks_left_out`]).
    pub(super) fn records_thunks(&mut self) -> bool {
        if self.mode.places() == Places::Sources {
            return false;
        }
        if self.mode.places() == Places::Checked && self.thunks.len() >= CHECKED_THUNKS {
            self.thunks = Vec::new();
            self.thunks_left_out = true;
        }
        !self.thunks_left_out
    }
}

impl Expanded {
    /// Whether lowering has to expand the page again: places share nodes, or thunks are missing.
    pub fn for_checks(&self) -> bool {
        self.repeats || self.thunks_left_out
    }

    /// Give each outlet of a settled layout its own nodes after the checks, as a full expansion
    /// does. Lowering can then read this one. A page that [`Self::repeats`] is expanded again.
    pub fn own_layouts(&mut self) {
        fn own(nodes: &mut [Node]) {
            for node in nodes {
                for list in node.child_lists_mut() {
                    own(list);
                }
            }
        }
        if std::mem::take(&mut self.settled_layouts) && !self.repeats {
            own(&mut self.root.view);
        }
    }

    /// At how many places instance `at` stands.
    pub fn times(&self, at: usize) -> usize {
        self.times.get(at).copied().unwrap_or(1)
    }
}
