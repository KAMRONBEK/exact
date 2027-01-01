//! `lower-state-dead`: a node's own `:disabled` part without a local or inherited condition, or its
//! own `:checked` where it writes none of `checked`, `aria-checked`, `aria-selected` and
//! `aria-pressed`, or its own `:active` where it has no `press` and is no pressable link
//! (`link` or `button` with an `href`), which the host's press needs: the state never holds,
//! so its rows never show. A bound expression counts as written. A class's part is not
//! judged: a shared style's `:disabled` on a node that is never disabled is the ordinary
//! case. An `:active` part under an element with a `press` names that element, whose own block
//! can hold the rows.

use crate::repeats::{Once, Repeats};
use crate::{fieldset, tags, LowerError};
use contract_syntax::state::{child_of, state_of};
use contract_syntax::{Attr, Expr, Node};
use exact_kernel_style::NodeType;

/// What each state reads.
const READS: [(&str, &[&str]); 4] = [
    ("disabled", &["disabled"]),
    ("destructive", &["destructive"]),
    (
        "checked",
        &["checked", "aria-checked", "aria-selected", "aria-pressed"],
    ),
    ("active", &["press"]),
];

/// The element around a node that has the `press`: its tag, line and component instance.
type Pressed<'a> = Option<(&'a str, u32, u32)>;

/// Whether the attribute `name` is written as the text `value`.
fn says(attrs: &[Attr], name: &str, value: &str) -> bool {
    let text = |a: &Attr| matches!(&a.value, Expr::Str(text, _) if text == value);
    attrs.iter().any(|a| a.name == name && text(a))
}

/// What the children of an element have around them. A native button's press restyles no child,
/// and nothing inside a paragraph or an `svg` can be named.
fn around<'a>(
    outer: Pressed<'a>,
    tag: &'a str,
    attrs: &[Attr],
    (line, instance): (u32, u32),
) -> Pressed<'a> {
    let kind = tags::tag(tag).map(|t| t.node_type);
    if !matches!(kind, Some(NodeType::View | NodeType::Pressable)) {
        None
    } else if !attrs.iter().any(|a| a.name == "press") {
        outer
    } else {
        (tag != "button" || says(attrs, "appearance", "none")).then_some((tag, line, instance))
    }
}

/// Whether `#id:` can be written in a state part.
fn nameable(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !contract_syntax::is_reserved(id)
}

/// Where the rows of a dead `:active` part show, if the press is on an element around the node
/// that can name it: one written in the same component. A `#name:` block takes only literal
/// rows, and no other name.
fn remedy(pressed: Pressed, tag: &str, attrs: &[Attr], instance: u32) -> Option<String> {
    let (owner, line, _) = pressed.filter(|(.., owner)| *owner == instance)?;
    let kind = tags::tag(tag)?.node_type;
    let named = matches!(
        kind,
        NodeType::View | NodeType::Text | NodeType::Image | NodeType::Svg
    );
    let literal = |a: &Attr| matches!(a.value, Expr::Str(..) | Expr::Number(..) | Expr::Bool(..));
    let mut rows = attrs
        .iter()
        .filter(|a| state_of(&a.name).is_some_and(|(state, _)| state == "active"));
    if !named || !rows.all(|a| literal(a) && child_of(&a.name).is_none()) {
        return None;
    }
    let id = attrs.iter().find(|a| a.name == "id").map(|a| &a.value);
    let place = match id {
        Some(Expr::Str(id, _)) if nameable(id) => format!("put them under `#{id}:` in its `:active:` block"),
        Some(_) => return None,
        None => format!("name this element, as `{tag}#name`, and put them under `#name:` in the other's `:active:` block"),
    };
    Some(format!(
        ". To show them while the `{owner}` on line {line} is pressed, {place}"
    ))
}

/// Every node's own state part that its node never meets.
pub(super) fn dead(
    checked: &contract_types::Checked<'_>,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let root = &checked.expanded.root;
    let mut once = Once::new(repeats);
    let mut stack: Vec<_> = root.view.iter().map(|n| (n, false, None)).collect();
    while let Some((node, grouped, pressed)) = stack.pop() {
        match node {
            Node::Element {
                tag,
                attrs,
                children,
                span,
                instance,
                ..
            } => {
                for (state, reads) in READS {
                    if grouped && state == "disabled" && fieldset::control(tag) {
                        continue;
                    }
                    // A pointer can change its cursor even when the node has no press action.
                    let part = attrs.iter().find(|a| {
                        state_of(&a.name).is_some_and(|(s, row)| {
                            s == state && (s != "active" || row != "cursor")
                        })
                    });
                    // A pressable link (`link`, `button`) with an `href` (bound, or a literal URL)
                    // is pressed as CSS's `:active` holds on it; a `text` link is never pressed.
                    let link = state == "active"
                        && matches!(tag.as_str(), "link" | "button")
                        && attrs.iter().any(|a| {
                            a.name == "href" && !matches!(&a.value, contract_syntax::Expr::Str(u, _) if u.is_empty())
                        });
                    if part.is_some()
                        && state == "disabled"
                        && tag == "button"
                        && pending(checked, attrs)
                    {
                        continue;
                    }
                    if let Some(part) = part.filter(|_| {
                        !link && !attrs.iter().any(|a| reads.contains(&a.name.as_str()))
                    }) {
                        let remedy = (state == "active")
                            .then(|| remedy(pressed, tag, attrs, *instance))
                            .flatten();
                        out.push(LowerError {
                            id: "lower-state-dead",
                            message: format!(
                                "`:{state}` never holds here: the node writes no {}, so its rows never show{}",
                                reads.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(" or "),
                                remedy.unwrap_or_default()
                            ),
                            span: part.span,
                        });
                    }
                }
                let group = tag == "fieldset" && attrs.iter().any(|a| a.name == "disabled");
                let pressed = around(pressed, tag, attrs, (span.line, *instance));
                if once.first(children, || (group, grouped, pressed)) {
                    stack.extend(
                        fieldset::grouped(children, group)
                            .map(|(n, inner)| (n, grouped || inner, pressed)),
                    );
                }
            }
            other => {
                // A `for` makes many of a child, so an element outside it cannot name one.
                let pressed = pressed.filter(|_| !matches!(other, Node::Each { .. }));
                for list in other.child_lists() {
                    if once.first(list, || (false, grouped, pressed)) {
                        stack.extend(list.iter().map(|n| (n, grouped, pressed)));
                    }
                }
            }
        }
    }
}

fn pending(checked: &contract_types::Checked<'_>, attrs: &[contract_syntax::Attr]) -> bool {
    let Some((name, _)) = attrs
        .iter()
        .rfind(|a| a.name == "press")
        .and_then(|a| crate::components_frames::split_action_arg(&a.value))
    else {
        return false;
    };
    checked
        .expanded
        .root
        .actions
        .iter()
        .zip(&checked.types.components[0].actions)
        .any(|(action, params)| {
            action.name == name
                && contract_types::Ty::list_action(params)
                && matches!(action.body.last(), Some(contract_syntax::Stmt::Send { .. }))
        })
}

#[test]
fn a_group_supplies_disabled_except_in_the_first_legend() {
    let source = r#"component App:
  view:
    fieldset disabled=true:
      legend:
        button "Toggle" appearance="none":
          :disabled:
            opacity=0.5
      button "Save" appearance="none":
        :disabled:
          opacity=0.5
"#;
    let mut warnings = Vec::new();
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, crate::tags::style).unwrap();
    let repeats = Repeats::of(&checked.expanded.root.view, false);
    dead(&checked, &repeats, &mut warnings);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].span.line, 7);
}
