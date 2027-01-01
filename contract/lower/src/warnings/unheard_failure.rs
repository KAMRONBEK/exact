//! `lower-unheard-failure`: a person presses a button, the request brings no answer, and
//! nothing says so. `then` runs only after a good answer, so a "could not" message there is
//! never shown, and a state that the action set for the request stays set.
//!
//! One warning names every such request of the app: to a declared `source`, with a `then`, sent
//! from a `press` or a `submit` or from the `then` of another. Any reading of the failure keeps
//! it quiet. A request that no person started has nobody to tell.

use super::{clock::visit_statements, first_page::exprs, launch::authored};
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Attr, BinOp, Component, Expr, MutationDecl, Node, Stmt, UnOp};
use contract_types::Checked;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check(checked: &Checked<'_>, repeats: &Repeats, out: &mut Vec<LowerError>) {
    let root = &checked.expanded.root;
    let silent = |m: &&MutationDecl| m.then.is_some() && m.failed.is_none();
    let mut unheard: Vec<_> = root.mutations.iter().filter(silent).collect();
    if unheard.is_empty() {
        return;
    }
    let heard = heard(root, repeats);
    unheard.retain(|m| !heard.contains(&*m.name));
    if unheard.is_empty() {
        return;
    }
    let sent = by_hand(checked, repeats);
    unheard.retain(|m| sent.contains(&*m.name));
    let Some(first) = unheard.first() else {
        return;
    };
    let mut names: Vec<_> = unheard.iter().map(|m| authored(&m.name)).collect();
    let mut said = BTreeSet::new();
    names.retain(|name| said.insert(*name));
    let (one, all) = (names[0], names.join("`, `"));
    out.push(LowerError {
        id: "lower-unheard-failure",
        message: format!(
            "nothing reads the failure of `{all}`. `then` runs only after a good answer, so after a lost connection the person who pressed hears nothing, and any state set for the request stays set. Add `on failed(e):` that says what happened and sets the state back, or show `failed({one})`"
        ),
        span: first.span,
    });
}

/// The mutations whose request to a declared source a press or a submit starts.
fn by_hand<'a>(checked: &'a Checked<'_>, repeats: &Repeats) -> BTreeSet<&'a str> {
    let root = &checked.expanded.root;
    let starts = |a: &&Attr| matches!(&*a.name, "press" | "submit");
    let mut next: Vec<&str> = Vec::new();
    for node in repeats.walk(&root.view) {
        let Node::Element { attrs, .. } = node else {
            continue;
        };
        for e in attrs.iter().filter(starts).flat_map(|a| a.value.walk()) {
            if let Expr::Ident(name, _) | Expr::Call(name, ..) = e {
                next.push(name);
            }
        }
    }
    let actions: BTreeMap<_, _> = root.actions.iter().map(|a| (&*a.name, a)).collect();
    let (mut ran, mut sent) = (BTreeSet::new(), BTreeSet::new());
    while let Some(name) = next.pop() {
        let Some(action) = actions.get(name).filter(|_| ran.insert(name)) else {
            continue;
        };
        let mut send = |s: &'a Stmt, _: &[(String, ())]| {
            if let Stmt::Send { target, source, .. } = s {
                if checked.file.sources.iter().any(|s| s.name == *source) {
                    sent.insert(target.as_str());
                }
                let of = root.mutations.iter().filter(|m| m.name == *target);
                next.extend(of.filter_map(|m| m.then.as_ref()).map(|(then, _)| &**then));
            }
        };
        visit_statements(&action.body, &mut Vec::new(), &|_, _| (), &mut send);
    }
    sent
}

/// The names whose failure something reads. A view does so too with `!pending(name) && held`:
/// the wait is over and the answer did not clear `held`.
fn heard<'a>(root: &'a Component, repeats: &Repeats) -> BTreeSet<&'a str> {
    #[cfg(test)]
    HEARD_WALKS.set(HEARD_WALKS.get() + 1);
    let mut names = BTreeSet::new();
    let idents = |args: &'a [Expr]| {
        args.iter().filter_map(|arg| match arg {
            Expr::Ident(name, _) => Some(&**name),
            _ => None,
        })
    };
    for n in repeats.walk(&root.view) {
        match n {
            Node::MatchArms {
                outcome: Some(o), ..
            } => {
                names.insert(&*o.name);
            }
            Node::When {
                cond: e @ Expr::Binary(BinOp::And, ..),
                ..
            } => {
                for expr in e.walk() {
                    let Expr::Unary(UnOp::Not, inner, _) = expr else {
                        continue;
                    };
                    let Expr::Call(call, values, _) = &**inner else {
                        continue;
                    };
                    if call == "pending" {
                        names.extend(idents(values));
                    }
                }
            }
            _ => {}
        }
    }
    exprs(root, repeats, &mut |e| {
        for expr in e.walk() {
            match expr {
                Expr::Call(call, values, _) if matches!(&**call, "failed" | "failure") => {
                    names.extend(idents(values))
                }
                Expr::EnumMatch {
                    outcome: Some(o), ..
                } => {
                    names.insert(&*o.name);
                }
                _ => {}
            }
        }
    });
    names
}

#[cfg(test)]
std::thread_local! {
    static HEARD_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requests_share_one_search_for_what_is_heard() {
        let source = r#"type Ack = { ok: bool }
source save(name: string) -> Ack:
  url "https://choir.example/save"
  method "POST"
  body json
component App:
  state note = ""
  mutation first as shape Ack then done
  mutation second as shape Ack then done
  mutation third as shape Ack then done
  action keep:
    send first = save("a")
    send second = save("b")
    send third = save("c")
  action done:
    note = "Saved"
  view:
    column:
      text note
      if failed(second):
        text "Not saved"
      button "Keep" press=keep
"#;
        let file = contract_syntax::parse(source).unwrap();
        let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
        let mut warnings = Vec::new();
        HEARD_WALKS.set(0);
        check(&checked, &Repeats::default(), &mut warnings);
        assert_eq!(HEARD_WALKS.get(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].message.contains("`first`, `third`"));
    }
}
