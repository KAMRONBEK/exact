//! Computed values and the tree read between mutation turns.
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::{
    shaper::{FeatureSetId, FontId, Lang},
    types::*,
    AspectRatio, AuthoredPercentage, LayoutRefusal, SizeKeyword, Solver,
};
use exact_layout_unit::*;

mod order;
mod overflow;
mod resolve;
mod root_size;
pub(crate) use root_size::RootSize;
mod row_users;
mod slots;
mod state;
mod tree;
pub(crate) use tree::PageWalk;
mod undo;
pub use overflow::SAFE_ALIGNMENT;
pub use resolve::*;
pub use row_users::always_uses_row;
use slots::{DependencyWalk, KeywordWalk};
pub(crate) use undo::{
    AncestorUndo, NodeFieldsSnapshot, RemovedNode, StyleChangeKind, TextFieldUndo,
};

macro_rules! keywords {
    ($($name:ident { $first:ident $(, $rest:ident)* });+ $(;)?) => {
        $(
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
            pub enum $name {
                #[default]
                $first,
                $($rest),*
            }
        )+
    };
}
keywords! {
    Display { Inline, None, Block, FlowRoot, InlineBlock, Flex, InlineFlex, Grid, InlineGrid, GridLanes, InlineGridLanes, Table, TableRow, TableCell, Contents };
    BoxSizing { ContentBox, BorderBox };
    Position { Static, Relative, Absolute, Fixed, Sticky };
    FlexDirection { Row, RowReverse, Column, ColumnReverse };
    FlexWrap { Nowrap, Wrap, WrapReverse, Balance, BalanceReverse };
    JustifyContent { Normal, FlexStart, FlexEnd, Start, End, Center, SpaceBetween, SpaceAround, SpaceEvenly, Stretch, SafeCenter, SafeEnd, SafeFlexStart, SafeFlexEnd };
    AlignItems { Normal, Stretch, Start, End, FlexStart, FlexEnd, Center, Baseline, LastBaseline, SafeCenter, SafeEnd, SafeFlexStart, SafeFlexEnd };
    AlignSelf { Auto, Normal, Stretch, Start, End, FlexStart, FlexEnd, Center, Baseline, LastBaseline, SafeCenter, SafeEnd, SafeFlexStart, SafeFlexEnd };
    AlignContent { Normal, Stretch, Start, End, FlexStart, FlexEnd, Center, SpaceBetween, SpaceAround, SpaceEvenly, Baseline, LastBaseline, SafeCenter, SafeEnd, SafeFlexStart, SafeFlexEnd, UnsafeCenter, UnsafeEnd, UnsafeFlexEnd };
    Overflow { Visible, Hidden, Clip, Scroll, Auto };
    FloatSide { None, Left, Right, InlineStart, InlineEnd };
    ClearSide { None, Left, Right, Both, InlineStart, InlineEnd };
    WhiteSpace { Normal, Nowrap, Pre, PreWrap, PreLine, BreakSpaces };
    LineBreak { Auto, Loose, Normal, Strict, Anywhere };
    WordBreak { Normal, BreakAll, KeepAll, BreakWord };
    OverflowWrap { Normal, BreakWord, Anywhere };
    TextWrap { Wrap, Nowrap, Balance };
    TextAlign { Start, End, Left, Right, Center, Justify };
    TextOrientation { Mixed, Sideways };
    UnicodeBidi { Normal, Embed, Isolate, BidiOverride, IsolateOverride, Plaintext }
}
impl FlexDirection {
    #[inline]
    pub fn is_column(self) -> bool {
        matches!(self, Self::Column | Self::ColumnReverse)
    }
    #[inline]
    pub fn is_reverse(self) -> bool {
        matches!(self, Self::RowReverse | Self::ColumnReverse)
    }
}

impl FlexWrap {
    pub fn is_balanced(self) -> bool {
        matches!(self, Self::Balance | Self::BalanceReverse)
    }

    pub fn is_reverse(self) -> bool {
        matches!(self, Self::WrapReverse | Self::BalanceReverse)
    }
}

impl Display {
    /// Route a child after its parent has checked eligibility for the layout path.
    #[inline]
    pub fn child_solver(self) -> Solver {
        match self {
            Self::Flex | Self::InlineFlex => Solver::Flex,
            d if d.is_grid_like() => Solver::Grid,
            Self::Table => Solver::Table,
            _ => Solver::Block,
        }
    }

    /// True for CSS Grid Level 3 Grid Lanes (`display: grid-lanes` / `inline-grid-lanes`).
    #[inline]
    pub fn is_grid_lanes(self) -> bool {
        matches!(self, Self::GridLanes | Self::InlineGridLanes)
    }
    /// True for CSS Grid and Grid Lanes displays routed to `Solver::Grid`.
    #[inline]
    pub fn is_grid_like(self) -> bool {
        matches!(
            self,
            Self::Grid | Self::InlineGrid | Self::GridLanes | Self::InlineGridLanes
        )
    }

    pub fn is_flex_or_grid(self) -> bool {
        matches!(self.child_solver(), Solver::Flex | Solver::Grid)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CalcId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum LengthValue {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
    AuthoredPercent(AuthoredPercentage),
    Calc(CalcId),
    Keyword(SizeKeyword),
}
impl LengthValue {
    /// Whether this is `auto`. A derived `==` can be a call, which counts in a loop over items.
    #[inline(always)]
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }
    /// An authored percentage, where 10,000 basis points are `100%`. `0%` and `100%` are exact as
    /// fractions, and get the form that a solver compares with where it has a shorter way for them.
    pub const fn from_basis_points(basis_points: i32) -> Self {
        match basis_points {
            0 => Self::Percent(0.),
            10_000 => Self::Percent(1.),
            _ => Self::AuthoredPercent(AuthoredPercentage::from_basis_points(basis_points)),
        }
    }
    fn has_nan(self, calc: &CalcTable) -> bool {
        match self {
            Self::Px(n) | Self::Percent(n) => n.is_nan(),
            Self::Calc(id) => calc.get(id).has_nan(),
            _ => false,
        }
    }
    pub fn is_percentage(self) -> bool {
        matches!(self, Self::Percent(_) | Self::AuthoredPercent(_))
    }
    /// This length as a sum. `auto` and the sizing keywords have none.
    pub fn sum(self, calc: &CalcTable) -> Option<CalcExpression> {
        let mut sum = CalcExpression::default();
        match self {
            Self::Auto | Self::Keyword(_) => return None,
            Self::Px(px) => sum.px = f64::from(px),
            Self::Percent(fraction) => sum.fraction = f64::from(fraction),
            Self::AuthoredPercent(percent) => sum.percent = percent,
            Self::Calc(id) => sum = *calc.get(id),
        }
        Some(sum)
    }
    /// Whether this value is literally `0px` (positive or negative zero).
    #[inline]
    pub fn is_zero_px(self) -> bool {
        matches!(self, Self::Px(px) if (px.to_bits() & 0x7fff_ffff) == 0)
    }
    /// Whether this value is a finite, non-negative pixel length (`Px(v)` with `v >= 0`).
    #[inline]
    pub fn is_nonneg_finite_px(self) -> bool {
        matches!(self, Self::Px(px) if {
            let bits = px.to_bits();
            (bits & 0x7fff_ffff) == 0 || bits < 0x7f80_0000
        })
    }
    /// Whether this value can never read a percentage basis (`Auto`, `Px`, or `Keyword`).
    #[inline]
    pub fn is_non_basis(self) -> bool {
        matches!(self, Self::Auto | Self::Px(_) | Self::Keyword(_))
    }
    /// Whether this value is an intrinsic sizing keyword (`min-content`, `max-content`, `fit-content`).
    #[inline]
    pub fn is_intrinsic_keyword(self) -> bool {
        matches!(self, Self::Keyword(k) if k.is_intrinsic())
    }
    /// Extract the intrinsic sizing keyword, if any.
    #[inline]
    pub fn intrinsic_keyword(self) -> Option<SizeKeyword> {
        match self {
            Self::Keyword(k) if k.is_intrinsic() => Some(k),
            _ => None,
        }
    }
    /// Whether this value is `SizeKeyword::Stretch`.
    #[inline]
    pub fn is_stretch(self) -> bool {
        matches!(self, Self::Keyword(SizeKeyword::Stretch))
    }
    /// Whether this value is `Auto` or an intrinsic keyword (non-definite without intrinsic resolution).
    #[inline]
    pub fn is_auto_or_intrinsic(self) -> bool {
        matches!(self, Self::Auto) || self.is_intrinsic_keyword()
    }
    /// Whether resolving this value needs the percentage basis.
    #[inline]
    pub fn reads_basis(self, calc: &CalcTable) -> bool {
        match self {
            Self::Percent(_) | Self::AuthoredPercent(_) => true,
            Self::Calc(id) => Self::calc_reads_basis(id, calc),
            _ => false,
        }
    }
    #[inline(never)]
    fn calc_reads_basis(id: CalcId, calc: &CalcTable) -> bool {
        calc.get(id).reads_basis()
    }
    /// A percentage, or a `calc()` whose only term is one: CSS Values 4
    /// §10.10 simplifies `calc(p%)` to `p%`, so both take one path.
    pub fn is_percentage_in(self, calc: &CalcTable) -> bool {
        match self {
            Self::Calc(id) => {
                let e = calc.get(id);
                e.px == 0. && e.reads_basis()
            }
            other => other.is_percentage(),
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Sub,
    Super,
    Top,
    TextTop,
    Middle,
    Bottom,
    TextBottom,
    Length(LengthValue),
}

/// A `calc()` length: pixels, a programmatic binary fraction of the basis
/// and an authored decimal percentage of it, summed against the typed basis
/// and rounded once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CalcExpression {
    pub px: f64,
    pub fraction: f64,
    pub percent: AuthoredPercentage,
}
impl CalcExpression {
    pub fn pixels(px: f64) -> Self {
        Self {
            px,
            ..Self::default()
        }
    }
    /// Pixels. Scaling by 64 is exact, so a sum without a percentage term
    /// equals `px + fraction * basis`.
    pub fn at(self, basis: LayoutUnit) -> f64 {
        let raw =
            self.px * 64. + self.fraction * f64::from(basis.raw()) + self.percent.raw_units(basis);
        raw / 64.
    }
    pub fn reads_basis(&self) -> bool {
        // An authored 0% still needs a definite basis. Only a missing
        // percentage has the default representation.
        self.fraction != 0. || self.percent != AuthoredPercentage::default()
    }
    pub(crate) fn has_nan(self) -> bool {
        self.px.is_nan() || self.fraction.is_nan()
    }
}
/// The pixels of a comparison entry against a basis, not a number for any
/// other entry (`calculation.rs`).
pub(crate) type Compare = fn(&CalcTable, CalcId, LayoutUnit) -> f64;
#[derive(Default, Debug)]
pub struct CalcTable {
    #[cfg(test)]
    box_scans: core::cell::Cell<usize>,
    pub(crate) expressions: Vec<CalcExpression>,
    /// Set only when a comparison is inserted, so a table without one links
    /// no comparison evaluator.
    pub(crate) compare: Option<Compare>,
    pub(crate) owners: Option<Box<dyn crate::incremental::Sharing>>,
}
impl CalcTable {
    /// Whether the end of a turn can release a calculation this style names.
    pub fn can_release(&self, style: &BoxStyle) -> bool {
        self.owners.as_ref().is_some_and(|o| o.is_named_by(style))
    }
    /// Store a linear expression. One whose fraction is not finite is stored
    /// as not a number, refused as any is: an infinite fraction marks a
    /// comparison's entry, which only `insert_value` writes.
    pub fn insert(&mut self, mut expression: CalcExpression) -> CalcId {
        if expression.fraction.is_infinite() {
            expression.px = f64::NAN;
        }
        let id = self.next_id();
        self.expressions.push(expression);
        id
    }
    pub(crate) fn next_id(&self) -> CalcId {
        CalcId(u32::try_from(self.expressions.len()).expect("calc table exhausted"))
    }
    pub fn get(&self, id: CalcId) -> &CalcExpression {
        &self.expressions[id.0 as usize]
    }
    pub fn resolve(
        &self,
        id: CalcId,
        basis: LayoutUnit,
        round: Rounding,
    ) -> Result<LayoutUnit, UnitDiagnostic> {
        let expr = self.get(id);
        let px = match self.compare {
            Some(compare) if expr.fraction.is_infinite() => compare(self, id, basis),
            _ => expr.at(basis),
        };
        LayoutUnit::saturating_from_f64(px, round)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum GridTrackSize {
    #[default]
    Auto,
    MinContent,
    MaxContent,
    Length(LengthValue),
    Fr(f32),
    MinMax(Box<(GridTrackSize, GridTrackSize)>),
    FitContent(LengthValue),
    MinLength([LengthValue; 2]),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridStyle {
    pub columns: Vec<GridTrackSize>,
    pub rows: Vec<GridTrackSize>,
}
keywords! {
    GridFlowAxis { Row, Column };
    GridPacking { Sparse, Dense };
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridAutoFlow {
    pub axis: GridFlowAxis,
    pub packing: GridPacking,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridLine {
    #[default]
    Auto,
    /// CSS grid lines are one-based. Negative lines count from the explicit end.
    Line(i32),
    Span(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridAlignment {
    Standard(AlignSelf),
    Safe(AlignSelf),
    /// `unsafe`. It differs from [`Self::Standard`] only for an absolute box that overflows
    /// the space between its insets (CSS Align 3 §4.4).
    Unsafe(AlignSelf),
    SelfStart {
        safe: bool,
    },
    SelfEnd {
        safe: bool,
    },
    Left {
        safe: bool,
    },
    Right {
        safe: bool,
    },
}
impl Default for GridAlignment {
    fn default() -> Self {
        Self::Standard(AlignSelf::Auto)
    }
}
/// CSS Grid Level 3 `flow-tolerance` / `item-tolerance` tie threshold for Grid Lanes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GridFlowTolerance {
    /// `normal`: resolves to `1em` per CSS Grid Level 3.
    #[default]
    Normal,
    /// Explicit `<length-percentage>` tie threshold (`Px(0.)` = strict shortest lane).
    Length(LengthValue),
    /// `infinite`: all candidate tracks tie, preserving strict flow order.
    Infinite,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridContainerStyle {
    pub auto_flow: GridAutoFlow,
    /// Implicit track patterns for the inline and block axes.
    pub auto_tracks: [Vec<GridTrackSize>; 2],
    pub auto_repeat: [Option<GridAutoRepeat>; 2],
    pub justify_items: GridAlignment,
    /// A `-webkit-` text alignment also places normally aligned blocks.
    /// Store its `Left`, `Center` or `Right` edge in `TextStyle::text_align`.
    /// Other values place blocks at inline-start.
    pub legacy_text_align: bool,
    pub align_items: GridAlignment,
    pub flow_tolerance: GridFlowTolerance,
    /// Both axes share parent tracks. The parent places the projected
    /// children directly and takes its baselines from them.
    pub projected_subgrid: bool,
    /// Optional per-container track limit override (e.g. HTML tables laid out as
    /// grids, which allow up to `i16::MAX` rows). `None` uses `MAX_GRID_TRACKS`.
    pub track_limit: Option<u32>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct GridAutoRepeat {
    /// Index in the fixed template where the repeat is inserted.
    pub at: usize,
    pub tracks: Vec<GridTrackSize>,
    pub fit: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridItemStyle {
    /// Start and end lines for the inline and block axes.
    pub placement: [[GridLine; 2]; 2],
    pub justify_self: GridAlignment,
    pub align_self: GridAlignment,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IntrinsicSizeKeyword {
    MinContent = 1,
    MaxContent,
    FitContent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlexItemKeywords(u8);

impl FlexItemKeywords {
    fn get(self, shift: u8) -> Option<IntrinsicSizeKeyword> {
        match self.0 >> shift & 3 {
            1 => Some(IntrinsicSizeKeyword::MinContent),
            2 => Some(IntrinsicSizeKeyword::MaxContent),
            3 => Some(IntrinsicSizeKeyword::FitContent),
            _ => None,
        }
    }
    fn set(&mut self, shift: u8, value: Option<IntrinsicSizeKeyword>) {
        self.0 = (self.0 & !(3 << shift)) | (value.map_or(0, |k| k as u8) << shift);
    }
    pub fn preferred(self, axis: usize) -> Option<IntrinsicSizeKeyword> {
        self.get([0, 2][axis])
    }
    pub fn set_preferred(&mut self, axis: usize, value: Option<IntrinsicSizeKeyword>) {
        self.set([0, 2][axis], value);
    }
    pub fn basis(self) -> Option<IntrinsicSizeKeyword> {
        self.get(4)
    }
    pub fn set_basis(&mut self, value: Option<IntrinsicSizeKeyword>) {
        self.set(4, value);
    }
}

/// Clearance outside an item's place in the flex line (LLP 1263.001 D2).
#[derive(Clone, Debug, PartialEq)]
pub struct FlexOutset {
    /// Physical edges by which the border box reaches beyond that place.
    pub by: [LayoutUnit; 4],
    /// Added main-axis length outside the original flexible content.
    pub fixed: LayoutUnit,
    /// Added width that neither a length nor padding of the item holds: its content width lacks it.
    pub unheld: LayoutUnit,
}

/// Intrinsic inner sizes of a size-contained box in logical axes.
/// An absent override sizes the axis as if empty, which can still
/// leave room for the block's own columns (CSS Sizing 4 §5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SizeContainment {
    pub inline: Option<LayoutUnit>,
    pub block: Option<LayoutUnit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Containment {
    Size(SizeContainment),
    /// `contain: inline-size` with this `contain-intrinsic-inline-size`. The height still
    /// follows the content.
    Width(LayoutUnit),
}

/// Columns, breaks and containment share one optional allocation.
/// Any of them disqualifies a box from the simple layout paths.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockStyle {
    pub columns: ColumnStyle,
    pub containment: Option<Containment>,
}

/// What a box is to the parent that lays it out by rules of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxPart {
    /// The first in-flow block of a fieldset, placed over its block-start
    /// border. The caller supplies a blockified legend with zero block margins.
    RenderedLegend,
    /// A measurement wrapper whose children resolve heights against its parent.
    VirtualRow,
    TableCaption,
    TableRow,
    TableHead,
    TableBody,
    TableFoot,
    /// A cell of a table. It fills its slot, and its inline sizes count only towards the
    /// widths of the columns (CSS Tables 3 §3.8).
    TableCell,
    /// A table in a flex container, a grid or a cell. Its content sizes leave out the
    /// percentages of its columns.
    NestedTable,
}
#[derive(Clone, Debug)]
pub struct BoxStyle {
    pub display: Display,
    pub writing: Writing,
    pub text_orientation: TextOrientation,
    pub box_sizing: BoxSizing,
    pub leaf_sizing: crate::LeafSizing,
    pub position: Position,
    /// Transforms, filters and presented surfaces contain even fixed descendants.
    pub contains_fixed: bool,
    /// An absolutely positioned box whose display before blockification
    /// (CSS Display 3 §2.7) was inline-level: its hypothetical static box is
    /// inline content, placed in a line (CSS 2.2 §10.3.7). False for every
    /// other box.
    pub hypothetical_inline: bool,
    pub part: Option<BoxPart>,
    pub size: [LengthValue; 2],
    pub min_size: [LengthValue; 2],
    pub max_size: [LengthValue; 2],
    pub margin: [LengthValue; 4],
    /// Physical sides trimmed by a block container (CSS Box 4 §3.3.1).
    /// The computed margins remain available for CSSOM.
    pub trimmed_margins: [bool; 4],
    pub padding: [LengthValue; 4],
    pub border: LayoutSides,
    pub inset: [LengthValue; 4],
    pub float: FloatSide,
    pub clear: ClearSide,
    pub overflow: [Overflow; 2],
    /// Physical gutter thickness posted by the host. Overlay bars reserve zero.
    pub scrollbar_gutter: LayoutSides,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: LengthValue,
    pub flex_outset: Option<Box<FlexOutset>>,
    pub flex_item_keywords: FlexItemKeywords,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub align_self: AlignSelf,
    pub align_content: AlignContent,
    pub gap: [LengthValue; 2],
    pub block: Option<Box<BlockStyle>>,
    pub order: i32,
    pub aspect_ratio: Option<AspectRatio>,
    pub grid: GridStyle,
    pub grid_container: GridContainerStyle,
    pub grid_item: GridItemStyle,
    /// Physical native-chrome clearance inside the padding box for out-of-flow
    /// positioned children (LLP 1123 D3). Zero unless set by a host cover.
    pub absolute_clearance: LayoutSides,
    /// Bitmask (top=1, right=2, bottom=4, left=8) of positioned insets that
    /// already reference the cleared safe area and should credit clearance once.
    /// In a row or cell of a table, also what the parts around it contain
    /// ([`BoxStyle::ROW_CONTAINS`]).
    pub positioned_flags: u8,
    /// Reads discovered when resolving keywords, transferred sizes and viewport units.
    pub resolved_deps: SubtreeDeps,
}
impl PartialEq for BoxStyle {
    fn eq(&self, other: &Self) -> bool {
        self.eq_ignoring(other, false, false)
    }
}
impl Default for BoxStyle {
    #[inline]
    fn default() -> Self {
        Self {
            display: Display::default(),
            writing: Writing::default(),
            text_orientation: TextOrientation::default(),
            box_sizing: BoxSizing::default(),
            leaf_sizing: Default::default(),
            position: Position::default(),
            contains_fixed: false,
            hypothetical_inline: false,
            part: None,
            size: [LengthValue::Auto; 2],
            min_size: [LengthValue::Auto; 2],
            max_size: [LengthValue::Auto; 2],
            margin: [LengthValue::Px(0.); 4],
            trimmed_margins: [false; 4],
            padding: [LengthValue::Px(0.); 4],
            border: LayoutSides::default(),
            inset: [LengthValue::Auto; 4],
            float: FloatSide::None,
            clear: ClearSide::None,
            overflow: [Overflow::Visible; 2],
            scrollbar_gutter: LayoutSides::default(),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Nowrap,
            flex_grow: 0.,
            flex_shrink: 1.,
            flex_basis: LengthValue::Auto,
            flex_outset: None,
            flex_item_keywords: FlexItemKeywords::default(),
            justify_content: JustifyContent::Normal,
            align_items: AlignItems::Normal,
            align_self: AlignSelf::Auto,
            align_content: AlignContent::Normal,
            gap: [LengthValue::Px(0.); 2],
            block: None,
            order: 0,
            aspect_ratio: None,
            grid: GridStyle::default(),
            grid_container: GridContainerStyle::default(),
            grid_item: GridItemStyle::default(),
            absolute_clearance: LayoutSides::default(),
            positioned_flags: 0,
            resolved_deps: SubtreeDeps::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnFill {
    Auto,
    #[default]
    Balance,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnStyle {
    pub count: Option<core::num::NonZeroU16>,
    pub width: Option<LayoutUnit>,
    pub gap: LengthValue,
    pub fill: ColumnFill,
    pub spans_all: bool,
    pub avoid_inside: bool,
    /// In-flow column boundaries in block-start, block-end order.
    pub breaks: [ColumnBreak; 2],
    /// `box-decoration-break: clone`: each piece of the box draws its own
    /// decorations. The cutter implements `slice` only and refuses a
    /// cloned box it cuts.
    pub clone_decorations: bool,
}

impl ColumnStyle {
    pub const INITIAL: Self = Self {
        count: None,
        width: None,
        gap: LengthValue::Auto,
        fill: ColumnFill::Balance,
        spans_all: false,
        avoid_inside: false,
        breaks: [ColumnBreak::Auto; 2],
        clone_decorations: false,
    };
}

impl Default for ColumnStyle {
    fn default() -> Self {
        Self::INITIAL
    }
}

impl BoxStyle {
    /// Map a vertical text leaf's physical sizes and overflow to inline, block order.
    /// Margins, borders and padding stay on their physical sides.
    pub fn set_vertical_text(&mut self) {
        self.writing.mode = WritingMode::VerticalRl;
        self.size.swap(0, 1);
        self.min_size.swap(0, 1);
        self.max_size.swap(0, 1);
        self.overflow.swap(0, 1);
    }

    fn block_style_mut(&mut self) -> &mut BlockStyle {
        self.block.get_or_insert_with(Default::default)
    }
    pub fn size_containment(&self) -> Option<&SizeContainment> {
        match self.block.as_deref()?.containment.as_ref()? {
            Containment::Size(size) => Some(size),
            Containment::Width(_) => None,
        }
    }
    /// Enable size containment, initially with both overrides absent.
    pub fn size_containment_mut(&mut self) -> &mut SizeContainment {
        let containment = &mut self.block_style_mut().containment;
        if !matches!(containment, Some(Containment::Size(_))) {
            *containment = Some(Containment::Size(SizeContainment::default()));
        }
        match containment {
            Some(Containment::Size(size)) => size,
            _ => unreachable!(),
        }
    }
    /// The inner width that the box asks for in place of its content's.
    pub fn contained_width(&self) -> Option<LayoutUnit> {
        match self.block.as_deref()?.containment? {
            Containment::Width(width) => Some(width),
            Containment::Size(_) => None,
        }
    }
    pub fn contain_width(&mut self, width: LayoutUnit) {
        self.block_style_mut().containment = Some(Containment::Width(width));
    }
    /// The box's column and break properties, initial where it declares none.
    pub fn column_style(&self) -> &ColumnStyle {
        self.block
            .as_deref()
            .map_or(&ColumnStyle::INITIAL, |b| &b.columns)
    }
    /// The box's column and break properties to write.
    pub fn column_style_mut(&mut self) -> &mut ColumnStyle {
        &mut self.block_style_mut().columns
    }
    pub fn establishes_columns(&self) -> bool {
        self.block
            .as_deref()
            .is_some_and(|b| b.columns.count.is_some() || b.columns.width.is_some())
            && matches!(
                self.display,
                Display::Block | Display::FlowRoot | Display::InlineBlock
            )
            && !self.leaf_sizing.is_replaced()
    }
}
impl BoxStyle {
    /// Whether this is a table cell with a definite height. Those of its row and row group are
    /// not its own.
    pub fn has_cell_height(&self, calc: &CalcTable) -> bool {
        self.part == Some(BoxPart::TableCell)
            && !self.min_size[1].is_auto()
            && !self.min_size[1].reads_basis(calc)
    }
    pub fn ratio_box_sizing(&self) -> BoxSizing {
        if self.aspect_ratio.is_some_and(|ratio| ratio.content_box) {
            BoxSizing::ContentBox
        } else {
            self.box_sizing
        }
    }

    pub fn dependencies(&self, calc: &CalcTable) -> SubtreeDeps {
        self.scan_dependencies(calc, self.zero_side_flags()).0
    }

    /// `zero`: the `zero_side_flags`.
    fn scan_dependencies(&self, calc: &CalcTable, zero: u32) -> (SubtreeDeps, bool) {
        #[cfg(test)]
        calc.box_scans.set(calc.box_scans.get() + 1);
        let mut deps = self.resolved_deps;
        // Even a calculation that reads no basis can change in another table.
        let mut calculated = false;
        let mut read = |axis, length| {
            calculated |= matches!(length, LengthValue::Calc(_));
            read_maybe_dep(&mut deps, calc, axis, length);
        };
        self.visit_lengths(zero, &mut read);
        if self.establishes_columns() {
            read(0, self.column_style().gap);
        }
        // The height around a vertical box is the room for its lines, and what the percentages of
        // its inline size are of. Without one it is the page's.
        if self.writing.mode.is_vertical() {
            deps.viewport += 1;
            deps.percentage[1] += 1 + deps.percentage[0];
            deps.calc[1] += deps.calc[0];
        }
        deps.available_block += u32::from(deps.reads_basis(1, false));
        let beside_floats = self.float != FloatSide::None || self.clear != ClearSide::None;
        deps.clearance += u32::from(beside_floats);
        (deps, calculated)
    }

    /// Whether no other length than the height itself refers to the height that percentages
    /// resolve against.
    pub fn only_height_reads_block_basis(&self, calc: &CalcTable) -> bool {
        let resolved = &self.resolved_deps;
        let mut reads = resolved.percentage[1] + resolved.calc[1];
        let zero = self.zero_side_flags();
        self.visit_lengths(zero, |axis, l| {
            reads += u32::from(axis == 1 && l.reads_basis(calc))
        });
        reads == u32::from(self.size[1].is_percentage())
    }

    /// Each length a parent's size can resolve, with the axis of that size.
    #[inline(always)]
    fn visit_lengths(&self, zero: u32, mut read: impl FnMut(usize, LengthValue)) {
        for axis in 0..2 {
            for pair in [self.size, self.min_size, self.max_size, self.gap] {
                read(axis, pair[axis]);
            }
        }
        // Insets are physical top, right, bottom, left. Percentage keys are logical.
        for (i, inset) in self.inset.into_iter().enumerate() {
            let physical_y = i % 2 == 0;
            let block = if self.writing.mode == WritingMode::HorizontalTb {
                physical_y
            } else {
                !physical_y
            };
            read(usize::from(block), inset);
        }
        // Most boxes have none of these, and `0px` depends on nothing.
        for (sides, none) in [
            (&self.margin, SubtreeHints::NODE_NO_MARGIN),
            (&self.padding, SubtreeHints::NODE_NO_EDGES),
        ] {
            if zero & none == 0 {
                sides.iter().for_each(|&side| read(0, side));
            }
        }
        read(
            usize::from(self.flex_direction.is_column()),
            self.flex_basis,
        );
        if let GridFlowTolerance::Length(l) = self.grid_container.flow_tolerance {
            let row_lanes = self.grid.columns.is_empty()
                && self.grid_container.auto_repeat[0].is_none()
                && (!self.grid.rows.is_empty() || self.grid_container.auto_repeat[1].is_some());
            read(usize::from(!row_lanes), l);
        }
        for (axis, tracks) in [&self.grid.columns, &self.grid.rows]
            .into_iter()
            .enumerate()
        {
            if tracks.is_empty()
                && self.grid_container.auto_tracks[axis].is_empty()
                && self.grid_container.auto_repeat[axis].is_none()
            {
                continue;
            }
            for track in tracks
                .iter()
                .chain(&self.grid_container.auto_tracks[axis])
                .chain(
                    self.grid_container.auto_repeat[axis]
                        .iter()
                        .flat_map(|r| &r.tracks),
                )
            {
                visit_track(track, |l| read(axis, l));
            }
        }
    }

    pub(crate) fn visit_calculations(&self, read: &mut dyn FnMut(CalcId)) {
        let mut visit = |length| {
            if let LengthValue::Calc(id) = length {
                read(id);
            }
        };
        self.visit_lengths(self.zero_side_flags(), |_, l| visit(l));
        visit(self.column_style().gap);
    }
}
#[inline]
fn read_maybe_dep(deps: &mut SubtreeDeps, calc: &CalcTable, axis: usize, l: LengthValue) {
    if !l.is_auto() && !l.is_nonneg_finite_px() {
        read_length_deps(deps, calc, axis, l);
    }
}
fn visit_track(mut track: &GridTrackSize, mut read: impl FnMut(LengthValue)) {
    let (mut pending, mut overflow) = (None, Vec::new());
    loop {
        match track {
            GridTrackSize::Length(l) | GridTrackSize::FitContent(l) => {
                read(*l);
            }
            GridTrackSize::MinLength(v) => {
                v.iter().for_each(|&l| read(l));
            }
            GridTrackSize::MinMax(pair) => {
                if let Some(prev) = pending.replace(&pair.1) {
                    overflow.push(prev);
                }
                track = &pair.0;
                continue;
            }
            _ => {}
        }
        let Some(next) = pending.take().or_else(|| overflow.pop()) else {
            return;
        };
        track = next;
    }
}
// A style checks the same length forms in every field and grid track.
#[inline(never)]
fn read_length_deps(deps: &mut SubtreeDeps, calc: &CalcTable, axis: usize, length: LengthValue) {
    deps.nan_lengths += u32::from(length.has_nan(calc));
    match length {
        value if value.is_percentage() || value.is_stretch() => deps.percentage[axis] += 1,
        LengthValue::Calc(id) if calc.get(id).reads_basis() => deps.calc[axis] += 1,
        _ => (),
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct FontStyle {
    pub font: FontId,
    pub size: f32,
    pub weight: u16,
    pub features: FeatureSetId,
}
impl Default for FontStyle {
    fn default() -> Self {
        Self {
            font: FontId(0),
            size: 16.,
            weight: 400,
            features: FeatureSetId(0),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub font: FontStyle,
    pub lang: Lang,
    pub white_space: WhiteSpace,
    pub line_break: LineBreak,
    pub word_break: WordBreak,
    pub overflow_wrap: OverflowWrap,
    pub text_wrap: TextWrap,
    pub text_align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub unicode_bidi: UnicodeBidi,
    pub letter_spacing: LayoutUnit,
    pub word_spacing: LayoutUnit,
    pub line_height: Option<LayoutUnit>,
    pub properties: Option<crate::SharedTextProperties>,
    /// The fewest lines a paragraph's fragment keeps before and after a
    /// break (CSS Fragmentation 3 §3.3); inherited, initially two.
    pub orphans: LineCount,
    pub widows: LineCount,
}
impl TextStyle {
    pub(crate) fn visit_calculations(&self, read: &mut dyn FnMut(CalcId)) {
        if let VerticalAlign::Length(LengthValue::Calc(id)) = self.vertical_align {
            read(id);
        }
        if let Some(options) = &self.properties {
            if let LengthValue::Calc(id) = options.indent.amount {
                read(id);
            }
        }
    }

    fn dependencies(&self, calc: &CalcTable) -> SubtreeDeps {
        let mut deps = SubtreeDeps {
            nan_lengths: u32::from(
                matches!(self.vertical_align, VerticalAlign::Length(l) if l.has_nan(calc)),
            ),
            ..Default::default()
        };
        if let Some(options) = &self.properties {
            match options.indent.amount {
                LengthValue::Calc(id) => {
                    if let Some(expr) = calc.expressions.get(id.0 as usize) {
                        deps.nan_lengths += u32::from(expr.has_nan());
                        deps.calc[0] = u32::from(expr.reads_basis());
                    } else {
                        deps.nan_lengths += 1;
                    }
                }
                value => {
                    deps.nan_lengths += u32::from(value.has_nan(calc));
                    deps.percentage[0] = u32::from(value.is_percentage());
                }
            }
        }
        deps
    }
}
/// A count of line boxes, at least one; the initial value is two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineCount(pub core::num::NonZeroU8);
impl Default for LineCount {
    fn default() -> Self {
        Self(core::num::NonZeroU8::new(2).unwrap())
    }
}
/// Per-node metadata fetched in a single tree lookup on hot layout paths.
#[derive(Clone, Copy)]
pub struct NodeInfo<'a> {
    pub style: &'a BoxStyle,
    pub children: &'a [NodeKey],
    pub deps: &'a SubtreeDeps,
    pub hints: SubtreeHints,
    pub epoch: Epoch,
    pub style_epoch: Epoch,
    pub has_text: bool,
    pub has_leaf: bool,
}

/// The tree may keep a yes in `SubtreeHints::node_flags`. Without one, the style is read.
impl NodeInfo<'_> {
    /// `BoxStyle::is_simple_flex`.
    #[inline(always)]
    pub fn is_simple_flex(&self) -> bool {
        let kept = self.hints.node_flags & SubtreeHints::NODE_SIMPLE_FLEX != 0;
        debug_assert!(!kept || self.style.is_simple_flex(), "a stale style flag");
        kept || self.style.is_simple_flex()
    }

    /// Whether the box is a block as large as the one around it that only holds one child.
    #[inline(always)]
    pub fn is_wrapper(&self) -> bool {
        self.hints.node_flags & SubtreeHints::NODE_WRAPPER != 0
            && self.children.len() == 1
            && !self.has_text
            && self.deps.viewport == 0
            && self.deps.nan_lengths == 0
    }

    /// Whether the box is a text whose style gives it no size, limit, ratio or alignment.
    #[inline(always)]
    pub fn is_plain_text(&self) -> bool {
        let flag = SubtreeHints::NODE_PLAIN_TEXT;
        let kept = self.hints.node_flags & flag != 0;
        debug_assert!(
            !kept || self.style.cold_flags() & flag != 0,
            "a stale style flag"
        );
        kept && self.has_leaf && self.children.is_empty() && !self.has_text
    }

    #[inline(always)]
    fn keeps_plain_item(&self) -> bool {
        let kept = self.hints.node_flags & SubtreeHints::NODE_PLAIN_ITEM != 0;
        debug_assert!(!kept || self.style.is_plain_item(), "a stale style flag");
        kept
    }

    /// `BoxStyle::is_plain_item`.
    #[inline(always)]
    pub fn is_plain_item(&self) -> bool {
        self.keeps_plain_item() || self.style.is_plain_item()
    }

    /// Whether each side of the padding is `0px`, and no side has a border. Only a yes is sure.
    #[inline(always)]
    pub fn has_no_edges(&self) -> bool {
        let kept = self.hints.node_flags & SubtreeHints::NODE_NO_EDGES != 0;
        debug_assert!(!kept || self.style.has_no_edges(), "a stale style flag");
        kept
    }

    /// Whether each side of the margin is `0px`.
    #[inline(always)]
    pub fn has_no_margin(&self) -> bool {
        let kept = self.hints.node_flags & SubtreeHints::NODE_NO_MARGIN != 0;
        debug_assert!(
            !kept || all_zero_edges(&self.style.margin),
            "a stale style flag"
        );
        kept || all_zero_edges(&self.style.margin)
    }

    /// `BoxStyle::needs_general_sizing`, which no plain item does.
    #[inline(always)]
    pub fn needs_general_sizing(&self) -> bool {
        !self.keeps_plain_item() && self.style.needs_general_sizing()
    }
}

pub trait LayoutTree {
    /// Release one owned tree slot after the last question. Borrowed stores have none.
    fn retire_slot(&mut self) -> bool;
    fn has_unread_keywords(&self, root: NodeKey) -> bool;
    fn contains(&self, node: NodeKey) -> bool;
    /// The scheduler checks this before answering a question, including a cache hit.
    /// A store with a maintained subtree summary can answer in constant time.
    fn check_subtree(&self, root: NodeKey) -> Result<(), LayoutRefusal>
    where
        Self: Sized;
    fn has_leaf_storage(&self) -> bool
    where
        Self: Sized;
    /// Missing, awaiting a host post, or ready with a measurement.
    fn leaf_source(&self, node: NodeKey) -> Option<Option<&alloc::rc::Rc<dyn crate::MeasureLeaf>>>;
    fn mutations(&mut self) -> Option<&mut dyn crate::TreeMutations>
    where
        Self: Sized;
    fn children(&self, node: NodeKey) -> &[NodeKey];
    fn parent(&self, node: NodeKey) -> Option<NodeKey>;
    /// The height of the page `node` is in: what its root was offered. None where the page is
    /// as high as its content.
    fn page_height(&self, _node: NodeKey) -> Option<LayoutUnit> {
        None
    }
    fn style(&self, node: NodeKey) -> &BoxStyle;
    fn has_measured_leaf(&self, node: NodeKey) -> bool;
    fn text_style(&self, node: NodeKey) -> &TextStyle;
    fn text(&self, node: NodeKey) -> &str;
    /// The same slice as `text`, with its source identity and revision. A store
    /// supplies a distinct identity and returns no revision only for immutable text.
    fn text_source(&self, node: NodeKey) -> (&str, Option<TextVersion>, &TextSourceId);
    fn paragraph_limit(&self, node: NodeKey) -> Option<core::num::NonZeroU32>;
    fn epoch(&self, node: NodeKey) -> Epoch;
    /// Epoch of `node`'s own style (advances only when `node`'s own `BoxStyle`
    /// changes, not when a child triggers a parent layout re-run).
    #[inline]
    fn style_epoch(&self, node: NodeKey) -> Epoch {
        self.epoch(node)
    }
    /// The epoch of the boxes that this turn has changed, if the store changes.
    fn turn_epoch(&self) -> Option<Epoch> {
        None
    }
    /// Generation bumped on any style, structure, text, or leaf-contract change, but for one
    /// of a size from some pixels to others: an answer cached for it must not read how many.
    /// Returns `None` when the tree does not track a subtree-validity generation.
    fn natural_gen(&self) -> Option<u64> {
        None
    }
    /// Whether some picture that [`SubtreeHints::intrinsic_depends_on_block`] may leave out can have
    /// a height that follows the one of a box around it.
    fn holds_row_pictures(&self) -> bool {
        true
    }
    /// Whether no box reads the baseline of the measured box, or how far its lines reach where they
    /// can reach past it. A tree that cannot tell says no.
    fn is_unread(&self, _node: NodeKey) -> bool {
        false
    }
    fn deps(&self, node: NodeKey) -> &SubtreeDeps;
    #[inline]
    fn hints(&self, _node: NodeKey) -> SubtreeHints {
        SubtreeHints::UNPROVEN
    }
    fn calc_table(&self) -> &CalcTable;
    /// Combined hot-path node lookup; defaults to individual trait methods.
    #[inline]
    fn node_info(&self, node: NodeKey) -> NodeInfo<'_> {
        NodeInfo {
            style: self.style(node),
            children: self.children(node),
            deps: self.deps(node),
            hints: self.hints(node),
            epoch: self.epoch(node),
            style_epoch: self.style_epoch(node),
            has_text: !self.text(node).is_empty(),
            has_leaf: self.has_measured_leaf(node),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TextVersion(pub u64);

#[derive(Clone, Default)]
pub struct TextSourceId(alloc::rc::Rc<core::cell::Cell<u64>>);

impl TextSourceId {
    fn next_version(&self) -> TextVersion {
        let revision = self
            .0
            .get()
            .checked_add(1)
            .expect("text revision exhausted");
        self.0.set(revision);
        TextVersion(revision)
    }
}

impl PartialEq for TextSourceId {
    fn eq(&self, other: &Self) -> bool {
        alloc::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

mod children;
pub use children::BoxChildren;

/// Whether a node's own text generates a box: text that is not only white
/// space the node's `white-space` collapses away (CSS Text 3 §4.1.1).
pub fn rendered_text(tree: &dyn LayoutTree, node: NodeKey) -> bool {
    renders_text(tree.text(node), tree.text_style(node).white_space)
}
fn renders_text(text: &str, white_space: WhiteSpace) -> bool {
    let mut scan = TextScan::default();
    loop {
        if let Some(renders) = scan.part(text, white_space) {
            return renders;
        }
    }
}

/// One charged part of deciding whether an anonymous text box participates.
/// The caller keeps this cursor with the frame and leaves the child in place
/// until it answers. A completed scan resets the cursor for the next child.
#[derive(Default)]
pub struct TextScan {
    offset: usize,
    checkpoint: Option<(
        TextSourceId,
        (NodeKey, usize, usize, Option<TextVersion>, WhiteSpace),
    )>,
}

impl TextScan {
    #[inline(never)]
    pub fn step(&mut self, tree: &dyn LayoutTree, node: NodeKey) -> Option<bool> {
        let (text, version, identity) = tree.text_source(node);
        if text.is_empty() {
            *self = Self::default();
            return Some(false);
        }
        let white_space = tree.text_style(node).white_space;
        let source = (node, text.as_ptr().addr(), text.len(), version, white_space);
        if !self
            .checkpoint
            .as_ref()
            .is_some_and(|(id, key)| id == identity && *key == source)
            || self.offset > text.len()
        {
            self.offset = 0;
        }
        let result = self.part(text, white_space);
        self.checkpoint = result.is_none().then(|| (identity.clone(), source));
        result
    }

    fn part(&mut self, text: &str, white_space: WhiteSpace) -> Option<bool> {
        let newline = match white_space {
            WhiteSpace::Normal | WhiteSpace::Nowrap => true,
            WhiteSpace::PreLine => false,
            _ => {
                self.offset = 0;
                return Some(!text.is_empty());
            }
        };
        let end = (self.offset + TEXT_PART_BYTES).min(text.len());
        let bytes = &text.as_bytes()[self.offset..end];
        let blank = blank_text(bytes, newline);
        if blank && end < text.len() {
            self.offset = end;
            return None;
        }
        self.offset = 0;
        Some(!blank)
    }
}

const TEXT_PART_BYTES: usize = 128 * 128;

fn collapsible_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\x0c')
}

#[inline(never)]
fn blank_text(text: &[u8], newline: bool) -> bool {
    // CSS collapses these ASCII characters only. Non-ASCII UTF-8 bytes render.
    text.iter()
        .all(|&byte| collapsible_space(byte) || newline && byte == b'\n')
}

struct TreeNode {
    parent: Option<NodeKey>,
    // Only the live suffix can be visited. Keys before it may have been recycled.
    child_keys: Vec<NodeKey>,
    first_child: u32,
    ordinal: order::Ordinal,
    /// Shared by every node handed the same style: the rows of a list hold one.
    style: alloc::rc::Rc<BoxStyle>,
    /// Shared with every node that never set one: the tree's default.
    text_style: alloc::rc::Rc<TextStyle>,
    text: Option<alloc::rc::Rc<StoredText>>,
    paragraph_limit: Option<core::num::NonZeroU32>,
    epoch: Epoch,
    style_epoch: Epoch,
    deps: SubtreeDeps,
    hints: SubtreeHints,
    has_leaf: bool,
    /// Whether an edit once stopped at a box in it whose baseline moved and that nobody read. The
    /// layout of this box can then have baselines of before the edit.
    has_old_baselines: core::cell::Cell<bool>,
    unsupported_boxes: u32,
    refusal: Option<Box<LayoutRefusal>>,
    refusing_children: RefusingChildren,
    keyword_children: KeywordUses,
    /// The style of the node's anonymous text box, made when first read: a tree whose
    /// texts are all measured leaves never reads one.
    anonymous: core::cell::OnceCell<Box<BoxStyle>>,
    /// [`crate::leaf::Unread`] in the low four bits, and `SimpleTree::readers_gen` then.
    unread: core::cell::Cell<u64>,
}
impl TreeNode {
    fn children(&self) -> &[NodeKey] {
        &self.child_keys[self.first_child as usize..]
    }

    fn text(&self) -> &str {
        self.text.as_deref().map_or("", |text| text.bytes.as_str())
    }
}

/// A style with its two overflow axes computed together, and no `position` on a `display: contents`
/// box: there is no box to place (CSS Display 3 §2.5). One already so stays shared.
fn computed(style: impl Into<alloc::rc::Rc<BoxStyle>>) -> alloc::rc::Rc<BoxStyle> {
    let mut style: alloc::rc::Rc<BoxStyle> = style.into();
    let overflow = Overflow::computed_pair(style.overflow);
    if overflow != style.overflow {
        alloc::rc::Rc::make_mut(&mut style).overflow = overflow;
    }
    if style.display == Display::Contents && style.position != Position::Static {
        alloc::rc::Rc::make_mut(&mut style).position = Position::Static;
    }
    style
}
mod admission;
use admission::{KeywordUses, RefusingChildren};
pub(crate) use admission::{RefusalWalk, StoredText};
fn anonymous_style(style: &BoxStyle) -> Box<BoxStyle> {
    Box::new(BoxStyle {
        display: Display::Block,
        writing: style.writing,
        text_orientation: style.text_orientation,
        ..BoxStyle::default()
    })
}
#[derive(Default)]
pub struct SimpleTree {
    #[cfg(test)]
    pub(crate) vertical_visits: usize,
    #[cfg(test)]
    refusal_flag_writes: usize,
    #[cfg(test)]
    pub(crate) dependency_visits: usize,
    #[cfg(test)]
    pub(crate) keyword_visits: usize,
    #[cfg(test)]
    pub(crate) ordinal_writes: usize,
    /// The dependencies of every anonymous text box: none.
    anonymous_deps: SubtreeDeps,
    pub(crate) leaves: Option<Box<dyn crate::leaf::LeafTable>>,
    /// A node is held apart from the table, whose spare room is then a pointer wide.
    slots: Vec<(u32, Option<Box<TreeNode>>)>,
    free: Vec<u32>,
    /// A regrown slot starts beyond every key removed from the trimmed tail.
    min_generation: u32,
    trim_cursor: u32,
    pub(crate) removed: Option<Vec<NodeKey>>,
    turn: Epoch,
    /// The height of each root's page.
    pages: crate::no_std_collections::HashMap<NodeKey, Option<LayoutUnit>>,
    natural_gen: u64,
    /// Changes with what a box can read of the boxes in it, or of which boxes.
    readers_gen: u64,
    /// The boxes with old baselines that an edit makes readable. The turn lays them out anew.
    pub(crate) read_anew: Vec<NodeKey>,
    /// Never taken back.
    holds_row_pictures: bool,
    /// Whether any box has `has_old_baselines`, or one removed had.
    any_old_baselines: core::cell::Cell<bool>,
    text_identity: core::cell::OnceCell<TextSourceId>,
    pub calc: CalcTable,
    /// Box-local summaries only. A weak key cannot alias a later style at the same address.
    shared_deps: Vec<undo::SharedStyleMeta>,
    /// The text style of a node that sets none.
    plain_text: alloc::rc::Rc<TextStyle>,
}
impl SimpleTree {
    pub fn insert(&mut self, parent: Option<NodeKey>, style: BoxStyle) -> NodeKey {
        self.insert_box(parent, alloc::rc::Rc::new(style), None::<&mut fn(NodeKey)>)
    }
    pub fn set_style(&mut self, k: NodeKey, style: BoxStyle) {
        self.set_shared_style_inner(k, alloc::rc::Rc::new(style), None, None::<&mut fn(NodeKey)>);
    }
    /// Limit this node's paragraph to its first lines. Descendants do not inherit it.
    pub fn set_paragraph_limit(&mut self, key: NodeKey, limit: Option<core::num::NonZeroU32>) {
        self.set_paragraph_limit_inner(key, limit, false);
    }
    pub fn set_text(&mut self, k: NodeKey, text: String) {
        self.set_text_inner(k, text, None::<&mut fn(NodeKey)>);
    }
    pub fn set_text_style(&mut self, k: NodeKey, mut style: TextStyle) {
        style.font.font = style.font.font.at_size(style.font.size);
        self.set_text_style_inner(k, style, None::<&mut fn(NodeKey)>);
    }
    /// Index in the destination after removing the child from its old parent.
    pub fn reparent(&mut self, k: NodeKey, p: NodeKey, index: usize) {
        self.reparent_inner(k, p, index, None::<&mut fn(NodeKey)>);
    }
    pub fn remove(&mut self, k: NodeKey) {
        self.detach_parent(k, None);
        let mut pending = vec![k];
        while let Some(key) = pending.pop() {
            pending.extend_from_slice(self.retire_node_slot(key).children());
        }
        self.bump_natural_gen();
    }
}
fn check_lengths(deps: &SubtreeDeps) -> Result<(), LayoutRefusal> {
    if deps.nan_lengths != 0 {
        return Err(LayoutRefusal::InvalidLength(UnitDiagnostic::NanInput));
    }
    Ok(())
}

impl BoxStyle {
    #[inline]
    pub(crate) fn same_flex_factors(&self, other: &Self) -> bool {
        self.flex_grow.to_bits() == other.flex_grow.to_bits()
            && self.flex_shrink.to_bits() == other.flex_shrink.to_bits()
    }

    /// The box's alignment as an item of the flex container `parent`.
    pub fn alignment_in(&self, parent: &BoxStyle) -> AlignItems {
        match self.align_self {
            AlignSelf::Auto => parent.align_items,
            AlignSelf::Normal => AlignItems::Normal,
            AlignSelf::Stretch => AlignItems::Stretch,
            AlignSelf::Start => AlignItems::Start,
            AlignSelf::End => AlignItems::End,
            AlignSelf::FlexStart => AlignItems::FlexStart,
            AlignSelf::FlexEnd => AlignItems::FlexEnd,
            AlignSelf::Center => AlignItems::Center,
            AlignSelf::Baseline => AlignItems::Baseline,
            AlignSelf::LastBaseline => AlignItems::LastBaseline,
            AlignSelf::SafeCenter => AlignItems::SafeCenter,
            AlignSelf::SafeEnd => AlignItems::SafeEnd,
            AlignSelf::SafeFlexStart => AlignItems::SafeFlexStart,
            AlignSelf::SafeFlexEnd => AlignItems::SafeFlexEnd,
        }
    }

    /// Resolve cross-axis alignment in the flex container `parent`, including whether the
    /// line stretches the box. An automatic cross margin takes precedence over stretching.
    /// It is here rather than in the flex solver because the core layout driver asks it in
    /// products that link no solver.
    pub fn cross_alignment(&self, parent: &BoxStyle, cross: usize) -> (AlignItems, bool) {
        let alignment = self.alignment_in(parent);
        let stretches = matches!(alignment, AlignItems::Stretch | AlignItems::Normal)
            && self.size[cross].is_auto()
            && self.flex_item_keywords.preferred(cross).is_none()
            && self
                .writing
                .axis_sides(cross)
                .iter()
                .all(|&i| !self.margin[i].is_auto());
        // Explicit stretch fills the flex line regardless of self-alignment.
        (alignment, stretches || self.size[cross].is_stretch())
    }

    /// Whether the box `parent` can give this one, an item in its flow, a height that a question for
    /// this one's width does not name. A column does so unless it lays the item out at one width.
    pub fn may_get_height_from(&self, parent: &BoxStyle) -> bool {
        match parent.display {
            Display::Flex | Display::InlineFlex if parent.flex_direction.is_column() => {
                !self.flex_basis.is_auto()
                    || self.flex_grow != 0.
                    || !self.keeps_width_in_column(parent)
            }
            Display::Flex | Display::InlineFlex => self.cross_alignment(parent, 1).1,
            display => display.child_solver() == Solver::Grid,
        }
    }

    /// Whether the column `parent` lays the box out at one width, whatever height it gives it.
    pub fn keeps_width_in_column(&self, parent: &BoxStyle) -> bool {
        !self.uses_intrinsic_keyword(0)
            && !self.has_intrinsic_bounds(0)
            && (!self.size[0].is_auto()
                || parent.flex_wrap == FlexWrap::Nowrap && self.cross_alignment(parent, 0).1)
    }
}

#[cfg(test)]
mod tests;
