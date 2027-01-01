//! Local safe-area lengths settle against the same frames the host receives (LLP 1245.000 S3).
use super::*;
use crate::convert::{contains_fixed, POSITION};
use exact_core::{
    layout_seam::{driver::PaddingPath, OwnerBlock},
    style_ir::StyleValue,
};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct PaneQuery {
    pub size: [Option<i32>; 2],
    pub minimum_margins: Option<[i32; 3]>,
    pub grouped_margin: u8,
    pub bar: [i32; 2],
    /// What the readable guide of the list takes from the left and right of its rows.
    pub readable: [i32; 2],
}

/// What a box's nearest controller leaves it of the controller's side margins.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Margins {
    #[default]
    Unread,
    /// The host reports no margins.
    Absent,
    /// Right and left, in layout units.
    Sides([i32; 2]),
}

/// After this many passes, a page that started with insets starts again from none, so that what it
/// showed before does not count. After as many again, a box takes what its steps lead to.
pub(super) const MEASURED_PASSES: usize = 8;
/// From this pass on, a length that still grows takes all that it can have, which no layout
/// changes. So each does it once at most, and a turn ends.
pub(super) const LAST_STEPS: usize = 12;
/// A page in which one length after another does it shows what it has after this many passes.
pub(super) const MOST_PASSES: usize = 32;

type Regions = [[i32; 4]; 5];

#[derive(Clone, Default, PartialEq)]
pub(super) struct Depths {
    pub insets: [i32; 5],
    /// What the insets and margins of the box read: for an absolute box, the overlap of its
    /// containing block, because its own overlap changes as it moves.
    pub place: [i32; 5],
    /// These two for padding, and for what `place` is for.
    pub regions: Option<Rc<[Regions; 2]>>,
    pub margins: [Margins; 2],
    /// Where these are more than the box measures with them. Only a change of this starts the
    /// evaluation again.
    seen: Option<Rc<Seen>>,
}

#[derive(PartialEq)]
struct Seen {
    measured: Depths,
    /// All that the box can have. Without it and the place, a box that its inset keeps out of
    /// the band would not notice that the band is gone, or that something else moved it.
    whole: Depths,
    place: [i64; 4],
}

impl Depths {
    /// What a box that reads the same has before anything is measured.
    pub(super) fn unmeasured(&self) -> Self {
        Self {
            regions: self.regions.is_some().then(Default::default),
            margins: self.margins.map(|margins| match margins {
                Margins::Unread => Margins::Unread,
                _ => Margins::Absent,
            }),
            ..Self::default()
        }
    }

    fn lengths(&mut self) -> impl Iterator<Item = &mut i32> {
        let regions = self.regions.as_mut().map(|r| Rc::make_mut(r));
        let sides = self.margins.iter_mut().flat_map(|margins| match margins {
            Margins::Sides(sides) => &mut sides[..],
            _ => &mut [],
        });
        let insets = self.insets.iter_mut().chain(&mut self.place);
        insets
            .chain(regions.into_iter().flatten().flatten().flatten())
            .chain(sides)
    }

    /// What the box takes after `pass`, in which it had `used` and measured these. Before the limit
    /// only even steps count, and at the limit all steps. After that no length gets smaller, so that
    /// the layout settles.
    fn settle(&mut self, pass: usize, [first, before, used, whole]: [&mut Self; 4]) {
        let known = first.lengths().zip(before.lengths());
        let known = known.zip(used.lengths()).zip(whole.lengths());
        for (length, (((first, before), used), whole)) in self.lengths().zip(known) {
            let steps = [*before - *first, *used - *before, *length - *used];
            let [first, last, step] = steps.map(i64::from);
            let smaller = last * step >= 0 && step.abs() < last.abs();
            // Rounding changes each step by up to 1 unit. Where the steps hardly get smaller, that
            // hides their end, which can then be far off.
            let even = (first * step - last * last).abs() <= 4 * first.abs()
                && 8 * step.abs() <= 5 * last.abs();
            *length = if smaller && (pass == MEASURED_PASSES || pass < MEASURED_PASSES && even) {
                let end = i64::from(*used) + step * last / (last - step);
                end.clamp(0, i64::from(*whole)) as i32
            } else if pass < MEASURED_PASSES {
                *length
            } else if pass > MEASURED_PASSES || last * step < 0 {
                let all = step > 0 && pass >= LAST_STEPS;
                (*used).max(*length).max(if all { *whole } else { 0 })
            } else if last == 0 || step.abs() < 16 {
                // One step, or steps too small and rounded to tell more.
                *length
            } else if step > 0 {
                *whole
            } else {
                0
            };
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Observations {
    #[cfg(exact_native_slots)]
    pub(super) slot_heights: BTreeMap<SlotId, LayoutUnit>,
    expansions: BTreeMap<SlotId, Expansion>,
    // The horizontal distance each list has already cleared, capped at the usable margin.
    card_ports: BTreeMap<SlotId, [i32; 2]>,
    // Each list with rows of a readable width, and what its guide takes beside its own padding.
    readable_lists: BTreeMap<SlotId, [i32; 2]>,
    padding: BTreeMap<SlotId, [Option<i32>; 4]>,
    pub(super) containers: BTreeMap<SlotId, (i32, Option<i32>)>,
    pub(super) queries: BTreeMap<SlotId, PaneQuery>,
    pub(super) owners: BTreeMap<SlotId, OwnerBlock>,
    pub(super) readers: BTreeMap<SlotId, Depths>,
    pub(super) views: BTreeMap<SlotId, ViewRegions>,
    #[cfg(exact_view_that_fits)]
    pub(super) versions: crate::versions::Versions,
}

// An ancestor scroll port stops the walk. A path to the document keeps
// only its offset, since the reading slot determines which regions to use.
#[derive(Default)]
struct AllocationCache<'a> {
    ancestors: HashMap<SlotId, Option<(Option<&'a OwnerBlock>, i64, i64)>>,
    chain: Vec<(SlotId, LayoutPoint)>,
    cache_ancestors: bool,
}

impl Observations {
    pub(crate) fn affects(&self, id: SlotId) -> bool {
        #[cfg(exact_view_that_fits)]
        if self.versions.affects(id) {
            return true;
        }
        self.expansions.contains_key(&id)
            || self.queries.contains_key(&id)
            || self.readers.contains_key(&id)
            || self.views.contains_key(&id)
    }

    // Ask the host for the guide of each list here, and of no other.
    #[cfg(exact_pane_queries)]
    fn read_guides(&mut self, lists: BTreeMap<SlotId, [i32; 2]>) {
        self.views.retain(|slot, view| {
            view.reads_guide = lists.contains_key(slot);
            view.guide = view.guide.filter(|_| view.reads_guide);
            view.reads_guide || view.edges != 0
        });
        for &list in lists.keys() {
            self.views.entry(list).or_default().reads_guide = true;
        }
        self.readable_lists = lists;
    }
}

impl CoreLayoutDriver {
    /// The list whose readable width this node keeps to. The scroll of a row's swipe moves sideways
    /// alone, so the row looks past it.
    #[cfg(exact_pane_queries)]
    fn readable_list<'a>(&'a self, mut node: &'a NodeMeta) -> Option<SlotId> {
        if !node.style.reads_list_margins() {
            return None;
        }
        loop {
            let id = node.parent.filter(|_| !node.kind.is_top_layer())?;
            node = self.nodes.find(&slot_key(id))?;
            let sideways = node.style.overflow[1] == 1;
            if node.kind.is_scroll() && !sideways {
                return Some(id);
            }
        }
    }

    pub(super) fn record_padding(&mut self, slot: SlotId, limits: [Option<i32>; 4]) {
        let previous = self
            .observations
            .as_ref()
            .and_then(|s| s.padding.get(&slot))
            .copied();
        if previous.unwrap_or_default() == limits {
            return;
        }
        let state = Rc::make_mut(self.observations.get_or_insert_with(Default::default));
        if limits == [None; 4] {
            state.padding.remove(&slot);
        } else {
            state.padding.insert(slot, limits);
        }
    }

    pub(super) fn settled_padding(&self, slot: SlotId) -> Option<([i32; 4], [Option<i32>; 4])> {
        let key = self.nodes.find(&slot_key(slot))?.key?;
        let fragment = self.job.accepted_fragment(key)?;
        let p = self.job.arena().with(fragment, |f| f.padding);
        let used = [p.top, p.right, p.bottom, p.left].map(|v| v.raw().max(0));
        let limits = self
            .observations
            .as_ref()
            .and_then(|s| s.padding.get(&slot))
            .copied()
            .unwrap_or_default();
        Some((used, limits))
    }

    pub(super) fn observe_query(&mut self, slot: SlotId) {
        let state = self.observations.get_or_insert_with(Default::default);
        if !state.queries.contains_key(&slot) {
            Rc::make_mut(state)
                .queries
                .insert(slot, PaneQuery::default());
        }
    }

    // A header projected into the native bar is absent from the content hierarchy.
    #[cfg(exact_pane_queries)]
    fn first_content_child(&self, node: &NodeMeta) -> bool {
        let tree = self.job.tree();
        match node.key.and_then(|key| tree.child_index(key)) {
            Some(0) => true,
            Some(1) if !self.covered.is_empty() => node
                .parent
                .and_then(|parent| self.key_of(parent))
                .and_then(|parent| tree.children(parent).first())
                .and_then(|first| self.key_to_slot.find(first))
                .is_some_and(|first| self.covered.contains(first)),
            _ => false,
        }
    }

    #[cfg(exact_pane_queries)]
    fn compact_padding(node: &NodeMeta) -> bool {
        matches!(
            node.style.padding[0],
            exact_core::style_ir::StyleValue::ControllerMargin(_)
        )
    }

    // Pane constraints are fixed before layout. A fitted axis reads the
    // next fixed ancestor, even through an intervening scroll view.
    #[cfg(exact_pane_queries)]
    pub(super) async fn refresh_queries(
        &mut self,
        slices: &LayoutCheckpoints,
    ) -> Result<(), CoreFault> {
        let Some(state) = self.observations.as_ref().filter(|s| {
            !s.queries.is_empty() || !s.card_ports.is_empty() || !s.readable_lists.is_empty()
        }) else {
            return Ok(());
        };
        let mut changed = Vec::new();
        let cache_ancestors = state.queries.len() > 1;
        let mut cache = HashMap::<SlotId, _>::default();
        let mut ports = BTreeMap::new();
        let mut lists = BTreeMap::new();
        let mut chain = Vec::new();
        for (&slot, &old) in &state.queries {
            slices.charge().await;
            let mut query = PaneQuery::default();
            let mut port = None;
            let mut local = None;
            let mut first = false;
            let mut opening = None;
            if !state.containers.is_empty() {
                let mut inline = [(slot, None); 16];
                let mut len = 0usize;
                let mut at = Some(slot);
                while let Some(id) = at {
                    slices.charge().await;
                    if let Some(&known) = cache.get(&id) {
                        (query, port, local, first, opening) = known;
                        break;
                    }
                    let declared = state.containers.get(&id).copied();
                    if chain.is_empty() && len < inline.len() {
                        inline[len] = (id, declared);
                        len += 1;
                    } else {
                        chain.push((id, declared));
                    }
                    if matches!(declared, Some((_, Some(_)))) {
                        break;
                    }
                    at = self.nodes.find(&slot_key(id)).and_then(|m| m.parent);
                }
                // Cache only this pass. Reparenting and withdrawal need no invalidation.
                while let Some((id, declared)) = chain.pop().or_else(|| {
                    len = len.checked_sub(1)?;
                    Some(inline[len])
                }) {
                    slices.charge().await;
                    if let Some((w, h)) = declared {
                        query.size = [Some(w), h.or(query.size[1])];
                        // Only a fitted height can inherit through a nearer pane.
                        let owner = state.owners.get(&id);
                        query.minimum_margins = owner.and_then(|o| {
                            o.minimum_margins
                                .map(|[l, r]| [l, r, OwnerBlock::GROUPED_GAP])
                        });
                        opening = None;
                        local = owner.filter(|o| o.minimum_margins.is_some());
                        first = local
                            .is_some_and(|o| o.first_section_top == 0 && o.title_scroll.is_none());
                        port = None;
                        query.bar = owner.map_or([0; 2], |o| o.bar);
                    }
                    if let Some(owner) = local {
                        let node = self.nodes.find(&slot_key(id)).ok_or(CoreFault::StaleSlot)?;
                        if first && declared.is_none() {
                            first = self.first_content_child(node);
                        }
                        if node.kind.is_scroll() {
                            // Repeated sections share a style. Only the first one in layout
                            // can take the opening gap, even after a keyed insertion.
                            opening = None;
                            let top = owner.section_top(id, first);
                            if top != OwnerBlock::GROUPED_GAP {
                                let tree = self.job.tree();
                                let key = node.key.ok_or(CoreFault::StaleSlot)?;
                                let mut section = None;
                                for &child in tree.children(key) {
                                    if tree.style(child).display != Display::None {
                                        section = self.key_to_slot.find(&child).copied();
                                        break;
                                    }
                                    slices.charge().await;
                                }
                                opening = Some((id, section, top));
                            }
                            first = false;
                            port = owner.grouped_card_floor.map(|_| id);
                        }
                    }
                    if cache_ancestors {
                        cache.insert(id, (query, port, local, first, opening));
                    }
                }
            }
            let node = self.nodes.find(&slot_key(slot));
            if let (Some((list, section, top)), Some(margins)) =
                (opening, &mut query.minimum_margins)
            {
                // A window wraps each section in one row. A leading spacer
                // consumes the opening position when the first row is absent.
                let parent = node.and_then(|n| n.parent);
                if list == slot || section.is_some_and(|s| s == slot || parent == Some(s)) {
                    margins[2] = top;
                }
            }
            // The list contributes to the opening only when the first card
            // takes compact padding. An authored margin replaces both parts.
            if let Some(list) = node.filter(|n| n.kind.is_scroll() && Self::compact_padding(n)) {
                let tree = self.job.tree();
                let key = list.key.ok_or(CoreFault::StaleSlot)?;
                for &child in tree.children(key) {
                    slices.charge().await;
                    if tree.style(child).display == Display::None {
                        continue;
                    }
                    // Skip empty spacers. Windowed sections have the same
                    // fixed margin, so any mounted slot gives the answer.
                    let Some(inner) = tree.children(child).first() else {
                        continue;
                    };
                    let compact = [child, *inner].into_iter().any(|key| {
                        self.key_to_slot
                            .find(&key)
                            .and_then(|s| self.nodes.find(&slot_key(*s)))
                            .is_some_and(|n| Self::compact_padding(n))
                    });
                    if !compact {
                        query.minimum_margins.get_or_insert([0; 3])[2] = 0;
                    }
                    break;
                }
            }
            if let (Some(list), Some([left, right, top])) = (port, query.minimum_margins) {
                if node.is_some_and(|m| m.style.reads_controller_margins()) {
                    let [l, r] = state.card_ports.get(&list).copied().unwrap_or_default();
                    ports.insert(list, [l, r]);
                    query.minimum_margins = Some([(left - l).max(0), (right - r).max(0), top]);
                }
            }
            if let Some(list) = node.and_then(|n| self.readable_list(n)) {
                let taken = state.readable_lists.get(&list).copied().unwrap_or_default();
                lists.insert(list, taken);
                query.readable = taken;
            }
            if query.minimum_margins.is_none()
                && node.is_some_and(|n| n.style.reads_controller_margins())
            {
                query.grouped_margin = self.env.as_ref().map_or(0, |env| env.grouped_margin);
            }
            if query != old {
                changed.push((slot, query));
            }
        }
        drop(cache);
        if state.card_ports != ports || state.readable_lists != lists {
            let state = Rc::make_mut(self.observations.as_mut().unwrap());
            state.card_ports = ports;
            state.read_guides(lists);
        }
        for (id, query) in changed {
            slices.charge().await;
            Rc::make_mut(self.observations.as_mut().unwrap())
                .queries
                .insert(id, query);
            self.restyle_slot(id)?;
        }
        Ok(())
    }

    pub(super) fn record_owner(
        &mut self,
        id: SlotId,
        owner: Option<OwnerBlock>,
        container: Option<(i32, Option<i32>)>,
    ) {
        if self
            .observations
            .as_ref()
            .map_or(owner.is_none() && container.is_none(), |s| {
                s.containers.get(&id).copied() == container && s.owners.get(&id).copied() == owner
            })
        {
            return;
        }
        let state = Rc::make_mut(self.observations.get_or_insert_with(Default::default));
        if let Some(size) = container {
            state.containers.insert(id, size);
        } else {
            state.containers.remove(&id);
        }
        // An unchanged height expression can acquire a new percentage basis.
        if cfg!(exact_pane_queries)
            && owner.is_some_and(|o| o.minimum_margins.is_some())
            && self
                .nodes
                .find(&slot_key(id))
                .is_some_and(|m| m.style.height.math_input().is_some())
        {
            state.queries.entry(id).or_default();
        }
        let changed_space = match owner {
            Some(r) => state.owners.insert(id, r).is_none(),
            None => state.owners.remove(&id).is_some(),
        };
        // The layers in the page are published from its place, which changes with the controller.
        self.refixed |= changed_space;
        if let Some(meta) = self
            .nodes
            .find(&slot_key(id))
            .filter(|m| m.kind.is_top_layer())
        {
            if let Some(viewport) = meta.viewport() {
                let size = self.dialog_size(id, meta.root_space().unwrap_or_default());
                self.resize_viewport(viewport, size);
            }
            self.releafed.push(id);
        } else if changed_space || cfg!(exact_view_that_fits) {
            // Also for a hidden version, whose insets move no box.
            self.releafed.push(id);
        }
    }

    pub(super) fn restyle_reader(
        &mut self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) -> Result<(Rc<ComputedStyle>, Rc<BoxStyle>), CoreFault> {
        let state = self.observations.as_deref();
        let read = state.is_some_and(|s| s.readers.contains_key(&id));
        let views = state.is_some_and(|s| s.views.contains_key(&id));
        if views {
            let views = &mut Rc::make_mut(self.observations.as_mut().unwrap()).views;
            views.get_mut(&id).unwrap().edges = 0;
        }
        self.reads_insets = false;
        let result = self.styled_for(id, kind, style)?;
        if views {
            let views = &mut Rc::make_mut(self.observations.as_mut().unwrap()).views;
            let reader = views.get_mut(&id).unwrap();
            reader.measured_edges &= reader.edges;
            if reader.edges == 0 && !reader.reads_guide {
                views.remove(&id);
            } else if reader.measured_edges == 0 {
                reader.measured = None;
            }
        }
        // Still measured, it would put off what the boxes inside it measure. A hidden box has not
        // solved its lengths.
        if read && !self.reads_insets && result.1.display != Display::None {
            let state = self.observations.as_mut().unwrap();
            Rc::make_mut(state).readers.remove(&id);
        }
        Ok(result)
    }

    pub(super) fn record_view_regions(&mut self, id: SlotId, report: ViewReport) {
        let Some(state) = self.observations.as_mut() else {
            return;
        };
        if let Some(reader) = Rc::make_mut(state).views.get_mut(&id) {
            reader.generation = report.generation;
            reader.guide = report.guide.filter(|_| reader.reads_guide);
            reader.measured_edges = reader.edges & report.edges;
            let bands = report.bands.filter(|_| reader.measured_edges != 0);
            if reader.measured.as_deref() != bands.as_ref() {
                reader.measured = bands.map(Rc::new);
            }
        }
    }

    pub(super) fn observe_reader(
        &mut self,
        slot: SlotId,
        regional: bool,
        view_edges: u16,
        margins: bool,
    ) {
        self.reads_insets = true;
        let state = self.observations.get_or_insert_with(Default::default);
        let observed = state.views.get(&slot).map_or(0, |v| v.edges);
        if view_edges & !observed != 0 {
            Rc::make_mut(state).views.entry(slot).or_default().edges |= view_edges;
        }
        if state.readers.get(&slot).is_some_and(|r| {
            (!regional || r.regions.is_some()) && (!margins || r.margins[0] != Margins::Unread)
        }) {
            return;
        }
        let reader = Rc::make_mut(state).readers.entry(slot).or_default();
        if regional && reader.regions.is_none() {
            reader.regions = Some(Default::default());
        }
        if margins && reader.margins[0] == Margins::Unread {
            reader.margins = [Margins::Absent; 2];
        }
    }

    /// What reaches this box of the side margins of its controller. A
    /// vertical scroll moves neither side. In a horizontal one a page as wide
    /// as the scroll view shows between the view's own sides. Any other box
    /// there has no fixed place and gets nothing. With `full`, what a box between the sides of
    /// the controller gets. The sides measured are `by` inside those of the box.
    fn container_margins(
        &self,
        state: &Observations,
        slot: SlotId,
        full: bool,
        by: [i64; 2],
    ) -> Margins {
        let mut id = slot;
        let mut gaps = Some(by);
        // Each box since the last horizontal scroll view: its width, and the
        // gaps from its left and right sides to the reading box.
        let mut path = Vec::new();
        #[cfg(exact_mac_margins)]
        let mut pane = None;
        let regions = loop {
            let Some(meta) = self.nodes.find(&slot_key(id)) else {
                return Margins::Absent;
            };
            let width = i64::from(meta.size.width.raw());
            if let Some((left, port)) = meta.sideways().filter(|_| id != slot) {
                // A row around several pages can be as wide as one, and does not hold the others.
                let holds =
                    |gaps: Option<[i64; 2]>| gaps.filter(|g| g[0] >= by[0] && g[1] >= by[1]);
                let mut pages = path.iter().rev().filter(|(width, _)| *width == port);
                let page = pages.find_map(|&(_, gaps)| holds(gaps));
                gaps = page.map(|[l, r]| [l + left, r + width - left - port]);
                path.clear();
            }
            path.push((width, gaps));
            let owner = state.owners.get(&id);
            let parent = meta
                .parent
                .filter(|_| owner.is_none() && !meta.kind.is_top_layer());
            let outer = parent.and_then(|parent| self.nodes.find(&slot_key(parent)));
            // AppKit places split pages directly in the outlet. Keep the gaps
            // inside the nearest page as well as the gaps to the window.
            #[cfg(exact_mac_margins)]
            if pane.is_none()
                && owner.is_none()
                && state.containers.contains_key(&id)
                && !outer.is_some_and(|parent| parent.kind == LayoutKind::NativeView)
            {
                pane = gaps;
            }
            let whole = match (owner, outer) {
                (Some(owner), _) => owner.size.width,
                (None, Some(outer)) => outer.size.width.raw(),
                (None, None) => self.viewport_space.width,
            };
            let x = i64::from(self.placed_box_offset(id, meta).x.raw());
            let rest = i64::from(whole) - x - width;
            gaps = gaps.map(|[left, right]| [left + x, right + rest]);
            if full {
                gaps = Some([0; 2]);
            }
            #[cfg(exact_mac_margins)]
            if parent.is_none() {
                if let Some([left, right]) = self.env.as_ref().and_then(|env| env.mac_margins) {
                    let [_, r, _, l] = owner.map_or(self.safe_area, |o| o.band);
                    let Some([x, end]) = gaps else {
                        return Margins::Sides([0; 2]);
                    };
                    let [local, trailing] = pane.unwrap_or([x, end]);
                    // The guide starts inside the pane's safe area. Only the
                    // part of the window's band that reaches the pane counts.
                    let remaining = |margin: i32, safe: i32, total: i64, inner: i64| {
                        let covered = (i64::from(safe) - (total - inner).max(0)).max(0);
                        (covered + i64::from(margin) - inner.max(0)).clamp(0, i64::from(i32::MAX))
                            as i32
                    };
                    return Margins::Sides([
                        remaining(right, r, end, trailing),
                        remaining(left, l, x, local),
                    ]);
                }
            }
            match (parent, owner) {
                (Some(parent), _) => id = parent,
                (None, Some(owner)) => break owner.regions,
                (None, None) => break self.env.as_ref().and_then(|env| env.regions.units()),
            }
        };
        let Some([_, right, _, left]) = regions.map(|regions| regions[1]) else {
            return Margins::Absent;
        };
        let reach = |margin: i32, gap: i64| (i64::from(margin) - gap.max(0)).max(0) as i32;
        Margins::Sides(gaps.map_or([0; 2], |[l, r]| [reach(right, r), reach(left, l)]))
    }

    pub(super) fn forget_observations(&mut self, slot: SlotId) {
        let Some(state) = self.observations.as_mut() else {
            return;
        };
        #[cfg(exact_native_slots)]
        if state.slot_heights.contains_key(&slot) {
            Rc::make_mut(state).slot_heights.remove(&slot);
        }
        if !(state.affects(slot)
            || state.containers.contains_key(&slot)
            || state.owners.contains_key(&slot)
            || state.padding.contains_key(&slot))
        {
            return;
        }
        let state = Rc::make_mut(state);
        state.containers.remove(&slot);
        state.queries.remove(&slot);
        state.card_ports.remove(&slot);
        state.readable_lists.remove(&slot);
        state.owners.remove(&slot);
        state.expansions.remove(&slot);
        state.padding.remove(&slot);
        state.readers.remove(&slot);
        state.views.remove(&slot);
        #[cfg(exact_view_that_fits)]
        state.versions.forget(slot);
    }

    fn changed_depth(
        &self,
        state: &Observations,
        slot: SlotId,
        alloc: Option<(OwnerBlock, i64, i64)>,
        local_box: Option<(OwnerBlock, i64, i64)>,
        most: [i32; 4],
        pass: usize,
        before: &mut BTreeMap<(SlotId, usize), Depths>,
    ) -> Option<(Depths, Option<Depths>)> {
        let old = state.readers.get(&slot)?;
        let node = self.nodes.find(&slot_key(slot))?;
        if !node.participates {
            return None;
        }
        let w = i64::from(node.size.width.raw());
        let h = i64::from(node.size.height.raw());
        let keyboard = self
            .env
            .as_ref()
            .map_or(0., |env| (env.keyboard_height - env.keyboard_gap).max(0.));
        let keyboard = alloc.map_or(0, |(owner, ..)| {
            let document = (f64::from(keyboard) * 64. + 0.5) as i32;
            owner.keyboard.unwrap_or(document)
        });
        let depths = |[left, top, w, h]: [i64; 4]| {
            let mut depths = [0; 5];
            if let Some((owner, _, y)) = alloc {
                let gap = (i64::from(owner.size.height) - y - top - h).max(0);
                depths[4] = (i64::from(keyboard) - gap).max(0) as i32;
            }
            if let Some((owner, x, y)) = local_box {
                depths[..4].copy_from_slice(&owner.overlap(x + left, y + top, w, h));
            }
            depths
        };
        let position = POSITION[usize::from(node.style.position)];
        let floats = matches!(position, Position::Absolute | Position::Fixed);
        let (parent, at) = self.placement_past_tables(node);
        // Without a positioned ancestor, it is the viewport, which has no slot.
        let around = parent
            .filter(|_| floats && !state.owners.contains_key(&slot))
            .and_then(|key| self.job.accepted_fragment(key))
            .map(|around| self.job.arena().with(around, |f| f.size));
        let own = [0, 0, w, h];
        let edges = match around {
            Some(size) => {
                let [left, top, w, h] =
                    [at.x, at.y, size.width, size.height].map(|v| i64::from(v.raw()));
                [-left, -top, w, h]
            }
            // Measured where it has moved the box, a length would hide the part of the band that it
            // has cleared.
            None if !floats => self.unmoved_box(node, parent).unwrap_or(own),
            None => own,
        };
        let [insets, place] = [own, edges].map(depths);
        let mut regions = [[[0; 4]; 5]; 2];
        if let Some((owner, x, y)) = alloc.filter(|_| old.regions.is_some()) {
            let bands = owner.regions.unwrap_or([owner.band; 5]);
            regions = [own, edges].map(|[left, top, w, h]| {
                bands.map(|band| owner.overlap_with(band, x + left, y + top, w, h))
            });
        }
        // A scroll view consumes its owner's overlap. Its children still have
        // their own UIKit margins, already in each child's coordinate space.
        if let Some(view) = state.views.get(&slot).filter(|v| v.edges != 0) {
            if let Some(measured) = view.measured.as_deref() {
                let mut edges = view.measured_edges;
                while edges != 0 {
                    let i = edges.trailing_zeros() as usize;
                    for regions in &mut regions {
                        regions[1..].as_flattened_mut()[i] = measured.as_flattened()[i];
                    }
                    edges &= edges - 1;
                }
            }
        }
        let changed = old
            .regions
            .as_deref()
            .is_some_and(|previous| *previous != regions);
        let by = [edges[0], w - edges[0] - edges[2]];
        let margins = |full| match old.margins[0] {
            Margins::Unread => old.margins,
            _ if by == [0; 2] => [self.container_margins(state, slot, full, by); 2],
            _ => [[0; 2], by].map(|by| self.container_margins(state, slot, full, by)),
        };
        let measured = Depths {
            margins: margins(false),
            insets,
            place,
            regions: if changed {
                Some(Rc::new(regions))
            } else {
                old.regions.clone()
            },
            seen: None,
        };
        if old.seen.is_none() && *old == measured {
            return None;
        }
        let [top, right, bottom, left] = most;
        let band = [top, right, bottom, left, keyboard];
        let whole = Depths {
            margins: margins(true),
            insets: band,
            place: band,
            regions: (old.regions.is_some()).then(|| {
                let owner = alloc.map(|(owner, ..)| owner.regions.unwrap_or([owner.band; 5]));
                Rc::new([owner.unwrap_or_default(); 2])
            }),
            seen: None,
        };
        let place = local_box.map_or([0, 0, w, h], |(_, x, y)| [x, y, w, h]);
        let seen = Seen {
            measured,
            whole,
            place,
        };
        if old.seen.as_deref() == Some(&seen) {
            return None;
        }
        let measured = seen.measured.clone();
        if pass < MEASURED_PASSES {
            before.insert((slot, pass), old.clone());
            if pass < 3 {
                return Some((measured, None));
            }
        }
        let mut next = measured.clone();
        let used = |ago| before.get(&(slot, pass - ago)).unwrap_or(old).clone();
        let known = [
            &mut used(2),
            &mut used(1),
            &mut old.clone(),
            &mut seen.whole.clone(),
        ];
        next.settle(pass, known);
        if pass < MEASURED_PASSES {
            return Some((next, None));
        }
        if pass == MEASURED_PASSES {
            return Some((measured, Some(next)));
        }
        next.seen = (next != measured).then(|| Rc::new(seen));
        Some((next, None))
    }

    pub(super) fn placed_box_offset(&self, slot: SlotId, meta: &NodeMeta) -> LayoutPoint {
        let mut pos = self.dom_offset(slot, meta);
        if let Some(e) = self
            .observations
            .as_ref()
            .and_then(|s| s.expansions.get(&slot))
        {
            pos.y = pos.y + LayoutUnit::from_raw(e.shift());
        }
        pos.x = pos.x + LayoutUnit::from_raw(self.moved_right(meta));
        pos
    }

    /// How far to the right of its place in the layout a box is published, in 1/64 px. A host
    /// scrolls from the left edge of the content. Where the content continues to the left of its
    /// start, its children move into reach.
    fn moved_right(&self, meta: &NodeMeta) -> i32 {
        let above = |meta: &NodeMeta| {
            let parent = meta.parent.filter(|_| meta.viewport().is_none());
            parent.and_then(|parent| self.nodes.find(&slot_key(parent)))
        };
        let mut from = 0;
        let mut around = above(meta);
        let fixed = |meta: &NodeMeta| POSITION[usize::from(meta.style.position)] == Position::Fixed;
        if fixed(meta) {
            // Only the box that contains a fixed one scrolls it. The host adds up the offsets of
            // the boxes between them, so this one takes back what those have moved.
            while let Some(up) = around.filter(|up| !contains_fixed(up.kind, &up.style)) {
                // A fixed box and those around it together move by the container's own travel.
                if fixed(up) {
                    return -from;
                }
                from += self.moved_right(up);
                around = above(up);
            }
        }
        around.and_then(|up| up.travel_left()).unwrap_or(0) - from
    }

    async fn allocation<'a>(
        &self,
        observations: &'a Observations,
        slot: SlotId,
        cache: &mut AllocationCache<'a>,
        slices: &LayoutCheckpoints,
    ) -> (Option<(OwnerBlock, i64, i64)>, PaddingPath) {
        let mut id = slot;
        let mut path = PaddingPath::default();
        let (mut x, mut y) = (0, 0);
        let mut acc = loop {
            if id != slot {
                if let Some(&known) = cache.ancestors.get(&id) {
                    break known;
                }
                slices.charge().await;
            }
            let Some(meta) = self.nodes.find(&slot_key(id)) else {
                break None;
            };
            if id != slot && matches!(meta.interior.as_deref(), Some(LayoutInterior::Scroll(_))) {
                if cache.cache_ancestors {
                    cache.ancestors.insert(id, None);
                }
                break None;
            }
            if id != slot {
                if let Some(edges) = meta.style.safe_area_reservation() {
                    path.push([x, y], meta.size.width.raw(), meta.size.height.raw(), edges);
                }
            }
            let off = self.placed_box_offset(id, meta);
            x += i64::from(off.x.raw());
            y += i64::from(off.y.raw());
            cache.chain.push((id, off));
            if let Some(owner) = observations.owners.get(&id) {
                break Some((Some(owner), 0i64, 0i64));
            }
            let Some(parent) = meta.parent.filter(|_| !meta.kind.is_top_layer()) else {
                break Some((None, 0, 0));
            };
            id = parent;
        };
        while let Some((node, off)) = cache.chain.pop() {
            acc = acc.map(|(owner, x, y)| {
                (
                    owner,
                    x + i64::from(off.x.raw()),
                    y + i64::from(off.y.raw()),
                )
            });
            if node != slot {
                slices.charge().await;
                if cache.cache_ancestors && path.is_empty() {
                    cache.ancestors.insert(node, acc);
                }
            }
        }
        let Some((owner, x, y)) = acc else {
            return (None, path);
        };
        let owner = owner.copied().unwrap_or_else(|| OwnerBlock {
            size: self.viewport_space,
            band: self.safe_area,
            cover: true,
            regions: observations
                .readers
                .get(&slot)
                .filter(|r| r.regions.is_some())
                .and_then(|_| self.env.as_ref()?.regions.units()),
            ..OwnerBlock::default()
        });
        (Some((owner, x, y)), path)
    }

    pub(super) async fn refresh_observations(
        &mut self,
        slices: &LayoutCheckpoints,
        dirty_emit: &mut Vec<SlotId>,
        released: &mut BTreeMap<SlotId, u8>,
        before: &mut BTreeMap<(SlotId, usize), Depths>,
        pass: usize,
    ) -> Result<bool, CoreFault> {
        let Some(state) = self.observations.as_ref().filter(|s| {
            !s.expansions.is_empty()
                || !s.readers.is_empty()
                || !s.card_ports.is_empty()
                || !s.readable_lists.is_empty()
        }) else {
            return Ok(false);
        };
        let mut changed = Vec::new();
        let mut cache = AllocationCache::default();
        cache.cache_ancestors =
            state.expansions.len() + state.readers.len() + state.card_ports.len() > 1;
        for (&id, &old) in &state.expansions {
            slices.charge().await;
            let (alloc, path) = self.allocation(state, id, &mut cache, slices).await;
            let most = path.most(alloc);
            let local = path.resolve(alloc);
            let mut new = old;
            if pass < LAST_STEPS {
                new = self.expansion_at(state, id, old, local)?;
            }
            // If crediting padding moves the edge clear and releasing it
            // restores contact, keep that padding in flow. The retry belongs
            // to this flush only. Preserve the decision while contact lasts.
            if old.by != new.by || old.whole != 0 {
                for i in 0..4 {
                    let bit = 1 << i;
                    if new.by[i] > 0 {
                        new.whole |=
                            bit & (old.whole | released.get(&id).copied().unwrap_or_default());
                    } else if old.by[i] > 0 {
                        *released.entry(id).or_default() |= bit;
                    }
                }
            }
            let depth = self.changed_depth(state, id, alloc, local, most, pass, before);
            if old != new || depth.is_some() {
                changed.push((id, Some(new), depth));
            }
        }
        for &id in state.readers.keys() {
            slices.charge().await;
            if !state.expansions.contains_key(&id) {
                let (alloc, path) = self.allocation(state, id, &mut cache, slices).await;
                let most = path.most(alloc);
                let local = path.resolve(alloc);
                if let Some(depth) = self.changed_depth(state, id, alloc, local, most, pass, before)
                {
                    changed.push((id, None, Some(depth)));
                }
            }
        }
        #[cfg(exact_pane_queries)]
        let margins = {
            let mut margins = Vec::new();
            for (&port, &old) in &state.card_ports {
                slices.charge().await;
                let mut next = [0; 2];
                if let (Some((owner, x, _)), _) =
                    self.allocation(state, port, &mut cache, slices).await
                {
                    if let (Some([left, right]), Some(floor)) =
                        (owner.minimum_margins, owner.grouped_card_floor)
                    {
                        let width = self.nodes.find(&slot_key(port)).unwrap().size.width.raw();
                        let end = i64::from(owner.size.width) - x - i64::from(width);
                        let credit = |gap: i64, side: i32| {
                            gap.clamp(0, i64::from((side - floor).max(0))) as i32
                        };
                        next = [credit(x, left), credit(end, right)];
                    }
                }
                if old != next && pass < LAST_STEPS {
                    margins.push((port, next));
                }
            }
            margins
        };
        drop(cache);
        #[cfg(not(exact_pane_queries))]
        let mut dirty = false;
        #[cfg(exact_pane_queries)]
        let mut dirty = {
            // The list can clear a side itself, as its padding does beside a display's cutout.
            let mut readable = Vec::new();
            for (&list, &old) in &state.readable_lists {
                slices.charge().await;
                let guide = state.views.get(&list).and_then(|v| v.guide);
                let ([_, r, _, l], [_, right, _, left]) = (
                    guide.unwrap_or_default(),
                    self.settled_padding(list).map(|p| p.0).unwrap_or_default(),
                );
                let next = [(l - left).max(0), (r - right).max(0)];
                if old != next && pass < LAST_STEPS {
                    readable.push((list, next));
                }
            }
            let dirty = !margins.is_empty() || !readable.is_empty();
            if dirty {
                let state = Rc::make_mut(self.observations.as_mut().unwrap());
                state.card_ports.extend(margins);
                state.readable_lists.extend(readable);
                self.refresh_queries(slices).await?;
            }
            dirty
        };
        #[cfg(exact_view_that_fits)]
        {
            dirty |= pass < MEASURED_PASSES && self.hold_insets(&mut changed, pass == 1)?;
        }
        for (id, expansion, depth) in changed {
            slices.charge().await;
            let state = Rc::make_mut(self.observations.as_mut().unwrap());
            if let Some(new) = expansion {
                let old = state.expansions.insert(id, new).unwrap();
                // An aligned box moves after flex sizing. Recheck observations
                // in its subtree without invalidating the solver's sizes.
                if old.shift() != new.shift() {
                    dirty_emit.push(id);
                    self.refixed = true;
                    dirty = true;
                    if depth.is_none() {
                        continue;
                    }
                }
            }
            let (now, next) = depth.unzip();
            if let Some(now) = now {
                state.readers.insert(id, now);
            }
            if self.restyle_slot(id)? {
                dirty = true;
                // The box has not settled with what it measures.
                if let Some(next) = next.flatten() {
                    let state = Rc::make_mut(self.observations.as_mut().unwrap());
                    state.readers.insert(id, next);
                    self.restyle_slot(id)?;
                }
            }
        }
        Ok(dirty)
    }

    /// Whether all that boxes read is as two rounds ago, from what those that changed had `before`.
    /// Expansions and the margins of lists are not in it, so a page with them never is.
    pub(super) fn swings(&self, before: &BTreeMap<(SlotId, usize), Depths>, pass: usize) -> bool {
        let state = self.observations.as_ref().filter(|s| {
            s.expansions.is_empty() && s.card_ports.is_empty() && s.readable_lists.is_empty()
        });
        let mut had = before.iter().filter(|&(&(id, at), _)| {
            at + 1 == pass || at == pass && !before.contains_key(&(id, pass - 1))
        });
        state.is_some_and(|s| had.all(|((id, _), had)| s.readers.get(id) == Some(had)))
    }

    /// Whether a box starts the turn with insets or margins from the one before.
    pub(super) fn starts_measured(&self) -> bool {
        let mut readers = self.observations.iter().flat_map(|s| s.readers.values());
        readers.any(|r| *r != r.unmeasured())
    }

    /// Takes back all that the boxes measured, as on a page that opens.
    pub(super) fn start_again(&mut self) -> Result<(), CoreFault> {
        let state = Rc::make_mut(self.observations.get_or_insert_with(Default::default));
        for reader in state.readers.values_mut() {
            *reader = reader.unmeasured();
        }
        for expansion in state.expansions.values_mut() {
            *expansion = Expansion {
                policy: expansion.policy,
                ..Default::default()
            };
        }
        let slots = state.readers.keys().chain(state.expansions.keys());
        for slot in slots.copied().collect::<Vec<_>>() {
            self.restyle_slot(slot)?;
            // A hidden version has no style that changes.
            #[cfg(exact_view_that_fits)]
            self.forget_width(slot);
        }
        Ok(())
    }

    exact_core::layout_diagnostics! {
        /// Records the insets that a box reads and that are more than it measures with them, by a
        /// pixel or more. Its other edges can differ too.
        pub(super) fn note_unsettled(&mut self) -> Result<(), CoreFault> {
            let readers = self.observations.iter().flat_map(|state| &state.readers);
            let held = readers.filter_map(|(&id, r)| {
                let measured = &r.seen.as_deref()?.measured;
                Some((id, [(r.insets, measured.insets), (r.place, measured.place)]))
            });
            for (id, held) in held.collect::<Vec<_>>() {
                self.inset_changes.reads = 0;
                self.restyle_slot(id)?;
                for edge in 0..5 {
                    let more = held.iter().find(|(has, measures)| has[edge] - measures[edge] >= 64);
                    if let Some((has, measures)) = more
                        .filter(|_| self.inset_changes.reads & (1 << edge) != 0)
                    {
                        let change = (id, edge, has[edge], measures[edge]);
                        self.inset_changes.changes.push(change);
                    }
                }
            }
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Expansion {
    policy: u16,
    by: [i32; 4],
    whole: u8,
    basis: Option<LayoutUnit>,
    main: Option<usize>,
    stretch: bool,
}

impl Expansion {
    fn shift(self) -> i32 {
        if self.policy & 32 != 0 {
            self.by[2]
        } else {
            0
        }
    }
}
impl CoreLayoutDriver {
    pub(super) fn observe_expansion(&mut self, id: SlotId, policy: u16) -> Option<Expansion> {
        let old = self
            .observations
            .as_ref()
            .and_then(|s| s.expansions.get(&id))
            .copied();
        if old.map_or(0, |e| e.policy) == policy {
            return old;
        }
        if old.is_some_and(|e| e.shift() != 0) {
            self.releafed.push(id);
            self.refixed = true;
        }
        let state = Rc::make_mut(self.observations.get_or_insert_with(Default::default));
        if policy == 0 {
            state.expansions.remove(&id);
            return None;
        }
        let entry = Expansion {
            policy,
            ..Default::default()
        };
        state.expansions.insert(id, entry);
        Some(entry)
    }

    fn percent_basis(&self, key: NodeKey) -> [Option<LayoutUnit>; 2] {
        let fragment = self.job.accepted_fragment(key);
        fragment.map_or([None; 2], |fragment| {
            let arena = self.job.arena();
            let space = arena.with(fragment, |f| f.key.0);
            arena.space(space).percent_basis
        })
    }

    /// The border box of `node`, in flow, as `[left, top, width, height]` from its own corner, but
    /// with each edge where it would be without the margin or relative offset that moves it inwards
    /// and can read an inset. A negative margin is there to reach into the band, and stays.
    fn unmoved_box(&self, node: &NodeMeta, parent: Option<NodeKey>) -> Option<[i64; 4]> {
        let reads = |v: StyleValue| matches!(v, StyleValue::Math(_) | StyleValue::MathPx(..));
        let margins = node.style.margin.map(reads);
        let relative = POSITION[usize::from(node.style.position)] == Position::Relative;
        let insets = node.style.insets.map(|v| relative && reads(v));
        if margins == [false; 4] && insets == [false; 4] {
            return None;
        }
        let key = node.key?;
        let tree = self.job.tree();
        let (style, calc) = (tree.style(key), tree.calc_table());
        let basis = self.percent_basis(key);
        let used = resolve_lengths(style.margin, [basis[0]; 4], calc).ok()?;
        let writing = parent.map_or_else(Writing::default, |key| tree.style(key).writing);
        let at = relative_offset(style.inset, basis, writing, calc).ok()?;
        let offsets = [at.y, LayoutUnit::ZERO - at.x, LayoutUnit::ZERO - at.y, at.x];
        let inwards = |v: LayoutUnit| i64::from(v.raw().max(0));
        let [top, right, bottom, left] = core::array::from_fn(|i| {
            let margin = used[i].filter(|_| margins[i]).map_or(0, inwards);
            let offset = Some(offsets[i]).filter(|_| insets[i] || insets[(i + 2) % 4]);
            margin + offset.map_or(0, inwards)
        });
        let [w, h] = [node.size.width, node.size.height].map(|v| i64::from(v.raw()));
        Some([-left, -top, w + left + right, h + top + bottom])
    }

    // Measure from the margin edge, which stays in flow even as the border
    // reaches into the band. Use the nearest reservation, including a box inside a scroll view.
    fn expansion_at(
        &self,
        state: &Observations,
        id: SlotId,
        old: Expansion,
        alloc: Option<(OwnerBlock, i64, i64)>,
    ) -> Result<Expansion, CoreFault> {
        let mut result = Expansion {
            policy: old.policy,
            ..Default::default()
        };
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(result);
        };
        if !meta.participates || state.owners.contains_key(&id) {
            return Ok(result);
        }
        let Some((owner, x, y)) = alloc.filter(|(o, _, _)| o.reserved != 0) else {
            return Ok(result);
        };
        let Some(key) = meta.key else {
            return Ok(result);
        };
        let tree = self.job.tree();
        let y = y - i64::from(old.shift());
        let [basis, _] = self.percent_basis(key);
        let margins = resolve_lengths(tree.style(key).margin, [basis; 4], tree.calc_table())
            .map_err(|_| CoreFault::OutOfBounds)?;
        let gaps = owner.gaps(
            x,
            y,
            i64::from(meta.size.width.raw()),
            i64::from(meta.size.height.raw()),
        );
        let across = [i64::from(owner.size.width), i64::from(owner.size.height)];
        result.by = core::array::from_fn(|i| {
            let span = across[i % 2];
            if gaps[(i + 1) % 4] >= span || gaps[(i + 3) % 4] >= span {
                return 0;
            }
            let by = tree
                .style(key)
                .flex_outset
                .as_ref()
                .map_or(0, |e| e.by[i].raw());
            let gap = gaps[i] + i64::from(by) - i64::from(margins[i].unwrap_or_default().raw());
            if gap <= 0
                || gap > i64::from(owner.reserved_depth(i, 0))
                || (old.policy & 32 != 0 && i != 2)
            {
                return 0;
            }
            (gap as i32 - owner.reserved_depth(i, old.policy)).max(0)
        });
        if result.by != [0; 4] && old.policy & 32 == 0 {
            result.basis = basis;
            if let Some(parent) = meta
                .parent
                .and_then(|p| self.key_of(p))
                .map(|p| tree.style(p))
            {
                if parent.display == Display::Flex {
                    let main = usize::from(matches!(
                        parent.flex_direction,
                        FlexDirection::Column | FlexDirection::ColumnReverse
                    ));
                    result.main = Some(main);
                    result.stretch = tree.style(key).cross_alignment(parent, 1 - main).1;
                }
            }
        }
        Ok(result)
    }

    pub(super) fn expand_box(
        &mut self,
        style: &mut BoxStyle,
        authored: &ComputedStyle,
        expansion: Expansion,
    ) -> Result<(), CoreFault> {
        let by = expansion.by;
        if by == [0; 4] || expansion.policy & 32 != 0 {
            return Ok(());
        }
        if expansion.main.is_some() && style.position != Position::Absolute {
            style.flex_outset = Some(Box::new(FlexOutset {
                by: by.map(LayoutUnit::from_raw),
                fixed: LayoutUnit::ZERO,
                unheld: LayoutUnit::ZERO,
            }));
        } else {
            for (i, amount) in by.into_iter().enumerate() {
                let delta = LayoutUnit::from_raw(-amount);
                let margin = style.margin[i];
                style.margin[i] = self.job.add_length(margin, delta, LayoutUnit::MIN);
            }
        }
        for (axis, indices) in [[3, 1], [0, 2]].into_iter().enumerate() {
            let size = style.size[axis];
            let full = by[indices[0]] + by[indices[1]];
            if full == 0 {
                continue;
            }
            let border = style.box_sizing == BoxSizing::BorderBox;
            let main = expansion.main == Some(axis) && style.position != Position::Absolute;
            let based = main && !style.flex_basis.is_auto_or_intrinsic();
            let mut fixed = full;
            let mut uncovered = 0;
            for i in indices {
                let raw_px = |len, table: &CalcTable| -> Result<i32, CoreFault> {
                    Ok(resolve_length(len, expansion.basis, table)
                        .map_err(|_| CoreFault::OutOfBounds)?
                        .unwrap_or_default()
                        .raw()
                        .max(0))
                };
                let credit = raw_px(style.padding[i], self.job.tree().calc_table())?;
                // Only padding gained from this extension has already
                // reduced the original border-box shrink weight.
                if credit > 0 && by[i] > 0 {
                    if let Some(input) = authored.padding[i].math_input() {
                        let original = self
                            .resolve_before_extension(input, false, LengthValue::Px(0.), None, by)?
                            .0;
                        let previous = raw_px(original, self.job.tree().calc_table())?;
                        fixed -= (credit - previous).clamp(0, by[i]);
                    }
                }
                uncovered += if expansion.whole & (1 << i) != 0 {
                    by[i]
                } else {
                    (by[i] - credit).max(0)
                };
            }
            let pads = size.is_auto_or_intrinsic() && !based && uncovered > 0 && {
                // Stretch already fills the released space. In an intrinsic
                // direction reserve the unused part after the content.
                if style.position == Position::Absolute {
                    indices.iter().any(|&i| style.inset[i] == LengthValue::Auto)
                } else {
                    expansion
                        .main
                        .map_or(axis == 1, |_| main || !expansion.stretch)
                }
            };
            // Definite border-box constraints include padding even when the
            // preferred size is automatic. Only content lengths get credit, and
            // none where padding holds the extension.
            let extra = LayoutUnit::from_raw(match (border, pads) {
                (true, _) => full,
                (false, true) => 0,
                (false, false) => uncovered,
            });
            for length in [
                &mut style.size[axis],
                &mut style.min_size[axis],
                &mut style.max_size[axis],
            ] {
                if !length.is_auto_or_intrinsic() {
                    *length = self.job.add_length(*length, extra, LayoutUnit::ZERO);
                }
            }
            let calc = self.job.tree().calc_table();
            if axis == 0 && !pads && (size.is_auto_or_intrinsic() || size.reads_basis(calc)) {
                if let Some(outset) = &mut style.flex_outset {
                    outset.unheld = LayoutUnit::from_raw(fixed);
                }
            }
            if main && (based || !size.is_auto_or_intrinsic()) {
                if let Some(outset) = &mut style.flex_outset {
                    outset.fixed = LayoutUnit::from_raw(if border { fixed } else { uncovered });
                }
                if based && border {
                    let basis = style.flex_basis;
                    style.flex_basis = self.job.add_length(basis, extra, LayoutUnit::ZERO);
                }
            } else if pads {
                let extra = LayoutUnit::from_raw(uncovered);
                let padding = &mut style.padding[indices[1]];
                *padding = self.job.add_length(*padding, extra, LayoutUnit::ZERO);
            }
        }
        Ok(())
    }
}
