//! Conservative initial flow shape for opt-in variable-size collections: a
//! block list scrolls vertically; a flex row scrolls horizontally, CSS's
//! carousel (LLP 1070 H2).
use super::{err, tags, values::numeric_literal, LowerError, Lowerer};
use contract_syntax::{Attr, BinOp, Expr, IdCarrier, Node, Span, TemplatePart};
use contract_types::{Scope, Ty};
use exact_kernel_style::style::{
    calc, metrics::Column, relative, scale, theme, Dimension, StyleValue,
};
use exact_kernel_style::{StyleId, StyleMask, StyleProps};

/// Removing the grip alone can leave a right-to-left strip that Linux does not window.
pub fn strip_reorder_refusal(target: &str, span: Span) -> LowerError {
    LowerError {
        id: "lower-collection-reorder",
        span,
        message: format!(
            "{target} cannot reorder a horizontal strip. Target iOS or macOS, or remove `reorderdrop` and `reorderFor`. \
             To keep every clip mounted, also remove `virtualized` and options such as `estimated-item-width`. \
             On Linux, a strip that stays virtualized needs `direction=\"ltr\"` if the app can run from right to left."
        ),
    }
}

/// A fixed margin, in layout points or device pixels.
#[derive(Clone, Copy, PartialEq)]
enum WindowMargin {
    /// An absolute length in layout points.
    Points(f32),
    /// The display's one-device-pixel hairline.
    Hairline,
}

/// Normalize a `calc()` margin whose percentage coefficient is `0%` (e.g.
/// `calc(1px + 0%)`, `calc(0.1px + 0%)`) to plain `Dimension::Points`.
fn point_margin(d: Dimension) -> Dimension {
    let points = match &d {
        Dimension::Calc(0.0, px) => Some(*px),
        Dimension::Compare(c) => c
            .node()
            .and_then(|node| match node {
                calc::Node::Sum(terms) => match terms.as_slice() {
                    [calc::Node::Value(px, calc::Unit::Px), calc::Node::Value(0.0, calc::Unit::Percent)]
                    | [calc::Node::Value(0.0, calc::Unit::Percent), calc::Node::Value(px, calc::Unit::Px)] => {
                        Some(calc::narrow(*px))
                    }
                    _ => None,
                },
                _ => None,
            }),
        _ => None,
    };
    points.map_or(d, Dimension::Points)
}

/// Resolve a length token or math-over-tokens expression in an explicit host
/// `column`, matching `exact_kernel_style::style::theme::measure`.
fn measure_length_in(
    text: &str,
    table: &theme::Table,
    column: Column,
    depth: u8,
) -> Option<Box<str>> {
    let text = text.trim();
    if depth < 8 {
        if let Some(expr) = theme::math_with(text, |word| {
            measure_length_in(word, table, column, depth + 1).map(String::from)
        }) {
            return Some(expr.into());
        }
    }
    if text.is_empty() || text.contains([' ', '(', '#']) {
        return None;
    }
    let found = table
        .iter()
        .find(|e| e.kind == theme::Kind::Length && *e.name == *text);
    let defined = table.iter().any(|e| *e.name == *text);
    if let Some(entry) = found {
        let alias = entry.value.trim();
        if scale::is_base(alias) && depth < 8 {
            if alias == &*entry.name {
                return Some(scale::css(scale::of(alias, column)?).into());
            }
            return measure_length_in(alias, table, column, depth + 1);
        }
        if alias.contains('(') && depth < 8 {
            let bases = scale::named_in(alias);
            if !bases.is_empty() {
                let substituted = scale::substitute_with(alias, |base| {
                    measure_length_in(base, table, column, depth + 1).map(String::from)
                })?;
                let px = scale::fold(&substituted)?;
                return Some(format!("{}px", exact_num::Shortest32(px)).into());
            }
        }
        return Some(entry.value.clone());
    }
    if defined || !scale::is_base(text) {
        return None;
    }
    Some(scale::css(scale::of(text, column)?).into())
}

/// A fixed nonnegative margin that can be measured in every windowed row's
/// wrapper. A device pixel has one size across the display.
/// The margin of a windowed row. On a `terminal` an `lh` is one row of cells.
fn window_margin(value: &StyleValue, terminal: bool) -> Result<WindowMargin, &'static str> {
    let nonnegative = |points: f64| {
        if points < 0.0 {
            Err("is negative")
        } else if !(points as f32).is_finite() {
            Err("is outside the range of layout lengths")
        } else {
            Ok(WindowMargin::Points(points as f32))
        }
    };
    if let StyleValue::Number(n) = value {
        return nonnegative(*n);
    }
    let row = StyleId::MarginTop;
    let mut style = StyleProps::default();
    let (set, _) = theme::recorded(|| style.set_dynamic(row, value));
    set.map_err(|_| "does not resolve to a length")?;
    let margin = style.margin_top.clone();
    let margin = point_margin(if terminal { margin.in_rows() } else { margin });
    match (margin, style.relative.get(row)) {
        (_, Some((relative::Unit::Hairline, n))) => {
            debug_assert!(n == 1.0);
            if n < 0.0 {
                Err("is negative")
            } else {
                Ok(WindowMargin::Hairline)
            }
        }
        (Dimension::Points(n), None) => nonnegative(f64::from(n)),
        _ => Err("depends on layout"),
    }
}

/// Refuse publication at the first declaration until a target carries the port.
pub fn check_collection_port(file: &contract_syntax::File) -> Result<(), LowerError> {
    let Some(decl) = file.collections().first() else {
        return Ok(());
    };
    if let Some((error, _)) = contract_types::collection_count_error(file.collections().iter()) {
        return Err(LowerError {
            id: error.id,
            message: error.message,
            span: error.span,
        });
    }
    let name = &decl.name;
    Err(LowerError {
        id: "lower-collection-port",
        message: format!("this target cannot open the origin collection `{name}`"),
        span: decl.span,
    })
}

pub(super) fn is_virtual_list(tag: &str, attrs: &[Attr]) -> bool {
    tag == "list"
        && matches!(
            literal(attrs, "virtualized").map(|a| &a.value),
            Some(Expr::Bool(true, _))
        )
}

impl Lowerer<'_> {
    /// A vertical virtualized list's attributes with the row size its template
    /// states, when the author gives no estimate (@ref LLP 1277 D2).
    pub(super) fn derived_estimate(
        &self,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
    ) -> Option<Vec<Attr>> {
        if !is_virtual_list(tag, attrs)
            || row_list(attrs)
            || literal(attrs, "estimated-item-height").is_some()
        {
            return None;
        }
        let [Node::Each { body, .. }] = children else {
            return None;
        };
        let [Node::Element {
            attrs: row, span, ..
        }] = body.as_slice()
        else {
            return None;
        };
        // An unknown class is the row's own refusal.
        let class = self.class_rows(row).ok().flatten();
        let class = class.as_ref().map_or(&[][..], |(_, rows)| rows);
        let points = |name| {
            let a = literal(row, name).or_else(|| literal(class, name))?;
            super::values::numeric_literal(&a.value).filter(|n| *n >= 0.)
        };
        let most = points("max-height").unwrap_or(f64::INFINITY);
        let height = points("height").map_or(0., |n| n.min(most));
        // The size index counts in 1/64 points.
        let n = (height.max(points("min-height").unwrap_or(0.)) * 64.).round() / 64.;
        if n == 0. || n * 64. > f64::from(i32::MAX) {
            return None;
        }
        let mut attrs = attrs.to_vec();
        attrs.push(Attr {
            name: "estimated-item-height".into(),
            value: Expr::Number(n, *span),
            span: *span,
            written: false,
        });
        Some(attrs)
    }
}

/// Only the keyed overload seeks a virtualized list. The host resolves dynamic ids.
pub(super) fn check_reveal(view: &[Node], args: &[Option<&Expr>]) -> Result<(), LowerError> {
    let [Some(Expr::Str(target, span)), _, _, _, _, row, _] = args else {
        return Ok(());
    };
    let needs_row = matches!(
        row,
        Some(Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::Template(..))
    );
    if has_virtual_list(view, target, needs_row) {
        return Ok(());
    }
    let location = if needs_row {
        " inside a row (or remove `row=`)"
    } else {
        ""
    };
    err("type-scroll-into-view", format!("a keyed reveal needs a `list virtualized=true` with `id={target:?}`{location}. To reveal an element, use `scrollIntoView({target:?})` without a key"), *span)
}

/// Whether the view can hold a virtualized list with this id, inside a row if `in_a_row`.
pub(super) fn has_virtual_list(view: &[Node], target: &str, in_a_row: bool) -> bool {
    let mut stack = vec![(view, false)];
    while let Some((nodes, in_row)) = stack.pop() {
        for node in nodes {
            match node {
                Node::Children { .. } | Node::Slot { .. } => return true,
                Node::Element { tag, attrs, .. }
                    if is_virtual_list(tag, attrs) && (!in_a_row || in_row) =>
                {
                    if let Some(id) = literal(attrs, "id") {
                        if crate::routes::matches_id(&id.value, target) != Some(false) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
            // The closed components left by type checking cannot declare lists.
            // A slot fill can still supply one, possibly inside the component's loop.
            let nested = in_row || matches!(node, Node::Each { .. } | Node::Use { .. });
            stack.extend(
                node.child_lists()
                    .filter(|children| !children.is_empty())
                    .map(|children| (children, nested)),
            );
        }
    }
    false
}

fn literal<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a Attr> {
    attrs.iter().find(|a| a.name == name)
}
fn string(a: &Attr) -> Option<&str> {
    match &a.value {
        Expr::Str(s, _) => Some(s),
        _ => None,
    }
}

fn tile_grid(lower: &Lowerer<'_>, attrs: &[Attr], children: &[Node]) -> bool {
    // The list already has its class rows before the inline attributes.
    let list = |name: &str| attrs.iter().rev().find(|a| a.name == name);
    let layout = match list("display").and_then(string) {
        Some("grid") => list("grid-template-columns").is_some(),
        Some("flex") => {
            list("flex-wrap").and_then(string) == Some("wrap")
                && list("flex-direction").is_none_or(|a| string(a) == Some("row"))
        }
        _ => false,
    };
    let [Node::Each { body, .. }] = children else {
        return false;
    };
    let [Node::Element {
        tag, attrs: tile, ..
    }] = body.as_slice()
    else {
        return false;
    };
    let class = lower
        .class_rows(tile)
        .ok()
        .flatten()
        .map(|(_, rows)| rows)
        .unwrap_or_default();
    let rows = || tile.iter().rev().chain(class.iter().rev());
    let field = |name: &str| rows().find(|a| a.name == name);
    layout
        && list("id").is_some_and(|id| string(id) != Some(""))
        && tag != "dialog"
        && field("position").is_none_or(|a| matches!(string(a), Some("static" | "relative")))
        && field("display").is_none_or(|a| matches!(string(a), Some("flex" | "grid" | "block")))
        && ["width", "height"].iter().all(|name| {
            field(name)
                .and_then(|a| numeric_literal(&a.value))
                .is_some_and(|n| n.is_finite() && n > 0.)
        })
        && rows().all(|a| {
            let name = a.name.as_str();
            let sizes_box = name.starts_with("padding")
                || name.starts_with("border")
                    && (name.ends_with("-width")
                        || name.ends_with("-style")
                        || matches!(tags::attr(name), Some(tags::AttrTarget::Shorthand)))
                || matches!(
                    name,
                    "box-sizing"
                        | "flex"
                        | "flex-grow"
                        | "flex-shrink"
                        | "flex-basis"
                        | "min-width"
                        | "max-width"
                        | "min-height"
                        | "max-height"
                );
            !sizes_box || matches!(a.value, Expr::Number(..) | Expr::Str(..))
        })
}

/// Whether a virtualized list's attributes make it a row list: `display:
/// flex`, whose `flex-direction` is CSS's default `row`. Only literals
/// count; the collection's axis is fixed when it is created.
pub(super) fn row_list(attrs: &[Attr]) -> bool {
    literal(attrs, "display").and_then(string) == Some("flex")
}

/// `reach-margin` (@ref LLP 1145 D4): one or two literal nonnegative px or
/// % lengths, before and after, as the runner and list.js read them.
fn reach_margin(a: &Attr, virtualized: bool) -> Result<(), LowerError> {
    if !virtualized {
        return err("lower-list-virtualized", "`reach-margin` sets how far ahead of an edge a virtualized list's `reachstart` and `reachend` fire; it goes on `list virtualized=true`", a.span);
    }
    let length = |part: &str| {
        let part = part.to_ascii_lowercase();
        part.strip_suffix("px")
            .or_else(|| part.strip_suffix('%'))
            .is_some_and(|n| {
                super::intersect::css_number(n)
                    && n.parse::<f64>().is_ok_and(|n| n.is_finite() && n >= 0.0)
            })
    };
    match string(a) {
        Some(s)
            if (1..=2).contains(&s.split_ascii_whitespace().count())
                && s.split_ascii_whitespace().all(length) =>
        {
            Ok(())
        }
        _ => err("lower-reach-margin", "`reach-margin` takes a literal: one or two nonnegative px or % lengths, before and after, a % being of the list's port (for example \"200%\" or \"0px 800px\"); the default is one port, \"100%\"", a.span),
    }
}

/// Its arguments are the written label and the name to use when that is blank.
pub(super) const GRIP_NAME: &str = "@section-grip-name";

/// Whether the node makes only rows without a grip. A drag leaves them in their place.
fn stays(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => {
            matches!(tag.as_str(), "row" | "button" | "link")
                && !Node::walk(std::slice::from_ref(node)).any(|part| {
                    matches!(part, Node::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "reorderFor"))
                })
        }
        Node::Use { .. } | Node::Children { .. } => false,
        region => region.children().all(stays),
    }
}

// Match the expanded list before the grouped sheet inserts card columns (LLP 1215.004 D3).
// Returns the loop's item name, its list and its key.
fn section_grip(attrs: &[Attr], sections: &mut [Node]) -> Option<(String, Expr, Expr)> {
    fn part<'a>(
        node: &'a mut Node,
        name: &str,
        allowed: &[&str],
    ) -> Option<(&'a mut Vec<Attr>, &'a mut [Node])> {
        let Node::Element {
            tag,
            attrs,
            children,
            positional,
            ..
        } = node
        else {
            return None;
        };
        let content = match (name, positional.as_slice()) {
            ("text" | "strong", [_]) => true,
            ("image", [Expr::Str(s, _)]) => s == "symbol:reorder",
            ("image" | "text", _) => false,
            (_, args) => args.is_empty(),
        };
        (tag == name
            && content
            && attrs
                .iter()
                .all(|a| a.name == "testId" || allowed.contains(&a.name.as_str())))
        .then_some((attrs, children))
    }
    fn text(node: &mut Node) -> bool {
        matches!(part(node, "text", &[]), Some((_, [])))
    }
    fn header(node: &mut Node) -> bool {
        let Some((_, [title])) = part(node, "header", &[]) else {
            return false;
        };
        text(title) || matches!(part(title, "strong", &[]), Some((_, [])))
    }
    let size = |attrs: &[Attr], name| match literal(attrs, name)?.value {
        Expr::Number(n, _) if n.is_finite() => Some(n),
        _ => None,
    };
    let id = literal(attrs, "id").and_then(string)?;
    if id.trim().is_empty()
        || size(attrs, "height")? < 44.
        || !matches!(
            crate::grouped::style("list", attrs),
            Ok(Some("grouped" | "inset-grouped"))
        )
        || attrs.iter().any(|a| {
            a.written
                && !matches!(
                    a.name.as_str(),
                    "id" | "listStyle" | "height" | "testId" | "reorderdrop" | "cardInset"
                )
        })
    {
        return None;
    }
    let mut keyed = None;
    for section in sections {
        let (_, rows) = part(section, "section", &[])?;
        let rows = if rows.first_mut().is_some_and(header) {
            &mut rows[1..]
        } else {
            rows
        };
        if rows.is_empty() {
            return None;
        }
        for row in rows {
            if stays(row) {
                continue;
            }
            let Node::Each {
                var,
                key,
                list,
                body,
                ..
            } = row
            else {
                return None;
            };
            let item = match &*key {
                Expr::Member(record, ..) => &**record,
                key => key,
            };
            if !matches!(item, Expr::Ident(name, _) if name == var) || keyed.is_some() {
                return None;
            }
            keyed = Some((var, list, key, body));
        }
    }
    let (var, list, key, body) = keyed?;
    let [row] = body.as_mut_slice() else {
        return None;
    };
    let (row, [grip, title]) = part(row, "row", &["height"])? else {
        return None;
    };
    if size(row, "height")? < 44. || !text(title) {
        return None;
    }
    let span = grip.span();
    let (attrs, children) = part(
        grip,
        "box",
        &[
            "reorderFor",
            "width",
            "height",
            "touch-action",
            "aria-label",
            "aria-disabled",
        ],
    )?;
    if literal(attrs, "reorderFor").and_then(string) != Some(id)
        || literal(attrs, "touch-action").and_then(string) != Some("none")
        || size(attrs, "width")? != 44.
        || size(attrs, "height")? != 44.
    {
        return None;
    }
    match children {
        [] => (),
        [icon] => {
            let (dims, []) = part(icon, "image", &["width", "height", "alt"])? else {
                return None;
            };
            if size(dims, "width")? != 18. || size(dims, "height")? != 18. {
                return None;
            }
        }
        _ => return None,
    }
    let implied = |name: &str, value| Attr {
        name: name.into(),
        value,
        span,
        written: crate::IMPLIED,
    };
    attrs.push(implied("role", Expr::Str("button".into(), span)));
    attrs.push(implied("flex-shrink", Expr::Number(0., span)));
    let by_key = vec![
        TemplatePart::Text("Reorder ".into()),
        TemplatePart::Expr((*key).clone()),
    ];
    let by_key = Expr::Template(by_key, span);
    if let Some(a) = attrs.iter_mut().find(|a| a.name == "aria-label") {
        a.value = Expr::Call(GRIP_NAME.into(), vec![a.value.clone(), by_key], a.span);
    } else {
        attrs.push(implied("aria-label", by_key));
    }
    Some((var.clone(), list.clone(), key.clone()))
}

impl Lowerer<'_> {
    pub(super) fn reorder_sections(
        &mut self,
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
    ) -> Result<Option<Vec<Node>>, LowerError> {
        let Some(drop) = literal(attrs, "reorderdrop") else {
            return Ok(None);
        };
        let mut sections = children.to_vec();
        let shapes = &self.types.shapes;
        let key = section_grip(attrs, &mut sections).and_then(|(var, list, key)| {
            let (Ty::List(item) | Ty::BoundedList(item, _)) = scope.probe(&list, shapes).ok()?
            else {
                return None;
            };
            let mut inner = scope.clone();
            inner.push_each(&var, None, *item);
            inner.probe(&key, shapes).ok()
        });
        if key != Some(Ty::String) {
            return err(
                "lower-reorder-collection",
                "Give the grouped list an `id` and one section with `for item in strings key=item` or `for item in records key=item.id`. \
                 Give its row a 44 by 44 box with `touch-action=\"none\"` and `reorderFor` naming the list, then text. \
                 Set list and row heights to at least 44. \
                 Put a `row`, `button` or `link` without a grip before or after that loop, or in another section. \
                 To keep sections without reordering, remove `reorderdrop` and `reorderFor`. \
                 For a flat `list virtualized=true` without `listStyle` or `section`, use one direct `for` keyed by a string.",
                drop.span,
            );
        }
        if self.profile == crate::Profile::Terminal {
            return err(
                "lower-reorder-collection",
                "The terminal cannot reorder a grouped section. Remove `reorderdrop` and `reorderFor` or target iOS or web.",
                drop.span,
            );
        }
        if let Some(sites) = &mut self.sites {
            sites.section_reorder.get_or_insert(drop.span);
        }
        Ok(Some(sections))
    }

    fn window_margin_text(&self, text: &str) -> Result<(), String> {
        let takes = |kind, _| kind == theme::Kind::Length;
        let terminal = self.profile == super::Profile::Terminal;
        let check = |value: &str| window_margin(&StyleValue::Text(value.into()), terminal);
        if theme::measure(text, takes).is_none() {
            return check(text)
                .map(drop)
                .map_err(|why| format!("{text:?} {why}"));
        }
        let tables = self.window_margin_themes.get_or_init(|| {
            let count = self.theme.iter().map(|e| e.slices.len()).max().unwrap_or(0);
            (0..count.max(1))
                .map(|mode| {
                    theme::kinded(self.theme.iter().filter_map(|e| {
                        let kind = super::theme::kernel_kind(e.kind)?;
                        let value = e.slices.get(mode).unwrap_or(&e.value);
                        Some((
                            e.name.as_str(),
                            value.as_str(),
                            false,
                            kind,
                            !e.slices.is_empty(),
                        ))
                    }))
                })
                .collect()
        });
        let mut varies = false;
        for (host, column) in scale::COLUMNS {
            if terminal != (column == Column::Terminal) {
                continue;
            }
            let mut first = None;
            for table in tables {
                let _scope = theme::bind(table);
                let resolved = measure_length_in(text, table, column, 0)
                    .ok_or_else(|| format!("{text:?} does not resolve to a length on {host}"))?;
                let length = check(&resolved).map_err(|why| {
                    let place = if tables.len() > 1 {
                        " in an app mode"
                    } else {
                        ""
                    };
                    format!("{text:?} resolves to {resolved:?} on {host}{place}, which {why}")
                })?;
                varies |= *first.get_or_insert(length) != length;
            }
        }
        if varies {
            return Err(format!("{text:?} changes with the app's modes"));
        }
        Ok(())
    }

    fn window_margin_value(
        &self,
        value: &Expr,
        written: Option<&str>,
        row_names: [Option<&str>; 2],
    ) -> Result<(), String> {
        if let Some(n) = numeric_literal(value) {
            return window_margin(&StyleValue::Number(n), false)
                .map(drop)
                .map_err(|why| format!("{n} {why}"));
        }
        if let Expr::Str(text, _) = value {
            return self.window_margin_text(text);
        }
        if let Some(margins) = super::grouped::section_margins(value) {
            return margins
                .into_iter()
                .try_for_each(|value| self.window_margin_value(value, written, row_names));
        }
        let why = if value
            .walk()
            .any(|e| matches!(e, Expr::Ident(n, _) if row_names.contains(&Some(n.as_str()))))
        {
            "reads the row or its index"
        } else {
            "is computed at run time"
        };
        let value = written.map_or_else(|| "The expression".into(), |text| format!("`{text}`"));
        Err(format!("{value} {why}"))
    }

    fn fold_margin_templates(&self, attrs: &mut [Attr]) {
        for attr in attrs {
            if !matches!(
                attr.name.as_str(),
                "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left"
            ) {
                continue;
            }
            let span = attr.value.span();
            if let Some(folded) = super::keyframes::constant_template(&attr.value, &|name| {
                self.fns.get(name).copied()
            }) {
                attr.value = Expr::Str(folded, span);
            }
        }
    }

    /// `keep-mounted=keys` (@ref LLP 1010 §6.11): a list of row keys, each a
    /// string, number or bool or an option of one, as a `for`'s `key=` is.
    pub(super) fn bind_keep_mounted(
        &mut self,
        attr: &Attr,
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<exact_plan::BindingsRow>,
    ) -> Result<(), LowerError> {
        let (code, ty) = self.typed_code(&attr.value, scope, locals)?;
        let key = |t: &Ty| {
            matches!(
                t,
                Ty::String | Ty::Number | Ty::Bool | Ty::Enum(_) | Ty::Unknown
            )
        };
        let keys = match &ty {
            Ty::List(item) | Ty::BoundedList(item, _) => match item.as_ref() {
                Ty::Option(inner) => key(inner),
                item => key(item),
            },
            _ => false,
        };
        if !keys {
            return err(
                "lower-attr-type",
                format!("`keep-mounted` takes a list of row keys, each a string, number or bool (or an option of one, `none` naming no row), as the `for`'s `key=` gives them: `keep-mounted=[first(ids), ids.at(-1)]`; this is {ty}"),
                attr.span,
            );
        }
        bindings.push(super::prop_row(
            exact_kernel_style::PropId::KeepMounted,
            code,
            attr.written,
        ));
        Ok(())
    }

    // The list changes two slots of one owner together. Its range anchor is a canonical
    // identity, so it can still name the same row after an insertion.
    pub(super) fn bind_selection(&mut self, a: &Attr) -> Result<exact_plan::ActionsId, LowerError> {
        let Expr::Ident(name, span) = &a.value else {
            return err(
                "lower-attr-type",
                "List `bind` requires a state name.",
                a.span,
            );
        };
        let Some(&Ok(i)) = self.slot_names.get(name.as_str()) else {
            return err(
                "lower-attr-type",
                "Bind this list to a state of its own component.",
                *span,
            );
        };
        let slot = self.slots[i];
        let ty = self.b.plan().slot(slot).ty;
        if self
            .list_actions
            .targets
            .values()
            .any(|menu| menu.state == slot)
        {
            return err("lower-attr-type", "Use separate states for list `bind` and menu `bind` so opening the menu preserves selection.", a.span);
        }
        let anchor = format!("@anchor_{name}");
        if self.list_anchors.iter().any(|(state, _)| *state == i) {
            return err(
                "lower-attr-type",
                "Give each list its own state for `bind`.",
                *span,
            );
        }
        let string = self.ty_id(&Ty::String)?;
        let empty = self.b.constant(&exact_plan::Value::str(""));
        let origin = self.b.slot(&anchor, string, empty);
        self.list_anchors.push((i, origin));
        let mut body = exact_plan::asm::Asm::new();
        body.load_param(0)
            .store_slot(slot)
            .load_param(1)
            .store_slot(origin);
        let body = self.b.code(body);
        let setter = format!("@__bind_list_{name}");
        if let Some(sites) = &mut self.sites {
            sites.list_selection.get_or_insert(a.span);
            let declared = |name| crate::sites::Declared {
                name,
                span: a.span,
                instance: 0,
                component: None,
            };
            sites.slots.push(declared(anchor));
            sites.actions.push(declared(setter.clone()));
        }
        Ok(self.b.action(
            &setter,
            &[("keys", ty), ("anchor", string)],
            &[slot, origin],
            body,
        ))
    }

    /// Return, Delete and menu commands need at least one selected row.
    pub(super) fn selection_binding(
        &mut self,
        reader: &Attr,
        attrs: &[Attr],
        scope: &Scope,
        locals: u16,
    ) -> Result<exact_plan::BindingsRow, LowerError> {
        if let Some(own) = attrs.iter().find(|a| a.name == "aria-selected") {
            return err(
                "lower-attr-tag",
                "The `bind` of this list says which rows are selected. Remove `aria-selected`.",
                own.span,
            );
        }
        let held = self.holds_selection(reader, attrs, scope)?;
        let (held, _) = self.typed_code(&held, scope, locals)?;
        Ok(super::prop_row(
            exact_kernel_style::PropId::AccessibilitySelected,
            held,
            crate::IMPLIED,
        ))
    }

    /// Whether the list's `bind` names a row, which its `delete` needs.
    fn holds_selection(
        &self,
        delete: &Attr,
        attrs: &[Attr],
        scope: &Scope,
    ) -> Result<Expr, LowerError> {
        let Some(bind) = literal(attrs, "bind") else {
            return err(
                "lower-attr-tag",
                "On a `list`, `delete` runs for the rows that a person selected, and this list has no `bind` for them. Add `bind=` with a state for their keys, or write `delete=` on the row that a swipe deletes.",
                delete.span,
            );
        };
        let at = delete.span;
        let some = |keys: Expr| {
            let length = Expr::Call("length".into(), vec![keys], at);
            Expr::Binary(
                BinOp::Gt,
                Box::new(length),
                Box::new(Expr::Number(0.0, at)),
                at,
            )
        };
        let state = Box::new(bind.value.clone());
        Ok(match scope.probe(&bind.value, &self.types.shapes) {
            Ok(Ty::Option(held)) if matches!(*held, Ty::List(_) | Ty::BoundedList(..)) => {
                let keys = "selectedKeys".to_owned();
                Expr::Match {
                    subject: state,
                    some: Box::new(some(Expr::Ident(keys.clone(), at))),
                    var: keys,
                    none: Box::new(Expr::Bool(false, at)),
                    span: at,
                }
            }
            Ok(Ty::Option(_)) => Expr::Binary(BinOp::Ne, state, Box::new(Expr::None(at)), at),
            _ => some(bind.value.clone()),
        })
    }

    pub(super) fn check_collection(
        &mut self,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
        scope: &Scope,
        grouped: bool,
    ) -> Result<(), LowerError> {
        let virtualized = is_virtual_list(tag, attrs);
        if !virtualized {
            if let Some(edge) = attrs
                .iter()
                .find(|a| matches!(a.name.as_str(), "reachstart" | "reachend"))
            {
                return err(
                    "lower-collection-edge",
                    super::vocab::collection_edge_refusal(&edge.name),
                    edge.span,
                );
            }
        }
        if let Some(margin) = literal(attrs, "reach-margin") {
            reach_margin(margin, virtualized)?;
        }
        if let Some(keep) = literal(attrs, "keep-mounted") {
            if !virtualized {
                return err("lower-list-virtualized", "`keep-mounted` names rows a virtualized list keeps mounted wherever its window is; it goes on `list virtualized=true`, whose rows are the only ones that unmount", keep.span);
            }
            self.check_row_keys(keep, children, scope)?;
        }
        if let Some(bind) = literal(attrs, "bind").filter(|_| tag == "list") {
            if !virtualized {
                return err(
                    "lower-list-virtualized",
                    "List `bind` requires `virtualized=true` and one keyed loop.",
                    bind.span,
                );
            }
            self.check_row_keys(bind, children, scope)?;
        }
        if let Some(press) = literal(attrs, "press").filter(|_| tag == "list") {
            let primary = self
                .handler_target(press)
                .is_ok_and(|(_, _, _, tys)| Ty::list_action(tys));
            let bound = literal(attrs, "bind").is_some();
            if primary
                && (!bound
                    || !self
                        .row_key(children, scope)
                        .is_some_and(|ty| ty.is_string()))
            {
                return err("lower-handler-type", "A list press with a `ListActionEvent` needs `bind` and string row keys. Bind a virtualized list to its string selection.", press.span);
            }
        }
        let reorder = literal(attrs, "reorderdrop");
        if let Some(reorder) = reorder.filter(|_| !virtualized && !grouped) {
            if tag != "list" || !tile_grid(self, attrs, children) {
                return err("lower-reorder-collection",
                    "Use `reorderdrop` on a vertical `list virtualized=true` or, on iOS, Android and web, a `list` with a wrapping flex row or grid columns. \
                     Give the list an `id` and one direct `for` keyed by a string. \
                     Wrap each tile in one visible in-flow element with a fixed numeric width and height. Keep its sizing and padding fixed. \
                     Put borders with varying widths or styles on a child. \
                     Set each handle's `reorderFor` to the list's `id`.", reorder.span);
            }
            if let Some(sites) = &mut self.sites {
                sites.grid_reorder.insert(reorder.span);
            }
        }
        self.check_group(virtualized, attrs, children, scope)?;
        if reorder.is_some() {
            if let [Node::Each {
                var,
                index,
                list,
                key,
                ..
            }] = children
            {
                let shapes = &self.types.shapes;
                let item = match contract_types::infer(list, scope, shapes) {
                    Ok(Ty::List(item) | Ty::BoundedList(item, _)) => *item,
                    _ => Ty::Unknown,
                };
                let mut inner = scope.clone();
                inner.push_each(var, index.as_deref(), item);
                self.check_reorder_key(key, &inner)?;
            }
        }
        let Some(opt) = attrs.iter().find(|a| a.name == "virtualized") else {
            return Ok(());
        };
        if tag != "list" || !matches!(opt.value, Expr::Bool(..)) {
            return err(
                "lower-collection-opt-in",
                "`virtualized` requires a literal boolean on `list`",
                opt.span,
            );
        }
        if matches!(opt.value, Expr::Bool(false, _)) {
            return Ok(());
        }
        if let Some(id) = literal(attrs, "id") {
            self.check_visible_keys(id, children, scope)?;
        }
        let row = row_list(attrs);
        self.collection_axis(attrs, row, span, scope)?;
        if !row {
            crate::scroll_bounds::check_collection(attrs, self.cx.shortcut_platform, span)?;
        }
        // A class's rows are its literals: a percentage there is refused too.
        let mut own = attrs.to_vec();
        if let Some((_, rows)) = self.class_rows(attrs).ok().flatten() {
            own.extend(rows);
        }
        self.fold_margin_templates(&mut own);
        self.collection_inset(&own, row, scope)?;
        self.collection_flow(&own, attrs.len(), Some(row), [None; 2])?;
        // Each call of a shared body checks the rows that it supplies.
        if self.components.active_def.is_some() && matches!(children, [Node::Children { .. }]) {
            return Ok(());
        }
        self.check_window_rows(children, span)
    }

    /// Check what a virtualized list draws: one loop of one element in normal flow.
    pub(super) fn check_window_rows(
        &self,
        children: &[Node],
        span: Span,
    ) -> Result<(), LowerError> {
        let [Node::Each {
            var, index, body, ..
        }] = children
        else {
            return err(
                "lower-collection-template",
                "a virtualized list holds exactly one direct `for` and nothing beside it; a header, footer, loading or streaming row is a row of that `for`'s collection, appended by a derive (`contract vocab long-lists`)",
                span,
            );
        };
        self.check_nested(body, false)?;
        let [Node::Element { tag, attrs, .. }] = body.as_slice() else {
            return err("lower-collection-template", "a `for` in a virtualized list needs exactly one element flow root (wrap conditional or multiple roots in column)", span);
        };
        if tag == "dialog" {
            return err(
                "lower-collection-flow",
                "a virtual row root must participate in normal flow",
                span,
            );
        }
        // An unknown class is the node's own refusal; here it has no rows.
        let mut expanded = attrs.clone();
        if let Some((_, rows)) = self.class_rows(attrs).ok().flatten() {
            expanded.extend(rows);
        }
        self.fold_margin_templates(&mut expanded);
        self.collection_flow(&expanded, attrs.len(), None, [Some(var), index.as_deref()])
    }

    /// `reorderdrop`'s action takes the dragged row's key and the key it
    /// lands before as strings, and a host lifts no row keyed otherwise.
    fn check_reorder_key(&self, key: &Expr, scope: &Scope) -> Result<(), LowerError> {
        match scope.probe(key, &self.types.shapes) {
            Ok(ty) if !ty.is_string() && ty.is_complete() => err(
                "lower-reorder-key",
                format!("`reorderdrop` passes row keys as strings, so key this `for` by a string that identifies the item, not by a `{ty}`"),
                key.span(),
            ),
            _ => Ok(()),
        }
    }

    /// `reorderGroup` (@ref LLP 1094 D1): lists that share one exchange rows,
    /// so each takes the drop (`reorderdrop`), is named by its `id` in the
    /// drop's `ReorderEvent`, and keys its rows by strings, the keys a row
    /// carries from one list to another. A row list and a nested list are
    /// refused by their own reorder rules (LLP 1094 §7).
    fn check_group(
        &self,
        virtualized: bool,
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
    ) -> Result<(), LowerError> {
        let Some(group) = attrs.iter().find(|a| a.name == "reorderGroup") else {
            return Ok(());
        };
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        if !virtualized || !has("reorderdrop") || !has("id") {
            return err("lower-reorder-group", "`reorderGroup` joins lists that take a drop: give this `list virtualized=true` a `reorderdrop` and an `id`", group.span);
        }
        let [Node::Each {
            var,
            index,
            list,
            key,
            ..
        }] = children
        else {
            return Ok(());
        };
        let shapes = &self.types.shapes;
        let item = match contract_types::infer(list, scope, shapes) {
            Ok(Ty::List(item) | Ty::BoundedList(item, _)) => *item,
            _ => Ty::Unknown,
        };
        let mut inner = scope.clone();
        inner.push_each(var, index.as_deref(), item);
        match contract_types::infer(key, &inner, shapes) {
            Ok(t) if !t.is_string() && t.is_complete() => err("lower-reorder-group", format!("a grouped list's rows move between lists by their keys, so its `for` is keyed by a string, not a {t}: key it by the item's string id"), key.span()),
            _ => Ok(()),
        }
    }

    /// The type of the key of a list's one `for`.
    pub(super) fn row_key(&self, children: &[Node], scope: &Scope) -> Option<Ty> {
        let [Node::Each {
            var,
            index,
            list,
            key,
            ..
        }] = children
        else {
            return None;
        };
        let shapes = &self.types.shapes;
        let item = match contract_types::infer(list, scope, shapes) {
            Ok(Ty::List(item) | Ty::BoundedList(item, _)) => *item,
            _ => Ty::Unknown,
        };
        let mut inner = scope.clone();
        inner.push_each(var, index.as_deref(), item);
        inner.probe(key, shapes).ok()
    }

    /// A number never names a row keyed by a string (LLP 1010 §6.11).
    fn check_row_keys(
        &self,
        keep: &Attr,
        children: &[Node],
        scope: &Scope,
    ) -> Result<(), LowerError> {
        if !matches!(children, [Node::Each { .. }]) {
            return Ok(());
        }
        let shapes = &self.types.shapes;
        let kind = |t: &Ty| match t {
            Ty::String | Ty::Enum(_) | Ty::Id(_, IdCarrier::String) => Some("string"),
            Ty::Number | Ty::Id(_, IdCarrier::Number) => Some("number"),
            Ty::Bool => Some("bool"),
            _ => None,
        };
        fn items(t: &Ty) -> Option<&Ty> {
            match t {
                Ty::List(item) | Ty::BoundedList(item, _) => Some(item),
                _ => None,
            }
        }
        let bound = contract_types::infer(&keep.value, scope, shapes);
        let kept = match &bound {
            Ok(Ty::List(item) | Ty::BoundedList(item, _)) => match item.as_ref() {
                Ty::Option(inner) => kind(inner),
                item => kind(item),
            },
            _ => None,
        };
        let key_ty = self.row_key(children, scope);
        let keyed = key_ty.as_ref().and_then(kind);
        if keep.name == "bind" {
            let key = match &bound {
                Ok(Ty::Option(one)) if kind(one).is_some() => Some(one.as_ref()),
                Ok(Ty::Option(many)) => items(many),
                Ok(many) => items(many),
                _ => None,
            };
            let Some(item) = key else {
                return err(
                    "lower-attr-type",
                    "List `bind` needs a list of row keys, an optional list of row keys, or an optional row key to select one row at a time.",
                    keep.span,
                );
            };
            if keyed.is_none()
                || !key_ty
                    .as_ref()
                    .is_some_and(|ty| contract_types::can_unify(item, ty))
            {
                return err(
                    "lower-attr-type",
                    "Use the row's key type for the keys in the state bound by `bind`.",
                    keep.span,
                );
            }
            return Ok(());
        }
        match (kept, keyed) {
            (Some(kept), Some(keyed)) if kept != keyed => err("lower-attr-type", format!("`keep-mounted` names rows by the `for`'s key, a {keyed}; these keys are {kept}s and would name no row"), keep.span),
            _ => Ok(()),
        }
    }

    /// Whether `value` is a number of points: a literal one at least
    /// `least` (`positive`: more than it), or a computed one; a string could
    /// be `auto` or a percentage.
    fn points(&self, value: &Expr, scope: &Scope, positive: bool) -> bool {
        match (numeric_literal(value), value) {
            (Some(n), _) => n.is_finite() && if positive { n > 0.0 } else { n >= 0.0 },
            (None, Expr::Ternary(_, yes, no, _)) => {
                self.points(yes, scope, positive) && self.points(no, scope, positive)
            }
            (None, Expr::Str(..) | Expr::Bool(..)) => false,
            (None, value) => matches!(
                contract_types::infer(value, scope, &self.types.shapes),
                Ok(Ty::Number) | Err(_)
            ),
        }
    }

    /// The rules that make a list's axis CSS's and keep its index's starts
    /// prefix sums (LLP 1070 H2, §8): a row list is a
    /// flex row of a definite height that neither wraps,
    /// reverses nor spreads its items; its `gap` is a number of points the
    /// index counts between items. A vertical list is a block, where CSS lays
    /// out no gap.
    fn collection_axis(
        &self,
        attrs: &[Attr],
        row: bool,
        span: Span,
        scope: &Scope,
    ) -> Result<(), LowerError> {
        if let Some(display) = literal(attrs, "display") {
            if !matches!(string(display), Some("block" | "flex")) {
                return err("lower-collection-flow", "a virtualized list's `display` is a literal `block` (it scrolls vertically) or `flex` (a row that scrolls horizontally)", display.span);
            }
        }
        if let Some(direction) = literal(attrs, "flex-direction") {
            if !row {
                return err("lower-collection-flow", "`flex-direction` needs `display=\"flex\"` on a virtualized list; CSS ignores it on a block, and the list would silently scroll vertically", direction.span);
            }
            if string(direction) != Some("row") {
                return err("lower-collection-flow", "a virtualized flex list is a `flex-direction: row`; a reversed row is an inverted list, and a column is `display: block`", direction.span);
            }
        }
        let [own, other] = if row {
            ["estimated-item-width", "estimated-item-height"]
        } else {
            ["estimated-item-height", "estimated-item-width"]
        };
        if let Some(estimate) = literal(attrs, other) {
            return err("lower-collection-estimate", format!("`{other}` estimates the other axis; this list scrolls {}, so its estimate is `{own}`", if row { "horizontally" } else { "vertically" }), estimate.span);
        }
        if let Some(restoration) = literal(attrs, "scroll-restoration") {
            if !matches!(string(restoration), Some("auto" | "manual")) {
                return err("lower-attr-value", "`scroll-restoration` is `auto` (a nested list keeps where its reader left it) or `manual` (the app does)", restoration.span);
            }
        }
        if let Some(start) = literal(attrs, "scroll-start") {
            if !matches!(string(start), Some("start" | "end")) {
                return err("lower-attr-value", "`scroll-start` is `start` (the default) or `end` (the list opens at its last row)", start.span);
            }
        }
        let strip_drop = row && literal(attrs, "reorderdrop").is_some();
        if strip_drop {
            if let Some(group) = literal(attrs, "reorderGroup") {
                return err("lower-collection-reorder", "A horizontal strip moves items within one list. Remove `reorderGroup` or use vertical lists.", group.span);
            }
            if self.profile == super::Profile::Terminal {
                return Err(strip_reorder_refusal("The terminal", span));
            }
        }
        for gap in attrs
            .iter()
            .filter(|a| matches!(a.name.as_str(), "gap" | "row-gap" | "column-gap"))
        {
            if !row && numeric_literal(&gap.value) != Some(0.0) {
                return err("lower-collection-flow", format!("`{}` on a vertical virtualized list: it is a block, where CSS lays out no gap; space rows with a `margin-bottom` on the row root", gap.name), gap.span);
            }
            if row && !self.points(&gap.value, scope, false) {
                return err("lower-collection-flow", format!("`{}` on a virtualized row list is a nonnegative number of points, a literal or a computed number, which the list counts between its items", gap.name), gap.span);
            }
        }
        if !row {
            return Ok(());
        }
        if !literal(attrs, "height").is_some_and(|a| self.points(&a.value, scope, true)) {
            return err("lower-collection-cross", "a virtualized row list needs a `height` in points, a literal or a computed number: an auto height would be its tallest mounted item, which changes as items mount", span);
        }
        for a in attrs {
            let refusal = match a.name.as_str() {
                "flex-wrap" if string(a) != Some("nowrap") => Some("a wrapping virtualized list is a grid, which is not windowed"),
                "justify-content" if !matches!(string(a), Some("flex-start" | "normal")) => Some("main-axis alignment would move the items' starts; space items with a margin on the row root"),
                _ => None,
            };
            if let Some(reason) = refusal {
                return err(
                    "lower-collection-flow",
                    format!("`{}` on a virtualized row list: {reason}", a.name),
                    a.span,
                );
            }
        }
        Ok(())
    }

    // Component uses and slots have already expanded before lowering. Inspect
    // all arms, even currently inactive ones. A row may hold one virtualized
    // list, one level down, whose lifetime is the row's (LLP 1070 N1, N6); it
    // may not hold another, reorder, or scroll vertically without a literal
    // height, since a row's height is its content's and `flex` alone bounds
    // nothing there.
    fn check_nested(&self, nodes: &[Node], inner: bool) -> Result<(), LowerError> {
        for node in nodes {
            match node {
                Node::Element {
                    attrs,
                    children,
                    span,
                    ..
                } => {
                    // `virtualized` is a prop, which no `style` may hold.
                    let opt = attrs.iter().find(|a| a.name == "virtualized");
                    if let Some(opt) = opt.filter(|a| matches!(a.value, Expr::Bool(true, _))) {
                        if inner {
                            return err("lower-collection-depth", "virtualized lists nest one level deep: this list is inside a virtualized list that is itself in a virtualized list's row", opt.span);
                        }
                        if let Some(reorder) = attrs.iter().find(|a| a.name == "reorderdrop") {
                            return err(
                                "lower-collection-reorder",
                                "reordering is not built for a virtualized list in another's row",
                                reorder.span,
                            );
                        }
                        // Resolve `class=` before checking axis and literal bounds so inline overrides win.
                        let expanded = match self.class_rows(attrs).ok().flatten() {
                            Some((_, mut rows)) => {
                                rows.extend(attrs.iter().filter(|a| a.name != "class").cloned());
                                std::borrow::Cow::Owned(rows)
                            }
                            None => std::borrow::Cow::Borrowed(attrs.as_slice()),
                        };
                        let resolved_bound = |name: &str| {
                            expanded
                                .iter()
                                .rev()
                                .find(|a| a.name == name)
                                .is_some_and(|a| numeric_literal(&a.value).is_some_and(|n| n > 0.0))
                        };
                        let bounded = resolved_bound("height") || resolved_bound("max-height");
                        let row = expanded
                            .iter()
                            .rev()
                            .find(|a| a.name == "display")
                            .and_then(string)
                            == Some("flex");
                        if !row && !bounded {
                            return err("lower-collection-unbounded", "a virtualized list in a virtualized list's row needs a literal `height` or `max-height`: the row's height is its content's, so `flex` bounds nothing there", *span);
                        }
                        self.check_nested(children, true)?;
                        continue;
                    }
                    self.check_nested(children, inner)?;
                }
                node => {
                    for list in node.child_lists() {
                        self.check_nested(list, inner)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Main-axis padding on a virtualized list (@ref LLP 1010 §6.9): CSS's
    /// room before the first row and after the last, inside the scroll
    /// content. It takes what padding takes elsewhere (a number,
    /// `env(safe-area-inset-*)`, `calc(env(…) ± px)`), computed too: each
    /// host reports the padding it laid out with the list's offset.
    /// A percentage is refused: Apple's hosts place rows from the authored
    /// padding, which has no containing block to resolve one against.
    /// `scroll-padding` along the axis takes the same forms: the inset a
    /// `scrollIntoView` aligns within, which the runner reads from the
    /// list's style when the request is made.
    fn collection_inset(&self, attrs: &[Attr], row: bool, scope: &Scope) -> Result<(), LowerError> {
        let (ends, sides) = if row {
            (["left", "right"], [3, 1])
        } else {
            (["top", "bottom"], [0, 2])
        };
        let main_axis = |name: &str| {
            row && matches!(
                name,
                "padding-inline" | "padding-inline-start" | "padding-inline-end"
            ) || ["padding", "scroll-padding"].into_iter().any(|family| {
                name == family || ends.iter().any(|end| name == format!("{family}-{end}"))
            })
        };
        for a in attrs.iter().filter(|a| main_axis(&a.name)) {
            let main = match super::shorthands::sides(&a.name, &a.value)? {
                Some(pair) if a.name == "padding-inline" => pair,
                Some(four) if matches!(a.name.as_str(), "padding" | "scroll-padding") => {
                    sides.map(|i| four[i].clone()).to_vec()
                }
                _ => vec![a.value.clone()],
            };
            for value in &main {
                self.inset_value(a, value, scope)?;
            }
        }
        Ok(())
    }
    fn inset_value(&self, a: &Attr, value: &Expr, scope: &Scope) -> Result<(), LowerError> {
        match value {
            Expr::Str(s, _) if s.contains('%') => err("lower-collection-flow", format!("`{}` on a virtualized list is a length: a percentage resolves against the containing block's width, which the list's windowing does not follow; write points or `env(safe-area-inset-*)`", a.name), a.span),
            Expr::Str(..) | Expr::Number(..) => Ok(()),
            Expr::Ternary(_, yes, no, _) => {
                self.inset_value(a, yes, scope)?;
                self.inset_value(a, no, scope)
            }
            _ => match contract_types::infer(value, scope, &self.types.shapes) {
                Ok(Ty::Number) => Ok(()),
                // The value's own binding names a type error.
                Err(_) => Ok(()),
                Ok(_) => err("lower-collection-flow", format!("a computed `{}` on a virtualized list is a number (points): a computed string could be a percentage, which the list's windowing does not follow; choose between literal lengths instead", a.name), a.span),
            },
        }
    }

    fn collection_flow(
        &self,
        attrs: &[Attr],
        inline_count: usize,
        row: Option<bool>,
        row_names: [Option<&str>; 2],
    ) -> Result<(), LowerError> {
        let container = row.is_some();
        let horizontal = row == Some(true);
        let (inline, class) = attrs.split_at(inline_count);
        let mut sides = StyleMask::EMPTY;
        // Walk from highest precedence, as node lowering writes class rows
        // before inline rows. Each shorthand claims only its winning sides.
        for a in inline.iter().rev().chain(class.iter().rev()) {
            if !matches!(
                a.name.as_str(),
                "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left"
            ) {
                continue;
            }
            for (id, value) in super::shorthands::style_values(&a.name, &a.value)? {
                if sides.has(id) {
                    continue;
                }
                sides.set(id);
                if matches!(a.name.as_str(), "margin-right" | "margin-left") {
                    continue;
                }
                let val_span = value.span();
                let authored = self.margin_values.get(&a.span).filter(|(span, _)| {
                    span.source_id == val_span.source_id
                        && span.line <= val_span.line
                        && (span.line < val_span.line
                            || (span.col <= val_span.col && val_span.end_col <= span.end_col))
                });
                let written = authored.map(|(_, text)| text.as_ref());
                if let Err(why) = self.window_margin_value(&value, written, row_names) {
                    let (root, uniform) = if container {
                        ("virtualized list", "")
                    } else {
                        ("windowed row root", ", the same for every row")
                    };
                    return err(
                        "lower-collection-flow",
                        format!(
                            "a {root}'s `{}` must be one fixed nonnegative length{uniform}. {why}.",
                            a.name
                        ),
                        authored.map_or(val_span, |(span, _)| *span),
                    );
                }
            }
        }
        for a in attrs {
            let allowed = match a.name.as_str() {
                "position" => {
                    matches!(&a.value, Expr::Str(s, _) if s == "relative" || s == "static")
                }
                "display" if container => true, // `collection_axis`
                "flex-direction" | "flex-wrap" | "justify-content" | "direction" if horizontal => {
                    true // `collection_axis`
                }
                "display" => !matches!(&a.value, Expr::Str(s, _) if s == "contents"),
                "overflow" if container => {
                    matches!(&a.value, Expr::Str(s, _) if s == "scroll" || s == "auto")
                }
                // The main axis scrolls; the cross axis is `hidden`, as a
                // vertical list's `overflow-x` has always been.
                "overflow-y" | "overflow-x" if container => {
                    let main = if horizontal {
                        "overflow-x"
                    } else {
                        "overflow-y"
                    };
                    matches!(&a.value, Expr::Str(s, _) if if a.name == main { s == "scroll" || s == "auto" } else { s == "hidden" })
                }
                "gap" | "row-gap" | "column-gap" if container => true, // `collection_axis`
                "flex-direction" | "flex-wrap" | "grid-template-rows" | "grid-template-columns"
                    if container =>
                {
                    false
                }
                _ => true,
            };
            if !allowed && a.name == "position" && string(a) == Some("fixed") {
                return err("lower-collection-flow", "A virtualized row moves with its window. Put the fixed box outside the `list`.", a.span);
            }
            if !allowed
                && a.name == "position"
                && matches!(&a.value, Expr::Str(s, _) if s == "sticky")
            {
                // @ref LLP 1083 D5 — each row is laid out in a wrapper of its own.
                return err("lower-collection-flow", "a windowed row's root would stick only inside its own row: make a section one row, and its header `position: sticky` inside it", a.span);
            }
            if !allowed {
                return err("lower-collection-flow", format!("`{}` is not supported on this virtual collection flow root; absolute/overlapping rows and alternate container layouts are not windowed", a.name), a.span);
            }
        }
        Ok(())
    }
}
