//! The rows of a section in a grouped window. A tall section builds the rows near the reader
//! between two spacers inside its own card, so the card keeps its edges, header and footer
//! (LLP 1172.002 E3). Each loop of the card has spacers of its own, so what stands between two
//! loops is always built.
use super::*;
use exact_core_regions::template::{Kept, Occurrence, Occurrences};

/// A release whose plan has no such list omits this code.
const LINKED: bool = cfg!(not(exact_no_section_rows));
/// A section with at most this many rows is built whole.
const WHOLE: usize = 16;
/// The height of a row until the first rows of the list are measured.
const ROW: f64 = 44.;
/// The height that a list fills before its host reports a port.
const OPENING: f64 = 512.;

/// A stretch of the list, measured from a section's top. A section that ends above the reader
/// is measured from its bottom, because the reader reaches it there.
#[derive(Clone, Copy)]
pub(super) struct Band {
    from: f64,
    to: f64,
    bottom: bool,
}

// At 64 units per point these values take at most 52 bits. The sum of
// a loop's height and its origin is exact as well.
const LIMIT: f64 = (1_u64 << 45) as f64;

fn aligned(value: f64) -> bool {
    value.abs() <= LIMIT && (value * 64.) as i64 as f64 == value * 64.
}

/// How far a row's top is from the next row's top.
#[derive(Clone, Copy, Default)]
struct Extent {
    size: f64,
    /// False until the first measurement.
    known: bool,
    /// Height through this row when the loop is indexed.
    end: f64,
    /// Whether the size is from the row as it is now, and no more than an estimate otherwise.
    fresh: bool,
    /// Whether the reader has seen the row at this size. A row that comes into the scene with
    /// an estimate has to be measured first.
    seen: bool,
}

impl Extent {
    fn height(&self, estimate: f64) -> f64 {
        if self.known {
            self.size
        } else {
            estimate
        }
    }
}

/// A row of a section: the loop that repeats it, and its place there.
pub(super) type Place = (usize, usize);

/// One keyed loop of a section's card.
#[derive(Clone)]
struct Loop {
    /// The path of its site, which tells it from the card's other loops.
    path: String,
    rows: Rc<Vec<Keyed>>,
    extents: Rc<Vec<Extent>>,
    indexed: bool,
    /// How far its first row is from the end of the loop before it, or from the section's top.
    lead: f64,
    /// How many of the card's nodes stand before its own.
    before: usize,
    /// The rows in the scene, how many nodes each has, and the spacers above and below them.
    built: Range<usize>,
    nodes: Vec<usize>,
    spacers: [f64; 2],
    /// The row that kept its place in the view through an edit, until layout measures it.
    held: Option<usize>,
}

/// What a list knows of one section, which it keeps while the section is out of the scene.
#[derive(Clone)]
pub(super) struct Section {
    /// The section's own item when its rows were read.
    item: Value,
    loops: Vec<Loop>,
    estimate: f64,
    measured: bool,
    /// The space between two rows, where the Mac draws a separator. Layout adds it between a
    /// spacer and a row too.
    gap: f64,
    /// The part of the section below its last row.
    tail: f64,
    /// The declaration of the node that holds the rows.
    card: u32,
}

struct Standing<'a>(&'a [Keyed]);
impl Kept for Standing<'_> {
    fn identity(&self, index: usize, key: &Value) -> Option<Rc<str>> {
        let row = self.0.get(index)?;
        exact_core_eval::equivalent(&row.key, key).then(|| row.identity.clone())
    }
    fn stands(&self, index: usize, item: &Value) -> Option<usize> {
        let row = self.0.get(index)?;
        (row.own && rows::identical(&row.item, item)).then_some(row.bytes)
    }
    fn at(&self, index: usize) -> &str {
        &self.0[index].identity
    }
}

/// A render can read every row again without an edit.
fn same_keys(a: &[Keyed], b: &[Keyed]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.identity == b.identity)
}

impl Loop {
    fn new(path: &str) -> Self {
        Self {
            path: path.into(),
            rows: Default::default(),
            extents: Default::default(),
            indexed: false,
            lead: 0.,
            before: 0,
            built: 0..0,
            nodes: Vec::new(),
            spacers: [0.; 2],
            held: None,
        }
    }

    // Prefix differences are exact in layout units. A changed lead can move the
    // whole loop without changing this index.
    fn index(&mut self, estimate: f64) {
        if self.indexed || self.extents.len() <= WHOLE {
            return;
        }
        // A loop still shared with the previous scene has not changed.
        // Don't copy it to retry an index that didn't fit.
        let Some(rows) = Rc::get_mut(&mut self.extents) else {
            return;
        };
        let mut end = 0.;
        for row in rows {
            let size = row.height(estimate);
            if size.is_sign_negative() || !aligned(size) {
                return;
            }
            end += size;
            row.end = end;
        }
        self.indexed = end <= LIMIT;
    }

    fn measure(&mut self, row: usize, size: f64, estimate: f64) {
        let old = self.extents[row];
        if old.height(estimate).to_bits() != size.to_bits() {
            self.indexed = false;
        } else if old.fresh && old.seen {
            return;
        }
        Rc::make_mut(&mut self.extents)[row] = Extent {
            size,
            known: true,
            fresh: true,
            seen: true,
            ..old
        };
    }

    /// Take the rows that the loop has now. A row keeps its extent under its key.
    fn take(&mut self, found: Occurrences) {
        if found.keyed.is_empty() && found.len == self.rows.len() {
            return;
        }
        let mut changed = found.keyed.into_iter().peekable();
        let rows: Vec<_> = (0..found.len)
            .map(|i| match changed.next_if(|(at, _)| *at == i) {
                Some((_, row)) => row,
                None => self.rows[i].clone(),
            })
            .collect();
        // Heights outside the edited span already stand in key order.
        let kept = |(a, b): &(&Keyed, &Keyed)| a.identity == b.identity;
        let prefix = self.rows.iter().zip(&rows).take_while(kept).count();
        if prefix != rows.len() || prefix != self.rows.len() {
            self.held = None;
            self.indexed = false;
            let old = &self.rows[prefix..];
            let new = &rows[prefix..];
            let tail = old
                .iter()
                .rev()
                .zip(new.iter().rev())
                .take_while(kept)
                .count();
            let end = self.rows.len() - tail;
            let keys = self.rows[prefix..end].iter().map(|r| &*r.identity);
            let known: BTreeMap<_, _> = keys
                .zip(self.extents[prefix..end].iter().copied())
                .collect();
            let mut extents = Vec::with_capacity(rows.len());
            extents.extend_from_slice(&self.extents[..prefix]);
            for row in &rows[prefix..rows.len() - tail] {
                let extent = known.get(&*row.identity);
                extents.push(extent.copied().unwrap_or_default());
            }
            extents.extend_from_slice(&self.extents[end..]);
            self.extents = Rc::new(extents);
        }
        self.rows = Rc::new(rows);
    }

    fn shown(&self) -> &[Keyed] {
        self.rows.get(self.built.clone()).unwrap_or_default()
    }

    /// The card's first node after this loop's own.
    fn end(&self) -> usize {
        let spacers = self.spacers.iter().filter(|height| **height > 0.).count();
        self.before + spacers + self.nodes.iter().sum::<usize>()
    }
}

/// A run of the card's nodes: other content, a spacer or a row.
struct Part {
    /// The loop it belongs to, and the row that it is.
    of: Option<(usize, Option<usize>)>,
    /// The top of its first node that takes space.
    top: Option<f64>,
    /// How far its top is from the next part's.
    size: f64,
}

impl Section {
    fn new(item: &Value, card: u32, estimate: f64) -> Self {
        Self {
            item: item.clone(),
            loops: Vec::new(),
            estimate,
            measured: false,
            gap: 0.,
            tail: 0.,
            card,
        }
    }

    /// Every known height becomes an estimate.
    fn forget(&mut self) {
        for each in &mut self.loops {
            let extents = Rc::make_mut(&mut each.extents).iter_mut();
            extents.for_each(|extent| extent.fresh = false);
        }
    }

    /// The reader has not seen a row that only now comes into the scene, unless its height is
    /// known.
    fn enter(&mut self, scene: Option<&Self>) {
        for each in &mut self.loops {
            let mut loops = scene.iter().flat_map(|scene| &scene.loops);
            let known = loops.find(|known| known.path == each.path);
            let shown = known.map(Loop::shown).unwrap_or_default();
            for row in each.built.clone() {
                let same = |old: &Keyed| old.identity == each.rows[row].identity;
                let extent = each.extents[row];
                if extent.seen && !extent.fresh && !shown.iter().any(same) {
                    Rc::make_mut(&mut each.extents)[row].seen = false;
                }
            }
        }
    }

    pub(super) fn position(&self, identity: &str) -> Option<Place> {
        let mut loops = self.loops.iter().enumerate();
        loops.find_map(|(at, each)| {
            let row = each
                .rows
                .iter()
                .position(|row| &*row.identity == identity)?;
            Some((at, row))
        })
    }

    fn places(&self, first: Place) -> impl Iterator<Item = Place> + '_ {
        let loops = self.loops.iter().enumerate().skip(first.0);
        loops.flat_map(move |(at, each)| {
            let start = if at == first.0 { first.1 } else { 0 };
            (start..each.rows.len()).map(move |row| (at, row))
        })
    }

    fn extent(&self, (at, row): Place) -> f64 {
        self.loops[at].extents[row].height(self.estimate)
    }

    fn sum(&self, at: usize, rows: Range<usize>) -> f64 {
        let each = &self.loops[at];
        if each.indexed && !rows.is_empty() {
            let above = if rows.start == 0 {
                0.
            } else {
                each.extents[rows.start - 1].end
            };
            return each.extents[rows.end - 1].end - above;
        }
        rows.map(|row| self.extent((at, row))).sum()
    }

    /// The top of a loop's first row below the section's top.
    fn top(&self, at: usize) -> f64 {
        let above = |at: usize| self.loops[at].lead + self.sum(at, 0..self.loops[at].rows.len());
        (0..at).map(above).sum::<f64>() + self.loops[at].lead
    }

    /// The top and bottom of a row below the section's top.
    pub(super) fn span(&self, (at, row): Place) -> [f64; 2] {
        let top = self.top(at) + self.sum(at, 0..row);
        [top, top + (self.extent((at, row)) - self.gap).max(0.)]
    }

    pub(super) fn height(&self) -> f64 {
        let Some(last) = self.loops.last() else {
            return self.tail;
        };
        let (lead, at) = (self.loops[0].lead, self.loops.len() - 1);
        let rows = self.top(at) - lead + self.sum(at, 0..last.rows.len());
        lead + (rows - self.gap).max(0.) + self.tail
    }

    fn sliced(&self) -> bool {
        self.loops.iter().map(|each| each.rows.len()).sum::<usize>() > WHOLE
    }

    /// The rows of each loop in a band, or the row nearest to it.
    fn slice(&self, band: Band) -> impl Iterator<Item = Range<usize>> + '_ {
        let base = if band.bottom { self.height() } else { 0. };
        let ends = [band.from, band.to].map(|edge| self.row_at(base + edge));
        let whole = !self.sliced();
        self.loops.iter().enumerate().map(move |(at, each)| {
            let len = each.rows.len();
            let ([Some(first), Some(last)], false) = (ends, whole) else {
                return 0..len;
            };
            // Every row of a loop before the band's stands above it.
            let edge = |(of, row): Place| match at.cmp(&of) {
                core::cmp::Ordering::Less => len,
                core::cmp::Ordering::Equal => row,
                core::cmp::Ordering::Greater => 0,
            };
            edge(first)..edge((last.0, last.1 + 1))
        })
    }

    /// The row at a distance from the section's top, or the row nearest to it.
    fn row_at(&self, at: f64) -> Option<Place> {
        let (mut nearest, mut bottom) = (None, 0.);
        for (of, each) in self.loops.iter().enumerate() {
            bottom += each.lead;
            if each.indexed && aligned(bottom) && !at.is_nan() {
                let row = each.extents.partition_point(|e| bottom + e.end <= at);
                if row < each.rows.len() {
                    return Some((of, row));
                }
                nearest = Some((of, row - 1));
                bottom += each.extents[row - 1].end;
                continue;
            }
            for row in 0..each.rows.len() {
                nearest = Some((of, row));
                bottom += self.extent((of, row));
                if bottom > at {
                    return nearest;
                }
            }
        }
        nearest
    }

    fn wanted_spacers(&self, at: usize) -> [f64; 2] {
        let Loop { built, rows, .. } = &self.loops[at];
        [0..built.start, built.end..rows.len()].map(|rows| (self.sum(at, rows) - self.gap).max(0.))
    }

    /// Whether every row in the scene has been measured.
    fn settled(&self) -> bool {
        let mut loops = self.loops.iter();
        loops.all(|each| each.extents[each.built.clone()].iter().all(|e| e.fresh))
    }

    /// The nodes in the section's card, the spacers included.
    fn children<'a>(
        &self,
        core: &'a CoreSession,
        wrapper: SlotId,
    ) -> Option<(SlotId, SlotId, impl Iterator<Item = SlotId> + 'a)> {
        let root = core.collection(wrapper)?.iter().next()?;
        let mut parts = core.collection(root)?.iter();
        let card = parts.find(|id| core.declaration(*id) == Some(self.card))?;
        Some((root, card, core.collection(card)?.iter()))
    }

    /// The first node of a row in the scene.
    pub(super) fn slot(
        &self,
        core: &CoreSession,
        wrapper: SlotId,
        (at, row): Place,
    ) -> Option<SlotId> {
        let each = &self.loops[at];
        if !each.built.contains(&row) {
            return None;
        }
        let above = &each.nodes[..row - each.built.start];
        let first = each.before + usize::from(each.spacers[0] > 0.) + above.iter().sum::<usize>();
        let (.., mut nodes) = self.children(core, wrapper)?;
        (each.nodes[above.len()] > 0).then(|| nodes.nth(first))?
    }

    /// The card's nodes in order, by what each of them is.
    fn parts(&self) -> Vec<(Part, usize)> {
        let mut parts = Vec::new();
        let mut end = 0;
        let mut part = |of, nodes| {
            let (top, size) = (None, 0.);
            parts.push((Part { of, top, size }, nodes));
        };
        for (at, each) in self.loops.iter().enumerate() {
            part(None, each.before.saturating_sub(end));
            part(Some((at, None)), usize::from(each.spacers[0] > 0.));
            for (row, &nodes) in each.built.clone().zip(&each.nodes) {
                part(Some((at, Some(row))), nodes);
            }
            part(Some((at, None)), usize::from(each.spacers[1] > 0.));
            end = each.end();
        }
        parts
    }

    /// The section with the extents that layout gave the rows in the scene. A hidden row
    /// takes no space.
    fn measure(&self, core: &CoreSession, wrapper: SlotId) -> Option<Self> {
        let frame = |id| core.reader_frame(id).map(|f| f.map(f64::from));
        let (root, card, mut nodes) = self.children(core, wrapper)?;
        let origin = frame(root)?[1] + frame(card)?[1];
        let mut next = self.clone();
        next.loops.iter_mut().for_each(|each| each.held = None);
        let mut parts = self.parts();
        // The bottom of the last node that takes space, and whether that is a loop's.
        let mut above: Option<(f64, bool)> = None;
        let mut place = |id, of: bool, top: &mut Option<f64>| {
            let [_, y, width, height] = frame(id)?;
            if width > 0. || height > 0. {
                if let Some((bottom, true)) = above.filter(|_| of) {
                    next.gap = y - bottom;
                }
                top.get_or_insert(y);
                above = Some((y + height, of));
            }
            Some(())
        };
        for (part, count) in &mut parts {
            for _ in 0..*count {
                place(nodes.next()?, part.of.is_some(), &mut part.top)?;
            }
        }
        let mut rest = None;
        for id in nodes {
            place(id, false, &mut rest)?;
        }
        let Some((bottom, _)) = above else {
            for each in &mut next.loops {
                for row in each.built.clone() {
                    each.measure(row, 0., next.estimate);
                }
            }
            return Some(next);
        };
        // Each part ends where the next one starts.
        let end = rest.unwrap_or(bottom + next.gap);
        let mut below = end;
        for (part, _) in parts.iter_mut().rev() {
            if let Some(top) = part.top {
                part.size = core::mem::replace(&mut below, top) - top;
            }
        }
        let (mut lead, mut total, mut shown) = (origin + below, 0., 0.);
        next.loops.iter_mut().for_each(|each| each.lead = 0.);
        for (part, _) in &parts {
            match part.of {
                None => lead += part.size,
                Some((at, None)) => {
                    // A loop's lead ends at its first part.
                    next.loops[at].lead += core::mem::take(&mut lead);
                }
                Some((at, Some(row))) => {
                    next.loops[at].measure(row, part.size, next.estimate);
                    total += part.size;
                    shown += f64::from(u8::from(part.top.is_some()));
                }
            }
        }
        next.tail = frame(wrapper)?[3] - origin - (end - next.gap);
        if !next.measured && shown > 0. {
            next.measured = true;
            for each in &mut next.loops {
                each.indexed = false;
            }
            next.estimate = crate::vocab::float::ceil(total / shown * 64.) / 64.;
        }
        for each in &mut next.loops {
            each.index(next.estimate);
        }
        Some(next)
    }

    /// Whether the loops have the rows that they had, wherever these stand now.
    fn same_rows(&self, after: &Self) -> bool {
        let same = |(a, b): (&Loop, &Loop)| {
            a.path == b.path && (Rc::ptr_eq(&a.rows, &b.rows) || same_keys(&a.rows, &b.rows))
        };
        self.loops.len() == after.loops.len() && self.loops.iter().zip(&after.loops).all(same)
    }

    /// The row that holds the place of the view at `at` between two states of the section, by
    /// its place in the later one, and how far it moved. After an edit it is the one that moved
    /// least, so a row that the edit carried away does not take the reader along. If all of them
    /// left, the reader stays at the same place of the section. After a measurement it is the
    /// row that the last edit held, or else the first one that the reader has seen.
    fn holds(&self, after: &Self, at: f64, port: f64) -> Option<(Place, f64)> {
        let (first, last) = (self.row_at(at)?, self.row_at(at + port)?);
        let by = |old, new| after.span(new)[0] - self.span(old)[0];
        let measured = self.same_rows(after);
        let mut loops = self.loops.iter().enumerate().filter(|_| measured);
        let held = loops.find_map(|(at, each)| Some((at, each.held?)));
        if let Some(held) = held.filter(|held| (first..=last).contains(held)) {
            return Some((held, by(held, held)));
        }
        let start = self.loops.iter().position(|each| !each.rows.is_empty())?;
        if at < self.top(start) {
            return None;
        }
        let mut rows = self.places(first);
        if measured {
            let row = rows.find(|(at, row)| self.loops[*at].extents[*row].seen);
            return row.map(|row| (row, by(row, row)));
        }
        let kept = |old: Place| {
            let each = &self.loops[old.0];
            let at = after.loops.iter().position(|l| l.path == each.path)?;
            let identity = &each.rows[old.1].identity;
            let row = (after.loops[at].rows.iter()).position(|row| row.identity == *identity)?;
            Some(((at, row), by(old, (at, row))))
        };
        let moved = rows.take_while(|place| *place <= last).filter_map(kept);
        moved.min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
}

impl PreparedList {
    /// An edit can move the reader's row inside its section. Take the window there before the
    /// edit reaches the scene. Returns whether the window moved.
    pub(super) fn follow_section(
        &mut self,
        old: &List,
        realized: &mut Realized,
    ) -> Result<bool, IndexError> {
        let next = &mut self.next;
        let geometry = next.index.clone();
        let reading = next.read_section(&geometry.borrow(), next.offset);
        let (Some((row, at)), Some((port, ..))) = (reading, next.port) else {
            return Ok(false);
        };
        let mut children = realized.children.iter_mut();
        let fresh = children.find(|(child, ..)| *child == Child::Row(row));
        let after = fresh.and_then(|(.., fresh)| fresh.as_mut()?.section.as_mut());
        let (Some(before), Some(after)) = (next.section(row), after) else {
            return Ok(false);
        };
        let Some((held, by)) = before.holds(after, at, port) else {
            return Ok(false);
        };
        if !before.same_rows(after) {
            after.loops[held.0].held = Some(held.1);
        }
        if by == 0. {
            return Ok(false);
        }
        self.index_turn.get_or_insert_with(|| IndexTurn::arm(old));
        let mut index = geometry.borrow_mut();
        next.expect_height(&mut index, row, after.height())?;
        next.take_section(row, Some(after.clone()));
        next.placement.move_section(by);
        let offset = (next.offset + by).clamp(-index.leading(), index.max_offset(port));
        next.apply_anchor(placement::Restored::moved(offset, by));
        Ok(true)
    }
}

/// The sections of one list, by key. A list whose rows are no sections keeps none.
#[derive(Clone, Default)]
pub(super) struct Sections {
    grouped: bool,
    known: Rc<BTreeMap<Rc<str>, Rc<Section>>>,
}

impl Sections {
    pub(super) fn new(p: &Plan, list: NodesId) -> Self {
        Self {
            grouped: crate::lists::has_style(p, list),
            ..Self::default()
        }
    }

    /// Whether the rows are sections, also in a product that reads no rows inside them.
    pub(super) fn styled(&self) -> bool {
        self.grouped
    }

    pub(super) fn grouped(&self) -> bool {
        LINKED && self.grouped
    }

    pub(super) fn get(&self, key: &str) -> Option<&Rc<Section>> {
        LINKED.then(|| self.known.get(key))?
    }

    pub(super) fn put(&mut self, key: &str, section: Option<Section>) {
        if section.is_none() && self.get(key).is_none() {
            return;
        }
        let known = Rc::make_mut(&mut self.known);
        match section {
            Some(section) => known.insert(key.into(), Rc::new(section)),
            None => known.remove(key),
        };
    }

    pub(super) fn retain(&mut self, held: impl Fn(&str) -> bool) {
        if self.known.keys().any(|key| !held(key)) {
            Rc::make_mut(&mut self.known).retain(|key, _| held(key));
        }
    }

    /// The known heights in these sections become estimates.
    pub(super) fn forget(&mut self, changed: impl Fn(&str) -> bool) {
        let known = Rc::make_mut(&mut self.known).iter_mut();
        for (_, section) in known.filter(|(key, _)| changed(key)) {
            Rc::make_mut(section).forget();
        }
    }

    fn estimate(&self) -> f64 {
        let measured = self.known.values().find(|section| section.measured);
        measured.map_or(ROW, |section| section.estimate)
    }
}

/// The section that a window row's render meets.
pub(super) struct Slice<'a> {
    program: &'a rows::Program<'a>,
    previous: &'a Instances<Value>,
    item: &'a Value,
    known: Option<&'a Section>,
    estimate: f64,
    band: Band,
    /// A reveal looks for a key and builds no row.
    pub(super) keys_only: bool,
    /// The section as this render leaves it. Its loops after the `taken` ones are from the
    /// render before.
    built: Option<Section>,
    taken: usize,
}

impl Slice<'_> {
    /// Whether a loop in this card is one of the section's. The first card with a loop has them.
    pub(super) fn takes(&self, card: u32) -> bool {
        (self.built.as_ref()).is_none_or(|section| section.card == card)
    }

    /// The section without the loops that the render did not meet.
    pub(super) fn finish(self) -> Option<Section> {
        let mut section = self.built?;
        section.loops.truncate(self.taken);
        Some(section)
    }

    /// Render the wanted rows of one of the section's loops between their spacers.
    pub(super) fn render(
        &mut self,
        hook: &mut dyn exact_core_regions::template::Sole,
        site: &SoleSite,
        card: u32,
        p: &Plan,
        scope: &mut dyn Scope,
        writes: &LocalWrites<Value>,
        live: &mut Instances<Value>,
    ) -> Result<(Vec<Node<Value>>, usize), Trap> {
        let known = || match self.known {
            Some(known) if known.card == card => known.clone(),
            _ => Section::new(self.item, card, self.estimate),
        };
        let mut section = self.built.take().unwrap_or_else(known);
        // A row that stays the same can still read the section's item.
        if !exact_core_eval::equivalent(&section.item, self.item) {
            section.item = self.item.clone();
            section.forget();
        }
        let at = self.taken;
        self.taken += 1;
        let mut later = section.loops[at..].iter();
        match later.position(|each| each.path == site.path) {
            Some(gone) => drop(section.loops.drain(at..at + gone)),
            None => section.loops.insert(at, Loop::new(&site.path)),
        }
        let kept = Standing(&section.loops[at].rows);
        let found = self.program.occurrences(p, site.region, scope, &kept)?;
        section.loops[at].take(found);
        if self.keys_only {
            self.built = Some(section);
            return Ok((Vec::new(), 0));
        }
        let built = section.slice(self.band).nth(at).expect("the loop's rows");
        section.loops[at].built = built;
        let spacers = section.wanted_spacers(at);
        let each = &mut section.loops[at];
        (each.before, each.spacers) = (site.before as usize, spacers);
        let spacer = |n: usize| {
            let height = spacers[n];
            let key = format!("{}/gap/{n}", site.path);
            (height > 0.).then(|| nodes::spacer(key, height))
        };
        let mut nodes: Vec<_> = spacer(0).into_iter().collect();
        let mut counts = Vec::with_capacity(each.built.len());
        let mut bytes = 0;
        for index in each.built.clone() {
            let row = Occurrence {
                plan: p,
                depth: site.depth,
                at: (site.region, &site.path, &site.context),
                previous: self.previous,
                writes,
                keyed: &each.rows[index],
                index,
                charged: 0,
            };
            let links = &self.program.links;
            let row = (links.occurrence)(
                self.program.program,
                &row,
                scope,
                live,
                &mut Some(&mut *hook),
            )?;
            bytes += row.bytes;
            counts.push(row.nodes.len());
            nodes.extend(row.nodes);
        }
        nodes.extend(spacer(1));
        each.nodes = counts;
        self.built = Some(section);
        Ok((nodes, bytes))
    }
}

impl List {
    /// Whether a region repeats the rows in the card of one of this list's sections.
    pub(super) fn section_rows(p: &Plan, list: u32, region: u32) -> Option<u32> {
        let (outer, card) = crate::lists::section_rows(p, region)?;
        (outer == list).then_some(card)
    }

    pub(super) fn section(&self, row: usize) -> Option<&Section> {
        let key = &*self.get_row(row)?.identity;
        self.sections.get(key).map(Rc::as_ref)
    }

    /// The reader's port with a share of the window's lead, as `row` sees it.
    fn band(&self, row: usize, share: f64) -> Band {
        let index = self.index.borrow();
        let (at, port, lead) = match self.port {
            None => (0., OPENING, [0.; 2]),
            Some((port, ..)) if self.jump_buffer.is_some() => (self.offset, port, [0.25, 0.35]),
            Some((port, ..)) => (self.offset, port, self.lead_mult),
        };
        let top = index.prefix(row).unwrap_or(0.);
        let end = top + index.height(row).unwrap_or(0.);
        let bottom = end <= at;
        let base = if bottom { end } else { top };
        Band {
            from: at - lead[0] * share * port - base,
            to: at + port + lead[1] * share * port - base,
            bottom,
        }
    }

    pub(super) fn slice<'a>(
        &'a self,
        row: usize,
        program: &'a rows::Program<'a>,
        previous: &'a Instances<Value>,
    ) -> Option<Slice<'a>> {
        self.sections.grouped().then(|| Slice {
            program,
            previous,
            item: &self.row(row).item,
            known: self.section(row),
            estimate: self.sections.estimate(),
            band: self.band(row, 1.),
            keys_only: false,
            built: None,
            taken: 0,
        })
    }

    /// Whether the rows that a mounted section has in the scene still serve the reader. They
    /// stand until the reader has used half of the lead.
    pub(super) fn section_stands(&self, row: usize) -> bool {
        // A section can get short in the render that builds it, once a condition drops a loop.
        let Some(section) = self.section(row) else {
            return true;
        };
        let within = |a: &Range<usize>, b: &Range<usize>| {
            a.is_empty() || b.start <= a.start && a.end <= b.end
        };
        let wanted = section.slice(self.band(row, 0.5));
        let mut bands = wanted.zip(section.slice(self.band(row, 2.))).enumerate();
        bands.all(|(at, (least, most))| {
            let each = &section.loops[at];
            within(&least, &each.built)
                && within(&each.built, &most)
                && each.spacers == section.wanted_spacers(at)
        })
    }

    /// Keep what a render or a reveal read of a section.
    pub(super) fn take_section(&mut self, row: usize, section: Option<Section>) {
        if self.sections.grouped() {
            let key = self.row(row).identity.clone();
            self.sections.put(&key, section);
        }
    }

    /// Keep a render of a section that replaces what the `scene` has of it.
    pub(super) fn place_section(&mut self, row: usize, section: Option<Section>, scene: &Self) {
        let section = section.map(|mut section| {
            let known = scene.sections.get(&self.row(row).identity);
            // A quiet drag can reach the edited rows before we see its offset.
            if self.placement.planner.gesture_epoch().is_some()
                && known.is_some_and(|old| !old.same_rows(&section))
            {
                self.placement.ask_section();
            }
            section.enter(known.map(Rc::as_ref));
            section
        });
        self.take_section(row, section);
    }

    pub(super) fn drop_sections(&mut self) {
        let index = self.index.borrow();
        self.sections.retain(|key| index.position(key).is_some());
    }

    /// Learn the height of a section that is not in the scene, so that a reveal can reach a row in it.
    pub(super) fn expect_section(&mut self, row: usize, section: Section) {
        if !self.mounted_row_indices().any(|mounted| mounted == row) {
            let mut index = self.index.borrow_mut();
            let _ = self.expect_height(&mut index, row, section.height());
        }
        self.take_section(row, Some(section));
    }

    /// Take a section's height before layout measures it.
    fn expect_height(
        &self,
        index: &mut SizeIndex,
        row: usize,
        height: f64,
    ) -> Result<(), IndexError> {
        let token = index.measurement_token_at(row);
        let token = token.ok_or(IndexError::InvalidGeometry)?;
        index.set_measured_height_at(row, token, height).map(drop)
    }

    /// Whether layout measured these rows of the list and every row inside a mounted section.
    pub(super) fn rows_measured(&self, index: &SizeIndex, rows: Range<usize>) -> bool {
        index.range_measured(rows) && self.sections_measured()
    }

    /// The top and bottom of a row of the list, or of a row inside one of its sections.
    pub(super) fn span(
        &self,
        index: &SizeIndex,
        row: usize,
        inside: Option<(Place, &Section)>,
    ) -> Option<[f64; 2]> {
        let top = index.prefix(row)?;
        Some(match inside {
            Some((at, section)) => section.span(at).map(|edge| top + edge),
            None => [top, top + index.height(row)?],
        })
    }

    fn mounted_sections(&self) -> impl Iterator<Item = (usize, &Section)> {
        self.mounted_row_indices()
            .filter_map(|row| Some((row, self.section(row)?)))
    }

    pub(super) fn sections_stand(&self) -> bool {
        self.mounted_row_indices()
            .all(|row| self.section_stands(row))
    }

    pub(super) fn sections_measured(&self) -> bool {
        self.mounted_sections()
            .all(|(_, section)| section.settled())
    }

    /// Read a mounted section's rows. Returns the section's height with the spacers that its
    /// next render gives it.
    pub(super) fn measure_section(
        &mut self,
        core: &CoreSession,
        row: usize,
        wrapper: SlotId,
    ) -> Option<f64> {
        let section = self.section(row)?.measure(core, wrapper)?;
        let height = section.sliced().then(|| section.height());
        self.take_section(row, Some(section));
        height
    }

    /// The section at the reader's line and the reader's distance from its top. Every pass of
    /// one edit reads the same section. A reader at the start stays there.
    pub(super) fn read_section(&self, index: &SizeIndex, offset: f64) -> Option<(usize, f64)> {
        if !self.sections.grouped() || self.follow_anchor() || offset <= 0. {
            return None;
        }
        let row = match self.placement.shown {
            Some(_) => index.position(self.placement.section.as_ref()?)?,
            None => index.row_at(offset).ok()??,
        };
        self.section(row)?;
        Some((row, offset - index.prefix(row)?))
    }

    /// How far a later state of the section at the reader's line moved the rows there.
    pub(super) fn moved_inside(
        &self,
        (row, at): (usize, f64),
        port: f64,
        after: Option<&Section>,
    ) -> f64 {
        match (self.section(row), after) {
            (Some(before), Some(after)) => before.holds(after, at, port).map_or(0., |held| held.1),
            _ => 0.,
        }
    }

    /// The stretches of the list where a mounted section has no rows in the scene.
    pub(super) fn unbuilt<'a>(
        &'a self,
        index: &'a SizeIndex,
    ) -> impl Iterator<Item = [f64; 2]> + 'a {
        let sections = self.mounted_sections();
        let loops = sections
            .flat_map(|(row, section)| (0..section.loops.len()).map(move |at| (row, section, at)));
        let stretches = loops.flat_map(move |(row, section, at)| {
            let top = index.prefix(row).unwrap_or(0.) + section.top(at);
            let edge = |row| top + section.sum(at, 0..row);
            let Loop { built, rows, .. } = &section.loops[at];
            [[0, built.start], [built.end, rows.len()]].map(|rows| rows.map(edge))
        });
        stretches.filter(|[top, bottom]| top < bottom)
    }
}

#[test]
fn a_section_index_skips_hidden_rows_and_shares_confirmed_heights() {
    let mut section = Section::new(&Value::Number(0.), 0, ROW);
    let mut rows = Loop::new("rows");
    let len = WHOLE + 1;
    rows.take(Occurrences {
        len,
        keyed: (0..len)
            .map(|i| {
                let key = Value::Number(i as f64);
                let row = Keyed {
                    identity: Rc::from(i.to_string()),
                    key: key.clone(),
                    item: key,
                    bytes: 0,
                    own: true,
                };
                (i, row)
            })
            .collect(),
        runs: None,
    });
    rows.measure(0, 40., ROW);
    rows.measure(1, 0., ROW);
    rows.index(ROW);
    assert!(rows.indexed);
    section.loops.push(rows);
    assert_eq!(section.row_at(40.), Some((0, 2)));
    assert_eq!(section.sum(0, 1..3), ROW);

    let mut next = section.clone();
    let rows = &mut next.loops[0];
    rows.measure(0, 40., ROW);
    assert!(Rc::ptr_eq(&rows.extents, &section.loops[0].extents));
    rows.measure(0, 40.1, ROW);
    assert!(!rows.indexed);
    rows.index(ROW);
    assert!(!rows.indexed);
    assert_eq!(next.row_at(40.), Some((0, 0)));
    assert_eq!(section.row_at(40.), Some((0, 2)));
}

#[test]
fn confirming_a_row_estimate_keeps_the_section_index() {
    let mut rows = Loop::new("rows");
    rows.extents = Rc::new(vec![Extent::default(); WHOLE + 1]);
    rows.index(32.);
    rows.measure(1, 32., 32.);
    assert!(rows.indexed);
    let row = rows.extents[1];
    assert!(row.known && row.fresh && row.seen);

    rows.measure(2, 31., 32.);
    assert!(!rows.indexed);
    rows.index(33.);
    assert_eq!(rows.extents[2].end, 33. + 32. + 31.);
    rows.measure(3, 33., 33.);
    assert!(rows.indexed);
}

#[test]
fn a_value_refresh_keeps_the_height_index_and_moves_follow_row_identity() {
    let edit = |len: usize| {
        let mut rows = Loop::new("rows");
        let refresh = |items: Vec<usize>, value| Occurrences {
            len: items.len(),
            keyed: items
                .into_iter()
                .enumerate()
                .map(|(i, id)| {
                    (
                        i,
                        Keyed {
                            identity: Rc::from(id.to_string()),
                            key: Value::Number(id as f64),
                            item: Value::Number(value),
                            bytes: 0,
                            own: true,
                        },
                    )
                })
                .collect(),
            runs: None,
        };
        rows.take(refresh((0..len).collect(), 1.));
        let mid = len / 2;
        rows.measure(mid, 12., ROW);
        rows.measure(mid + 1, 24., ROW);
        rows.index(ROW);
        rows.held = Some(1);
        let before = rows.extents.clone();
        rows.take(refresh((0..len).collect(), 2.));
        assert!(Rc::ptr_eq(&before, &rows.extents));
        assert!(rows.indexed);
        assert_eq!(rows.held, Some(1));
        let mut moved: Vec<_> = (0..len).collect();
        moved.swap(mid, mid + 1);
        moved.insert(mid + 1, len);
        let next = refresh(moved, 3.);
        let allocations = crate::state::work_tests::allocations(|| rows.take(next));
        assert!(!rows.indexed);
        assert_eq!(rows.held, None);
        assert_eq!(rows.extents[mid].size, 24.);
        assert!(!rows.extents[mid + 1].known);
        assert_eq!(rows.extents[mid + 2].size, 12.);
        rows.take(refresh(Vec::new(), 4.));
        assert!(rows.extents.is_empty());
        assert!(allocations > 0);
        allocations
    };
    assert_eq!(edit(WHOLE + 2), edit(512));
}
