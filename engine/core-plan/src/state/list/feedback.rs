//! Measure the currently mounted wrappers before exchanging their window. A refused
//! layout restores the measurement index and the previously installed rows. A width
//! or body font change invalidates all measurements. A change in content height
//! also invalidates rows that take a percentage of that height.
use super::*;
use crate::lists::{directional_lead, jumps_window, WindowTarget};

mod quiet;
mod reorder;
mod reveal;
#[cfg(exact_native)]
mod snap;
mod window;

const APPKIT_OPENING_RESERVE: f64 = 0.125;
// Two 600 point clip movements can arrive before the first reply (LLP 1270.005).
const APPKIT_OPENING_TRAVEL: f64 = 1200.;
const APPKIT_OPENING_ROWS: usize = 24;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum JumpBuffer {
    Fixed,
    // Nearest alignment moves a measured window within its existing row budget.
    Reveal,
    ShiftAtEdges { retain: bool },
}

pub struct WindowFeedback {
    pub offset: f64,
    pub maximum: f64,
    pub measured: bool,
    pub edge: Option<EventKind>,
}

/// How the clip reaches the row that a list seeks.
#[derive(Clone, Copy, PartialEq)]
enum Seek {
    /// The window moves on its own, without a host's scroll view.
    Prepared,
    Instant,
    Smooth,
}

pub(super) fn physical_max(index: &SizeIndex, port: &exact_core::layout_seam::ScrollPort) -> f64 {
    (extent(index, port) - f64::from(port.height)).max(0.0)
}

/// The height of all rows, mounted or not, and of the padding around them.
fn extent(index: &SizeIndex, port: &exact_core::layout_seam::ScrollPort) -> f64 {
    let [top, _, bottom, _] = port.padding.map(f64::from);
    index.total_height() + top + bottom
}

fn row_width(port: &exact_core::layout_seam::ScrollPort) -> f64 {
    (f64::from(port.width) - f64::from(port.padding[1]) - f64::from(port.padding[3])).max(0.0)
}

#[derive(Clone, Copy)]
pub(crate) enum WindowReader<'a> {
    Single(SlotId, &'a List, &'a Instances<Value>),
    Forest(&'a Windows),
}

/// The `id` of a list, and the lists on covered screens, which can have the same `id`.
#[derive(Clone, Copy)]
pub struct ListName<'a> {
    pub id: &'a str,
    pub covered: &'a [SlotId],
}

impl<'a> From<&'a str> for ListName<'a> {
    fn from(id: &'a str) -> Self {
        Self { id, covered: &[] }
    }
}

impl<'a> WindowReader<'a> {
    pub(in crate::state) fn new(state: Option<&'a State>) -> Option<Self> {
        let region = state?.region.as_ref()?;
        if let Some(windows) = region.windows() {
            return Some(Self::Forest(windows));
        }
        Some(Self::Single(
            region.position.parent,
            region.rows.as_ref()?.1.downcast_ref()?,
            &region.live,
        ))
    }

    fn get(self, id: SlotId) -> Option<(&'a List, &'a Instances<Value>)> {
        match self {
            Self::Single(parent, list, live) => (parent == id).then_some((list, live)),
            Self::Forest(windows) => windows.get(id).map(|w| (&w.list, &w.live)),
        }
    }

    pub(crate) fn request(self, id: SlotId) -> Option<crate::PlacementRequest> {
        if const { !PLACES } {
            return None;
        }
        self.get(id)?.0.placement.planner.pending()
    }

    pub(crate) fn counts(self, id: SlotId) -> bool {
        PLACES
            && self
                .get(id)
                .is_some_and(|(list, ..)| list.placement.counts())
    }

    pub(crate) fn across(self, id: SlotId) -> bool {
        crate::lists::ACROSS && self.get(id).is_some_and(|(l, _)| l.options.across())
    }

    pub(crate) fn total_count(self, id: SlotId) -> Option<u32> {
        self.get(id)
            .map(|(list, _)| u32::try_from(list.len()).unwrap_or(u32::MAX))
    }

    pub(crate) fn generation(self, core: &CoreSession, id: SlotId) -> Option<u32> {
        match self {
            Self::Single(_, list, _) => list.mounts.live.get(&id).copied(),
            Self::Forest(windows) => windows.generation(core, id),
        }
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub(in crate::state) fn window_reader(&self) -> Option<WindowReader<'_>> {
        if const { SELECT & crate::WINDOWS == 0 } {
            return None;
        }
        WindowReader::new(self.state.as_ref())
    }

    pub(in crate::state) fn unnamed_windows(&self) -> Option<WindowReader<'_>> {
        let windows = self.window_reader()?;
        let region = self.state.as_ref()?.region.as_ref()?;
        let p = &self.plan;
        // A row can mount a different arm later. Look for declarations,
        // including descendants of a component or a slot fill.
        let named = region.row_names.get_or_init(|| {
            p.nodes.iter().any(|n| {
                n.bindings.iter().any(|id| {
                    let b = p.binding(id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == crate::vocab::PropId::TestId as u16
                }) && core::iter::successors(Some(n), |a| a.parent.map(|id| p.node(id)))
                    .any(|a| a.arm.is_some())
            })
        });
        (!named).then_some(windows)
    }

    pub(super) fn mounted_lists(&self) -> impl Iterator<Item = (SlotId, &List)> {
        WindowReader::lists(self.window_reader())
    }
}

impl<'a> WindowReader<'a> {
    pub(super) fn lists(reader: Option<Self>) -> impl Iterator<Item = (SlotId, &'a List)> {
        let (single, forest) = match reader {
            Some(WindowReader::Single(id, list, _)) => (Some((id, list)), None),
            Some(WindowReader::Forest(windows)) => (None, Some(windows)),
            None => (None, None),
        };
        single
            .into_iter()
            .chain(forest.into_iter().flat_map(Windows::lists))
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// A list's scroll port as its window reads it: the rows follow each other along `height`,
    /// so a horizontal list has its sides turned.
    pub(super) fn list_port(&self, id: SlotId) -> Option<exact_core::layout_seam::ScrollPort> {
        self.port_with_marks(id).map(|(port, _)| port)
    }

    fn port_with_marks(
        &self,
        id: SlotId,
    ) -> Option<(exact_core::layout_seam::ScrollPort, [f32; 2])> {
        let mut port = self.core.scroll_port(id)?;
        let mut marks = [0.; 2];
        if !self.lists_across(id) {
            // Layout already counts both views in the scroll extent. The row
            // index sees their frames as additional space outside the rows.
            if let Some(list) = exact_core_regions::template::LIST_MARKS
                .then(|| self.list(id))
                .flatten()
                .filter(|list| list.marks != [false; 2])
            {
                let order = self.reader().child_order(id);
                let height = |i| self.core.reader_frame(order.get(i)?).map(|f| f[3]);
                if list.marks[0] {
                    marks[0] = height(0)?;
                    port.padding[0] += marks[0];
                }
                if list.marks[1] {
                    marks[1] = height(order.len().checked_sub(1)?)?;
                    port.padding[2] += marks[1];
                }
            }
            return Some((port, marks));
        }
        let [top, right, bottom, left] = port.padding;
        let (leading, trailing) = if self.strip_leftward(id) {
            (right, left)
        } else {
            (left, right)
        };
        Some((
            exact_core::layout_seam::ScrollPort {
                left: port.top,
                top: port.left,
                width: port.height,
                height: port.width,
                horizontal_maximum: port.maximum,
                maximum: port.horizontal_maximum,
                padding: [leading, bottom, trailing, top],
            },
            marks,
        ))
    }

    /// Whether the first item is at the right edge of a horizontal window.
    pub fn strip_leftward(&self, id: SlotId) -> bool {
        self.lists_across(id)
            && self
                .core
                .computed_style(id)
                .is_some_and(|s| s.scrolls_left())
    }

    /// Whether a windowed list places its items side by side.
    pub fn lists_across(&self, id: SlotId) -> bool {
        crate::lists::ACROSS && self.list(id).is_some_and(|list| list.options.across())
    }

    /// The used `column-gap` between the rows of a horizontal list.
    fn row_gap(&self, list: &List, id: SlotId, port: &exact_core::layout_seam::ScrollPort) -> f64 {
        if !list.options.across() {
            return 0.;
        }
        let basis = port.height - port.padding[0] - port.padding[2];
        let style = self.core.computed_style(id);
        let gap = style.and_then(|style| style.gap[1].length((basis * 64.) as i32).ok()?);
        f64::from(gap.unwrap_or(0).max(0)) / 64.
    }

    /// Whether the item in this wrapper is not displayed.
    fn hides(&self, wrapper: SlotId) -> bool {
        let item = self.core.reader().child_order(wrapper).get(0);
        let style = item.and_then(|item| self.core.computed_style(item));
        style.is_none_or(|style| style.display == exact_core::style_ir::Display::None)
    }

    /// Whether the index counts the padding around the rows and the gap between them as laid out.
    fn spacing_stands(
        &self,
        list: &List,
        index: &SizeIndex,
        id: SlotId,
        port: &exact_core::layout_seam::ScrollPort,
    ) -> bool {
        index.leading() == f64::from(port.padding[0])
            && index.trailing() == f64::from(port.padding[2])
            && (!list.options.across() || index.estimated_size() == list.options.estimate)
            && index.gap() == self.row_gap(list, id, port)
    }

    pub(in crate::state) fn list(&self, id: SlotId) -> Option<&List> {
        self.window_reader()?.get(id).map(|(list, _)| list)
    }

    /// Mounted virtualized list container slots (`LLP 1251.000`).
    /// Returns empty with zero code linked when `WINDOWS == 0`.
    pub fn virtualized_list_slots(&self) -> Vec<SlotId> {
        self.mounted_lists().map(|(id, _)| id).collect()
    }

    /// Returns the total logical row count of a virtualized list (`LLP 1215.004`).
    pub fn list_total_count(&self, id: SlotId) -> Option<usize> {
        self.list(id).map(List::len)
    }

    /// Return sources from a direct item field on the same unconditional image
    /// declaration. Reading the records runs no row body and mounts no nodes.
    pub fn next_image_sources(
        &self,
        id: SlotId,
        image: SlotId,
        forward: bool,
    ) -> Option<Vec<&str>> {
        use crate::sites::{node_bindings, BindingKey};
        use crate::vocab::{NodeType, PropId};
        use exact_plan::Opcode::{Field, LoadItem, Return};
        let list = self.list(id)?;
        let p = &self.plan;
        let node = p.nodes.get(self.core().declaration(image)? as usize)?;
        if node.node_type != NodeType::Image as u8
            || p.arm(node.arm?).region.0 != list.site.region
            || !list.mounts.live.contains_key(&image)
            || !list
                .nearby_images
                .get_or_init(|| crate::lists::allows_nearby_images(p, list.site.region))
        {
            return None;
        }
        let mut sources = node_bindings(p, &node).filter(|b| b.is_prop(PropId::ImageSource));
        let [op, 0, 0, get, lo, hi, end] = *p.code_at(sources.next()?.expr) else {
            return None;
        };
        if [op, get, end] != [LoadItem as u8, Field as u8, Return as u8] || sources.next().is_some()
        {
            return None;
        }
        let field = u16::from_le_bytes([lo, hi]) as usize;
        let mut rows = list.window_rows();
        let edge = if forward {
            rows.next_back()
        } else {
            rows.next()
        }?;
        let source = |n: isize| {
            let i = edge.checked_add_signed(if forward { n } else { -n })?;
            let Value::Record(record) = &list.get_row(i)?.item else {
                return None;
            };
            let url = record.get(field)?.as_str()?;
            (url.len() <= 4096 && (url.starts_with("https://") || url.starts_with("http://")))
                .then_some(url)
        };
        Some((1..=4).filter_map(source).collect())
    }

    pub fn list_rows(&self, id: SlotId) -> Option<crate::ListRows> {
        let list = self.list(id)?;
        let slack = crate::lists::index::END_SLACK;
        Some(crate::ListRows {
            count: list.len(),
            end_slack: if list.options.follow_end { slack } else { 0. },
        })
    }

    /// The first and last rows that a list with `keep-mounted` mounts for its port. A kept row can
    /// stand apart from them.
    pub fn port_rows(&self, id: SlotId) -> Option<[SlotId; 2]> {
        #[cfg(not(exact_list_pins))]
        {
            let _ = id;
            None
        }
        #[cfg(exact_list_pins)]
        {
            let list = self.list(id)?;
            list.options.policy.as_ref()?.pins.as_ref()?;
            let rows = list.window_mounts();
            Some([rows.first()?.slot?, rows.last()?.slot?])
        }
    }

    /// The reading row's cumulative displacement across keyed edits and measurements.
    pub fn list_shift(&self, id: SlotId) -> Option<f64> {
        self.list(id).map(|list| list.anchor_shift)
    }

    /// Place the window at the indexed start of the row, including its ordinary margin.
    /// Resolve `(list_id, key)` together so windows that share the id keep their position
    /// when the key belongs to a different window.
    pub fn seek_window_by_id(&mut self, list_id: &str, key: &Value) -> Result<bool, ActionError> {
        Ok(self
            .seek_row(
                list_id.into(),
                key,
                ["start"; 2],
                None,
                Some(0.),
                Seek::Prepared,
            )?
            .is_some())
    }

    /// Return the mounted wrapper, materializing a distant list window when needed. An explicit
    /// offset counts from its top. `align` is for a list of rows and for a horizontal one. One that ends far outside the row counts from the row there.
    pub fn reveal_row<'a>(
        &mut self,
        list: impl Into<ListName<'a>>,
        key: &Value,
        align: [&str; 2],
        outer: Option<&Value>,
        offset: Option<f64>,
        smooth: bool,
    ) -> Result<Option<(SlotId, Option<f64>)>, ActionError> {
        let how = if smooth { Seek::Smooth } else { Seek::Instant };
        self.seek_row(list.into(), key, align, outer, offset, how)
    }

    /// The indexed top and height include estimates for unmeasured rows.
    /// Querying a distant key leaves the mounted window untouched.
    pub fn window_row(
        &self,
        list_id: &str,
        key: &Value,
        outer: Option<&Value>,
    ) -> Option<(SlotId, f64, f64)> {
        let (slot, list, pos, inside) = self.locate_row(list_id.into(), key, outer)?;
        let index = list.index.borrow();
        let port = self.list_port(slot)?;
        let inside = inside.as_ref().map(|(at, section)| (*at, section));
        let [top, bottom] = list.span(&index, pos, inside)?;
        Some((slot, top + f64::from(port.padding[0]), bottom - top))
    }

    /// The top and bottom of a row, and the offsets that show the row at the start and at the end of its
    /// list, clear of scroll padding and with the scroll margin of a mounted row.
    pub fn row_edges(
        &self,
        name: ListName<'_>,
        key: &Value,
        outer: Option<&Value>,
    ) -> Option<(SlotId, [f64; 2], [f64; 2])> {
        let (slot, _, pos, inside) = self.locate_row(name, key, outer)?;
        self.edges_at(slot, pos, inside)
    }

    /// The same for the row that holds an item of a listbox or a tree.
    pub fn choice_edges(&self, item: SlotId) -> Option<(SlotId, [f64; 2], [f64; 2])> {
        let (slot, pos) = self.choice_row(item)?;
        self.edges_at(slot, pos, None)
    }

    fn edges_at(
        &self,
        slot: SlotId,
        pos: usize,
        inside: Option<(section::Place, section::Section)>,
    ) -> Option<(SlotId, [f64; 2], [f64; 2])> {
        let list = self.list(slot)?;
        let index = list.index.borrow();
        let place = inside.as_ref().map(|(at, _)| *at);
        let within = inside.as_ref().map(|(at, section)| (*at, section));
        let padding = f64::from(self.list_port(slot)?.padding[0]);
        let span = list.span(&index, pos, within)?.map(|edge| edge + padding);
        let margins = self
            .row_slot(slot, pos, place)
            .map_or([0.; 2], |row| self.clearance(slot, Some(row)));
        Some((slot, span, self.edges(slot, span, margins)?))
    }

    fn row_slot(&self, list: SlotId, pos: usize, inside: Option<section::Place>) -> Option<SlotId> {
        let list = self.list(list)?;
        let mut rows = list.mounted.iter();
        let row = rows.find(|m| m.child == Child::Row(pos))?.slot?;
        match inside {
            Some(at) => list.section(pos)?.slot(&self.core, row, at),
            None => Some(row),
        }
    }

    /// The list and the row that a key names. A key can also name a row inside a section,
    /// whose own key `outer` can give.
    fn locate_row(
        &self,
        named: ListName<'_>,
        key: &Value,
        outer: Option<&Value>,
    ) -> Option<(
        SlotId,
        &List,
        usize,
        Option<(section::Place, section::Section)>,
    )> {
        use exact_core::scene_delta::StringProperty;
        use exact_core_regions::key_identity;
        let ident = key_identity(key)?;
        let owner = match outer {
            Some(value) => Some(key_identity(value)?),
            None => None,
        };
        let reader = self.core.reader();
        let covered = |slot| named.covered.contains(&slot);
        // A list on a covered screen answers only when no other list has the row.
        let front = self.mounted_lists().filter(|&(slot, _)| !covered(slot));
        let behind = self.mounted_lists().filter(|&(slot, _)| covered(slot));
        front.chain(behind).find_map(|(slot, list)| {
            let name = reader.get(slot)?.properties.string(StringProperty::Id)?;
            if !name.with_str(|name| name == named.id) {
                return None;
            }
            let position = |key: &str| list.index.borrow().position(key);
            let enclosed = owner.as_ref().is_none_or(|key| {
                let enclosing = exact_core_regions::template::occurrences(&list.site.node)
                    .filter(|s| s.starts_with("n:") || s.starts_with("s:") || s.starts_with("b:"))
                    .last();
                enclosing == Some(key.as_str())
            });
            if let Some(row) = position(&ident).filter(|_| enclosed) {
                return Some((slot, list, row, None));
            }
            let sections = match owner.as_deref().and_then(position) {
                Some(row) => row..row + 1,
                None if enclosed => 0..list.len(),
                None => return None,
            };
            let (row, at, section) = self.find_in_sections(list, sections, &ident)?;
            Some((slot, list, row, Some((at, section))))
        })
    }

    /// Read the keys of each section until one has the row.
    fn find_in_sections(
        &self,
        list: &List,
        mut sections: Range<usize>,
        ident: &str,
    ) -> Option<(usize, section::Place, section::Section)> {
        if !list.sections.grouped() {
            return None;
        }
        let state = self.state.as_ref()?;
        let region = state.region.as_ref()?;
        let refused = crate::field::RefusedStyle::default();
        let publish = crate::field::repeated::<SELECT>(
            &self.plan,
            state.columns::<SELECT>(),
            self.styles.as_deref(),
            state.theme.as_ref(),
            region.descriptions,
            state.no_grid,
            &refused,
        );
        let program = rows::Program::new::<SELECT>(
            state,
            region.kept_links?,
            region.program::<SELECT>(),
            region.positions,
            &publish,
        );
        let changes = BTreeMap::new();
        let mut image = Image::<DATA>::new(state, &changes);
        within(&list.site.frames, &mut image, |scope| {
            sections.find_map(|row| {
                let section = list.read_rows(row, &program, &self.plan, scope).ok()??;
                Some((row, section.position(ident)?, section))
            })
        })
    }

    fn seek_row(
        &mut self,
        name: ListName<'_>,
        key: &Value,
        align: [&str; 2],
        outer: Option<&Value>,
        offset: Option<f64>,
        how: Seek,
    ) -> Result<Option<(SlotId, Option<f64>)>, ActionError> {
        let Some((slot, list, pos, inside)) = self.locate_row(name, key, outer) else {
            return Ok(None);
        };
        let block = align[usize::from(list.options.across())];
        let inside = inside.map(|(at, section)| {
            if let Some((list, _)) = self.window_mut(slot) {
                list.expect_section(pos, section);
            }
            at
        });
        self.seek_position(slot, pos, inside, block, offset, how)
    }

    /// Mount the row at a position, and move only as far as its list needs to show it.
    pub fn reveal_position(
        &mut self,
        list: SlotId,
        row: usize,
    ) -> Result<Option<SlotId>, ActionError> {
        let found = self.seek_position(list, row, None, "nearest", None, Seek::Instant)?;
        Ok(found.map(|(row, _)| row))
    }

    fn seek_position(
        &mut self,
        slot: SlotId,
        pos: usize,
        inside: Option<section::Place>,
        block: &str,
        offset: Option<f64>,
        how: Seek,
    ) -> Result<Option<(SlotId, Option<f64>)>, ActionError> {
        let force = how == Seek::Prepared;
        let Some(list) = self.list(slot) else {
            return Ok(None);
        };
        let nearest = !force && offset.is_none() && block == "nearest";
        let start = self.clip_start(list);
        let mounted = |session: &Self| session.row_slot(slot, pos, inside);
        let target = |session: &Self| {
            let list = session.list(slot)?;
            let index = list.index.borrow();
            let port = session.list_port(slot)?;
            let inside = inside.and_then(|at| Some((at, list.section(pos)?)));
            let [top, bottom] = list.span(&index, pos, inside)?;
            let top = top + f64::from(port.padding[0]);
            let height = bottom - top + f64::from(port.padding[0]);
            let Some(offset) = offset else {
                let margins =
                    mounted(session).map_or([0.; 2], |row| session.clearance(slot, Some(row)));
                return session.landing(slot, block, start, [top, top + height], margins);
            };
            if force || index.range_measured(pos..pos + 1) {
                return session.reach(slot, top + offset);
            }
            // An offset past an estimated row must not keep that row from mounting.
            session.reach(slot, top + offset.clamp(-f64::from(port.height), height))
        };
        let prepared = !force && self.window_preparation(slot).is_none();
        let port = self.list_port(slot).map_or(0., |port| port.height);
        // UIKit's host measures the row again while it scrolls there.
        let region = self.state.as_ref().and_then(|s| s.region.as_ref());
        let uikit = region.is_some_and(|region| region.uikit);
        // A paint-only change can invalidate the measurements while the
        // laid-out rows still cover every clip in the quiet interval.
        let quiet = nearest
            && start.is_some()
            && list.remeasure
            && self.window_quiet_interval(slot).is_some();
        let shown = mounted(self).is_some();
        let (Some(at), Some((list, _))) = (target(self), self.window_mut(slot)) else {
            return Ok(None);
        };
        let follows_end = how != Seek::Smooth || list.placement.planner.pinned();
        list.placement.reveal(nearest);
        let row = list.index.borrow().held_key(pos);
        // The presenter aligns the laid-out wrapper. If rows above it still
        // carry estimates, its report would count their height changes again.
        let index = list.index.borrow();
        let first = list.window_rows().next();
        // A smooth reveal reports on its way, which brings in the rows it passes.
        // An instant one moves the clip before the next report.
        let glides = how == Seek::Smooth && list.glides_to(start, at, port);
        let follows = glides && uikit;
        let stands = prepared
            && (!list.remeasure || quiet)
            && shown
            && first.is_some_and(|first| quiet || list.rows_measured(&index, first..pos + 1))
            && (glides || list.fills_port_at(&index, at));
        drop(index);
        if follows || (glides && cfg!(exact_host_appkit)) {
            let (list, _) = self.window_mut(slot).expect("mounted list");
            list.placement.goal = row;
        }
        if follows {
            // The reader still sees the rows around the clip, and the way to the row is measured
            // as the clip passes. Mount the row beside them.
            if !stands {
                self.settle_window(slot, |s| s.window_position(slot).map(|(at, _)| at))?;
            }
        } else if force && !self.hostless_lists() {
            self.report_window(slot, at)?;
        } else if !stands {
            self.settle_window(slot, target)?;
        }
        // A smooth reveal reports on its way.
        if follows_end {
            self.note_end(slot, target);
        }
        if let Some(row) = mounted(self) {
            return Ok(Some((row, offset)));
        }
        // The host needs a mounted row to carry the command out.
        let shown = target(self).filter(|_| !force && offset.is_some());
        Ok(shown.and_then(|at| self.row_at(slot, at)))
    }

    /// A mounted row can replace an estimate and move the target. A native
    /// presenter aligns the measured wrapper and reports the actual offset.
    fn settle_window(
        &mut self,
        id: SlotId,
        target: impl Fn(&Self) -> Option<f64>,
    ) -> Result<(), ActionError> {
        let mut last = None;
        for _ in 0..10_000 {
            let Some(at) = target(self) else {
                return Ok(());
            };
            let frame = self.measure_window(id, at, WindowTarget::Prepare(None))?;
            if frame.measured && !self.hostless_lists() {
                // The heights measured on the way can move the target off these rows.
                let fills = |list: &List, at| list.fills_port_at(&list.index.borrow(), at);
                let landing = target(self).zip(self.list(id));
                if last == Some(at) || landing.is_none_or(|(at, list)| fills(list, at)) {
                    return Ok(());
                }
                last = Some(at);
            }
            if frame.measured && target(self) == Some(frame.offset) {
                self.observe_native_offset(id, frame.offset);
                return Ok(());
            }
        }
        Err(ActionError::Trap(Trap::Constraint(
            "list.window-settlement",
        )))
    }

    #[cfg(not(exact_core_product))]
    pub fn place_authored_lists(&mut self) -> Result<bool, ActionError> {
        let reveals = self.drain_command_overloads(|name, n| name == "scrollIntoView" && n == 7);
        let mut moved = !reveals.is_empty();
        for (_, args) in reveals {
            if let [id, key, block, inline, _, outer, offset] = args.as_slice() {
                let Some(id) = id.as_str() else { continue };
                let outer = (!matches!(outer, Value::Option(None))).then_some(outer);
                let align = [
                    block.as_str().unwrap_or("start"),
                    inline.as_str().unwrap_or("nearest"),
                ];
                self.seek_row(
                    id.into(),
                    key,
                    align,
                    outer,
                    offset.as_number(),
                    Seek::Prepared,
                )?;
            }
        }
        for id in self.virtualized_list_slots() {
            let Some(list) = self.list(id) else { continue };
            if list.port.is_none() {
                if self.list_preparation(id).is_none() {
                    continue;
                }
                self.settle_window(id, |s| s.window_position(id).map(|(_, max)| max))?;
            } else if list.remeasure
                || list.offset + list.index.borrow().leading() != list.observed_offset
                || self.window_preparation(id).is_some()
            {
                self.settle_window(id, |s| s.window_position(id).map(|(at, max)| at.min(max)))?;
            } else {
                continue;
            }
            moved = true;
        }
        Ok(moved)
    }

    pub(super) fn window_mut(&mut self, id: SlotId) -> Option<(&mut List, &mut Instances<Value>)> {
        let region = self.state.as_mut()?.region.as_mut()?;
        if let Some(payload) = region.program.downcast_mut::<forest::Payload>() {
            let window = payload.windows.get_mut(id)?;
            return Some((&mut window.list, &mut window.live));
        }
        if region.position.parent != id {
            return None;
        }
        Some((region.rows.as_mut()?.1.downcast_mut()?, &mut region.live))
    }

    #[cfg(all(test, debug_assertions))]
    pub(in crate::state) fn compare_unchanged_window_items(&mut self, id: SlotId) {
        self.window_mut(id)
            .expect("window under test")
            .0
            .compare_unchanged = true;
    }

    /// Whether an edit resized a mounted row, or a picture that loaded resized
    /// one above the reader. A host keeps the rows on screen only if the scene
    /// that moves them carries their displacement. Compare frames, because the
    /// index can hold estimates after an edit.
    fn rows_resized(&self, list: &List, index: &SizeIndex) -> bool {
        let above = |i| index.prefix(i).is_some_and(|top| top < list.offset);
        let edge = list.options.size_edge();
        list.mounted.iter().any(|m| match (m.child, m.slot) {
            (Child::Row(i), Some(id)) => {
                self.core
                    .pending_size_change(id, edge, || index.stale_height(i))
                    && (list.remeasure || PLACES && above(i))
            }
            _ => false,
        })
    }

    /// Whether a mounted row is laid out at another height than the index has for it.
    pub(super) fn shows_unmeasured_row(&self, list: &List, index: &SizeIndex) -> bool {
        let edge = list.options.size_edge();
        list.mounted.iter().any(|m| match (m.child, m.slot) {
            (Child::Row(i), Some(id)) => {
                let frame = self.core.reader_frame(id);
                frame.map(|frame| f64::from(frame[edge])) != index.height(i)
            }
            _ => false,
        })
    }

    /// Return the offset and target to prepare before publication. Preparation
    /// measures the visible rows without firing scroll or reach handlers.
    pub fn window_preparation(&self, id: SlotId) -> Option<(f64, WindowTarget)> {
        let list = self.list(id)?;
        let port = self.list_port(id)?;
        let height = f64::from(port.height);
        if list.len() == 0 || port.width <= 0. || height <= 0. {
            return None;
        }
        let index = list.index.borrow();
        let uikit = self.state.as_ref()?.region.as_ref()?.uikit;
        if uikit {
            if let Some(preparation) = list.replacement_preparation(&index, &port) {
                return Some(preparation);
            }
        }
        // Android has no separate measurement callback. UIKit can keep its
        // offset unchanged when a shorter row exposes more rows.
        let remeasure = if cfg!(exact_android_canvas) {
            PLACES && (list.remeasure || self.rows_resized(list, &index))
        } else {
            (cfg!(exact_host_appkit) && PLACES || uikit) && self.rows_resized(list, &index)
        };
        if !remeasure
            && list.port == Some((height, row_width(&port), self.core.body_font()))
            && self.spacing_stands(list, &index, id, &port)
            // New rows can replace a tall header without changing the outer size, and a shorter
            // loop can replace a taller one and leave no row where the reader is.
            && (!list.sections.grouped() || list.sections_measured() && list.sections_stand())
        {
            return None;
        }
        if cfg!(exact_host_appkit) && list.port.is_none() && !list.placement.revealed {
            if let Some(top) = self.list_top(id) {
                let top = f64::from(top);
                let offset = top.clamp(0., physical_max(&index, &port));
                return Some((offset, WindowTarget::Prepare(Some(top))));
            }
        }
        Some(list.prepare_current(&index))
    }

    /// The offset that a host shows for `saved`, if the list's rows are placed for a
    /// smaller one. A host rounds its offsets, so a difference of one pixel is none.
    #[cfg(any(test, not(exact_core_no_std)))]
    pub fn window_short_of(&self, id: SlotId, saved: f64) -> Option<f64> {
        let list = self.list(id).filter(|list| list.port.is_some())?;
        let port = self.list_port(id)?;
        let index = list.index.borrow();
        let shown = saved.min(physical_max(&index, &port));
        (shown > list.offset + index.leading() + 1.).then_some(shown)
    }

    /// The event names the authored key, never an index identity or an overscan row.
    pub fn first_visible_row(&self, id: SlotId, offset: f64, height: f64) -> Option<(Value, f64)> {
        let list = self.list(id)?;
        let index = list.index.borrow();
        if height <= 0. {
            return None;
        }
        // The index starts at the first row. Keep the signed distance
        // while the viewport still includes part of the top padding.
        let offset = offset - index.leading();
        let row = index.row_at(offset.max(0.)).ok()??;
        let top = index.prefix(row)?;
        if top >= offset + height {
            return None;
        }
        let key = &list.row(row).key;
        let text = match key.as_str() {
            Some(_) => key.clone(),
            None => {
                let mut text = String::new();
                exact_plan::value::push_json_number(key.as_number()?, &mut text);
                Value::str(&text)
            }
        };
        Some((Value::some(text), offset - top))
    }

    pub fn window_position(&self, id: SlotId) -> Option<(f64, f64)> {
        let l = self.list(id)?;
        let index = l.index.borrow();
        let offset = (l.offset + index.leading()).max(0.0);
        Some((offset, physical_max(&index, &self.list_port(id)?)))
    }

    /// The host can repeat its clip while a scroll handler's edits await
    /// acknowledgement. Those edits belong to a different revision.
    pub fn list_report_maximum(&self, id: SlotId, revision: u64, limit: f64) -> f64 {
        self.list(id)
            .and_then(|list| list.jump_range.as_deref())
            .filter(|range| range.revision == revision && range.limit == limit)
            .map_or(limit, |range| range.end)
    }

    pub fn remember_list_jump(&mut self, id: SlotId, revision: u64, limit: f64, end: f64) {
        if let Some((list, _)) = self.window_mut(id) {
            list.jump_range = Some(Rc::new(JumpRange {
                revision,
                limit,
                end,
            }));
        }
    }

    /// A native inset can move the clip past the last full window of rows.
    /// Retain that reading without extending the measured index.
    pub fn observe_native_offset(&mut self, id: SlotId, offset: f64) {
        if let Some((list, _)) = self.window_mut(id) {
            list.observed_offset = offset;
        }
    }

    pub fn observed_window_position(&self, id: SlotId) -> Option<(f64, f64)> {
        let l = self.list(id)?;
        let maximum = physical_max(&l.index.borrow(), &self.list_port(id)?);
        Some((l.observed_offset, maximum))
    }

    /// The height of the content of a virtual list.
    pub fn window_extent(&self, id: SlotId) -> Option<f64> {
        let index = &self.list(id)?.index;
        Some(extent(&index.borrow(), &self.list_port(id)?))
    }

    /// Whether a mounted row of the window was rendered again since its height was last
    /// measured, so that the extent it reports may be stale until a report measures it.
    pub fn window_remeasures(&self, id: SlotId) -> bool {
        self.list(id).is_some_and(|l| l.remeasure)
    }

    pub fn rearm_window(&mut self, id: SlotId, kind: EventKind) {
        if let Some((list, _)) = self.window_mut(id) {
            list.start_armed |= kind == EventKind::Reachstart;
            list.edge_armed |= kind == EventKind::Reachend;
        }
    }

    pub fn report_window(
        &mut self,
        id: SlotId,
        offset: f64,
    ) -> Result<WindowFeedback, ActionError> {
        self.measure_window(id, offset, WindowTarget::Anchor)
    }

    /// Preparation measures the rows without reporting a position or consuming an edge.
    pub fn measure_window(
        &mut self,
        id: SlotId,
        offset: f64,
        target: WindowTarget,
    ) -> Result<WindowFeedback, ActionError> {
        let report = !matches!(target, WindowTarget::Prepare(_) | WindowTarget::PrepareEnd);
        let fault = |f| ActionError::Core(CoreVerdict::Refused(exact_core::RefusalCause::Fault(f)));
        let (old, live) = WindowReader::new(self.state.as_ref())
            .and_then(|w| w.get(id))
            .ok_or_else(|| fault(CoreFault::StaleSlot))?;
        let handles_start = self.handler(id, EventKind::Reachstart).is_some();
        let handles_end = self.handler(id, EventKind::Reachend).is_some();
        let (port, marks) = self
            .port_with_marks(id)
            .ok_or_else(|| fault(CoreFault::InvalidPlan))?;
        let (height, width) = (f64::from(port.height), row_width(&port));
        let leading = f64::from(port.padding[0]);
        let trailing = f64::from(port.padding[2]);
        let gap = self.row_gap(old, id, &port);
        let edge = old.options.size_edge();
        let body = self.core.body_font();
        let geometry = old.index.clone();
        let zeroes = old.zeroes.clone();
        let before = {
            let index = geometry.borrow();
            (index.leading(), index.scroll_extent())
        };
        let armed = IndexTurn::arm(old);
        let mut next = old.clone();
        // The port has already exchanged axes. Fit whole layout units in its content box.
        if let Some(count) = next.options.fit_count() {
            let room = height - leading - trailing - (count - 1.) * gap;
            next.options.estimate = f64::from(((room * 64. / count) as i32).max(1)) / 64.;
        }
        let refit = next.options.estimate != old.options.estimate;
        #[cfg(not(exact_core_product))]
        {
            next.keep_initial_page = self.hostless_lists();
        }
        // Measure movement between row windows. The host can be farther
        // along than the last full window while resting in a trailing inset.
        let origin = next.quiet_origin.take().unwrap_or(old.offset);
        let resized = !report
            && (old.remeasure
                || PLACES && {
                    let index = geometry.borrow();
                    old.options.across()
                        && (index.estimated_size() != old.options.estimate || index.gap() != gap)
                        || self.rows_resized(old, &index)
                });
        let previous = origin + before.0;
        let step = if !report && offset == old.offset + before.0 {
            0.
        } else {
            offset - previous
        };
        let is_teleport = old.port.is_some() && jumps_window(step, height);
        let same_landing = old.jump_buffer.is_some() && step == 0.;
        let free_edges = !handles_start && !handles_end && !next.options.follow_end;
        let shift_at_edges = cfg!(exact_host_appkit) && free_edges;
        // A run of nearest reveals can cross the fling threshold while
        // advancing one row at a time inside the quiet interval.
        let reveal = core::mem::take(&mut next.placement.nearest) && step.abs() < height
            || same_landing && matches!(old.jump_buffer, Some(JumpBuffer::Reveal));
        next.jump_buffer = if reveal
            && shift_at_edges
            && old.port == Some((height, width, body))
            && self.handler(id, EventKind::Scroll).is_none()
        {
            Some(JumpBuffer::Reveal)
        } else if !is_teleport && !same_landing {
            None
        } else if shift_at_edges {
            Some(JumpBuffer::ShiftAtEdges { retain: true })
        } else {
            Some(JumpBuffer::Fixed)
        };
        next.lead_mult = if old.port.is_none() || is_teleport || height <= 0.0 {
            [1.0, 1.0]
        } else if let Some(lead) =
            directional_lead(step, height, previous, before.0 + before.1 - height)
        {
            lead
        } else if step.abs() < 1.0 {
            match old.port {
                // A stationary pane can hide a quarter of the list. Keep the settled
                // band [offset - H, offset + 2H] up to four live viewport heights.
                // Anchors and the quiet interval always use the actual port.
                Some((h, w, font))
                    if step == 0.
                        && next.jump_buffer.is_none()
                        && free_edges
                        && height > 0.
                        && h != height
                        && w == width
                        && font == body =>
                {
                    let [above, below] = old.lead_mult;
                    // A fling only extended one edge. Keep the symmetric part.
                    let retained = h * above.min((1. + below) / 2.);
                    if retained > height && 3. * retained <= 4. * height {
                        let lead = retained / height;
                        [lead, 2. * lead - 1.]
                    } else {
                        [1., 1.]
                    }
                }
                // Preserve directional lead on subsequent measurement passes.
                _ => old.lead_mult,
            }
        } else {
            [1.0, 1.0]
        };
        let state = self.state.as_ref().unwrap();
        let region = state.region.as_ref().unwrap();
        let mut measure = || -> Result<(), IndexError> {
            let mut index = geometry.borrow_mut();
            if old.port.is_none() {
                index.set_padding(leading, trailing);
                index.set_spacing(gap, next.options.estimate)?;
            }
            let previous_leading = index.leading();
            let padding_changed = previous_leading != leading || index.trailing() != trailing;
            if old.port != Some((height, width, body))
                || padding_changed
                || !shift_at_edges
                || is_teleport
            {
                next.opening_reserve = None;
            }
            let mut anchor = index.capture_anchor(
                offset - previous_leading,
                old.port.map_or(height, |s| s.0),
                old.follow_anchor(),
            )?;
            if report {
                // The edit's rows were visible at an earlier offset. A new range
                // can arrive before the reader moves.
                if offset != old.offset + previous_leading {
                    next.placement.shown = None;
                }
            } else if resized && !anchor.follows_end {
                next.remember_rows(&index, offset - previous_leading);
            }
            // A gap belongs to the preceding index entry, but the reader sees
            // the following card. Preserve its distance from the clip edge.
            let mut align = None;
            if old.options.fit_count().is_some()
                && (refit || index.gap() != gap)
                && old.port.is_some()
                && !anchor.follows_end
            {
                let at = offset - previous_leading;
                if let Some(row) = index.row_at(at.max(0.))? {
                    let within = at - index.prefix(row).unwrap();
                    if within >= old.options.estimate && row + 1 < index.len() {
                        let distance = index.prefix(row + 1).unwrap() - at;
                        align = Some((row + 1, distance.min(gap)));
                    } else if within >= next.options.estimate {
                        // The old inset would hide the entire card after a shrink.
                        align = Some((row, 0.));
                    }
                }
            }
            index.set_padding(leading, trailing);
            // A new estimate replaces only unmeasured widths. Expire the old
            // wrappers first and skip their frames until layout applies the new width.
            if refit {
                next.invalidate(&mut index)?;
            }
            index.set_spacing(gap, next.options.estimate)?;
            // After a width change mounted rows still have the old width. After a font
            // or content height change, and before the first report, they already have
            // their frames, so measure them before they leave the window.
            let new_width = old.port.is_some_and(|s| s.1 != width);
            let new_body = old.port.is_some_and(|s| s.2 != body);
            let reading = old
                .port
                .and_then(|_| next.read_section(&index, offset - previous_leading));
            let new_height = old.options.percentage_height
                && (padding_changed || old.port.is_some_and(|s| s.0 != height));
            if !refit && (new_width || new_body || new_height) {
                next.invalidate(&mut index)?
            }
            for m in old.mounted.iter().filter(|_| !new_width && !refit) {
                if let Child::Row(i) = m.child {
                    let slot = m.slot.expect("placed wrapper");
                    let size = self.core.reader_frame(slot).expect("live wrapper")[edge];
                    let section = next.measure_section(&self.core, i, slot);
                    let size = section.unwrap_or(f64::from(size));
                    let token = index.measurement_token_at(i).expect("mounted position");
                    // As in CSS, an item without width keeps its gap unless it is not displayed.
                    let hidden = crate::lists::ACROSS && size == 0. && self.hides(slot);
                    let empty = size == 0. && (hidden || gap == 0.);
                    if hidden {
                        index.set_hidden_at(i, token)?;
                    } else {
                        index.set_measured_height_at(i, token, size)?;
                    }
                    next.measured_reads.record(i, m.facts.reads());
                    let key = &old.row(i).identity;
                    let mut zeroes = zeroes.borrow_mut();
                    if empty && !zeroes.contains(key) {
                        zeroes.insert(key);
                    } else if !empty && zeroes.contains(key) {
                        zeroes.remove(key);
                    }
                }
            }
            if old.port.is_none() {
                // The first page is laid out at its own heights, so the offset counts them.
                let at = offset - previous_leading;
                anchor = index.capture_anchor(at, height, old.follow_anchor())?;
            }
            let inside = reading.map_or(0., |at| old.moved_inside(at, height, next.section(at.0)));
            next.placement.move_section(inside);
            let at = offset - previous_leading;
            let mut restored = next.restore_edit(&index, at, height, &anchor, Some)?;
            if let Some((row, distance)) = align {
                let start = (index.prefix(row).unwrap() - distance)
                    .clamp(-leading, index.max_offset(height));
                restored = placement::Restored::moved(start, start - at);
                // A later measurement must not restore the old inset.
                next.placement.shown = None;
            } else if inside != 0. && next.placement.shown.is_none() {
                let shift = restored.shift + inside;
                let offset = (at + shift).clamp(-leading, index.max_offset(height));
                restored = placement::Restored::moved(offset, shift);
            }
            if let WindowTarget::NativeJump(clip) = target {
                next.offset = (clip - leading).clamp(-leading, index.max_offset(height));
            } else if let (true, WindowTarget::Prepare(Some(top))) = (region.uikit, target) {
                // A replacement's estimated rows never occupied the host clip.
                // Their growth cannot displace the reader.
                (next.offset, next.placement.steps_back) =
                    old.replacement_offset(&index, height, top);
            } else if !anchor.follows_end && offset <= previous_leading {
                next.offset = (offset.max(0.0) - leading).min(index.max_offset(height));
            } else if matches!(target, WindowTarget::NativeEnd { .. }) {
                // Use the restored row to select the next window. Sending its
                // displacement to AppKit would override the end on release.
                next.offset = restored.offset;
            } else {
                next.apply_anchor(restored);
            }
            if report {
                if region.uikit {
                    next.placement.steps_back = 0;
                    next.report_unplaced_window(&index, height);
                }
                next.observed_offset = (next.offset + leading).max(0.);
                next.reach_goal(&index, height);
            }
            next.port = Some((height, width, body));
            next.retain_rows = old.port == next.port
                && if region.uikit {
                    free_edges
                        && report
                        && (next.jump_buffer.is_some()
                            || next.offset < height
                            || next.offset + 2. * height > index.total_height())
                } else {
                    step.abs() < 1. && old.retain_rows && next.jump_buffer.is_none()
                };
            next.passed = (tall::ROWS && region.uikit && old.port == next.port)
                .then(|| next.passed_row(old, &index, step, height))
                .flatten();
            if shift_at_edges && height > 0. {
                // A first clip movement can exceed a viewport before the worker
                // replies. Borrow an eighth of the clipped buffer at an opening
                // edge only when it can hold at least one estimated row.
                if old.port.is_none() && next.options.estimate <= height * APPKIT_OPENING_RESERVE {
                    if let Some(side) = next.opening_side(&index, height) {
                        next.lead_mult[side] += APPKIT_OPENING_RESERVE;
                        if self.handler(id, EventKind::Scroll).is_some() {
                            next.opening_reserve = Some(side as u8);
                        }
                    }
                } else if old.port == next.port && step.abs() >= 1. && next.jump_buffer.is_none() {
                    let reports = self.handler(id, EventKind::Scroll).is_some();
                    if old.jump_buffer.is_none() {
                        next.appkit_scroll_lead(&index, old, step, reports);
                    }
                    // When even the full forward lead cannot cover two steps,
                    // reserve one in each direction if both fit. Include one
                    // row of rounding before giving up the second step.
                    let distance = step.abs() / height;
                    if reports
                        && next.options.estimate <= height * APPKIT_OPENING_RESERVE
                        && 2. * distance > 3.2 + next.options.estimate / height
                        && 2. * distance <= 4.2
                    {
                        let ahead = usize::from(step > 0.);
                        let back = 1 - ahead;
                        let lead = &mut next.lead_mult;
                        lead[back] = lead[back].max(distance).min(4.2 - distance);
                        lead[ahead] = lead[ahead].max(distance).min(4.2 - lead[back]);
                    }
                }
            }
            if next.opening_extension(&index, height).is_none() {
                next.opening_reserve = None;
            }
            next.remeasure = false;
            Ok(())
        };
        if measure().is_err() {
            return Err(fault(CoreFault::InvalidPlan));
        }
        let refused_style = crate::field::RefusedStyle::default();
        let publish_row = crate::field::repeated::<SELECT>(
            &self.plan,
            state.columns::<SELECT>(),
            self.styles.as_deref(),
            state.theme.as_ref(),
            region.descriptions,
            state.no_grid,
            &refused_style,
        );
        let program = rows::Program::new::<SELECT>(
            state,
            region
                .kept_links
                .ok_or_else(|| fault(CoreFault::InvalidPlan))?,
            region.program::<SELECT>(),
            region.positions,
            &publish_row,
        );
        let changes = BTreeMap::new();
        let mut image = Image::<DATA>::new(state, &changes);
        image.project_fields = state.project_fields;
        let baked = self.styles.as_ref().and_then(|s| s.values());
        let windows = region.windows();
        let handles_start = report && handles_start;
        let handles_end = report && handles_end;
        let mut diagnostic = None;
        let mut times = None;
        let mut tasks = None;
        let result = self.core.turn(|turn| {
            turn.with_baked_styles(baked, |turn| {
                let staged = || {
                    let mut outer = None;
                    let writes = LocalWrites::new();
                    let changed = BTreeSet::new();
                    // A scroll cannot reorder keys. Even after a move, the same
                    // rows and spacers can stay if subscriptions still match.
                    let (window, bands) = next.window_children()?;
                    let confirmed = old.port == next.port
                        && next.sections_stand()
                        && !next.measured_reads.reset
                        && next.measured_reads.toggled.is_empty()
                        && window
                            .iter()
                            .copied()
                            .eq(old.mounted.iter().map(|m| m.child));
                    let mut change = if confirmed {
                        FeedbackChange::Window(Patch {
                            index_turn: Some(armed),
                            #[cfg(test)]
                            rendered: 0,
                            list: next,
                            live: live.clone(),
                        })
                    } else if let Some(windows) = windows {
                        let kept = region.rows.as_ref().map(|(_, kept)| kept.as_ref());
                        let mut sites = windows.sites(program, &changed, &writes, kept);
                        sites.scroll(id, next, window, armed, &self.plan, &mut image)?;
                        let (change, _) = region.finish_windows::<DATA, SELECT>(
                            &self.plan,
                            program,
                            &mut image,
                            &writes,
                            turn,
                            RefCell::new(sites),
                            &mut outer,
                            false,
                        )?;
                        FeedbackChange::Windows(change, outer)
                    } else {
                        let realized = within(&next.site.frames, &mut image, |scope| {
                            next.realize(
                                window, old, &program, &self.plan, scope, &changed, live, &writes,
                                false, MAX_STRING,
                            )
                        })?;
                        let mut patch = next.place(old, &program, turn, id, live, realized)?;
                        patch.index_turn = Some(armed);
                        FeedbackChange::Window(patch)
                    };
                    let list = match &mut change {
                        FeedbackChange::Window(patch) => &mut patch.list,
                        FeedbackChange::Windows(changes, _) => changes.edited_list(id),
                    };
                    let stands = report && confirmed && step == 0. && list.stands_as(old);
                    let handles = (handles_start, handles_end);
                    let feedback = list.feedback(height, before, stands, bands, handles, marks)?;
                    let mut journal = core::mem::take(&mut image.turn.journal);
                    if let Some(columns) = state.columns::<SELECT>() {
                        (columns.store.lines)(turn, &mut journal);
                    }
                    refused_style.report(&mut journal);
                    // A scroll mounts rows outside ordinary settlement. Commit their labels
                    // and next deadlines only if the same turn accepts the window.
                    if let Some(live) = state.live_times::<SELECT>().filter(|_| !confirmed) {
                        let mut names = self.mounted.names.clone();
                        let (next, _) =
                            live.stage(turn, &mut names, state.now_ms, &live.context)?;
                        times = Some((Box::new(next), names));
                    }
                    if const { SELECT & crate::TIMERS != 0 }
                        && !confirmed
                        && !self.plan.component_def_timers.is_empty()
                    {
                        let lives = match &change {
                            FeedbackChange::Window(patch) => vec![&patch.live],
                            FeedbackChange::Windows(edits, outer) => {
                                timers::staged_lives::<SELECT>(region, outer.as_ref(), Some(edits))
                            }
                        };
                        let next = timers::mount::<DATA>(&self.plan, state, &lives, None);
                        tasks = Some(next.map_err(|e| {
                            diagnostic = Some(e);
                            CoreFault::InvalidPlan
                        })?);
                    }
                    let journal = once(journal);
                    self.journal
                        .try_reserve(journal.len())
                        .map_err(|_| CoreFault::AllocationRefused)?;
                    Ok((change, feedback, journal))
                };
                staged().map_err(|failure| feedback_fault(&self.plan, failure, &mut diagnostic))
            })
        });
        let (change, feedback, journal) = result.map_err(|verdict| {
            if let Some(exact_plan::BindingsId(binding)) = refused_style.get() {
                return ActionError::MalformedStyle { binding };
            }
            diagnostic.unwrap_or(ActionError::Core(verdict))
        })?;
        match change {
            FeedbackChange::Windows(changes, outer) => {
                let region = self.state.as_mut().unwrap().region.as_mut().unwrap();
                if let Some(outer) = outer {
                    region.install_region(outer);
                }
                let payload = region
                    .program
                    .downcast_mut::<forest::Payload>()
                    .expect("window registry");
                changes.install(&mut payload.windows);
            }
            FeedbackChange::Window(patch) => {
                let (list, live) = self.window_mut(id).expect("committed window");
                patch.install(list, live);
            }
        }
        if let Some(tasks) = tasks {
            self.state.as_mut().unwrap().instance_timers = tasks;
        }
        if let Some((next, names)) = times {
            self.state.as_mut().unwrap().live_times = Some(next);
            self.mounted.names = names;
        }
        self.journal.extend(journal);
        Ok(feedback)
    }

    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    pub(in crate::state) fn list_row(&self, row: SlotId) -> Option<crate::state::reveals::ListRow> {
        let id = self.core.layout_output(row)?.parent?;
        let list = self.list(id)?;
        let Child::Row(at) = list.mounted.iter().find(|m| m.slot == Some(row))?.child else {
            return None;
        };
        let key = list.index.borrow().held_key(at)?;
        Some((id, key))
    }

    /// Only a live index can confirm deletion (Some(None)). A missing
    /// window or unavailable geometry gives no answer.
    pub fn list_item_top(&self, id: SlotId, ident: &str) -> Option<Option<f64>> {
        let index = self.list(id)?.index.borrow();
        let Some(position) = index.position(ident) else {
            return Some(None);
        };
        Some(Some(index.prefix(position)? + index.leading()))
    }
}

enum FeedbackChange {
    Windows(forest::Changes, Option<super::super::RegionChange>),
    Window(Patch),
}

fn feedback_fault(
    plan: &Plan,
    failure: rows::Failure,
    diagnostic: &mut Option<ActionError>,
) -> CoreFault {
    match failure {
        rows::Failure::Fault(f) => f,
        rows::Failure::Trap(e) => {
            let fault = if e.constraint().is_some() {
                CoreFault::IntegerOverflow
            } else {
                CoreFault::InvalidPlan
            };
            *diagnostic = Some(settlement::region_refusal(plan, e));
            fault
        }
    }
}
