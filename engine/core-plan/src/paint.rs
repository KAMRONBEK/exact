//! Fixed declarations are shared by every mount of their plan node. An operation names
//! its reader directly, so a product links only the readers its declarations use.
use crate::sites::node_bindings;
use crate::{Declaration, StyleLink};
use alloc::collections::BTreeMap;
use alloc::{boxed::Box, string::String, vec::Vec};
use core::cell::{Cell, OnceCell, RefCell};
use core::convert::identity;
use exact_core::scene_delta::{Field, TextNode};
use exact_core::{CoreFault, CoreSession, SlotId};
use exact_plan::{BindingKind, BindingsRow, NodesId, Plan, Value};

pub use crate::paint_field::PaintField;

/// Codes 1 through 4 are the physical sides on a Dialog row. Keep the
/// inline sides distinct until the containing block has a direction.
pub fn popover_side(word: &str) -> Option<u32> {
    Some(match word {
        "top" | "block-start" => 1,
        "bottom" | "block-end" => 2,
        "left" => 3,
        "right" => 4,
        "inline-start" => 5,
        "inline-end" => 6,
        "center" | "none" => 0,
        _ => return None,
    })
}

pub fn physical_side(side: u32, rtl: bool) -> u32 {
    match side {
        5 | 6 => 3 + u32::from((side == 6) != rtl),
        _ => side,
    }
}

pub fn field(name: &str) -> Option<PaintField> {
    crate::paint_field::field::<{ cfg!(any(not(exact_core_product), exact_vectors)) }>(name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintValue {
    None,
    Current,
    Pair([u32; 2]),
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    Platform(u16, [u32; 2]),
    /// A role's pair where the platform draws that role in the accent.
    Accent([u32; 2]),
    Origin([u32; 2], u8),
    Rotation([u32; 3], u32),
    Fit(u32),
    Index(Option<i32>),
    Opacity(u32),
    Role(u8),
    /// A role that the platform draws in the accent, where a presentation can dim it.
    AccentRole(u8),
    /// A role beside its pair, which a host without the role draws.
    RolePair(u8, [u32; 2]),
    Points(u32),
    Em(u32),
    Rem(u32),
    Percent(u32),
    /// The least radius of a corner that follows the box around.
    Concentric(u32),
    Display(DisplayRadius),
    /// The calculations of x and y, one-based in the product's math table.
    Math([u32; 2]),
}

/// The matrix places the box. The list selects its implicit keyframe endpoints.
#[cfg(any(not(exact_core_product), exact_box_transforms))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxList {
    pub text: alloc::borrow::Cow<'static, str>,
    pub matrix: BoxMatrix,
}

#[cfg(any(not(exact_core_product), exact_box_transforms))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMatrix {
    Affine([u32; 6]),
    /// Degrees and reciprocal camera distance, both stored as float bits.
    Tilt {
        about_x: bool,
        degrees: u32,
        inverse: u32,
    },
}

pub use motion::{Rotation, IDENTITY_ROTATION};

pub fn rotates(b: &BindingsRow) -> bool {
    use crate::vocab::StyleId;
    b.kind == BindingKind::Style
        && (b.id == StyleId::Rotate as u16 || b.id == StyleId::RotateAxis as u16)
}

/// A time of the session clock in milliseconds that wrap at 2^32, so a session of any age keeps
/// them whole. Two times less than 24 days apart still compare. Rounds to the nearest
/// millisecond, and refuses a time past 2^53, where an `f64` no longer counts each one.
pub fn session_ms(at: f64) -> Option<u32> {
    (at.abs() <= 9_007_199_254_740_992.).then(|| (at + 0.5_f64.copysign(at)) as i64 as u32)
}

/// The milliseconds from `start`, a [`session_ms`], to `now` on the session clock. Below zero
/// before the start.
pub fn since_start(now: f64, start: u32) -> f64 {
    let whole = now as i64;
    f64::from((whole as u32).wrapping_sub(start) as i32) + (now - whole as f64)
}

pub fn symbol_level(value: f32) -> u32 {
    if value < 0. {
        0
    } else {
        value.abs().to_bits() + 1
    }
}

fn degrees(n: f64) -> Option<f32> {
    let angle = n as f32;
    angle.is_finite().then_some(angle)
}

pub fn rotation(value: &Value) -> Option<([f32; 3], f32)> {
    match value {
        Value::Number(n) => Some((IDENTITY_ROTATION.0, degrees(*n)?)),
        _ => exact_schema::rotation::parse(value.as_str()?),
    }
}

#[path = "shadows.rs"]
mod shadows;
pub use shadows::{ShadowColour, ShadowLayer, ShadowList};

#[path = "motion.rs"]
mod motion;
#[cfg(not(exact_core_no_std))]
pub use motion::{named_animations, parse_keyframe_animation, parse_tracks};
pub use motion::{
    press_opacity_active, press_scale_active, AnimEasing, AnimEntry, AnimList, AnimStop, Timeline,
    TimelineInputs,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Current,
    Pair([u32; 2]),
    Role(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorColor {
    None,
    Current,
    Pair([u32; 2]),
    Role(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeColor {
    Role(u8),
    Auto,
    Inherit,
    Pair([u32; 2]),
}

/// Only declarations at this node. A pair is selected in the consuming view's scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColourScope {
    pub dark: Option<bool>,
    pub accent: ScopeColor,
    pub caret: ScopeColor,
    /// AppKit reads one plus the kernel's `FontSmoothing`. Zero inherits.
    #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
    pub smoothing: u32,
}

impl PaintInputs<'_> {
    #[cfg(any(not(exact_core_product), exact_box_transforms))]
    pub fn matrix(&self) -> Option<[f32; 6]> {
        self.transform_list.and_then(|list| match list.matrix {
            BoxMatrix::Affine(m) => Some(m.map(f32::from_bits)),
            BoxMatrix::Tilt { .. } => None,
        })
    }

    pub fn colour_scope(&self) -> Option<ColourScope> {
        let dark = match self.color_scheme {
            Some(1) => Some(false),
            Some(2) => Some(true),
            _ => None,
        };
        let accent = self.accent_color.unwrap_or(ScopeColor::Inherit);
        let caret = self.caret_color.unwrap_or(ScopeColor::Inherit);
        let scoped =
            dark.is_some() || accent != ScopeColor::Inherit || caret != ScopeColor::Inherit;
        #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
        let scoped = scoped || self.font_smoothing != 0;
        scoped.then_some(ColourScope {
            dark,
            accent,
            caret,
            #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
            smoothing: self.font_smoothing,
        })
    }
}

/// One to three light/dark RGBA pairs and their optional one-based platform roles.
/// The linked declaration owns the storage, shared by repeated mounts.
pub type Palette = alloc::sync::Arc<[[u32; 3]]>;

/// The lengths of a dash list as text, one space apart, which the scene carries as it is.
pub type Dashes = alloc::sync::Arc<str>;

#[path = "paint/accents.rs"]
mod accents;
pub use accents::{AccentPairs, AccentUse};
#[path = "paint/concentric.rs"]
mod concentric;
mod display;
pub use concentric::{Concentric, Corners, Declared, Following, WindowCorners};
pub use display::DisplayRadius;
mod offset;
pub use offset::{Calculation, Offset, OffsetReader};
#[path = "gradients.rs"]
mod gradients;
#[cfg(any(
    exact_hover_look,
    exact_focus_look,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
pub mod hover;
pub use exact_schema::gradient as shape;
pub use gradients::{paints, Gradient, LinearFill, Ramps, LAYERS};

/// The authored pivot of a scale, relative to the centre of the mounted box.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct ScaleOrigin {
    /// The place in the box that is mounted now.
    pub at: [f32; 2],
    /// The same place in a box of any size: a length and a percentage of the box on each axis.
    pub length: [f32; 2],
    pub percent: [f32; 2],
}

#[derive(Default)]
pub struct PaintInputs<'a> {
    pub shadows: &'a [ShadowLayer],
    pub drop_shadows: &'a [ShadowLayer],
    #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
    pub text_stroke_width: f32,
    #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
    pub text_stroke_color: Option<[u32; 2]>,
    pub text_shadow: Option<&'a ShadowLayer>,
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    pub platform_background: Option<u16>,
    pub background: [u32; 2],
    pub gradient: Option<Gradient>,
    /// One plus the schema colour role of the background and each physical side.
    pub roles: [u8; 5],
    pub borders: [Option<[u32; 2]>; 4],
    /// Accent marks for the background, then each physical side.
    #[cfg(exact_native)]
    pub accent: u8,
    /// Zero for an absent declaration, otherwise one plus the schema enum.
    pub object_fit: u32,
    pub press_haptic: u32,
    #[cfg(any(not(exact_core_product), exact_popover_side, exact_core_dynamic))]
    pub popover_side: u32,
    pub foreground_blur: Option<f32>,
    pub symbol_rendering: u32,
    pub symbol_scale: u8,
    pub symbol_color_rendering_mode: u8,
    pub symbol_variable_value_mode: u8,
    /// One plus the binary32 bits, so an absent declaration differs from zero.
    pub symbol_value: u32,
    pub symbol_replace: bool,
    pub symbol_palette: Option<Palette>,
    pub tint: Option<Tint>,
    pub corners: Corners,
    pub concentric: Concentric,
    pub corners_written: bool,
    pub placeholder: Option<[u32; 2]>,
    pub z_index: Option<i32>,
    pub opacity: Option<f32>,
    pub fill: Option<VectorColor>,
    pub stroke: Option<VectorColor>,
    /// Radius, stroke width, stroke opacity, cx, cy, x, y, rx, ry and dash offset, in field order.
    #[cfg(any(not(exact_core_product), exact_vectors))]
    pub vector_metrics: [f32; 10],
    /// A computed `stroke-dasharray`. The vector catalogue has a literal one.
    #[cfg(any(not(exact_core_product), exact_vectors))]
    pub dashes: Option<Dashes>,
    pub translate: Option<[f32; 2]>,
    pub translate_percent: Option<[f32; 2]>,
    pub translate_z: Option<f32>,
    /// The calculation that gives `translate`, if any.
    #[cfg(exact_translate_math)]
    pub offset: Option<Offset>,
    pub scale: Option<[f32; 2]>,
    pub rotation: Option<Rotation>,
    /// An authored none cancels playback without discarding the latest pose.
    pub skip_transition: [bool; 2],
    #[cfg(not(exact_core_no_std))]
    pub transition: Option<&'a crate::presentation::CssList>,
    /// The duration a mount's layout choice selects, in seconds.
    pub layout_duration: Option<f32>,
    /// The parsed transform and its text, borrowed from the selected declaration.
    #[cfg(any(not(exact_core_product), exact_box_transforms))]
    pub transform_list: Option<&'a BoxList>,
    pub scale_origin: Option<ScaleOrigin>,
    pub color_scheme: Option<u8>,
    pub accent_color: Option<ScopeColor>,
    pub caret_color: Option<ScopeColor>,
    #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
    pub font_smoothing: u32,
    pub glass_tint: Option<[u32; 2]>,
    pub press_opacity: Option<f32>,
    pub press_opacity_to: Option<f32>,
    pub press_scale: Option<f32>,
    pub press_background_color: Option<[u32; 2]>,
    /// One plus the schema colour role that `press_background_color` resolves, or 0.
    pub press_background_role: u8,
    /// The declaration of the control around the node whose press these rows show, where that is
    /// not the node itself. `press_scale` then replaces the node's scale.
    pub press_owner: Option<u32>,
    /// Enter and exit tracks borrow the selected operation, including dynamic choices.
    pub animations: [&'a [AnimEntry]; 2],
    /// When the enter tracks start, as [`session_ms`].
    pub animation_start: Option<u32>,
    pub timeline: TimelineInputs<'a>,
    pub scroll_edge_effect: u16,
    pub scroll_edge_hidden: u8,
    pub cursor: exact_schema::Cursor,
}

impl PaintInputs<'_> {
    pub fn symbol(&self, kind: u32) -> (u32, u32, &[[u32; 3]]) {
        if kind != 2 {
            return (0, 0, &[]);
        }
        let palette = (self.symbol_rendering == exact_schema::SymbolRendering::Palette as u32)
            .then(|| self.symbol_palette.as_deref())
            .flatten()
            .unwrap_or_default();
        // ImageStyle reserves the low two bits for the kernel rendering mode.
        let flags = self.symbol_rendering
            | (u32::from(self.symbol_replace) << 2)
            | (u32::from(self.symbol_scale) << 3)
            | (u32::from(self.symbol_color_rendering_mode) << 7)
            | (u32::from(self.symbol_variable_value_mode) << 5);
        (flags, self.symbol_value, palette)
    }
}

#[derive(Clone, Copy)]
struct Basis<'a> {
    core: &'a CoreSession,
    size: [f32; 2],
    row: &'a TextNode,
}
type Apply = fn(&mut PaintInputs, [u32; 2], [u32; 2], Basis);

/// A product's typed literal and its selected reader.
#[derive(Clone, Copy, Debug)]
pub struct PaintOp {
    pub field: PaintField,
    pub value: PaintValue,
    apply: Apply,
}

impl PartialEq for PaintOp {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.value == other.value
    }
}
impl Eq for PaintOp {}

// A scalar constructor pairs its representation with the one field writer
// selected by the product. Decoding happens without a property switch.
macro_rules! scalar {
    ($name:ident, $field:ident, $value:ident, $decode:expr) => {
        scalar!($name => $name, $field, $value, $decode);
    };
    ($fn:ident => $out:ident, $field:ident, $value:ident, $decode:expr) => {
        pub fn $fn(bits: u32) -> Self {
            Self::new(
                PaintField::$field,
                PaintValue::$value(bits),
                |out, [bits, _], _, _| out.$out = ($decode)(bits),
            )
        }
    };
}

macro_rules! pair {
    ($name:ident, $field:ident, $decode:expr) => {
        pub fn $name(pair: [u32; 2]) -> Self {
            Self::new(
                PaintField::$field,
                PaintValue::Pair(pair),
                |out, pair, _, _| out.$name = ($decode)(pair),
            )
        }
    };
}

/// A percentage of each side of a box, which stays finite.
fn percent_of(size: [f32; 2], percent: f32) -> [f32; 2] {
    size.map(|side| (f64::from(side) * f64::from(percent) / 100.).min(f64::from(f32::MAX)) as f32)
}

macro_rules! corner {
    ($name:ident, $value:ident, $apply:expr) => {
        pub fn $name(i: u8, n: u32) -> Self {
            Self::new(PaintField::Corner(i), PaintValue::$value(n), $apply)
        }
    };
}

macro_rules! paint_color {
    ($name:ident, $field:ident, $color:ident $(, $none:ident)?) => {
        pub fn $name(color: $color) -> Self {
            let (value, apply): (PaintValue, Apply) = match color {
                $($color::$none => (PaintValue::None, |p, _, _, _| {
                    p.$name = Some($color::$none)
                }),)?
                $color::Current => (PaintValue::Current, |p, _, _, _| {
                    p.$name = Some($color::Current)
                }),
                $color::Pair(pair) => (PaintValue::Pair(pair), |p, pair, _, _| {
                    p.$name = Some($color::Pair(pair))
                }),
                $color::Role(role) => (PaintValue::Role(role), |p, v, _, _| {
                    p.$name = Some($color::Role(v[0] as u8))
                }),
            };
            Self::new(PaintField::$field, value, apply)
        }
    };
}

fn optional_float(bits: u32) -> Option<f32> {
    Some(f32::from_bits(bits))
}
fn optional_pair(p: [u32; 2]) -> Option<[f32; 2]> {
    Some(p.map(f32::from_bits))
}

mod paint_op;

enum Op {
    Scalar(Scalar),
    RootScalar(Scalar),
    Shadows(ShadowList),
    Gradient(Option<Gradient>),
    Palette(Palette),
    #[cfg(any(not(exact_core_product), exact_vectors))]
    Dashes(Dashes),
    Anims(AnimList),
    Timeline(Timeline),
    ClearAnims(bool),
    /// The operation of each mode, with each distinct one once.
    #[cfg(exact_theme_modes)]
    Moded {
        by: Box<[u8]>,
        ops: Box<[Op]>,
        /// The declaration, where some of its colours follow a dial.
        #[cfg(exact_dials)]
        dialed: Option<Box<crate::modes::Moded>>,
    },
    #[cfg(any(not(exact_core_product), exact_box_transforms))]
    TransformList(alloc::sync::Arc<crate::paint::BoxList>),
    #[cfg(not(exact_core_no_std))]
    Transition(crate::presentation::CssList),
    #[cfg(not(exact_core_product))]
    InvalidFilter,
    Empty,
}
#[derive(Clone, Copy)]
struct Scalar {
    apply: Apply,
    value: [u32; 2],
    detail: [u32; 2],
}

#[derive(Clone, Copy)]
enum Source {
    Fixed(u32),
    Choice(u16, u32),
    Dynamic(u16),
    Inline(u16, PaintField),
}

// A design edit preserves mounted filter choices, including choices in rows
// that can no longer replay their item or caller scope.
#[cfg(not(exact_core_product))]
#[derive(Default)]
struct PreviewFilters {
    choices: RefCell<BTreeMap<Box<str>, u32>>,
    ops: OpSlab,
}

pub(super) fn translate_kind(ordinal: u16) -> Option<PaintField> {
    use crate::vocab::StyleId;
    match ordinal {
        x if x == StyleId::Translate as u16 => Some(PaintField::Translate),
        x if x == StyleId::TranslatePercent as u16 => Some(PaintField::TranslatePercent),
        x if x == StyleId::TranslateZ as u16 => Some(PaintField::TranslateZ),
        _ => None,
    }
}

/// A computed value that a node keeps in its own properties. The others share
/// one interned operation per value.
pub(super) fn inline_kind(ordinal: u16) -> Option<PaintField> {
    if ordinal == crate::vocab::StyleId::Scale as u16 {
        Some(PaintField::Scale)
    } else if ordinal == crate::vocab::StyleId::AnimationStartTime as u16 {
        Some(PaintField::AnimationStart)
    } else {
        translate_kind(ordinal)
    }
}

impl Op {
    fn from(declaration: Declaration) -> Option<Self> {
        use {PaintField as F, PaintValue as V};
        match declaration {
            Declaration::Paint(op) => {
                let mut detail = match op.field {
                    #[cfg(any(not(exact_core_product), exact_vectors))]
                    F::VectorMetric(i) if i < 10 => [u32::from(i), 0],
                    F::Border(i) | F::Corner(i) if i < 4 => [u32::from(i), 0],
                    F::VectorMetric(_)
                    | F::Border(_)
                    | F::Corner(_)
                    | F::SymbolPalette
                    | F::Shadows
                    | F::Gradient
                    | F::Animation
                    | F::ExitAnimation => return None,
                    _ => [0; 2],
                };
                let value = match op.value {
                    V::None | V::Current => [0; 2],
                    V::Pair(pair) | V::Accent(pair) | V::Math(pair) => pair,
                    V::Rotation([x, y, z], degrees) => {
                        detail = [z, degrees];
                        [x, y]
                    }
                    V::Origin(pair, percent) => {
                        detail[0] = percent.into();
                        pair
                    }
                    V::Role(id) | V::AccentRole(id) => {
                        detail[0] += u32::from(matches!(op.field, F::Border(_)));
                        [id.into(), 0]
                    }
                    #[cfg(any(not(exact_core_product), exact_platform_paint))]
                    V::Platform(key, pair) => {
                        detail[0] = key.into();
                        pair
                    }
                    V::RolePair(role, pair) => {
                        detail[0] = role.into();
                        pair
                    }
                    V::Display(radius) => {
                        detail = [radius.least, radius.without];
                        [radius.by, radius.plus]
                    }
                    V::Index(z) => [z.unwrap_or_default() as u32, z.is_some().into()],
                    V::Opacity(n)
                    | V::Fit(n)
                    | V::Em(n)
                    | V::Rem(n)
                    | V::Points(n)
                    | V::Percent(n)
                    | V::Concentric(n) => [n, 0],
                };
                let scalar = Scalar {
                    apply: op.apply,
                    value,
                    detail,
                };
                Some(if matches!(op.value, V::Rem(_)) {
                    Self::RootScalar(scalar)
                } else {
                    Self::Scalar(scalar)
                })
            }
            Declaration::Palette(p) => Some(Self::Palette(p)),
            #[cfg(any(not(exact_core_product), exact_vectors))]
            Declaration::Dashes(d) => Some(Self::Dashes(d)),
            Declaration::Gradient(g) => Some(Self::Gradient(g)),
            Declaration::Shadows(s) => Some(Self::Shadows(s)),
            #[cfg(any(not(exact_core_product), exact_box_transforms))]
            Declaration::TransformList(text) => Some(Self::TransformList(text)),
            #[cfg(not(exact_core_no_std))]
            Declaration::Transition(list) => Some(Self::Transition(list)),
            Declaration::Timeline(t) => Some(Self::Timeline(t)),
            Declaration::KeyframeAnims(a) => Some(Self::Anims(a)),
            Declaration::EmptyAnim(is_exit) => Some(Self::ClearAnims(is_exit)),
            Declaration::EmptyShadow | Declaration::Clear => Some(Self::Empty),
            #[cfg(exact_theme_modes)]
            Declaration::Moded(moded) => {
                #[cfg(exact_dials)]
                let dialed = (!moded.dials.is_empty()).then(|| moded.clone());
                let ops = Vec::from(moded.values).into_iter().map(Self::from);
                Some(Self::Moded {
                    by: moded.by,
                    ops: ops.collect::<Option<_>>()?,
                    #[cfg(exact_dials)]
                    dialed,
                })
            }
            Declaration::PlaceholderColour(value) => Some(Self::Scalar(Scalar {
                apply: |out, pair, _, _| out.placeholder = Some(pair),
                detail: [0; 2],
                value,
            })),
            _ => None,
        }
    }
}

const PAGE_SIZE: usize = 256;
// Nodes can share a binding range. The number of resolved sources is bounded
// by the 24-bit node count times the number of distinct style ordinals.
const LENGTH_SHIFT: u32 = 48;
const START_MASK: u64 = (1 << LENGTH_SHIFT) - 1;

type OpChunk = OnceCell<Box<[OnceCell<Op>]>>;

/// Readers can hold references while another declaration adds operations.
/// Chunks double from eight slots and cover every u32 choice index.
#[derive(Default)]
struct OpSlab {
    chunks: OnceCell<Box<[OpChunk; 30]>>,
    len: Cell<u32>,
    #[cfg(exact_dials)]
    dials: RefCell<dialed::Filled>,
}

impl OpSlab {
    #[inline]
    fn loc(index: u32) -> (usize, usize) {
        let pos = u64::from(index) + 8;
        let chunk = (pos.ilog2() - 3) as usize;
        (chunk, (pos - (8 << chunk)) as usize)
    }

    #[cfg_attr(not(exact_dials), allow(unused_mut))]
    fn push(&self, mut op: Op) -> Option<u32> {
        let index = self.len.get();
        #[cfg(exact_dials)]
        self.dials.borrow_mut().hold(index, &mut op);
        let (chunk, slot) = Self::loc(index);
        let chunks = self.chunks.get_or_init(Default::default);
        let slots =
            chunks[chunk].get_or_init(|| (0..(8usize << chunk)).map(|_| OnceCell::new()).collect());
        slots[slot].set(op).ok()?;
        self.len.set(index.checked_add(1)?);
        Some(index)
    }

    #[inline]
    fn get(&self, index: u32) -> Option<&Op> {
        let (chunk, slot) = Self::loc(index);
        self.chunks.get()?[chunk].get()?[slot].get()
    }
}

type BindingKey = (u16, bool, u32, u32);
type BodyReads = BTreeMap<BindingKey, Option<bool>>;

fn binding_key(b: &BindingsRow) -> BindingKey {
    (b.id, b.written, b.expr.offset, b.expr.len)
}

#[derive(Default)]
struct PaintCache {
    /// Zero marks an unvisited declaration and one marks an empty row.
    pages: Vec<Option<Box<[u64; PAGE_SIZE]>>>,
    sources: Vec<Source>,
    winners: Vec<(u16, Source)>,
    resolved: BTreeMap<BindingKey, Option<Source>>,
    choices: Vec<Choices>,
    keys: Keys,
    dynamic_bindings: BTreeMap<(u32, u16), BindingsRow>,
    dynamic_scalars: BTreeMap<(u16, bool, Option<u64>), u32>,
    dynamic_strings: BTreeMap<(u16, bool), BTreeMap<Box<str>, u32>>,
}

impl PaintCache {
    fn tag(&self, id: u32) -> u64 {
        self.pages
            .get(id as usize / PAGE_SIZE)
            .and_then(Option::as_deref)
            .map_or(0, |p| p[id as usize % PAGE_SIZE])
    }

    fn slice(&self, tag: u64) -> Option<&[Source]> {
        (tag >= 2).then(|| {
            let start = (tag & START_MASK) as usize;
            &self.sources[start..start + (tag >> LENGTH_SHIFT) as usize]
        })
    }

    fn choice_for(&self, tag: u64, ordinal: u16) -> Option<&Choices> {
        self.slice(tag)?.iter().find_map(|s| match *s {
            Source::Choice(field, at) if field == ordinal => self.choices.get(at as usize),
            _ => None,
        })
    }
}

// After the macros that its reads use.
#[cfg(exact_dials)]
mod dialed;
#[cfg(exact_dials)]
pub(crate) use dialed::may_follow;
mod rows;

pub struct PaintRows {
    pub(crate) link_body: Option<fn(&PaintRows, &Plan, &mut CoreSession, &[NodesId])>,
    parse: StyleLink,
    metric: Option<(MetricLink, crate::StyleColumn)>,
    scoped: bool,
    has_corner: bool,
    mounted: bool,
    dynamic: bool,
    /// The name of the design's accent, where the engine resolves that role.
    #[cfg(exact_accent_roles)]
    pub(crate) accent: Option<exact_plan::StrId>,
    ops: OpSlab,
    dynamic_ops: OpSlab,
    #[cfg(not(exact_core_product))]
    filters: OnceCell<Box<PreviewFilters>>,
    cache: RefCell<PaintCache>,
    prepare_node: fn(&PaintRows, &Plan, &mut PaintCache, u32) -> u64,
    reads_body_cold: fn(&PaintRows, &Plan, u32, &mut BodyReads) -> bool,
    read: for<'a> fn(&'a PaintRows, &Plan, u32, Basis) -> Option<PaintInputs<'a>>,
}
pub type MetricLink = fn(&Plan, &BindingsRow, &Value, crate::StyleColumn) -> Option<Declaration>;

pub struct PaintUnit {
    pub prepare:
        fn(&Plan, StyleLink, Option<MetricLink>, Option<crate::StyleColumn>) -> Option<PaintRows>,
    #[cfg(not(exact_core_no_std))]
    pub(crate) rotation: Option<&'static crate::presentation::RotationChecks>,
    #[cfg(not(exact_core_no_std))]
    pub(crate) scale_origin: Option<fn(&Plan, &exact_plan::NodesRow, &BindingsRow) -> bool>,
    pub(crate) filter: Option<&'static crate::sites::FilterChecks>,
    pub(crate) bind: Option<crate::computed::Bind>,
    #[cfg(exact_accent_roles)]
    pub(crate) accents: Option<AccentPairs>,
}

pub(crate) fn filter_calls(p: &Plan, b: &BindingsRow) -> bool {
    exact_plan::bytecode::input_instructions(p, &p.code_at(b.expr))
        .any(|step| step.is_ok_and(|s| s.op == exact_plan::Opcode::Call))
}

/// A visible call already selects the guard. Otherwise a derive or an
/// instance initializer can hide one, so the product needs the input walk.
pub fn direct_filter_calls(p: &Plan, b: &BindingsRow) -> Option<bool> {
    use exact_plan::Opcode;
    let mut direct = true;
    for step in crate::code::Scan::instructions(&p.code_at(b.expr)) {
        match step.op {
            Opcode::Call => return Some(true),
            Opcode::LoadDerive => direct = false,
            Opcode::LoadSlot if p.slots[step.args[0] as usize].owner.is_some() => direct = false,
            _ => {}
        }
    }
    direct.then_some(false)
}

pub const FIXED: PaintUnit = fixed_with::<0>();
pub const BOUND: PaintUnit = bound_with::<0>();
/// Local to the paint selection. Only a product with this match reads its arms at mount.
pub const OPTIONAL_SCHEME: u32 = 1;
/// Local to the paint selection. Only a product with a [`crate::pressed_look`] reads one at mount.
pub const PRESSED_CHILDREN: u32 = 2;
/// [`FIXED`] for a plan that declares the rows with no unit `ROWS` names
/// ([`crate::unread_rows`]): the walk passes each by.
pub const fn fixed_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<false, false, ROWS>,
        #[cfg(not(exact_core_no_std))]
        rotation: None,
        #[cfg(not(exact_core_no_std))]
        scale_origin: None,
        filter: None,
        bind: None,
        #[cfg(exact_accent_roles)]
        accents: None,
    }
}
/// [`BOUND`] for a plan that declares the rows with no unit `ROWS` names.
pub const fn bound_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<true, false, ROWS>,
        bind: Some(bind::<ROWS, false, false>),
        ..FIXED
    }
}
/// [`BOUND`] with open dynamic paint parsing for the dynamic loader.
pub const fn dynamic_bound_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<true, true, ROWS>,
        bind: Some(bind::<ROWS, true, true>),
        ..FIXED
    }
}

/// Product preflight uses the loader's colour and scalar readers, but a filter
/// must have a finite paint table before the archive can select its presenter.
pub const fn loader_with<const ROWS: u32, const PREVIEW: bool>() -> PaintUnit {
    PaintUnit {
        bind: Some(bind::<ROWS, true, PREVIEW>),
        ..dynamic_bound_with::<ROWS>()
    }
    .filter_checks::<true, true, true>()
}

fn corner_index(ordinal: u16) -> Option<usize> {
    use crate::vocab::StyleId as S;
    [
        S::BorderRadiusTopLeft as u16,
        S::BorderRadiusTopRight as u16,
        S::BorderRadiusBottomRight as u16,
        S::BorderRadiusBottomLeft as u16,
    ]
    .iter()
    .position(|&s| s == ordinal)
}

fn may_read_body(p: &Plan, b: BindingsRow) -> bool {
    let has_rem = |s: &str| {
        s.as_bytes()
            .windows(3)
            .any(|w| w.eq_ignore_ascii_case(b"rem"))
    };
    corner_index(b.id).is_some()
        && match crate::code::Scan::scalar(&p.code_at(b.expr)) {
            None => true,
            Some(crate::code::Value::Str(id)) => {
                let s = p.str(id);
                has_rem(crate::theme::any_token(p, s).unwrap_or(s))
            }
            Some(_) => false,
        }
}

fn parse_literal_op(rows: &PaintRows, p: &Plan, b: &BindingsRow, v: &Value) -> Option<Op> {
    let token = literal_token(p, v);
    #[cfg(exact_accent_roles)]
    let token = token.filter(|row| rows.accent != Some(row.name));
    literal_declaration(p, v, token, |value| {
        rows.metric
            .and_then(|(m, col)| m(p, b, value, col))
            .or_else(|| (rows.parse)(p, b, value))
    })
    .and_then(Op::from)
}

/// The token that a literal names, unless its value follows the mode.
fn literal_token<'p>(p: &'p Plan, v: &Value) -> Option<&'p exact_plan::ThemeRow> {
    let token = v
        .as_str()
        .and_then(|s| crate::theme::entry(p, s))
        .filter(|row| row.kind != 2);
    #[cfg(exact_theme_modes)]
    let token = token.filter(|row| !crate::modes::follows(p, row));
    token
}

/// What `parse` answers for the value of `token`, or for `v` without one.
fn literal_declaration(
    p: &Plan,
    v: &Value,
    token: Option<&exact_plan::ThemeRow>,
    parse: impl Fn(&Value) -> Option<Declaration>,
) -> Option<Declaration> {
    // A replacement plan can give a token a different linked hex value.
    // Only fall back to the name when the product has no alias for its CSS.
    let resolved = token.map(|row| Value::str(p.str(row.value)));
    let value = resolved.as_ref().unwrap_or(v);
    parse(value).or_else(|| token.filter(|r| r.kind == 0).and_then(|_| parse(v)))
}

fn reads_body_cold<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    rows: &PaintRows,
    p: &Plan,
    id: u32,
    cold: &mut BodyReads,
) -> bool {
    let mut corner = [false; 4];
    for b in p.node(NodesId(id)).bindings.iter().map(|i| p.binding(i)) {
        let Some(index) = corner_index(b.id).filter(|_| is_paint_style::<ROWS>(b)) else {
            continue;
        };
        let reads = cold.entry(binding_key(&b)).or_insert_with(|| {
            if let Some(value) = crate::literal_value(p, &b) {
                return parse_literal_op(rows, p, &b, &value)
                    .map(|op| matches!(op, Op::RootScalar(_)));
            }
            if !BOUND {
                return None;
            }
            if let Some(forms) = crate::guarded_forms::<ROWS>(p, &b, rows.parse) {
                return forms.into_iter().try_fold(false, |reads, (_, decl)| {
                    Op::from(decl).map(|op| reads || matches!(op, Op::RootScalar(_)))
                });
            }
            (DYNAMIC && dynamic_paint::<ROWS>(p, &b)).then_some(true)
        });
        if let Some(reads) = *reads {
            corner[index] = reads;
        }
    }
    corner.into_iter().any(identity)
}

fn is_paint_style<const ROWS: u32>(b: BindingsRow) -> bool {
    use crate::support::{binding, unread_style, Lower};
    b.kind == BindingKind::Style
        && !crate::support::browser_only(&b)
        && !unread_style::<ROWS>(b.id)
        && !matches!(binding(b.kind, b.id), Some(Lower::Style(_)))
}

fn read<'a, const BOUND: bool, const DYNAMIC: bool>(
    rows: &'a PaintRows,
    plan: &Plan,
    declaration: u32,
    basis: Basis,
) -> Option<PaintInputs<'a>> {
    let tag = rows.ensure(plan, declaration);
    let cache = rows.cache.borrow();
    let entries = cache.slice(tag)?;
    let work = basis.core.table_work();
    let props = &basis.row.properties;
    work.count(|c| c.entries_compared += 1);
    let mut out = PaintInputs::default();
    for &source in entries {
        work.count(|c| c.entries_compared += 1);
        let op = match source {
            Source::Fixed(i) => rows.ops.get(i)?,
            Source::Choice(o, at) if BOUND => {
                let mut ops = cache.choices[at as usize].ops.clone();
                let Some(index) = props.style_choice(o).and_then(|i| ops.nth(i as usize)) else {
                    continue;
                };
                rows.ops.get(index)?
            }
            Source::Dynamic(o) if DYNAMIC && o == crate::vocab::StyleId::SymbolValue as u16 => {
                out.symbol_value = props.style_choice(o).unwrap_or_default();
                continue;
            }
            Source::Inline(o, PaintField::AnimationStart) if DYNAMIC => {
                out.animation_start = props.style_choice(o);
                continue;
            }
            Source::Dynamic(o) if DYNAMIC && o == crate::vocab::StyleId::Rotate as u16 => {
                out.rotation = props
                    .style_choice(o)
                    .map(|bits| Rotation::Axis(IDENTITY_ROTATION.0, f32::from_bits(bits)));
                continue;
            }
            #[cfg(not(exact_core_product))]
            Source::Dynamic(o) if BOUND && o == crate::vocab::StyleId::Filter as u16 => {
                let Some(index) = props.style_choice(o) else {
                    continue;
                };
                out.foreground_blur = None;
                out.drop_shadows = &[];
                let Some(op) = rows.filters.get().and_then(|f| f.ops.get(index)) else {
                    continue;
                };
                op
            }
            Source::Dynamic(o) if BOUND => {
                let Some(op) = props.style_choice(o).and_then(|i| rows.dynamic_ops.get(i)) else {
                    continue;
                };
                op
            }
            Source::Inline(o, PaintField::TranslateZ) if BOUND => {
                if let Some(bits) = props.style_choice(o) {
                    out.translate_z = Some(f32::from_bits(bits));
                }
                continue;
            }
            Source::Inline(o, kind) if BOUND => {
                if let Some(v) = props.style_choice_pair(o).map(|p| p.map(f32::from_bits)) {
                    match kind {
                        PaintField::Translate => out.translate = Some(v),
                        PaintField::Scale => out.scale = Some(v),
                        _ => out.translate_percent = Some(v),
                    }
                }
                continue;
            }
            _ => unreachable!("fixed paint contains only literals"),
        };
        #[cfg(exact_theme_modes)]
        let op = match op {
            Op::Moded { by, ops, .. } => {
                let layout = basis.row.layout.as_ref();
                let mode = layout.map_or(basis.core.modes().window, |layout| layout.mode);
                ops.get(usize::from(*by.get(usize::from(mode))?))?
            }
            op => op,
        };
        match op {
            Op::Scalar(op) | Op::RootScalar(op) => (op.apply)(&mut out, op.value, op.detail, basis),
            Op::Palette(p) => out.symbol_palette = Some(p.clone()),
            #[cfg(any(not(exact_core_product), exact_vectors))]
            Op::Dashes(d) => out.dashes = Some(d.clone()),
            Op::Gradient(g) => out.gradient = g.clone(),
            Op::Shadows(s) => (s.read)(s, &mut out),
            #[cfg(any(not(exact_core_product), exact_box_transforms))]
            Op::TransformList(list) => out.transform_list = Some(list),
            #[cfg(not(exact_core_no_std))]
            Op::Transition(list) => out.transition = Some(list),
            Op::Timeline(t) => t.apply(&mut out.timeline),
            Op::Anims(a) => out.animations[usize::from(a.is_exit())] = a.entries(),
            Op::ClearAnims(exit) => out.animations[usize::from(*exit)] = &[],
            #[cfg(not(exact_core_product))]
            Op::InvalidFilter => return None,
            #[cfg(exact_theme_modes)]
            Op::Moded { .. } => return None,
            Op::Empty => {}
        }
    }
    #[cfg(exact_visibility_keyframes)]
    {
        const START: u16 = crate::vocab::StyleId::AnimationStartTime as u16;
        // A start that the app chooses leaves the number of its choice there, not a time.
        let chosen = |s: &Source| matches!(s, Source::Choice(START, _));
        if !out.animations[0].is_empty()
            && out.animation_start.is_none()
            && !entries.iter().any(chosen)
        {
            out.animation_start = props.style_choice(START);
        }
    }
    Some(out)
}

type Literal<'a> = exact_core::style_ir::literal::Literal<'a>;

#[path = "paint_choices.rs"]
mod choice;
pub use choice::optional_scheme;
use choice::{Choices, DynamicChoice, Keys};

fn bind<const ROWS: u32, const DYNAMIC: bool, const OPEN_FILTERS: bool>(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<crate::Mounted<'_>>,
) -> Option<Box<dyn crate::BoundStyle>> {
    use crate::{vocab::StyleId, BindingKey};
    let mut keys = Keys::default();
    if let Some((range, _)) = keys.add::<ROWS>(p, b, parse, true, 0) {
        Some(Box::new((keys, range)))
    } else if DYNAMIC
        && (OPEN_FILTERS || !b.is_style(StyleId::Filter))
        && dynamic_paint::<ROWS>(p, b)
    {
        Some(Box::new(DynamicChoice(*b)))
    } else {
        None
    }
}

fn dynamic_paint<const ROWS: u32>(p: &Plan, b: &BindingsRow) -> bool {
    use crate::support::Lower::{Paint, PlaceholderColour};
    use crate::{vocab::StyleId, BindingKey};
    // A build tool admits AppKit plans from a table that calls these metadata.
    (b.is_style(StyleId::Cursor)
        || b.is_style(StyleId::FontSmoothing)
        || matches!(
            crate::support::binding(b.kind, b.id),
            Some(Paint(_) | PlaceholderColour)
        ))
        // A field can name a paint that only the runtime reader handles.
        // Keep that reader when preparing the projected alternatives failed.
        && crate::code::style_values::<ROWS, false>(p, b, |_| Some(())).is_none()
}

fn prepare_node<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    rows: &PaintRows,
    p: &Plan,
    cache: &mut PaintCache,
    i: u32,
) -> u64 {
    let node = p.node(NodesId(i));
    let linked = cfg!(any(not(exact_core_product), exact_core_dynamic));
    let pressed = (linked || ROWS & PRESSED_CHILDREN != 0)
        .then(|| crate::pressed_look(p, NodesId(i)))
        .flatten()
        .and_then(|look| Some((look, p.look_owner()(look)?)));
    if node.bindings.is_empty() && pressed.is_none() {
        return 1;
    }
    let look = pressed.iter().flat_map(|(look, _)| look.bindings.iter());
    let look = look.filter_map(|id| crate::pressed_row(p.binding(id)));
    let rows_of_node = node_bindings(p, &node).chain(look);
    let winners = &mut cache.winners;
    for b in rows_of_node.filter(|&b| is_paint_style::<ROWS>(b)) {
        let key = binding_key(&b);
        // A fixed transition list supersedes earlier choices in the declaration's policy.
        if b.id == crate::vocab::StyleId::Transition as u16
            && crate::code::Scan::scalar(&p.code_at(b.expr)).is_some()
        {
            winners.retain(|(id, _)| *id != b.id);
            continue;
        }
        let source = cache.resolved.entry(key).or_insert_with(|| {
            if let Some(v) = crate::literal_value(p, &b) {
                return rows
                    .ops
                    .push(parse_literal_op(rows, p, &b, &v)?)
                    .map(Source::Fixed);
            }
            if !BOUND {
                return None;
            }
            // The session clock looks up a panel's timing by the same choice
            // as the layer, including in a plan without repeated rows.
            let index = rows.mounted
                || cfg!(exact_visibility_motion) && crate::visibility::timed_binding(p, &b);
            if let Some((choices, ops)) =
                cache
                    .keys
                    .add::<ROWS>(p, &b, rows.parse, index, rows.ops.len.get())
            {
                for op in ops {
                    rows.ops.push(op)?;
                }
                let at = u32::try_from(cache.choices.len()).ok()?;
                cache.choices.push(choices);
                return Some(Source::Choice(b.id, at));
            }
            (DYNAMIC && dynamic_paint::<ROWS>(p, &b)).then(|| match inline_kind(b.id) {
                Some(kind) => Source::Inline(b.id, kind),
                None => Source::Dynamic(b.id),
            })
        });
        if let Some(source) = *source {
            if matches!(source, Source::Dynamic(_) | Source::Inline(..)) {
                cache.dynamic_bindings.insert((i, b.id), b);
            }
            match winners.binary_search_by_key(&b.id, |e| e.0) {
                Ok(at) => winners[at].1 = source,
                Err(at) => winners.insert(at, (b.id, source)),
            }
        }
    }
    if let Some((_, owner)) = pressed {
        let op = Op::Scalar(Scalar {
            apply: |out, [owner, _], _, _| out.press_owner = Some(owner),
            value: [owner.0, 0],
            detail: [0; 2],
        });
        winners.extend(rows.ops.push(op).map(|at| (u16::MAX, Source::Fixed(at))));
    }
    winners.retain(|(_, s)| match s {
        Source::Fixed(i) => !matches!(rows.ops.get(*i), Some(Op::Empty | Op::ClearAnims(_))),
        _ => true,
    });
    let len = winners.len();
    if len == 0 {
        return 1;
    }
    let start = cache.sources.len();
    cache.sources.extend(winners.drain(..).map(|(_, s)| s));
    ((len as u64) << LENGTH_SHIFT) | start as u64
}

/// Each declaration resolves its winning paint operands lazily on first read and shares
/// constants and choice tables across repeated mounts.
fn prepare<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    p: &Plan,
    parse: StyleLink,
    metric: Option<MetricLink>,
    column: Option<crate::StyleColumn>,
) -> Option<PaintRows> {
    use crate::vocab::StyleId;
    let (mut has_paint, mut scoped, mut has_corner) = (false, false, false);
    for b in p
        .bindings
        .unique_iter()
        .filter(|&b| is_paint_style::<ROWS>(b))
    {
        has_paint = true;
        scoped |= b.id == StyleId::ColorScheme as u16 || b.id == StyleId::AccentColor as u16;
        has_corner = has_corner || may_read_body(p, b);
    }
    has_paint.then(|| PaintRows {
        link_body: (has_corner && ROWS & crate::ROOT_FONT != 0)
            .then_some(PaintRows::link_body_paint),
        parse,
        metric: metric.zip(column),
        scoped,
        has_corner,
        mounted: BOUND && !p.regions.is_empty(),
        dynamic: DYNAMIC,
        #[cfg(exact_accent_roles)]
        accent: None,
        ops: OpSlab::default(),
        dynamic_ops: OpSlab::default(),
        #[cfg(not(exact_core_product))]
        filters: OnceCell::new(),
        cache: Default::default(),
        prepare_node: prepare_node::<BOUND, DYNAMIC, ROWS>,
        reads_body_cold: reads_body_cold::<BOUND, DYNAMIC, ROWS>,
        read: read::<BOUND, DYNAMIC>,
    })
}

/// The core and the fixed operands shared by its mounted rows. A snapshot holds its
/// own bound choices, so reading it can never observe a later edit's operand.
pub struct Reader<'a> {
    pub(crate) geometry: Option<&'a crate::state::geometry::Samples>,
    pub(crate) windows: Option<crate::state::WindowReader<'a>>,
    pub(crate) core: &'a CoreSession,
    pub(crate) plan: &'a Plan,
    pub(crate) paint: Option<&'a PaintRows>,
}
impl core::ops::Deref for Reader<'_> {
    type Target = CoreSession;
    fn deref(&self) -> &Self::Target {
        self.core
    }
}
/// The key of the innermost loop row around `id`, a number as its decimal text.
pub fn loop_key(core: &exact_core::CoreSession, id: SlotId) -> Option<&str> {
    let exact_core::keyed::Scalar::Utf8(path) = core.repeated_row(id)?.key(0)? else {
        return None;
    };
    let rows = exact_core_regions::template::occurrences(path).filter_map(|identity| {
        match identity.split_once(':')? {
            ("s" | "n" | "b", key) => Some(key),
            // A repeated key is numbered: `d1:s:Harbor`.
            (tag, typed) if tag.starts_with('d') => Some(typed.split_once(':')?.1),
            _ => None,
        }
    });
    rows.last()
}

impl<'a> Reader<'a> {
    pub fn has_canvas_colour_scopes(&self) -> bool {
        self.paint.is_some_and(|paint| paint.scoped)
    }

    pub fn list_generation(&self, id: SlotId) -> Option<u32> {
        self.windows?.generation(self.core, id)
    }
    /// The list's outstanding placement request (LLP 1172.002.001).
    pub fn list_request(&self, id: SlotId) -> Option<crate::PlacementRequest> {
        self.windows?.request(id)
    }
    /// Whether the host takes that request's total as it is.
    pub fn list_counts(&self, id: SlotId) -> bool {
        self.windows.is_some_and(|lists| lists.counts(id))
    }
    pub fn section_reorder(&self, declaration: u32) -> bool {
        let id = NodesId(declaration);
        crate::handles(
            self.plan,
            &self.plan.node(id),
            exact_plan::EventKind::Reorderdrop,
        ) && !crate::lists::enabled(self.plan, id)
    }

    /// Whether the list drags its tiles, all of them mounted.
    pub fn tile_reorder(&self, declaration: u32) -> bool {
        crate::lists::TILE_REORDER && crate::lists::is_tile_grid(self.plan, NodesId(declaration))
    }

    /// The innermost string identity, excluding numbered duplicate occurrences.
    pub fn row_string_key(&self, id: SlotId) -> Option<&str> {
        let exact_core::keyed::Scalar::Utf8(path) = self.repeated_row(id)?.key(0)? else {
            return None;
        };
        exact_core_regions::template::occurrences(path)
            .last()?
            .strip_prefix("s:")
    }

    /// See [`crate::lists::lifts_selection`].
    #[cfg(exact_list_selection)]
    pub fn lifts_selection(&self, declaration: u32) -> bool {
        let list = exact_plan::NodesId(declaration);
        crate::lists::lifts_selection(self.plan, &self.plan.node(list))
    }

    /// See [`crate::lists::drops_several`].
    #[cfg(exact_list_selection)]
    pub fn drops_several(&self, declaration: u32) -> bool {
        let list = exact_plan::NodesId(declaration);
        crate::lists::drops_several(self.plan, &self.plan.node(list))
    }

    pub fn list_across(&self, id: SlotId) -> bool {
        self.windows.is_some_and(|w| w.across(id))
    }

    pub fn list_total_count(&self, id: SlotId) -> Option<u32> {
        self.windows?.total_count(id)
    }
    pub fn paint(
        &self,
        declaration: u32,
        row: &TextNode,
        size: [f32; 2],
    ) -> Option<PaintInputs<'a>> {
        let paint = self.paint?;
        let basis = Basis {
            core: self.core,
            size,
            row,
        };
        let input = (paint.read)(paint, self.plan, declaration, basis);
        #[cfg(exact_positions)]
        if let Some(offset) = self.core.position(row.id) {
            let mut input = input?;
            input.translate = Some(offset);
            return Some(input);
        }
        input
    }
}

#[cfg(test)]
#[path = "paint_link_tests.rs"]
mod link_tests;
