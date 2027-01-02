//! Which element a scroll command names, and where it rests. Every Linux window and the painted
//! display share these rules.
use super::*;
use exact_core_engine::TerminalCompanion;

/// Where a target rests along one axis of a scroller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    Center,
    End,
    Nearest,
}

impl Edge {
    fn read(value: Option<&Value>, default: Self) -> Self {
        match value.and_then(Value::as_str) {
            Some("start") => Self::Start,
            Some("center") => Self::Center,
            Some("end") => Self::End,
            Some("nearest") => Self::Nearest,
            _ => default,
        }
    }

    /// The offset nearest to `at` that satisfies this edge, from the offsets that show the target
    /// at the start and at the end.
    pub(crate) fn rest(self, [start, end]: [f64; 2], at: f64) -> f64 {
        let [least, greatest] = self.span([start, end]);
        at.clamp(least, greatest)
    }

    /// The least and the greatest offset that satisfy this edge. A target longer than its port
    /// may rest with both of its ends out of view.
    pub(crate) fn span(self, [start, end]: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Start => [start; 2],
            Self::Center => [(start + end) / 2.; 2],
            Self::End => [end; 2],
            Self::Nearest => [start.min(end), start.max(end)],
        }
    }
}

/// The options of a `scrollIntoView`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Align {
    pub block: Edge,
    pub inline: Edge,
    pub smooth: bool,
}

impl Align {
    /// How the browser shows the target of a fragment link.
    pub const FRAGMENT: Self = Self {
        block: Edge::Start,
        inline: Edge::Nearest,
        smooth: false,
    };
    #[cfg(feature = "list-seek")]
    pub(crate) const NEAREST: Self = Self {
        block: Edge::Nearest,
        ..Self::FRAGMENT
    };

    /// The edge along the width, for offsets that count from the left end.
    pub fn across(self, leftward: bool) -> Edge {
        match self.inline {
            Edge::Start if leftward => Edge::End,
            Edge::End if leftward => Edge::Start,
            edge => edge,
        }
    }

    /// Read `block`, `inline` and `behavior`, with the defaults of CSSOM View.
    pub(crate) fn read(options: &[Value]) -> Self {
        Self {
            block: Edge::read(options.first(), Edge::Start),
            inline: Edge::read(options.get(1), Edge::Nearest),
            smooth: options.get(2).and_then(Value::as_str) == Some("smooth"),
        }
    }
}

/// A row of a list: whether the list scrolls sideways, the offsets of the list that satisfy the
/// command, where the row lies in the list's content, and how the scrollers around the list show
/// the row. Offsets across count from the left edge. Lengths are float bits.
#[cfg(feature = "list-seek")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAim {
    pub across: bool,
    pub within: [u64; 2],
    pub row: [u64; 2],
    pub around: Align,
}

/// A row that waits for its list to be measured.
#[cfg(feature = "list-seek")]
pub(super) struct Correction {
    pub list: (u32, u32),
    pub focus_from: Option<(Option<u32>, bool)>,
}

/// The list of a keyed `scrollIntoView`, and where its row goes.
#[cfg(feature = "list-seek")]
pub(crate) fn row_aim<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &CoreEngine<D, E, R, S>,
    args: &[Value],
) -> Option<(u32, RowAim)> {
    let [list, key, options @ .., outer, offset] = args else {
        return None;
    };
    let outer = (!matches!(outer, Value::Option(None))).then_some(outer);
    let (node, row, edges) = engine.display_row(list.as_str()?, key, outer)?;
    // A list moves at once. The rows on the way may not be mounted.
    let align = Align {
        smooth: false,
        ..Align::read(options)
    };
    place(engine, (node, row, edges), align, offset.as_number())
}

/// The list and the place of the row that holds `item`, to show the row with the least movement.
#[cfg(feature = "list-seek")]
pub(crate) fn choice_aim<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &CoreEngine<D, E, R, S>,
    item: u32,
) -> Option<(u32, RowAim)> {
    place(engine, engine.display_choice(item)?, Align::NEAREST, None)
}

#[cfg(feature = "list-seek")]
fn place<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &CoreEngine<D, E, R, S>,
    (node, row, edges): (u32, [f64; 2], [f64; 2]),
    align: Align,
    offset: Option<f64>,
) -> Option<(u32, RowAim)> {
    let across = engine.reports_scroll_x(node);
    let edge = if across { align.inline } else { align.block };
    let (mut within, around) = match offset {
        Some(offset) => ([row[0] + offset; 2], Align::NEAREST),
        None => (edge.span(edges), align),
    };
    let mut row = row;
    if let Some([most, width]) = engine.leftward_strip(node) {
        within = [most - within[1], most - within[0]];
        row = [width - row[1], width - row[0]];
    }
    within[0].is_finite().then_some((
        node,
        RowAim {
            across,
            within: within.map(f64::to_bits),
            row: row.map(f64::to_bits),
            around,
        },
    ))
}

/// What a window does for an item that a key reached.
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) fn item_aims(item: u32) -> [(u32, Aimed); 2] {
    [(item, Aimed::Focus), (item, Aimed::Reveal(Align::NEAREST))]
}

/// What a window does for Tab into a group whose mounted rows have no item for it.
#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) fn entry_aims<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &mut exact_core_engine::CoreEngine<D, E, R, S>,
    group: u32,
    back: bool,
) -> Vec<(u32, Aimed)> {
    match engine.reach_item(group, group, &[], &exact_core_engine::Reach::First) {
        Some((item, _)) => item_aims(item).into(),
        None => vec![(group, Aimed::TabOn(back))],
    }
}

/// The element that a command names. A screen under the open one stays mounted, and its elements
/// can have the same ids, so an inert element answers only when no other has the name.
pub(crate) fn named(
    companion: &TerminalCompanion,
    name: &str,
    inert: impl Fn(u32) -> bool,
) -> Option<u32> {
    let nodes = companion.nodes.iter();
    let named =
        nodes.filter(|(_, m)| m.id.as_deref() == Some(name) || m.test_id.as_deref() == Some(name));
    named.map(|(&node, _)| node).min_by_key(|&node| inert(node))
}

/// What a `scrollBy` moves. An inert scroller stays, but a dialog does not make the page inert.
/// An empty name is the `scroll document` of the open screen.
pub(crate) fn scroller_in_front<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &CoreEngine<D, E, R, S>,
    companion: &TerminalCompanion,
    scene: &Snapshot,
    name: &str,
    inert: impl Fn(u32) -> bool,
) -> Option<u32> {
    if name.is_empty() {
        let pages = engine.document_scrollers();
        let page = pages.into_iter().rfind(|&node| !inert(node));
        if page.is_none() {
            eprintln!("{}", exact_core_engine::NO_DOCUMENT_SCROLLER);
        }
        return page;
    }
    companion.nodes.iter().find_map(|(&node, m)| {
        let named = m.id.as_deref() == Some(name) || m.test_id.as_deref() == Some(name);
        let scrolls = || {
            let item = scene.item(node);
            item.is_some_and(|item| item.node.flags & flag::SCROLLS != 0)
        };
        (named && scrolls() && !inert(node)).then_some(node)
    })
}

/// The name and the distance of a `scrollBy`. Without a name it moves the page, so an empty name
/// says nothing.
pub(crate) fn scroll_by(arguments: &[Value]) -> Option<(String, [u32; 2])> {
    let id = arguments.first().and_then(Value::as_str);
    let distances = &arguments[usize::from(id.is_some())..];
    let delta = exact_core_engine::scroll_delta(distances)?;
    (id != Some("")).then(|| (id.unwrap_or_default().into(), delta))
}

#[cfg(all(target_os = "linux", feature = "desktop"))]
impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// Hand the item where Tab enters a group to the window.
    pub(crate) fn enter_native(&mut self, group: u32, back: bool) -> Result<(), String> {
        let aims = reveal::entry_aims(&mut self.engine, group, back);
        self.settle()?;
        self.native_aim.get_or_insert_default().extend(aims);
        self.stale = true;
        Ok(())
    }

    /// Hand the item that a key reaches to the window.
    pub(crate) fn reach_native(
        &mut self,
        group: u32,
        focused: u32,
        stops: &[exact_core_engine::Stop],
        reach: &exact_core_engine::Reach,
    ) -> Result<Option<u32>, String> {
        let reached = self.engine.reach_item(group, focused, stops, reach);
        self.settle()?;
        if let Some((item, _)) = reached {
            let requests = self.native_aim.get_or_insert_default();
            requests.extend(reveal::item_aims(item));
            self.stale = true;
        }
        Ok(reached.map(|(item, _)| item))
    }
}
