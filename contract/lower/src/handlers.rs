//! A handler attribute: its action named, its arity and payload types
//! checked against the event (LLP 1006 §8, LLP 1017 P1b), its bound
//! arguments lowered.
use crate::{err, LowerError, Lowerer};
use contract_syntax::{Attr, Expr};
use contract_types::{Scope, Ty};
use exact_plan::{ActionsId, Code, EventKind};

/// `toggle` written on an element that neither opens nor closes. HTML fires
/// `toggle` at a popover as it opens or closes, never at the button that
/// opens it, so on another element the handler would never run. On a `button`
/// it would also cost the button its native face: a native button takes no
/// `toggle` (LLP 1069.011 D5). The search of a route's header opens and
/// closes too (LLP 1263.002 D1), and so do a row's swipe actions
/// (LLP 1263.004 D14).
pub(crate) fn unheard_toggle(
    tag: &str,
    attrs: &[Attr],
    a: &Attr,
    in_header: bool,
) -> Option<LowerError> {
    if a.name != "toggle"
        || attrs.iter().any(|a| a.name == "popover")
        || crate::swipe_rows::opens(attrs)
        || in_header && crate::search::is_search(tag, attrs)
    {
        return None;
    }
    let instead = if tag == "input" {
        "an `input type=\"search\"` in a route's `header` says that its search opened or closed"
    } else if tag == "summary" {
        "a `summary` runs the `toggle` of its `details`"
    } else if tag == "dialog" {
        "a `dialog` says it closed with `close`"
    } else if attrs.iter().any(|a| a.name.starts_with("swipe")) {
        "a `scroll` says that its swipe actions opened when it names them with `SwipeActions(ids=[…])`"
    } else {
        "to act when it is pressed, use `press`"
    };
    Some(LowerError {
        id: "lower-handler-tag",
        message: format!("`toggle` fires at a popover, a `details` or a row's swipe actions as they open or close (HTML's `ToggleEvent`), never at the button that opens them, and this `{tag}` is none of these, so its `toggle` would never run. Write `toggle=` on the element with `popover`, on the `details`, or on the row with `delete=` (its `newState` says which way it went); {instead}"),
        span: a.span,
    })
}

impl Lowerer<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handler(
        &mut self,
        tag: &str,
        event: &str,
        control: Option<&str>,
        a: &Attr,
        scope: &Scope,
        locals: u16,
        handlers: &mut Vec<(EventKind, ActionsId, Vec<Code>)>,
    ) -> Result<(), LowerError> {
        if event == "submit" && tag == "textarea" {
            return err(
                "lower-handler-tag",
                "a `textarea` has no `submit` because Return inserts a newline. \
                 For multiline text, use `textarea bind=draft` followed by `button \"Send\" press=send`. \
                 To send on Return, use a single-line `input bind=draft submit=send`. \
                 Keep the field's label.",
                a.span,
            );
        }
        if (matches!(event, "beforeinput" | "compositionstart" | "compositionend")
            || event == "selectionchange" && matches!(tag, "input" | "textarea"))
            && !contract_syntax::edits_text(control)
        {
            return err(
                "lower-attr-tag",
                format!("`{event}` requires a plain text input or textarea"),
                a.span,
            );
        }
        if event == "scrollsnapchange" && !matches!(tag, "scroll" | "list") {
            return err(
                "lower-attr-tag",
                format!("`scrollsnapchange` fires at the scroller that snaps, and this is a `{tag}`. Put it on the `scroll` or `list` with `scroll-snap-type`"),
                a.span,
            );
        }
        let (action, _) = contract_syntax::switched_handler(event, &a.value);
        let (name, args, ai, action_param_tys) = self.action_target(action, a.span)?;
        // The view is inlined, so a handler behind a child's `action`
        // prop names the real action here: its arity is checked now,
        // not at dispatch (LLP 1006 §8's circle-back; LLP 1017 P1b).
        let valid = contract_analyze::handler_accepts(
            contract_syntax::typed_event(event, control),
            args.len(),
            action_param_tys,
        );
        if !valid && event == "cancel" && a.written == crate::IMPLIED {
            return err(
                "lower-alertdialog",
                format!("The Cancel button also runs `{name}` on Escape or Back, which supply no press event. Give the button an action that takes no parameter."),
                a.span,
            );
        }
        if !valid {
            let params: Vec<(String, Ty)> = if ai < self.root.actions.len() {
                (self.root.actions[ai].params.iter())
                    .map(|p| p.name.clone())
                    .zip(action_param_tys.iter().cloned())
                    .collect()
            } else {
                action_param_tys
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| (format!("arg{i}"), ty.clone()))
                    .collect()
            };
            let arg_types: Vec<Option<Ty>> = args
                .iter()
                .map(|a| scope.probe(a, &self.types.shapes).ok())
                .collect();
            return err(
                "lower-handler-arity",
                contract_analyze::handler_arity_message(
                    event, control, name, args, &params, &arg_types,
                ),
                a.span,
            );
        }
        // Then optionally its `ReorderEvent` (LLP 1094 D2), which the
        // arity rule holds to its type.
        if event == "reorderdrop"
            && action_param_tys[args.len()..]
                .get(..2)
                .is_none_or(|p| !Ty::reorder_drop(p))
        {
            return err(
                "lower-handler-type",
                "`reorderdrop` supplies string and option<string>, then optionally a `ReorderEvent`. To move all the rows that the list's `bind` selects, take their keys as `string[]` in place of the string",
                a.span,
            );
        }
        if matches!(
            event,
            "pan"
                | "panrelease"
                | "pinch"
                | "pinchrelease"
                | "zoomend"
                | "detentrelease"
                | "heightrelease"
                | "transformgeometry"
                | "transformrelease"
        ) && action_param_tys[args.len()..]
            .iter()
            .take(
                *contract_analyze::handler_arity(event, 0)
                    .expect("a numeric event")
                    .start(),
            )
            .any(|ty| *ty != Ty::Number)
        {
            return err(
                "lower-handler-type",
                format!("`{event}` supplies only numeric payload parameters"),
                a.span,
            );
        }
        let codes = if Ty::list_action(action_param_tys) {
            if tag == "list" && event == "press" {
                // The selection supplies both the keys and the arm at activation.
                Vec::new()
            } else {
                self.list_event(tag, ai, a.span, scope, locals)?
            }
        } else {
            self.handler_args(args, scope, locals)?
        };
        let kind = EventKind::from_name(event).expect("tag table admitted an unknown handler");
        handlers.push((kind, self.actions[ai], codes));
        Ok(())
    }

    pub(crate) fn handler_target<'a>(
        &self,
        a: &'a Attr,
    ) -> Result<(&'a str, &'a [Expr], usize, &[Ty]), LowerError> {
        self.action_target(&a.value, a.span)
    }

    fn action_target<'a>(
        &self,
        action: &'a Expr,
        span: contract_syntax::Span,
    ) -> Result<(&'a str, &'a [Expr], usize, &[Ty]), LowerError> {
        let Some((name, args)) = crate::components_frames::split_action_arg(action) else {
            return err(
                "lower-handler",
                "a handler is an action name or `action(args)`",
                span,
            );
        };
        let unknown = || LowerError {
            id: "lower-unknown-action",
            message: format!("`{name}` is not an action of the component"),
            span,
        };
        let &ai = self.action_names.get(name).ok_or_else(unknown)?;
        let component = &self.types.components[self.components.active_component];
        let params = if let Some(params) = component.actions.get(ai) {
            params
        } else {
            let &prop = self
                .components
                .active_action_prop_types
                .get(&ai)
                .ok_or_else(unknown)?;
            let Some(params) = crate::components_frames::action_prop_params(&component.props[prop])
            else {
                return err(
                    "lower-unknown-action",
                    format!("`{name}` is not a typed action prop"),
                    span,
                );
            };
            params
        };
        Ok((name, args, ai, params))
    }

    pub(crate) fn handler_args(
        &mut self,
        args: &[Expr],
        scope: &Scope,
        locals: u16,
    ) -> Result<Vec<Code>, LowerError> {
        args.iter()
            .map(|arg| self.expr_code(arg, scope, locals))
            .collect()
    }
}
