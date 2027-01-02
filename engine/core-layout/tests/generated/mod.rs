//! The generator both laws of the kept job draw from (LLP 1190 C4, C5).
//!
//! A box's kind is drawn from `LayoutKind::ALL`, the table a plan's kinds are read
//! through, and a restyle from `style_ir::admitted::layout_values`, every property
//! value admission accepts that reaches the driver. The edits are every one the core
//! hands the driver: an insertion of any kind under any box that holds children (a
//! caption under a native button), a removal that promotes children or a caption to
//! roots, a removal of a whole subtree, a restyle, a text, a kind that turns between
//! text and absent text, between field and text area and between box and dialog, a
//! viewport, and a keyed row inserted, moved and deleted. In some sequences a host covers
//! boxes and sets pages aside too (`pages`), and some start from a long list (`lists`).
//! Some draw inline flex boxes, over the driver that only a plan with `inline-flex` links.
//! The layout is read once a turn or after every edit, and done whole or in steps. Half the
//! sequences, and all that start from a list, measure with the core's own monospace grid,
//! whose answer depends on the offered width. The others measure with a grid that also moves
//! a first line. That one is a custom measurer, whose answers the solvers' short paths do not
//! take; those of the core's grid and of a platform's text they do. `Coverage` counts what
//! was generated, and its check fails for a kind, an edit or a property never produced, and when
//! no inline flex box took part in a line.
#![allow(dead_code)]
pub mod lists;
mod moves;
pub mod pages;
use exact_core::{
    codec::{FieldDesc, TypeDesc, WireKind},
    keyed::{KeyedEdit, KeyedReceipt, RowBinding, RowSchema, Scalar},
    layout_seam::{
        Constraints, DriverStats, Grid, GridMeasure, LayoutDelta, LayoutDriver, LayoutFlush,
        LayoutKind, LayoutRefusalKey, MeasureFont, Measurement, TextSource,
    },
    scene_delta::StringProperty,
    style_ir::*,
    CoreFault, CoreSession, CoreVerdict, RefusalCause, SlotId,
};
use exact_core_layout::{inspectable_driver, inspectable_inline_driver, CoreLayoutDriver};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Seed {
    None,
    /// The second frame of each later flush is withheld.
    StaleFrame,
    /// A rollback leaves one text as the turn set it.
    LeftEdit,
    /// A box whose frame stands keeps the scroll range it last published.
    StaleScroll,
    /// Every seventh flush is refused by name, where a fresh session lays out.
    RefusesAlone,
}

/// What a sequence draws from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Draw {
    Boxes,
    /// Boxes that a host also covers and sets aside as pages.
    Pages,
    /// A long list, most of whose edits set a text.
    Lists,
    /// Boxes, most of whose edits change nothing but the insets of one.
    Moves,
    /// Boxes, some of them inline flex, over the driver that a plan with `inline-flex` links.
    Lines,
}

const INLINE_FLEX: (StylePropId, StyleValue) = (
    StylePropId::DISPLAY,
    StyleValue::Display(Display::InlineFlex),
);

/// The edits a generated turn makes, by name.
pub const EDITS: [&str; 22] = [
    "insert",
    "insert a caption",
    "remove, promoting children",
    "remove, promoting a caption",
    "remove a subtree",
    "restyle",
    "text",
    "text made absent",
    "text made present",
    "field made multiline",
    "field made single-line",
    "viewport",
    "keyed insert",
    "keyed move",
    "keyed delete",
    "box made a dialog",
    "dialog made a box",
    "box covered",
    "covered box shown",
    "page set aside",
    "page put back",
    "box moved",
];
/// The driver's entry points, each of which the generated turns must reach.
pub const DRIVER: [&str; 10] = [
    "mount",
    "unmount",
    "place_before",
    "set_style",
    "set_text",
    "set_kind",
    "constrain_root",
    "set_covered",
    "set_aside",
    "move_box",
];

/// What the generated turns produced, counted.
#[derive(Clone)]
pub struct Coverage {
    pub kinds: [usize; LayoutKind::ALL.len()],
    pub roots: [usize; LayoutKind::ALL.len()],
    pub edits: [usize; EDITS.len()],
    pub driver: [usize; DRIVER.len()],
    pub properties: BTreeMap<StylePropId, usize>,
    pub measurers: [usize; 2],
    /// Inline flex boxes in a block, counted after each turn that is kept.
    pub inline_flex: usize,
    pub unsent_promotions_in_flight: usize,
}

impl Default for Coverage {
    fn default() -> Self {
        Self {
            kinds: [0; LayoutKind::ALL.len()],
            roots: [0; LayoutKind::ALL.len()],
            edits: [0; EDITS.len()],
            driver: [0; DRIVER.len()],
            properties: BTreeMap::new(),
            measurers: [0; 2],
            inline_flex: 0,
            unsent_promotions_in_flight: 0,
        }
    }
}

impl Coverage {
    pub fn add(&mut self, other: &Coverage) {
        let sum = |a: &mut [usize], b: &[usize]| a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        self.inline_flex += other.inline_flex;
        self.unsent_promotions_in_flight += other.unsent_promotions_in_flight;
        sum(&mut self.kinds, &other.kinds);
        sum(&mut self.roots, &other.roots);
        sum(&mut self.edits, &other.edits);
        sum(&mut self.driver, &other.driver);
        sum(&mut self.measurers, &other.measurers);
        for (p, n) in &other.properties {
            *self.properties.entry(*p).or_default() += n;
        }
    }

    /// Every kind, edit, driver entry point and property of the tables, each produced;
    /// the missing ones by name otherwise.
    pub fn missing(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, kind) in LayoutKind::ALL.iter().enumerate() {
            if self.kinds[i] == 0 {
                out.push(format!("kind {kind:?}"));
            }
            if self.roots[i] == 0 {
                out.push(format!("root of kind {kind:?}"));
            }
        }
        for (i, edit) in EDITS.iter().enumerate() {
            if self.edits[i] == 0 {
                out.push(format!("edit {edit}"));
            }
        }
        for (i, entry) in DRIVER.iter().enumerate() {
            if self.driver[i] == 0 {
                out.push(format!("driver {entry}"));
            }
        }
        let table = admitted::layout_values();
        for (property, _) in &table {
            if self.properties.get(property).copied().unwrap_or(0) == 0 {
                out.push(format!("property {property:?}"));
            }
        }
        for property in [
            StylePropId::GRID_COLUMNS,
            StylePropId::GRID_ROWS,
            StylePropId::ORDER,
            StylePropId::LINE_CLAMP,
        ] {
            if !table.iter().any(|(p, _)| *p == property) {
                out.push(format!("restyle table lacks {property:?}"));
            }
        }
        if self.measurers.contains(&0) {
            out.push("a measurer".into());
        }
        if self.inline_flex == 0 {
            out.push("an inline flex box in a line".into());
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn summary(&self) -> String {
        format!(
            "{} kinds, {} edits, {} driver entry points, {} properties ({} values); turns by edit {:?}",
            self.kinds.iter().filter(|&&n| n > 0).count(),
            self.edits.iter().filter(|&&n| n > 0).count(),
            self.driver.iter().filter(|&&n| n > 0).count(),
            self.properties.len(),
            admitted::layout_values().len(),
            self.edits,
        )
    }
}

/// What the double keeps for the law to read: each box's last frame, what a rollback
/// left different, and what reached the driver.
#[derive(Default)]
pub struct Seen {
    pub frames: HashMap<SlotId, LayoutDelta>,
    pub left: Vec<String>,
    pub rollbacks: usize,
    pub coverage: Coverage,
}

pub struct Probe {
    inner: CoreLayoutDriver,
    seed: Seed,
    seen: Rc<RefCell<Seen>>,
    before: Option<(String, HashMap<SlotId, LayoutDelta>)>,
    /// The styles that the driver has lent, now and before the turn.
    lent: [HashMap<SlotId, Rc<ComputedStyle>>; 2],
    flushes: u32,
    retexted: Option<SlotId>,
}

impl Probe {
    fn count(&self, entry: usize) {
        self.seen.borrow_mut().coverage.driver[entry] += 1;
    }
    /// Starts a flush: `emit` with the frames kept in `seen`, and what the seed does to them.
    fn watched<'a>(
        &mut self,
        emit: &'a mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> Result<impl FnMut(LayoutDelta) -> Result<(), CoreFault> + 'a, CoreFault> {
        self.flushes += 1;
        if self.seed == Seed::RefusesAlone && self.flushes % 7 == 3 {
            let key = exact_core::layout_seam::LayoutRefusalKey::ReverseScroll;
            return Err(CoreFault::LayoutRefused(key));
        }
        let withhold = self.seed == Seed::StaleFrame && self.flushes > 1;
        let stale = self.seed == Seed::StaleScroll;
        let seen = self.seen.clone();
        let mut emitted = 0;
        Ok(move |mut delta: LayoutDelta| {
            emitted += 1;
            if withhold && emitted == 2 {
                return Ok(());
            }
            if let Some(last) = seen.borrow().frames.get(&delta.id) {
                if stale && last.rect == delta.rect {
                    delta.interior = last.interior;
                }
            }
            seen.borrow_mut().frames.insert(delta.id, delta);
            emit(delta)
        })
    }
}

impl LayoutDriver for Probe {
    fn set_root_font(
        &mut self,
        body: exact_core::style_ir::BodyFont,
    ) -> Result<bool, exact_core::CoreFault> {
        self.inner.set_root_font(body)
    }
    fn set_text_source(&mut self, source: &TextSource) {
        self.inner.set_text_source(source);
    }

    fn retire(self: Box<Self>) -> exact_core::layout_seam::LayoutRetirement {
        Box::new(self.inner).retire()
    }

    fn settle(&mut self) {
        self.inner.settle();
    }
    fn begin(&mut self) {
        // A rollback restores the settled job the turn begins from.
        self.inner.settle();
        self.before = Some((self.inner.state_text(), self.seen.borrow().frames.clone()));
        self.retexted = None;
        self.lent[1] = self.lent[0].clone();
        self.inner.begin()
    }
    fn commit(&mut self) -> bool {
        self.inner.commit()
    }
    fn rollback(&mut self) -> Option<u64> {
        let replayed = self.inner.rollback()?;
        self.lent[0] = self.lent[1].clone();
        if let (Seed::LeftEdit, Some(id)) = (self.seed, self.retexted) {
            self.inner.begin();
            self.inner.set_text(id, "left by the seed").unwrap();
            while !self.inner.commit() {}
        }
        let mut seen = self.seen.borrow_mut();
        seen.rollbacks += 1;
        if let Some((before, frames)) = self.before.take() {
            seen.frames = frames;
            let after = self.inner.state_text();
            // The records of a resize may wait for the next turn, which does not undo them.
            if before != after && !before.contains("\nwaits ") {
                let pair = before.lines().zip(after.lines()).find(|(a, b)| a != b);
                let (a, b) = pair.unwrap_or(("(fewer lines)", "(more lines)"));
                let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
                let from = same.saturating_sub(70);
                let cut = |line: &str| line.chars().skip(from).take(240).collect::<String>();
                seen.left
                    .push(format!("before: {}\n  after:  {}", cut(a), cut(b)));
            }
        }
        Some(replayed)
    }
    fn mount(
        &mut self,
        id: SlotId,
        parent: Option<SlotId>,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &str,
        root_space: Option<Constraints>,
    ) -> Result<bool, CoreFault> {
        self.count(0);
        let at = LayoutKind::ALL.iter().position(|&k| k == kind).unwrap();
        let mut seen = self.seen.borrow_mut();
        seen.coverage.kinds[at] += 1;
        if parent.is_none() {
            seen.coverage.roots[at] += 1;
        }
        drop(seen);
        self.inner.mount(id, parent, kind, style, text, root_space)
    }
    fn unmount(&mut self, id: SlotId) -> Result<bool, CoreFault> {
        self.count(1);
        while !self.inner.unmount(id)? {}
        Ok(true)
    }
    fn place_before(
        &mut self,
        id: SlotId,
        parent: SlotId,
        before: Option<SlotId>,
    ) -> Result<(), CoreFault> {
        self.count(2);
        self.inner.place_before(id, parent, before)
    }
    fn set_style(&mut self, id: SlotId, style: &ComputedStyle) -> Result<(), CoreFault> {
        self.set_and_retain_style(id, style).map(drop)
    }
    /// A box whose insets alone change is moved where the driver can, as the session asks it to.
    fn set_and_retain_style(
        &mut self,
        id: SlotId,
        style: &ComputedStyle,
    ) -> Result<Option<Rc<ComputedStyle>>, CoreFault> {
        if let Some(from) = self.lent[0].get(&id).cloned() {
            let mut to = (*from).clone();
            to.insets = style.insets;
            let to = Rc::new(to);
            if *to == *style && *to != *from && self.inner.move_box(id, &from, &to)? {
                self.count(9);
                self.lent[0].insert(id, to.clone());
                return Ok(Some(to));
            }
        }
        self.count(3);
        let lent = self.inner.set_and_retain_style(id, style)?;
        match &lent {
            Some(lent) => self.lent[0].insert(id, lent.clone()),
            None => self.lent[0].remove(&id),
        };
        Ok(lent)
    }
    fn set_text(&mut self, id: SlotId, text: &str) -> Result<bool, CoreFault> {
        self.count(4);
        self.retexted = Some(id);
        self.inner.set_text(id, text)
    }
    fn set_kind(&mut self, id: SlotId, kind: LayoutKind) -> Result<(), CoreFault> {
        self.count(5);
        self.inner.set_kind(id, kind)
    }
    fn constrain_root(&mut self, id: SlotId, space: Constraints) -> Result<(), CoreFault> {
        self.count(6);
        self.inner.constrain_root(id, space)
    }
    fn set_covered(&mut self, id: SlotId, covered: bool) -> Result<(), CoreFault> {
        self.count(7);
        self.inner.set_covered(id, covered)
    }
    fn set_aside(&mut self, page: SlotId, aside: bool) -> Result<(), CoreFault> {
        self.count(8);
        self.inner.set_aside(page, aside)
    }
    fn flush<'a>(
        &'a mut self,
        text: &'a TextSource,
        emit: &'a mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> LayoutFlush<'a> {
        Box::pin(async move {
            let mut emit = self.watched(emit)?;
            self.inner.flush(text, &mut emit).await
        })
    }
    /// Every second flush runs in steps: a turn may follow a layout done either way.
    fn flush_sync(
        &mut self,
        text: &TextSource,
        emit: &mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> Result<DriverStats, CoreFault> {
        let mut emit = self.watched(emit)?;
        if self.flushes % 2 == 1 {
            return self.inner.flush_sync(text, &mut emit);
        }
        let mut steps = self.inner.flush(text, &mut emit);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(stats) = steps.as_mut().poll(&mut cx) {
                break stats;
            }
        }
    }
}

/// A monospace host whose first line sits higher for a text that begins with `b`:
/// `a` and `b` measure the same box and differ only in that baseline.
struct Host;
impl GridMeasure for Host {
    fn measure(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        let font = font.size.units;
        let advance = (font / 2).max(1);
        let wrap = (width / advance).max(1) as usize;
        let count = text.chars().count();
        let lines = count.max(1).div_ceil(wrap) as i32;
        Ok(Measurement {
            width: (count.min(wrap) as i32 * advance).min(width),
            height: lines * font,
            baseline: if text.starts_with('b') {
                font / 2
            } else {
                font - font / 4
            },
        })
    }
}

/// A session over the full solver set's driver, measured by the core's monospace grid
/// (`measurer` 0) or by `Host` (1).
pub fn session(seed: Seed, measurer: usize) -> (CoreSession, Rc<RefCell<Seen>>) {
    session_over(inspectable_driver(), seed, measurer)
}

/// The session that a sequence of `draw` runs in, and the fresh ones it is compared with.
pub fn session_of(draw: Draw, seed: Seed, measurer: usize) -> (CoreSession, Rc<RefCell<Seen>>) {
    if draw == Draw::Lines {
        return session_over(inspectable_inline_driver::<true, true>(), seed, measurer);
    }
    session(seed, measurer)
}

fn session_over(
    driver: CoreLayoutDriver,
    seed: Seed,
    measurer: usize,
) -> (CoreSession, Rc<RefCell<Seen>>) {
    let seen = Rc::new(RefCell::new(Seen::default()));
    seen.borrow_mut().coverage.measurers[measurer] += 1;
    let mut s = if measurer == 0 {
        CoreSession::new(1)
    } else {
        CoreSession::with_text_measurer(1, Box::new(Grid(Host)))
    };
    // The admitted column template the restyle table declares, linked as a plan links it.
    use exact_core_layout::templates::{Breadth, Track};
    let columns = [Track::Size(Breadth::Fr(1.)), Track::Size(Breadth::Px(24.))];
    s.set_layout_driver(Some(Box::new(Probe {
        inner: driver.with_tracks(BTreeMap::from([(1, columns.into())])),
        seed,
        seen: seen.clone(),
        before: None,
        lent: Default::default(),
        flushes: 0,
        retexted: None,
    })));
    (s, seen)
}

pub fn site(rules: &[(StylePropId, StyleValue)]) -> StyleSite {
    let rules: Vec<_> = rules
        .iter()
        .enumerate()
        .map(|(order, &(property, value))| StyleRule {
            selector: Selector::default(),
            specificity: 1,
            order: order as u32,
            property,
            operand: StyleOperand::Value(value),
        })
        .collect();
    StyleSite::new(StyleIr::compile(&rules).unwrap())
}

pub const TEXTS: [&str; 7] = [
    "a",
    "b",
    "Row",
    "A longer title that wraps",
    "A title long enough to wrap over three lines of a narrow column",
    "",
    "bb",
];

/// The shapes the earlier law drew, which a box's declarations start from: roots that
/// are a flex column, a block, a grid, right-to-left or absolutely positioned; boxes
/// shorter than a line, scrolling, positioned and aligned.
fn shape(variant: usize) -> Vec<(StylePropId, StyleValue)> {
    use StylePropId as P;
    let length = |units: i32| StyleValue::Length(units * 64);
    let display = |d| (P::DISPLAY, StyleValue::Display(d));
    let column = (
        P::FLEX_DIRECTION,
        StyleValue::FlexDirection(FlexDirection::Column),
    );
    let rtl = (P::DIRECTION, StyleValue::Direction(Direction::Rtl));
    let position = |keyword| (P::POSITION, StyleValue::Keyword(keyword));
    match variant {
        0 => vec![display(Display::Flex), column],
        1 => vec![],
        2 => vec![display(Display::Grid)],
        3 => vec![display(Display::Flex), column, rtl],
        4 => vec![
            position(2),
            (P::LEFT, length(10)),
            (P::TOP, length(20)),
            (P::WIDTH, length(30)),
            (P::HEIGHT, length(40)),
        ],
        5 => vec![rtl, (P::WIDTH, length(30))],
        6 => vec![(P::HEIGHT, length(40))],
        7 => vec![(P::PADDING, length(6))],
        8 => vec![
            (P::OVERFLOW_Y, StyleValue::Keyword(2)),
            (P::HEIGHT, length(30)),
        ],
        9 => vec![position(1), (P::TOP, length(4)), (P::PADDING, length(2))],
        10 => vec![
            display(Display::Flex),
            (P::GAP, length(4)),
            (P::PADDING, length(3)),
            (P::BORDER, length(1)),
        ],
        11 => vec![(P::HEIGHT, length(5))],
        _ => vec![
            position(2),
            (P::RIGHT, length(4)),
            (P::BOTTOM, length(6)),
            (P::WIDTH, length(20)),
            (P::HEIGHT, length(10)),
        ],
    }
}
const SHAPES: usize = 13;

/// One box of the generated state, from which a fresh session is built.
#[derive(Clone)]
pub struct Item {
    pub kind: LayoutKind,
    pub style: Vec<(StylePropId, StyleValue)>,
    pub text: usize,
    pub parent: Option<usize>,
    /// A root's viewport width; a box left without a parent has none.
    pub width: i32,
    pub alive: bool,
    /// Its place among its siblings.
    pub rank: u64,
    /// It holds a keyed collection, whose rows are its only children.
    pub holder: bool,
    /// A row of its parent's collection, by key.
    pub row: Option<u32>,
    /// A host has covered it, or set it aside as a page (`pages`).
    pub covered: bool,
    pub aside: bool,
}

#[derive(Clone, Debug)]
pub enum Op {
    Add(usize),
    /// A container holding a keyed collection.
    AddHolder(usize),
    Restyle(usize, Vec<(StylePropId, StyleValue)>),
    Retext(usize, usize),
    /// Text made present (`true`) or absent; a field made multiline or single-line.
    Present(usize, bool),
    Multiline(usize, bool),
    /// A box made a dialog, or a dialog a box again.
    Modal(usize, bool),
    /// Remove one box; its children stay, without a parent. The engine itself removes a box
    /// with everything in it.
    Remove(usize),
    /// Remove a box and everything in it, leaves first.
    RemoveTree(usize),
    Resize(usize, i32),
    /// A row inserted into a holder's collection at a place among its rows.
    KeyedInsert(usize, u32),
    /// A row moved to a place among its siblings after its removal.
    KeyedMove(usize, u32),
    /// A box covered or shown again, and a page set aside or put back.
    Cover(usize, bool),
    Aside(usize, bool),
}

pub fn space(width: i32) -> Constraints {
    if width == 0 {
        Constraints::default()
    } else {
        Constraints::new(width * 64, 640 * 64)
    }
}

pub fn subtree(items: &[Item], root: usize, out: &mut Vec<usize>) {
    for child in children(items, root) {
        subtree(items, child, out);
    }
    out.push(root);
}

/// A box's live children in their order.
pub fn children(items: &[Item], parent: usize) -> Vec<usize> {
    let mut out: Vec<usize> = (0..items.len())
        .filter(|&c| items[c].alive && items[c].parent == Some(parent))
        .collect();
    out.sort_by_key(|&c| items[c].rank);
    out
}

const KEYED: TypeDesc = TypeDesc {
    tag: 31,
    version: 1,
    fields: &[
        FieldDesc {
            id: 1,
            wire_kind: WireKind::U32,
            offset: 0,
            max_len: 4,
        },
        FieldDesc {
            id: 2,
            wire_kind: WireKind::Utf8,
            offset: 4,
            max_len: 2048,
        },
    ],
};

/// How a turn ends: kept, refused before any layout, or refused after its layout is read
/// at its end. `Each`: with a layout read after every edit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Keep,
    KeepEach,
    Fault,
    LaidOut,
    LaidOutEach,
}

/// Run a turn's edits in one transaction, each against the state the edits before it
/// left (`replay` holds each edit with the state before it). `keyed` says whether a
/// holder is built with its collection (the live session) or as a plain container
/// whose rows are plain texts (a fresh one).
pub fn turn(
    s: &mut CoreSession,
    replay: &[(Op, Vec<Item>)],
    after: &[Item],
    ids: &mut Vec<Option<SlotId>>,
    end: End,
    keyed: bool,
) -> Result<(), CoreVerdict> {
    let allowed = s.limits().committed_effects;
    let late = matches!(end, End::LaidOut | End::LaidOutEach);
    if late {
        s.limits().committed_effects = 0;
    }
    let mut made = ids.clone();
    made.resize(after.len(), None);
    let verdict = s.turn(|t| {
        if late {
            t.propose_effect(1)?;
        }
        for (i, (op, state)) in replay.iter().enumerate() {
            let id = |at: usize| made[at].ok_or(CoreFault::StaleSlot);
            // The state that this edit leaves. `build_order` gives none: all is in its last.
            let left = replay.get(i + 1).map(|(_, state)| state);
            let left = left.filter(|state| !state.is_empty());
            let left = left.map_or(after, |state| state);
            let mount = |t: &mut exact_core::Turn, made: &[Option<SlotId>], at: usize| {
                let item = &left[at];
                let parent = item.parent.map(|p| made[p].ok_or(CoreFault::StaleSlot));
                let parent = parent.transpose()?;
                let text = if item.kind.is_text() {
                    TEXTS[item.text]
                } else {
                    ""
                };
                t.layout_node(
                    text,
                    parent,
                    item.kind,
                    space(item.width),
                    site(&item.style),
                )
            };
            match *op {
                Op::KeyedInsert(at, place) => {
                    let item = &left[at];
                    let parent = item.parent.unwrap();
                    let base = t.collection(id(parent)?).ok_or(CoreFault::StaleBase)?;
                    let base = base.base();
                    let fields = vec![
                        Scalar::U32(item.row.unwrap()),
                        Scalar::Utf8(TEXTS[item.text].into()),
                    ];
                    t.apply_keyed(KeyedReceipt {
                        base,
                        edits: vec![KeyedEdit::Insert { at: place, fields }],
                    })?;
                    let c = t.collection(id(parent)?).ok_or(CoreFault::StaleBase)?;
                    made[at] = Some(c.order().select_logical(place)?);
                }
                Op::Add(at) | Op::AddHolder(at) => {
                    made[at] = Some(mount(t, &made, at)?);
                    if keyed && left[at].holder {
                        let schema = RowSchema {
                            desc: KEYED,
                            key_field: 0,
                        };
                        t.mount_collection(made[at].unwrap(), schema, RowBinding::text(1))?;
                    }
                }
                Op::Restyle(at, ref style) => t.set_layout_style(id(at)?, site(style))?,
                Op::Retext(at, text) => t.set_text(id(at)?, TEXTS[text])?,
                Op::Present(at, present) => t.text_present(id(at)?, present)?,
                Op::Multiline(at, multiline) => {
                    let tag = if multiline { "textarea" } else { "input" };
                    t.set_string_property(id(at)?, StringProperty::SemanticTag, tag)?
                }
                Op::Modal(at, modal) => t.dialog_block(id(at)?, modal)?,
                Op::Remove(at) => t.remove(id(at)?)?,
                Op::RemoveTree(at) => {
                    let mut order = Vec::new();
                    subtree(state, at, &mut order);
                    for at in order {
                        t.remove(id(at)?)?;
                    }
                }
                Op::Resize(at, width) => t.constrain_root(id(at)?, space(width))?,
                Op::Cover(at, covered) => t.set_covered(id(at)?, covered)?,
                Op::Aside(at, aside) => t.set_aside(id(at)?, aside)?,
                Op::KeyedMove(at, place) => {
                    let parent = state[at].parent.unwrap();
                    let base = t.collection(id(parent)?).ok_or(CoreFault::StaleBase)?;
                    let base = base.base();
                    t.apply_keyed(KeyedReceipt {
                        base,
                        edits: vec![KeyedEdit::Move {
                            id: id(at)?,
                            dest_after_removal: place,
                        }],
                    })?
                }
            }
            if matches!(end, End::KeepEach | End::LaidOutEach) {
                let live = made.iter().zip(left).filter(|(_, item)| item.alive);
                if let Some(any) = live.filter_map(|(id, _)| *id).next() {
                    t.layout_rect(any)?;
                }
            }
        }
        match end {
            End::Keep | End::KeepEach => Ok(()),
            End::Fault => Err(CoreFault::BudgetExceeded),
            End::LaidOut | End::LaidOutEach => {
                let any = made.iter().flatten().next().copied();
                let any = any.ok_or(CoreFault::StaleSlot)?;
                t.into_view(|q| q.layout(any).map(|_| ()))
            }
        }
    });
    s.limits().committed_effects = allowed;
    if verdict.is_ok() {
        *ids = made;
    }
    verdict.map(|_| ())
}

/// Every live box in an order a fresh session can mount it: each root, then its
/// children in their order, depth first; then the covered boxes are covered. A `keyed`
/// session gets the rows of a holder through its collection.
pub fn build_order(items: &[Item], keyed: bool) -> Vec<(Op, Vec<Item>)> {
    fn visit(items: &[Item], at: usize, keyed: bool, out: &mut Vec<Op>) {
        let item = &items[at];
        if item.row.is_some() && keyed {
            let place = children(items, item.parent.unwrap());
            let place = place.iter().position(|&row| row == at).unwrap();
            out.push(Op::KeyedInsert(at, place as u32));
            out.push(Op::Restyle(at, item.style.clone()));
            if item.kind == LayoutKind::AbsentText {
                out.push(Op::Present(at, false));
            }
        } else {
            out.push(Op::Add(at));
        }
        for child in children(items, at) {
            visit(items, child, keyed, out);
        }
    }
    let mut out = Vec::new();
    let live = || (0..items.len()).filter(|&at| items[at].alive);
    for at in live().filter(|&at| items[at].parent.is_none()) {
        visit(items, at, keyed, &mut out);
    }
    out.extend(
        live()
            .filter(|&at| items[at].covered)
            .map(|at| Op::Cover(at, true)),
    );
    out.into_iter().map(|op| (op, Vec::new())).collect()
}

/// What is published for each live box, in the state's order: its output whole with
/// its parent by position, its scroll port, and the driver's last frame for it.
pub fn published(
    s: &CoreSession,
    seen: &Seen,
    items: &[Item],
    ids: &[Option<SlotId>],
) -> Vec<String> {
    let mut out = Vec::new();
    for (at, item) in items.iter().enumerate() {
        let Some(id) = ids.get(at).copied().flatten().filter(|_| item.alive) else {
            continue;
        };
        let mut layout = s.reader().get(id).and_then(|row| row.layout);
        let parent = layout.as_mut().and_then(|l| l.parent.take());
        let parent = parent.and_then(|p| ids.iter().position(|&id| id == Some(p)));
        // A box no frame was emitted for is as its row began: not laid out.
        let frame = seen.frames.get(&id).map_or_else(Default::default, |f| {
            (f.rect, f.baseline, f.first_line, f.participates, f.interior)
        });
        let port = s.scroll_port(id).map(|p| {
            (
                p.left.to_bits(),
                p.top.to_bits(),
                p.width.to_bits(),
                p.height.to_bits(),
                p.maximum.to_bits(),
            )
        });
        out.push(format!(
            "box {at} ({:?}): {layout:?} in {parent:?} port {port:?} frame {frame:?}",
            item.kind
        ));
    }
    out
}

/// What one sequence did: boxes compared, turns kept, refused part-way, refused
/// wholly, refused by a solver (with the fresh session refusing alike), and rollbacks
/// of a turn's prefixes compared whole.
pub type Counts = [usize; 6];

/// Apply an edit to the generated state.
pub fn apply(items: &mut Vec<Item>, op: &Op, made: Option<Item>) {
    match *op {
        Op::Add(_) | Op::AddHolder(_) | Op::KeyedInsert(..) => items.extend(made),
        Op::Restyle(at, ref style) => items[at].style = style.clone(),
        Op::Retext(at, text) => items[at].text = text,
        Op::Present(at, present) => {
            items[at].kind = if present {
                LayoutKind::Text
            } else {
                LayoutKind::AbsentText
            }
        }
        Op::Multiline(at, multiline) => {
            items[at].kind = if multiline {
                LayoutKind::TextArea
            } else {
                LayoutKind::Field
            }
        }
        Op::Modal(at, modal) => {
            items[at].kind = if modal {
                LayoutKind::Dialog
            } else {
                LayoutKind::Container
            }
        }
        Op::Remove(at) => {
            items[at].alive = false;
            for child in 0..items.len() {
                if items[child].parent == Some(at) && items[child].alive {
                    items[child].parent = None;
                    items[child].width = 0;
                    items[child].row = None;
                }
            }
        }
        Op::RemoveTree(at) => {
            let mut gone = Vec::new();
            subtree(items, at, &mut gone);
            gone.into_iter().for_each(|i| items[i].alive = false);
        }
        Op::Resize(at, width) => items[at].width = width,
        Op::Cover(at, covered) => items[at].covered = covered,
        Op::Aside(at, aside) => items[at].aside = aside,
        Op::KeyedMove(at, place) => {
            let parent = items[at].parent.unwrap();
            let mut order = children(items, parent);
            order.retain(|&c| c != at);
            order.insert(place as usize, at);
            for (rank, c) in order.into_iter().enumerate() {
                items[c].rank = rank as u64 * 2;
            }
        }
    }
}

/// The generated state on one line: each live box, its kind, parent, width, text and
/// declarations.
pub fn state_text(items: &[Item]) -> String {
    let live = (0..items.len()).filter(|&at| items[at].alive);
    let boxes: Vec<String> = live
        .map(|at| {
            let item = &items[at];
            let covered = if item.covered { "covered " } else { "" };
            let aside = if item.aside { "aside " } else { "" };
            format!(
                "{at} {:?} in {:?} rank {} width {} text {} {covered}{aside}{:?}",
                item.kind, item.parent, item.rank, item.width, item.text, item.style
            )
        })
        .collect();
    boxes.join("; ")
}

/// A source of generated choices.
pub struct Bits(u64);
impl Bits {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn next(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound.max(1) as u64) as usize
    }
}

/// A box's declarations: one of the shapes, with up to two values of the admitted
/// table on top, each counted.
fn declarations(
    bits: &mut Bits,
    table: &[(StylePropId, StyleValue)],
    coverage: &mut Coverage,
    root: bool,
) -> Vec<(StylePropId, StyleValue)> {
    let mut style = shape(bits.next(if root { 6 } else { SHAPES }));
    for _ in 0..bits.next(3) {
        // A property with one value among hundreds would rarely come up by values alone.
        let (mut property, mut value) = table[bits.next(table.len())];
        if bits.next(2) == 0 {
            let properties = table.chunk_by(|a, b| a.0 == b.0);
            let values = properties
                .clone()
                .nth(bits.next(properties.count()))
                .unwrap();
            (property, value) = values[bits.next(values.len())];
        }
        *coverage.properties.entry(property).or_default() += 1;
        style.push((property, value));
    }
    if table.contains(&INLINE_FLEX) && bits.next(3) == 0 {
        style.push(INLINE_FLEX);
    }
    // The compiler lets only a block choose among its children (LLP 1186.009, D4).
    if ![Display::Block, Display::None].contains(&display_of(&style)) {
        style.retain(|(p, _)| *p != StylePropId::VIEW_THAT_FITS);
    }
    style
}

fn display_of(style: &[(StylePropId, StyleValue)]) -> Display {
    let mut displays = style.iter().rev().filter_map(|(_, value)| match value {
        StyleValue::Display(display) => Some(*display),
        _ => None,
    });
    displays.next().unwrap_or(Display::Block)
}

/// The kind drawn for a child of `parent`. The compiler lets a table hold another only in its
/// caption or its cells.
fn within(parent: LayoutKind, kind: LayoutKind) -> LayoutKind {
    let holds = [LayoutKind::TableCaption, LayoutKind::TableCell].contains(&parent);
    if kind == LayoutKind::Table && parent.is_table_part() && !holds {
        return LayoutKind::Container;
    }
    kind
}

/// Whether a block holds the box as inline flex, so that it takes part in a line.
fn in_a_line(items: &[Item], item: &Item) -> bool {
    let block = |parent: &Item| {
        parent.kind == LayoutKind::Container && display_of(&parent.style) == Display::Block
    };
    item.alive
        && display_of(&item.style) == Display::InlineFlex
        && item.parent.is_some_and(|parent| block(&items[parent]))
}

#[path = "generate.rs"]
mod generate;
pub use generate::generate;

/// One generated sequence of `turns` turns from `seed_bits`, every turn compared with a
/// fresh session in the state it leaves. With `prefixes`, each turn is first rolled
/// back after every proper prefix of its edits, laid out or not, and the driver and
/// its job are compared whole with what they were before it.
pub fn sequence(
    seed_bits: u64,
    seed: Seed,
    turns: usize,
    prefixes: bool,
    draw: Draw,
    coverage: &mut Coverage,
) -> Result<Counts, String> {
    let measurer = match draw {
        Draw::Lists => 0,
        Draw::Boxes | Draw::Pages | Draw::Moves | Draw::Lines => (seed_bits as usize >> 3) & 1,
    };
    let (live, seen) = session_of(draw, seed, measurer);
    let how = (turns, prefixes, draw);
    let result = run(seed_bits, live, &seen, measurer, how, coverage);
    coverage.add(&seen.borrow().coverage);
    result
}

fn run(
    seed_bits: u64,
    mut live: CoreSession,
    seen: &Rc<RefCell<Seen>>,
    measurer: usize,
    (turns, prefixes, draw): (usize, bool, Draw),
    coverage: &mut Coverage,
) -> Result<Counts, String> {
    let mut table = admitted::layout_values();
    // A plan without `inline-flex` links a driver that refuses it, and its tables lack it.
    if draw != Draw::Lines {
        table.retain(|row| *row != INLINE_FLEX);
    }
    let mut bits = Bits::new(seed_bits);
    let mut items: Vec<Item> = Vec::new();
    let mut ids: Vec<Option<SlotId>> = Vec::new();
    let mut since = pages::Since::default();
    let mut counts = [0; 6];
    let mut presented = HashMap::new();
    let mut roots = Vec::new();
    let mut flight = None;
    let mut schedule = Bits::new(!seed_bits);
    let fail = |turn_index: usize, what: String| {
        format!("sequence {seed_bits:#x} turn {turn_index}: {what}")
    };
    for turn_index in 0..turns {
        let (replay, after) = generate(&mut bits, &items, &table, draw, coverage);
        let items_before = items.clone();
        // An unequal row already sent to the host and still parented in the
        // reader has an unsent update before this turn starts.
        let edited_children: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| {
                let id = ids[at]?;
                (flight.is_some()
                    && item.alive
                    && item.parent.is_some()
                    && presented
                        .get(&id)
                        .is_some_and(|old| live.reader().get(id).as_ref() != Some(old)))
                .then_some(at)
            })
            .collect();
        if prefixes && !items.is_empty() {
            for cut in 1..replay.len() {
                let state = replay[cut].1.clone();
                for end in [End::Fault, End::LaidOut, End::LaidOutEach] {
                    let verdict = turn(
                        &mut live,
                        &replay[..cut],
                        &state,
                        &mut ids.clone(),
                        end,
                        true,
                    );
                    counts[5] += 1;
                    if verdict.is_ok() {
                        return Err(fail(turn_index, "a refused prefix was kept".into()));
                    }
                    if let Some(left) = seen.borrow().left.first() {
                        let edits: Vec<&Op> = replay[..cut].iter().map(|(op, _)| op).collect();
                        return Err(fail(
                            turn_index,
                            format!(
                            "a rollback after {edits:?} ({end:?}) left the driver changed\n  {left}"
                        ),
                        ));
                    }
                }
            }
        }
        let end = if items.is_empty() {
            End::Keep
        } else {
            [
                End::Keep,
                End::Keep,
                End::Keep,
                End::Keep,
                End::KeepEach,
                End::Fault,
                End::LaidOut,
            ][bits.next(7)]
        };
        let rollbacks = seen.borrow().rollbacks;
        let verdict = turn(&mut live, &replay, &after, &mut ids, end, true);
        let edits: Vec<&Op> = replay.iter().map(|(op, _)| op).collect();
        let mut next = since.clone();
        next.keep(&replay, &after, end == End::KeepEach);
        match (&verdict, end) {
            (Ok(()), End::Keep | End::KeepEach) => {
                items = after.clone();
                coverage.inline_flex += items.iter().filter(|item| in_a_line(&items, item)).count();
                since = next;
                counts[1] += 1;
            }
            (Ok(()), _) => return Err(fail(turn_index, "a refused turn was kept".into())),
            (Err(kept), End::Keep | End::KeepEach) => {
                // The solver refused: a fresh session in the state the turn would
                // leave refuses alike, by the same name.
                let fresh_verdict = next.fresh(&after, draw, measurer).built;
                // A reversed scroller is refused when its style is written, so a turn that
                // only passes through one is refused too. No app's turn does: the engine
                // writes a box's direction once a turn, and not to a box the turn removes.
                let reversed = CoreFault::LayoutRefused(LayoutRefusalKey::ReverseScroll);
                let passed = || {
                    *kept == CoreVerdict::Refused(RefusalCause::Fault(reversed))
                        && replay
                            .iter()
                            .skip(1)
                            .map(|(_, items)| pages::Since::default().fresh(items, draw, measurer))
                            .any(|fresh| fresh.built.as_ref().err() == Some(kept))
                };
                if fresh_verdict.as_ref().err() != Some(kept) && !passed() {
                    return Err(fail(turn_index, format!(
                        "after {edits:?} the kept job refuses with {kept:?} and a fresh session gives {fresh_verdict:?}"
                    )));
                }
                counts[4] += 1;
            }
            (Err(_), _) => counts[if end == End::Fault { 2 } else { 3 }] += 1,
        }
        if verdict.is_err() && seen.borrow().rollbacks == rollbacks {
            return Err(fail(turn_index, "refused and not rolled back".into()));
        }
        if let Some(left) = seen.borrow().left.first() {
            return Err(fail(
                turn_index,
                format!("a rollback after {edits:?} left the driver changed\n  {left}"),
            ));
        }
        // A fresh session in the final state, built in one turn unless a page is aside.
        let pages::Fresh {
            session: fresh,
            seen: fresh_seen,
            ids: fresh_ids,
            built,
        } = since.fresh(&items, draw, measurer);
        if let Err(refused) = built {
            return Err(fail(
                turn_index,
                format!(
                "after {edits:?} the kept job lays out and a fresh session refuses with {refused:?}"
            ),
            ));
        }
        coverage.unsent_promotions_in_flight += edited_children
            .iter()
            .filter(|&&at| items[at].alive && items[at].parent.is_none())
            .count();
        let drain = turn_index + 1 == turns;
        if drain || schedule.next(3) == 0 {
            if let Some(epoch) = flight.take() {
                live.acknowledge(epoch).unwrap();
            }
        }
        if drain || schedule.next(2) == 0 {
            let can_take = flight.is_none();
            let revision = live.take_revision();
            if flight.is_some() && revision.is_some() {
                return Err(fail(turn_index, "took a second revision in flight".into()));
            }
            if let Some(revision) = revision {
                use exact_core::scene_delta::NodeEdit;
                flight = Some(revision.epoch);
                for (edit, splice) in revision.delta.records() {
                    if let Some(splice) = splice {
                        let index = splice.index as usize;
                        if index + splice.remove_count as usize > roots.len() {
                            return Err(fail(
                                turn_index,
                                "root splice outside presentation".into(),
                            ));
                        }
                        roots.splice(index..index + splice.remove_count as usize, splice.inserted);
                    }
                    match edit {
                        NodeEdit::Created(row) | NodeEdit::Updated(row) => {
                            presented.insert(row.id, row);
                        }
                        NodeEdit::Removed(id) => {
                            presented.remove(&id);
                        }
                    }
                }
            }
            if can_take {
                let mut expected_roots = Vec::new();
                let mut alive = 0;
                for (at, item) in items.iter().enumerate().filter(|(_, i)| i.alive) {
                    alive += 1;
                    let id = ids[at].unwrap();
                    let layout = presented.get(&id).and_then(|r| r.layout);
                    let expected = fresh
                        .reader()
                        .get(fresh_ids[at].unwrap())
                        .and_then(|r| r.layout);
                    if layout.map(|l| (l.parent, l.rect))
                        != expected.map(|l| (item.parent.and_then(|p| ids[p]), l.rect))
                    {
                        return Err(fail(
                            turn_index,
                            format!("published parent or rectangle of box {at}"),
                        ));
                    }
                    if item.parent.is_none() {
                        expected_roots.push(id);
                    }
                }
                expected_roots.sort_by_key(|id| id.slot);
                if roots != expected_roots || alive != presented.len() {
                    return Err(fail(
                        turn_index,
                        "published roots or row count differ from fresh".into(),
                    ));
                }
            }
        }
        let (a, b) = (
            published(&live, &seen.borrow(), &items, &ids),
            published(&fresh, &fresh_seen.borrow(), &items, &fresh_ids),
        );
        if let Some(i) = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)) {
            return Err(fail(
                turn_index,
                format!(
                    "(ended {end:?}) after {edits:?}:\n  through the seam {}\n  fresh            {}\n  state before the turn: {}",
                    a.get(i).map_or("(none)", String::as_str),
                    b.get(i).map_or("(none)", String::as_str),
                    state_text(&items_before),
                ),
            ));
        }
        counts[0] += a.len();
    }
    Ok(counts)
}
