//! The types that a component's hidden captures and its state initializers take from their uses.
use super::*;

/// A framed task's callback takes its captures' types from the arguments held for it, each read
/// in the scope that owns the task. The view holds no handler for such a callback.
pub(super) fn refine_framed_tasks(
    c: &Component,
    expansion: &Expansion,
    root: &Scope,
    handlers: &Handlers<'_>,
    ct: &mut ComponentTypes,
    types: &Types,
    errors: &mut HandlerErrors,
) {
    let calls = expansion.expanded.map_or(&[][..], |e| &e.framed_task_calls);
    if calls.is_empty() {
        return;
    }
    let owners: Vec<_> = calls.iter().map(|(_, _, owner)| *owner).collect();
    let arms = checks::owned_scopes(c, ct, types, &owners, &expansion.repeats);
    for (action, args, owner) in calls {
        let scope = match *owner {
            Owner::Root | Owner::Instance => Some(root),
            // An arm whose subject has no type yet has no scope.
            Owner::Arm { tag, arm } => arms.get(&(tag, arm)),
        };
        if let (Some(&ai), Some(scope)) = (handlers.actions.get(action.as_str()), scope) {
            refine_call_args(ai, args, scope, c, handlers, ct, &types.shapes, errors);
        }
    }
}

/// A bound argument is checked at the use. Inside the child its hidden parameter
/// can take the callee's type, even when the argument alone is `[]` or `none`.
/// Siblings that read the same capture share its type (LLP 1089 D7).
pub(super) fn share_captures(c: &Component, ct: &mut ComponentTypes, names: &Handlers<'_>) {
    let mut typed = BTreeMap::new();
    for (a, params) in c.actions.iter().zip(&ct.actions) {
        let captures = crate::calls::capture_count(a);
        if captures == 0 {
            continue;
        }
        for (p, t) in a.params.iter().take(captures).zip(params) {
            if p.ty.is_none() && t.is_complete() {
                typed.entry(p.name.as_str()).or_insert_with(|| t.clone());
            }
        }
        crate::calls::find_call(&a.body, &mut |action, held, binding| {
            binding?;
            let &ci = names.actions.get(action)?;
            let params = c.actions[ci].params.iter().zip(&ct.actions[ci]);
            for (arg, (param, ty)) in held.iter().zip(params) {
                let Expr::Ident(name, _) = arg else { continue };
                // Parents are lifted before their children. An intermediate action
                // can itself be handing on a capture of its parent's action.
                let expected = if param.name.starts_with(CAPTURE) {
                    typed.get(param.name.as_str())
                } else {
                    Some(ty)
                };
                if let Some(t) = expected.filter(|t| t.is_complete()) {
                    typed.insert(name.as_str(), t.clone());
                }
            }
            None::<()>
        });
    }
    if typed.is_empty() {
        return;
    }
    for (a, params) in c.actions.iter().zip(&mut ct.actions) {
        for (p, t) in a
            .params
            .iter()
            .take(crate::calls::capture_count(a))
            .zip(params)
        {
            if let Some(known) = typed.get(p.name.as_str()) {
                if !t.is_complete() || known.contains_enum() {
                    t.clone_from(known);
                }
            }
        }
    }
}

/// The refusal of a hidden capture nothing typed: no action of its use is
/// bound or called. It names the prop's binding (`tell=note`) and the
/// action that calls the prop, never the capture, which no author wrote.
pub(super) fn untyped_capture(c: &Component, capture: &str, declared: Span) -> TypeError {
    let found = c.actions.iter().find_map(|a| {
        crate::calls::find_call(&a.body, &mut |callee, held, binding| {
            let at = binding?;
            held.iter()
                .any(|x| matches!(x, Expr::Ident(n, _) if n == capture))
                .then_some((a, (callee, at)))
        })
    });
    let message = match found {
        Some((a, (callee, _))) => {
            let (caller, callee) = (shown(&a.name), shown(callee));
            format!("cannot infer the type of what `{callee}` carries from this binding into `{caller}`, which calls it: bind `{caller}` to a handler or call it from one")
        }
        None => "cannot infer the type of what this action prop was curried with: bind the action that calls it to a handler or call it from one".into(),
    };
    let span = found.map_or(declared, |(_, (_, binding))| binding);
    TypeError::new("type-cannot-infer", message, span)
}

/// The first name in `e` the component declares: state a placeholder's
/// arguments may not read (LLP 1048.003 D6).
pub(super) fn reads_state(e: &Expr, scope: &Scope) -> Option<(String, Span)> {
    first_free(e, &|_, _| false, &mut |name| scope.lookup(name).is_some())
}

pub(super) fn state_scope(c: &Component, ct: &ComponentTypes) -> Scope {
    let mut scope = Scope::default();
    let mut names: Vec<(String, Ref, Ty)> = c
        .props
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()))
        .collect();
    for (j, p) in c.injects.iter().enumerate() {
        let i = c.props.len() + j;
        names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
    }
    scope.push(names);
    scope
}

/// An empty list or option can get its type from a write. Replay later
/// initializers in dependency order so copies and calls see the new type.
pub(super) fn revisit_initializers(
    c: &Component,
    ct: &mut ComponentTypes,
    types: &Types,
    owners: Option<&[Owner]>,
    sink: &mut Sink,
) {
    let mut scope = state_scope(c, ct);
    for (i, state) in c.states.iter().enumerate() {
        let root = owners
            .and_then(|owners| owners.get(i))
            .is_none_or(|owner| *owner == Owner::Root);
        if i > 0 && root && ct.slots[i] != Ty::Unknown {
            match state_type(state, &scope, &types.shapes) {
                Ok(ty) => {
                    if let Some(unified) =
                        super::super::fits(&ct.slots[i], &ty, &state.expr, &scope, &types.shapes)
                    {
                        ct.slots[i] = unified;
                    } else {
                        sink.push(TypeError::new(
                            "type-state-initializer",
                            format!(
                                "the initializer of `{}` has type {ty}, but its writes require {}",
                                state.name, ct.slots[i]
                            ),
                            state.expr.span(),
                        ));
                    }
                }
                Err(error) => sink.push(error),
            }
        }
        scope.push_name((state.name.clone(), Ref::Slot(i as u32), ct.slots[i].clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &str = r#"
component Child(done: action()):
  state frame = 0
  action act:
    done()
  task arm when true:
    after(10, act)
  view:
    button "Run"
"#;

    fn handler(src: &str) -> String {
        src.replace("  task arm when true:\n    after(10, act)\n", "")
            .replace("\"Run\"", "\"Run\" press=act")
    }

    fn errors(src: &str) -> Vec<TypeError> {
        let file = contract_syntax::parse(src).unwrap();
        crate::check_all(&file, false, |_| false, None)
            .err()
            .unwrap_or_default()
    }

    #[test]
    fn a_bad_argument_leaves_independent_handler_errors_visible() {
        for (params, args, other) in [
            ("items, id", "[], missing", "type-cannot-infer"),
            ("id, items", "missing, none", "type-cannot-infer"),
            ("a, b, c", "missing", "analyze-handler-arity"),
        ] {
            let source = format!(
                r#"component App:
  action act({params}):
    let saved = 0
  view:
    button "Go" press=act({args})
"#
            );
            let errors = errors(&source);
            assert_eq!(errors.len(), 2, "{errors:?}");
            assert_eq!(errors[0].id, "type-unknown-name");
            assert_eq!(errors[1].id, other, "{errors:?}");
            if other == "type-cannot-infer" {
                assert!(errors[1].message.contains("items: <type>"));
            }
        }
    }

    #[test]
    fn a_handler_reports_only_what_the_last_pass_could_not_type() {
        let source = r#"component App:
  state picked = none
  state kind = "text"
  action choose(v):
    picked = some(v)
  action set(v):
    let saved = v
  view:
    column:
      button "Choose" press=choose("a")
      button "Bad" press=choose(missing)
      match picked:
        some(id):
          button "Set" press=set(id)
      input type=kind change=set
"#;
        let settled = errors(source);
        assert_eq!(settled.len(), 1, "{settled:?}");
        assert_eq!(settled[0].id, "type-unknown-name");
        let unresolved = errors(&source.replace("press=set(id)", ""));
        assert!(unresolved
            .iter()
            .any(|e| e.id == "type-cannot-infer" && e.span.line == 15));
    }

    #[test]
    fn captured_literals_take_the_parameter_types_through_forwarders() {
        let src = format!(
            r#"type Draft = {{ tags: string[], note: string? }}
component App:
  state last = ""
  action record(tags: string[], note: string?, draft: Draft, mode: enum<"new", "old">):
    last = mode
  view:
    Panel(done=record([], none, Draft(tags=[], note=none), "new")) key=1
component Panel(done: action()):
  view:
    Row(done=done)
component Row(done: action()):
  view:
    Child(done=done)
{CHILD}"#
        );
        let every = src.replace("after(", "every(");
        let change = src
            .replace("when true", "key=frame")
            .replace("after(10, act)", "change(act)");
        let nested = src.replace(
            "  view:\n    Child(done=done)",
            "  action finish:\n    done()\n  view:\n    Child(done=finish)",
        );
        for source in [
            &src,
            &handler(&src),
            &every,
            &change,
            &nested,
            &handler(&nested),
        ] {
            let file = contract_syntax::parse(source).unwrap();
            let checked = crate::check_all_expanded(&file, false, |_| false, None)
                .unwrap_or_else(|e| panic!("{e:?}\n{source}"));
            let actions = &checked.types.components[0].actions;
            assert_eq!(actions.last().unwrap(), &actions[0], "{source}");
            for (from, to, col) in [
                ("record([]", "record([1]", 23),
                ("record([]", "record(none", 23),
                ("\"new\"))", "\"wrong\"))", 60),
            ] {
                let wrong = source.replace(from, to);
                let errors = errors(&wrong);
                assert_eq!(errors.len(), 1, "{errors:?}");
                assert!(errors[0].message.contains("`record`"), "{errors:?}");
                assert_eq!(
                    (errors[0].id, errors[0].span.line, errors[0].span.col),
                    ("type-argument", 7, col)
                );
            }
        }
    }

    #[test]
    fn an_empty_capture_needs_the_authored_parameter_type() {
        for value in ["none", "[]"] {
            let src = format!(
                r#"component App:
  action record(items):
    let saved = items
  view:
    Child(done=record({value})) key=1
{CHILD}"#
            );
            for source in [&src, &handler(&src)] {
                let errors = errors(source);
                assert_eq!(errors.len(), 1, "{errors:?}");
                let e = &errors[0];
                assert_eq!(e.id, "type-cannot-infer");
                assert!(e.message.contains("items: <type>"), "{e}");
            }
        }
    }

    #[test]
    fn a_later_write_types_the_capture_without_a_select() {
        let src = format!(
            r#"component App:
  state picked = none
  state last = ""
  action choose(id):
    picked = some(id)
  action record(id):
    last = id
  view:
    column:
      match picked:
        some(id):
          for row in ["one"] key=row:
            let label = id
            Child(done=record(label))
      button "Pick" press=choose("a")
{CHILD}"#
        );
        let field = String::from("type Row = { id: string }\n")
            + &src
                .replace("choose(\"a\")", "choose(Row(id=\"a\"))")
                .replace("record(label)", "record(label.id)");
        for source in [&src, &handler(&src), &field, &handler(&field)] {
            let errors = errors(source);
            assert!(errors.is_empty(), "{errors:?}\n{source}");
        }
    }

    #[test]
    fn conflicting_captures_name_both_uses_even_with_another_error() {
        let src = format!(
            r#"component App:
  action record(value):
    let saved = value
  view:
    column:
      Child(done=record("a")) key=1
      Child(done=record(3)) key=2
      Child(done=record(missing)) key=3
{CHILD}"#
        );
        let forwarded = src.replace("Child(done=record", "Panel(done=record")
            + "component Panel(done: action()):\n  view:\n    Child(done=done)\n";
        for source in [&src, &handler(&src), &forwarded, &handler(&forwarded)] {
            let early = source
                .replace("record(\"a\")", "record(missing)")
                .replace("record(missing)) key=3", "record(\"a\")) key=3");
            let other = errors(&early);
            assert_eq!(other.len(), 2, "{other:?}");
            assert!(other.iter().any(|e| e.id == "type-argument"), "{other:?}");
            let errors = errors(source);
            assert_eq!(errors.len(), 2, "{errors:?}");
            assert!(errors
                .iter()
                .any(|e| e.id == "type-unknown-name" && e.span.line == 8));
            let e = errors.iter().find(|e| e.id == "type-argument").unwrap();
            assert_eq!((e.span.line, e.span.col), (7, 25));
            assert!(
                e.message.contains("line 6")
                    && e.message.contains("line 7")
                    && e.message.contains("`value`"),
                "{e}"
            );
        }
    }

    fn assert_conflict(source: &str, supplied: u32, refused: u32) {
        let errors = errors(source);
        let error = errors.iter().find(|e| e.id == "type-argument").unwrap();
        assert_eq!(error.span.line, refused);
        assert!(
            error.message.contains("`value`")
                && error.message.contains(&format!("line {supplied}"))
                && error.message.contains(&format!("line {refused}")),
            "{error}\n{source}"
        );
    }

    #[test]
    fn conflicting_bindings_can_get_the_type_from_a_later_handler_or_child() {
        let src = format!(
            r#"component App:
  action record(value):
    let saved = value
  view:
    column:
      Child(done=record(3)) key=1
      button "Save" press=record("a")
{CHILD}"#
        );
        let nested = src.replace(
            "component App:",
            "component App:\n  view:\n    Panel()\ncomponent Panel:",
        );
        for source in [&src, &handler(&src)] {
            assert_conflict(source, 7, 6);
        }
        assert_conflict(&nested, 10, 9);
        assert_conflict(
            &nested.replace(
                "button \"Save\" press=record(\"a\")",
                "Child(done=record(\"a\")) key=2",
            ),
            9,
            10,
        );
    }

    #[test]
    fn a_shorter_list_still_supplies_the_inferred_element_type() {
        let source = format!(
            r#"component App:
  state short: string[2] = ["b"]
  action record(value):
    let saved = value
  view:
    column:
      Child(done=record(short)) key=1
      Child(done=record(1)) key=2
      Child(done=record(["a", "b", "c"])) key=3
{CHILD}"#
        );
        assert_conflict(&source, 7, 8);
    }
}
