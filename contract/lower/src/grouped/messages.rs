//! The grouped list's refusals that name an edit (LLP 1116.014 D1, LLP 1116.018).

use super::{is, Stray};
use contract_syntax::Nodes;
use contract_syntax::{Attr, Expr, Node, Span};
use std::collections::HashSet;

/// LLP 1116.014 D1: the edit that puts a `header` or `footer` where UIKit
/// draws one. Its text can come and go ([`conditional_label`]).
pub(super) fn stray_message(stray: &Stray) -> String {
    let (tag, place) = (
        &stray.tag,
        if stray.tag == "header" {
            "first"
        } else {
            "last"
        },
    );
    match stray.flow {
        None => format!(
            "move `{tag}` to the section's {place} line: a section's `header` comes first and its `footer` last"
        ),
        Some("for") => format!(
            "move `{tag}` to the section's {place} line, outside `for`: a section has one `{tag}`"
        ),
        Some(flow @ ("if" | "match")) => format!(
            "move `{tag}` to the section's {place} line and put the `{flow}` inside it, around its `text`: without a text the section has no {tag} and no space for one, and its rows stay as they are"
        ),
        Some(flow) => format!(
            "move `{tag}` to the section's {place} line, outside `{flow}`: a {tag} that changes is `text (cond ? \"A\" : \"B\")` in it"
        ),
    }
}

/// The edit for a chain of texts that `attr` keeps from being one.
fn differs(tag: &str, arm: &str, attr: &Attr, how: &How) -> String {
    let name = &attr.name;
    let what = match how {
        How::Alone => {
            format!("`{name}` is on this `{arm}`, but not on every `{arm}` in the `{tag}`")
        }
        How::Value => format!(
            "`{name}` has another value on this `{arm}` than on the one before it in the `{tag}`"
        ),
        How::Computed => {
            format!("`{name}` is computed on this `{arm}`, one of several in the `{tag}`")
        }
        How::Order => format!(
            "`{name}` is in another place on this `{arm}` than on the one before it in the `{tag}`"
        ),
    };
    format!(
        "{what}. A section's `{tag}` is one label, so the texts that a condition chooses take the same attributes, with the same literal values in the same order; only the words and `testId` can differ. Make `{name}` the same on each, or write one `{arm}` with it: `{arm} (cond ? \"A\" : \"B\") {name}=…`"
    )
}

/// How many texts an `if` / `else if` / `else` chain chooses between, when
/// every arm is one `text` and the chain has an `else`.
fn texts_chosen(node: &Node) -> Option<usize> {
    let Node::When {
        then, otherwise, ..
    } = node
    else {
        return None;
    };
    let arm = |nodes: &[Node]| match nodes {
        [only] if is(only, "text") => Some(1),
        [inner @ Node::When { .. }] => texts_chosen(inner),
        _ => None,
    };
    Some(arm(then)? + arm(otherwise)?)
}

/// LLP 1116.018: the edit for a `header` or `footer` that holds more than one
/// `text`. A repair told only the rule moved or dropped the status a chain of
/// texts showed; this names the edit that keeps every arm, and where it goes.
pub(super) fn label(tag: &str, children: &[Node], span: Span) -> (String, Span) {
    if let [chain] = children {
        let arm = arm_tag(tag, chain);
        if let Err(Unfolded::Differs(attr, how)) = fold(chain, arm) {
            return (differs(tag, arm, &attr, &how), attr.span);
        }
    }
    (shape(tag, children), span)
}

fn shape(tag: &str, children: &[Node]) -> String {
    if tag == "header" {
        const ROW: &str = "For a trailing count or control, put one `row` in the header with a `text` title, an empty `box flex=1` and one `text`, `select` or `button`.";
        if !matches!(children, [Node::When { .. } | Node::Match { .. }]) {
            return format!("Put one `text`, one `strong` for a prominent heading, a `button` with `aria-expanded` and `press`, or a `column` of text labels in the section header. A label in the column can be a `row` of one `text` and its images. {ROW}");
        }
        if Node::walk(children).any(|node| is(node, "row")) {
            return format!("{ROW} Use one condition to show the row, with no `else`. To change the title, choose its text inside the row.");
        }
    }
    match children {
        [chain] => match texts_chosen(chain) {
            Some(n) => format!(
                "write this `{tag}`'s {n} texts as one `text` whose words the same conditions choose, in order: `text (first ? \"A\" : second ? \"B\" : \"C\")` for `if first` / `else if second` / `else`. UIKit draws a section's `{tag}` as one string"
            ),
            None if arm_tag(tag, chain) == "strong" => "put a `strong` in every case of this `header`, or write one `strong (cond ? \"A\" : \"B\")`: a heading is prominent in every case or in none".into(),
            None if partial(children) => format!("a `{tag}` that comes and goes holds one `text` in each case that shows it; with more than one such case, their components have no `state`, `resource` or `mutation`"),
            None => format!("a section's `{tag}` holds one `text`, the words UIKit draws there"),
        },
        _ => format!(
            "a section's `{tag}` holds one `text`, the words UIKit draws there: join its texts into one, or move the others into the section's rows"
        ),
    }
}

/// Whether `line` is a `row` of one `text` with pictures beside it.
fn pictured(line: &Node) -> bool {
    let Node::Element { tag, children, .. } = line else {
        return false;
    };
    tag == "row"
        && children.iter().filter(|c| is(c, "text")).count() == 1
        && children.iter().all(|c| is(c, "text") || is(c, "image"))
}

/// A column keeps each header label independent. A conditional label
/// still chooses one text at a time.
pub(super) fn text_label(tag: &str, children: &[Node]) -> bool {
    if let [Node::Element {
        tag: column,
        children: labels,
        ..
    }] = children
    {
        if tag == "header" && column == "column" {
            return !labels.is_empty()
                && labels
                    .iter()
                    .all(|label| is(label, "text") || pictured(label));
        }
    }
    matches!(children, [only] if is(only, "text") || tag == "header" && is(only, "strong") || !partial(children) && fold(only, arm_tag(tag, only)).is_ok())
}

/// The tag that every arm of a label's chain has: `strong` for a prominent heading.
fn arm_tag(tag: &str, chain: &Node) -> &'static str {
    let strong = Node::walk(std::slice::from_ref(chain)).any(|node| is(node, "strong"));
    if tag == "header" && strong {
        "strong"
    } else {
        "text"
    }
}

/// Whether a header's label is a prominent heading, in every case of a chain.
pub(super) fn prominent(label: &[Node]) -> bool {
    match label {
        [only @ (Node::When { .. } | Node::Match { .. })] => arm_tag("header", only) == "strong",
        [only] => is(only, "strong"),
        _ => false,
    }
}

/// The two arms of an `if` or a `match`.
fn arms(node: &Node) -> Option<(&[Node], &[Node])> {
    match node {
        Node::When {
            then, otherwise, ..
        } => Some((then, otherwise)),
        Node::Match { some, none, .. } => Some((&some.1, none)),
        _ => None,
    }
}

/// Pruning leaves the condition in the tree. Its empty arm cannot hide the label.
fn live_arm(node: &Node) -> Option<&[Node]> {
    let Node::When {
        cond,
        then,
        otherwise,
        ..
    } = node
    else {
        return None;
    };
    let (live, dead) = if contract_syntax::inline::settled(cond)? {
        (then, otherwise)
    } else {
        (otherwise, then)
    };
    dead.is_empty().then_some(live)
}

/// Whether a condition can leave `nodes`, a label's children or an arm of
/// its chain, without a text.
fn partial(nodes: &[Node]) -> bool {
    match nodes {
        [] => true,
        [only] => live_arm(only).map_or_else(
            || arms(only).is_some_and(|(a, b)| partial(a) || partial(b)),
            partial,
        ),
        _ => false,
    }
}

/// Whether `nodes` show a text, by the chain's own conditions.
fn shown(nodes: &[Node], span: Span) -> Expr {
    match nodes {
        [chain] if partial(nodes) => {
            if let Some(live) = live_arm(chain) {
                return shown(live, span);
            }
            let (first, second) = arms(chain).expect("only a chain is partial");
            choose(chain, shown(first, span), shown(second, span))
        }
        _ => Expr::Bool(!nodes.is_empty(), span),
    }
}

/// Whether a [`conditional_label`] has its text, read from the section. `None` when a condition
/// stands in an arm with declarations of its own, whose names the section cannot read.
pub(super) fn label_shown(label: &Node, declaration_arms: &HashSet<(u32, u8)>) -> Option<Expr> {
    fn reads(nodes: &[Node], declaration_arms: &HashSet<(u32, u8)>) -> bool {
        let [chain] = nodes else { return true };
        let (Some((first, second)), Node::When { tag, .. } | Node::Match { tag, .. }) =
            (arms(chain), chain)
        else {
            return true;
        };
        [first, second].into_iter().zip(0..).all(|(arm, side)| {
            !partial(arm)
                || arm.is_empty()
                || !declaration_arms.contains(&(*tag, side)) && reads(arm, declaration_arms)
        })
    }
    let Node::Element { children, span, .. } = label else {
        return None;
    };
    reads(children, declaration_arms).then(|| shown(children, *span))
}

/// LLP 1116.017 D3: a label whose chain leaves some case without a text is
/// in the section only while there is one. The rows stay outside the
/// condition, so a field among them keeps its node. `spaces` are the boxes
/// below the footer, and in its place while there is none.
pub(super) fn conditional_label(
    label: &Node,
    spaces: Option<&[Node; 2]>,
    declaration_arms: &HashSet<(u32, u8)>,
) -> Option<Node> {
    let Node::Element {
        tag,
        children,
        span,
        ..
    } = label
    else {
        return None;
    };
    let [chain] = children.as_slice() else {
        return None;
    };
    if !matches!(tag.as_str(), "header" | "footer") || !partial(children) {
        return None;
    }
    let [below, bare] = [0, 1].map(|at| spaces.map(|boxes| boxes[at].clone()));
    let mut chain = chain;
    // Keep a region that binds names used by the inner condition.
    while let Some([inner]) = live_arm(chain) {
        if let Node::When { tag, .. } = chain {
            if declaration_arms.contains(&(*tag, 0)) || declaration_arms.contains(&(*tag, 1)) {
                break;
            }
        }
        chain = inner;
    }
    let mut out = chain.clone();
    let (first, second) = match &mut out {
        Node::When {
            then, otherwise, ..
        } => (then, otherwise),
        Node::Match { some, none, .. } => (&mut some.1, none),
        _ => return None,
    };
    // One arm has the text: the label goes into it, where the arm's names
    // and declarations stay in reach.
    if first.is_empty() != second.is_empty() {
        let (arm, empty) = if first.is_empty() {
            (second, first)
        } else {
            (first, second)
        };
        empty.extend(bare);
        let mut inner = label.clone();
        if let Node::Element { children, .. } = &mut inner {
            *children = std::mem::take(arm);
        }
        *arm = match conditional_label(&inner, spaces, declaration_arms) {
            Some(chain) => vec![chain].into(),
            None => {
                let label = fold_label(&inner, declaration_arms).or_else(|| {
                    let Node::Element { children, .. } = &mut inner else {
                        return None;
                    };
                    (text_label(tag, children)
                        || super::section::header_title(tag, children).is_some())
                    .then(|| inner.clone())
                })?;
                std::iter::once(label).chain(below).collect()
            }
        };
        return Some(out);
    }
    let (Node::When { tag: region, .. } | Node::Match { tag: region, .. }) = chain else {
        return None;
    };
    let label = folded(label, declaration_arms)?;
    Some(Node::When {
        tag: *region,
        cond: shown(children, *span),
        then: std::iter::once(label).chain(below).collect(),
        otherwise: bare.into_iter().collect(),
        span: chain.span(),
    })
}

/// Whether `c` is a `header` or `footer` that lowering writes anew
/// ([`fold_label`], [`conditional_label`]) when it labels a grouped list's
/// section: the design server's write check leaves its rows to the build
/// (`theme::scan`).
pub(crate) fn folds(c: &Node, declaration_arms: &HashSet<(u32, u8)>) -> bool {
    fold_label(c, declaration_arms).is_some()
        || conditional_label(c, None, declaration_arms).is_some()
}

/// LLP 1116.017 D3: a `header` or `footer` whose one child is an `if` /
/// `else if` / `else` chain, every arm one `text` (in a `header`, or every arm one `strong`)
/// with the same literal attributes, is that one label with its words chosen by the same
/// conditions in order, and its `testId` too when the arms' differ. A
/// `match` among them is read as an `if` is, its words chosen by a `match`
/// expression. `None` leaves the label as written. A chain is not folded
/// away when one of its arms owns a declaration (`declaration_arms`): what
/// the arm owns would go with it.
pub(super) fn fold_label(label: &Node, declaration_arms: &HashSet<(u32, u8)>) -> Option<Node> {
    match label {
        Node::Element { children, .. } if !partial(children) => folded(label, declaration_arms),
        _ => None,
    }
}

/// [`fold_label`] of any chain: a case without a text has the empty string.
fn folded(label: &Node, declaration_arms: &HashSet<(u32, u8)>) -> Option<Node> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
    } = label
    else {
        return None;
    };
    if !matches!(tag.as_str(), "header" | "footer") {
        return None;
    }
    let [chain @ (Node::When { .. } | Node::Match { .. })] = children.as_slice() else {
        return None;
    };
    if !declaration_arms.is_empty()
        && Node::walk(children).any(|node| match node {
            Node::When { tag, .. } | Node::Match { tag, .. } => {
                declaration_arms.contains(&(*tag, 0)) || declaration_arms.contains(&(*tag, 1))
            }
            _ => false,
        })
    {
        return None;
    }
    let arm = arm_tag(tag, chain);
    let (words, text_attrs, text_span) = fold(chain, arm).ok()?;
    Some(Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: attrs.clone(),
        children: vec![Node::Element {
            tag: arm.into(),
            positional: vec![words],
            attrs: text_attrs,
            children: Nodes::new(),
            span: text_span,
            instance: *instance,
        }]
        .into(),
        span: *span,
        instance: *instance,
    })
}

/// Why a chain is not one `text`.
enum Unfolded {
    /// An arm is something else than one `text` of words alone.
    Shape,
    Differs(Attr, How),
}

/// How an attribute keeps two arms from being one `text`.
enum How {
    Alone,
    Value,
    Computed,
    Order,
}

type Folded = (Expr, Vec<Attr>, Span);

/// The chain's words as one expression, with the attributes of its one `label`.
fn fold(node: &Node, label: &str) -> Result<Folded, Unfolded> {
    let arm = |nodes: &[Node]| match nodes {
        [Node::Element {
            tag,
            positional,
            attrs,
            children,
            span,
            ..
        }] if tag == label && positional.len() == 1 && children.is_empty() => {
            Ok((positional[0].clone(), attrs.clone(), *span))
        }
        [inner @ (Node::When { .. } | Node::Match { .. })] => fold(inner, label),
        _ => Err(Unfolded::Shape),
    };
    if let Some(live) = live_arm(node) {
        return arm(live);
    }
    let (first, second) = arms(node).ok_or(Unfolded::Shape)?;
    let empty = |(_, attrs, at): &Folded| (Expr::Str(String::new(), *at), attrs.clone(), *at);
    let ((yes, mut attrs, at), (no, mut others, _)) = match (first, second) {
        (first, []) => {
            let shown = arm(first)?;
            let hidden = empty(&shown);
            (shown, hidden)
        }
        ([], second) => {
            let shown = arm(second)?;
            (empty(&shown), shown)
        }
        _ => (arm(first)?, arm(second)?),
    };
    let test_ids = [&mut attrs, &mut others].map(|attrs| {
        let at = attrs.iter().position(|a| a.name == "testId")?;
        Some((at, attrs.remove(at)))
    });
    if let Some((attr, how)) = difference(&attrs, &others) {
        return Err(Unfolded::Differs(attr.clone(), how));
    }
    if let Some((at, id)) = test_id(node, test_ids) {
        attrs.insert(at, id);
    }
    Ok((choose(node, yes, no), attrs, at))
}

/// What `node` chooses between, as one expression. A `match`'s is a `match` expression, its
/// arm's name bound in the `some` value as in the `some` arm.
fn choose(node: &Node, yes: Expr, no: Expr) -> Expr {
    let (yes, no) = (Box::new(yes), Box::new(no));
    match node {
        Node::Match {
            subject,
            some: (var, _),
            span,
            ..
        } => Expr::Match {
            subject: contract_syntax::Part::new(subject.clone()),
            var: var.clone(),
            some: yes.into(),
            none: no.into(),
            span: *span,
        },
        Node::When { cond, span, .. } => Expr::choice(cond.clone(), yes, no, *span),
        _ => unreachable!("only an `if` or a `match` is folded"),
    }
}

/// The one text's `testId`, and its place among the attributes. It draws nothing, so each arm
/// keeps its own. An empty one names no node, as on an arm without one.
fn test_id(node: &Node, ids: [Option<(usize, Attr)>; 2]) -> Option<(usize, Attr)> {
    let (at, attr) = ids.iter().flatten().next()?.clone();
    let [yes, no] = ids.map(|id| match id {
        Some((_, id)) => id.value,
        None => Expr::Str(String::new(), attr.span),
    });
    let value = if same_literal(&yes, &no) {
        yes
    } else {
        choose(node, yes, no)
    };
    Some((at, Attr { value, ..attr }))
}

/// The first attribute that keeps `a` and `b` from being the same names with the same literal
/// values, so that one text cannot carry both. A later style can override an earlier one, so
/// their order counts.
fn difference<'a>(a: &'a [Attr], b: &'a [Attr]) -> Option<(&'a Attr, How)> {
    let lacks = |attrs: &[Attr], x: &Attr| attrs.iter().all(|y| x.name != y.name);
    let alone = (a.iter().find(|x| lacks(b, x))).or_else(|| b.iter().find(|y| lacks(a, y)));
    if let Some(attr) = alone {
        return Some((attr, How::Alone));
    }
    if a.len() != b.len() {
        let longer = if a.len() > b.len() { a } else { b };
        return longer.last().map(|attr| (attr, How::Order));
    }
    a.iter().zip(b).find_map(|(x, y)| {
        if x.name != y.name {
            return Some((y, How::Order));
        }
        if let Some(attr) = [x, y].into_iter().find(|a| literal(&a.value).is_none()) {
            return Some((attr, How::Computed));
        }
        (!same_literal(&x.value, &y.value)).then_some((y, How::Value))
    })
}

fn literal(e: &Expr) -> Option<String> {
    match e {
        Expr::Str(s, _) => Some(format!("s{s}")),
        Expr::Number(n, _) => Some(format!("n{n}")),
        Expr::Bool(v, _) => Some(format!("b{v}")),
        _ => None,
    }
}

fn same_literal(a: &Expr, b: &Expr) -> bool {
    literal(a).is_some_and(|a| literal(b) == Some(a))
}

#[test]
fn a_settled_footer_leaves_only_the_dynamic_condition() {
    let file = contract_syntax::parse(
        r#"component App:
  state show = true
  view:
    Note(flag=false, show=show)
component Note(flag: bool, show: bool):
  view:
    footer:
      if flag:
        text "Other"
      else:
        if show:
          text "Note"
"#,
    )
    .unwrap();
    let full = contract_syntax::inline::expand(&file).unwrap();
    let (pruned, errors) = contract_syntax::inline::expand_pruned(&file, false, &full, true);
    assert!(errors.is_empty());
    let label = &pruned.root.view[0];
    let arms = HashSet::new();
    let shown = label_shown(label, &arms).unwrap();
    let footer = conditional_label(label, None, &arms).unwrap();
    assert!(
        matches!(
            footer,
            Node::When {
                cond: Expr::Ident(..),
                ..
            }
        ),
        "{footer:?}"
    );
    assert!(
        matches!(shown, Expr::Ternary(ref cond, ..) if matches!(**cond, Expr::Ident(..))),
        "{shown:?}"
    );
}
