#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::pages::Pages;
use crate::types::*;
use core::hash::{Hash, Hasher};
use exact_layout_unit::*;
use hashbrown::{hash_table::Entry, HashTable};

/// Fast deterministic 64-bit mixer for interned layout values (zero crypto overhead).
#[derive(Default)]
struct FastHasher(u64);

impl FastHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.mix(u64::from_ne_bytes(chunk.try_into().unwrap()));
        }
        for &b in chunks.remainder() {
            self.mix(u64::from(b));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.mix(u64::from(i));
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.mix(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.mix(u64::from(i as u32));
    }
    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.mix(i as u64);
    }
}

#[inline]
pub(crate) fn fast_hash<T: Hash>(value: &T) -> u64 {
    let mut hasher = FastHasher::default();
    value.hash(&mut hasher);
    hasher.finish()
}

/// How the parent fits an automatic inline size. A grid can still need
/// this choice after receiving a fixed width to refit orthogonal items.
/// Explicit stretch takes precedence over a ratio.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum AutoInline {
    #[default]
    Normal,
    FitContent,
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, Eq)]
pub struct ConstraintSpace {
    pub available: [Available; 2],
    pub fixed: [Option<(LayoutUnit, Definite)>; 2],
    pub percent_basis: [Option<LayoutUnit>; 2],
    /// Border-box room for `stretch` when the parent has already removed
    /// margins. Percentages still resolve against the containing block.
    /// Before a float band is chosen, a content probe uses zero for a
    /// neutral stretch minimum or the largest unit for a neutral maximum.
    pub stretch_fit: [Option<LayoutUnit>; 2],
    /// When the child's axes are swapped, percentage edges use the second
    /// basis and its automatic inline size fits the content range.
    pub orthogonal_flow: bool,
    pub auto_inline: AutoInline,
    pub ignore_own_size: [bool; 2],
    pub ignore_own_bounds: [bool; 2],
    /// Assigned by the job before interning the root layout question.
    pub layout_root: bool,
    pub new_formatting_context: bool,
    /// Whether `fixed[1]` became known only after the first widths (`HeightKnown::Late`).
    pub late_block: bool,
    /// A block measurement can stop when later children cannot change
    /// the leading margin. Its fragment cannot answer a full size query.
    pub leading_margin_only: bool,
    /// Block coordinate before the adjoining margins, in the float's formatting context.
    pub margin_origin: LayoutUnit,
    /// Bits 0 and 1 mark left and right floats that move with the start
    /// margin. Bit 2 marks an edge fixed by clearing such a float.
    pub adjoining_floats: u8,
    pub margin_strut: MarginStrut,
    pub bfc_offset: Option<LayoutPoint>,
    /// The cleared block edge in the shared formatting context.
    pub clearance_floor: Option<LayoutUnit>,
    pub exclusions: Option<ExclusionSpaceId>,
    pub fragmentainer: Option<Fragmentainer>,
    pub incoming_break: Option<BreakTokenId>,
    pub writing: Writing,
    pub env: EnvRevision,
}

impl ConstraintSpace {
    /// Only a question for widths knows of late heights, and hands them on.
    pub fn intrinsic_input(
        &self,
        epoch: Epoch,
        height_known: crate::HeightKnown,
    ) -> crate::IntrinsicInput {
        crate::IntrinsicInput {
            writing: self.writing,
            epoch,
            env: self.env,
            percent_basis: self.percent_basis,
            stretch_fit: self.stretch_fit,
            orthogonal_flow: self.orthogonal_flow,
            definite_block: self.fixed[1].filter(|v| v.1 .0).map(|v| v.0),
            ignore_preferred_inline_size: self.ignore_own_size[0],
            ignore_preferred_block_size: self.ignore_own_size[1],
            ignore_inline_bounds: self.ignore_own_bounds[0],
            max_content_only: false,
            fits_nested_table: false,
            height_known,
        }
    }
}

impl crate::IntrinsicInput {
    pub fn constraint_space(&self) -> ConstraintSpace {
        ConstraintSpace {
            writing: self.writing,
            env: self.env,
            percent_basis: self.percent_basis,
            stretch_fit: self.stretch_fit,
            orthogonal_flow: self.orthogonal_flow,
            fixed: [None, self.definite_block.map(|v| (v, Definite(true)))],
            ignore_own_size: [
                self.ignore_preferred_inline_size,
                self.ignore_preferred_block_size,
            ],
            ignore_own_bounds: [self.ignore_inline_bounds, false],
            ..Default::default()
        }
    }

    /// Flex and grid apply the preferred inline size after measuring the lines or tracks.
    pub fn content_space(&self) -> ConstraintSpace {
        ConstraintSpace {
            ignore_own_size: [true, self.ignore_preferred_block_size],
            ..self.constraint_space()
        }
    }
}

impl ConstraintSpace {
    /// A flex item can have a definite block offer while its contribution
    /// still depends on the size of its line or grid tracks.
    pub fn block_measurement_target(&self) -> Option<LayoutUnit> {
        match self.available[1] {
            Available::Definite(v) if self.ignore_own_size[1] && self.fixed[1].is_none() => Some(v),
            _ => None,
        }
    }

    /// The height of the page of a root laid out in this space.
    pub(crate) fn page(&self) -> Option<LayoutUnit> {
        match self.available[1] {
            Available::Definite(height) => Some(height),
            _ => None,
        }
    }

    pub fn padding_basis(&self) -> Option<LayoutUnit> {
        self.percent_basis[usize::from(self.orthogonal_flow)]
    }

    #[inline(always)]
    fn has_rare(&self) -> bool {
        ((self.margin_strut.positive.raw()
            | self.margin_strut.negative.raw()
            | self.margin_origin.raw())
            != 0)
            | self.leading_margin_only
            | (self.adjoining_floats != 0)
            | (self.auto_inline != AutoInline::Normal)
            | self.orthogonal_flow
            | self.bfc_offset.is_some()
            | self.clearance_floor.is_some()
            | self.exclusions.is_some()
            | self.fragmentainer.is_some()
            | self.incoming_break.is_some()
            | self.stretch_fit[0].is_some()
            | self.stretch_fit[1].is_some()
    }

    #[cold]
    #[inline(never)]
    fn eq_rare(&self, other: &Self) -> bool {
        self.margin_strut == other.margin_strut
            && self.leading_margin_only == other.leading_margin_only
            && self.margin_origin == other.margin_origin
            && self.adjoining_floats == other.adjoining_floats
            && self.bfc_offset == other.bfc_offset
            && self.clearance_floor == other.clearance_floor
            && self.exclusions == other.exclusions
            && self.fragmentainer == other.fragmentainer
            && self.incoming_break == other.incoming_break
            && self.auto_inline == other.auto_inline
            && self.orthogonal_flow == other.orthogonal_flow
            && self.stretch_fit == other.stretch_fit
    }

    #[cold]
    #[inline(never)]
    fn hash_rare<H: Hasher>(&self, state: &mut H) {
        self.margin_strut.hash(state);
        self.leading_margin_only.hash(state);
        self.margin_origin.hash(state);
        self.adjoining_floats.hash(state);
        self.bfc_offset.hash(state);
        self.clearance_floor.hash(state);
        self.exclusions.hash(state);
        self.fragmentainer.hash(state);
        self.incoming_break.hash(state);
        self.auto_inline.hash(state);
        self.orthogonal_flow.hash(state);
        self.stretch_fit.hash(state);
    }

    #[inline]
    pub fn normalize(&self, deps: &SubtreeDeps) -> Self {
        self.normalize_for(deps, SubtreeHints::UNPROVEN)
    }

    /// Whether the box sets the width that percentages inside it refer to, and reads no
    /// percentage of its container's to do so.
    #[inline(always)]
    fn own_box_reads_no_inline_basis(&self, hints: SubtreeHints) -> bool {
        if self.fixed[0].is_some() {
            hints.node_no_inline_basis_at_given_width()
        } else {
            hints.node_px_inline() && !self.ignore_own_size[0]
        }
    }

    /// Whether the answer can follow `available[1]`.
    #[inline(always)]
    fn reads_block_offer(&self, deps: &SubtreeDeps, hints: SubtreeHints) -> bool {
        match self.available[1] {
            Available::MaxContent => false,
            Available::Definite(_) if hints.node_no_own_block_offer() => {
                self.block_measurement_target().is_some()
            }
            _ => deps.available_block != 0 || self.block_measurement_target().is_some(),
        }
    }

    /// Whether [`Self::narrow_to`] changes what stays of the space. A box with a held width reads no
    /// basis for its own width where that is given.
    #[inline(always)]
    fn reaches_past(&self, held: LayoutUnit) -> bool {
        let given = self.fixed[0].is_some() && self.writing.mode == WritingMode::HorizontalTb;
        matches!(self.available[0], Available::Definite(width) if width > held)
            || !given && self.percent_basis[0].is_some_and(|basis| basis > held)
    }

    /// Whether a box in flow answers the same at every height of its container: the question to it
    /// keeps neither the height offered nor the one that percentages refer to.
    pub fn keeps_no_outer_height(deps: &SubtreeDeps, hints: SubtreeHints) -> bool {
        (deps.available_block == 0 || hints.node_no_own_block_offer())
            && (!deps.reads_basis(1, false) || hints.node_no_own_block_basis())
    }

    /// Narrows the space to `held`, the greatest width of a box that has it in every wider space.
    #[cold]
    #[inline(never)]
    fn narrow_to(&mut self, held: LayoutUnit) {
        if let Available::Definite(width) = self.available[0] {
            debug_assert!(
                !self.ignore_own_bounds[0] || self.fixed[0].is_some(),
                "a box is not offered a width without its greatest width"
            );
            self.available[0] = Available::Definite(width.min(held));
        }
        self.percent_basis[0] = self.percent_basis[0].map(|basis| basis.min(held));
    }

    #[inline]
    pub fn normalize_in_place(&mut self, deps: &SubtreeDeps, mut hints: SubtreeHints) {
        if let Some(held) = hints.held_width() {
            self.narrow_to(held);
            hints.let_go();
        }
        if !deps.reads_basis(0, self.orthogonal_flow)
            || (self.own_box_reads_no_inline_basis(hints)
                && self.fragmentainer.is_none()
                && self.writing.mode == WritingMode::HorizontalTb)
        {
            self.percent_basis[0] = None;
        }
        if !deps.reads_basis(1, self.orthogonal_flow)
            || (hints.node_no_own_block_basis()
                && self.fragmentainer.is_none()
                && !self.orthogonal_flow
                && self.writing.mode == WritingMode::HorizontalTb)
        {
            self.percent_basis[1] = None;
        }
        if hints.node_px_inline()
            && matches!(self.available[0], Available::Definite(_))
            && self.fixed[0].is_none()
            && !self.ignore_own_size[0]
            && self.writing.mode == WritingMode::HorizontalTb
            && self.fragmentainer.is_none()
            && self.exclusions.is_none()
        {
            self.available[0] = Available::MaxContent;
        }
        if !self.reads_block_offer(deps, hints) {
            self.available[1] = Available::MaxContent;
        }
        if self.exclusions.is_none() && self.clearance_floor.is_none() && deps.clearance == 0 {
            self.bfc_offset = None;
        }
    }

    /// Whether `self`, a space some box was laid out in, is `asked` normalized for that box.
    #[inline(always)]
    pub fn answers(&self, asked: &Self, info: &crate::style::NodeInfo<'_>) -> bool {
        self.same_width(asked, info) && self.is_normal_form_of(asked, info)
    }

    /// Normalizing keeps every fixed size and can only change `available[0]` to max-content or to
    /// a held width, so in a resize the width alone mostly tells that a space is not `asked`
    /// normalized.
    #[inline(always)]
    fn same_width(&self, asked: &Self, info: &crate::style::NodeInfo<'_>) -> bool {
        let same = self.fixed[0] == asked.fixed[0]
            && (self.available[0] == asked.available[0]
                || self.available[0] == Available::MaxContent
                || info.hints.held_width().is_some());
        debug_assert!(same || !self.is_normal_form_of(asked, info));
        same
    }

    #[inline(never)]
    fn is_normal_form_of(&self, asked: &Self, info: &crate::style::NodeInfo<'_>) -> bool {
        *self == asked.normalize_for(info.deps, info.hints)
    }

    #[inline]
    pub fn normalize_for(&self, deps: &SubtreeDeps, hints: SubtreeHints) -> Self {
        let mut key = *self;
        key.normalize_in_place(deps, hints);
        key
    }
}

impl PartialEq for ConstraintSpace {
    #[inline(always)]
    fn eq(&self, other: &Self) -> bool {
        if self.available[0] != other.available[0]
            || self.fixed[0] != other.fixed[0]
            || self.fixed[1] != other.fixed[1]
            || self.available[1] != other.available[1]
            || self.percent_basis[0] != other.percent_basis[0]
            || self.percent_basis[1] != other.percent_basis[1]
            || self.env != other.env
            || self.new_formatting_context != other.new_formatting_context
            || self.ignore_own_size != other.ignore_own_size
            || self.ignore_own_bounds != other.ignore_own_bounds
            || self.layout_root != other.layout_root
            || self.late_block != other.late_block
            || self.writing != other.writing
        {
            return false;
        }
        let rare_a = self.has_rare();
        let rare_b = other.has_rare();
        if !(rare_a | rare_b) {
            true
        } else if rare_a != rare_b {
            false
        } else {
            self.eq_rare(other)
        }
    }
}

/// A normalized space: its fields packed, or its name in the arena where a rare one is set.
/// Two are equal where the spaces are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpaceId([u64; 4]);

/// A bit of the first word that no field takes.
const NAMED: u64 = 1 << 22;

impl Default for SpaceId {
    #[inline(always)]
    fn default() -> Self {
        // `Available::MaxContent` twice.
        Self([2 | 2 << 2, 0, 0, 0])
    }
}
#[inline(always)]
fn pack_available(a: Available) -> (u64, u32) {
    match a {
        Available::Definite(u) => (0, u.raw() as u32),
        Available::MinContent => (1, 0),
        Available::MaxContent => (2, 0),
    }
}

#[inline(always)]
fn pack_fixed(f: Option<(LayoutUnit, Definite)>) -> (u64, u32) {
    match f {
        None => (0, 0),
        Some((u, d)) => (1 + u64::from(d.0), u.raw() as u32),
    }
}

#[inline(always)]
fn pack_opt_unit(u: Option<LayoutUnit>) -> (u64, u32) {
    match u {
        None => (0, 0),
        Some(v) => (1, v.raw() as u32),
    }
}

/// A bit for each flag, from the lowest up. The multiplication moves the lowest bit of byte `i` to
/// bit `56 + i`.
#[inline(always)]
fn pack_flags(space: &ConstraintSpace) -> u64 {
    let bytes = [
        space.ignore_own_size[0],
        space.ignore_own_size[1],
        space.ignore_own_bounds[0],
        space.ignore_own_bounds[1],
        space.layout_root,
        space.new_formatting_context,
        space.late_block,
        false,
    ]
    .map(u8::from);
    u64::from_le_bytes(bytes).wrapping_mul(0x0102_0408_1020_4080) >> 56
}

#[inline(always)]
fn pack_fields(
    a0: Available,
    a1: Available,
    f0: Option<(LayoutUnit, Definite)>,
    f1: Option<(LayoutUnit, Definite)>,
    p0: Option<LayoutUnit>,
    p1: Option<LayoutUnit>,
    space: &ConstraintSpace,
) -> SpaceId {
    let (ta0, va0) = pack_available(a0);
    let (ta1, va1) = pack_available(a1);
    let (tf0, vf0) = pack_fixed(f0);
    let (tf1, vf1) = pack_fixed(f1);
    let (tp0, vp0) = pack_opt_unit(p0);
    let (tp1, vp1) = pack_opt_unit(p1);
    let w0 = ta0
        | (ta1 << 2)
        | (tf0 << 4)
        | (tf1 << 6)
        | (tp0 << 8)
        | (tp1 << 9)
        | (pack_flags(space) << 10)
        | (u64::from(space.writing.mode as u8) << 18)
        | (u64::from(space.writing.direction as u8) << 21)
        | (space.env.0 << 32);
    SpaceId([
        w0,
        u64::from(va0) | (u64::from(va1) << 32),
        u64::from(vf0) | (u64::from(vf1) << 32),
        u64::from(vp0) | (u64::from(vp1) << 32),
    ])
}

impl ConstraintSpace {
    /// Whether [`Self::pack`] holds every field.
    #[inline(always)]
    fn packs(&self) -> bool {
        !self.has_rare() && self.env.0 <= u64::from(u32::MAX)
    }
    #[inline(always)]
    fn pack(&self) -> SpaceId {
        pack_fields(
            self.available[0],
            self.available[1],
            self.fixed[0],
            self.fixed[1],
            self.percent_basis[0],
            self.percent_basis[1],
            self,
        )
    }
}

impl SpaceId {
    #[inline(always)]
    pub(crate) fn named(name: SpaceName) -> Self {
        Self([NAMED, name.0 as u64, 0, 0])
    }
    #[inline(always)]
    pub fn name(&self) -> Option<SpaceName> {
        (self.0[0] & NAMED != 0).then_some(SpaceName(self.0[1] as u32))
    }
    /// `None` for a space that needs a name.
    #[inline(always)]
    pub(crate) fn of(normalized: &ConstraintSpace) -> Option<Self> {
        normalized.packs().then(|| normalized.pack())
    }
    /// [`Self::of_normal_form`] for a box with a held width, of which there are few.
    #[cold]
    pub(crate) fn of_held(
        space: &ConstraintSpace,
        deps: &SubtreeDeps,
        mut hints: SubtreeHints,
    ) -> Option<Self> {
        let held = hints.held_width()?;
        hints.let_go();
        let mut packed = Self::of_normal_form(space, deps, hints)?;
        let [w0, available, _, basis] = &mut packed.0;
        let at_most = |field: &mut u64| {
            let width = LayoutUnit::from_raw(*field as u32 as i32).min(held);
            *field = *field >> 32 << 32 | u64::from(width.raw() as u32);
        };
        if *w0 & 3 == 0 {
            at_most(available);
        }
        if *w0 >> 8 & 1 != 0 {
            at_most(basis);
        }
        Some(packed)
    }
    /// `space` normalized; `None` where that needs a name, or is narrower for a held width.
    #[inline(always)]
    pub(crate) fn of_normal_form(
        space: &ConstraintSpace,
        deps: &SubtreeDeps,
        mut hints: SubtreeHints,
    ) -> Option<Self> {
        if !space.packs() {
            return None;
        }
        let horiz = space.writing.mode == WritingMode::HorizontalTb;
        let a0 = if !hints.node_px_inline() {
            space.available[0]
        } else if let Some(held) = hints.held_width() {
            if space.reaches_past(held) {
                return None;
            }
            hints.let_go();
            space.available[0]
        } else if matches!(space.available[0], Available::Definite(_))
            && space.fixed[0].is_none()
            && !space.ignore_own_size[0]
            && horiz
        {
            Available::MaxContent
        } else {
            space.available[0]
        };
        let p0 = if !deps.reads_basis(0, false)
            || (space.own_box_reads_no_inline_basis(hints) && horiz)
        {
            None
        } else {
            space.percent_basis[0]
        };
        let p1 = if !deps.reads_basis(1, false) || (hints.node_no_own_block_basis() && horiz) {
            None
        } else {
            space.percent_basis[1]
        };
        let a1 = if space.reads_block_offer(deps, hints) {
            space.available[1]
        } else {
            Available::MaxContent
        };
        Some(pack_fields(
            a0,
            a1,
            space.fixed[0],
            space.fixed[1],
            p0,
            p1,
            space,
        ))
    }
    /// [`ConstraintSpace::answers`] for this space, which `named` holds if it has a name.
    #[inline(always)]
    pub(crate) fn answers(
        &self,
        asked: &ConstraintSpace,
        info: &crate::style::NodeInfo<'_>,
        named: &Interner<ConstraintSpace>,
    ) -> bool {
        // In a resize the width mostly tells, and a name holds none.
        let same = (self.name().is_some()
            || self.same_width(asked)
            || (info.hints.held_width()).is_some_and(|held| asked.reaches_past(held)))
            && match Self::of_normal_form(asked, info.deps, info.hints) {
                Some(asked) => *self == asked,
                None => {
                    core::hint::cold_path();
                    match Self::of_held(asked, info.deps, info.hints) {
                        Some(asked) => *self == asked,
                        None => self.unpacked_answers(asked, info, named),
                    }
                }
            };
        debug_assert_eq!(same, self.unpacked_answers(asked, info, named));
        same
    }
    #[inline(never)]
    fn unpacked_answers(
        &self,
        asked: &ConstraintSpace,
        info: &crate::style::NodeInfo<'_>,
        named: &Interner<ConstraintSpace>,
    ) -> bool {
        let space = match self.name() {
            None => self.unpack(),
            Some(name) => *named.get(name.0).expect("unknown space"),
        };
        space.answers(asked, info)
    }
    /// 28 bits, which another space can have too.
    #[inline(always)]
    pub(crate) fn digest(&self) -> u32 {
        let words = self.0;
        let mut h = FastHasher::default();
        h.mix(words[0]);
        h.mix(words[1]);
        if words[0] & 0xf0 != 0 {
            h.mix(words[2]);
        }
        if words[0] & 0x300 != 0 {
            h.mix(words[3]);
        }
        (h.finish() >> 36) as u32
    }
    #[inline(always)]
    fn same_width(&self, asked: &ConstraintSpace) -> bool {
        let [w0, available, fixed, _] = self.0;
        let (tf, vf) = pack_fixed(asked.fixed[0]);
        let (ta, va) = pack_available(asked.available[0]);
        (w0 >> 4 & 3, fixed as u32) == (tf, vf)
            && (w0 & 3 == 2 || (w0 & 3, available as u32) == (ta, va))
    }
    #[inline(always)]
    pub(crate) fn unpack(&self) -> ConstraintSpace {
        let [w0, available, fixed, basis] = self.0;
        let bit = |i: u32| w0 >> i & 1 != 0;
        let unit = |w: u64, axis: usize| LayoutUnit::from_raw((w >> (32 * axis)) as u32 as i32);
        let offer = |axis: usize| match w0 >> (2 * axis) & 3 {
            0 => Available::Definite(unit(available, axis)),
            1 => Available::MinContent,
            _ => Available::MaxContent,
        };
        let given = |axis: usize| match w0 >> (4 + 2 * axis) & 3 {
            0 => None,
            definite => Some((unit(fixed, axis), Definite(definite == 2))),
        };
        let based = |axis: usize| bit(8 + axis as u32).then(|| unit(basis, axis));
        ConstraintSpace {
            available: [offer(0), offer(1)],
            fixed: [given(0), given(1)],
            percent_basis: [based(0), based(1)],
            ignore_own_size: [bit(10), bit(11)],
            ignore_own_bounds: [bit(12), bit(13)],
            layout_root: bit(14),
            new_formatting_context: bit(15),
            writing: Writing {
                mode: match w0 >> 18 & 7 {
                    0 => WritingMode::HorizontalTb,
                    1 => WritingMode::VerticalRl,
                    2 => WritingMode::VerticalLr,
                    3 => WritingMode::SidewaysRl,
                    _ => WritingMode::SidewaysLr,
                },
                direction: if bit(21) {
                    Direction::Rtl
                } else {
                    Direction::Ltr
                },
            },
            late_block: bit(16),
            env: EnvRevision(w0 >> 32),
            ..Default::default()
        }
    }
}

impl Hash for ConstraintSpace {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        let SpaceId(c) = self.pack();
        state.write_u64(c[0] ^ self.env.0.rotate_left(20));
        state.write_u64(c[1]);
        if (c[0] & 0xf0) != 0 {
            state.write_u64(c[2]);
        }
        if (c[0] & 0x300) != 0 {
            state.write_u64(c[3]);
        }
        self.hash_rare(state);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExclusionRect {
    pub rect: LayoutRect,
    pub side: crate::style::FloatSide,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExclusionSpace {
    pub rects: Box<[ExclusionRect]>,
    /// Block offset in the shared formatting context from which lines
    /// and boxes reuse float bands. `None` means no query has needed a
    /// band. `LayoutUnit::MIN` retains every float. This offset is part
    /// of the intern key because identical rectangles can yield different gaps.
    pub bands_from: Option<LayoutUnit>,
}

fn remove_interned(
    index: &mut HashTable<u32>,
    next: &mut u32,
    id: u32,
    hash: u64,
    hash_of: impl Fn(&u32) -> u64,
) {
    index
        .find_entry(hash, |&candidate| candidate == id)
        .expect("missing interned id")
        .remove();
    let live = index.len();
    if live == 0 {
        *next = 0;
        index.shrink_to(0, hash_of);
    } else {
        if id + 1 == *next {
            *next = id;
        }
        if live <= 4096 && index.capacity() > 64 && live * 4 < index.capacity() {
            index.shrink_to(live.max(32), hash_of);
        }
    }
}

/// The index holds only ids. Growing it reads the cached hashes from the pages
/// that own the values.
pub(crate) struct Interner<T> {
    next: u32,
    by_value: HashTable<u32>,
    values: Pages<(u64, T, usize)>,
}
impl<T> Default for Interner<T> {
    fn default() -> Self {
        Self {
            next: 0,
            by_value: HashTable::new(),
            values: Pages::default(),
        }
    }
}
impl<T: Eq + Hash> Interner<T> {
    pub fn intern(&mut self, value: T) -> u32 {
        let hash = fast_hash(&value);
        self.intern_hashed(value, hash)
    }
    /// Interns `value` under `hash`, which every value equal to it is
    /// offered under.
    pub fn intern_hashed(&mut self, value: T, hash: u64) -> u32 {
        let values = &mut self.values;
        match self.by_value.entry(
            hash,
            |&id| {
                values
                    .get(&id)
                    .is_some_and(|(h, v, _)| *h == hash && *v == value)
            },
            |&id| values.get(&id).expect("unknown interned value").0,
        ) {
            Entry::Occupied(occ) => {
                let id = *occ.get();
                values.get_mut(&id).expect("unknown interned value").2 += 1;
                id
            }
            Entry::Vacant(vac) => {
                let id = self.next;
                self.next = id.checked_add(1).expect("interner exhausted");
                values.insert(id, (hash, value, 1));
                vac.insert(id);
                id
            }
        }
    }
    #[inline]
    pub fn get(&self, id: u32) -> Option<&T> {
        self.values.get(&id).map(|(_, value, _)| value)
    }
    #[inline]
    pub fn retain(&mut self, id: u32) -> &T {
        let (_, value, refs) = self.values.get_mut(&id).expect("unknown interned value");
        *refs += 1;
        value
    }
    pub fn release(&mut self, id: u32) -> bool {
        let (_, _, refs) = self.values.get_mut(&id).expect("unknown interned value");
        *refs -= 1;
        if *refs > 0 {
            return false;
        }
        let (hash, _, _) = self.values.remove(&id).unwrap();
        remove_interned(&mut self.by_value, &mut self.next, id, hash, |other| {
            self.values.get(other).expect("unknown interned value").0
        });
        true
    }
}
#[derive(Default)]
pub struct ExclusionSpaceInterner(Interner<ExclusionSpace>);
impl ExclusionSpaceInterner {
    pub fn intern(&mut self, value: ExclusionSpace) -> Option<ExclusionSpaceId> {
        (!value.rects.is_empty()).then(|| ExclusionSpaceId::new(self.0.intern(value)))
    }
    pub fn get(&self, id: ExclusionSpaceId) -> Option<&ExclusionSpace> {
        self.0.get(id.get())
    }
    pub fn retain(&mut self, id: ExclusionSpaceId) {
        self.0.retain(id.get());
    }
    pub fn release(&mut self, id: ExclusionSpaceId) -> bool {
        self.0.release(id.get())
    }
}

#[cfg(test)]
#[path = "space_tests.rs"]
mod tests;
