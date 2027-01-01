//! A component that takes `style: sizing?` lets each call size it (`LLP 1223.001` D2).
//!
//! `component Title(value: string, style: sizing?)` places the style with `style=[style]` on
//! its outer element. For the properties that its calls set, each call passes a number that
//! chooses among the values the calls write, and a computed value beside it. The element reads
//! those numbers, so one body serves every call.

use super::view::{
    expr_mentions_free, outlives_condition, resolve_style_item, rows_to_keep, wrap_let_in_expr,
};
use super::{is_style_list, merge_attrs, reached};
use crate::ast::vnext::Unsized;
use crate::ast::{Attr, BinOp, Component, Expr, File, Node, Param, StyleDecl, TypeExpr, UnOp};
use crate::flex::{flex_component, FLEX_LONGHANDS, FLEX_SYNTAX};
use crate::parser::SyntaxError;
use crate::Span;
use std::collections::BTreeMap;

const STYLE: &str = "style";
const SIZING: &str = "sizing";

/// What a call may set, and whether the property takes a computed number. A call's `flex`
/// arrives as its longhands.
const PROPERTIES: [(&str, bool); 13] = [
    ("width", true),
    ("height", true),
    ("min-width", true),
    ("min-height", true),
    ("max-width", true),
    ("max-height", true),
    ("aspect-ratio", true),
    ("flex-grow", true),
    ("flex-shrink", true),
    ("flex-basis", true),
    ("align-self", false),
    ("grid-column", false),
    ("grid-row", false),
];

type Styles = BTreeMap<String, StyleDecl>;

/// The values that calls give one property.
struct Choices {
    property: &'static str,
    /// Whether the property takes a computed number.
    number: bool,
    /// Choice `n` is `values[n - 1]`. Choice zero leaves the property alone.
    values: Vec<Expr>,
    /// The choice of each call that sets the property, by the call's number.
    chosen: BTreeMap<usize, Expr>,
    computed: bool,
}

/// What the calls of one component set.
#[derive(Default)]
struct Calls {
    count: usize,
    rows: BTreeMap<&'static str, Choices>,
}

const CHOICE: &str = "@style:";

fn choice_prop(property: &str) -> String {
    format!("{CHOICE}{property}")
}

/// What an element declares for a size when no call chooses one.
pub(crate) fn unsized_value(value: &Expr) -> &Expr {
    match value {
        Expr::Ternary(_, unset, ..) if is_choice(value) => unsized_value(unset),
        _ => value,
    }
}

/// Whether a size is chosen by a call: `value` compares a call's number.
pub(crate) fn is_choice(value: &Expr) -> bool {
    let Expr::Ternary(below, ..) = value else {
        return false;
    };
    matches!(&**below, Expr::Binary(BinOp::Lt, by, ..)
        if matches!(&**by, Expr::Ident(name, _) if name.starts_with(CHOICE)))
}

fn computed_prop(property: &str) -> String {
    format!("{}{property}", super::COMPUTED_SIZE)
}

/// Whether `prop` is a number that a call passes for its style.
fn is_number(prop: &str) -> bool {
    prop.starts_with(CHOICE) || prop.starts_with(super::COMPUTED_SIZE)
}

/// The value of a size that a call leaves alone, as `none` clears one.
const UNSET: &str = "@unset";

fn is_unset(value: &Expr) -> bool {
    matches!(value, Expr::Ident(name, _) if name == UNSET)
}

/// The rows of a call before its style. A choice without another arm falls back to them.
fn unset_rows(span: Span) -> Vec<Attr> {
    let row = |&(name, _): &(&str, bool)| Attr {
        name: name.into(),
        value: Expr::Ident(UNSET.into(), span),
        span,
        written: true,
    };
    PROPERTIES.iter().map(row).collect()
}

pub(super) fn is_sizing(prop: &Param) -> bool {
    prop.name == STYLE
        && matches!(&prop.ty, Some(TypeExpr::Option(inner, _))
            if matches!(&**inner, TypeExpr::Named(name, _) if name == SIZING))
}

/// The components that calls may size, before [`apply`] replaces their prop. A `sizing` type
/// that the file declares or imports keeps its own meaning.
pub fn sized_components(file: &File) -> impl Iterator<Item = &Component> {
    let vocabs = file.names.vnext().map(|v| &v.enum_vocabs);
    let own = file.shapes.iter().any(|s| s.name == SIZING)
        || file.enums.iter().any(|e| e.name == SIZING)
        || vocabs.is_some_and(|v| v.contains_key(SIZING))
        || (file.uses.iter().flat_map(|u| &u.names)).any(|n| n.local() == SIZING);
    let sized = move |c: &&Component| !own && c.props.iter().any(is_sizing);
    file.components.iter().filter(sized)
}

/// Refuse a style named `style` in a program with a component that takes `style: sizing?`,
/// where the name in a `style=[style]` is the size that a call passes.
pub fn check_style_name(files: &[&File]) -> Result<(), SyntaxError> {
    let Some(sized) = files.iter().find_map(|file| sized_components(file).next()) else {
        return Ok(());
    };
    let mut styles = files.iter().flat_map(|file| &file.styles);
    match styles.find(|style| style.name == "style") {
        Some(style) => Err(SyntaxError {
            id: "syntax-sizing-name",
            message: format!(
                "`{}` takes `style: sizing?`, so `style=[style]` is the size that a call passes: give this style another name",
                sized.name
            ),
            span: style.span,
        }),
        None => Ok(()),
    }
}

/// Replace every `style: sizing?` prop, and the styles that calls pass for it, by numbers.
pub(super) fn apply(file: &mut File, styles: &Styles) -> Result<(), SyntaxError> {
    check_style_name(&[&*file])?;
    let props: BTreeMap<String, Span> = sized_components(file)
        .filter_map(|c| Some((c.name.clone(), c.props.iter().find(|p| is_sizing(p))?.span)))
        .collect();
    if props.is_empty() {
        return Ok(());
    }
    let app = reached(file, &mut |_, _| ());
    // A preview compiles as an app of its own, from the components as they are written.
    let previews = file.previews().to_vec();
    let written = (!previews.is_empty()).then(|| {
        Box::new(Unsized {
            components: file.components.clone(),
            previews,
        })
    });
    let none = || props.keys().map(|name| (name.clone(), Calls::default()));
    let mut sized: BTreeMap<String, Calls> = none().collect();
    // The sizes outside what the app draws are checked and add nothing to it.
    let mut aside: BTreeMap<String, Calls> = none().collect();
    file.names.vnext_mut().sized = props;
    file.names.vnext_mut().unsized_app = written;
    let (declared, styles) = (styles, longhand_styles(styles));
    // The place of a style reads only the sizes under it.
    let mut sizes = styles.clone();
    for style in sizes.values_mut() {
        style
            .attrs
            .retain(|row| PROPERTIES.iter().any(|(name, _)| *name == row.name));
    }
    if let Some(vnext) = file.names.vnext.as_deref_mut() {
        for preview in &mut vnext.previews {
            style_calls(&mut preview.body, &mut aside, &styles)?;
            drop_numbers(&mut preview.body)?;
        }
    }
    for index in callers_first(&file.components) {
        let mut view = std::mem::take(&mut file.components[index].view);
        let name = file.components[index].name.clone();
        let drawn = app.contains(&name);
        let sized = if drawn { &mut sized } else { &mut aside };
        if let Some(calls) = sized.remove(&name) {
            let component = &mut file.components[index];
            let at = component.props.iter().position(is_sizing);
            let at = at.expect("a sized component's prop");
            let prop = component.props.remove(at);
            if let Some(pair) = &mut component.binding {
                if [pair.value, pair.edit].contains(&at) {
                    return Err(SyntaxError {
                        id: "syntax-expected",
                        message: "`bind` cannot name `style: sizing?`, which holds no value and is no action".into(),
                        span: pair.span,
                    });
                }
                // The pair counts the props that are left.
                for index in [&mut pair.value, &mut pair.edit] {
                    *index -= usize::from(*index > at);
                }
            }
            let default = file.prop_default(&name, STYLE).map(Expr::span);
            let shown = file.components[index].declared_name();
            if let Some(span) = default {
                return Err(SyntaxError {
                    id: "syntax-sizing-default",
                    message: format!(
                        "`style: sizing?` takes no default: write the sizes of `{shown}` on its outer element, before `style`"
                    ),
                    span,
                });
            }
            check_place(&mut view, shown, &prop)?;
            let mut site = Site {
                sizes: &sizes,
                styles: &styles,
                declared,
                sized: &mut *sized,
            };
            let numbers = site.place(&mut view, &calls)?;
            let defaults = &mut file.names.vnext_mut().prop_defaults;
            for number in numbers {
                let key = (name.clone(), number.clone());
                defaults.insert(key, Expr::Number(0.0, prop.span));
                file.components[index].props.push(Param {
                    name: number,
                    ty: Some(TypeExpr::Named("number".into(), prop.span)),
                    span: prop.span,
                });
            }
        }
        style_calls(&mut view, sized, &styles)?;
        if !drawn {
            drop_numbers(&mut view)?;
        }
        file.components[index].view = view;
    }
    Ok(())
}

/// The styles with each `flex` written as its longhands, so that a call's `flex` and the
/// component's `flex-grow` meet under one name.
fn longhand_styles(styles: &Styles) -> Styles {
    let mut styles = styles.clone();
    for style in styles.values_mut() {
        let mut rows = Vec::with_capacity(style.attrs.len());
        for row in std::mem::take(&mut style.attrs) {
            let longhands = (row.name == "flex")
                .then(|| [0, 1, 2].map(|i| flex_component(&row.value, i)))
                .and_then(|values| values.into_iter().collect::<Result<Vec<_>, _>>().ok());
            let Some(longhands) = longhands else {
                rows = merge_attrs(&rows, &[row]);
                continue;
            };
            for (name, value) in FLEX_LONGHANDS.into_iter().zip(longhands) {
                let name = name.into();
                let longhand = Attr {
                    name,
                    value,
                    ..row.clone()
                };
                rows = merge_attrs(&rows, &[longhand]);
            }
        }
        style.attrs = rows;
    }
    styles
}

/// The components, each after every component that uses it.
fn callers_first(components: &[Component]) -> Vec<usize> {
    fn visit(
        at: usize,
        components: &[Component],
        indices: &BTreeMap<&str, usize>,
        seen: &mut [bool],
        out: &mut Vec<usize>,
    ) {
        if std::mem::replace(&mut seen[at], true) {
            return;
        }
        for node in Node::walk(&components[at].view) {
            if let Node::Use { name, .. } = node {
                if let Some(&used) = indices.get(name.as_str()) {
                    visit(used, components, indices, seen, out);
                }
            }
        }
        out.push(at);
    }
    let indices = components
        .iter()
        .enumerate()
        .map(|(i, c)| (c.name.as_str(), i))
        .collect();
    let mut seen = vec![false; components.len()];
    let mut out = Vec::with_capacity(components.len());
    for at in 0..components.len() {
        visit(at, components, &indices, &mut seen, &mut out);
    }
    out.reverse();
    out
}

fn items(list: &Expr) -> &[Expr] {
    match list {
        Expr::List(items, _) => items,
        other => std::slice::from_ref(other),
    }
}

fn is_style(item: &Expr) -> bool {
    matches!(item, Expr::Ident(name, _) if name == STYLE)
}

/// Whether an element's or a call's `style=[...]` names the component's own `style`.
fn places(attr: &Attr) -> bool {
    is_style_list(attr) && attr.value.walk().any(is_style)
}

/// What a component's view starts with.
enum Outer<'a> {
    Element(&'a str),
    Call(&'a str),
}

/// The attributes of a view's one outer element or call.
fn outer(view: &mut [Node]) -> Option<(Outer<'_>, &mut Vec<Attr>)> {
    match view {
        [Node::Let { body, .. } | Node::WithStyle { body, .. }] => outer(body),
        [Node::Element { tag, attrs, .. }] => Some((Outer::Element(tag), attrs)),
        [Node::Use { name, args, .. }] => Some((Outer::Call(name), args)),
        _ => None,
    }
}

/// The sizes that lowering gives a control that declares none.
fn tag_sizes(tag: &str, attrs: &[Attr], span: Span) -> Vec<Attr> {
    let has = |name: &str| attrs.iter().any(|a| a.name == name);
    let name = match (tag, crate::ast::input_control(tag, attrs)) {
        (_, Some("select")) => "max-width",
        (_, Some("range")) if crate::ast::stepper(attrs).is_none() => "width",
        ("progress", _) if has("value") || has("start") => "width",
        _ => return Vec::new(),
    };
    vec![Attr {
        name: name.into(),
        value: Expr::Str("100%".into(), span),
        span,
        written: true,
    }]
}

fn check_place(view: &mut [Node], component: &str, prop: &Param) -> Result<(), SyntaxError> {
    let lists = Node::walk(view).flat_map(|node| match node {
        Node::Element { attrs, .. } | Node::Use { args: attrs, .. } => attrs.as_slice(),
        _ => &[],
    });
    let mut placed = lists.filter(|a| places(a)).map(|a| a.span);
    let refuse = |message, span| {
        Err(SyntaxError {
            id: "syntax-sizing-place",
            message,
            span,
        })
    };
    let Some(place) = placed.next() else {
        return refuse(
            format!("`{component}` takes `style: sizing?` and places it nowhere: write `style=[style]` on its outer element"),
            prop.span,
        );
    };
    let once = placed.next().is_none();
    let on_outer = outer(view).is_some_and(|(_, attrs)| {
        let list = attrs.iter().find(|a| places(a));
        list.is_some_and(|a| items(&a.value).iter().filter(|e| is_style(e)).count() == 1)
    });
    if once && on_outer {
        return Ok(());
    }
    refuse(
        format!("`style` sizes `{component}` for its caller, so it goes once, as an item of its own, on the one outer element: `style=[style]`. Put one element around a view that starts with several nodes, an `if` or a loop"),
        place,
    )
}

/// Where a component places the style of its calls.
struct Site<'a> {
    /// The styles, and the sizes in them.
    styles: &'a Styles,
    /// The styles as they are written, with their shorthands.
    declared: &'a Styles,
    sizes: &'a Styles,
    sized: &'a mut BTreeMap<String, Calls>,
}

impl Site<'_> {
    /// Size the outer element from the calls and return the numbers that they pass. Lowering
    /// drops a number that the element does not read.
    fn place(&mut self, view: &mut [Node], calls: &Calls) -> Result<Vec<String>, SyntaxError> {
        let (outer, attrs) = outer(view).expect("a checked place");
        let (tag, callee) = match outer {
            Outer::Element(tag) => (tag, None),
            Outer::Call(name) => ("", Some(name)),
        };
        let at = attrs.iter().position(places).expect("a checked place");
        let span = attrs[at].span;
        let mut list = items(&attrs[at].value).to_vec();
        let own = list.iter().position(is_style).expect("a checked place");
        let after = list.split_off(own + 1);
        list.pop();

        // An element keeps the rest of its styles. A call takes sizes only.
        let (before, styles) = match callee {
            Some(_) => (unset_rows(span), self.styles),
            None => (Vec::new(), self.sizes),
        };
        let kept = match callee {
            Some(_) => &[],
            None => rows_to_keep(tag, attrs, self.declared),
        };
        let rows = merged_rows(&list, before, kept, styles)?;
        let mut classes = attrs
            .iter()
            .filter(|a| callee.is_none() && a.name == "class");
        let class = classes.next().map(|a| &a.value);
        let class = merged_rows(class, tag_sizes(tag, attrs, span), &[], styles)?;
        // What a later condition omits, it clears: of the class it keeps `kept`.
        let decided = merged_rows(&after, Vec::new(), &[], styles)?;
        let kept_alone: Vec<_> = kept
            .iter()
            .filter(|r| outlives_condition(r))
            .cloned()
            .collect();
        // The element's own attributes win over every style.
        let written = |name: &str| {
            callee.is_none()
                && attrs
                    .iter()
                    .any(|a| a.name == name || (a.name == "flex" && FLEX_LONGHANDS.contains(&name)))
        };
        let mut numbers = Vec::new();
        let mut choosers: Vec<(&BTreeMap<usize, Expr>, String)> = Vec::new();
        let mut placed = Vec::new();
        for (&property, choices) in &calls.rows {
            numbers.push(choice_prop(property));
            if choices.computed {
                numbers.push(computed_prop(property));
            }
            if written(property) {
                continue;
            }
            // Properties that every call sets together read one number.
            let same = choosers
                .iter()
                .find(|(chosen, _)| **chosen == choices.chosen);
            let chooser = match same {
                Some((_, chooser)) => chooser.clone(),
                None => {
                    let chooser = choice_prop(property);
                    choosers.push((&choices.chosen, chooser.clone()));
                    chooser
                }
            };
            let last = |rows: &[Attr]| rows.iter().rfind(|r| r.name == property).cloned();
            let class = match last(&decided) {
                Some(_) => last(&kept_alone),
                None => last(&class),
            };
            let unset = last(&rows).or(class);
            let mut values = vec![unset.map_or(Expr::None(span), |r| r.value)];
            values.extend(choices.values.iter().cloned());
            placed.push(Attr {
                name: property.into(),
                value: choose(&Expr::Ident(chooser, span), &values, 0, span),
                span,
                written: true,
            });
        }
        let rows = merged_rows(&after, merge_attrs(&rows, &placed), kept, styles)?;
        list.extend(after);
        if let Some(callee) = callee {
            // A component without the prop keeps the style for the check of its props.
            if self.sized.contains_key(callee) {
                attrs.remove(at);
                pass(callee, self.sized, attrs, rows, span)?;
            }
            return Ok(numbers);
        }
        if list.is_empty() {
            attrs.remove(at);
        } else {
            attrs[at].value = Expr::List(list.into(), span);
        }
        // The list keeps the rows that no call changes.
        let sized = |row: &Attr| {
            let mut parts = row.value.walk();
            parts.any(|e| matches!(e, Expr::Ident(name, _) if is_number(name)))
        };
        attrs.extend(rows.into_iter().filter(sized));
        Ok(numbers)
    }
}

/// `rows` with each style item over the ones before it. A condition falls back to `kept`.
fn merged_rows<'e>(
    items: impl IntoIterator<Item = &'e Expr>,
    mut rows: Vec<Attr>,
    kept: &[Attr],
    styles: &Styles,
) -> Result<Vec<Attr>, SyntaxError> {
    for item in items {
        rows = merge_attrs(&rows, &resolve_style_item(item, &rows, kept, styles)?);
    }
    Ok(rows)
}

/// `values[by - first]`, through comparisons as deep as the logarithm of their number.
fn choose(by: &Expr, values: &[Expr], first: usize, span: Span) -> Expr {
    let half = values.len() / 2;
    if half == 0 {
        return values[0].clone();
    }
    let (low, high) = values.split_at(half);
    let middle = first + half;
    let below = Expr::Number(middle as f64, span);
    Expr::Ternary(
        Box::new(Expr::Binary(
            BinOp::Lt,
            Box::new(by.clone()),
            Box::new(below),
            span,
        )),
        Box::new(choose(by, low, first, span)),
        Box::new(choose(by, high, middle, span)),
        span,
    )
}

fn each_call(
    nodes: &mut [Node],
    visit: &mut dyn FnMut(&str, &mut Vec<Attr>) -> Result<(), SyntaxError>,
) -> Result<(), SyntaxError> {
    for node in nodes {
        if let Node::Use { name, args, .. } = node {
            visit(name, args)?;
        }
        for list in node.child_lists_mut() {
            each_call(list, visit)?;
        }
    }
    Ok(())
}

/// Leave the sizes of every call in `view` out of the app.
fn drop_numbers(view: &mut [Node]) -> Result<(), SyntaxError> {
    each_call(view, &mut |_, args| {
        args.retain(|a| !is_number(&a.name));
        Ok(())
    })
}

/// Replace the style of every call to a sized component by numbers.
fn style_calls(
    view: &mut [Node],
    sized: &mut BTreeMap<String, Calls>,
    styles: &Styles,
) -> Result<(), SyntaxError> {
    each_call(view, &mut |name, args| {
        let Some(at) = args.iter().position(is_style_list) else {
            return Ok(());
        };
        if !sized.contains_key(name) {
            return Ok(());
        }
        let style = args.remove(at);
        let rows = merged_rows(items(&style.value), unset_rows(style.span), &[], styles)?;
        pass(name, sized, args, rows, style.span)
    })
}

/// Pass the rows of a call's style to `name`.
fn pass(
    name: &str,
    sized: &mut BTreeMap<String, Calls>,
    args: &mut Vec<Attr>,
    rows: Vec<Attr>,
    span: Span,
) -> Result<(), SyntaxError> {
    let calls = sized.get_mut(name).expect("a sized component");
    let call = calls.count;
    calls.count += 1;
    let refuse = |message| {
        Err(SyntaxError {
            id: "syntax-sizing-style",
            message,
            span,
        })
    };
    for row in rows.iter().filter(|row| !is_unset(&row.value)) {
        let Some(&(property, number)) = PROPERTIES.iter().find(|(p, _)| *p == row.name) else {
            if row.name == "flex" {
                return refuse(FLEX_SYNTAX.into());
            }
            let names: Vec<_> = PROPERTIES.iter().map(|(p, _)| format!("`{p}`")).collect();
            return refuse(format!(
                "`{}` is not a size, and a call's style sets only the size of a component's outer element: `flex`, {}. Set `{}` inside the component, or on an element around the call",
                row.name,
                names.join(", "),
                row.name
            ));
        };
        let choices = calls.rows.entry(property).or_insert_with(|| Choices {
            property,
            number,
            values: Vec::new(),
            chosen: BTreeMap::new(),
            computed: false,
        });
        let Some((choice, computed)) = choices.choose(&row.value) else {
            return refuse(if number {
                format!("a computed `{property}` in a call's style is a number; write a percentage or a keyword as a literal, or choose between literals: `cond ? \"100%\" : \"50%\"`")
            } else {
                format!("`{property}` in a call's style is a literal or a choice of literals: `cond ? a : b`")
            });
        };
        if matches!(choice, Expr::Number(0.0, _)) {
            continue;
        }
        choices.chosen.insert(call, choice.clone());
        let mut push = |name, value| {
            args.push(Attr {
                name,
                value,
                span,
                written: true,
            });
        };
        push(choice_prop(property), choice);
        if let Some(computed) = computed {
            push(computed_prop(property), computed);
        }
    }
    calls.rows.retain(|_, choices| !choices.chosen.is_empty());
    Ok(())
}

/// `-2`, which the parser keeps as a negation.
fn negative(value: &Expr) -> Option<f64> {
    match value {
        Expr::Unary(UnOp::Neg, inner, _) => match **inner {
            Expr::Number(n, _) => Some(-n),
            _ => None,
        },
        _ => None,
    }
}

fn fits(value: &Expr, ty: &TypeExpr) -> bool {
    match (value, ty) {
        (Expr::None(_), TypeExpr::Option(..)) => true,
        (Expr::Str(value, _), TypeExpr::Enum(names, _)) => names.contains(value),
        (Expr::Str(..), TypeExpr::Named(ty, _)) => ty == "string",
        (Expr::Number(..), TypeExpr::Named(ty, _)) => ty == "number",
        (Expr::Bool(..), TypeExpr::Named(ty, _)) => ty == "bool",
        (_, TypeExpr::Named(ty, _)) => ty == "number" && negative(value).is_some(),
        _ => false,
    }
}

/// The literal that a call passes for a parameter of its type. Another argument stays bound
/// to the parameter, for the type checker.
fn literal_argument(bound: &Expr) -> Option<&Expr> {
    match bound {
        Expr::Typed(value, ty, _) => fits(value, ty).then_some(value),
        Expr::None(_) | Expr::Str(..) | Expr::Number(..) | Expr::Bool(..) => Some(bound),
        _ => None,
    }
}

/// `body` with the literals that a call's condition chooses between, `Wide(on ? 40 : 60)`, where
/// it gives the parameter back. A body that computes with the parameter keeps it bound.
fn chosen_argument(name: &str, bound: &Expr, body: &Expr) -> Option<Expr> {
    fn all_fit(value: &Expr, ty: &TypeExpr) -> bool {
        match value {
            Expr::Ternary(_, yes, no, _) => all_fit(yes, ty) && all_fit(no, ty),
            _ => fits(value, ty),
        }
    }
    /// False if `body` reads the parameter in another way than to give it back.
    fn give_back(body: &mut Expr, name: &str, value: &Expr) -> bool {
        match body {
            Expr::Ident(read, _) if read == name => {
                *body = value.clone();
                true
            }
            Expr::Ternary(cond, yes, no, _) => {
                !expr_mentions_free(cond, name)
                    && give_back(yes, name, value)
                    && give_back(no, name, value)
            }
            // Under a name that the value reads, it would read the wrong one.
            Expr::Let {
                name: inner,
                value: bound,
                body,
                ..
            } if inner != name && !expr_mentions_free(value, inner) => {
                !expr_mentions_free(bound, name) && give_back(body, name, value)
            }
            _ => !expr_mentions_free(body, name),
        }
    }
    let Expr::Typed(value, ty, _) = bound else {
        return None;
    };
    if !all_fit(value, ty) {
        return None;
    }
    let mut body = body.clone();
    give_back(&mut body, name, value).then_some(body)
}

impl Choices {
    /// The number of `value`'s choice, and the computed value if a branch has one. `None` is a
    /// value that the property cannot take from a call.
    fn choose(&mut self, value: &Expr) -> Option<(Expr, Option<Expr>)> {
        let span = value.span();
        let index = |n: usize| Expr::Number(n as f64, span);
        if let Some(n) = negative(value) {
            return self.choose(&Expr::Number(n, span));
        }
        match value {
            _ if is_unset(value) => Some((index(0), None)),
            Expr::Typed(inner, _, _) => self.choose(inner),
            Expr::None(_) | Expr::Str(..) | Expr::Number(..) => {
                let same = |v: &Expr| match (v, value) {
                    (Expr::None(_), Expr::None(_)) => true,
                    (Expr::Str(a, _), Expr::Str(b, _)) => a == b,
                    (Expr::Number(a, _), Expr::Number(b, _)) => a == b,
                    _ => false,
                };
                let at = self.values.iter().position(same).unwrap_or_else(|| {
                    self.values.push(value.clone());
                    self.values.len() - 1
                });
                Some((index(at + 1), None))
            }
            Expr::Ternary(cond, yes, no, _) => {
                if let Some(yes_only) = crate::class::eval_const_bool(cond) {
                    return self.choose(if yes_only { yes } else { no });
                }
                let (yes, yes_computed) = self.choose(yes)?;
                let (no, no_computed) = self.choose(no)?;
                let pick = |yes, no| Expr::Ternary(cond.clone(), Box::new(yes), Box::new(no), span);
                let computed = match (yes_computed, no_computed) {
                    (None, None) => None,
                    (yes, no) => {
                        let or_zero = |e: Option<Expr>| e.unwrap_or_else(|| index(0));
                        Some(pick(or_zero(yes), or_zero(no)))
                    }
                };
                // `on ? 40 : 40` keeps its condition for the type checker, unless the computed
                // value has it.
                let dropped = match (&yes, &no) {
                    (Expr::Number(a, _), Expr::Number(b, _)) => {
                        a == b && (*a == 0.0 || computed.is_some())
                    }
                    _ => false,
                };
                Some((if dropped { yes } else { pick(yes, no) }, computed))
            }
            Expr::Let {
                name,
                value: bound,
                body,
                span,
            } => {
                if let Some(literal) = literal_argument(bound) {
                    let known = BTreeMap::from([(name.clone(), literal.clone())]);
                    return self.choose(&crate::inline::subst_values(body, &known));
                }
                if let Some(body) = chosen_argument(name, bound, body) {
                    return self.choose(&body);
                }
                let (mut choice, mut computed) = self.choose(body)?;
                let mut parts = std::iter::once(&choice).chain(&computed);
                if parts.any(|part| expr_mentions_free(part, name)) {
                    for part in std::iter::once(&mut choice).chain(&mut computed) {
                        wrap_let_in_expr(part, name, bound, *span);
                    }
                } else {
                    // A settled condition can drop an argument. The checker still reads it.
                    choice = Expr::Let {
                        name: name.clone(),
                        value: bound.clone(),
                        body: Box::new(choice),
                        span: *span,
                    };
                }
                Some((choice, computed))
            }
            Expr::Template(..) => None,
            _ if !self.number => None,
            _ => {
                let computed = |v: &Expr| matches!(v, Expr::Ident(..));
                let at = self.values.iter().position(computed).unwrap_or_else(|| {
                    let read = Expr::Ident(computed_prop(self.property), span);
                    self.values.push(read);
                    self.values.len() - 1
                });
                self.computed = true;
                Some((index(at + 1), Some(value.clone())))
            }
        }
    }
}
