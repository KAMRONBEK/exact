//! `lower-state-dead`: a node's own `:disabled` part without a local or inherited condition, or its
//! own `:checked` where it writes none of `checked`, `aria-checked`, `aria-selected` and
//! `aria-pressed`, or its own `:active` where it has no `press` and is no pressable link
//! (`link` or `button` with an `href`), which the host's press needs: the state never holds,
//! so its rows never show. A bound expression counts as written. A class's part is not
//! judged: a shared style's `:disabled` on a node that is never disabled is the ordinary
//! case.

use crate::{fieldset, LowerError};
use contract_syntax::state::state_of;
use contract_syntax::Node;

/// What each state reads.
const READS: [(&str, &[&str]); 3] = [
    ("disabled", &["disabled"]),
    (
        "checked",
        &["checked", "aria-checked", "aria-selected", "aria-pressed"],
    ),
    ("active", &["press"]),
];

/// Every node's own state part that its node never meets.
pub(super) fn dead(checked: &contract_types::Checked<'_>, out: &mut Vec<LowerError>) {
    let root = &checked.expanded.root;
    let mut stack: Vec<_> = root.view.iter().map(|n| (n, false)).collect();
    while let Some((node, grouped)) = stack.pop() {
        match node {
            Node::Element {
                tag,
                attrs,
                children,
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
                        out.push(LowerError {
                            id: "lower-state-dead",
                            message: format!(
                                "`:{state}` never holds here: the node writes no {}, so its rows never show (LLP 1121 D8)",
                                reads.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(" or ")
                            ),
                            span: part.span,
                        });
                    }
                }
                let group = tag == "fieldset" && attrs.iter().any(|a| a.name == "disabled");
                stack.extend(
                    fieldset::grouped(children, group).map(|(n, inner)| (n, grouped || inner)),
                );
            }
            other => {
                for list in other.child_lists() {
                    stack.extend(list.iter().map(|n| (n, grouped)));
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
    dead(&checked, &mut warnings);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].span.line, 7);
}
