//! Style cascade, DOM links and delegated layout seam in slot pages.
//! `exact-core` owns no layout solver: geometry is delegated through [`LayoutDriver`].
#[cfg(exact_dials)]
mod dials;
#[cfg(exact_dials)]
pub use dials::{dial_set, DialPaint, DialSet};
pub mod driver;
pub mod env;
pub use env::{LayoutEnv, LayoutRegions, SegmentRect, ViewportFold};
pub(crate) mod insets;
pub use insets::{
    enable as enable_insets, enable_with_env as enable_layout_env, FontBases, FontCalculation,
    FontResolver,
};
#[cfg(exact_button_metrics)]
mod button;
pub mod eligibility;
#[cfg(exact_button_metrics)]
pub use button::{ButtonMetrics, ButtonRequest};
mod kind;
#[cfg(exact_theme_modes)]
pub use crate::style_ir::modes::Modes;
pub use kind::{
    form_control_size, measured_button_ordinal, measured_button_size, native_button_size,
    LayoutKind, CHECKBOX_FACE, SELECT_FACE, SELECT_RTL_FACE,
};
mod output;
pub use output::{Extended, LayoutOutput, ScrollPort, FIELD_MARGINS};
use output::{HORIZONTAL_SCROLL, OVERSCROLL_Y};
mod points;
use points::{points, GridLines};
pub use points::{Collapsed, MeasurePoints, OwnedTextRun, PointFrame, RunElement, TextRequest};
mod runs;
#[cfg(exact_markdown_runs)]
pub use runs::run_decorations;
#[cfg(exact_run_room)]
pub use runs::run_room;
#[cfg(all(exact_markdown_runs, not(exact_inline_atoms)))]
pub type MarkdownRuns = fn(&str, &ComputedStyle) -> Vec<OwnedTextRun>;
/// The reader also takes the text's declared atoms and the faces its app supplies.
#[cfg(exact_inline_atoms)]
pub type MarkdownRuns =
    alloc::rc::Rc<dyn Fn(&str, &ComputedStyle, &AtomSource) -> Vec<OwnedTextRun>>;
/// The `atoms` and `atomFaces` of one text, as their tables' text (LLP 1045.000 D2, D3).
#[cfg(exact_inline_atoms)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtomSource {
    pub kinds: alloc::string::String,
    pub faces: alloc::string::String,
}
/// A native view factory answers a width in points from the tag and the current props.
/// The optional baseline is measured from the top of the returned height.
#[cfg(exact_native_measure)]
pub type NativeFit = fn(&str, &str, f32) -> Option<(f32, Option<f32>)>;

/// A session may already be open when the host attaches its destination.
/// Keep the binding shared with leaves created by that first layout.
#[cfg(exact_native_measure)]
pub struct NativeMeasure {
    pub fit: NativeFit,
    pub destination: core::cell::RefCell<Option<Box<dyn NativeDestination>>>,
}

#[cfg(exact_native_measure)]
pub trait NativeDestination {
    fn measure(
        &self,
        slot: SlotId,
        tag: &str,
        props: &str,
        width: f32,
    ) -> Option<(f32, Option<f32>)>;
    fn changed(&self, slot: SlotId) -> bool;
    fn retire(&self, slot: SlotId);
}

#[cfg(exact_native_measure)]
impl crate::Turn<'_> {
    /// Native leaves use the driver's transactional text and reservation for their two inputs.
    pub fn native_measure_input(
        &mut self,
        id: SlotId,
        tag: bool,
        value: Option<&str>,
    ) -> Result<(), CoreFault> {
        self.stage(|s| {
            if let Some(driver) = s.layout_links.driver.as_mut() {
                if tag {
                    driver.set_text_reservation(id, value)?;
                } else {
                    while !driver.set_text(id, value.unwrap_or("{}"))? {}
                }
                s.layout.needs_flush = true;
            }
            Ok(())
        })
    }
}

#[cfg(all(
    exact_native,
    any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
))]
impl crate::Turn<'_> {
    pub fn set_hint_size(&mut self, id: SlotId, size: Option<u8>) -> Result<(), CoreFault> {
        self.stage(|s| {
            if !s.layout.rows.get(id).is_some_and(|row| {
                matches!(row.kind, LayoutKind::Field | LayoutKind::TextArea)
                    && row.style.get().content_sized_field()
            }) {
                return Ok(());
            }
            if let Some(driver) = s.layout_links.driver.as_mut() {
                driver.set_hint_size(id, size)?;
                s.layout.needs_flush = true;
            }
            Ok(())
        })
    }
}

mod session;
mod shift;
#[cfg(exact_text_limit)]
mod text_limit;
pub use driver::{
    DriverStats, LayoutDelta, LayoutDriver, LayoutDriverFactory, LayoutFlush, LayoutInterior,
    LayoutRefusalKey, LayoutRetirement, OwnerBlock, ScrollBounds, BASELINE_NOT_KNOWN,
};
pub use session::SessionInputs;

/// Supplied by the embedded host so the layout driver's vtable need not retain sizing code.
pub type RootMargins = fn(&dyn LayoutDriver, SlotId, i32) -> Result<[i32; 4], CoreFault>;
pub type RefreshFonts = fn(&mut dyn LayoutDriver) -> Result<(), CoreFault>;
#[cfg(exact_tier2_text)]
pub use session::ShaperAttachHook;
pub use session::TextSource;
pub(crate) use session::{InlineChanges, LayoutLinks};
mod tree;

use crate::{
    journal::TxnJournal,
    scene_delta::Text,
    shared::{Handle, Pool},
    slot::{try_box, CompactSlot, PagedColumn},
    style_ir::*,
    CoreFault, SlotId,
};
use alloc::{boxed::Box, vec::Vec};
use core::cell::Ref;

/// Maximum depth of one flat layout chain, matching the format's site depth.
pub const MAX_LAYOUT_DEPTH: u16 = 256;
/// Whether a native button's text reservation, the titles named by `-exact-sizing-titles`,
/// takes part in its size.
pub const SIZING_TITLES: bool = cfg!(any(not(exact_core_product), exact_sizing_titles));
/// Whether the second of two texts in a native button's column takes a line of its own.
pub const BUTTON_SUBTITLES: bool = cfg!(any(not(exact_core_product), exact_button_subtitles));
/// The grid solver's limit on the tracks of one axis (LLP 1186): a bare grid takes a
/// row for each in-flow child.
pub const GRID_TRACK_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Constraints {
    pub width: i32,
    pub height: i32,
}
impl Constraints {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
    /// Convert a positive host viewport to the solver's nearest 1/64 point.
    pub fn from_points(width: f32, height: f32) -> Option<Self> {
        fn length(points: f32) -> Option<i32> {
            let rounded = f64::from(points) * 64. + 0.5;
            (1. ..f64::from(i32::MAX) + 1.)
                .contains(&rounded)
                .then_some(rounded as i32)
        }
        Some(Self::new(length(width)?, length(height)?))
    }
    fn validate(self) -> Result<Self, CoreFault> {
        if self.width < 0 || self.height < 0 {
            return Err(CoreFault::OutOfBounds);
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measurement {
    pub width: i32,
    pub height: i32,
    pub baseline: i32,
}
/// The fixed layout input, and the resolved text style a point-space host measures with:
/// its exact size, effective weight and line height.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FontSize {
    pub units: i32,
    point_bits: u32,
    pub weight: u16,
    pub direction: Direction,
    pub alignment: u8,
    /// Bit 0: field, bits 1..=3: white_space (0..=4), bit 4: text_overflow, bit 5: single-line editor, bit 6: Markdown, bit 7: AppKit field without the system's border.
    flags: u8,
    /// The `text-transform` of a Markdown source, for its reader to apply.
    transform: u8,
    /// A named style's leading times the size; `None` is normal.
    leading_bits: u32,
    pub face: crate::style_ir::TextFace,
}
impl FontSize {
    pub fn points(self) -> f32 {
        f32::from_bits(self.point_bits)
    }
    pub fn leading(self) -> Option<f32> {
        (self.leading_bits != u32::MAX).then(|| f32::from_bits(self.leading_bits))
    }
    /// The same font at another size in 1/64 px. The line height follows the size where the
    /// style states it as a number.
    pub fn resized(mut self, units: i32, start: crate::style_ir::named::FontStart) -> Self {
        let points = units as f32 / 64.;
        self.units = units;
        self.point_bits = points.to_bits();
        self.leading_bits = start.line_height(points).map_or(u32::MAX, f32::to_bits);
        self
    }
    pub fn field(self) -> bool {
        self.flags & 1 != 0
    }
    /// The font of a Markdown source, whose reader applies `transform` to the words it shows.
    pub fn with_markdown(mut self, transform: u8) -> Self {
        self.flags |= 64;
        self.transform = transform;
        self
    }
    pub fn is_markdown(self) -> bool {
        self.flags & 64 != 0
    }
    /// The same field measured without AppKit's border.
    #[cfg(exact_host_appkit)]
    pub fn without_border(mut self) -> Self {
        self.flags = (self.flags & !32) | 128;
        self
    }
    pub fn is_bare_field(self) -> bool {
        self.flags & 128 != 0
    }
    pub fn white_space(self) -> u8 {
        (self.flags >> 1) & 0x7
    }
    pub fn text_overflow(self) -> u8 {
        (self.flags >> 4) & 0x1
    }
}
const _: () = assert!(core::mem::size_of::<FontSize>() <= 24);

/// The compact font and any extra rows borrowed for one measurement.
#[derive(Clone, Copy)]
pub struct MeasureFont<'a> {
    pub size: FontSize,
    pub typography: Option<&'a TypographyRows>,
    pub runs: Option<&'a [OwnedTextRun]>,
}
pub use points::{collapses, font_size, point_units};
/// The host boundary of text measurement. Every method is the host's to answer; a hostless
/// grid measurer answers through [`Grid`].
pub trait TextMeasurer {
    /// A text node's measurement, with its exact point receipt when the host has one.
    fn receipt(
        &self,
        text: &str,
        size: MeasureFont<'_>,
        width: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault>;
    /// A field's measurement from its one- or two-line sample.
    fn field_receipt(
        &self,
        multiline: bool,
        size: MeasureFont<'_>,
        width: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault>;
    /// A measurement without wrapping.
    fn unwrapped(
        &self,
        text: &str,
        size: MeasureFont<'_>,
        available: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault>;
    fn min_content(&self, text: &str, size: MeasureFont<'_>) -> Result<Measurement, CoreFault>;
    /// The host answers in points, and positions follow its receipts.
    fn point_geometry(&self) -> bool;
    /// The height of the platform's slider, where that is not the control table's.
    #[cfg(not(exact_core_product))]
    fn slider_height(&self) -> Option<i32> {
        None
    }
}
/// A hostless measurer on the 1/64 grid: one question, no point receipts.
pub trait GridMeasure {
    fn measure(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault>;
}
/// Field samples a measurer answers for a one- and two-line field.
pub const FIELD_SAMPLES: [&str; 2] = [
    "00000000000000000000",
    "00000000000000000000\n00000000000000000000",
];
/// A grid measurer at the host boundary.
pub struct Grid<M>(pub M);
impl<M: GridMeasure> TextMeasurer for Grid<M> {
    fn receipt(
        &self,
        text: &str,
        size: MeasureFont<'_>,
        width: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault> {
        Ok((self.0.measure(text, size, width)?, None))
    }
    fn field_receipt(
        &self,
        multiline: bool,
        size: MeasureFont<'_>,
        width: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault> {
        let sample = FIELD_SAMPLES[usize::from(multiline)];
        Ok((self.0.measure(sample, size, width)?, None))
    }
    fn unwrapped(
        &self,
        text: &str,
        size: MeasureFont<'_>,
        available: i32,
    ) -> Result<(Measurement, Option<[f32; 3]>), CoreFault> {
        Ok((self.0.measure(text, size, available)?, None))
    }
    fn min_content(&self, text: &str, size: MeasureFont<'_>) -> Result<Measurement, CoreFault> {
        self.0.measure(text, size, 0)
    }
    fn point_geometry(&self) -> bool {
        false
    }
}
/// `white-space` values that suppress soft wrapping, in the kernel's wire order.
#[cfg(any(exact_host_appkit, exact_run_room))]
const WHITE_SPACE_PRE_WRAP: u8 = 1;
const WHITE_SPACE_NOWRAP: u8 = 2;
const WHITE_SPACE_PRE: u8 = 4;
/// The grid measurer hostless fixtures link as their text measurer.
pub const MONOSPACE: Grid<Monospace> = Grid(Monospace);
pub struct Monospace;
impl GridMeasure for Monospace {
    fn measure(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        let mut grid = GridLines::new(font, width);
        if grid.nowrap {
            let mut collapsed = Collapsed::default();
            collapsed.push(text);
            grid.line(collapsed.length(), 1)?;
        } else {
            for each in text.split('\n') {
                grid.line(each.chars().count(), 1)?;
            }
        }
        grid.finish()
    }
}
impl Monospace {
    /// The grid's measurement from a summary of the text: each distinct length of a line
    /// between line feeds with how many lines have it, and the text's [`Collapsed`] length.
    /// It equals [`GridMeasure::measure`] over the text, in work bounded by the summary.
    pub fn summarized(
        lengths: &[(usize, usize)],
        collapsed: usize,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        let mut grid = GridLines::new(font, width);
        if grid.nowrap {
            grid.line(collapsed, 1)?;
        } else {
            for &(length, count) in lengths {
                grid.line(length, count)?;
            }
        }
        grid.finish()
    }
}
fn mul(a: i32, b: i32) -> Result<i32, CoreFault> {
    a.checked_mul(b).ok_or(CoreFault::IntegerOverflow)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutCounters {
    pub solver_work: u64,
    pub nodes_measured: u64,
    pub containers_laid_out: u64,
    pub boundary_short_circuits: u64,
    pub rollback_records_replayed: u64,
    pub child_visits: u64,
    pub line_item_reads: u64,
    pub restyle_visits: u64,
    /// The words of the set of named boxes that a body change read to find them.
    pub named_reads: u64,
    /// Root-mask checks performed when skipping roots already restyled on a body change.
    pub named_root_checks: u64,
    pub custom_property_steps: u64,
    /// Host text questions: receipts, unwrapped and minimum-content measurements.
    pub host_measurements: u64,
    /// Questions the delegated solver asked its children's solvers.
    pub solver_questions: u64,
    #[cfg(debug_assertions)]
    pub measured_leaf_questions: u64,
}
/// A product with a border-style declaration retains its painted sides.
pub type BorderReader = fn(&ComputedStyle) -> crate::style_ir::BorderPaint;
pub fn read_border(style: &ComputedStyle) -> crate::style_ir::BorderPaint {
    style.border_paint()
}
mod inheritance;
use inheritance::Subscribers;
use session::StoredStyle;
/// A computed style as its rows hold it: an entry of the seam's pool, which a refused
/// allocation leaves as it was.
#[derive(Clone)]
pub(crate) struct Shared(Handle<StoredStyle>);
impl Shared {
    fn get(&self) -> Ref<'_, ComputedStyle> {
        Ref::map(self.0.get(), StoredStyle::get)
    }
    #[inline]
    fn ptr_key(&self) -> usize {
        core::ptr::from_ref(&*self.get()) as usize
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct MountKey {
    site: usize,
    parent_style: usize,
    kind: LayoutKind,
    is_last: bool,
}
#[derive(Clone)]
struct KeptStyle {
    style: Shared,
    hash: u64,
    memo: Option<MountKey>,
}
use session::style_hash;
impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        self.0.identical(&other.0) || *self.get() == *other.get()
    }
}
impl Eq for Shared {}
impl core::fmt::Debug for Shared {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.get().fmt(f)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutRow {
    #[cfg(exact_markdown_runs)]
    markdown: bool,
    #[cfg(exact_inline_atoms)]
    atoms: Option<alloc::rc::Rc<AtomSource>>,
    formatted_time: bool,
    reads_body: bool,
    /// Republish changes of caption direction, scroll spacing or platform ink at fixed bounds.
    #[cfg(any(exact_native, exact_platform_paint))]
    repaint: bool,
    /// Moves on with each change of [`ComputedStyle::line_inks`] or
    /// [`ComputedStyle::underline_offset`].
    #[cfg(exact_decoration_ink)]
    line_inks: u8,
    /// Zero until a step changes the box's paint, then 1 and 2 by turns.
    #[cfg(exact_dials)]
    dial: u8,
    kind: LayoutKind,
    pub(crate) text: Text,
    site: StyleSite,
    state: SelectorState,
    /// One allocation for the boxes styled alike ([`LayoutSeam::shared`]).
    style: Shared,
    inline: InlineStyle,
    parent: Option<SlotId>,
    first: CompactSlot,
    last: CompactSlot,
    prev: CompactSlot,
    next: CompactSlot,
    subscribers: Subscribers,
    inherit_prev: CompactSlot,
    inherit_next: CompactSlot,
    space: Constraints,
    #[cfg(exact_typography)]
    content_baseline: u32,
    /// The size of a line that shrank to its box (`text-fit`), in 1/64 px, or zero.
    #[cfg(exact_text_fit)]
    shrunk: i32,
    rect: Rect,
    baseline: i32,
    interior: Option<Box<[LayoutInterior; 1]>>,
    /// The room before and after a run inside a paragraph, in 1/64 px.
    #[cfg(exact_run_room)]
    room: [i32; 2],
    participates: bool,
}
#[cfg(target_pointer_width = "64")]
const _: () = {
    let layout = if cfg!(any(exact_typography, exact_text_fit)) {
        216
    } else {
        208
    } + if cfg!(exact_inline_atoms) { 8 } else { 0 }
        + if cfg!(exact_run_room) { 8 } else { 0 }
        + if cfg!(exact_dials) { 8 } else { 0 };
    assert!(core::mem::size_of::<LayoutRow>() <= layout);
    let extended = if crate::style_ir::TEXT_LANGUAGE {
        132
    } else {
        120 + if cfg!(exact_decoration_ink) { 4 } else { 0 }
    };
    assert!(core::mem::size_of::<Extended>() <= extended);
};
/// A box before its first style: what a mount is given.
pub(crate) struct Unstyled {
    pub kind: LayoutKind,
    pub text: Text,
    pub site: StyleSite,
    pub inline: InlineStyle,
    pub parent: Option<SlotId>,
    pub space: Constraints,
}
/// The styles the seam keeps for the next box styled alike.
const KEPT: usize = 32;
/// The modes in force and the boxes that a step of a dial visits, behind one pointer.
#[cfg(exact_theme_modes)]
#[derive(Default)]
pub(crate) struct ShownModes {
    pub(crate) modes: Modes,
    #[cfg(exact_dials)]
    readers: dials::Readers,
}
#[cfg(exact_theme_modes)]
impl core::ops::Deref for ShownModes {
    type Target = Modes;
    fn deref(&self) -> &Modes {
        &self.modes
    }
}
#[derive(Default)]
pub struct LayoutSeam {
    #[cfg(exact_markdown_runs)]
    markdown_runs: Option<MarkdownRuns>,
    #[cfg(test)]
    output_reads: core::cell::Cell<u32>,
    #[cfg(test)]
    recomputed: usize,
    #[cfg(test)]
    pub(crate) mount_cascades: u32,
    token_work: crate::style_ir::TokenWork,
    /// The session's column of the kernel's text-style table, by its index.
    column: u8,
    pub(crate) body: BodyFont,
    border_grid: Option<BorderGrid>,
    /// The named styles' link and the mounted boxes whose size starts from a named style,
    /// behind one pointer that a session whose links select no named style leaves empty.
    /// The marked boxes are the body's dependents wherever they are mounted, since a
    /// named style is read at the body: a body change visits these and no other box.
    /// Each mark is journaled, so a refused turn leaves the set as the turn before left
    /// it; a session that mounts no such box holds no word.
    pub(crate) named: Option<Box<named::Held>>,
    insets: Option<Box<insets::Insets>>,
    #[cfg(exact_theme_modes)]
    pub(crate) modes: Box<ShownModes>,
    needs_flush: bool,
    pending_paragraph: CompactSlot,
    has_mount_memo: bool,
    /// `CoreSession::set_native_button_sizing`, for a layout driver that is installed later.
    native_button_sizing: bool,
    /// Styles occupy a prefix of the ring until it fills. The next insertion replaces
    /// the oldest entry. Its undo restores both that entry and the insertion point.
    /// Start a lookup at the last match because adjacent rows often share styles.
    pool: Pool<StoredStyle>,
    styles: Option<Box<[Option<KeptStyle>; KEPT]>>,
    oldest: u8,
    last: u8,
    pub(crate) rows: PagedColumn<LayoutRow>,
    #[cfg(debug_assertions)]
    counters: LayoutCounters,
}
impl LayoutSeam {
    pub(crate) fn reclaim_pool(&self) {
        self.pool.give_back();
    }
    #[inline(never)]
    fn clear_mount_memo(&mut self) {
        if !self.has_mount_memo {
            return;
        }
        if let Some(styles) = self.styles.as_deref_mut() {
            for kept in styles.iter_mut().map_while(Option::as_mut) {
                kept.memo = None;
            }
        }
        self.has_mount_memo = false;
    }
    fn reset_turn(&mut self) {
        self.pending_paragraph = CompactSlot::NONE;
        self.clear_mount_memo();
        self.needs_flush = false;
    }
    pub(crate) fn begin(&mut self, driver: &mut Option<Box<dyn LayoutDriver>>) {
        #[cfg(debug_assertions)]
        {
            self.counters = LayoutCounters::default();
            self.token_work.0.set(0);
        }
        self.reset_turn();
        if let Some(d) = driver.as_mut() {
            d.begin();
        }
    }
    pub(crate) fn commit(&mut self, driver: &mut Option<Box<dyn LayoutDriver>>) {
        self.reset_turn();
        if let Some(d) = driver.as_mut() {
            while !d.commit() {}
        }
    }
    pub(crate) async fn commit_async(&mut self, driver: &mut Option<Box<dyn LayoutDriver>>) {
        self.reset_turn();
        if let Some(d) = driver.as_mut() {
            while !d.commit() {
                crate::stepped::yield_checkpoint().await;
            }
        }
    }
    fn count_rollback(&mut self, _n: u64) {
        #[cfg(debug_assertions)]
        {
            self.counters.rollback_records_replayed += _n;
        }
    }
    pub(crate) fn rollback(&mut self, driver: &mut Option<Box<dyn LayoutDriver>>) {
        self.reset_turn();
        if let Some(d) = driver.as_mut() {
            let replayed = loop {
                if let Some(n) = d.rollback() {
                    break n;
                }
            };
            self.count_rollback(replayed);
        }
    }
    pub(crate) async fn rollback_async(&mut self, driver: &mut Option<Box<dyn LayoutDriver>>) {
        self.reset_turn();
        if let Some(d) = driver.as_mut() {
            let replayed = loop {
                if let Some(n) = d.rollback() {
                    break n;
                }
                crate::stepped::yield_checkpoint().await;
            };
            self.count_rollback(replayed);
        }
    }
    pub(crate) fn rollback_row(
        &mut self,
        slot: u32,
        old: Option<(u32, LayoutRow)>,
    ) -> Result<(), CoreFault> {
        *self.rows.rows.get_mut(slot).ok_or(CoreFault::OutOfBounds)? = old;
        self.count_rollback(1);
        Ok(())
    }
    pub(crate) fn rollback_page(&mut self, slot: u32) -> Result<(), CoreFault> {
        self.rows.rows.discard_page(slot)?;
        self.count_rollback(1);
        Ok(())
    }
    pub fn counters(&self) -> LayoutCounters {
        #[cfg(debug_assertions)]
        return LayoutCounters {
            custom_property_steps: self.token_work.0.get(),
            ..self.counters
        };
        #[cfg(not(debug_assertions))]
        Default::default()
    }
    pub(crate) fn parent(&self, id: SlotId) -> Result<Option<SlotId>, CoreFault> {
        Ok(self.row(id)?.parent)
    }
    pub(crate) fn output_and_extended(
        &self,
        id: SlotId,
        borders: Option<BorderReader>,
    ) -> Option<(LayoutOutput, Option<Extended>)> {
        #[cfg(test)]
        self.output_reads.set(self.output_reads.get() + 1);
        let row = self.rows.get(id)?;
        let style = row.style.get();
        Some((
            self.row_output(row, &style),
            row.extended_with_style(&style, borders, self),
        ))
    }
    pub fn output(&self, id: SlotId) -> Option<LayoutOutput> {
        #[cfg(test)]
        self.output_reads.set(self.output_reads.get() + 1);
        let row = self.rows.get(id)?;
        Some(self.row_output(row, &row.style.get()))
    }
    pub(super) fn extended_with(
        &self,
        id: SlotId,
        borders: Option<BorderReader>,
    ) -> Option<Extended> {
        self.rows.get(id)?.extended(borders, self)
    }
    pub fn style(&self, id: SlotId) -> Option<Ref<'_, ComputedStyle>> {
        self.rows.get(id).map(|r| r.style.get())
    }
    #[inline]
    fn scan_style(&mut self, mut pred: impl FnMut(&mut KeptStyle) -> bool) -> Option<Shared> {
        let styles = self.styles.as_deref_mut()?;
        let start = usize::from(self.last);
        for range in [start..KEPT, 0..start] {
            for at in range {
                let Some(kept) = &mut styles[at] else { break };
                if pred(kept) {
                    self.last = at as u8;
                    return Some(kept.style.clone());
                }
            }
        }
        None
    }
    /// A computed style as a row holds it: the allocation of the last box styled alike,
    /// among the last few styled, or a new one in the place of the oldest. The rows of a
    /// list hold one between them, and a row's record and its preimage are that much
    /// smaller. A new entry keeps the driver's exact copy when available. The journal
    /// holds the displaced entry until the turn commits.
    #[inline]
    fn shared(
        &mut self,
        style: ComputedStyle,
        memo: Option<MountKey>,
        retained: Option<alloc::rc::Rc<ComputedStyle>>,
        j: &mut TxnJournal,
    ) -> Result<Shared, CoreFault> {
        let hash = style_hash(&style);
        if let Some(hit) = self.scan_style(|held| {
            if held.hash != hash || *held.style.get() != style {
                return false;
            }
            if memo.is_some() {
                held.memo = memo;
            }
            true
        }) {
            self.has_mount_memo |= memo.is_some();
            return Ok(hit);
        }
        j.reserve_one()?;
        if self.styles.is_none() {
            let mut entries = Vec::new();
            entries.try_reserve_exact(KEPT)?;
            entries.resize_with(KEPT, || None);
            self.styles = Some(entries.into_boxed_slice().try_into().ok().unwrap());
        }
        let shared = Shared(self.pool.put(StoredStyle::new(style, retained)?)?);
        if memo.is_some() {
            self.has_mount_memo = true;
        }
        let entry = KeptStyle {
            style: shared.clone(),
            hash,
            memo,
        };
        let at = self.oldest;
        let replaced = self.styles.as_mut().unwrap()[usize::from(at)].replace(entry);
        j.record(crate::journal::Undo::Style(at, replaced.map(|s| s.style)));
        self.oldest = (at + 1) % KEPT as u8;
        self.last = at;
        Ok(shared)
    }
    /// Put back what a refused turn's new style replaced among those kept.
    pub(crate) fn rollback_style(&mut self, at: u8, replaced: Option<Shared>) {
        self.styles.as_mut().unwrap()[usize::from(at)] = replaced.map(|style| {
            let hash = style_hash(&style.get());
            KeptStyle {
                style,
                hash,
                memo: None,
            }
        });
        self.oldest = at;
        self.clear_mount_memo();
    }
    pub(crate) fn require_container(&self, id: SlotId) -> Result<(), CoreFault> {
        let kind = self.row(id)?.kind;
        if !kind.accepts_child(LayoutKind::Container) {
            return Err(CoreFault::TypeMismatch);
        }
        Ok(())
    }
    pub(crate) fn is_progress(&self, id: SlotId) -> bool {
        self.row(id)
            .is_ok_and(|r| matches!(r.kind, LayoutKind::Progress | LayoutKind::ProgressBar))
    }
    pub(crate) fn is_text_paragraph(&self, id: SlotId) -> bool {
        self.row(id)
            .is_ok_and(|r| matches!(r.kind, LayoutKind::Text | LayoutKind::AbsentText))
    }
    pub(crate) fn row(&self, id: SlotId) -> Result<&LayoutRow, CoreFault> {
        self.rows.get(id).ok_or(CoreFault::StaleSlot)
    }
    fn log(&mut self, id: SlotId, j: &mut TxnJournal) -> Result<(), CoreFault> {
        j.before_layout(id, &mut self.rows)
    }
    fn edit(&mut self, id: SlotId, j: &mut TxnJournal) -> Result<&mut LayoutRow, CoreFault> {
        self.log(id, j)?;
        self.rows.get_mut(id).ok_or(CoreFault::StaleSlot)
    }
    fn count_restyle(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.counters.restyle_visits += 1;
        }
    }
    fn mount(
        &mut self,
        id: SlotId,
        new: Unstyled,
        text_str: &str,
        peer: Option<SlotId>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let (kind, parent, space) = (new.kind, new.parent, new.space);
        let (site, inline, text) = (new.site, new.inline, new.text);
        let (mut state, mut prev, mut ready) = (SelectorState::default(), None, None);
        if let Some(p) = parent {
            let parent = self.row(p)?;
            if !parent.kind.accepts_child(kind) {
                return Err(CoreFault::TypeMismatch);
            }
            prev = parent.last.get();
            site.last(&mut state, true)?;
            // The previous sibling may still have the last-child style the new box needs.
            if !inline.is_empty() {
                ready =
                    peer.and_then(|id| self.peer_style(id, Some(p), kind, &site, &state, &inline));
            }
            if let Some(prev) = prev {
                let row = self.edit(prev, j)?;
                row.next = CompactSlot::some(id);
                if row.site.last(&mut row.state, false)? {
                    self.restyle(prev, j, driver)?;
                }
            }
            let parent = self.edit(p, j)?;
            if parent.first.is_none() {
                parent.first = CompactSlot::some(id);
            }
            parent.last = CompactSlot::some(id);
        }
        self.count_restyle();
        let mount_key = MountKey {
            site: site.ptr_key(),
            parent_style: parent
                .and_then(|p| self.rows.get(p))
                .map_or(0, |r| r.style.ptr_key()),
            kind,
            is_last: parent.is_some(),
        };
        // The mount key describes a box before any inline declarations.
        let memo_hit = (self.has_mount_memo && inline.is_empty())
            .then(|| self.scan_style(|h| h.memo == Some(mount_key)))
            .flatten()
            .or(ready);
        let (style, named, inherits) = if let Some(hit) = memo_hit {
            let (named, inherits) = {
                let style = hit.get();
                if let Some(insets) = &mut self.insets {
                    insets.mark(id, None, Some(&style), j)?;
                }
                (style.named, style.inherits)
            };
            (hit, named, inherits)
        } else {
            #[cfg(test)]
            {
                self.mount_cascades += 1;
            }
            let parent_style = parent.and_then(|p| self.style(p));
            let pane = || self.font_pane(driver.as_deref(), id, parent);
            let compute = |parent: Option<&ComputedStyle>| {
                site.compute(
                    &state,
                    &inline,
                    parent,
                    self.column(),
                    kind,
                    self.body,
                    &self.token_work,
                    self.insets.as_deref().map(|e| (e, &pane as _)),
                    self.border_grid,
                )
            };
            #[cfg_attr(not(any(exact_theme_modes, exact_text_limit)), allow(unused_mut))]
            let mut style = compute(parent_style.as_deref())?;
            #[cfg(exact_text_limit)]
            let lowered = self.limited_parent(parent, &style, driver.as_deref())?;
            #[cfg(exact_text_limit)]
            if lowered.is_some() {
                style = compute(lowered.as_ref())?;
            }
            #[cfg(exact_theme_modes)]
            self.modes.resolve(&mut style, parent_style.as_deref())?;
            let cacheable = (inline.is_empty() && style.inset_readers() & insets::FONT_PANE == 0)
                .then_some(mount_key);
            // The key names the parent's style, not those above it.
            #[cfg(exact_text_limit)]
            let cacheable = cacheable.filter(|_| lowered.is_none());
            drop(parent_style);
            let (named, inherits) = (style.named, style.inherits);
            if let Some(insets) = &mut self.insets {
                insets.mark(id, None, Some(&style), j)?;
            }
            let style = self.shared(style, cacheable, None, j)?;
            (style, named, inherits)
        };
        let root_space = parent.is_none().then_some(space);
        if let Some(d) = driver.as_mut() {
            let style = style.get();
            while !d.mount(id, parent, kind, &style, text_str, root_space)? {}
        }
        self.log(id, j)?;
        self.depends(id, false, named, j)?;
        let row = LayoutRow {
            #[cfg(exact_markdown_runs)]
            markdown: false,
            #[cfg(exact_inline_atoms)]
            atoms: None,
            formatted_time: false,
            reads_body: false,
            #[cfg(any(exact_native, exact_platform_paint))]
            repaint: false,
            #[cfg(exact_decoration_ink)]
            line_inks: 0,
            #[cfg(exact_dials)]
            dial: 0,
            kind,
            text,
            site,
            state,
            style,
            inline,
            parent,
            subscribers: Default::default(),
            inherit_next: CompactSlot::NONE,
            inherit_prev: CompactSlot::NONE,
            first: CompactSlot::NONE,
            last: CompactSlot::NONE,
            prev: CompactSlot::from_option(prev),
            next: CompactSlot::NONE,
            space,
            #[cfg(exact_typography)]
            content_baseline: 0,
            #[cfg(exact_text_fit)]
            shrunk: 0,
            rect: Rect::default(),
            baseline: 0,
            interior: None,
            #[cfg(exact_run_room)]
            room: [0; 2],
            participates: false,
        };
        self.rows.insert(id, row)?;
        self.subscribe(id, 0, inherits, j)?;
        #[cfg(exact_dials)]
        self.sync_dial(id, j)?;
        self.sync_paragraph_runs(id, parent, j, driver)?;
        self.needs_flush = true;
        Ok(())
    }
    pub(crate) fn current_text(&self, id: SlotId) -> Option<&Text> {
        let row = self.rows.get(id)?;
        row.kind.is_text().then_some(&row.text)
    }
    pub(crate) fn set_text(
        &mut self,
        id: SlotId,
        text: &Text,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        if let Some(row) = self.rows.get_mut(id).filter(|r| {
            (r.kind.is_text() || cfg!(exact_date_metrics) && r.kind == LayoutKind::Date)
                && r.text != *text
        }) {
            j.before_layout_text(id, &row.text)?;
            row.text = text.clone();
            if let Some(d) = driver.as_mut() {
                text.with_str(|s| {
                    while !d.set_text(id, s)? {}
                    Ok::<_, CoreFault>(())
                })?;
            }
            self.sync_paragraph_runs(id, None, j, driver)?;
            self.needs_flush = true;
        }
        Ok(())
    }
    fn last(
        &mut self,
        id: SlotId,
        on: bool,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let row = self.edit(id, j)?;
        if row.site.last(&mut row.state, on)? {
            self.restyle(id, j, driver)?;
        }
        Ok(())
    }
    /// A body change visits roots, registered readers and their inheriting descendants.
    pub(crate) fn set_body(
        &mut self,
        roots: &[SlotId],
        body: BodyFont,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        if body == self.body {
            return Ok(());
        }
        j.before_body(self.body)?;
        self.body = body;
        if let Some(driver) = driver.as_deref_mut() {
            self.needs_flush |= driver.set_root_font(body)?;
        }
        self.clear_mount_memo();
        for &root in roots {
            self.restyle(root, j, driver)?;
        }
        if let Some(held) = &self.insets {
            for id in held
                .root_font_readers()?
                .into_iter()
                .filter(|id| !roots.contains(id))
            {
                self.restyle(id, j, driver)?;
            }
        }
        // The marked boxes are the link's to visit: a session without it has none.
        if let Some(visit) = self.named.as_deref().map(named::Held::restyle) {
            visit(self, roots, j, driver)?;
        }
        Ok(())
    }
    /// A turn sets the window's mode, which its roots pass down. New values for the tokens
    /// reach every box, since a box can name a token that its parent does not.
    #[cfg(exact_theme_modes)]
    pub(crate) fn set_modes(
        &mut self,
        modes: Modes,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        if modes == self.modes.modes {
            return Ok(());
        }
        let roots_only = modes.inks == self.modes.inks && modes.bits == self.modes.bits;
        j.before_modes(core::mem::replace(&mut self.modes.modes, modes))?;
        self.clear_mount_memo();
        let boxes: Vec<_> = (self.rows.iter())
            .filter(|(_, row)| !roots_only || row.parent.is_none())
            .map(|(id, _)| id)
            .collect();
        for id in boxes {
            self.restyle(id, j, driver)?;
            #[cfg(exact_dials)]
            self.sync_dial(id, j)?;
        }
        Ok(())
    }
    /// The session's column with the named styles' link it holds.
    fn column(&self) -> named::FontColumn {
        named::FontColumn::held(self.column, self.named.as_deref())
    }
    /// Take the session's column and hold the named styles' link its links select: a
    /// session is linked once, as it is made.
    pub(crate) fn link(&mut self, column: named::FontColumn, styles: Option<named::NamedStyles>) {
        self.column = column.index() as u8;
        self.clear_mount_memo();
        if let Some(styles) = styles {
            self.named.get_or_insert_with(|| styles.hold());
        }
    }
    /// The named styles' link the session holds, which the literal parser asks.
    pub(crate) fn names(&self) -> Option<named::NamedStyles> {
        self.named.as_deref().map(named::Held::link)
    }
    /// Count a word of the set of named boxes read to find them.
    pub(crate) fn count_named_read(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.counters.named_reads += 1;
        }
    }
    /// Count a root-mask check while skipping roots already restyled on a body change.
    pub(crate) fn count_named_root_check(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.counters.named_root_checks += 1;
        }
    }
    /// Mark a box whose style starts from a named style, or no longer does, as a dependent
    /// of the body. The set is made and grows through the named styles' link, which a
    /// session that can mount such a box holds.
    fn depends(
        &mut self,
        id: SlotId,
        was: bool,
        is: bool,
        j: &mut TxnJournal,
    ) -> Result<(), CoreFault> {
        if was == is {
            return Ok(());
        }
        let held = self.named.as_deref_mut();
        held.ok_or(CoreFault::InvalidPlan)?.mark(id.slot, is, j)
    }
    /// Mark a slot's box as named where it is not, and unmark it where it is: a mark and
    /// its undo are the one step.
    pub(crate) fn mark_named(&mut self, slot: u32) {
        if let Some(held) = self.named.as_deref_mut() {
            held.toggle(slot);
        }
    }
    pub(crate) fn restyle(
        &mut self,
        id: SlotId,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        self.restyle_from(id, None, j, driver)
    }
    fn restyle_from(
        &mut self,
        id: SlotId,
        mut ready: Option<Shared>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        self.clear_mount_memo();
        let mut next = Some(id);
        let mut todo: Vec<SlotId> = Vec::new();
        while let Some(id) = next.take().or_else(|| todo.pop()) {
            self.count_restyle();
            let reads_body = self.row(id)?.reads_body;
            if reads_body {
                // The paint basis can change while the computed style stays fixed.
                self.log(id, j)?;
            }
            let shared = ready.take();
            #[cfg(test)]
            if shared.is_none() {
                self.recomputed += 1;
            }
            let row = self.row(id)?;
            let borrowed = shared.as_ref().map(Shared::get);
            let mut fresh = None;
            let new = match borrowed.as_deref() {
                Some(style) => style,
                None => {
                    let pane = || self.font_pane(driver.as_deref(), id, row.parent);
                    let compute = |parent: Option<&ComputedStyle>| {
                        row.site.compute(
                            &row.state,
                            &row.inline,
                            parent,
                            self.column(),
                            row.kind,
                            self.body,
                            &self.token_work,
                            self.insets.as_deref().map(|e| (e, &pane as _)),
                            self.border_grid,
                        )
                    };
                    let style =
                        fresh.insert(compute(row.parent.and_then(|p| self.style(p)).as_deref())?);
                    #[cfg(exact_text_limit)]
                    if let Some(parent) =
                        self.limited_parent(row.parent, style, driver.as_deref())?
                    {
                        *style = compute(Some(&parent))?;
                    }
                    #[cfg(exact_theme_modes)]
                    self.modes
                        .resolve(style, row.parent.and_then(|p| self.style(p)).as_deref())?;
                    style
                }
            };
            #[cfg(any(exact_native, exact_platform_paint))]
            let repaint = new.repaint(&row.style.get(), row.kind);
            #[cfg(exact_decoration_ink)]
            let inked = new.line_ink_changed(&row.style.get());
            #[cfg(exact_view_that_fits)]
            let refits = new.view_that_fits() != row.style.get().view_that_fits();
            let (changes, was, relayout) = {
                let old = row.style.get();
                if new == &*old {
                    continue;
                }
                let relayout = !new.layout_equal(&old);
                (
                    new.inherited_changes(&old),
                    (old.inherits, old.named),
                    relayout,
                )
            };
            if changes != 0 {
                self.enqueue_readers(&row.subscribers, changes, &mut todo)?;
            }
            if let Some(insets) = &mut self.insets {
                let old = self.rows.get(id).ok_or(CoreFault::StaleSlot)?.style.get();
                insets.mark(id, Some(&old), Some(new), j)?;
            }
            self.subscribe(id, was.0, new.inherits, j)?;
            if !reads_body {
                self.depends(id, was.1, new.named, j)?;
            }
            let retained = match driver.as_mut() {
                Some(d) if relayout => d.set_and_retain_style(id, new)?,
                _ => None,
            };
            drop(borrowed);
            let new = shared.map_or_else(|| self.shared(fresh.unwrap(), None, retained, j), Ok)?;
            let row = self.edit(id, j)?;
            row.style = new;
            #[cfg(any(exact_native, exact_platform_paint))]
            {
                row.repaint ^= repaint;
            }
            #[cfg(exact_decoration_ink)]
            {
                row.line_inks = row.line_inks.wrapping_add(inked.into());
            }
            #[cfg(exact_dials)]
            self.sync_dial(id, j)?;
            #[cfg(exact_text_fit)]
            if relayout && self.row(id)?.shrunk != 0 {
                // The share by which its runs shrink depends on the paragraph's own size too.
                Self::touch_runs(&mut self.rows, j, id)?;
            }
            #[cfg(exact_view_that_fits)]
            if refits {
                self.touch_versions(id, j)?;
            }
            self.needs_flush |= relayout;
            self.sync_paragraph_runs(id, None, j, driver)?;
        }
        Ok(())
    }
    fn apply_delta(
        rows: &mut PagedColumn<LayoutRow>,
        j: &mut TxnJournal,
        delta: LayoutDelta,
    ) -> Result<(), CoreFault> {
        let Some(cur) = rows.get(delta.id) else {
            return Ok(());
        };
        // A text's first line is published beside its box: a baseline that moves
        // inside a box whose own baseline is held at its height is a change.
        #[cfg(exact_typography)]
        let first_line = cur.content_baseline == points(delta.first_line).to_bits();
        #[cfg(not(exact_typography))]
        let first_line = true;
        #[cfg(exact_text_fit)]
        let first_line = first_line && cur.shrunk == delta.shrunk;
        if cur.rect == delta.rect
            && cur.baseline == delta.baseline
            && cur.participates == delta.participates
            && cur.interior.as_deref().map(|[v]| *v) == delta.interior
            && first_line
        {
            return Ok(());
        }
        let new_interior = match (cur.interior.is_none(), delta.interior) {
            (true, Some(v)) => Some(try_box(v)?),
            _ => None,
        };
        j.before_layout(delta.id, rows)?;
        let r = rows.get_mut(delta.id).ok_or(CoreFault::StaleSlot)?;
        r.rect = delta.rect;
        r.baseline = delta.baseline;
        r.participates = delta.participates;
        match (new_interior, delta.interior) {
            (Some(boxed), _) => r.interior = Some(boxed),
            (None, Some(v)) => r.interior.as_mut().unwrap()[0] = v,
            (None, None) => r.interior = None,
        }
        #[cfg(exact_typography)]
        {
            r.content_baseline = points(delta.first_line).to_bits();
        }
        #[cfg(exact_text_fit)]
        if core::mem::replace(&mut r.shrunk, delta.shrunk) != delta.shrunk {
            Self::touch_runs(rows, j, delta.id)?;
        }
        Ok(())
    }
    fn record_flush_stats(&mut self, _stats: DriverStats) {
        #[cfg(debug_assertions)]
        {
            self.counters.solver_work += _stats.solver_work;
            self.counters.nodes_measured += _stats.nodes_revalidated;
            self.counters.containers_laid_out += _stats.full_roots;
            self.counters.boundary_short_circuits += _stats.short_circuits;
            self.counters.child_visits += _stats.child_questions;
            self.counters.solver_questions += _stats.child_questions;
            self.counters.measured_leaf_questions += _stats.measured_leaf_questions;
            self.counters.host_measurements += _stats.host_measurements;
        }
        self.needs_flush = false;
    }
    pub(crate) fn flush(
        &mut self,
        j: &mut TxnJournal,
        links: &mut LayoutLinks,
    ) -> Result<(), CoreFault> {
        if !self.needs_flush {
            return Ok(());
        }
        self.flush_paragraph(j, &mut links.driver)?;
        let driver = links.driver.as_mut().ok_or(CoreFault::InvalidPlan)?;
        let rows = &mut self.rows;
        let stats = driver.flush_sync(&links.text, &mut |d| Self::apply_delta(rows, j, d))?;
        self.record_flush_stats(stats);
        Ok(())
    }
    pub(crate) async fn flush_async(
        &mut self,
        j: &mut TxnJournal,
        links: &mut LayoutLinks,
    ) -> Result<(), CoreFault> {
        if !self.needs_flush {
            return Ok(());
        }
        self.flush_paragraph(j, &mut links.driver)?;
        let driver = links.driver.as_mut().ok_or(CoreFault::InvalidPlan)?;
        let rows = &mut self.rows;
        let stats = driver
            .flush(&links.text, &mut |d| Self::apply_delta(rows, j, d))
            .await?;
        self.record_flush_stats(stats);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
