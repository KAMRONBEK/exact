//! The web's disposition of every style row: the CSS property it prints as and
//! the printer its value reads through, or the reason it is not printed. One
//! exhaustive match over the generated `StyleId`, so a row the schema adds does
//! not compile here until it has a disposition (LLP 1177.010 W1). Lowering is
//! build-time: a constant style is static CSS text and costs no script
//! (LLP 1172.011 E10). The browser comparison over this table is
//! `web/tests/styles-browser.test.mjs`; its recorded verdicts are
//! `web/tests/styles-chrome.json`.

pub(crate) use super::state_paint::*;
pub(crate) use super::style_insets::*;
use crate::control_emission::choose;
use crate::events::Template;
use contract_lower::{style_names::STYLE_NAMES, tags::AttrTarget};
use exact_kernel_style::style::offset::Offset;
use exact_kernel_style::{ColorValue, Dimension, RowValue, StyleId, StyleMask, StyleProps};
use std::borrow::Cow;

pub(crate) enum HtmlCss {
    Attribute,
    StyleElement,
}

pub(crate) fn html_css(css: &str, context: HtmlCss) -> Cow<'_, str> {
    match context {
        HtmlCss::Attribute => super::escape(css).into(),
        HtmlCss::StyleElement if css.contains('<') => css.replace('<', "\\3c ").into(),
        HtmlCss::StyleElement => css.into(),
    }
}

pub(crate) fn part(id: StyleId) -> Option<(&'static str, StyleId)> {
    match id {
        StyleId::PressBackgroundColor => Some((":active", StyleId::BackgroundColor)),
        StyleId::PressColor => Some((":active", StyleId::TextColor)),
        StyleId::PressCursor => Some((":active", StyleId::Cursor)),
        StyleId::PressOpacityTo => Some((":active", StyleId::Opacity)),
        StyleId::PressScale => Some((":active", StyleId::Scale)),
        StyleId::PlaceholderColor => Some(("::placeholder", StyleId::TextColor)),
        StyleId::HitSlopTop => Some(("::before", StyleId::PaddingTop)),
        StyleId::HitSlopRight => Some(("::before", StyleId::PaddingRight)),
        StyleId::HitSlopBottom => Some(("::before", StyleId::PaddingBottom)),
        StyleId::HitSlopLeft => Some(("::before", StyleId::PaddingLeft)),
        _ => None,
    }
}

/// The row that `mode::leaf` reads for a part. A pressed scale keeps its own, which reads a
/// number token.
pub(crate) fn part_row(id: u16, property: StyleId) -> u16 {
    if id == StyleId::PressScale as u16 {
        id
    } else {
        property as u16
    }
}

/// SVG tiles and filter regions take their bounds from XML attributes.
pub(crate) fn svg_region(kind: exact_kernel_style::NodeType) -> bool {
    use exact_kernel_style::NodeType::*;
    matches!(kind, SvgPattern | SvgFilter | SvgFe)
}

pub(crate) fn region_length(id: StyleId) -> bool {
    matches!(
        id,
        StyleId::X | StyleId::Y | StyleId::Width | StyleId::Height
    )
}

pub(crate) fn region_value(
    tag: &str,
    style: &StyleProps,
    id: StyleId,
    plan: &crate::plan::Plan,
) -> Result<String, String> {
    // A numeric filter binding writes SVG user units on each update.
    if tag != "pattern" && style.relative.get(id).is_none() {
        if let RowValue::Dimension(Dimension::Points(n)) = style.get(id) {
            return Ok(crate::css_sheet::fmt_css_num(n));
        }
    }
    value(style, id, Printer::Length, plan)
}

pub(crate) fn node_styles(
    node: &exact_core_engine::SsrNode<'_>,
    native_display: bool,
    site: u32,
    plan: &crate::plan::Plan,
    census: &mut crate::census::Census,
    mode_runner: Option<&exact_core_engine::DevStyleSnapshot>,
    split_dyn: Option<&std::collections::BTreeSet<StyleId>>,
) -> (String, String) {
    let mut css = String::new();
    let mut dyn_css = String::new();
    let mut gaps = [String::new(), String::new()];
    let tag = node.props.str(exact_kernel_style::PropId::SemanticTag);
    let tag = tag.unwrap_or("");
    for id in node.style.mask.union(node.style.written).iter() {
        if id == StyleId::Mode || native_display && id == StyleId::Display {
            continue;
        }
        if !super::nodes::keep_style(tag, id as u16, node.style.written.has(id)) {
            continue;
        }
        let key = format!("style {site}:{}", id.name());
        census.want(key.clone());
        let binding = || crate::mode::style(plan, &plan.node(exact_plan::NodesId(site)), id);
        let custom = || {
            let arm = plan.node(exact_plan::NodesId(site)).arm;
            binding().is_some_and(|b| {
                changing_hint(plan, &b) || crate::bindings::styles::open_press_number(plan, &b, arm)
            })
        };
        if part(id).is_some() && !custom()
            || census.pointer.supplies_default(site, id)
            || (svg_region(node.node_type) && region_length(id))
        {
            census.record(key, "markup");
            continue;
        }
        let token = mode_runner.and_then(|runner| runner.view_row_token(node.id, id));
        let declaration = if let Some(((_, value), binding)) =
            token.and_then(|token| Some((token, binding()?)))
        {
            let site = exact_plan::NodesId(site);
            let scope = crate::expr::Scope::at_arm(plan, plan.node(site).arm);
            let value = exact_plan::Value::str(&value);
            crate::mode::view_mode(plan, site, &scope)
                .and_then(|(_, tuples)| crate::mode::leaf(plan, &binding, &value, &tuples, census))
                .map(|(css, _)| {
                    census.sides |= css.sides;
                    css.text
                })
        } else {
            declaration(node.style, id, plan)
        };
        let mut declaration = match declaration {
            Ok(css) if id == StyleId::Display => {
                let css = census.frame_sizing.display(site as usize, css);
                crate::native_caption::place(plan, site as usize, id, css)
            }
            Ok(css) => {
                let css = crate::native_caption::place(plan, site as usize, id, css);
                let gutter =
                    gutter_side(id) && plan.facts.replies.handle_sites.contains(&(site as usize));
                element_spacing(tag, id, css, gutter)
            }
            Err(reason) => {
                let owner =
                    crate::mode::style_binding(plan, &plan.node(exact_plan::NodesId(site)), id)
                        .map_or_else(
                            || format!("node:{site}"),
                            |binding| format!("binding:{}", binding.0),
                        );
                census.refuse(owner, reason);
                continue;
            }
        };
        if id == StyleId::TintColor
            && node.style.mask.has(id)
            && super::props::artwork::templated(plan, &plan.node(exact_plan::NodesId(site)))
        {
            declaration.push_str(&super::props::artwork::tint(&declaration));
        }
        if id == StyleId::ColorScheme
            && !node.style.written.has(StyleId::AccentColor)
            && crate::tint::enabled(plan)
        {
            declaration.push_str(crate::tint::AGAIN);
        }
        if split_dyn.is_some_and(|s| s.contains(&id)) {
            dyn_css.push_str(&declaration);
        } else {
            match id {
                StyleId::RowGap if census.literal_window.is_some() => gaps[0] = declaration,
                StyleId::ColumnGap if census.literal_window.is_some() => gaps[1] = declaration,
                _ => css.push_str(&declaration),
            }
        }
        census.record(key, "markup");
    }
    let [row, column] = gaps;
    match (
        row.strip_prefix("row-gap:"),
        column.strip_prefix("column-gap:"),
    ) {
        (Some(row), Some(column)) if row == column => css.push_str(&format!("gap:{row}")),
        _ => css.push_str(&(row + &column)),
    }
    (css, dyn_css)
}

pub(crate) fn dialog(plan: &crate::plan::Plan, site: usize) -> bool {
    super::props::direct(plan, site, exact_kernel_style::PropId::SemanticTag) == Some("dialog")
}

pub(crate) fn manual_tooltip(plan: &crate::plan::Plan, site: usize) -> bool {
    use exact_kernel_style::PropId::{AccessibilityRole, Popover};
    super::props::literal(plan, site, Popover).as_deref() == Some("manual")
        && super::props::literal(plan, site, AccessibilityRole).as_deref() == Some("tooltip")
}

pub(super) fn material_hint(plan: &crate::plan::Plan, site: usize) -> bool {
    use exact_kernel_style::PropId::{BackgroundMaterial, Popover};
    super::props::has_prop(plan, site, BackgroundMaterial)
        && (super::props::literal(plan, site, Popover).as_deref() == Some("hint")
            || manual_tooltip(plan, site))
}

/// Only a confirmation without an authored surface needs a scheme. A scheme
/// on an ancestor takes precedence over the local system fallback.
pub(crate) fn alert_inherits_scheme(plan: &crate::plan::Plan, site: usize) -> Option<bool> {
    use exact_kernel_style::PropId::{AccessibilityRole, Closedby};
    let node = plan.node(exact_plan::NodesId(site as u32));
    // Lowering infers closerequest from the same rows as a native alert.
    if super::props::direct(plan, site, Closedby) != Some("closerequest")
        || super::props::literal(plan, site, AccessibilityRole).as_deref() != Some("alertdialog")
        || crate::plan::bindings(plan, &node).any(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.written
                && super::nodes::keep_style("dialog", b.id, true)
        })
    {
        return None;
    }
    Some(
        plan.ancestors_of(std::iter::once((node.parent, node.arm)))
            .into_iter()
            .any(|id| {
                crate::plan::first_style(plan, &plan.node(id), StyleId::ColorScheme).is_some()
            }),
    )
}

impl super::Page {
    /// Records which rules hide a closed popover or dialog that has a display of its own.
    pub(super) fn note_popover(&mut self, plan: &crate::plan::Plan, site: usize) {
        use super::props;
        use exact_kernel_style::PropId::*;
        let node = plan.node(exact_plan::NodesId(site as u32));
        self.tooltip |= manual_tooltip(plan, site);
        self.shortcut_blur |= plan.facts.tooltips.show_shortcuts && material_hint(plan, site);
        let display = |written: bool| {
            [StyleId::Display, StyleId::LineClamp]
                .into_iter()
                .filter_map(|id| crate::plan::first_style(plan, &node, id))
                .any(|style| style.written || !written)
        };
        let dialog = dialog(plan, site);
        self.dialog_display |= dialog && display(true);
        if dialog && props::literal(plan, site, AccessibilityRole).as_deref() == Some("alertdialog")
        {
            let inherited = alert_inherits_scheme(plan, site);
            self.confirmation |= inherited.is_some();
            self.inherited_alert |= inherited == Some(true);
            add_alert_rules(plan, inherited.is_some());
        }
        if !props::has_prop(plan, site, Popover) {
            return;
        }
        self.dialog_popover |= dialog;
        // Clamped text, windowed rows and preview frames can supply their own display.
        self.popover_display |= display(false)
            || crate::preview::managed(plan, &node)
            || super::nodes::plan_element(plan, &node)
                .is_ok_and(|(tag, _)| crate::list_window::block_row(plan, site, &tag));
    }
}

pub(crate) fn add_alert_rules(plan: &crate::plan::Plan, confirmation: bool) {
    let (common, card) = include_str!("alert.css")
        .split_once("/* Confirmation */")
        .unwrap();
    let mut rules = plan.facts.part_rules.borrow_mut();
    rules.insert(common.lines().skip(1).collect());
    if confirmation {
        let card = crate::routes::select_template(
            card,
            "preferred",
            crate::press_keys::ALERT_DEFAULT.emitted(plan),
        );
        rules.insert(card.lines().collect());
    }
}

pub(crate) const CSS_WIDE_KEYWORDS: [&str; 5] =
    ["inherit", "initial", "unset", "revert", "revert-layer"];

pub(crate) fn gutter_side(id: StyleId) -> bool {
    matches!(
        id,
        StyleId::PaddingLeft | StyleId::PaddingRight | StyleId::PaddingInlineStart
    )
}

// Only an editable field with a hovering pointer sets the minimum on its leading side.
pub(crate) fn gutter_parts(name: &str) -> (String, String) {
    (
        format!("{name}:max("),
        format!(",var(--exact-{name},0px));"),
    )
}

pub(crate) fn element_spacing(tag: &str, id: StyleId, css: String, gutter: bool) -> String {
    if gutter {
        if let Some((name, value)) = css.strip_suffix(';').and_then(|s| s.split_once(':')) {
            let value = if value == "unset" { "0px" } else { value };
            let (start, end) = gutter_parts(name);
            return format!("{start}{value}{end}");
        }
    }
    // Clearing a margin restores the list's spacing or the description's indentation.
    match css.strip_suffix(":unset;") {
        Some(name) if matches!(tag, "dl" | "dd") && crate::bindings::styles::margin(id) => {
            format!("{name}:revert-layer;")
        }
        _ => css,
    }
}

/// Collected from cold elements and live templates for one publication.
#[derive(Clone, Copy, Default)]
pub(crate) struct LayoutDefaults {
    pub(crate) markdown: crate::markup::Markers,
    heading: bool,
    button: bool,
    rule: bool,
    description: bool,
    summary: bool,
    disabled: bool,
    area: bool,
    switch: bool,
}

// A browser draws a `textarea` in a monospaced font of its own.
const AREA: &str = "textarea{font-family:inherit}";
// Browsers drop the block margins of a list inside another list.
const DESCRIPTION: &str = "[data-exact-layout=d]{margin-block:1em}";
// A block would start below the marker of a `summary`, and so would the box of a line clamp.
const SUMMARY: &str = "[data-exact-layout=s]{display:inline}[data-exact-layout=c]{display:-webkit-inline-box!important;margin-block:0;max-width:calc(100% - 1.5em);vertical-align:top}";

/// A switch for the browsers that draw `input switch` as a checkbox, 38 by 22 pixels as in layout.
///
/// The negated condition is true only in the engine of Apple's systems from Safari 17.5, which has the
/// native switch: only WebKit has `hanging-punctuation`, only on those systems the font, and only
/// from that version `light-dark()`.
///
/// The thumb is as wide as the track is high, and the columns beside it move it, so a size or a
/// direction of the author needs no other rule. Where the author's `display` is no grid, the margin
/// moves it. The grey of the track has a contrast of 3:1 with a light page, a dark page and the
/// white thumb. A browser that does not know the system's accent takes the light side of Exact's own,
/// because an unknown keyword would leave the track clear. In forced colours the person's palette
/// replaces the author's track too, or the thumb could vanish in it. Layout containment keeps the
/// larger target of a finger out of the scrollable area around the switch. The author's `appearance:auto`
/// asks for the drawn switch too, and would otherwise put the checkbox behind the thumb.
const SWITCH: &str = "input[switch]{margin:0;flex-shrink:0}\
@supports not ((hanging-punctuation:first) and (font:-apple-system-body) and (color:light-dark(red,red))){\
input[switch]{appearance:none!important;box-sizing:border-box;position:relative;contain:layout;\
display:inline-grid;grid-template:100%/0fr auto 1fr;padding:3px;width:38px;height:22px;border-radius:99px;background:#86868b;print-color-adjust:exact}\
input[switch]:checked{grid-template-columns:1fr auto 0fr;background:var(--exact-accent,AccentColor)}\
input[switch]:disabled{opacity:.5}\
input[switch]:focus-visible{outline-offset:2px}\
input[switch]::before{content:'';display:block;grid-column:2;height:100%;aspect-ratio:1;border-radius:99px;background:#fff}\
input[switch]:checked::before{margin-inline-start:auto;background:var(--exact-accent-text,AccentColorText)}\
@supports not (color:AccentColor){input[switch]:checked{background:var(--exact-accent,#0b66d6)}\
input[switch]:checked::before{background:var(--exact-accent-text,#fff)}}\
@media(pointer:coarse){input[switch]::after{content:'';position:absolute;inset:min(0px,50% - 22px)}}\
@media(prefers-reduced-motion:no-preference){input[switch]{transition:.15s;transition-property:background-color,grid-template-columns}}\
@media(forced-colors:active){input[switch]{forced-color-adjust:none;background:Canvas!important;border:1px solid ButtonText;padding:2px}\
input[switch]::before{background:ButtonText}\
input[switch]:checked{background:Highlight!important;border-color:Highlight}\
input[switch]:checked::before{background:HighlightText}\
input[switch]:disabled{opacity:1;background:Canvas!important;border-color:GrayText}\
input[switch]:disabled::before{background:GrayText}}}";

impl crate::census::Census {
    pub(crate) fn layout_marker(
        &mut self,
        plan: &crate::plan::Plan,
        site: exact_plan::NodesId,
        tag: &str,
        heading: bool,
        button: bool,
        declared: StyleMask,
    ) -> Option<&'static str> {
        use StyleId::*;
        self.layout_defaults.disabled |=
            dims_disabled(plan, site.0 as usize, &plan.node(site)) && dims_alike(plan, self);
        // A split template can mount in a document that never visited this route.
        let shared = self.region_template && (plan.facts.tx_split || self.shared_region_url);
        let share = |rules: &str| {
            let rule = format!("@layer{{{rules}}}");
            plan.facts.part_rules.borrow_mut().insert(rule);
        };
        if tag == "textarea" {
            self.layout_defaults.area |= !shared;
            shared.then(|| share(AREA));
        }
        if super::props::switches(plan, site.0 as usize) {
            self.layout_defaults.switch |= !shared;
            shared.then(|| share(SWITCH));
        }
        let node = plan.node(site);
        if crate::disclosure::label(plan, &node) {
            if shared {
                share(SUMMARY);
            } else {
                self.layout_defaults.summary = true;
            }
            let clamped = crate::mode::style(plan, &node, LineClamp).is_some();
            return Some(if clamped { "c" } else { "s" });
        }
        // The embedding page can choose either axis as the block axis.
        if heading
            && ![MarginTop, MarginBottom, MarginLeft, MarginRight]
                .into_iter()
                .all(|id| declared.has(id))
        {
            self.layout_defaults.heading = true;
            Some("h")
        } else if button && !declared.has(BoxSizing) {
            self.layout_defaults.button = true;
            Some("b")
        } else if tag == "hr" && !declared.has(Width) {
            self.layout_defaults.rule = true;
            Some("r")
        } else if tag == "dl" {
            // Media lowering can replace a choice with its initial literal.
            let fixed = |id| {
                !self.pointer.style(site.0, id)
                    && crate::mode::style(plan, &node, id)
                        .and_then(|b| crate::plan::style_literal(plan, b.expr))
                        .is_some_and(|v| !exact_plan_kernel_helpers::bridge::unsets(id as u16, &v))
            };
            let embedded = self.embed.is_some() || self.fragment.is_some();
            if fixed(MarginTop)
                && fixed(MarginBottom)
                && (!embedded || fixed(MarginLeft) && fixed(MarginRight))
            {
                return None;
            }
            if shared {
                share(DESCRIPTION);
            } else {
                self.layout_defaults.description = true;
            }
            Some("d")
        } else {
            None
        }
    }
}

impl LayoutDefaults {
    pub(crate) fn include(&mut self, other: &Self) {
        self.markdown.outside |= other.markdown.outside;
        self.markdown.inside |= other.markdown.inside;
        self.heading |= other.heading;
        self.button |= other.button;
        self.rule |= other.rule;
        self.description |= other.description;
        self.summary |= other.summary;
        self.disabled |= other.disabled;
        self.area |= other.area;
        self.switch |= other.switch;
    }

    pub fn css(&self) -> String {
        let mut css = String::new();
        css.push_if(self.heading, "[data-exact-layout=h]{margin-block:0}");
        css.push_if(self.button, "[data-exact-layout=b]{box-sizing:content-box}");
        css.push_if(self.area, AREA);
        css.push_if(self.switch, SWITCH);
        css.push_if(self.disabled, "button:disabled{opacity:.45}");
        css.push_if(self.rule, "[data-exact-layout=r]{width:100%}");
        css.push_if(self.description, DESCRIPTION);
        css.push_if(self.summary, SUMMARY);
        css.push_if(self.markdown.outside, "[data-exact-layout=m]>li::marker{font-variant-numeric:inherit;color:color-mix(in srgb,currentColor 62%,transparent)}");
        // An outside marker stays at the margin when the line is centred.
        // Hang one marker on the line, sharing the item's existing counter.
        if self.markdown.inside {
            css.push_str(
            "[data-exact-layout=i]{text-indent:-40px}\
             [data-exact-layout=i]::marker{content:none}\
             [data-exact-layout=i]>span:first-child{display:inline-block;text-align:end;width:40px;white-space:pre;text-indent:0;opacity:.62}\
             [data-exact-layout=i]>span>[role=none]{display:inline list-item;counter-increment:list-item 0;list-style-position:inside}\
             [data-exact-layout=i]>span>[role=none]::marker{font-variant-numeric:inherit}");
        }
        if css.is_empty() {
            css
        } else {
            format!("@layer{{{css}}}")
        }
    }
}

/// Root percentages read the document's dynamic viewport, with CSS 2's fallback.
/// Overflow stays on the document unless an authored element establishes a scroller.
pub(crate) const ROOT_CHAIN: &str = "html{height:100%;height:100dvh}body{height:100%}";
pub(crate) const ROOT_HEIGHT_ROWS: [StyleId; 3] =
    [StyleId::Height, StyleId::MinHeight, StyleId::MaxHeight];

pub(crate) fn root_value(style: &StyleProps) -> bool {
    ROOT_HEIGHT_ROWS.iter().any(|id| match style.get(*id) {
        RowValue::Dimension(d) if d.has_percent() => true,
        RowValue::Dimension(Dimension::Compare(c)) => {
            let mut css = String::new();
            c.css(&mut css);
            LengthReads::of(&css).percent
        }
        _ => false,
    })
}

pub(crate) fn paired_shadow(style: &StyleProps) -> bool {
    sides(style.get(StyleId::BoxShadow)).pair
}

/// What the colours of a page say about its scheme. A page follows the system when a colour has a
/// `pair`, or when it takes `system` colours and none is `fixed`. A fixed colour was chosen for a
/// light page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Sides {
    pub pair: bool,
    pub system: bool,
    pub fixed: bool,
}

impl std::ops::BitOrAssign for Sides {
    fn bitor_assign(&mut self, other: Self) {
        self.pair |= other.pair;
        self.system |= other.system;
        self.fixed |= other.fixed;
    }
}

impl Sides {
    fn of(color: ColorValue) -> Self {
        use exact_kernel_style::style::{roles, wide::wide};
        let none = Self::default();
        let pair = Self { pair: true, ..none };
        let system = Self {
            system: true,
            ..none
        };
        let fixed = Self {
            fixed: true,
            ..none
        };
        match roles::painted_override(color).unwrap_or(color) {
            ColorValue::LightDark(..) => pair,
            ColorValue::Wide(id) if wide(id).is_some_and(|v| v.dark.is_some()) => pair,
            ColorValue::Platform(id) => match roles::platform(id) {
                Some(p) => match &p.web {
                    Some(css) if css.contains("light-dark(") => pair,
                    Some(css) if roles::role(css).is_some() => system,
                    Some(_) => fixed,
                    None => Self::of(p.fallback),
                },
                None => none,
            },
            ColorValue::Role(id) => match roles::role_of(id) {
                Some(r) if roles::is_css_system(r) || roles::web_accent(r) => system,
                Some(_) => pair,
                None => none,
            },
            ColorValue::Fixed(color) if color.a() == 0 => none,
            _ => fixed,
        }
    }
}

pub(crate) fn sides(value: RowValue<'_>) -> Sides {
    use exact_kernel_style::svg::{Paint, PaintFallback};
    let mut sides = Sides::default();
    let mut add = |color| sides |= Sides::of(color);
    match value {
        RowValue::ColorValue(color) => add(color),
        RowValue::Paint(Paint::Color(color) | Paint::Url(_, PaintFallback::Color(color))) => {
            add(*color);
        }
        RowValue::BoxShadow(shadows) => shadows.shadows().iter().for_each(|s| add(s.color)),
        RowValue::TextShadow(value) => value
            .shadow()
            .and_then(|s| s.color)
            .into_iter()
            .for_each(add),
        RowValue::BackgroundImage(image) | RowValue::MaskImage(image) => {
            let stops = image.layers().iter().flat_map(|layer| layer.stops.iter());
            stops.for_each(|stop| add(stop.color));
        }
        _ => {}
    }
    sides
}

/// The sides of one row. The system colour that the compiler gives an unstyled link chooses nothing.
pub(crate) fn row_sides(style: &StyleProps, id: StyleId, written: bool) -> Sides {
    let mut sides = sides(style.get(id));
    sides.system &= written;
    sides
}

/// How a printed row's value becomes CSS text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Printer {
    /// A row keyword, translated where CSS spells it differently.
    Keyword,
    /// A colour, or the keyword the row holds in place of one.
    Color,
    /// A unitless number.
    Number,
    /// A length the row holds in pixels.
    Px,
    /// A dimension, including browser-resolved calculations and insets.
    Length,
    /// CSS `line-height`, keeping its kind.
    LineHeight,
    /// Keyword bits: the zero keyword, or each set bit's keyword.
    Bits,
    /// The row's canonical CSS text.
    Text,
    /// A font stack handle, resolved against the plan's stacks.
    FontStack,
    /// A positive clamp count plus the legacy layout companions.
    Clamp,
    /// A percentage kept as a number by the kernel.
    Percent,
}

/// What the web does with one style row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    /// Printed through this printer, under the row's CSS property.
    Print(Printer),
    /// Printing it would not reproduce what it does; the reason says what does.
    Behaviour(&'static str),
    /// Checked by motion admission. The row patcher plays eligible exits.
    RemovalOrLayout,
    /// An attribute of the element that a script of the page reads.
    Attribute,
    /// Written as an attribute that the script of [`crate::animation_start`] reads.
    AnimationStart,
    /// Part of the declaration printed by another row.
    MergedInto(StyleId),
    /// Not printed yet; the reason says what printing it waits on.
    NotYet(&'static str),
}

const MOTION: &str = "motion the engine runs; a static page carries none";
const PRESS: &str = "a pressed look the host applies while a press is held";
const NATIVE: &str = "a native host's behaviour, with no CSS property";

/// The disposition of row `id`.
#[rustfmt::skip]
pub(crate) const fn disposition(id: StyleId) -> Disposition {
    use Disposition::*;
    use Printer::*;
    use StyleId as S;
    match id {
        S::Display | S::BoxSizing | S::Appearance | S::PositionType | S::FlexDirection | S::FlexWrap | S::JustifyContent
        | S::AlignItems | S::AlignSelf | S::OverflowX | S::OverflowY | S::ObjectFit | S::ColorScheme | S::TouchAction
        | S::TextAlign | S::FontStyle | S::WhiteSpace | S::OverflowWrap | S::Hyphens | S::BorderStyleTop
        | S::BorderStyleRight | S::BorderStyleBottom | S::BorderStyleLeft => Print(Keyword),
        S::TextColor | S::BackgroundColor | S::AccentColor | S::BorderColorTop | S::BorderColorRight
        | S::BorderColorBottom | S::BorderColorLeft => Print(Color),
        S::FlexGrow | S::FlexShrink | S::FontWeight => Print(Number),
        S::FontSize | S::LetterSpacing | S::RowGap | S::ColumnGap | S::BorderWidthTop | S::BorderWidthRight
        | S::BorderWidthBottom | S::BorderWidthLeft => Print(Px),
        S::Width | S::Height | S::MinWidth | S::MinHeight | S::MaxWidth | S::MaxHeight | S::FlexBasis | S::Top
        | S::Right | S::Bottom | S::Left | S::InsetBlockStart | S::InsetBlockEnd | S::InsetInlineStart | S::InsetInlineEnd
        | S::PaddingTop | S::PaddingRight | S::PaddingBottom | S::PaddingLeft
        | S::PaddingInlineStart | S::PaddingInlineEnd
        | S::MarginTop | S::MarginRight | S::MarginBottom | S::MarginLeft
        | S::MarginInlineStart | S::MarginInlineEnd | S::BorderRadiusTopLeft
        | S::BorderRadiusTopRight | S::BorderRadiusBottomRight | S::BorderRadiusBottomLeft => Print(Length),
        S::LineHeight => Print(LineHeight),
        S::FontVariantNumeric => Print(Bits),
        S::ClipPath | S::CornerShape | S::BoxShadow | S::TextShadow | S::BackdropFilter | S::Filter | S::BackgroundImage | S::MaskImage
        | S::FontVariationSettings | S::FontFeatureSettings => Print(Text),
        S::FontFamily => Print(FontStack),

        S::LocalInsetTop | S::LocalInsetRight | S::LocalInsetBottom | S::LocalInsetLeft
        | S::TextUnderlineOffset => Print(Length),
        S::TintColor => Print(Color),
        S::PositionArea => Print(Keyword),
        S::PositionTryFallbacks => Print(Text),
        S::Transition | S::Animation => Print(Text),
        S::ExitAnimation | S::LayoutTransition => RemovalOrLayout,
        S::AnimationStartTime => AnimationStart,
        S::DragTimeline => Print(Text),
        S::ViewThatFits => Attribute,
        S::TranslateVelocity => Behaviour(MOTION),
        S::PressScale | S::PressOpacity | S::PressOpacityTo | S::PressBackgroundColor | S::PressColor | S::PressCursor => Behaviour(PRESS),
        S::PressHaptic => Print(Keyword),
        S::HoverEffect | S::ScrollEdgeEffect | S::ScrollEdgeEffectHidden | S::SmartInvert | S::ContentTransition | S::GlassTint | S::TintAdjustment
        | S::ControlSize | S::ControlCornerStyle | S::SymbolRendering | S::SymbolPalette | S::SymbolScale | S::SymbolColorRenderingMode | S::SymbolVariableValueMode | S::SymbolVariant | S::AllowsTightening | S::MaxTextSize | S::SymbolValue
        | S::SymbolEffect | S::Mode | S::SafeArea => Behaviour(NATIVE),
        S::HitSlopTop | S::HitSlopRight | S::HitSlopBottom | S::HitSlopLeft => Behaviour("a button's symmetric hit target extends through its ::before box"),
        S::Fill | S::Stroke | S::StopColor | S::FloodColor | S::LightingColor
        | S::StrokeDasharray | S::PaintOrder | S::MarkerStart | S::MarkerMid | S::MarkerEnd | S::SvgMask
        | S::AspectRatio | S::GridTemplateColumns | S::GridTemplateRows | S::GridColumn | S::GridRow
        | S::Transform | S::TransformOrigin | S::PerspectiveOrigin => Print(Text),
        S::Cx | S::Cy | S::R | S::X | S::Y | S::Rx | S::Ry | S::ColumnWidth
        | S::ContainIntrinsicHeight
        | S::ScrollPaddingTop | S::ScrollPaddingRight | S::ScrollPaddingBottom | S::ScrollPaddingLeft
        | S::ScrollMarginTop | S::ScrollMarginRight | S::ScrollMarginBottom | S::ScrollMarginLeft
        => Print(Length),
        S::StrokeWidth | S::StrokeDashoffset | S::ShapeMargin | S::TextStrokeWidth
        | S::Perspective | S::TextIndent | S::ColumnRuleWidth | S::BorderSpacing => Print(Px),
        S::StrokeMiterlimit | S::FillOpacity | S::StrokeOpacity | S::StopOpacity | S::FloodOpacity
        | S::Opacity | S::Scale | S::Order | S::ColumnCount | S::Widows | S::Orphans
        | S::ZIndex => Print(Number),
        S::CaretColor | S::TextStrokeColor | S::ColumnRuleColor | S::TextDecorationColor => Print(Color),
        S::FontStretch => Print(Percent),
        S::LineClamp => Print(Clamp),
        S::FontVariantLigatures => Print(Bits),
        S::StrokeLinecap | S::StrokeLinejoin | S::FillRule | S::TransformBox | S::VectorEffect
        | S::ClipRule | S::TextAnchor | S::DominantBaseline | S::MaskType | S::ColorInterpolationFilters
        | S::AlignContent | S::GridAutoFlow | S::JustifyItems | S::Direction | S::TextDecorationLine
        | S::TextOverflow | S::OverscrollBehaviorX | S::OverscrollBehaviorY | S::FieldSizing
        | S::ScrollSnapType | S::ScrollSnapAlign | S::ScrollbarWidth | S::ContentVisibility | S::InterpolateSize
        | S::ScrollBehavior | S::Visibility | S::PointerEvents | S::MixBlendMode | S::Isolation
        | S::TextTransform | S::BackgroundClip | S::BackfaceVisibility | S::BackgroundAttachment
        | S::Cursor | S::Resize | S::UserSelect | S::ColumnFill | S::ColumnRuleStyle | S::BreakBefore
        | S::BreakAfter | S::BreakInside | S::DynamicRangeLimit | S::TextBoxTrim | S::TextBoxEdge
        | S::OutlineStyle | S::WritingMode | S::FontVariantCaps | S::TextWrapStyle | S::FontOpticalSizing
        | S::ScrollTimelineAxis | S::ViewTimelineAxis | S::ScrollSnapStop | S::ImageRendering => Print(Keyword),
        S::WrapFlow => Behaviour("absolute exclusions need layout integration; Chrome does not implement wrap-flow"),
        S::Fit => Print(Text),
        S::Zoom => NotYet("zoom needs a web preview size and zoom projection"),
        S::OutlineWidth | S::OutlineOffset => Print(Px),
        S::OutlineColor => Print(Color),
        S::VerticalAlign | S::BaselineShift => NotYet("inline image and atom paint rows need the paragraph atom projection"),
        S::PlaceholderColor => Behaviour("the field paints its hint through ::placeholder"),
        S::TouchCallout | S::FontSmoothing => Print(Keyword),
        S::Rotate => Print(Text),
        S::RotateAxis => MergedInto(S::Rotate),
        S::TranslatePercent => MergedInto(S::Translate),
        S::Translate | S::TranslateZ => NotYet("only planar translations have a static printer"),
        S::AnimationTimeline | S::AnimationRange | S::TimelineScope | S::ScrollTimelineName
        | S::ViewTimelineName | S::ViewTimelineInset => Print(Text),
        S::AnimationTrigger => NotYet("starting an animation when a virtualized row first appears requires tracking its visibility"),
        S::ShapeOutside => NotYet("a structured value needing a dedicated CSS printer and browser cases"),
    }
}

const fn printed() -> usize {
    let (mut at, mut count) = (0, 0);
    while at < StyleId::COUNT {
        if let Disposition::Print(..) = disposition(StyleId::ALL[at]) {
            count += 1;
        }
        at += 1;
    }
    count
}

/// The CSS name declared by Contract, except legacy clamp and rows authored
/// through a shorthand. Their output names belong to this projection.
pub(crate) const fn css_name(id: StyleId) -> &'static str {
    match id {
        StyleId::PressHaptic => return "--exact-press-haptic",
        StyleId::DragTimeline => return "--exact-drag",
        StyleId::PlaceholderColor => return "--exact-placeholder",
        StyleId::PressOpacityTo => return "--exact-press-opacity",
        StyleId::PressScale => return "--exact-press-scale",
        StyleId::TouchCallout => return "-webkit-touch-callout",
        StyleId::FontSmoothing => return "-webkit-font-smoothing",
        StyleId::TintColor => return "color",
        StyleId::Rotate => return "rotate",
        StyleId::Translate => return "translate",
        StyleId::LineClamp => return "-webkit-line-clamp",
        StyleId::TextBoxEdge => return "text-box-edge",
        StyleId::VerticalAlign | StyleId::BaselineShift => return "vertical-align",
        StyleId::ColumnCount => return "column-count",
        StyleId::TextStrokeWidth => return "-webkit-text-stroke-width",
        StyleId::TextStrokeColor => return "-webkit-text-stroke-color",
        StyleId::ColumnRuleWidth => return "column-rule-width",
        _ => {}
    }
    // Resolve each row once at compile time. The first
    // matching spelling wins when the table lists aliases.
    const NAMES: [Option<&str>; StyleId::COUNT] = {
        let mut names = [None; StyleId::COUNT];
        let mut at = 0;
        while at < STYLE_NAMES.len() {
            let (name, from, target) = &STYLE_NAMES[at];
            let css = matches!(from.as_bytes(), [b'c', b's', b's', b' ', ..]);
            if let AttrTarget::Styles([row]) = target {
                let slot = *row as usize;
                if names[slot].is_none() && (css || matches!(name.as_bytes(), [b'-', b'-', ..])) {
                    names[slot] = Some(*name);
                }
            }
            at += 1;
        }
        names
    };
    NAMES[id as usize].expect("a printed style row needs a CSS name in STYLE_NAMES")
}

/// Every printed row with its CSS property, in row order.
pub(crate) const STYLES: [(StyleId, &str, Printer); printed()] = {
    let mut rows = [(StyleId::Width, "", Printer::Length); printed()];
    let (mut at, mut row) = (0, 0);
    while at < StyleId::COUNT {
        if let Disposition::Print(printer) = disposition(StyleId::ALL[at]) {
            rows[row] = (StyleId::ALL[at], css_name(StyleId::ALL[at]), printer);
            row += 1;
        }
        at += 1;
    }
    rows
};

pub(crate) fn unsupported(id: StyleId) -> String {
    if id == StyleId::ContentTransition {
        return "Omit -exact-content-transition on the web. Use font-variant-numeric=\"tabular-nums\" for a readout that updates in place.".into();
    }
    if id == StyleId::MaxTextSize {
        return "Remove -exact-max-text-size on the web. Only iOS stops text from growing there."
            .into();
    }
    if matches!(id, StyleId::AllowsTightening | StyleId::SymbolVariant) {
        for (name, _, target) in STYLE_NAMES {
            if matches!(target, AttrTarget::Styles([row]) if *row == id) {
                return format!("Remove {name} on the web. Only iOS and macOS support it.");
            }
        }
    }
    format!("The web publisher cannot emit the {} style", id.name())
}

/// Row `id` of `style` as one declaration, `name:value;`. `plan` resolves a
/// font stack. Unsupported rows are refused by name.
pub(crate) fn declaration(
    style: &StyleProps,
    id: StyleId,
    plan: &crate::plan::Plan,
) -> Result<String, String> {
    let mut css = own_declaration(style, id, plan)?;
    crate::tint::apply(plan, id, &mut css);
    Ok(css)
}

/// The declaration of a calculated `translate`. The browser resolves its lengths. The rows beside
/// `translate` print nothing, and other values have no calculation.
pub(crate) fn offset(id: StyleId, value: &exact_plan::Value) -> Option<Result<String, String>> {
    let rows = [
        StyleId::Translate,
        StyleId::TranslatePercent,
        StyleId::TranslateZ,
    ];
    let offset = Offset::read(rows.contains(&id).then(|| value.as_str())??)?;
    Some(match offset {
        Ok(offset) if id == StyleId::Translate => Ok(format!("translate:{};", offset.css())),
        Ok(_) => Ok(String::new()),
        Err(why) => Err(why.into()),
    })
}

/// A single declaration before resolving the accent across modes.
pub(crate) fn own_declaration(
    style: &StyleProps,
    id: StyleId,
    plan: &crate::plan::Plan,
) -> Result<String, String> {
    use Disposition::{AnimationStart, Attribute, MergedInto, RemovalOrLayout};
    if matches!(
        disposition(id),
        MergedInto(_) | RemovalOrLayout | AnimationStart | Attribute
    ) {
        return Ok(String::new());
    }
    let Disposition::Print(printer) = disposition(id) else {
        if id == StyleId::Translate {
            let axis = |px, pct| {
                if pct == 0.0 {
                    format!("{px}px")
                } else {
                    format!("{pct}%")
                }
            };
            let x = axis(style.translate.x, style.translate_percent.x);
            let y = axis(style.translate.y, style.translate_percent.y);
            return Ok(format!("translate:{x} {y};"));
        }
        if id == StyleId::TranslateZ && (style.translate_z == 0.0 || plan.facts.motion.enabled()) {
            return Ok(String::new());
        }
        // A custom property, which a rule of the element reads.
        let printer = match id {
            StyleId::PlaceholderColor => Some(Printer::Color),
            StyleId::PressOpacityTo | StyleId::PressScale => Some(Printer::Number),
            _ => None,
        };
        if let Some(printer) = printer {
            if !style.mask.has(id) {
                return Ok(String::new());
            }
            let text = value(style, id, printer, plan)?;
            return Ok(format!("{}:{text};", css_name(id)));
        }
        return Err(unsupported(id));
    };
    let text = value(style, id, printer, plan)?;
    // Symbol ink already reads the computed colour; currentcolor must not reset it.
    if id == StyleId::TintColor && (text.eq_ignore_ascii_case("currentcolor") || text == "unset") {
        return Ok(String::new());
    }
    if id == StyleId::ContentVisibility && (text == "visible" || text == "unset") {
        return Ok(String::new());
    }
    if id == StyleId::ContainIntrinsicHeight {
        if text == "auto" || text == "unset" {
            return Ok(String::new());
        }
        return Ok(format!("{}:auto {text};", css_name(id)));
    }
    // CSS Overflow 4 §5.1.1's legacy-compatible clamp requires both box properties.
    // Chrome exposes -webkit-line-clamp; the standard property is not enabled.
    if printer == Printer::Clamp && style.mask.has(id) && text != "none" {
        return Ok(format!("display:-webkit-box;-webkit-box-orient:vertical;overflow:hidden;-webkit-line-clamp:{text};"));
    }
    let mut css = format!("{}:{text};", css_name(id));
    // A sticky box stays in view at many offsets. Restoring its child as a scroll
    // anchor on Back can take the window to the box's original place in the page.
    if id == StyleId::PositionType && text == "sticky" && crate::page_scroll::selected(plan) {
        css.push_str("overflow-anchor:none;");
    }
    crate::motion::drags::declare(plan, style, id, &mut css);
    if id == StyleId::PositionArea && crate::css_sheet::named_positions(plan) {
        css.push_str(&format!("--exact-area:{text};"));
    }
    if id == StyleId::Fit && crate::text_fit::SCRIPT.selected(plan) {
        let limit = text.trim_start_matches("shrink ").trim_end_matches('%');
        css.push_str(&format!("--exact-text-fit:{limit};"));
    }
    if id == StyleId::FieldSizing && plan.facts.replies.fonts {
        // A `div` that draws a `textarea` follows its text only through this (`live_replies::FONTS`).
        let fit = if text == "content" { "none" } else { "initial" };
        css.push_str(&format!("--exact-fit:{fit};"));
    }
    if id == StyleId::FontSmoothing {
        // On macOS Firefox calls WebKit's antialiased setting grayscale.
        let moz = if text == "antialiased" {
            "grayscale"
        } else {
            &text
        };
        css.push_str(&format!("-moz-osx-font-smoothing:{moz};"));
    }
    // Safari reads only this name before 27.3.
    // https://webkit.org/blog/18661/webkit-features-for-safari-27-3/
    if id == StyleId::UserSelect {
        css.push_str(&format!("-webkit-user-select:{text};"));
    }
    if id == StyleId::Transition {
        if let (Some(drags), RowValue::Transitions(value)) =
            (crate::height_drag::selected(plan), style.get(id))
        {
            drags.choice_declaration(value, &mut css)?;
        }
    }
    Ok(css)
}

pub(crate) fn value(
    style: &StyleProps,
    id: StyleId,
    printer: Printer,
    plan: &crate::plan::Plan,
) -> Result<String, String> {
    if !style.mask.has(id) {
        return Ok(choose(id == StyleId::PressHaptic, "none", "unset").into());
    }
    if let Some((relative, value)) = style.relative.get(id) {
        let mut out = String::new();
        let font_math = matches!(
            relative,
            exact_kernel_style::style::relative::Unit::FontMath(_)
        );
        let hairline = Some("var(--exact-hairline, 1px)");
        if !exact_kernel_style::style::css::relative_into(&mut out, relative, value, hairline) {
            return Err(format!("relative style {} projection", id.name()));
        }
        if font_math {
            return comparison_css(plan, id, out);
        }
        return Ok(out);
    }
    let refused = || format!("style {} value projection", id.name());
    Ok(match (printer, style.get(id)) {
        (Printer::Keyword, RowValue::Enum(keyword)) if id == StyleId::TextBoxEdge => {
            exact_kernel_style::style::css::text_box_edge(keyword).into()
        }
        (Printer::Keyword | Printer::Color | Printer::Number, RowValue::Enum(keyword)) => {
            keyword.into()
        }
        (Printer::Color, RowValue::ColorValue(color)) => {
            let mut css = String::new();
            exact_kernel_style::gradient::color_css(&mut css, color);
            css
        }
        (Printer::Number, RowValue::Number(n)) if id == StyleId::StrokeMiterlimit => {
            crate::css_sheet::fmt_css_num(n.max(1.))
        }
        (Printer::Number, RowValue::Number(0.)) if id == StyleId::ColumnCount => "auto".into(),
        (Printer::Number, RowValue::Number(n)) => crate::css_sheet::fmt_css_num(n),
        // One factor sets both axes.
        (Printer::Number, RowValue::Vec2(v)) if v.x == v.y => crate::css_sheet::fmt_css_num(v.x),
        (Printer::Number, RowValue::Vec2(v)) => format!(
            "{} {}",
            crate::css_sheet::fmt_css_num(v.x),
            crate::css_sheet::fmt_css_num(v.y)
        ),
        (Printer::Px, RowValue::Number(0.)) if id == StyleId::Perspective => "none".into(),
        (Printer::Px, RowValue::Number(n)) => format!("{}px", crate::css_sheet::fmt_css_num(n)),
        (Printer::Percent, RowValue::Number(n)) => format!("{}%", crate::css_sheet::fmt_css_num(n)),
        (Printer::Clamp, RowValue::Number(0.)) => "none".into(),
        (Printer::Clamp, RowValue::Number(n)) => crate::css_sheet::fmt_css_num(n),
        (Printer::Length, RowValue::Dimension(dimension)) => {
            if let (StyleId::MaxWidth | StyleId::MaxHeight, Dimension::Auto) = (id, &dimension) {
                return Ok("none".into());
            }
            let mut css = String::new();
            exact_kernel_style::style::css::dimension_into(&mut css, &dimension);
            if matches!(dimension, Dimension::Compare(_)) {
                comparison_css(plan, id, css)?
            } else {
                css
            }
        }
        (Printer::LineHeight, RowValue::LineHeight(line)) => line.css(),
        (Printer::Bits, RowValue::Number(bits)) => bits_text(id, bits).ok_or_else(refused)?,
        (Printer::Text, RowValue::Number(degrees)) if id == StyleId::Rotate => {
            let angle = format!("{}deg", crate::css_sheet::fmt_css_num(degrees));
            match style.get(StyleId::RotateAxis) {
                RowValue::RotateAxis(axis) if axis.is_3d() => format!("{} {angle}", axis.css()),
                _ => angle,
            }
        }
        (Printer::Text, RowValue::Number(100.)) if id == StyleId::Fit => "none".into(),
        (Printer::Text, RowValue::Number(limit)) if id == StyleId::Fit => {
            format!("shrink {}%", crate::css_sheet::fmt_css_num(limit))
        }
        (Printer::Text, RowValue::PositionTryFallbacks(v)) => v.css(),
        (Printer::Text, RowValue::BackdropFilter(v)) => v.css(),
        (Printer::Text, RowValue::ClipPath(clip)) => {
            if let Some(name) = clip.url() {
                return crate::svg_refs::clip(plan, name);
            }
            clip.css()
        }
        (Printer::Text, RowValue::Filter(v)) => v.css(),
        (Printer::Text, RowValue::TextShadow(v)) => v.css(),
        (Printer::Text, RowValue::FontVariations(v)) => v.css(),
        (Printer::Text, RowValue::FontFeatures(v)) => v.css(),
        (Printer::Text, RowValue::BoxShadow(v)) => {
            for shadow in v.shadows() {
                if ![shadow.offset.x, shadow.offset.y, shadow.blur, shadow.spread]
                    .iter()
                    .all(|n| n.is_finite())
                {
                    return Err("box-shadow: lengths must be finite numbers in px".into());
                }
                if !matches!(
                    shadow.color,
                    exact_kernel_style::ColorValue::Fixed(_)
                        | exact_kernel_style::ColorValue::LightDark(..)
                        | exact_kernel_style::ColorValue::Wide(_)
                ) {
                    return Err("box-shadow: use a plain or light-dark colour".into());
                }
            }
            v.css()
        }
        (Printer::Text, RowValue::Animations(v)) => crate::keyframes::shorthand(plan, v),
        (Printer::Text, RowValue::Transitions(v)) => crate::height_drag::transition_css(v, plan)?,
        (Printer::Text, RowValue::BackgroundImage(image) | RowValue::MaskImage(image)) => {
            image.css()
        }
        (Printer::Text, RowValue::Paint(v)) => v.css(),
        (Printer::Text, RowValue::DashArray(v)) => v.css(),
        (Printer::Text, RowValue::PaintOrder(v)) => v.css(),
        (Printer::Text, RowValue::Marker(v)) => v.browser_css(),
        (Printer::Text, RowValue::AspectRatio(v)) => v.css(),
        (Printer::Text, RowValue::Tracks(v)) => v.css().into(),
        (Printer::Text, RowValue::Placement(v)) => v.css(),
        (Printer::Text, RowValue::Transform(v)) => v.css(),
        (Printer::Text, RowValue::TransformOrigin(v)) => v.css(),
        (Printer::Text, RowValue::AnimationTimeline(v)) => {
            if v.clock().is_some() {
                return Err(format!(
                    "{} has no CSS equivalent. Use auto for the document timeline or name a scroll timeline.",
                    v.css()
                ));
            }
            v.css()
        }
        (Printer::Text, RowValue::AnimationRange(v)) => v.css(),
        (Printer::Text, RowValue::DragTimeline(v)) => v.css(),
        (Printer::Text, RowValue::TimelineScope(v)) => v.css(),
        (Printer::Text, RowValue::TimelineName(v)) => v.css(),
        (Printer::Text, RowValue::ViewTimelineInset(v)) => v.css(),
        (Printer::Text, RowValue::CornerShape(shape)) => {
            let css = shape.css();
            if css.contains("-exact-") {
                return Err(format!("style {} value {css} has no CSS", id.name()));
            }
            css
        }
        (Printer::FontStack, RowValue::Number(handle)) => stack(plan, handle as usize)
            .ok_or_else(|| format!("style {} stack {handle} projection", id.name()))?,
        _ => return Err(refused()),
    })
}

/// Keyword bits as the row's keywords name them: the first is the zero value,
/// each later one a bit, lowest first.
fn bits_text(id: StyleId, bits: f64) -> Option<String> {
    let (names, bits) = (id.enum_names(), bits as u32);
    // `none` is the combined no-* bits, not a bit of its own.
    let names = if id == StyleId::FontVariantLigatures {
        names
            .iter()
            .copied()
            .filter(|n| *n != "none")
            .collect::<Vec<_>>()
    } else {
        names.to_vec()
    };
    if bits == 0 {
        return names.first().map(|n| n.to_string());
    }
    let set = (0..32).filter(|bit| bits & (1 << bit) != 0);
    set.map(|bit| names.get(bit + 1).copied())
        .collect::<Option<Vec<_>>>()
        .map(|n| n.join(" "))
}

fn quoted_css(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('<', "\\3c ")
    )
}

/// The name of a family in CSS. The page around an embedded app can have another family of that
/// name, so one with files of the app has a mark. A family without files is one of the system.
fn family_css(plan: &crate::plan::Plan, family: &exact_plan::FamiliesRow) -> String {
    let name = plan.str(family.name);
    match &plan.facts.embedded_faces {
        Some(faces) if family.faces.len > 0 => quoted_css(&format!("{name} {}", faces.mark)),
        _ => quoted_css(name),
    }
}

pub(crate) fn font_faces(
    plan: &crate::plan::Plan,
    assets: &crate::assets::Cache,
) -> Result<String, String> {
    use std::fmt::Write as _;
    let root = crate::embed_build::root(plan);
    let mut css = String::new();
    for family in &plan.families {
        let name = family_css(plan, family);
        for face in family.faces.iter().map(|id| plan.face(id)) {
            let authored = plan.str(face.source);
            let (asset, suffix) = crate::assets::local_asset(authored)
                .and_then(|(name, suffix)| Some((assets.get(name)?, suffix)))
                .ok_or_else(|| format!("Place the local font {authored} under assets/"))?;
            let weight = if face.weight == face.weight_max {
                face.weight.to_string()
            } else {
                format!("{} {}", face.weight, face.weight_max)
            };
            let stretch = if face.stretch_min == face.stretch_max {
                format!("{}%", f64::from(face.stretch_min) / 10.0)
            } else {
                format!(
                    "{}% {}%",
                    f64::from(face.stretch_min) / 10.0,
                    f64::from(face.stretch_max) / 10.0
                )
            };
            let style = if face.italic { "italic" } else { "normal" };
            // A browser tries the last rule first, and a mark is in every piece. The first piece
            // goes last, so that a mark on a common letter does not load another.
            for file in asset.files.iter().rev() {
                let source = quoted_css(&format!("{root}{}{suffix}", file.path));
                let range = match file.range.as_str() {
                    "" => String::new(),
                    range => format!(";unicode-range:{range}"),
                };
                write!(css, "@font-face{{font-family:{name};src:url({source}) format(\"woff2\");font-weight:{weight};font-stretch:{stretch};font-style:{style};font-display:swap{range}}}").unwrap();
            }
        }
    }
    Ok(css)
}

/// The CSS family list of the plan's stack `handle`.
fn stack(plan: &crate::plan::Plan, handle: usize) -> Option<String> {
    use exact_plan::StackMemberKind as K;
    let row = plan.stacks.get(handle)?;
    let members = row.members.iter().map(|id| {
        let member = plan.stack_member(id);
        match (member.kind, member.family) {
            (K::Family, Some(family)) => Some(family_css(plan, &plan.families[family.0 as usize])),
            (K::Family, None) => None,
            (kind, _) => Some(kind.name().to_string()),
        }
    });
    members.collect::<Option<Vec<_>>>().map(|m| m.join(","))
}
