//! A state block on a node or its class gives each row an attribute named
//! for the state and the row, such as `:disabled background-color`
//! (`contract_syntax::state`, LLP 1121 D8).
//!
//! - A runner-known state folds into the rows an author can write:
//!   per longhand, `disabled ? D : checked ? C : destructive ? R : B`,
//!   where B is the base the class and the node compose (a `border-color` its
//!   four sides, a side a `border` writes its component), so a state row
//!   overrides each side the base wrote, longhand or not.
//! - `:active` lowers to the press paint (LLP 1061 D7, D8): its
//!   `background-color`, `color`, `cursor` and `scale` to
//!   the node's press rows, its `opacity` to the press's absolute
//!   target (`-exact-press-opacity-to`, lowering's alone), each row keeping
//!   its `:active` span; the host's one press shows them. Its `scale` is
//!   CSS's, the scale held: over the node's own `scale` the press row is
//!   their quotient (`press_row`). A node's own `:active` part written
//!   before one of its own rows lowers at that place.
//! - Hosts track `:hover`, `:focus-visible` and `:has(:active)` and apply
//!   their literal rows ([`Folded::looks`]). A node's own `:active` can compute.
//! - Paint rows only. List rows and native buttons admit active properties;
//!   other native controls keep their platform states.

use super::*;
use contract_syntax::state::{folded as folded_state, state_of};
use contract_syntax::BinOp;

/// The rows a runner-known state takes, as written (a `border-color` is its
/// sides').
const RUNNER_ROWS: [&str; 6] = [
    "background-color",
    "color",
    "border-color",
    "opacity",
    "box-shadow",
    "-exact-tint-color",
];

/// The rows `:hover` and `:focus-visible` take. Their `color` reaches the
/// subtree as the node's own does (a descendant that writes its own keeps
/// it). The web draws them; the other hosts show the resting style.
pub(crate) const HOST_ROWS: [&str; 11] = [
    "scale",
    "background-color",
    "color",
    "border-color",
    "opacity",
    "box-shadow",
    "outline",
    "outline-style",
    "outline-width",
    "outline-color",
    "outline-offset",
];

/// The rows `:active` takes, and the press paint's row each lowers to: the
/// press's colour reaches the subtree, so `color` is one (LLP 1061 D7).
const ACTIVE_ROWS: [(&str, &[exact_kernel_style::StyleId]); 5] = [
    (
        "background-color",
        &[exact_kernel_style::StyleId::PressBackgroundColor],
    ),
    ("color", &[exact_kernel_style::StyleId::PressColor]),
    ("cursor", &[exact_kernel_style::StyleId::PressCursor]),
    ("opacity", &[exact_kernel_style::StyleId::PressOpacityTo]),
    ("scale", &[exact_kernel_style::StyleId::PressScale]),
];

/// Nodes whose platform state handling restricts authored parts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StateTarget {
    NativeFocusOutline,
    NativeControl,
    NativeButton,
    ListRow,
}

/// Why the platform keeps `state` of such a node to itself; `None` where the state takes `row`.
pub(crate) fn refused_target(target: StateTarget, state: &str, row: &str) -> Option<String> {
    let taken = match target {
        StateTarget::NativeFocusOutline => {
            state == "focus-visible"
                && matches!(
                    row,
                    "outline"
                        | "outline-width"
                        | "outline-style"
                        | "outline-color"
                        | "outline-offset"
                )
        }
        StateTarget::NativeControl => false,
        StateTarget::NativeButton => state == "active",
        StateTarget::ListRow => matches!(state, "active" | "has(:active)"),
    };
    let why = match target {
        StateTarget::NativeFocusOutline => {
            "a native control that accepts only a keyboard focus outline"
        }
        StateTarget::NativeControl => "a native control",
        StateTarget::NativeButton => "a native button, whose non-press states are the platform's",
        StateTarget::ListRow => "a list's row, whose non-press states are the cell's",
    };
    (!taken).then(|| format!("a state part on {why}: its states are the platform's; style it with `accent-color`, or a box of your own"))
}

/// The rows a written active part supplies, including before button admission.
pub(crate) fn active_target(row: &str) -> Option<tags::AttrTarget> {
    let (_, rows) = ACTIVE_ROWS.iter().find(|(name, _)| *name == row)?;
    Some(tags::AttrTarget::Styles(rows))
}

/// The press's absolute opacity, lowering's row for `:active`'s `opacity`
/// (never an author's: `lower-unknown-attr`).
pub const PRESS_OPACITY_TO: &str = "-exact-press-opacity-to";

/// The four sides' colour rows, top, right, bottom, left.
pub(crate) const SIDES: [&str; 4] = [
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
];

/// A node's attributes with its state parts folded.
pub(crate) struct Folded {
    /// The base rows, then each runner-known state's folded longhand.
    pub attrs: Vec<Attr>,
    /// Each host-known state's rows by longhand, the class's then the
    /// node's, in the order written: `(state, rows)`.
    pub looks: Vec<(String, Vec<Attr>)>,
    /// The author's own disabled look: a `:disabled` part, or what the
    /// heuristic reads in the base (never a fold's own rows).
    pub disabled_look: bool,
    /// How many of `attrs` are the sheet's and class's base rows.
    pub class_len: usize,
    /// How many of `attrs` are base rows; each after is a fold's, and
    /// `by_class` says whether its class wrote it.
    pub base_len: usize,
    /// Where `:active`'s press paint rows start in `attrs` (the last).
    pub pressed: usize,
    /// The node's own press rows written before one of its own rows, each at
    /// its written place among the base rows (an index in `attrs`, below
    /// `base_len`).
    pub early: Vec<usize>,
    pub by_class: Vec<bool>,
    /// Each fold's sources, parallel to `by_class`, for the map.
    pub folds: Vec<Fold>,
}

/// Where a folded row's value comes from (LLP 1122): the base's attribute that wrote B,
/// where an author wrote it (its span and name as written; none for what the node takes
/// unwritten, `none`, a metric the compiler writes), and each state
/// part folded over it, at its row.
#[derive(Clone, Debug, Default)]
pub struct Fold {
    pub base: Option<(Span, String)>,
    pub parts: Vec<(&'static str, Span)>,
    pub selection: Option<crate::selection::Choice>,
}

/// Whether a row `name` (as written) is one `state` takes, a side's colour
/// as `border-color`.
fn admitted(name: &str, state: &str) -> bool {
    let name = if SIDES.contains(&name) {
        "border-color"
    } else {
        name
    };
    match state {
        _ if folded_state(state) => RUNNER_ROWS.contains(&name),
        "has(:active)" => name == "background-color",
        "active" => ACTIVE_ROWS.iter().any(|(r, _)| *r == name),
        _ => HOST_ROWS.contains(&name),
    }
}

/// The host applies these state rows without evaluating a binding.
pub(crate) fn literal_rows(state: &str) -> bool {
    state != "active" && !folded_state(state)
}

/// Why `state` refuses `row` (its row as written, its span the part's): a
/// row it takes none of, or, with `values`, a host-known state's computed
/// value; what the fold refuses and the element lint says alike (the lint,
/// before a component's params are put in, without `values`).
pub(crate) fn refusal(state: &str, row: &Attr, values: bool) -> Option<LowerError> {
    if !admitted(&row.name, state) {
        let rows: Vec<&str> = match state {
            _ if folded_state(state) => RUNNER_ROWS.to_vec(),
            "has(:active)" => vec!["background-color"],
            "active" => ACTIVE_ROWS.iter().map(|(r, _)| *r).collect(),
            _ => HOST_ROWS.to_vec(),
        };
        let why = match (state, row.name.as_str()) {
            ("active", "border-color" | "box-shadow") => {
                " and is the host's press, whose paint draws no border or shadow yet".to_string()
            }
            ("active", _) => " and is the host's press".to_string(),
            _ => String::new(),
        };
        return Some(LowerError {
            id: "lower-state-row",
            message: format!(
                "`{}` in `:{state}`: a state part takes paint rows only, so a state never lays out{why}; `:{state}` takes {}",
                row.name,
                rows.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(", ")
            ),
            span: row.span,
        });
    }
    literal_rows(state)
        .then(|| look_refusal(state, row, values))
        .flatten()
}

/// Why a host cannot apply `row` on its own.
pub(crate) fn look_refusal(state: &str, row: &Attr, values: bool) -> Option<LowerError> {
    // A look's colour stands in for the node's own, which its subtree takes,
    // so `inherit` and `currentcolor` say nothing there; `:active` refuses
    // them too.
    if row.name == "color" {
        if let Expr::Str(value, span) = &row.value {
            if ["inherit", "currentcolor"].contains(&value.trim().to_ascii_lowercase().as_str()) {
                return Some(LowerError {
                    id: "lower-attr-value",
                    message: format!("`:{state} color=\"{value}\"`: a look's colour stands in for the node's own, so it names a colour or a token's name; write the value"),
                    span: *span,
                });
            }
        }
    }
    if values && !matches!(row.value, Expr::Str(..) | Expr::Number(..) | Expr::Bool(..)) {
        return Some(LowerError {
            id: "lower-state-literal",
            message: format!("`{}` in `:{state}` is computed: the host applies its state on its own, with no round trip to the runner, so its rows are literals (a token's name is one)", row.name),
            span: row.value.span(),
        });
    }
    None
}

/// The row a state part's `row` is checked as: `:active`'s press paint row
/// for its colours and scale (not inherited, as the fold lowers them), its
/// `opacity` as `opacity` (the press's absolute target, checked alike), any
/// other state's row itself.
pub(crate) fn checked_as(state: &str, row: &str) -> String {
    if state == "active" && row != "opacity" {
        contract_syntax::state::state_attr(":active", row)
    } else {
        row.to_string()
    }
}

/// `row`'s value split into its longhands: a `border-color` its four
/// sides' (a computed list refused, as on the node), anything else itself.
pub(crate) fn longhands(row: &Attr) -> Result<Vec<(String, Expr)>, LowerError> {
    if row.name == "outline" {
        return ["outline-width", "outline-style", "outline-color"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                Ok((
                    name.to_string(),
                    shorthands::component(&row.value, "outline", i)?,
                ))
            })
            .collect();
    }
    if row.name != "border-color" {
        return Ok(vec![(row.name.clone(), row.value.clone())]);
    }
    let sides = shorthands::sides("border-color", &row.value)?
        .unwrap_or_else(|| vec![row.value.clone(); 4]);
    Ok(SIDES
        .iter()
        .zip(sides)
        .map(|(s, v)| (s.to_string(), v))
        .collect())
}

/// The base's value for longhand `l`: the last of `base` that writes it,
/// a shorthand's part for it (`border-color`, `border`, `border-top` …),
/// with that attribute's index; `None` where none does.
fn base_of(base: &[Attr], l: &str) -> Result<Option<(Expr, usize)>, LowerError> {
    let mut out = None;
    for (i, a) in base.iter().enumerate() {
        if a.name == l {
            out = Some((a.value.clone(), i));
            continue;
        }
        let Some(side) = SIDES.iter().position(|s| *s == l) else {
            continue;
        };
        let edge = ["border-top", "border-right", "border-bottom", "border-left"][side];
        match a.name.as_str() {
            "border-color" => {
                let sides = shorthands::sides("border-color", &a.value)?;
                out = Some((
                    sides.map_or_else(|| a.value.clone(), |s| s[side].clone()),
                    i,
                ));
            }
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left"
                if a.name == "border" || a.name == edge =>
            {
                use exact_kernel_style::StyleId::*;
                let colour = [
                    BorderColorTop,
                    BorderColorRight,
                    BorderColorBottom,
                    BorderColorLeft,
                ][side];
                if let Some(index) = shorthands::rows(&a.name).iter().position(|r| *r == colour) {
                    out = Some((shorthands::component(&a.value, &a.name, index)?, i));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `value` with each arm that is no value (`none`, a conditional class's
/// side without the row) taken by `under`: a state that does not write a
/// row in some arm leaves the base's. Where `under` reads the name a
/// `match`'s `some` arm binds, it is bound once beside the `match` under a
/// name no source spells, so the arm's own binding hides it not.
pub(crate) fn over(value: Expr, under: &Expr) -> Expr {
    // Where the arm's own name would hide one that `under` reads.
    let hides = |name: &String| {
        let mut reads = Vec::new();
        crate::disabled_look::free_reads(under, &mut Vec::new(), &mut reads);
        reads.contains(name)
    };
    let bound = |value: Expr| {
        let span = value.span();
        Expr::Let {
            name: BASE.into(),
            value: Box::new(under.clone()),
            body: Box::new(over(value, &Expr::Ident(BASE.into(), span))),
            span,
        }
    };
    match value {
        Expr::None(_) => under.clone(),
        Expr::Let { ref name, .. } if hides(name) => bound(value),
        Expr::Match { ref var, .. } if hides(var) => bound(value),
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Expr::Let {
            name,
            value,
            body: Box::new(over(*body, under)),
            span,
        },
        Expr::Ternary(c, a, b, span) => Expr::choice(
            c,
            over(a.into_inner(), under),
            over(b.into_inner(), under),
            span,
        ),
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => Expr::Match {
            subject,
            var,
            some: contract_syntax::Part::new(over(some.into_inner(), under)),
            none: contract_syntax::Part::new(over(none.into_inner(), under)),
            span,
        },
        other => other,
    }
}

/// The name a state's base is bound to where a `match` arm would hide it.
const BASE: &str = "$state-base";

/// Whether `e` names a metric the compiler writes anywhere in it (a grouped
/// list's ground), which no author's row may.
pub(crate) fn metric_in(e: &Expr) -> bool {
    match e {
        Expr::Str(t, _) => exact_kernel_style::style::metrics::sheet(t).is_some(),
        Expr::Ternary(_, a, b, _) => metric_in(a) || metric_in(b),
        Expr::Match { some, none, .. } => metric_in(some) || metric_in(none),
        Expr::Let { body, .. } => metric_in(body),
        _ => false,
    }
}

/// Whether `e` is a choice with no value somewhere in it.
pub(crate) fn unset_in(e: &Expr) -> bool {
    match e {
        Expr::None(_) => true,
        Expr::Ternary(_, a, b, _) => unset_in(a) || unset_in(b),
        Expr::Match { some, none, .. } => unset_in(some) || unset_in(none),
        _ => false,
    }
}

/// `value` as the cases it chooses between, each with the condition beside
/// `condition` that picks it, in order; false where a `match` holds an arm
/// with no value, which no chain can say.
fn cases(
    value: &Expr,
    condition: Option<Expr>,
    span: Span,
    out: &mut Vec<(Option<Expr>, Expr)>,
) -> bool {
    let and = |a: &Option<Expr>, b: Expr| match a {
        Some(a) => Expr::Binary(BinOp::And, Box::new(a.clone()), Box::new(b), span),
        None => b,
    };
    match value {
        Expr::None(_) => true,
        Expr::Ternary(c, a, b, _) => {
            let not = Expr::Unary(contract_syntax::UnOp::Not, c.clone().into(), span);
            cases(a, Some(and(&condition, (**c).clone())), span, out)
                && cases(b, Some(and(&condition, not)), span, out)
        }
        e if unset_in(e) => false,
        e => {
            out.push((condition, e.clone()));
            true
        }
    }
}

pub(crate) fn literal_role(state: Option<&str>, condition: &Expr) -> bool {
    state == Some("destructive") && matches!(condition, Expr::Bool(true, _))
}

/// An absent condition applies the row unconditionally.
/// `condition ? value : under`, a state's row over its base, written as a
/// node's row may be: an arm of `value` that is no value is `under`'s, and
/// where `under` is none too the choice is a chain whose last arm alone is
/// none (`busy && on ? 0.5 : none`), the one place a row takes no value.
pub(crate) fn choose(
    condition: Option<Expr>,
    value: Expr,
    under: Expr,
    span: Span,
) -> Result<Expr, LowerError> {
    if !matches!(under, Expr::None(_)) || !unset_in(&value) {
        let value = over(value, &under);
        let Some(condition) = condition else {
            return Ok(value);
        };
        return Ok(Expr::choice(condition, value, under, span));
    }
    let mut chosen = Vec::new();
    if !cases(&value, condition, span, &mut chosen) {
        return err(
            "lower-state-row",
            "a state's row chooses no value in a `match` arm, and the node writes no base row for it to keep: write the row on the node too, or give each arm a value",
            value.span(),
        );
    }
    Ok(chosen
        .into_iter()
        .rev()
        .fold(under, |rest, (c, v)| match c {
            Some(c) => Expr::choice(c, v, rest, span),
            None => v,
        }))
}

/// The CSS name of a row a state takes, for a tag's fixed row.
pub(crate) fn row_name(id: exact_kernel_style::StyleId) -> Option<&'static str> {
    use exact_kernel_style::StyleId::*;
    Some(match id {
        TextColor => "color",
        BackgroundColor => "background-color",
        Opacity => "opacity",
        BoxShadow => "box-shadow",
        TintColor => "-exact-tint-color",
        PressScale => "scale",
        BorderColorTop => SIDES[0],
        BorderColorRight => SIDES[1],
        BorderColorBottom => SIDES[2],
        BorderColorLeft => SIDES[3],
        _ => return None,
    })
}

/// The press row an `:active` row lowers to (LLP 1061 D7). Its `scale` is
/// CSS's: the value the node takes while pressed. The hosts multiply the
/// node's own `scale` by the press's one factor, so over a written `scale`
/// other than 1 the row is the target over that base, which Contract computes
/// from two literals; any others name the fix. Over a `:hover` or
/// `:focus-visible` `scale` the page holds the same target, from the press's
/// progress, whatever the factor.
fn press_row(row: &Attr, base: &[Attr]) -> Result<Attr, LowerError> {
    if row.name != "scale" {
        return Ok(row.clone());
    }
    let factors = |e: &Expr| match e {
        Expr::Number(n, _) => Some([*n; 2]),
        Expr::None(_) => Some([1.0; 2]),
        Expr::Str(s, _) if s.trim() == "none" => Some([1.0; 2]),
        Expr::Str(s, _) => {
            exact_kernel_style::style::space::scale(s).map(|pair| pair.map(f64::from))
        }
        _ => None,
    };
    let own = base.iter().rev().find(|a| a.name == "scale");
    let own = own.map_or(Some([1.0; 2]), |a| factors(&a.value));
    match (own, factors(&row.value)) {
        (Some([1.0, 1.0]), Some([x, y])) if x != y => err(
            "lower-attr-value",
            "`scale` in `:active`: a press scales the node by one factor for both axes; write one number",
            row.span,
        ),
        (Some([1.0, 1.0]), _) => Ok(row.clone()),
        // Factors written as text are `f32`, so compare the quotients as one.
        (Some([x, y]), Some([to_x, to_y]))
            if x != 0.0 && y != 0.0 && (to_x / x) as f32 == (to_y / y) as f32 =>
        {
            Ok(Attr {
                value: Expr::Number(to_x / x, row.value.span()),
                ..row.clone()
            })
        }
        _ => err(
            "lower-attr-value",
            "`scale` in `:active` over the node's own `scale`: the press scales the node's own scale by one factor for both axes, so Contract writes their quotient, which it computes from two numbers; write both as numbers, or as pairs in the same proportion (a base of 0 has no quotient), or leave the base at 1",
            row.span,
        ),
    }
}

impl Lowerer<'_> {
    /// Fold `expanded`'s state parts; `None` when it has none. `target` is
    /// which state parts the node admits; `implied`
    /// the rows the node takes when its author writes none (a link's text
    /// colour), a base a state's row falls back to; `class_len` how many of
    /// `expanded` are its sheet's and class's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fold_states(
        &mut self,
        tag: &str,
        expanded: &[Attr],
        target: Option<StateTarget>,
        implied: &[(&str, Expr)],
        class_len: usize,
        scope: &Scope,
        locals: u16,
        choices: &std::collections::BTreeMap<String, crate::selection::Choice>,
    ) -> Result<Option<Folded>, LowerError> {
        // Each part's row, and whether its class (or sheet) wrote it.
        let parts: Vec<(&str, Attr, bool)> = expanded
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let (state, row) = state_of(&a.name)?;
                let row = Attr {
                    name: row.to_string(),
                    ..a.clone()
                };
                Some((state, row, i < class_len))
            })
            .collect();
        let Some((_, first, _)) = parts.first() else {
            return Ok(None);
        };
        if tag != "button" {
            if let Some((_, row, _)) = parts.iter().find(|(state, ..)| *state == "destructive") {
                return err(
                    "lower-state-target",
                    format!("`:destructive` reads a button’s `destructive` flag. Use this style on a `button` or remove `:destructive` from the style on `{tag}`."),
                    row.span,
                );
            }
        }
        if let Some(target) = target {
            // What Exact's own look adds is not the author's to remove.
            let refused = parts
                .iter()
                .filter(|(_, row, _)| row.written)
                .find_map(|(state, row, _)| Some((refused_target(target, state, &row.name)?, row)));
            if let Some((why, row)) = refused {
                return err("lower-state-target", why, row.span);
            }
        }
        let base: Vec<Attr> = expanded
            .iter()
            .filter(|a| state_of(&a.name).is_none())
            .cloned()
            .collect();
        for (state, row, _) in &parts {
            if row.name == "border-color" {
                let fns = &self.fns;
                shorthands::computed_list(&row.name, &row.value, &|f| fns.get(f).map(|(_, b)| *b))?;
            }
            // Exact's own look also has rows that only a state in the fold below can take.
            if !row.written && !literal_rows(state) {
                continue;
            }
            if let Some(e) = refusal(state, row, true) {
                return Err(e);
            }
        }
        // `:active` is the press D7's pressed paint shows on: the same paint said twice is
        // refused, naming both.
        for (state, row, _) in parts.iter().filter(|(s, ..)| *s == "active") {
            let paint = match row.name.as_str() {
                "opacity" => "-exact-press-opacity",
                _ => continue,
            };
            if base.iter().any(|a| a.written && a.name == paint) {
                return err(
                    "lower-state-press-paint",
                    format!("`{}` in `:{state}` and `{paint}` both say the press's look: keep one spelling", row.name),
                    row.span,
                );
            }
        }
        // The conditions, from what the node writes; a state it never
        // writes never holds (`lower-state-dead`, a lint).
        let written = |name: &str| {
            base.iter()
                .rev()
                .find(|a| a.name == name)
                .map(|a| a.value.clone())
        };
        let span = first.span;
        let mut checked: Option<Expr> = None;
        for name in ["checked", "aria-checked", "aria-selected", "aria-pressed"] {
            let Some(v) = written(name) else { continue };
            let v = match tags::attr(name) {
                Some(tags::AttrTarget::Prop(prop)) => {
                    if values::prop_syntax(name, prop) == values::PropSyntax::AriaBool {
                        values::aria_bool_literal(&v).unwrap_or(v)
                    } else {
                        v
                    }
                }
                _ => v,
            };
            let v = match (name, &v) {
                ("aria-pressed", Expr::Str(s, sp)) => Expr::Bool(s == "true", *sp),
                ("aria-pressed", Expr::Bool(..)) => v,
                ("aria-pressed", _) => {
                    let mut asm = Asm::new();
                    let mut locals = locals;
                    match expr::compile(self, &mut asm, &v, scope, &mut locals)? {
                        Ty::Bool => v,
                        _ => Expr::Binary(
                            BinOp::Eq,
                            Box::new(v.clone()),
                            Box::new(Expr::Str("true".into(), v.span())),
                            v.span(),
                        ),
                    }
                }
                _ => v,
            };
            checked = Some(match checked {
                Some(c) => Expr::Binary(BinOp::Or, Box::new(c), Box::new(v), span),
                None => v,
            });
        }
        // Each folded longhand: its value, where, written, and whether its
        // class wrote every state row in it.
        let mut folded: Vec<(String, Expr, Span, bool, bool, Fold)> = Vec::new();
        let mut looks: Vec<(String, Vec<Attr>)> = Vec::new();
        for (state, row, _) in &parts {
            if literal_rows(state) {
                let rows = match looks.iter_mut().find(|(s, _)| s == state) {
                    Some((_, rows)) => rows,
                    None => {
                        looks.push((state.to_string(), Vec::new()));
                        &mut looks.last_mut().expect("just pushed").1
                    }
                };
                for (l, v) in longhands(row)? {
                    rows.retain(|r| r.name != l);
                    rows.push(Attr {
                        name: l,
                        value: v,
                        ..row.clone()
                    });
                }
            }
        }
        // Later states win per row. Within a state the node follows its class.
        for (state, condition) in [
            (
                "destructive",
                written("destructive").filter(|e| !matches!(e, Expr::Bool(false, _))),
            ),
            ("checked", checked),
            ("disabled", written("disabled")),
        ] {
            let Some(condition) = condition else { continue };
            for (_, row, class) in parts.iter().filter(|(s, ..)| *s == state) {
                for (l, v) in longhands(row)? {
                    let (under, by_class, mut fold) =
                        match folded.iter().rposition(|(n, ..)| *n == l) {
                            Some(i) => {
                                let f = folded.remove(i);
                                (f.1, f.4 && *class, f.5)
                            }
                            // The base's, else what the node takes unwritten (a
                            // link's colour), else no row.
                            None => match base_of(&base, &l)? {
                                Some((value, i)) => {
                                    let a = &base[i];
                                    let fold = Fold {
                                        base: a.written.then(|| (a.span, a.name.clone())),
                                        parts: Vec::new(),
                                        selection: choices.get(&a.name).cloned(),
                                    };
                                    (value, *class, fold)
                                }
                                None => {
                                    let base = implied
                                        .iter()
                                        .rfind(|(n, _)| *n == l)
                                        .map(|(_, e)| e.clone())
                                        .unwrap_or(Expr::None(row.span));
                                    (base, *class, Fold::default())
                                }
                            },
                        };
                    // The author's row owns what it folds, unless its base is
                    // a metric the compiler writes, which no author may (a
                    // grouped list's ground): then the fold stays implied.
                    let metric = metric_in(&under);
                    if metric {
                        fold.base = None;
                    }
                    // (Two parts of one state each stay: a later one with a
                    // `none` arm, or over fewer sides, leaves the earlier's.)
                    fold.parts.push((state, row.span));
                    let literal = literal_role(Some(state), &condition);
                    if self.sites.is_some() {
                        let base = fold.selection.take().unwrap_or_else(|| match &fold.base {
                            Some((span, _)) => crate::selection::Choice::row(&under, *span),
                            None => crate::selection::Choice::unwritten(row.span),
                        });
                        let selected = if *class {
                            choices
                                .get(&contract_syntax::state::state_attr(
                                    &format!(":{state}"),
                                    &row.name,
                                ))
                                .cloned()
                        } else {
                            None
                        }
                        .unwrap_or_else(|| crate::selection::Choice::row(&v, row.span));
                        fold.selection = Some(if literal && !unset_in(&v) {
                            selected
                        } else {
                            crate::selection::Choice::choose(
                                condition.clone(),
                                selected,
                                base,
                                Some(state),
                                None,
                            )?
                        });
                    }
                    let value = choose((!literal).then(|| condition.clone()), v, under, row.span)?;
                    folded.push((l, value, row.span, row.written && !metric, by_class, fold));
                }
            }
        }
        let disabled_look = parts.iter().any(|(s, ..)| *s == "disabled");
        let base_styled = self.styles_disabled(&base, scope);
        let expanded_class_len = class_len;
        let class_len = expanded[..class_len.min(expanded.len())]
            .iter()
            .filter(|a| state_of(&a.name).is_none())
            .count();
        // `:active`'s rows as the press paint's. The node's own row written
        // before one of its own rows lowers at its written place; every
        // other follows the base rows and the folds. Of one row written
        // twice the later holds, wherever the earlier stood: the class's
        // under the node's, and the node's own in the order written.
        let mut early: Vec<(usize, Attr)> = Vec::new();
        let mut late: Vec<(Attr, bool)> = Vec::new();
        for (i, a) in expanded.iter().enumerate() {
            let Some(("active", row)) = state_of(&a.name) else {
                continue;
            };
            let row = press_row(
                &Attr {
                    name: row.to_string(),
                    ..a.clone()
                },
                &base,
            )?;
            let row = Attr {
                name: a.name.clone(),
                ..row
            };
            let class = i < expanded_class_len;
            let followed = expanded[i + 1..]
                .iter()
                .any(|b| state_of(&b.name).is_none());
            early.retain(|(_, r)| r.name != row.name);
            late.retain(|(r, _)| r.name != row.name);
            if !class && followed {
                let at = expanded[..i]
                    .iter()
                    .filter(|b| state_of(&b.name).is_none())
                    .count();
                early.push((at, row));
            } else {
                late.push((row, class));
            }
        }
        let mut attrs = Vec::with_capacity(base.len() + early.len());
        let mut placed = Vec::new();
        let mut early_rows = early.into_iter().peekable();
        for (i, a) in base.into_iter().enumerate() {
            while let Some((_, row)) = early_rows.next_if(|(at, _)| *at == i) {
                placed.push(attrs.len());
                attrs.push(row);
            }
            attrs.push(a);
        }
        let base_len = attrs.len();
        let (mut by_class, mut folds) = (Vec::new(), Vec::new());
        for (name, value, span, written, class, fold) in folded {
            attrs.push(Attr {
                name,
                value,
                span,
                written,
            });
            by_class.push(class);
            folds.push(fold);
        }
        let pressed = attrs.len();
        for (row, class) in late {
            attrs.push(row);
            by_class.push(class);
        }
        Ok(Some(Folded {
            attrs,
            looks,
            disabled_look: disabled_look || base_styled,
            class_len,
            base_len,
            pressed,
            early: placed,
            by_class,
            folds,
        }))
    }
}
