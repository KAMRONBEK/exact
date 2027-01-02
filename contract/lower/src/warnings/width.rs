//! `lower-width-padding` (LLP 1116.009 D5): a box written `width="100%"` with horizontal
//! padding or a border, under the default `box-sizing: content-box`. The percentage is of
//! the content, so the box is as wide as its parent plus its padding and runs past it, and
//! past the phone's right side when the parent is the screen. For example,
//! `column padding=24 width="100%"` clips a page's right side. The repair is one of two
//! words: drop the width (a block or a stretched flex item fills its parent), or say
//! `box-sizing="border-box"`. Only what is certain is named. The width is exactly `100%` (a
//! smaller percentage may fit); the box is a container, a button its rows draw (a native
//! button's box is `border-box`), a text field or a link in a column (elsewhere a link is
//! inline on the web and takes no width); its parent takes the percentage of its own content (the window,
//! a block, or a column: a row's items shrink to fit, a grid's resolve against a cell); a
//! padding or border that is written with a positive size. A
//! computed value, a `class` the compiler would have to look through for an unnamed style,
//! a positioned box, or a `box-sizing` written either way is the benefit of the doubt.

use super::{calls::Calls, BOXES};
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Style lookup table built once per view walk when a file declares enough styles
/// that linear scanning would dominate.
pub(super) enum StyleIndex<'a> {
    Slice(&'a [StyleDecl]),
    Map(HashMap<&'a str, &'a [Attr]>),
}

impl<'a> StyleIndex<'a> {
    pub(super) fn new(styles: &'a [StyleDecl]) -> Self {
        if styles.len() < 8 {
            return Self::Slice(styles);
        }
        let mut map = HashMap::with_capacity(styles.len());
        for style in styles {
            map.entry(style.name.as_str())
                .or_insert(style.attrs.as_slice());
        }
        Self::Map(map)
    }

    #[inline]
    fn get(&self, name: &str) -> Option<&'a [Attr]> {
        match self {
            Self::Slice(styles) => styles
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.attrs.as_slice()),
            Self::Map(map) => map.get(name).copied(),
        }
    }
}

/// Borrowed view over an element's effective attributes, avoiding per-element `Vec`
/// allocations when an element writes no `class` attribute.
#[derive(Clone, Copy)]
enum AttrSlice<'a> {
    Direct(&'a [Attr]),
    Refs(&'a [&'a Attr]),
}

impl<'a> AttrSlice<'a> {
    #[inline]
    fn find_last(self, matches: impl Fn(&Attr) -> bool) -> Option<&'a Attr> {
        match self {
            Self::Direct(slice) => slice.iter().rev().find(|a| matches(a)),
            Self::Refs(refs) => refs.iter().rev().copied().find(|a| matches(a)),
        }
    }

    fn last(self, name: &str) -> Option<&'a Attr> {
        self.find_last(|a| a.name == name)
    }

    #[inline]
    fn for_each(self, f: impl FnMut(&'a Attr)) {
        match self {
            Self::Direct(slice) => slice.iter().for_each(f),
            Self::Refs(refs) => refs.iter().copied().for_each(f),
        }
    }
}

/// Resolved effective attributes without allocating when `attrs` has no `class`.
enum ResolvedAttrs<'a> {
    Plain(&'a [Attr]),
    Merged(Vec<&'a Attr>),
}

impl<'a> ResolvedAttrs<'a> {
    #[inline]
    fn as_slice(&self) -> AttrSlice<'_> {
        match self {
            Self::Plain(slice) => AttrSlice::Direct(slice),
            Self::Merged(refs) => AttrSlice::Refs(refs),
        }
    }
}

fn resolve_attrs<'a>(attrs: &'a [Attr], styles: &StyleIndex<'a>) -> Option<ResolvedAttrs<'a>> {
    if !attrs.iter().any(|a| a.name == "class") {
        return Some(ResolvedAttrs::Plain(attrs));
    }
    let mut all: Vec<&Attr> = Vec::with_capacity(attrs.len() + 4);
    for class in attrs.iter().filter(|a| a.name == "class") {
        let Expr::Ident(name, _) = &class.value else {
            return None;
        };
        all.extend(styles.get(name)?);
    }
    all.extend(attrs.iter().filter(|a| a.name != "class"));
    Some(ResolvedAttrs::Merged(all))
}

/// Names the style that brings every one of `rows` to the element at `span`, whose own attributes
/// are `attrs`. One edit there repairs each element of the class. Empty when no one style does.
pub(super) fn from_style(
    rows: &[&Attr],
    attrs: &[Attr],
    span: Span,
    styles: &StyleIndex<'_>,
) -> String {
    let brings = |name: &str| {
        let written = styles.get(name).unwrap_or_default();
        rows.iter()
            .all(|row| written.iter().any(|a| std::ptr::eq(a, *row)))
    };
    let style = attrs.iter().find_map(|a| match &a.value {
        Expr::Ident(name, _) if a.name == "class" && brings(name) => Some(name),
        _ => None,
    });
    let (Some(name), Some(row)) = (style, rows.first()) else {
        return String::new();
    };
    let elsewhere = match row.span.source_id == span.source_id {
        true => "",
        false => " of another file",
    };
    format!(
        ". This comes from `style {name}`, line {}{elsewhere}",
        row.span.line
    )
}

/// How the containing box lays out the children the walk gives it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Parent {
    /// The window or a block: a child's percentage width is of this box's content.
    Block,
    /// A column, whose percentage is the same and whose items are never inline.
    Column,
    /// Anything else, or nothing known: a row, a grid, a call that nothing reads.
    Other,
}

/// The tags whose children a percentage width is of; `scroll` is a block
/// with overflow, `form` a block.
fn container(tag: &str) -> bool {
    BOXES.contains(&tag) || matches!(tag, "scroll" | "form")
}

/// The rows a node is drawn with: its `class`'s style rows, then its own,
/// which win by coming last. `None` when the class is a choice or names no
/// style the file declares, which the walk cannot see through.
pub(crate) fn rows<'a>(attrs: &'a [Attr], styles: &'a [StyleDecl]) -> Option<Vec<&'a Attr>> {
    match resolve_attrs(attrs, &StyleIndex::Slice(styles))? {
        ResolvedAttrs::Plain(attrs) => Some(attrs.iter().collect()),
        ResolvedAttrs::Merged(rows) => Some(rows),
    }
}

/// The last row named `name` among `rows`.
pub(super) fn last<'a>(rows: &[&'a Attr], name: &str) -> Option<&'a Attr> {
    rows.iter().rev().find(|a| a.name == name).copied()
}

/// How a parent lays out its children: from its tag, and a `display` or
/// `flex-direction` it writes. A `list`'s sections are the grouped list's,
/// whose rows lowering places itself.
fn parent_of(tag: &str, rows: AttrSlice<'_>, in_list: bool) -> Parent {
    if !container(tag) || (tag == "section" && in_list) {
        return Parent::Other;
    }
    let text = |name: &str| match rows.last(name) {
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) => Some(Some(v.as_str())),
        Some(_) => None,
        None => Some(None),
    };
    let (Some(display), Some(direction)) = (text("display"), text("flex-direction")) else {
        return Parent::Other;
    };
    let column = match direction {
        Some(d) => d.starts_with("column"),
        None => tag == "column",
    };
    match display {
        None if matches!(tag, "row" | "column") => {
            if column {
                Parent::Column
            } else {
                Parent::Other
            }
        }
        None | Some("block") | Some("flow-root") => Parent::Block,
        Some("flex") | Some("inline-flex") if column => Parent::Column,
        _ => Parent::Other,
    }
}

/// What a side's padding or border is, as far as the walk can tell.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    /// Written as nothing, or not written.
    Nothing,
    /// Written with a size above zero.
    Some,
    /// Written, but not as a length this reads (a computed value, `env()`).
    Unknown,
}

/// A CSS length written plainly: a number, or a number with `px`, `rem`,
/// `em` or `%`.
fn length(token: &str) -> Is {
    let digits = token
        .strip_suffix("px")
        .or_else(|| token.strip_suffix("rem"))
        .or_else(|| token.strip_suffix("em"))
        .or_else(|| token.strip_suffix('%'))
        .unwrap_or(token);
    match digits.parse::<f64>() {
        Ok(n) if n > 0.0 => Is::Some,
        Ok(_) => Is::Nothing,
        Err(_) => Is::Unknown,
    }
}

/// A border's width: a length, drawn only with a line style beside it
/// (`1px solid …`); `none` or no style draws nothing.
fn border(value: &str) -> Is {
    let value = value.to_ascii_lowercase();
    let mut first = None;
    let mut styled = false;
    for t in value.split_whitespace() {
        if first.is_none() {
            first = Some(t);
        }
        if matches!(t, "none" | "hidden") {
            return Is::Nothing;
        }
        if matches!(
            t,
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge"
        ) {
            styled = true;
        }
    }
    match first.map(length) {
        Some(Is::Some) if styled => Is::Some,
        Some(Is::Nothing) | None => Is::Nothing,
        _ if styled => Is::Unknown,
        _ => Is::Nothing,
    }
}

/// Whether the written rows have a horizontal padding or border that is certainly
/// more than nothing. A side written with a value this does not read is not certain.
fn inset_written(rows: AttrSlice<'_>) -> bool {
    sides(rows).contains(&Is::Some)
}

/// Whether the written rows may have a padding or border at the left and at the right: one of a
/// size above zero, or of a value that only the build or the running app knows.
pub(super) fn may_inset(rows: &[&Attr]) -> [bool; 2] {
    let sides = sides(AttrSlice::Refs(rows));
    [0, 1].map(|i| sides[i] != Is::Nothing || sides[i + 2] != Is::Nothing)
}

/// The left padding, right padding, left border and right border of the written rows, in the order
/// they are written: a later `padding-left=0` takes back an earlier `padding=24`.
fn sides(rows: AttrSlice<'_>) -> [Is; 4] {
    let mut sides = [Is::Nothing; 4];
    rows.for_each(|a| {
        if !a.written {
            return;
        }
        let name = a.name.as_str();
        if !matches!(
            name,
            "padding"
                | "padding-inline"
                | "padding-left"
                | "padding-inline-start"
                | "padding-right"
                | "padding-inline-end"
                | "border"
                | "border-inline"
                | "border-left"
                | "border-right"
        ) {
            return;
        }
        match &a.value {
            Expr::Number(n, _) => {
                let is = if *n > 0.0 { Is::Some } else { Is::Nothing };
                match name {
                    "padding" | "padding-inline" => sides[..2].fill(is),
                    "padding-left" | "padding-inline-start" => sides[0] = is,
                    "padding-right" | "padding-inline-end" => sides[1] = is,
                    _ => {}
                }
            }
            Expr::Str(v, _) => {
                match name {
                    "border" | "border-inline" => {
                        sides[2..].fill(border(v));
                        return;
                    }
                    "border-left" => {
                        sides[2] = border(v);
                        return;
                    }
                    "border-right" => {
                        sides[3] = border(v);
                        return;
                    }
                    _ => {}
                }
                let mut toks = [""; 4];
                let mut count = 0usize;
                for t in v.split_whitespace() {
                    if count < 4 {
                        toks[count] = t;
                    }
                    count += 1;
                }
                match (name, count) {
                    // `padding: all`, `v h`, `t h b`, `t r b l`.
                    ("padding", 1) => sides[..2].fill(length(toks[0])),
                    ("padding", 2 | 3) => sides[..2].fill(length(toks[1])),
                    ("padding", 4) => (sides[1], sides[0]) = (length(toks[1]), length(toks[3])),
                    ("padding", _) => sides[..2].fill(Is::Unknown),
                    ("padding-inline", 1) => sides[..2].fill(length(toks[0])),
                    ("padding-inline", 2) => {
                        (sides[0], sides[1]) = (length(toks[0]), length(toks[1]))
                    }
                    ("padding-left" | "padding-inline-start", 1) => sides[0] = length(toks[0]),
                    ("padding-right" | "padding-inline-end", 1) => sides[1] = length(toks[0]),
                    _ => {}
                }
            }
            _ => {
                // A computed value: unknown for every side the row names.
                match name {
                    "padding" | "padding-inline" => sides[..2].fill(Is::Unknown),
                    "padding-left" | "padding-inline-start" => sides[0] = Is::Unknown,
                    "padding-right" | "padding-inline-end" => sides[1] = Is::Unknown,
                    "border" | "border-inline" => sides[2..].fill(Is::Unknown),
                    "border-left" => sides[2] = Is::Unknown,
                    "border-right" => sides[3] = Is::Unknown,
                    _ => {}
                }
            }
        }
    });
    sides
}

/// `lower-width-padding` over the whole view.
pub(super) fn width_padding<'a>(
    view: &'a [Node],
    styles: &'a StyleIndex<'a>,
    calls: &'a Calls<'a>,
    repeats: &'a Repeats,
    out: &mut Vec<LowerError>,
) {
    let mut padding = Padding {
        styles,
        calls,
        repeats,
        slots: BTreeMap::new(),
        seen: BTreeSet::new(),
        out,
    };
    padding.walk(view, (Parent::Block, false), &mut BTreeSet::new());
}

/// How the parent lays out some nodes, and whether they are in a `list`.
type Around = (Parent, bool);

struct Padding<'a, 'o> {
    styles: &'a StyleIndex<'a>,
    calls: &'a Calls<'a>,
    repeats: &'a Repeats,
    /// What is around the `children` in a body, a fill or a repeat, by its first node and what is around
    /// that. Each is walked once, however many calls lead to it.
    slots: BTreeMap<(*const Node, Around), BTreeSet<Around>>,
    seen: BTreeSet<(u32, u32, u32, u32)>,
    out: &'o mut Vec<LowerError>,
}

impl<'a> Padding<'a, '_> {
    fn region(&mut self, nodes: &'a [Node], around: Around) -> BTreeSet<Around> {
        let key = (nodes.as_ptr(), around);
        if nodes.is_empty() {
            return BTreeSet::new();
        }
        if let Some(known) = self.slots.get(&key) {
            return known.clone();
        }
        let mut slots = BTreeSet::new();
        self.walk(nodes, around, &mut slots);
        self.slots.insert(key, slots.clone());
        slots
    }

    /// [`Self::walk`], once for a list that several places hold.
    fn below(&mut self, nodes: &'a [Node], around: Around, slots: &mut BTreeSet<Around>) {
        if self.repeats.hold(nodes) {
            slots.extend(self.region(nodes, around));
        } else {
            self.walk(nodes, around, slots);
        }
    }

    /// Adds what is around each `children` among `nodes` to `slots`.
    fn walk(&mut self, nodes: &'a [Node], around: Around, slots: &mut BTreeSet<Around>) {
        let (parent, in_list) = around;
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    span,
                    ..
                } => {
                    let Some(resolved) = resolve_attrs(attrs, self.styles) else {
                        self.below(children, (Parent::Other, in_list), slots);
                        continue;
                    };
                    let all = resolved.as_slice();
                    let sized = match tag.as_str() {
                        "button" => drawn(all),
                        "link" => parent == Parent::Column,
                        "input" | "textarea" => text_field(tag, attrs),
                        tag => container(tag),
                    };
                    if let Some(width) = wide(all).filter(|_| parent != Parent::Other && sized) {
                        let style = from_style(&[width], attrs, *span, self.styles);
                        flag(tag, &style, *span, &mut self.seen, self.out);
                    }
                    let inside = (parent_of(tag, all, in_list), in_list || tag == "list");
                    self.below(children, inside, slots);
                }
                Node::Children { .. } => {
                    slots.insert(around);
                }
                Node::Use { children, .. } => match self.calls.read(node) {
                    Some((component, fill)) => {
                        for around in self.region(&component.view, around) {
                            slots.extend(self.region(fill, around));
                        }
                    }
                    None => self.below(children, (Parent::Other, in_list), slots),
                },
                node => {
                    for list in node.child_lists() {
                        self.below(list, around, slots);
                    }
                }
            }
        }
    }
}

/// Whether an `input` or a `textarea` is a field whose `box-sizing` is `content-box` on every
/// host. Browsers size a search field by its border box.
fn text_field(tag: &str, attrs: &[Attr]) -> bool {
    contract_syntax::input_control(tag, attrs).is_none()
        && (attrs.iter().filter(|a| a.name == "type"))
            .all(|a| matches!(&a.value, Expr::Str(kind, _) if kind != "search"))
}

/// Whether a button is certainly the author's own box, by `appearance` or by a row that no
/// native button keeps (`Lowerer::button_appearance`).
fn drawn(rows: AttrSlice<'_>) -> bool {
    match rows.last("appearance").map(|a| &a.value) {
        Some(Expr::Str(v, _)) => v == "none",
        Some(_) => false,
        None => rows
            .find_last(|a| {
                crate::tags::rows(a)
                    .into_iter()
                    .any(crate::fields::disables)
            })
            .is_some(),
    }
}

/// The `width` that makes a content-box container exactly as wide as its
/// parent's content, with padding or a border on top. What the compiler
/// added to an element is not the author's: only the written rows say the
/// width and the insets.
fn wide(rows: AttrSlice<'_>) -> Option<&Attr> {
    let width = rows.find_last(|a| a.written && a.name == "width")?;
    let full = matches!(
        &width.value,
        Expr::Str(v, _) if v.trim().strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()) == Some(100.0)
    );
    if !full || rows.last("box-sizing").is_some() {
        return None;
    }
    let flowing = match rows.last("position") {
        None => true,
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) => matches!(v.as_str(), "static" | "relative"),
        Some(_) => false,
    };
    // A `box-sizing` written either way is the author's own word; a box
    // placed out of the flow is not of its parent's content.
    (flowing && shown(rows) && inset_written(rows)).then_some(width)
}

/// `display="none"` shows nothing to overflow.
fn shown(rows: AttrSlice<'_>) -> bool {
    !matches!(
        rows.last("display"),
        Some(Attr { value: Expr::Str(v, _), .. }) if v == "none"
    )
}

fn flag(
    tag: &str,
    style: &str,
    span: Span,
    seen: &mut BTreeSet<(u32, u32, u32, u32)>,
    out: &mut Vec<LowerError>,
) {
    // A component used twice is inlined twice: one line for its source.
    if !seen.insert((span.source_id, span.line, span.col, span.end_col)) {
        return;
    }
    // A field without a width fills a column, but not a block.
    let repair = match tag {
        "input" | "textarea" => "say `box-sizing=\"border-box\"`",
        _ => "drop the width (a block or a stretched flex item fills its parent; give a `flex=1` field `min-width=0`) or say `box-sizing=\"border-box\"`",
    };
    out.push(LowerError {
        id: "lower-width-padding",
        message: format!("`width=\"100%\"` with padding is wider than its parent by the padding (the width is of the content, as in CSS's `content-box`), so it runs past its parent and, on a phone, past the screen's right side: {repair}{style}"),
        span,
    });
}

/// @ref LLP 1116.011 D2.4 — role text grows with accessibility sizes; px widths do not.
pub(super) fn text_px_width<'a>(
    view: &'a [Node],
    styles: &'a StyleIndex<'a>,
    calls: &'a Calls<'a>,
    lowered: &'a super::TextStyles,
    repeats: &'a Repeats,
    out: &mut Vec<LowerError>,
) {
    let mut texts = Texts {
        styles,
        calls,
        repeats,
        lowered,
        regions: BTreeMap::new(),
        seen: BTreeSet::new(),
        out,
    };
    let root = TextContext {
        inherited: Some(true),
        flex: Some(false),
        ..Default::default()
    };
    texts.walk(view, root, &Slots::new(), &mut Slots::new());
}

/// `inherit` and `unset` use the CSS parent even where `em` uses a native
/// control font. An unknown font is not evidence for a warning.
fn scaling_font(
    attr: Option<&Attr>,
    inherited: Option<bool>,
    em: Option<bool>,
    default: Option<bool>,
) -> Option<bool> {
    let Some(attr) = attr else {
        return default;
    };
    let value = if attr.name == "font" {
        Cow::Owned(crate::shorthands::component(&attr.value, "font", 1).ok()?)
    } else {
        Cow::Borrowed(&attr.value)
    };
    match value.as_ref() {
        Expr::Number(..) => Some(false),
        Expr::Str(s, _) => {
            use exact_kernel_style::style::{
                relative::{parse, Unit},
                StyleValue,
            };
            if StyleValue::text_unsets(s, exact_kernel_style::StyleId::FontSize) {
                return inherited;
            }
            if absolute_length(value.as_ref()).is_some() {
                return Some(false);
            }
            match parse(s) {
                Some((_, 0.0)) => Some(false),
                Some((Unit::Rem | Unit::TextStyle(_) | Unit::ScaledFont(_) | Unit::Ramp(_), _)) => {
                    Some(true)
                }
                Some((Unit::Em, _)) => em,
                _ => None,
            }
        }
        _ => None,
    }
}

/// Use the kernel's simplification: absolute CSS units and absolute math
/// become points; percentages, viewport lengths and environment reads do not.
fn absolute_length(value: &Expr) -> Option<f64> {
    use exact_kernel_style::style::Dimension;
    match value {
        Expr::Number(n, _) if n.is_finite() => Some(*n),
        Expr::Str(s, _) => {
            let token = s.trim_matches([' ', '\t', '\n', '\r', '\x0c']);
            if let Some(n) = token
                .strip_suffix("px")
                .or_else(|| token.strip_suffix("PX"))
                .and_then(exact_num::css_f64)
            {
                return Some(f64::from(exact_kernel_style::style::calc::narrow(n)));
            }
            if token
                .strip_suffix('%')
                .is_some_and(exact_num::is_css_number)
            {
                return None;
            }
            match Dimension::parse_calc(&format!("calc({s})")) {
                Some(Dimension::Points(n)) if n.is_finite() => Some(f64::from(n)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Relative bounds are only fixed when their basis is an authored absolute font.
fn fixed_bound(value: &Expr, font: Option<&Attr>) -> Option<f64> {
    use exact_kernel_style::style::relative::{parse, Unit};
    if let Some(n) = absolute_length(value) {
        return Some(n);
    }
    let Expr::Str(s, _) = value else { return None };
    match parse(s) {
        Some((_, 0.0)) => Some(0.0),
        Some((Unit::Em, n)) => {
            let font = font?;
            let size = if font.name == "font" {
                Cow::Owned(crate::shorthands::component(&font.value, "font", 1).ok()?)
            } else {
                Cow::Borrowed(&font.value)
            };
            Some(f64::from(n) * absolute_length(size.as_ref())?)
        }
        _ => None,
    }
}

#[inline]
fn literal_word(attr: &Attr, words: &[&str]) -> bool {
    matches!(&attr.value, Expr::Str(s, _) if {
        let trimmed = s.trim();
        words.iter().any(|w| trimmed.eq_ignore_ascii_case(w))
    })
}

/// Unknown positioning may hoist text to a different containing block.
fn in_flow(rows: AttrSlice<'_>) -> bool {
    rows.last("position")
        .is_none_or(|a| literal_word(a, &["static", "relative", "sticky", "initial", "unset"]))
}

fn known_display(rows: AttrSlice<'_>) -> bool {
    rows.last("display")
        .is_none_or(|a| literal_word(a, &["block", "flex", "grid", "initial", "unset"]))
}

/// Whether flex sizes the children's widths. Tag defaults precede the
/// effective rows; an unknown display or flex direction proves neither axis.
pub(crate) fn horizontal_flex<'a>(
    defaults: &[(exact_kernel_style::StyleId, &'a str)],
    last: impl Fn(&str) -> Option<&'a Attr>,
) -> Option<bool> {
    use exact_kernel_style::StyleId;
    let word = |name: &str, id: StyleId, initial: &'static str| -> Option<&'a str> {
        match last(name) {
            Some(Attr {
                value: Expr::Str(s, _),
                ..
            }) => Some(s.trim()),
            Some(_) => None,
            None => Some(
                defaults
                    .iter()
                    .find(|(row, _)| *row == id)
                    .map_or(initial, |(_, value)| *value),
            ),
        }
    };
    let display = word("display", StyleId::Display, "block")?;
    if display.eq_ignore_ascii_case("block")
        || display.eq_ignore_ascii_case("grid")
        || display.eq_ignore_ascii_case("initial")
        || display.eq_ignore_ascii_case("unset")
    {
        return Some(false);
    }
    if display.eq_ignore_ascii_case("flex") {
        let dir = word("flex-direction", StyleId::FlexDirection, "row")?;
        if dir.eq_ignore_ascii_case("row")
            || dir.eq_ignore_ascii_case("row-reverse")
            || dir.eq_ignore_ascii_case("initial")
            || dir.eq_ignore_ascii_case("unset")
        {
            return Some(true);
        }
        if dir.eq_ignore_ascii_case("column") || dir.eq_ignore_ascii_case("column-reverse") {
            return Some(false);
        }
    }
    None
}

/// [`horizontal_flex`] of the element that a call or a fill stands in, by its rows as written.
/// The rows of a list can stand in cards and swipe scrollers, which are not known here.
fn flex_around(tag: &str, rows: AttrSlice<'_>) -> Option<bool> {
    if matches!(tag, "list" | "section") {
        return None;
    }
    horizontal_flex(crate::tags::tag(tag)?.fixed_styles, |name| rows.last(name))
}

/// A row item can shrink from its width, but cannot grow past it with a
/// zero grow and auto basis. Shorthands replace both earlier longhands.
fn flex_keeps_width(rows: AttrSlice<'_>) -> bool {
    let (mut grow, mut auto_basis) = (Some(0.0), Some(true));
    rows.for_each(|attr| match attr.name.as_str() {
        "flex" => match crate::values::flex_longhands(&attr.value) {
            Some((n, _, basis)) => {
                grow = Some(n);
                auto_basis = Some(basis.trim().eq_ignore_ascii_case("auto"));
            }
            None => (grow, auto_basis) = (None, None),
        },
        "flex-grow" => {
            grow = if literal_word(attr, &["initial", "unset"]) {
                Some(0.0)
            } else {
                crate::values::numeric_literal(&attr.value)
            };
        }
        "flex-basis" => auto_basis = Some(literal_word(attr, &["auto", "initial", "unset"])),
        _ => {}
    });
    grow == Some(0.0) && auto_basis == Some(true)
}

/// Prove a fixed ceiling, not an exact used width. CSS 2.2 §10.4 applies
/// max-width before min-width, so an unknown minimum can lift either cap.
/// https://www.w3.org/TR/CSS22/visudet.html#min-max-widths
fn proven_width<'a>(
    rows: AttrSlice<'a>,
    font: Option<&Attr>,
    horizontal_flex: Option<bool>,
) -> Option<&'a Attr> {
    let absolute = rows
        .last("position")
        .is_some_and(|a| literal_word(a, &["absolute"]));
    if !known_display(rows) || !(in_flow(rows) || absolute) {
        return None;
    }
    let fixed = |name: &str| {
        let attr = rows.last(name)?;
        let n = fixed_bound(&attr.value, font).filter(|n| n.is_finite() && *n >= 0.0)?;
        attr.written.then_some((n, attr))
    };
    let width = if absolute || horizontal_flex == Some(false) || flex_keeps_width(rows) {
        fixed("width")
    } else {
        None
    };
    let mut ceiling = match (width, fixed("max-width")) {
        (Some(w), Some(m)) => Some(if m.0 < w.0 { m } else { w }),
        (w, m) => w.or(m),
    }?;
    // The automatic minimum cannot exceed a definite maximum or preferred width.
    if let Some(minimum) = rows.last("min-width").filter(|a| {
        !literal_word(a, &["auto"])
            && !matches!(&a.value, Expr::Str(s, _) if exact_kernel_style::style::StyleValue::text_unsets(s, exact_kernel_style::StyleId::MinWidth))
    }) {
        let n = fixed_bound(&minimum.value, font)?;
        if n > ceiling.0 {
            ceiling = (n, minimum);
        }
    }
    // A box one pixel wide holds text for a screen reader alone.
    (ceiling.0 > 1.0 && ceiling.0 < PHONE_WIDTH && ceiling.1.written).then_some(ceiling.1)
}

/// The width that content must fit without scrolling across, which is a small phone's
/// (WCAG 2.2, success criterion 1.4.10). Text that grows in a wider box wraps as it does there.
const PHONE_WIDTH: f64 = 320.0;

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct TextContext {
    /// Whether the inherited font scales.
    inherited: Option<bool>,
    inline: bool,
    svg: bool,
    web_only: bool,
    /// Whether the element around is a horizontal flex. Lowering does not know it at the root
    /// of a body or of a fill.
    flex: Option<bool>,
}

type Slots = BTreeSet<TextContext>;

struct Texts<'a, 'o> {
    styles: &'a StyleIndex<'a>,
    calls: &'a Calls<'a>,
    lowered: &'a super::TextStyles,
    repeats: &'a Repeats,
    /// What [`Texts::walk`] found in a body, a fill or a repeat, by its first node, its context and the
    /// `children` in it that hold text which scales.
    regions: BTreeMap<(*const Node, TextContext, Slots), (bool, Slots)>,
    seen: BTreeSet<(u32, u32, u32, u32)>,
    out: &'o mut Vec<LowerError>,
}

impl<'a> Texts<'a, '_> {
    fn region(&mut self, nodes: &'a [Node], context: TextContext, scaled: &Slots) -> (bool, Slots) {
        if nodes.is_empty() {
            return Default::default();
        }
        let key = (nodes.as_ptr(), context, scaled.clone());
        if let Some(known) = self.regions.get(&key) {
            return known.clone();
        }
        let mut slots = Slots::new();
        let scales = self.walk(nodes, context, scaled, &mut slots);
        self.regions.insert(key, (scales, slots.clone()));
        (scales, slots)
    }

    /// A body, with the fill of the call at each of its `children`.
    fn call(
        &mut self,
        body: &'a [Node],
        fill: &'a [Node],
        context: TextContext,
        scaled: &Slots,
        slots: &mut Slots,
    ) -> bool {
        let (scales, places) = self.region(body, context, &Slots::new());
        let filled: Slots = (places.into_iter())
            .filter(|place| {
                let (scales, outer) = self.region(fill, *place, scaled);
                slots.extend(outer);
                scales
            })
            .collect();
        // A box in the body can bound the text of the fill.
        if filled.is_empty() {
            scales
        } else {
            self.region(body, context, &filled).0
        }
    }

    /// [`Self::walk`], once for a list that several places hold.
    fn below(
        &mut self,
        nodes: &'a [Node],
        context: TextContext,
        scaled: &Slots,
        slots: &mut Slots,
    ) -> bool {
        if !self.repeats.hold(nodes) {
            return self.walk(nodes, context, scaled, slots);
        }
        let (scales, outer) = self.region(nodes, context, scaled);
        slots.extend(outer);
        scales
    }

    /// Returns whether `nodes` contain text whose known font scales. `scaled` says at which
    /// `children` they do, and each of those is added to `slots`.
    fn walk(
        &mut self,
        nodes: &'a [Node],
        context: TextContext,
        scaled: &Slots,
        slots: &mut Slots,
    ) -> bool {
        let inherited = context.inherited;
        let mut scales = false;
        for node in nodes {
            scales |= match node {
                Node::Element {
                    tag,
                    attrs,
                    positional,
                    children,
                    span,
                    instance,
                } => {
                    let svg = context.svg || tag == "svg";
                    if svg
                        && matches!(
                            tag.as_str(),
                            "defs" | "symbol" | "clipPath" | "mask" | "pattern" | "marker"
                        )
                    {
                        continue;
                    }
                    let resolved = resolve_attrs(attrs, self.styles);
                    let known_class = resolved.is_some();
                    let fallback: Vec<&Attr>;
                    let all = match &resolved {
                        Some(r) => r.as_slice(),
                        None => {
                            fallback = attrs.iter().filter(|a| a.name != "class").collect();
                            AttrSlice::Refs(&fallback)
                        }
                    };
                    let effective = self.lowered.get(&(*span, *instance, tag.clone()));
                    let layout = match effective {
                        Some(Some(style)) => AttrSlice::Direct(&style.layout),
                        _ => all,
                    };
                    if matches!(effective, Some(None))
                        || layout
                            .last("display")
                            .is_some_and(|a| literal_word(a, &["none"]))
                    {
                        continue;
                    }
                    let heading = tag == "text"
                        && matches!(all.last("role").map(|a| &a.value), Some(Expr::Str(v, _)) if v == "heading");
                    let field = matches!(tag.as_str(), "input" | "textarea")
                        && contract_syntax::input_control(tag, attrs).is_none();
                    let base = if (tag == "button" || field) && !context.web_only {
                        match effective.and_then(|s| s.as_ref()).and_then(|s| s.native) {
                            Some(true) if known_class => Some(true),
                            Some(false) if known_class => inherited,
                            None if known_class && drawn(all) => inherited,
                            _ => None,
                        }
                    } else {
                        inherited
                    };
                    let default = if !known_class {
                        None
                    } else if heading {
                        Some(true)
                    } else {
                        base
                    };
                    let font_row = match effective {
                        Some(Some(style)) => style.font.as_deref(),
                        _ => all.find_last(|a| matches!(a.name.as_str(), "font" | "font-size")),
                    };
                    let font = if matches!(effective, Some(None)) {
                        None
                    } else {
                        scaling_font(font_row, inherited, base, default)
                    };
                    let child_context = TextContext {
                        inherited: font,
                        flex: known_class.then(|| flex_around(tag, layout)).flatten(),
                        inline: !svg && tag == "text",
                        svg: svg && tag != "foreignObject",
                        web_only: context.web_only || tag == "foreignObject",
                    };
                    let child_scales = self.below(children, child_context, scaled, slots);
                    if svg {
                        continue;
                    }
                    let text = positional
                        .first()
                        .or_else(|| all.last("text").map(|a| &a.value));
                    let text_scales = if tag == "text" && text.is_some() {
                        font == Some(true) && !matches!(text, Some(Expr::Str(s, _)) if s.is_empty())
                    } else {
                        (field && font == Some(true)) || child_scales
                    };
                    let parent_axis = effective
                        .and_then(|s| s.as_ref())
                        .and_then(|s| s.parent_horizontal_flex)
                        .or(context.flex);
                    if let Some(bound) = proven_width(layout, font_row, parent_axis) {
                        if text_scales
                            && known_class
                            && !(tag == "text" && context.inline)
                            && self
                                .seen
                                .insert((span.source_id, span.line, span.col, span.end_col))
                        {
                            self.out.push(LowerError {
                            id: "lower-text-px-width",
                            message: format!("this box's absolute `{}` keeps its width bounded while its text can grow at accessibility sizes and may overrun it: express the width and its bounds in `rem` (for example, `{}=\"3rem\"`) so they follow the root font, or let the content determine the width. Native Apple controls use the Apple control font, which can scale with Dynamic Type; web controls inherit, and Linux control defaults are fixed", bound.name, bound.name),
                            span: *span,
                        });
                        }
                    }
                    text_scales
                        && known_class
                        && known_display(layout)
                        && in_flow(layout)
                        && tag != "dialog"
                        && layout.last("popover").is_none()
                }
                Node::Children { .. } => {
                    slots.insert(context);
                    scaled.contains(&context)
                }
                Node::Use { children, .. } => match self.calls.read(node) {
                    Some((component, fill)) => {
                        self.call(&component.view, fill, context, scaled, slots)
                    }
                    None => self.below(children, TextContext::default(), scaled, slots),
                },
                // Every list is walked, so not `any`.
                node => {
                    let mut yes = false;
                    for list in node.child_lists() {
                        yes |= self.below(list, context, scaled, slots);
                    }
                    yes
                }
            };
        }
        scales
    }
}
