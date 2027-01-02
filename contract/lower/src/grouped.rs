//! Contract expands a grouped list into sections with a header, a card of rows and a
//! footer (LLP 1084). The sheet precedes classes and authored attributes so either
//! can override its defaults. Each host supplies the metric values (LLP 1115.002 D6).
//! Rows span the card. Their padding is inside that width and the host draws the
//! separator as decoration without adding a layout box.

pub(crate) mod actions;
mod cell;
pub(crate) use cell::value_row;
pub(crate) mod count;
mod inputs;
mod inset;
use inset::look;
pub(crate) use inset::{list_space, section_margins, sheet, Look, Sheet, CARD_INSET};
mod lines;
mod messages;
pub(crate) use messages::folds;
mod native;
mod pair;
mod part;
mod required;
pub(crate) use required::REQUIRES;
mod section;
use section::section;
pub(crate) mod shadow;
mod title;
mod value;

use cell::{lines as cell_lines, one_line, stacks, standard, text_stack};
use inputs::{column_row, field_beside_label, field_kind, hidden, switch, text_field, Field};
use native::native_row;
pub(crate) use native::{margins_said, native_rows};
use part::{part, Count, Place};
use value::{grows, sized};

use crate::{err, swipe_rows, tags, LowerError};
use contract_syntax::{Attr, Expanded, Expr, Node, Owner, Span, TemplatePart};
use exact_kernel_style::StyleId;
use std::collections::HashSet;

/// Every `(tag, arm)` that owns a lifted state, resource or mutation, each
/// lowered in its arm's scope (`arm_scopes`).
pub(crate) fn declaration_arms(ex: &Expanded) -> HashSet<(u32, u8)> {
    let mut out = HashSet::new();
    for owner in ex
        .owners
        .iter()
        .chain(ex.requests.values().map(|(owner, _)| owner))
    {
        if let Owner::Arm { tag, arm } = *owner {
            out.insert((tag, arm));
        }
    }
    out
}

/// The colours the sheet writes that are one role on every platform (LLP
/// 1095 D2, LLP 1115 §3, LLP 1115.000 D3.1): its labels. The ones a
/// platform chooses (the ground, a card's fill, the separator, a header's
/// ink, a destructive row's, a symbol's and a checkmark's tint, which in
/// UIKit's list is `AccentColor`: the nearest `accent-color` or else the
/// platform's tint) are metrics. No row of the sheet is written (LLP
/// 1115.000 D2), so a host that draws the platform's own list reads each as
/// unsaid (`kernel/src/grouped.rs`): the values have no second copy.
const LABEL: &str = "-exact-label";
const SECONDARY: &str = "-exact-secondary-label";
const TERTIARY: &str = "-exact-tertiary-label";

/// The sizes the sheet writes are text styles (LLP 1115 D3, LLP 1115.000
/// D3.3), so its text follows the root font size as a hand-built list's
/// follows the platform's body size: a row and a header at the body style
/// (17 on iOS at the default size, 13 on the Mac, 16 on the web), a second
/// line at the subheadline (15, 11, 14). A footer's is the platform's choice
/// of style, a metric.
const BODY: &str = "-exact-body";
const SUBHEADLINE: &str = "-exact-subheadline";

use crate::metrics::grouped as metric;
use actions::{action_cell, disclosure};
use lines::{stack_lines, stack_of_lines};
pub(crate) use title::Follow;
use title::{line_start, starts_line, title_button, title_face};

/// The style a grouped list's attributes ask for: `None` for any other
/// element, and for a `list` of its author's own rows (`listStyle="none"`).
/// `listStyle` is a literal on `list` (it decides what the node is); a list's
/// `appearance` is no projection choice and is refused, naming `listStyle`.
pub(crate) fn style(tag: &str, attrs: &[Attr]) -> Result<Option<&'static str>, LowerError> {
    Ok(looks(tag, attrs)?.map(|look| look.style))
}

/// [`style`] with the words after it.
pub(crate) fn looks(tag: &str, attrs: &[Attr]) -> Result<Option<Look>, LowerError> {
    looks_for(tag, attrs, true)
}

fn looks_for(tag: &str, attrs: &[Attr], sidebars: bool) -> Result<Option<Look>, LowerError> {
    if tag == "list" {
        if let Some(a) = attrs.iter().rev().find(|a| a.name == "appearance") {
            let written = match &a.value {
                Expr::Str(v, _) => format!("`appearance=\"{v}\"`"),
                _ => "`appearance`".to_string(),
            };
            return err(
                "lower-grouped-list",
                format!("{written} on a `list`: a list's rows are chosen by `listStyle`, not `appearance`; write `listStyle=\"none\"` for rows of your own drawing, or `listStyle=\"inset-grouped\"` (`\"grouped\"`, `\"plain\"`) for a grouped list"),
                a.span,
            );
        }
    }
    let Some(named) = attrs.iter().rev().find(|a| a.name == "listStyle") else {
        return Ok(None);
    };
    if tag != "list" {
        return err(
            "lower-grouped-list",
            "`listStyle` chooses a `list`'s rows: write `list listStyle=\"inset-grouped\"`, `\"grouped\"`, `\"plain\"` or `\"none\"`",
            named.span,
        );
    }
    let named_style = match &named.value {
        Expr::Str(v, _) => v.as_str(),
        _ => {
            return err(
                "lower-grouped-list",
                "`listStyle` is a literal: the sheet Contract writes for the other hosts is chosen when the view compiles",
                named.span,
            )
        }
    };
    if named_style == "none" {
        return Ok(None);
    }
    if crate::collection::is_virtual_list(tag, attrs) && crate::collection::row_list(attrs) {
        return err(
            "lower-grouped-list",
            "A virtualized grouped list must stack sections vertically. Remove `display=\"flex\"` from the list.",
            named.span,
        );
    }
    look(named_style, named.span, sidebars).map(Some)
}

/// A sheet row's name mark: the lowering takes marked rows out before an
/// element's classes and puts them under them (`split`), so a class, like an
/// attribute, replaces the sheet. No authored name can carry it.
pub(crate) const MARK: &str = "ua:";
const BUTTON_CONTEXT: &str = "ua:button-context";
// A swipe moves the separator to its scroll. This mark stays on the authored row.
pub(crate) const ROW: &str = "ua:grouped-row";
pub(crate) const HEADING: &str = "ua:grouped-heading";
const SEPARATED: &str = "ua:grouped-row-separator";

/// What the sheet says of the platform's separator: `true` on the row it is under, `false` on the
/// title it starts at (`title::line_start`). The lowering sets `groupedRowSeparator`, which no
/// author can write.
pub(crate) fn row_separator(attrs: &[Attr]) -> Option<bool> {
    attrs
        .iter()
        .find(|a| a.name == SEPARATED)
        .map(|a| matches!(a.value, Expr::Bool(true, _)))
}

/// Rows and their detail accessories belong to the grouped list's press
/// face, unless the author explicitly requests a native button (LLP 1104 D2).
pub(crate) fn button_context(attrs: &[Attr]) -> Option<&str> {
    attrs.iter().find_map(|a| match (&*a.name, &a.value) {
        (BUTTON_CONTEXT, Expr::Str(context, _)) => Some(context.as_str()),
        _ => None,
    })
}

fn attr(name: &str, value: Expr, span: Span) -> Attr {
    Attr {
        name: format!("{MARK}{name}"),
        value,
        span,
        written: crate::IMPLIED,
    }
}

/// Remove the grouped-row sheet from a native button's face (LLP 1069.011 D5).
pub(crate) fn unsheet(children: &[Node]) -> Option<Vec<Node>> {
    fn strip(node: &mut Node) {
        if let Node::Element { attrs, .. } = node {
            attrs.retain(|a| !a.name.starts_with(MARK));
        }
        for list in node.child_lists_mut() {
            list.iter_mut().for_each(strip);
        }
    }
    let marked = Node::walk(children).any(|node| {
        matches!(node, Node::Element { attrs, .. } if attrs.iter().any(|a| a.name.starts_with(MARK)))
    });
    marked.then(|| {
        let mut children = children.to_vec();
        children.iter_mut().for_each(strip);
        children
    })
}

/// An element's sheet rows, unmarked, and its other attributes when it has
/// any sheet rows.
pub(crate) fn split(attrs: &[Attr]) -> (Vec<Attr>, Option<Vec<Attr>>) {
    if !attrs.iter().any(|a| a.name.starts_with(MARK)) {
        return (Vec::new(), None);
    }
    let mut sheet = Vec::new();
    let mut rest = Vec::with_capacity(attrs.len());
    for a in attrs {
        if let Some(stripped) = a.name.strip_prefix(MARK) {
            if ![
                BUTTON_CONTEXT,
                HEADING,
                ROW,
                SEPARATED,
                actions::ACTION_MARK,
                pair::PAIR,
                crate::system_spacing::WRAPPER,
            ]
            .contains(&a.name.as_str())
            {
                sheet.push(Attr {
                    name: stripped.to_owned(),
                    value: a.value.clone(),
                    span: a.span,
                    written: a.written,
                });
            }
        } else {
            rest.push(a.clone());
        }
    }
    (sheet, Some(rest))
}
fn s(name: &str, value: &str, span: Span) -> Attr {
    attr(name, Expr::Str(value.into(), span), span)
}
fn n(name: &str, value: f64, span: Span) -> Attr {
    attr(name, Expr::Number(value, span), span)
}
/// Row `name` at the metric `metric`.
fn m(name: &str, metric_name: &str, span: Span) -> Attr {
    s(name, &metric(metric_name), span)
}
/// The metric `metric_name` as a value.
fn mv(metric_name: &str, span: Span) -> Expr {
    Expr::Str(metric(metric_name), span)
}

// A computed fit can change after launch. Already cleared sides read zero.
pub(crate) fn may_cover_viewport(roots: &[Node]) -> bool {
    let Some(Node::Element { attrs, .. }) = roots.first() else {
        return false;
    };
    attrs.iter().any(|a| match (a.name.as_str(), &a.value) {
        ("viewport-fit", Expr::Str(value, _)) => value == "cover",
        ("viewport-fit", _) => true,
        _ => false,
    })
}

/// The list's own sheet, before its author's rows; `listStyle` is always
/// written, so a host finds a grouped list by its prop.
pub(crate) fn list_rows(
    list: inset::Sheet,
    span: Span,
    cover: bool,
    attrs: &[Attr],
    children: &[Node],
) -> Vec<Attr> {
    let style = if list.look.sidebar {
        "sidebar"
    } else {
        list.look.style
    };
    let ground = if style == "plain" {
        "ground-plain"
    } else {
        "ground"
    };
    let mut sheet = vec![
        if list.source {
            s("background-color", "transparent", span)
        } else {
            m("background-color", ground, span)
        },
        s("listStyle", style, span),
    ];
    for (row, value) in list_space(list.look, children, span) {
        let name = crate::vocab::style_longhand(row).expect("a padding has a name");
        sheet.push(attr(name, value, span));
    }
    // Start with one section in the list's 512-point bootstrap window.
    // A single-row estimate could build the entire feed before measurement.
    if crate::collection::is_virtual_list("list", attrs)
        && !attrs.iter().any(|a| a.name == "estimated-item-height")
    {
        sheet.push(n("estimated-item-height", 512., span));
    }
    if cover {
        sheet.extend(side_rows(attrs, &[], span));
    }
    let mut rows = split(&sheet).0;
    rows.extend(attrs.iter().filter(|a| a.name != CARD_INSET).cloned());
    // A host reads the style without the words after it.
    for a in rows.iter_mut().filter(|a| a.name == "listStyle") {
        a.value = Expr::Str(style.into(), a.value.span());
    }
    rows
}

/// A direct projection wins. Otherwise a class choice supplies a
/// literal projection only when the two arms agree.
pub(crate) fn grouped_choice(attrs: &[Attr], a: &[Attr], b: &[Attr]) -> Result<bool, LowerError> {
    if attrs.iter().any(|attr| attr.name == "listStyle") {
        return Ok(looks("list", attrs)?.is_some());
    }
    let first = looks("list", a)?;
    Ok(first.is_some() && first == looks("list", b)?)
}

pub(crate) fn side_rows(attrs: &[Attr], class: &[Attr], span: Span) -> Vec<Attr> {
    let mut sheet = Vec::new();
    // Leaving both sides to scroll insets gives full-width rows sideways travel.
    let rows: Vec<_> = attrs.iter().chain(class).flat_map(tags::rows).collect();
    // Either inline edge can occupy either side after a direction change.
    if rows.contains(&StyleId::PaddingInlineStart) || rows.contains(&StyleId::PaddingInlineEnd) {
        return sheet;
    }
    let left = !rows.contains(&StyleId::PaddingLeft);
    let right = !rows.contains(&StyleId::PaddingRight);
    let sized = rows
        .iter()
        .any(|row| matches!(row, StyleId::Width | StyleId::MinWidth | StyleId::MaxWidth));
    if (left || right) && sized && !rows.contains(&StyleId::BoxSizing) {
        sheet.push(s("box-sizing", "border-box", span));
    }
    if left {
        sheet.push(s(
            "padding-left",
            "var(--exact-safe-area-inset-left, 0px)",
            span,
        ));
    }
    if right {
        sheet.push(s(
            "padding-right",
            "var(--exact-safe-area-inset-right, 0px)",
            span,
        ));
    }
    sheet
}

impl crate::Lowerer<'_> {
    pub(crate) fn class_with_sides(
        &self,
        attrs: &[Attr],
        class: &[Attr],
        span: Span,
    ) -> Result<Vec<Attr>, LowerError> {
        let mut rows = split(&side_rows(attrs, class, span)).0;
        for a in class
            .iter()
            .filter(|a| !attrs.iter().any(|own| own.name == a.name))
        {
            if !matches!(
                a.name.as_str(),
                "padding" | "padding-inline" | "padding-block"
            ) {
                rows.push(a.clone());
                continue;
            }
            // Derived classes allow expressions. Validate before projecting a
            // single computed length onto each side, as attribute lowering does.
            crate::shorthands::computed_list(&a.name, &a.value, &|f| {
                self.fns.get(f).map(|(_, body)| *body)
            })?;
            let values = crate::shorthands::sides(&a.name, &a.value)?;
            let names = crate::shorthands::longhands(&a.name);
            for (i, name) in names.into_iter().enumerate() {
                let value = values.as_ref().map_or(&a.value, |v| &v[i]).clone();
                rows.push(Attr {
                    name,
                    value,
                    ..a.clone()
                });
            }
        }
        Ok(rows)
    }
}

type ResolveClassRows<'a> = dyn Fn(&[Attr]) -> Result<Option<(String, Vec<Attr>)>, LowerError> + 'a;

/// Finds the rows a node's `class` gives it (`Lowerer::class_rows`),
/// and filters inherited dials before admission and cell checks.
#[derive(Clone, Copy)]
pub(crate) struct ClassRows<'a> {
    pub(crate) rows: &'a ResolveClassRows<'a>,
    pub(crate) inspect: bool,
    pub(crate) without_inherited: &'a dyn Fn(&[Attr]) -> Option<Vec<Attr>>,
    pub(crate) cx: Option<&'a crate::cx::LowerCx>,
    /// Which titles the separators of these rows start at.
    pub(crate) follow: Follow,
}

impl ClassRows<'_> {
    pub(crate) fn expand(&self, attrs: &[Attr]) -> Result<Option<(String, Vec<Attr>)>, LowerError> {
        (self.rows)(attrs)
    }

    pub(crate) fn own<'a>(&self, attrs: &'a [Attr]) -> std::borrow::Cow<'a, [Attr]> {
        match (self.without_inherited)(attrs) {
            Some(kept) => std::borrow::Cow::Owned(kept),
            None => std::borrow::Cow::Borrowed(attrs),
        }
    }

    /// What an element's class writes.
    pub(crate) fn classed(&self, attrs: &[Attr]) -> Vec<Attr> {
        let class = self.expand(&self.own(attrs)).ok().flatten();
        class.map(|(_, rows)| rows).unwrap_or_default()
    }

    /// What an element's class and then its own attributes write; the last of a name counts.
    pub(crate) fn written(&self, attrs: &[Attr]) -> Vec<Attr> {
        let mut rows = self.classed(attrs);
        rows.extend(self.own(attrs).iter().cloned());
        rows
    }
}

/// A cleared class or inline margin reveals the section's own spacing.
pub(crate) fn section_margin(sheet: &mut [Attr], authored: &mut [Attr]) {
    let Some(top) = sheet.iter().find(|a| a.name == "margin-top") else {
        return;
    };
    let mut under = &top.value;
    for row in authored.iter_mut().filter(|a| a.name == "margin-top") {
        if crate::states::unset_in(&row.value) {
            row.value = crate::states::over(row.value.clone(), under);
            row.written &= !crate::states::metric_in(&row.value);
        }
        under = &row.value;
    }
    // UIKit adds six points above a bare card to the preceding margin. Use
    // padding so they do not collapse. Follow the same cases as the margin
    // when a header appears or a class clears its own value.
    if let Some(at) = sheet.iter().position(|a| a.name == "padding-top") {
        fn padding(value: &mut Expr) {
            match value {
                Expr::Ternary(_, a, b, _)
                | Expr::Match {
                    some: a, none: b, ..
                } => {
                    padding(a);
                    padding(b);
                }
                Expr::Let { body, .. } => padding(body),
                Expr::Str(name, _) if *name == metric("compact-section-top") => {
                    *name = metric("compact-padding-top");
                }
                _ => *value = Expr::Number(0., value.span()),
            }
        }
        let mut value = under.clone();
        // A block margin sets both edges. Project only its top here so
        // the padding fallback never becomes the bottom margin.
        for block in authored.iter().filter(|a| a.name == "margin-block") {
            value = crate::states::over(block.value.clone(), &value);
        }
        padding(&mut value);
        sheet[at].value = value;
    }
}

/// The list's children with the sheet written into them: each `section`'s
/// header, footer and rows, its rows wrapped in one `column` (the rounded
/// group the web draws; UIKit's section). `class` finds the rows a section's
/// `class` gives it.
pub(crate) fn sections(
    list: inset::Sheet,
    children: &[Node],
    class: ClassRows<'_>,
    declaration_arms: &HashSet<(u32, u8)>,
) -> Result<Vec<Node>, LowerError> {
    // A section made by a loop or a condition may stand first or follow others.
    let fixed_start = matches!(children.first(), Some(Node::Element { .. }));
    let mut sections = children
        .iter()
        .enumerate()
        .map(|(i, child)| {
            let position = fixed_start.then_some(i);
            over(child, &mut |node| {
                section(list, node, position, class, declaration_arms)
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if class.cx.and_then(|cx| cx.shortcut_platform) == Some("ios") {
        if list.look.readable {
            inset::align(
                &mut sections,
                exact_kernel_style::style::metrics::READABLE_ROW_INSET,
            );
        } else if list.look.style == "grouped" {
            inset::align(&mut sections, &metric("label-inset-edge"));
        }
    } else if list.source {
        inset::source_list(&mut sections, &actions::chevron(class.cx));
    }
    Ok(sections)
}

/// `node` with `f` applied to each element it is or holds through `if`,
/// `for` and `match`.
use cell::{over, stray_label, Stray};

fn is(node: &Node, name: &str) -> bool {
    matches!(node, Node::Element { tag, .. } if tag == name)
}

/// A symbol a prop or an expression names (`symbol:${name}`, a library
/// row's): a symbol, which one known only when it runs, so no accessory (a
/// row writes its chevron or checkmark literally). Its Apple name stands
/// for any.
const NAMED_SYMBOL: &str = "symbol";

/// A `symbol:` image source's Apple name, as the kernel names it; a source
/// a template writes (`symbol:${name}`) is [`NAMED_SYMBOL`].
fn symbol<'a>(cx: Option<&crate::cx::LowerCx>, node: &'a Node) -> Option<&'a str> {
    let Node::Element {
        tag, positional, ..
    } = node
    else {
        return None;
    };
    match (tag.as_str(), positional.first()) {
        ("image", Some(Expr::Str(src, _))) => {
            let role = src.strip_prefix("symbol:")?;
            // @ref LLP 1116.007 D3.1, LLP 1121 D10 — whichever way the role is spelled, or an icon.
            let role = match cx {
                Some(cx) => crate::icons::role_or_accessory(cx, role),
                None => exact_kernel_style::generated::symbol_role(role),
            }
            .unwrap_or(role);
            Some(match role {
                "forward-chevron" => "chevron.forward",
                "checkmark" => "checkmark",
                "info" => "info.circle",
                other => other.strip_prefix("sf/").unwrap_or(other),
            })
        }
        ("image", Some(Expr::Template(parts, _))) => match parts.first() {
            Some(TemplatePart::Text(text)) if text.starts_with("symbol:") => Some(NAMED_SYMBOL),
            _ => None,
        },
        _ => None,
    }
}

/// An accessory's image (D4): the chevron or the checkmark UIKit draws.
pub(crate) fn accessory(apple: &str) -> Option<&'static str> {
    match apple {
        "chevron.forward" | "chevron.right" => Some("disclosure"),
        "checkmark" => Some("checkmark"),
        _ => None,
    }
}

fn with(node: &Node, sheet: Vec<Attr>) -> Node {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = node
    else {
        return node.clone();
    };
    let mut rows = sheet;
    rows.extend(attrs.iter().cloned());
    Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: rows,
        children: children.clone(),
        span: *span,
        instance: *instance,
    }
}

/// A field whose authored `flex` is a number alone (`flex=1`, CSS's `1 1
/// 0%`) with no `flex-basis` after it, written as its grow and shrink: the
/// row's sheet keeps the basis. `None` for any other field.
fn grown_field(node: &Node) -> Option<Node> {
    let Node::Element { attrs, .. } = node else {
        return None;
    };
    let flex = attrs.iter().rposition(|a| a.name == "flex")?;
    let grow = match &attrs[flex].value {
        Expr::Str(v, _) => v.trim().parse::<f64>().ok()?,
        v => crate::values::numeric_literal(v)?,
    };
    if attrs[flex..].iter().any(|a| a.name == "flex-basis") {
        return None;
    }
    let mut node = node.clone();
    let Node::Element { attrs, .. } = &mut node else {
        return None;
    };
    let a = attrs.remove(flex);
    let longhand = |name: &str, value: f64| Attr {
        name: name.into(),
        value: Expr::Number(value, a.span),
        ..a.clone()
    };
    attrs.splice(
        flex..flex,
        [longhand("flex-grow", grow), longhand("flex-shrink", 1.0)],
    );
    Some(node)
}

/// `yes` where the boolean attribute `name` is true, else `otherwise`; a
/// bound one chooses as it changes.
fn by_flag(attrs: &[Attr], name: &str, yes: &str, otherwise: Expr, span: Span) -> Expr {
    flagged(attrs, name, Expr::Str(yes.into(), span), otherwise, span)
}

/// [`by_flag`] between two values.
fn flagged(attrs: &[Attr], name: &str, yes: Expr, otherwise: Expr, span: Span) -> Expr {
    match attrs.iter().rev().find(|a| a.name == name) {
        Some(Attr {
            value: Expr::Bool(true, _),
            ..
        }) => yes,
        Some(Attr {
            value: Expr::Bool(false, _),
            ..
        })
        | None => otherwise,
        Some(a) => Expr::Ternary(
            Box::new(a.value.clone()),
            Box::new(yes),
            Box::new(otherwise),
            span,
        ),
    }
}

/// The sheet's request for the platform's separator under a row.
fn separator(separated: bool, span: Span) -> Option<Attr> {
    separated.then(|| attr("grouped-row-separator", Expr::Bool(true, span), span))
}

/// A row and its direct parts: a cell's metrics (on iOS 52 high, 16 in, the
/// text at 56 after an icon; on the Mac 36 high with 10 around its content),
/// its separator, the icon, a value or subtitle in the secondary colour, an
/// accessory's size and colour, and what a `destructive` row is: red text
/// where the platform's list shows that, the platform's push button where
/// its form shows one (the Mac's, LLP 1115.002 D6).
/// A grouped list's row: the sheet's rows, without the look of an element
/// that yields it to the row (`row_look`).
pub(crate) fn row(node: &Node, separated: bool, class: ClassRows<'_>) -> Node {
    let adjusted = actions::setting_row(class, node);
    let node = adjusted.as_ref().unwrap_or(node);
    let paired = pair::laid_out(node, class);
    let node = paired.as_ref().unwrap_or(node);
    match crate::row_look::yielded(node) {
        Some(own) => styled(&own, separated, class),
        None => styled(node, separated, class),
    }
}

/// A `details` is one row: its summary is the cell, and its content stands under it at the
/// cell's inset. On iOS a line stands between the two, as between UIKit's cells. The other hosts
/// have none.
fn disclosed(node: &Node, separated: bool, class: ClassRows<'_>, mut sheet: Vec<Attr>) -> Node {
    let span = node.span();
    sheet.extend(separator(separated, span));
    let mut out = with(node, sheet);
    let Node::Element {
        children, instance, ..
    } = &mut out
    else {
        return out;
    };
    // `Lowerer::disclosure` refuses any other first child.
    if !children.first().is_some_and(|n| is(n, "summary")) {
        return out;
    }
    let content = children.split_off(1);
    children[0] = row(&children[0], false, class);
    if class.cx.is_some_and(|cx| !cx.native_scene) {
        // A browser draws its marker only while the summary is a list item.
        let flex =
            ["display", "flex-direction", "align-items", "gap"].map(|n| format!("{MARK}{n}"));
        if let Node::Element { attrs, .. } = &mut children[0] {
            attrs.retain(|a| !flex.contains(&a.name));
        }
    }
    if !content.is_empty() {
        let lined = class.cx.and_then(|cx| cx.shortcut_platform) == Some("ios");
        let (left, right) = if lined {
            ("margin-left", "margin-right")
        } else {
            ("padding-left", "padding-right")
        };
        let mut attrs = vec![
            s("box-sizing", "border-box", span),
            m(left, "row-inset", span),
            m(right, "row-padding-end", span),
            m("padding-bottom", "row-padding-block", span),
            s("font-size", BODY, span),
            s("color", LABEL, span),
        ];
        if lined {
            attrs.extend([
                m("padding-top", "row-padding-block", span),
                n("border-top-width", 1.0, span),
                s("border-top-style", "solid", span),
                m("border-top-color", "separator", span),
            ]);
        }
        children.push(Node::Element {
            tag: "column".into(),
            positional: Vec::new(),
            attrs,
            children: content.into(),
            span,
            instance: *instance,
        });
    }
    out
}

/// Lay a native `summary` out under its author's own rows, with the label beside the indicator
/// if it is `drawn`. A cell has its layout. The result is the gap between the children.
pub(crate) fn summary(attrs: &mut Vec<Attr>, drawn: bool, host: Option<&str>, span: Span) -> f64 {
    let cell = attrs.iter().any(|a| a.name.starts_with(MARK));
    // `grouped-row-gap` is the same on each host.
    let gap = if cell { 8.0 } else { 4.0 };
    if !cell {
        let mut sheet = vec![s("text-align", "start", span)];
        if drawn {
            sheet.extend([
                s("display", "flex", span),
                s("flex-direction", "row", span),
                s("align-items", "center", span),
                n("gap", gap, span),
            ]);
        }
        // Android's smallest touch target, and WinUI's chevron button. Padding counts toward it.
        let least = match host {
            Some("android") => Some(48.0),
            Some("windows") if drawn => Some(32.0),
            _ => None,
        };
        if let Some(least) = least {
            sheet.extend([
                s("box-sizing", "border-box", span),
                n("min-height", least, span),
            ]);
        }
        attrs.splice(0..0, sheet);
    }
    // A host centres a button's caption under a `direction` unless the alignment is written.
    let align = format!("{MARK}text-align");
    for a in attrs.iter_mut().filter(|a| a.name == align) {
        a.written = true;
    }
    gap
}

fn styled(node: &Node, separated: bool, class: ClassRows<'_>) -> Node {
    let Node::Element {
        tag,
        attrs,
        children,
        span,
        ..
    } = node
    else {
        return node.clone();
    };
    let span = *span;
    let mut context = Vec::new();
    if class.inspect || attrs.iter().any(|a| a.name == REQUIRES) {
        context.push(attr("grouped-row", Expr::Bool(true, span), span));
    }
    if tag == "button" {
        context.push(s("button-context", "grouped-list row", span));
    }
    if tag == "details" {
        return disclosed(node, separated, class, context);
    }
    // A native button row (LLP 1069.011) is the platform's control: only
    // the rows a native button takes, and its face left alone.
    let native = attrs
        .iter()
        .rev()
        .find(|a| a.name == "appearance")
        .is_some_and(|a| matches!(&a.value, Expr::Str(v, _) if v == "auto"));
    if native {
        return with(
            node,
            [context, native_row(span, margins_said(attrs))].concat(),
        );
    }
    // A destructive row's ink is the platform's (red in UIKit's list, the
    // label's in the Mac's form, whose button says it); a disabled row is the
    // tertiary label's grey, its symbols too, as UIKit draws one
    // (`GroupedListIOS.swift`).
    let tint = |plain: Expr| -> Expr {
        let ink = flagged(
            attrs,
            "destructive",
            mv("destructive-color", span),
            plain,
            span,
        );
        by_flag(attrs, "disabled", TERTIARY, ink, span)
    };
    let label = || Expr::Str(LABEL.into(), span);
    // @ref LLP 1116.019 D6 — a `button` row that is an action cell (a title, a symbol before
    // it at most, nothing at its trailing edge) is in the platform's action ink: the tint in
    // UIKit's list, as `List { Button }` and a hand-built action cell draw it. The kernel
    // reads the same shape (`GroupedRow::action`). A row that says whether it is selected is
    // a choice, whose mark comes and goes: never one.
    let choice = attrs.iter().any(|a| a.name == "aria-selected");
    let acting = tag == "button" && !choice && action_cell(class.cx, children);
    let ink = if acting {
        mv("action-color", span)
    } else {
        label()
    };
    // A destructive `button` row's shape, where the platform's form shows
    // its push button: the button's height, its title at the button's
    // padding and no wider than its words, and `appearance`, which is how a
    // host is told the platform draws it. Elsewhere each is the row's own.
    // A button keeps one shape while the app runs: under a computed flag the
    // row keeps its own, and only its ink changes.
    let destructive = tag == "button"
        && matches!(
            attrs.iter().rev().find(|a| a.name == "destructive"),
            Some(Attr {
                value: Expr::Bool(true, _),
                ..
            })
        );
    // The row's content starts at its inset; a leading symbol stands there
    // and its text after it, where the line under the row starts too
    // (`Kernel::grouped_separator`), so an author's start padding moves all
    // three, the symbol's slot whole.
    let start = mv("row-inset", span);
    // A `column` row keeps its direction (LLP 1116 D2): its children stack
    // as written, from the text's margin, centred in the cell's height, and
    // a subtitle cell's space above and below (on iOS 15, 52 high for one
    // line). One or two texts are the subtitle cell's lines, which the kernel
    // reads as one; anything else is the author's own layout.
    if column_row(tag, attrs) {
        let stack = cell_lines(children);
        let (height, padding) = cell::spacing(attrs, children, class, true, stack, span);
        let mut rows = context;
        rows.extend([
            s("display", "flex", span),
            s("flex-direction", "column", span),
            s("justify-content", "center", span),
            m("gap", if stack { "stack-gap" } else { "row-gap" }, span),
            s("box-sizing", "border-box", span),
            height,
            m("padding-left", "row-inset", span),
            m("padding-right", "row-padding-end", span),
            s("font-size", BODY, span),
            attr("color", tint(label()), span),
            s("text-align", "start", span),
        ]);
        rows.extend(padding);
        rows.extend(separator(separated, span));
        rows.extend(attrs.iter().cloned());
        let Node::Element {
            positional,
            instance,
            ..
        } = node
        else {
            unreachable!()
        };
        return Node::Element {
            tag: tag.clone(),
            positional: positional.clone(),
            attrs: rows,
            children: if stack {
                stack_lines(children, &class.written(attrs)).into()
            } else {
                children.clone()
            },
            span,
            instance: *instance,
        };
    }
    let stack = text_stack(class.cx, children);
    // Where the row itself is padded (`row-padding-block`), a stack's own
    // `lines-padding-block` is zero; skip it when the author wrote row padding.
    let lines = !stack
        && !attrs.iter().any(|a| {
            matches!(
                a.name.as_str(),
                "padding" | "padding-block" | "padding-top" | "padding-bottom"
            )
        });
    let standard = standard(class.cx, children);
    let (height, padding) = cell::spacing(
        attrs,
        children,
        class,
        false,
        standard && !destructive,
        span,
    );
    // A label beside a field: the row wraps, so where both do not fit (the accessibility text
    // sizes) the field goes under the label, as in a `Form`, rather than squeezing the label
    // to nothing.
    let field = field_beside_label(tag, children);
    let mut sheet = vec![
        s("display", "flex", span),
        s("flex-direction", "row", span),
        s("align-items", "center", span),
        m("gap", "row-gap", span),
        if destructive {
            m("min-height", "button-min-height", span)
        } else {
            height
        },
    ];
    sheet.extend(padding);
    sheet.extend([
        s("font-size", BODY, span),
        attr("color", tint(ink), span),
        s("text-align", "start", span),
        // A word longer than its line breaks rather than running over the
        // value beside it, as a UILabel's does.
        s("overflow-wrap", "break-word", span),
    ]);
    // The standard cell's labels hyphenate (UIListContentConfiguration's text has a
    // hyphenationFactor of 1, iOS 27: "Guest Ander-son"). An author's own content is a custom
    // cell's, whose UILabel's factor is 0: CSS's `manual`.
    if standard {
        sheet.push(s("hyphens", "auto", span));
    }
    if field.is_some() {
        sheet.push(s("flex-wrap", "wrap", span));
    }
    // Its box: the card's width and its insets inside it. A destructive
    // row the platform's form shows as its push button (the Mac's) is that
    // button's box instead, at the row's inset and the button's padding.
    if destructive {
        sheet.extend([
            m("box-sizing", "button-box-sizing", span),
            m("margin-left", "button-margin-inline", span),
            m("margin-right", "button-margin-inline", span),
            m("padding-left", "button-padding-start", span),
            m("padding-right", "button-padding-end", span),
            m("appearance", "button-appearance", span),
        ]);
    } else {
        sheet.extend([
            s("box-sizing", "border-box", span),
            attr("padding-left", start, span),
            m("padding-right", "row-padding-end", span),
        ]);
    }
    // A card-less section's rows draw no separator (§6.2).
    sheet.extend(separator(separated, span));
    sheet.extend(actions::mark(tag == "button", acting, span));
    // The title grows to push a value to the far edge; a push button's is
    // as wide as its words.
    let title_grow = || {
        if destructive {
            mv("button-title-grow", span)
        } else {
            Expr::Number(1.0, span)
        }
    };
    let mut texts = Count::Known(0);
    // Positions among the shown parts: a part written `display="none"` is
    // not the leading or the trailing one (D4).
    let shown: Vec<&Node> = children.iter().filter(|c| !hidden(c)).collect();
    let last = shown.len().saturating_sub(1);
    let mut at_shown = 0;
    let titled = title_button(class.cx, children);
    let counted = children.iter().any(count::is);
    let mut parts = Vec::with_capacity(children.len());
    let mut counts = Vec::with_capacity(children.len());
    for (k, child) in children.iter().enumerate() {
        let i = if hidden(child) {
            usize::MAX
        } else {
            at_shown += 1;
            at_shown - 1
        };
        let at = Place {
            i,
            last,
            stack,
            row_attrs: attrs,
            class,
            lines,
            field,
            titled: titled == Some(k),
            counted,
            tint: &tint,
            grow: &title_grow,
        };
        let before = texts.clone();
        parts.push(part(child, at, &mut texts));
        counts.push((before, texts.clone()));
    }
    if let Some(k) = line_start(children, class) {
        parts[k] = starts_line(&parts[k]);
    }
    let written = class.written(attrs);
    let parts = if cell::own_layout(&written).is_some() {
        parts
    } else {
        let align = written.into_iter().rfind(|a| a.name == "align-items");
        let mut parts = value::boxed(
            children,
            parts,
            &counts,
            class,
            align,
            lines,
            title_grow(),
            span,
        );
        value::label(&mut parts, class, span);
        parts
    };
    let Node::Element {
        tag,
        positional,
        span,
        instance,
        ..
    } = node
    else {
        unreachable!()
    };
    let mut rows = context;
    rows.extend(sheet);
    rows.extend(attrs.iter().cloned());
    Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: rows,
        children: parts.iter().map(|n| disclosure(class.cx, n)).collect(),
        span: *span,
        instance: *instance,
    }
}
