//! A plan supplies each subject's compiled rule set. One immutable program can
//! be shared by all instances of a row template.
const INHERITS_COLOR: u16 = 1;
const INHERITS_MODE: u16 = if cfg!(exact_theme_modes) { 1 << 15 } else { 0 };
const INHERITS_INSET_VISIBILITY: u16 = 1 << 12;
// Only an in-flow percentage subscribes. The adjacent bit records the result.
const INHERITS_IMAGE_HEIGHT: u16 = 1 << 13;
const DEFINITE_IMAGE_HEIGHT: u16 = 1 << 14;

mod border;
mod compute;
use crate::SmallSort;
pub use border::BorderPaint;
pub use compute::BorderGrid;
mod controls;
mod face;
mod inline;
mod language;
#[cfg(exact_theme_modes)]
pub(crate) mod modes;
use inline::copy_slice;
pub(crate) use inline::{InlineStyle, SelectorState};
mod presentation;
mod property;
mod tokens;
mod typography;
mod value;
mod wire;
use crate::CoreFault::{self, MalformedStyle};
use alloc::{rc::Rc, sync::Arc, vec::Vec};
pub use face::{TextFace, TITLE_FAMILY};
pub use language::{Language, TEXT_LANGUAGE};
pub use presentation::TextPresentation;
pub use property::StylePropId;
pub use typography::{apply_text_transform, TypographyRows};
use value::font_share;
pub use value::{Align, CalcExpr, Direction, Display, FlexDirection, InsetLength, StyleValue};

/// Whether the distances of SwiftUI's stacks are linked. A product without them says so.
pub const SYSTEM_SPACING: bool = cfg!(all(target_vendor = "apple", not(exact_no_system_spacing)));

/// Whether CSS `order` is linked.
pub const ITEM_ORDER: bool = cfg!(exact_item_order);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleOperand {
    Value(StyleValue),
    Implied(StyleValue),
    Var {
        token: u16,
        fallback: Option<StyleValue>,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selector {
    pub hover: bool,
    pub focus: bool,
    pub last_child: bool,
    pub attribute: Option<(u16, u16)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleRule {
    pub selector: Selector,
    pub specificity: u16,
    pub order: u32,
    pub property: StylePropId,
    pub operand: StyleOperand,
}
impl StyleOperand {
    pub fn binding(value: StyleValue, written: bool) -> Self {
        if written {
            Self::Value(value)
        } else {
            Self::Implied(value)
        }
    }
}
impl StyleRule {
    pub fn initial_content_box() -> Self {
        Self {
            selector: Default::default(),
            specificity: 0,
            order: 0,
            property: StylePropId::BOX_SIZING,
            operand: StyleOperand::Implied(StyleValue::Keyword(0)),
        }
    }
    fn validate(self) -> Result<(), CoreFault> {
        self.property.validate_operand(self.operand)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Input {
    Hover,
    Focus,
    Last,
    Attribute(u16),
}
impl Selector {
    fn inputs(self) -> impl Iterator<Item = Input> {
        [
            self.hover.then_some(Input::Hover),
            self.focus.then_some(Input::Focus),
            self.last_child.then_some(Input::Last),
            self.attribute.map(|a| Input::Attribute(a.0)),
        ]
        .into_iter()
        .flatten()
    }
}
#[derive(Clone, Copy, Debug)]
pub enum StateChange {
    Hover(bool),
    Focus(bool),
    Attribute(u16, Option<u16>),
}
impl StateChange {
    fn into_input(self) -> (Input, Option<u16>) {
        match self {
            Self::Hover(on) => (Input::Hover, on.then_some(1)),
            Self::Focus(on) => (Input::Focus, on.then_some(1)),
            Self::Attribute(k, v) => (Input::Attribute(k), v),
        }
    }
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct StyleIr {
    rules: Vec<StyleRule>,
    // Inverse of rule -> inputs. A non-subscribed event never enters the cascade.
    subscriptions: Vec<(Input, usize)>,
}
impl StyleIr {
    pub fn compile(rules: &[StyleRule]) -> Result<Self, CoreFault> {
        if cfg!(exact_text_root) {
            if !rules.is_empty() && rules != [StyleRule::initial_content_box()] {
                return Err(CoreFault::InvalidPlan);
            }
            return Ok(Self {
                rules: copy_slice(rules)?,
                subscriptions: Vec::new(),
            });
        }
        for rule in rules {
            rule.validate()?;
        }
        let mut sorted = copy_slice(rules)?;
        // Stable declaration order, including ties in a single declaration block.
        sorted.small_sort_by_key(|r| (r.specificity, r.order));
        let mut subscriptions = Vec::new();
        for (i, rule) in sorted.iter().enumerate() {
            for input in rule.selector.inputs() {
                subscriptions.try_reserve(1)?;
                subscriptions.push((input, i));
            }
        }
        subscriptions.small_sort();
        Ok(Self {
            rules: sorted,
            subscriptions,
        })
    }
    fn subscribers(&self, input: Input) -> &[(Input, usize)] {
        let start = self.subscriptions.partition_point(|s| s.0 < input);
        let end = self.subscriptions.partition_point(|s| s.0 <= input);
        &self.subscriptions[start..end]
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyleSite(Option<Rc<StyleIr>>);
impl StyleSite {
    pub fn new(program: StyleIr) -> Self {
        if program.rules.is_empty() {
            Self::default()
        } else {
            Self(Some(Rc::new(program)))
        }
    }
    fn update(
        &self,
        state: &mut SelectorState,
        input: Input,
        value: Option<u16>,
    ) -> Result<bool, CoreFault> {
        let subscribers = self.0.as_ref().map_or(&[][..], |ir| ir.subscribers(input));
        if subscribers.is_empty() {
            state.set(input, value)?;
            return Ok(false);
        }
        let ir = self.0.as_ref().expect("subscribed program");
        let old = state.get(input);
        if !state.set(input, value)? {
            return Ok(false);
        }
        Ok(subscribers.iter().any(|&(_, i)| {
            let selector = ir.rules[i].selector;
            state.matches_with(selector, Some((input, old))) != state.matches(selector)
        }))
    }
    pub(crate) fn event(
        &self,
        state: &mut SelectorState,
        change: StateChange,
    ) -> Result<bool, CoreFault> {
        let (input, value) = change.into_input();
        self.update(state, input, value)
    }
    pub(crate) fn reads_state(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|ir| !ir.subscriptions.is_empty())
    }
    pub(crate) fn ptr_key(&self) -> usize {
        self.0.as_ref().map_or(0, |ir| Rc::as_ptr(ir) as usize)
    }
    pub(crate) fn last(&self, state: &mut SelectorState, last: bool) -> Result<bool, CoreFault> {
        self.update(state, Input::Last, last.then_some(1))
    }
}
/// The session's body font in binary32 points (LLP 1069.000 D3): a root's size, the base of its
/// relative sizes and lengths, and what its descendants inherit. The host reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyFont {
    size: range::Ranged,
    #[cfg(any(test, exact_material_type))]
    material: Option<[u32; named::MATERIAL_SP.len()]>,
}
#[derive(Default)]
pub(crate) struct TokenWork(#[cfg(debug_assertions)] pub core::cell::Cell<u64>);

impl TokenWork {
    #[inline]
    fn visit(&self) {
        #[cfg(debug_assertions)]
        self.0.set(self.0.get() + 1);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tokens(Option<Arc<Vec<(u16, Option<StyleValue>)>>>);

impl core::ops::Deref for Tokens {
    type Target = [(u16, Option<StyleValue>)];
    fn deref(&self) -> &Self::Target {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputedStyle {
    pub text: TextPresentation,
    pub appearance: u8,
    pub limits: [[StyleValue; 2]; 2],
    pub width: StyleValue,
    pub height: StyleValue,
    pub padding: [StyleValue; 4],
    pub margin: [StyleValue; 4],
    pub gap: [StyleValue; 2],
    pub justify: u16,
    pub align_content: u16,
    pub align_self: u16,
    pub overflow: [u16; 2],
    pub border: StyleValue,
    pub border_style: [u8; 4],
    pub overlay_edges: u8,
    pub border_width: [u32; 4],
    /// Literal RGBA or a one-based schema ordinal when the text has role ink.
    pub color: u32,
    pub dark: u32,
    /// The modes in force on the box, packed as [`modes::Modes`] says.
    #[cfg(exact_theme_modes)]
    pub mode: u8,
    /// The token `color` was read from, one-based, or zero for a colour no mode changes.
    #[cfg(exact_theme_modes)]
    pub(crate) ink: u16,
    pub font_size: i32,
    pub direction: Direction,
    pub display: Display,
    pub flex_direction: FlexDirection,
    pub align: Align,
    pub wrap: u16,
    pub border_box: bool,
    pub relative: bool,
    pub position: u8,
    /// Quantized opacity (`255` = `1.0`).
    pub(super) opacity_u8: u8,
    pub insets: [StyleValue; 4],
    pub(crate) shrink_bits: u32,
    pub(crate) grow_bits: u32,
    pub flex_basis: StyleValue,
    written: u64,
    pub(crate) inherits: u16,
    /// Named styles and root-relative lengths read the body even under a fixed font.
    pub(crate) named: bool,
    inset_hidden: bool,
    system_line: named::SystemLine,
    tokens: Tokens,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<ComputedStyle>() <= 384);
impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            limits: [[StyleValue::Auto; 2]; 2],
            width: StyleValue::Auto,
            height: StyleValue::Auto,
            padding: [StyleValue::Length(0); 4],
            margin: [StyleValue::Length(0); 4],
            gap: [StyleValue::Length(0); 2],
            justify: 0,
            align_content: 0,
            align_self: 0,
            overflow: [0; 2],
            border: StyleValue::Length(0),
            border_style: [0; 4],
            border_width: [3.0f32.to_bits(); 4],
            overlay_edges: 0,
            color: 0x000000ff,
            dark: 0,
            #[cfg(exact_theme_modes)]
            mode: 0,
            #[cfg(exact_theme_modes)]
            ink: 0,
            font_size: 16 * 64,
            direction: Direction::Ltr,
            display: Display::Block,
            flex_direction: FlexDirection::Row,
            align: Align::Stretch,
            wrap: 0,
            border_box: true,
            relative: false,
            position: 0,
            opacity_u8: 255,
            insets: [StyleValue::Auto; 4],
            shrink_bits: 1f32.to_bits(),
            grow_bits: 0f32.to_bits(),
            flex_basis: StyleValue::Auto,
            text: Default::default(),
            appearance: 0,
            written: 0,
            inherits: 4095 | INHERITS_MODE,
            named: false,
            inset_hidden: false,
            system_line: Default::default(),
            tokens: Tokens::default(),
        }
    }
}
const INSETS_READ: StylePropId = StylePropId(0x7fff);
const GRID_REM: StylePropId = StylePropId(0x7ffe);

pub const ANDROID_IMAGE_SIZES: bool =
    cfg!(exact_android_image_sizes) || cfg!(all(exact_android_canvas, not(target_os = "android")));

impl ComputedStyle {
    pub(crate) fn inset_readers(&self) -> u8 {
        match self.extension(INSETS_READ) {
            Some(StyleValue::Keyword(mask)) => mask as u8,
            _ => 0,
        }
    }
    /// Only these edges can depend on the nearest controller at layout time.
    pub fn reads_controller_margins(&self) -> bool {
        use StyleValue::{ControllerMargin, ControllerPadding};
        matches!(self.margin[0], ControllerMargin(_))
            || matches!(self.margin[1], ControllerMargin(_))
            || matches!(self.margin[3], ControllerMargin(_))
            || matches!(self.padding[0], ControllerMargin(_))
            || matches!(self.padding[1], ControllerPadding(..))
            || matches!(self.padding[3], ControllerPadding(..))
    }
    /// Whether a side widens to the readable margin of the list around this box.
    pub fn reads_list_margins(&self) -> bool {
        [1, 3].into_iter().any(|side| {
            [self.padding[side], self.margin[side]]
                .iter()
                .any(|v| matches!(v, StyleValue::ReadableInset(_)))
        })
    }
    /// Padding that uses its own edge's window inset, in layout units.
    pub fn window_inset_padding(&self) -> [Option<i32>; 4] {
        let Some(StyleValue::Keyword(mask)) = self.extension(INSETS_READ) else {
            return [None; 4];
        };
        core::array::from_fn(|edge| match self.padding[edge] {
            StyleValue::Length(units) if mask & (1 << (8 + edge)) != 0 => Some(units),
            _ => None,
        })
    }

    pub fn layout_border(&self) -> [f32; 4] {
        self.border_widths(self.overlay_edges)
    }

    pub fn painted_border(&self) -> [f32; 4] {
        self.border_widths(0)
    }

    fn border_widths(&self, excluded: u8) -> [f32; 4] {
        core::array::from_fn(|i| {
            if self.border_style[i] >= 2 && excluded & (1 << i) == 0 {
                f32::from_bits(self.border_width[i])
            } else {
                0.
            }
        })
    }
    /// The border a host paints, resolved as a paint is built from it: each painted side's
    /// width and its light and dark colour. A side in the current colour takes the box's
    /// colour, or its pair, where a concrete colour was resolved (authored or implied, e.g.
    /// `<hr>`'s implied `-exact-separator` resolved to a literal light/dark pair), and is a
    /// role otherwise; an inset side takes its shade, which is the same whatever the box's colour.
    pub fn border_paint(&self) -> BorderPaint {
        let mut paint = BorderPaint::default();
        for (i, w) in self.painted_border().into_iter().enumerate() {
            if w == 0. {
                continue;
            }
            paint.widths[i] = w.to_bits();
            if self.border_style[i] == 3 {
                paint.colours[i] = named::INSET_SHADES[i];
            } else if !self.text.role_ink() && (self.text.colour() || self.text.paired_ink()) {
                let [light, dark] = self.text.ink(self.color, self.dark);
                paint.colours[i] = (light, dark);
            } else {
                paint.roles |= 1 << i;
            }
        }
        paint
    }
    /// Take a size the box computed, whatever computed it: the range answers each
    /// ([`range::font_size`]), and a size outside it refuses the turn where it is made.
    fn set_font(&mut self, points: f64) -> Result<(), CoreFault> {
        let size = range::font_size(points)?;
        self.system_line = Default::default();
        #[cfg(exact_font_leading)]
        {
            self.text.start.source &= 1;
        }
        self.font_size = size.units;
        self.text.presence |= 1;
        self.text.precise_size = size.precise;
        Ok(())
    }
    /// Take a size computed in binary32: a named style's at the body, or an `em`'s.
    fn set_font_points(&mut self, size: f32) -> Result<(), CoreFault> {
        self.set_font(f64::from(size))
    }
    pub fn shrink(&self) -> f32 {
        f32::from_bits(self.shrink_bits)
    }
    pub fn grow(&self) -> f32 {
        f32::from_bits(self.grow_bits)
    }
    pub fn written(&self, property: StylePropId) -> bool {
        (1..=64).contains(&property.0) && self.written & (1 << (property.0 - 1)) != 0
    }
    /// The bits of [`Self::written`] for the properties whose authored-vs-implied presence
    /// changes default box sizing or scroll overflow even when their computed value equals the
    /// initial value.
    const fn layout_written_bits() -> u64 {
        (1 << (StylePropId::WIDTH.0 - 1))
            | (1 << (StylePropId::HEIGHT.0 - 1))
            | (1 << (StylePropId::MIN_WIDTH.0 - 1))
            | (1 << (StylePropId::MAX_WIDTH.0 - 1))
            | (1 << (StylePropId::DISPLAY.0 - 1))
            | (1 << (StylePropId::ALIGN.0 - 1))
            | (1 << (StylePropId::BOX_SIZING.0 - 1))
            | (1 << (StylePropId::OVERFLOW_X.0 - 1))
            | (1 << (StylePropId::OVERFLOW_Y.0 - 1))
            | (1 << (StylePropId::PADDING.0 - 1))
            | (1 << (StylePropId::PAD_TOP.0 - 1))
            | (1 << (StylePropId::PAD_RIGHT.0 - 1))
            | (1 << (StylePropId::PAD_BOTTOM.0 - 1))
            | (1 << (StylePropId::PAD_LEFT.0 - 1))
            | (1 << (StylePropId::MARGIN_TOP.0 - 1))
            | (1 << (StylePropId::MARGIN_RIGHT.0 - 1))
            | (1 << (StylePropId::MARGIN_BOTTOM.0 - 1))
            | (1 << (StylePropId::MARGIN_LEFT.0 - 1))
            | if cfg!(exact_button_metrics) {
                (1 << (StylePropId::GAP.0 - 1))
                    | (1 << (StylePropId::ROW_GAP.0 - 1))
                    | (1 << (StylePropId::COLUMN_GAP.0 - 1))
                    | (1 << (StylePropId::TEXT_ALIGN.0 - 1))
                    | (1 << (StylePropId::FONT_SIZE.0 - 1))
                    | (1 << (StylePropId::WEIGHT.0 - 1))
                    | (1 << (StylePropId::LINE_HEIGHT.0 - 1))
                    | (1 << (StylePropId::FONT_STYLE.0 - 1))
                    | (1 << (StylePropId::FONT_VARIANT_NUMERIC.0 - 1))
                    | (1 << (StylePropId::FONT_FAMILY.0 - 1))
                    | (1 << (StylePropId::LETTER_SPACING.0 - 1))
                    | (1 << (StylePropId::WHITE_SPACE.0 - 1))
                    | (1 << (StylePropId::LINE_CLAMP.0 - 1))
            } else if crate::layout_seam::BUTTON_SUBTITLES {
                1 << (StylePropId::FONT_SIZE.0 - 1)
            } else {
                0
            }
            | if cfg!(any(
                target_os = "ios",
                exact_host_appkit,
                not(exact_core_product)
            )) {
                // A native button asks which of its title's styles writes them.
                (1 << (StylePropId::WHITE_SPACE.0 - 1)) | (1 << (StylePropId::LINE_CLAMP.0 - 1))
            } else {
                0
            }
            | if cfg!(exact_host_appkit) {
                // An AppKit button asks whether its title's font is the author's.
                (1 << (StylePropId::FONT_SIZE.0 - 1))
                    | (1 << (StylePropId::WEIGHT.0 - 1))
                    | (1 << (StylePropId::FONT_STYLE.0 - 1))
                    | (1 << (StylePropId::FONT_FAMILY.0 - 1))
            } else {
                0
            }
    }
    /// [`Self::written`] for code that lays out by the answer: an edit reaches layout only where
    /// [`Self::layout_equal`] compares the property too, which a debug build checks.
    pub fn authored(&self, property: StylePropId) -> bool {
        debug_assert!(
            (1..=64).contains(&property.0)
                && Self::layout_written_bits() & (1 << (property.0 - 1)) != 0,
            "add {property:?} to `layout_written_bits`: layout reads whether it is written"
        );
        self.written(property)
    }
    pub(crate) fn layout_equal(&self, other: &Self) -> bool {
        let changed = self.written ^ other.written;
        changed & const { Self::layout_written_bits() } == 0
            && self.limits == other.limits
            && self.width == other.width
            && self.height == other.height
            && (!ANDROID_IMAGE_SIZES || self.has_image_height() == other.has_image_height())
            && self.padding == other.padding
            && self.margin == other.margin
            && self.justify == other.justify
            && self.overflow == other.overflow
            && self.align_self == other.align_self
            && self.align_content == other.align_content
            && self.gap == other.gap
            && self.border_style == other.border_style
            && self.overlay_edges == other.overlay_edges
            && self.border_width == other.border_width
            && self.border == other.border
            && self.display == other.display
            && self.font_size == other.font_size
            && self.text.precise_size == other.text.precise_size
            // Calculations and native controls read the reader's size below this limit.
            && self.text_limit() == other.text_limit()
            && self.system_line == other.system_line
            && self.text.weight == other.text.weight
            && self.text.face == other.text.face
            && self.text.start == other.text.start
            && self.text.alignment == other.text.alignment
            && self.direction == other.direction
            && self.flex_direction == other.flex_direction
            && self.border_box == other.border_box
            && self.shrink_bits == other.shrink_bits
            && self.grow_bits == other.grow_bits
            && self.flex_basis == other.flex_basis
            && self.position == other.position
            && self.insets == other.insets
            && self.wrap == other.wrap
            && self.align == other.align
            // The look of a field on AppKit decides whether its height holds the system's border.
            && (!cfg!(exact_host_appkit) || self.appearance == other.appearance)
            && (self.tokens.0.as_ref().map(Arc::as_ptr) == other.tokens.0.as_ref().map(Arc::as_ptr)
                || (self.extension(StylePropId::SAFE_AREA)
                    == other.extension(StylePropId::SAFE_AREA)
                    && (!(cfg!(any(exact_host_appkit, exact_button_metrics)) || crate::layout_seam::BUTTON_SUBTITLES)
                        || (self.button_configuration() == other.button_configuration()
                            && self.control_corner_style() == other.control_corner_style()))
                    && self.extension(StylePropId::FIXED_CONTAINER)
                        == other.extension(StylePropId::FIXED_CONTAINER)
                    && self.content_sized_field() == other.content_sized_field()
                    && self.view_that_fits() == other.view_that_fits()
                    && self.fits_height() == other.fits_height()
                    && self.fits_group() == other.fits_group()
                    && self.grid_columns() == other.grid_columns()
                    && self.grid_rows() == other.grid_rows()
                    && self.justify_items() == other.justify_items()
                    && self.order() == other.order()
                    && self.grid_column() == other.grid_column()
                    && self.grid_row() == other.grid_row()
                    && self.grid_rem().to_bits() == other.grid_rem().to_bits()
                    && self.extension(StylePropId::ASPECT_RATIO)
                        == other.extension(StylePropId::ASPECT_RATIO)
                    && self.measures_text_as(other)))
    }
    #[inline]
    pub(crate) fn has_custom_tokens(&self) -> bool {
        self.tokens.first().is_some_and(|(id, _)| *id < 0x8000)
    }

    fn custom_tokens(&self) -> &[(u16, Option<StyleValue>)] {
        &self.tokens[..self.tokens.partition_point(|(id, _)| *id < 0x8000)]
    }

    /// Scroll margins take signed lengths without a percentage basis.
    pub fn scroll_margins(&self) -> [i32; 4] {
        StylePropId::SCROLL_MARGIN.map(|prop| {
            self.extension(prop)
                .and_then(|value| value.length(0).ok().flatten())
                .unwrap_or(0)
        })
    }

    pub fn is_flex_column(&self) -> bool {
        self.display.blockified() == Display::Flex && self.flex_direction == FlexDirection::Column
    }

    /// Changes that need a new host row even when the fallback and frame are unchanged.
    #[cfg(any(exact_native, exact_platform_paint))]
    pub(crate) fn repaint(&self, old: &Self, kind: crate::layout_seam::LayoutKind) -> bool {
        use crate::layout_seam::LayoutKind;
        if self.platform_ink_changed(old) || self.border_width != old.border_width {
            return true;
        }
        if !cfg!(exact_native) {
            return false;
        }
        if kind == LayoutKind::Container && self.is_flex_column() != old.is_flex_column() {
            return true;
        }
        if matches!(kind, LayoutKind::Button | LayoutKind::ButtonBox)
            && (self.flex_direction != old.flex_direction
                || self.display != old.display
                || self.written(StylePropId::DISPLAY) != old.written(StylePropId::DISPLAY)
                || self.written(StylePropId::FLEX_DIRECTION)
                    != old.written(StylePropId::FLEX_DIRECTION))
        {
            return true;
        }
        let document = cfg!(any(
            exact_reader_edges,
            all(exact_host_appkit, not(exact_core_product))
        )) && kind == crate::layout_seam::LayoutKind::WebView;
        let spacing = [StylePropId::SCROLL_MARGIN, StylePropId::SCROLL_PADDING];
        let mut edges = spacing.as_flattened().iter();
        (document || self.snap() != 0)
            && edges.any(|&edge| self.extension(edge) != old.extension(edge))
    }

    /// Track stop changes even when the alignment and frame stay fixed.
    pub fn snap(&self) -> u8 {
        let keyword = |id| match self.extension(id) {
            Some(StyleValue::Keyword(k)) => k as u8,
            _ => 0,
        };
        let align = keyword(StylePropId::SCROLL_SNAP_ALIGN);
        let stop = align != 0 && keyword(StylePropId::SCROLL_SNAP_STOP) == 1;
        keyword(StylePropId::SCROLL_SNAP_TYPE)
            | (u8::from(stop) * literal::SNAP_STOP_ALWAYS)
            | (align << 4)
    }

    pub fn has_intrinsic_bounds(&self) -> bool {
        self.limits
            .as_flattened()
            .iter()
            .any(|v| matches!(v, StyleValue::Keyword(_)))
    }

    #[inline]
    pub fn needs_image_size(&self) -> bool {
        let ratio = self.extension(StylePropId::ASPECT_RATIO);
        self.has_intrinsic_bounds()
            || image_needs_measurement([
                specifies_image_size(self.width),
                self.has_image_height(),
                ratio.is_some_and(specifies_image_size),
            ])
    }

    /// Authored CSS `aspect-ratio` (`(auto, ratio)`). Initial value is `(true, None)`.
    pub fn aspect_ratio(&self) -> (bool, Option<[f32; 2]>) {
        match self.extension(StylePropId::ASPECT_RATIO) {
            Some(StyleValue::Ratio(pair)) => (false, Some(pair.map(f32::from_bits))),
            Some(StyleValue::AutoRatio(pair)) => (true, Some(pair.map(f32::from_bits))),
            _ => (true, None),
        }
    }

    pub fn extension(&self, property: StylePropId) -> Option<StyleValue> {
        let key = property.0 | 0x8000;
        if self.tokens.last()?.0 < key {
            return None;
        }
        self.token(key)
    }

    fn set_extension(&mut self, property: StylePropId, value: StyleValue) -> Result<(), CoreFault> {
        let id = property.0 | 0x8000;
        let shared = self.tokens.0.get_or_insert_with(Arc::default);
        if Arc::get_mut(shared).is_none() {
            *shared = Arc::new(copy_slice(shared)?);
        }
        let tokens = Arc::get_mut(shared).unwrap();
        match tokens.binary_search_by_key(&id, |entry| entry.0) {
            Ok(at) => tokens[at].1 = Some(value),
            Err(at) => {
                tokens.try_reserve(1)?;
                tokens.insert(at, (id, Some(value)));
            }
        }
        Ok(())
    }

    pub fn token(&self, k: u16) -> Option<StyleValue> {
        self.tokens
            .binary_search_by_key(&k, |p| p.0)
            .ok()
            .and_then(|i| self.tokens[i].1)
    }
    #[cfg(not(exact_theme_modes))]
    #[inline(always)]
    fn mode_changes(&self, _: &Self) -> u16 {
        0
    }
    fn platform_ink_changed(&self, other: &Self) -> bool {
        cfg!(any(not(exact_core_product), exact_platform_paint))
            && self.extension(StylePropId::COLOR) != other.extension(StylePropId::COLOR)
    }

    pub(crate) fn inherited_changes(&self, other: &Self) -> u16 {
        u16::from(
            self.color != other.color
                || self.platform_ink_changed(other)
                || self.dark != other.dark
                || self.text.paired_ink() != other.text.paired_ink()
                || self.text.role_ink() != other.text.role_ink()
                || self.text.colour() != other.text.colour(),
        ) | u16::from(
            self.font_size != other.font_size
                || self.text.precise_size != other.text.precise_size
                || cfg!(exact_font_leading) && self.text.start.source >> 1 != other.text.start.source >> 1
                || self.system_line != other.system_line
                || self.text.font() != other.text.font()
                // A box with a text limit inherits the size at another body.
                || cfg!(exact_text_limit) && self.named != other.named,
        ) << 1
            | u16::from(
                self.direction != other.direction || self.text.directed() != other.text.directed(),
            ) << 2
            | u16::from(self.custom_tokens() != other.custom_tokens()) << 3
            | u16::from(
                self.text.alignment != other.text.alignment
                    || self.text.aligned() != other.text.aligned(),
            ) << 4
            | u16::from(
                self.text.weight != other.text.weight
                    || self.text.start.weight != other.text.start.weight
                    || self.text.start.weight_said() != other.text.start.weight_said(),
            ) << 5
            | u16::from(
                self.text.start.leading != other.text.start.leading
                    || self.text.start.leading_kind != other.text.start.leading_kind,
            ) << 6
            | u16::from(self.text.face.slant != other.text.face.slant) << 7
            | u16::from(self.text.face.numeric != other.text.face.numeric) << 8
            | u16::from(self.text.face.family != other.text.face.family) << 9
            | u16::from(self.typography_changes(other)) << 10
            | u16::from((self.interactive() == Some(false)) != (other.interactive() == Some(false)))
                << 11
            | (if ANDROID_IMAGE_SIZES && self.has_image_height() != other.has_image_height() {
                INHERITS_IMAGE_HEIGHT
            } else {
                0
            })
            | (if self.inset_hidden != other.inset_hidden {
                INHERITS_INSET_VISIBILITY
            } else {
                0
            })
            | self.mode_changes(other)
    }
    /// Geometry declarations used by both the admission proof and the retained style.
    pub(crate) fn apply_box(&mut self, p: StylePropId, v: StyleValue) -> bool {
        use StylePropId as P;
        if let Some((group, axis)) = p.limit() {
            self.limits[group][axis] = v;
            return true;
        }
        if let Some(side) = p.padding_side() {
            self.padding[side] = v;
            return true;
        }
        if let Some(side) = p.margin_side() {
            self.margin[side] = v;
            return true;
        }
        if let (Some(side), StyleValue::Keyword(k)) = (p.border_style_side(), v) {
            self.border_style[side] = k as u8;
            return true;
        }
        if let Some(side) = p.border_width_side() {
            self.border_width[side] = match v {
                StyleValue::Factor(bits) => bits,
                // Admission and hosts without a pixel grid use one logical unit.
                StyleValue::Hairline => 1f32.to_bits(),
                _ => return false,
            };
            return true;
        }
        match (p, v) {
            (P::BOX_SIZING, StyleValue::Keyword(k)) => self.border_box = k == 1,
            (P::POSITION, StyleValue::Keyword(k)) => {
                self.position = k as u8;
                self.relative = k != 0;
            }
            (P::SHRINK, StyleValue::Factor(bits)) => self.shrink_bits = bits,
            (P::FLEX_GROW, StyleValue::Factor(bits)) => self.grow_bits = bits,
            (P::FLEX_BASIS, v) => self.flex_basis = v,
            (P::WIDTH, v) => self.width = v,
            (P::HEIGHT, v) => self.height = v,
            (P::PADDING, v) => self.padding = [v; 4],
            (P::GAP, v) => self.gap = [v; 2],
            (P::ROW_GAP, v) => self.gap[0] = v,
            (P::COLUMN_GAP, v) => self.gap[1] = v,
            (P::JUSTIFY, StyleValue::Keyword(k)) => self.justify = k,
            (P::OVERFLOW_X | P::OVERFLOW_Y, StyleValue::Keyword(k)) => {
                self.overflow[usize::from(p == P::OVERFLOW_Y)] = k
            }
            (P::ALIGN_SELF, StyleValue::Keyword(k)) => self.align_self = k,
            (P::ALIGN_CONTENT, StyleValue::Keyword(k)) => self.align_content = k,
            (P::BORDER, v) => self.border = v,
            (P::DISPLAY, StyleValue::Display(d)) => self.display = d,
            (P::FLEX_DIRECTION, StyleValue::FlexDirection(d)) => self.flex_direction = d,
            (P::WRAP, StyleValue::Keyword(k)) => self.wrap = k,
            (P::ALIGN, StyleValue::Align(a)) => self.align = a,
            _ => return false,
        }
        true
    }
    pub(crate) fn apply(
        &mut self,
        p: StylePropId,
        v: StyleValue,
        parent_font: f32,
    ) -> Result<(), CoreFault> {
        use StylePropId as P;
        if self.apply_box(p, v) {
            return Ok(());
        }
        match (p, v) {
            (P::COLOR, _) => {
                self.text.presence |= 2;
                self.inherits &= !INHERITS_COLOR;
                #[cfg(exact_theme_modes)]
                {
                    self.ink = 0;
                }
            }
            (P::TEXT_ALIGN, _) => self.inherits &= !16,
            (P::WEIGHT, _) => self.inherits &= !32,
            (P::FONT_SIZE, StyleValue::Length(_)) => self.inherits &= !2,
            (P::DIRECTION, _) => self.inherits &= !4,
            _ => {}
        }
        match (p, v) {
            (p, value) if p.offset() => {
                if matches!(value, StyleValue::Length(i32::MIN)) {
                    return Err(MalformedStyle);
                }
                self.insets[usize::from(p.0 - P::TOP.0)] = value;
            }
            #[cfg(exact_theme_modes)]
            (P::COLOR, StyleValue::ModeColor(token, _)) => self.ink = token,
            (P::COLOR, StyleValue::Color(c)) => {
                self.color = c;
                self.dark = 0;
                self.text.presence &= !(16 | 32);
            }
            (P::COLOR, StyleValue::ColorRole(role)) => {
                self.color = role.into();
                self.dark = 0;
                self.text.presence = (self.text.presence & !32) | 16;
            }
            #[cfg(any(not(exact_core_product), exact_platform_paint))]
            (P::COLOR, ink @ StyleValue::PlatformColor(_, [light, dark])) => {
                self.set_extension(P::COLOR, ink)?;
                self.color = light;
                self.dark = dark;
                self.text.presence = (self.text.presence & !16) | 32;
            }
            (P::COLOR, StyleValue::ColorPair([light, dark])) => {
                self.color = light;
                self.dark = dark;
                self.text.presence = (self.text.presence & !16) | 32;
            }
            (P::TEXT_ALIGN, StyleValue::Keyword(k)) => self.text.alignment = k as u8,
            (P::FONT_STYLE, StyleValue::Keyword(k)) => {
                self.text.face.slant = k as u8;
                self.inherits &= !(1 << 7);
            }
            (P::FONT_VARIANT_NUMERIC, StyleValue::Keyword(k)) => {
                self.text.face.numeric = k as u8;
                self.inherits &= !(1 << 8);
            }
            // Explicit inheritance keeps both the parent's family and its dependency bit.
            (P::FONT_FAMILY, StyleValue::Auto) => {}
            // It stays dependent on the parent, whose family wins.
            (P::FONT_FAMILY, StyleValue::Keyword(TITLE_FAMILY)) => {
                if self.text.face.family == 0 {
                    self.text.face.family = TITLE_FAMILY;
                }
            }
            (P::FONT_FAMILY, StyleValue::Keyword(k)) => {
                self.text.face.family = k;
                self.inherits &= !(1 << 9);
            }
            (P::LINE_HEIGHT, v) => {
                self.text.set_leading(v)?;
                self.inherits &= !64;
            }
            (P::WEIGHT, StyleValue::Keyword(k)) => {
                self.text.weight = k;
                self.text.start.set_weight_said(true);
                self.text.start.weight = k;
                self.text.presence |= 8;
            }
            (P::CONTROL_SIZE | P::CONTROL_CORNER_STYLE | P::BUTTON_STYLE, v) => {
                self.set_extension(p, v)?
            }
            (p, v) if p.scroll_spacing() => self.set_extension(p, v)?,
            #[cfg(exact_text_fit)]
            (P::TEXT_FIT, v) => self.set_extension(p, v)?,
            #[cfg(exact_view_that_fits)]
            (P::VIEW_THAT_FITS, v) => self.set_extension(p, v)?,
            #[cfg(exact_theme_modes)]
            (P::MODE, v) => self.set_extension(p, v)?,
            #[cfg(exact_face_options)]
            (P::FONT_VARIANT_CAPS | P::SYMBOL_VARIANT | P::ALLOWS_TIGHTENING, v) => {
                self.set_extension(p, v)?
            }
            #[cfg(exact_text_limit)]
            (P::MAX_TEXT_SIZE, v) => self.set_extension(p, v)?,
            #[cfg(exact_numerals)]
            (P::CONTENT_TRANSITION, v) => self.set_extension(p, v)?,
            #[cfg(exact_decoration_ink)]
            (P::TEXT_DECORATION_COLOR | P::TEXT_UNDERLINE_OFFSET, v) => self.set_extension(p, v)?,
            #[cfg(exact_grid_rows)]
            (P::GRID_ROWS, v) => self.set_extension(p, v)?,
            #[cfg(exact_item_order)]
            (P::ORDER, v) => self.set_extension(p, v)?,
            (P::APPEARANCE, StyleValue::Keyword(k)) => self.appearance = k as u8,
            (P::LETTER_SPACING, StyleValue::Points(bits)) => {
                self.set_extension(p, StyleValue::Factor(bits))?;
            }
            (
                P::GRID_COLUMNS
                | P::JUSTIFY_ITEMS
                | P::GRID_COLUMN
                | P::GRID_ROW
                | P::LETTER_SPACING
                | P::LINE_CLAMP
                | P::WHITE_SPACE
                | P::TEXT_OVERFLOW
                | P::TEXT_DECORATION
                | P::POINTER_EVENTS
                | P::SCROLLBAR_WIDTH
                | P::OVERSCROLL_BEHAVIOR_Y
                | P::SCROLL_SNAP_TYPE
                | P::SAFE_AREA
                | P::SCROLL_SNAP_STOP
                | P::SCROLL_SNAP_ALIGN
                | P::ASPECT_RATIO
                | P::OVERFLOW_WRAP
                | P::HYPHENS
                | P::TEXT_WRAP_STYLE
                | P::WRITING_MODE
                | P::TEXT_BOX_TRIM
                | P::TEXT_BOX_EDGE
                | P::FIXED_CONTAINER
                | P::FIELD_SIZING
                | P::TEXT_TRANSFORM
                | P::LANGUAGE,
                v,
            ) => self.set_extension(p, v)?,
            // Resolve the share against the parent's binary32 size before rounding
            // the result to layout units.
            (P::FONT_SIZE, StyleValue::Length(n)) => self.set_font(f64::from(n) / 64.)?,
            (P::FONT_SIZE, StyleValue::Percent(basis_points)) => {
                self.set_font(font_share(parent_font, basis_points).max(0.))?
            }
            (P::FONT_SIZE, StyleValue::Calc(c)) => {
                let points = f64::from(c.length) / 64. + font_share(parent_font, c.basis_points);
                self.set_font(points.max(0.))?
            }
            (P::DIRECTION, StyleValue::Direction(d)) => {
                self.text.presence |= 4;
                self.direction = d;
            }
            (P::OPACITY, StyleValue::Factor(bits)) => {
                let v = f32::from_bits(bits).clamp(0.0, 1.0);
                self.opacity_u8 = (v * 255.0 + 0.5) as u8;
            }
            _ => return Err(MalformedStyle),
        }
        Ok(())
    }
}

/// Two specified values among width, height and ratio determine an image's box.
#[inline]
pub fn image_needs_measurement([width, height, ratio]: [bool; 3]) -> bool {
    !(width && height || ratio && (width || height))
}

#[inline]
pub fn specifies_image_size(value: StyleValue) -> bool {
    match value {
        StyleValue::Ratio(pair) => valid_aspect_ratio(pair.map(f32::from_bits)),
        StyleValue::Auto | StyleValue::AutoRatio(_) | StyleValue::Keyword(_) => false,
        _ => true,
    }
}

/// A degenerate ratio behaves as `auto` (CSS Sizing 4 §4.1).
#[inline]
pub fn valid_aspect_ratio([w, h]: [f32; 2]) -> bool {
    let r = w / h;
    w > 0. && h > 0. && r.is_finite() && r > 0.
}

pub mod admitted;
pub mod literal;
pub mod named;
pub mod range;
