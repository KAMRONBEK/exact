//! Per-session font starts: the kernel's named text styles, each read at the session's body.
use super::{
    typography::{BODIES, BODY_COUNT},
    *,
};
use crate::{
    journal::TxnJournal,
    layout_seam::{LayoutDriver, LayoutSeam},
    SlotId,
};
use alloc::boxed::Box;

#[path = "../../../../kernel/style/src/style/relative/scaled.rs"]
mod scaled;

/// A named style's row: its size in points at each of `BODIES`, and its weight and
/// leading in each column.
struct Row {
    sizes: [f32; BODY_COUNT],
    ios_pitches: [f32; BODY_COUNT],
    weights: [u16; 4],
    leading: [u32; 4],
}
include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

/// A row of sizes, one at each of `BODIES`, read where the body is `body` points, as the
/// kernel reads its ramp (`exact_kernel::style::relative::text_style_size`): at a body
/// the row gives, that size; between two, the line between them; below the first or above
/// the last, the nearest size scaled with the body. The operations and their order are
/// the kernel's, so the two agree to the bit.
fn ramp(sizes: &[f32; BODY_COUNT], body: f32) -> f32 {
    let last = BODY_COUNT - 1;
    if body <= BODIES[0] {
        return sizes[0] * body / BODIES[0];
    }
    if body >= BODIES[last] {
        return sizes[last] * body / BODIES[last];
    }
    let i = BODIES.iter().position(|&b| b >= body).unwrap_or(last);
    let (b0, b1) = (BODIES[i - 1], BODIES[i]);
    let t = (body - b0) / (b1 - b0);
    sizes[i - 1] + (sizes[i] - sizes[i - 1]) * t
}

/// The size in points of the named style `id` at a body, in binary32 and unrounded, as
/// a box started from the style holds it: this runs the reader a session's link runs
/// (`start`), which alone reads the rows, so a comparison of this is a comparison of
/// what a product computes. `None` where the table has no such style or the size is
/// outside the range of a font size.
pub fn size(id: u16, body: BodyFont) -> Option<f32> {
    let mut style = ComputedStyle::default();
    FontColumn(0, Some(NAMED_STYLES))
        .start(&mut style, StyleValue::NamedFont(id), false, false, body)
        .ok()?;
    Some(style.text.size(style.font_size))
}

fn id(text: &str) -> Option<u16> {
    let name = text.trim();
    if name
        .as_bytes()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"-exact-"))
    {
        return NAMES
            .iter()
            .position(|&(s, _)| name[7..].eq_ignore_ascii_case(s))
            .map(|i| i as u16);
    }
    NAMES
        .iter()
        .position(|&(_, a)| !a.is_empty() && name.eq_ignore_ascii_case(a))
        .map(|i| i as u16)
}

#[derive(Clone, Copy)]
enum NamedSize {
    Preferred(u16, f32),
    Scaled(u16, f32),
}

impl StyleValue {
    fn named_size(self) -> Option<NamedSize> {
        self.is_text_style().then_some(())?;
        match self {
            Self::NamedFont(id) => Some(NamedSize::Preferred(id, f32::MAX)),
            Self::CappedFont(id, bits) => Some(NamedSize::Preferred(id, f32::from_bits(bits))),
            Self::ScaledFont(id, bits) => Some(NamedSize::Scaled(id, f32::from_bits(bits))),
            _ => None,
        }
    }
}
pub(super) fn valid(id: u16) -> bool {
    usize::from(id) < NAMES.len()
}

/// What a session links where its plan can name a text style, and only there. Every
/// piece of named-style work is one of these functions, which nothing else names: the
/// reader of the styles' rows, which starts a computed style from one; the style a name
/// is, which the literal parser asks; and the set that marks the boxes so started: its
/// making, a mark with its growth and its entry in the turn's journal, the undo of a
/// mark and a body change's visit of the marked boxes. A session without the link runs
/// none of them.
pub struct Named {
    length: Option<fn(u8, f32) -> Option<f32>>,
    start: fn(&mut ComputedStyle, Start) -> Result<(), CoreFault>,
    id: fn(&str) -> Option<u16>,
    pub(super) rem_line_height: fn(&str) -> Option<StyleValue>,
    hold: fn(NamedStyles) -> Box<Held>,
    mark: fn(&mut Held, u32, bool, &mut TxnJournal) -> Result<(), CoreFault>,
    toggle: fn(&mut Held, u32),
    restyle: Restyle,
}
pub type NamedStyles = &'static Named;
/// A body change's visit of the marked boxes: the seam, the roots it has restyled, the
/// turn's journal and the session's driver.
pub(crate) type Restyle = fn(
    &mut LayoutSeam,
    &[SlotId],
    &mut TxnJournal,
    &mut Option<Box<dyn LayoutDriver>>,
) -> Result<(), CoreFault>;
/// The link every session whose links are not selected holds.
pub const NAMED_STYLES: NamedStyles = &Named {
    length: None,
    start,
    id,
    rem_line_height: literal::rem_line_height,
    hold,
    mark,
    toggle,
    restyle,
};

/// Track root-relative lengths without linking the names or size ramps.
pub const BODY_READERS: NamedStyles = &Named {
    start: |_, _| Err(CoreFault::InvalidPlan),
    id: |_| None,
    ..*NAMED_STYLES
};

/// Products that use a body-dependent box metric share the body invalidation set.
pub const WITH_LENGTHS: NamedStyles = &Named {
    length: Some(|id, body| LENGTHS.get(usize::from(id)).map(|row| ramp(row, body))),
    ..*NAMED_STYLES
};
/// Only a product that scales a base size needs the custom font calculation.
pub const SCALED_STYLES: NamedStyles = &Named {
    start: start_scaled,
    ..*NAMED_STYLES
};
pub const SCALED_WITH_LENGTHS: NamedStyles = &Named {
    start: start_scaled,
    ..*WITH_LENGTHS
};
pub const LENGTHS_ONLY: NamedStyles = &Named {
    length: WITH_LENGTHS.length,
    ..*BODY_READERS
};

pub(super) fn valid_length(id: u8) -> bool {
    usize::from(id) < LENGTHS.len()
}

impl Named {
    pub fn has_length(&self, id: u8) -> bool {
        self.length.is_some() && valid_length(id)
    }
}

/// What a session holds of the named styles where its links select them, behind one
/// pointer: the link, and the boxes whose size starts from a named style.
pub struct Held {
    link: NamedStyles,
    pub(crate) paint: Option<Box<dyn Fn(u32, Option<u32>) -> bool>>,
    /// A bit a slot and a word a page of slots.
    marks: Vec<u64>,
    /// The pages that hold a mark, in order: what a body change reads, so its work is
    /// of the boxes marked and not of the slots the session has had. It has room for
    /// every page of `marks` before a mark is made, so a mark and its undo ask for none.
    pages: Vec<u32>,
}
impl Named {
    /// A session's holding of the link, with no box marked.
    pub(crate) fn hold(&'static self) -> Box<Held> {
        (self.hold)(self)
    }
    /// The style a literal names, by its `-exact-` name or its alias.
    pub(super) fn id(&self, text: &str) -> Option<u16> {
        (self.id)(text)
    }
}
impl Held {
    /// The link the session holds.
    pub(crate) fn link(&self) -> NamedStyles {
        self.link
    }
    /// Mark the box in `slot`, growing the set to hold it, where `is`, and unmark it
    /// where not, entered in the turn's journal first.
    pub(crate) fn mark(
        &mut self,
        slot: u32,
        is: bool,
        j: &mut TxnJournal,
    ) -> Result<(), CoreFault> {
        (self.link.mark)(self, slot, is, j)
    }
    /// Mark a slot's box where it is not marked and unmark it where it is: the undo of
    /// either, which asks for no room.
    pub(crate) fn toggle(&mut self, slot: u32) {
        (self.link.toggle)(self, slot)
    }
    /// The visit a body change makes of the marked boxes.
    pub(crate) fn restyle(&self) -> Restyle {
        self.link.restyle
    }
    /// The marks of a page of slots and the pages that hold one, for a test to read.
    #[cfg(test)]
    pub(crate) fn read(&self, page: usize) -> (Option<u64>, &[u32]) {
        (self.marks.get(page).copied(), &self.pages)
    }
}
fn hold(link: NamedStyles) -> Box<Held> {
    Box::new(Held {
        link,
        paint: None,
        marks: Vec::new(),
        pages: Vec::new(),
    })
}
fn cover(held: &mut Held, slot: u32) -> Result<(), CoreFault> {
    let pages = (slot / u64::BITS) as usize + 1;
    if pages > held.marks.len() {
        held.marks.try_reserve(pages - held.marks.len())?;
        held.pages.try_reserve(pages - held.pages.len())?;
        held.marks.resize(pages, 0);
    }
    Ok(())
}
fn mark(held: &mut Held, slot: u32, is: bool, j: &mut TxnJournal) -> Result<(), CoreFault> {
    if is {
        cover(held, slot)?;
    }
    j.before_named(slot)?;
    toggle(held, slot);
    Ok(())
}
fn toggle(held: &mut Held, slot: u32) {
    let page = slot / u64::BITS;
    let Some(word) = held.marks.get_mut(page as usize) else {
        return;
    };
    let was = *word;
    *word ^= 1 << (slot % u64::BITS);
    if (was == 0) == (*word == 0) {
        return;
    }
    let at = held.pages.partition_point(|&listed| listed < page);
    if was == 0 {
        held.pages.insert(at, page);
    } else {
        held.pages.remove(at);
    }
}
/// Restyle each marked box at the body the seam now holds, but for the roots, which the
/// caller has restyled: a named root is visited once. The pages read are the pages that
/// hold a mark, each counted, and roots already restyled are masked out per page via a
/// page bitmask (O(1) per page, counted in `named_root_checks`). A restyle at another body
/// leaves a box's start as it was, so the pages listed and the word read stand while their
/// boxes are restyled.
fn restyle(
    seam: &mut LayoutSeam,
    roots: &[SlotId],
    j: &mut TxnJournal,
    driver: &mut Option<Box<dyn LayoutDriver>>,
) -> Result<(), CoreFault> {
    if seam.named.as_deref().is_none_or(|h| h.pages.is_empty()) {
        return Ok(());
    }
    let root_masks = (roots.len() > 1).then(|| {
        let mut masks = crate::directory::Directory::<u64>::default();
        for &root in roots {
            let (page, bit) = (
                u64::from(root.slot / u64::BITS),
                1u64 << (root.slot % u64::BITS),
            );
            if let Some(word) = masks.get_mut(page) {
                *word |= bit;
            } else {
                masks.put(page, bit);
            }
        }
        masks
    });
    let single_root = (roots.len() == 1).then(|| {
        (
            roots[0].slot / u64::BITS,
            1u64 << (roots[0].slot % u64::BITS),
        )
    });
    let mut at = 0;
    while let Some((page, mut marked)) = seam
        .named
        .as_deref()
        .and_then(|h| h.pages.get(at).map(|&p| (p, h.marks[p as usize])))
    {
        seam.count_named_read();
        if let Some((root_page, bit)) = single_root {
            seam.count_named_root_check();
            if root_page == page {
                marked &= !bit;
            }
        } else if let Some(masks) = &root_masks {
            seam.count_named_root_check();
            if let Some(&mask) = masks.get(u64::from(page)) {
                marked &= !mask;
            }
        }
        while marked != 0 {
            let slot = page * u64::BITS + marked.trailing_zeros();
            marked &= marked - 1;
            let held = seam.rows.rows.get(slot).and_then(Option::as_ref);
            let generation = held.ok_or(CoreFault::StaleSlot)?.0;
            seam.restyle(SlotId { slot, generation }, j, driver)?;
        }
        at += 1;
    }
    Ok(())
}

/// The named style a box's size starts from, and what of it the box takes.
#[derive(Clone, Copy)]
pub struct Start {
    column: u8,
    font: StyleValue,
    /// The box's font shorthand names the style: its weight and leading start there too.
    shorthand: bool,
    /// The box declares a line height of its own.
    own_leading: bool,
    body: BodyFont,
}

/// A session's column of the kernel text-style table, in the table's declared order, and
/// the reader of the named styles' rows where the session's links hold one.
#[derive(Clone, Copy, Default)]
pub struct FontColumn(u8, Option<NamedStyles>);
impl FontColumn {
    pub(super) fn length(self, id: u8, body: BodyFont) -> Result<f32, CoreFault> {
        self.1
            .and_then(|styles| styles.length)
            .and_then(|read| read(id, body.points()))
            .ok_or(CoreFault::InvalidPlan)
    }

    pub(super) fn tracks_body(self) -> bool {
        self.1.is_some()
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
    /// The column alone: a session of it reads no named style until its links give it
    /// their reader.
    pub fn from_index(column: usize) -> Option<Self> {
        (column < HEADING.len()).then_some(Self(column as u8, None))
    }
    /// The column with the reader a session's links hold, or with none.
    pub fn with_named(self, styles: Option<NamedStyles>) -> Self {
        Self(self.0, styles)
    }
    pub(super) fn heading(self) -> u16 {
        HEADING[usize::from(self.0)]
    }
    /// Start `style` from a named size and its cap. A session whose links hold no reader is
    /// one whose plan names no text style: a named size there is another plan's.
    pub(super) fn start(
        self,
        style: &mut ComputedStyle,
        font: StyleValue,
        shorthand: bool,
        own_leading: bool,
        body: BodyFont,
    ) -> Result<(), CoreFault> {
        let named = self.1.ok_or(CoreFault::InvalidPlan)?;
        (named.start)(
            style,
            Start {
                column: self.0,
                font,
                shorthand,
                own_leading,
                body,
            },
        )
    }
    /// The column of this index with the link a session holds, or with none.
    pub(crate) fn held(index: u8, held: Option<&Held>) -> Self {
        Self(index, held.map(Held::link))
    }
}
/// The nearest named style and whether a shorthand supplies its leading or weight.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct FontStart {
    pub weight: u16,
    pub leading: u32,
    // Bit zero marks an authored weight. A child can ask for leading
    // separately from the named style it inherits in the remaining bits.
    pub(super) source: u8,
    pub leading_kind: LeadingKind,
}
/// Named typography supplies a multiplier, unless a nearer declaration supplies
/// its own multiplier, absolute points, or the normal metrics of the face.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum LeadingKind {
    #[default]
    Fallback,
    Shorthand,
    Number,
    Points,
    Normal,
    /// Room between lines that are `Fallback` without it, or any other kind.
    /// [`FontStart::leading`] holds the multiplier in its high half, zero for the metrics of
    /// the face, and the room in 1/64 px in its low half.
    FallbackGap,
    Gap,
    /// The low bit selects loose leading. The next four hold the size category,
    /// followed by the text style index plus one (zero for the current face).
    #[cfg(exact_font_leading)]
    Font,
}
const _: () = assert!(core::mem::size_of::<FontStart>() == 8);

/// Steps of a multiplier with room between the lines.
const MULTIPLIER: f32 = 16384.;
/// The most room between two lines, in 1/64 px.
pub(super) const MAX_ROOM: i32 = 0x7fff;

/// Lines of `line` px, or of the height of their face at zero, with `room` 1/64 px between
/// them. No declared height is less than zero, so such a number carries both to a host: its
/// bits are the sign, 16 for the line and 15 for the room, each in 1/64 px.
fn lines_with_room(line: f32, room: u32) -> Option<f32> {
    if room == 0 {
        return (line > 0.).then_some(line);
    }
    // More than this would not be a finite number.
    let line = ((line * 64. + 0.5) as u32).min(0xfeff);
    Some(f32::from_bits(1 << 31 | line << 15 | room))
}

/// The height of each line, unless their face gives it, and the room between two of them.
pub fn line_and_room(height: f32) -> (Option<f32>, f32) {
    let bits = height.to_bits();
    if bits >> 31 == 0 {
        return (Some(height), 0.);
    }
    let line = bits >> 15 & 0xffff;
    #[cfg(exact_font_leading)]
    if bits & MAX_ROOM as u32 == 0 {
        return (None, 0.);
    }
    let room = (bits & MAX_ROOM as u32) as f32 / 64.;
    ((line != 0).then_some(line as f32 / 64.), room)
}
impl FontStart {
    pub fn weight_said(self) -> bool {
        self.source & 1 != 0
    }

    pub(super) fn set_weight_said(&mut self, said: bool) {
        self.source = self.source & !1 | u8::from(said);
    }

    #[cfg(exact_font_leading)]
    pub(super) fn resolve_leading(&mut self, body: BodyFont, family: u16) {
        if self.leading_kind != LeadingKind::Font {
            return;
        }
        const _: () = assert!(BODY_COUNT <= 16 && ROWS.len() <= 64);
        let style = if matches!(family, 0..=2 | TITLE_FAMILY) {
            self.source >> 1
        } else {
            0
        };
        let category = BODIES.iter().position(|&n| n == body.points()).unwrap_or(0);
        self.leading = u32::from(style) << 5 | (category as u32) << 1 | (self.leading & 1);
    }

    /// The height of each line. [`line_and_room`] reads one that is less than zero.
    pub fn line_height(self, font: f32) -> Option<f32> {
        let value = f32::from_bits(self.leading);
        match self.leading_kind {
            LeadingKind::Number => Some(value * font),
            LeadingKind::Points => Some(value),
            LeadingKind::Normal => None,
            // A gap of zero never travels in a negative height. Use its empty
            // slot for a font request, keeping the float finite and normal.
            #[cfg(exact_font_leading)]
            LeadingKind::Font => {
                (self.leading >> 5 != 0).then(|| f32::from_bits(0xa000_0000 | self.leading << 15))
            }
            LeadingKind::FallbackGap | LeadingKind::Gap => {
                let line = (self.leading >> 16) as f32 / MULTIPLIER * font;
                lines_with_room(line, self.leading & 0xffff)
            }
            _ => (self.leading != 0).then_some(value * font),
        }
    }
    pub(crate) fn leading_flags(self) -> u8 {
        match self.leading_kind {
            LeadingKind::Fallback => 0,
            LeadingKind::Shorthand => 2,
            LeadingKind::Number => 2 | 4,
            LeadingKind::Points => 2 | 8,
            LeadingKind::Normal => 2 | 16,
            LeadingKind::FallbackGap => 32,
            LeadingKind::Gap => 2 | 32,
            #[cfg(exact_font_leading)]
            LeadingKind::Font => 2 | 64,
        }
    }
}

pub(super) fn multiplier_bits(multiplier: f32) -> u32 {
    ((multiplier * MULTIPLIER + 0.5) as u32) << 16
}

/// The pitch in points for `-exact-system`, stored as bits. The initial size uses body
/// spacing on iOS. A numeric size clears it. The font can still supply its own line height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemLine(#[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))] u32);

impl ComputedStyle {
    pub(super) fn set_body_size(&mut self, body: BodyFont) {
        self.font_size = body.size.units;
        self.text.precise_size = body.precise();
        #[cfg(all(
            target_vendor = "apple",
            not(exact_no_system_spacing),
            not(exact_host_appkit)
        ))]
        {
            self.system_line = SystemLine(ramp(&BODY_PITCHES, body.points()).to_bits());
        }
    }
}

#[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
impl ComputedStyle {
    /// The line height that the system gives the text style of the text, and the one that a text
    /// style gives its line box. An inherited one stays with a size that is no text style's. A
    /// `line-height` of its own leaves neither.
    pub fn system_lines(&self) -> [Option<f32>; 2] {
        let start = self.text.start;
        if !matches!(
            start.leading_kind,
            LeadingKind::Fallback
                | LeadingKind::Shorthand
                | LeadingKind::FallbackGap
                | LeadingKind::Gap
        ) {
            return [None; 2];
        }
        let line = f32::from_bits(self.system_line.0);
        let size = self.text.size(self.font_size);
        let laid = start.line_height(size).and_then(|h| line_and_room(h).0);
        [(line != 0.).then_some(line), laid]
    }
}

#[cfg(any(test, exact_material_type))]
impl BodyFont {
    /// Android reports each distinct Material size and line height in dp with the window.
    pub fn material(dp: [f32; MATERIAL_SP.len()]) -> Option<Self> {
        if dp.iter().any(|&x| Self::from_points(x).is_none()) || dp.windows(2).any(|p| p[0] > p[1])
        {
            return None;
        }
        let mut body = Self::from_points(dp[BODY_SP])?;
        body.material = Some(dp.map(f32::to_bits));
        Some(body)
    }
}

// Only UIKit section labels use these two slots below the system title face.
const SECTION_HEADER: u16 = TITLE_FAMILY - 1;
const SECTION_FOOTER: u16 = TITLE_FAMILY - 2;

impl TextFace {
    /// Only the host paragraph can reproduce the table's line breaks and baseline pitch.
    #[inline]
    pub fn is_section_label(self) -> bool {
        cfg!(any(exact_grouped_labels, not(exact_core_product)))
            && matches!(self.family, SECTION_HEADER | SECTION_FOOTER)
    }
}

#[cfg(any(exact_grouped_labels, not(exact_core_product)))]
impl ComputedStyle {
    pub(super) fn finish_section_font(&mut self, kind: crate::layout_seam::LayoutKind) {
        use crate::layout_seam::LayoutKind::{AbsentText, Text};
        if !self.text.face.is_section_label() {
            return;
        }
        if self.written(StylePropId::FONT_SIZE)
            || self.written(StylePropId::WEIGHT)
            || self.text.face.slant != 0
            || self.text.face.numeric & 7 != 0
            || self.text.start.leading_kind != LeadingKind::Fallback
        {
            self.text.face.family = 0;
        } else if self.text.face.family == SECTION_FOOTER && matches!(kind, Text | AbsentText) {
            // A child that changes its size inherits the footer's pitch ratio.
            // Only the label using the preferred footnote takes its natural first line.
            self.text.start.leading = 0;
        }
    }
}

/// Only the size follows the reference style. The chosen face keeps its weight and leading.
fn start_scaled(style: &mut ComputedStyle, named: Start) -> Result<(), CoreFault> {
    let Some(NamedSize::Scaled(id, base)) = named.font.named_size() else {
        return start(style, named);
    };
    let size = if usize::from(named.column) == IOS_COLUMN {
        let pitches = &ROWS[usize::from(id)].ios_pitches;
        scaled::points(base, ramp(pitches, named.body.points()), ramp(pitches, 17.))
    } else {
        base
    };
    style.inherits &= !2;
    style.set_font_points(size)
}

/// Start a style from a named style: its size is the style's row read at the body, kept
/// in binary32; its weight and leading are the column's, where the box declares none.
fn start(style: &mut ComputedStyle, named: Start) -> Result<(), CoreFault> {
    let Some(NamedSize::Preferred(id, cap)) = named.font.named_size() else {
        return Err(MalformedStyle);
    };
    let (column, shorthand, own_leading, body) =
        (named.column, named.shorthand, named.own_leading, named.body);
    let row = ROWS.get(usize::from(id)).ok_or(MalformedStyle)?;
    let index = usize::from(column);
    #[cfg(any(test, exact_material_type))]
    let measured = body.material.as_ref().map(|dp| {
        let (face, pitch) = MATERIAL[usize::from(id)];
        (f32::from_bits(dp[face]), f32::from_bits(dp[pitch]))
    });
    #[cfg(not(any(test, exact_material_type)))]
    let measured: Option<(f32, f32)> = None;
    let size = measured.map_or_else(|| ramp(&row.sizes, body.points()), |(size, _)| size);
    style.set_font_points(size.min(cap))?;
    #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
    {
        let ratio = if cfg!(exact_host_appkit) {
            f32::from_bits(row.leading[MAC_COLUMN])
        } else {
            ramp(&row.ios_pitches, body.points()) / size
        };
        style.system_line = SystemLine((ratio * size.min(cap)).to_bits());
    }
    style.inherits &= !2;
    #[cfg(exact_font_leading)]
    {
        style.text.start.source |= (id as u8 + 1) << 1;
    }
    #[cfg(any(exact_grouped_labels, not(exact_core_product)))]
    if index == IOS_COLUMN && !style.written(StylePropId::FONT_SIZE) {
        // A grouped heading already has its weight. An authored headline still
        // takes the named style's usual line height.
        match NAMES[usize::from(id)].0 {
            "headline" => {
                if style.text.face.family == 0 {
                    style.text.face.family = SECTION_HEADER;
                }
                return Ok(());
            }
            "list-footer" if style.text.face.family == 0 => style.text.face.family = SECTION_FOOTER,
            _ => {}
        }
    }
    if shorthand {
        style.inherits &= !(32 | 64);
    }
    if !style.text.own_weight() && (shorthand || !style.text.start.weight_said()) {
        style.text.start.weight = row.weights[index];
        style.text.start.set_weight_said(shorthand);
        if style.text.weight != 0 {
            style.text.weight = row.weights[index];
        }
    }
    let start = &mut style.text.start;
    let gap = matches!(
        start.leading_kind,
        LeadingKind::FallbackGap | LeadingKind::Gap
    );
    let loose = matches!(
        start.leading_kind,
        LeadingKind::Fallback | LeadingKind::FallbackGap
    );
    if (shorthand || loose) && (gap || !own_leading) {
        // The preferred font's pitch supplies a ratio, so a capped or
        // inherited size scales its line box along with the face.
        let leading = if let Some((_, pitch)) = measured {
            (pitch / size).to_bits()
        } else if index == IOS_COLUMN {
            (ramp(&row.ios_pitches, body.points()) / size).to_bits()
        } else {
            row.leading[index]
        };
        if gap && (own_leading || !shorthand) {
            let room = start.leading & 0xffff;
            start.leading = multiplier_bits(f32::from_bits(leading)) | room;
            if shorthand {
                start.leading_kind = LeadingKind::Gap;
            }
        } else {
            start.leading = leading;
            start.leading_kind = if shorthand {
                LeadingKind::Shorthand
            } else {
                LeadingKind::Fallback
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod schema_parity_tests {
    use super::*;

    #[test]
    fn material_uses_the_device_size_and_pitch_for_each_role() {
        // Android at 420 dpi, font scale 2. The 16 sp body alone loses both ends of the curve.
        let dp = [
            22., 24., 26., 28., 34., 35., 36., 37.333332, 39.771427, 43.314285, 50.4,
        ];
        let body = BodyFont::material(dp).unwrap();
        assert_eq!(body.points(), 28.);
        for (name, face, pitch) in [
            ("large-title", 43.314285, 50.4),
            ("title1", 37.333332, 43.314285),
            ("title2", 36., 39.771427),
            ("title3", 35., 37.333332),
            ("headline", 28., 36.),
            ("body", 28., 36.),
            ("callout", 28., 36.),
            ("subheadline", 26., 34.),
            ("footnote", 24., 28.),
            ("list-footer", 24., 28.),
            ("caption1", 24., 28.),
            ("caption2", 22., 28.),
        ] {
            let id = id(&alloc::format!("-exact-{name}")).unwrap();
            let mut style = ComputedStyle::default();
            FontColumn::default()
                .with_named(Some(NAMED_STYLES))
                .start(&mut style, StyleValue::NamedFont(id), false, false, body)
                .unwrap();
            let size = style.text.size(style.font_size);
            assert_eq!(size, face, "{name}");
            let line = style.text.start.line_height(size).unwrap();
            assert!((line - pitch).abs() < 0.00001, "{name}: {line}");
        }
        let mut invalid = dp;
        invalid[7] = f32::NAN;
        assert!(BodyFont::material(invalid).is_none());
        invalid[7] = 25.;
        assert!(BodyFont::material(invalid).is_none());
    }

    #[test]
    fn generated_button_and_inset_constants_match_kernel() {
        let (w, h) = exact_schema::metrics::BUTTON_DEFAULT_SIZE;
        assert_eq!(BUTTON_SIZE, [(w * 64.) as i32, (h * 64.) as i32]);
        let mut inset = exact_kernel_style::StyleProps::default();
        let style = exact_kernel_style::BorderStyle::Inset;
        (inset.border_style_top, inset.border_style_right) = (style, style);
        (inset.border_style_bottom, inset.border_style_left) = (style, style);
        let shades = inset
            .border_colors(exact_kernel_style::ColorValue::Role(1))
            .map(|c| match c {
                exact_kernel_style::ColorValue::Fixed(c) => (c.0, c.0),
                exact_kernel_style::ColorValue::LightDark(l, d) => (l.0, d.0),
                _ => panic!("an inset side is shaded from a fixed colour"),
            });
        assert_eq!(INSET_SHADES, shades);
    }
}
