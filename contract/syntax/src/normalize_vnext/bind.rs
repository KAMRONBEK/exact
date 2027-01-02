//! `bind=` on controls, dialogs, keyed lists and component calls (LLP 1259.003).

use crate::ast::{Attr, Component, Expr, Node, Stmt, TypeExpr};
use crate::parser::SyntaxError;
use std::collections::BTreeMap;

const LIST_PRESS: &str = "@__list_press";

/// Each component's value prop, setter prop and payload type.
pub(super) type ComponentPairs = BTreeMap<String, (String, String, TypeExpr)>;

/// A timer calls an action without arguments. Give it the same local call
/// that binds an input's captured arguments in a shared or inlined component.
pub(super) fn task_callbacks(file: &mut crate::File) {
    for c in file.components.iter_mut().skip(1) {
        for task in &mut c.tasks {
            let (_, target, span) = &mut task.timer;
            let input = c.props.iter().chain(&c.injects).any(|p| {
                p.name == *target
                    && p.ty
                        .as_ref()
                        .is_some_and(|ty| crate::inline::is_callback(ty, &file.shapes))
            });
            if !input {
                continue;
            }
            let name = format!("@timer:{target}");
            let action = std::mem::replace(target, name.clone());
            if !c.actions.iter().any(|a| a.name == name) {
                c.actions.push(crate::Action {
                    name,
                    params: Vec::new(),
                    requires: Vec::new(),
                    body: vec![Stmt::Command {
                        name: action,
                        args: Vec::new(),
                        span: *span,
                    }],
                    span: *span,
                });
            }
        }
    }
}

/// The declared type, if any, and the position of each parameter of the actions that a component
/// can name: its own, its props and its injects. A bare `action` prop declares no parameters
/// and is absent.
type ActionParams = BTreeMap<String, Vec<(Option<TypeExpr>, crate::Span)>>;

fn action_params(c: &Component) -> ActionParams {
    let own = c.actions.iter().map(|a| {
        let params = a.params.iter().map(|p| (p.ty.clone(), p.span));
        (a.name.clone(), params.collect())
    });
    let given = c
        .props
        .iter()
        .chain(&c.injects)
        .filter_map(|p| match &p.ty {
            Some(TypeExpr::Action(Some(types), _)) => {
                let params = types.iter().map(|ty| (Some(ty.clone()), ty.span()));
                Some((p.name.clone(), params.collect()))
            }
            _ => None,
        });
    own.chain(given).collect()
}

/// Lower a binding in the component that owns the state, before expansion (LLP 1259.003).
pub(super) fn desugar_binds(
    c: &mut Component,
    pairs: &ComponentPairs,
    shapes: &[crate::ast::ShapeDecl],
) -> Result<(), SyntaxError> {
    let mut bindings = Bindings {
        pairs,
        shapes,
        repeated: false,
        dialogs: BTreeMap::new(),
        generated: Vec::new(),
        generated_states: Vec::new(),
        actions: action_params(c),
        persist: &c.persist,
        states: c
            .states
            .iter()
            .map(|s| (s.name.as_str(), &s.expr))
            .collect(),
        setters: BTreeMap::new(),
        list_press: None,
    };
    bindings.nodes(&mut c.view)?;
    c.actions.extend(bindings.setters.into_values());
    if !bindings.dialogs.is_empty() {
        for action in &mut c.actions {
            bind_writes(&mut action.body, &bindings.dialogs);
        }
    }
    c.actions.extend(bindings.generated);
    c.actions
        .extend(bindings.list_press.map(|span| crate::Action {
            name: LIST_PRESS.into(),
            params: vec![],
            requires: vec![],
            body: vec![],
            span,
        }));
    c.states.extend(bindings.generated_states);
    Ok(())
}

struct Bindings<'a> {
    pairs: &'a ComponentPairs,
    shapes: &'a [crate::ast::ShapeDecl],
    repeated: bool,
    dialogs: BTreeMap<String, String>,
    generated: Vec<crate::Action>,
    /// Dialog choices and decimal drafts.
    generated_states: Vec<crate::Binding>,
    actions: ActionParams,
    persist: &'a [crate::Persist],
    states: BTreeMap<&'a str, &'a Expr>,
    setters: BTreeMap<(String, String), crate::Action>,
    list_press: Option<crate::Span>,
}

// A write evaluates its argument once. The generated setter compares it with the
// opening item. The close action clears the slot itself, without another close command.
fn bind_writes(body: &mut [Stmt], dialogs: &BTreeMap<String, String>) {
    for stmt in body {
        match stmt {
            Stmt::Assign { target, expr, span } => {
                if let Some(name) = dialogs.get(target) {
                    *stmt = Stmt::Command {
                        name: name.clone(),
                        args: vec![expr.clone()],
                        span: *span,
                    };
                }
            }
            Stmt::If {
                then, otherwise, ..
            } => {
                bind_writes(then, dialogs);
                bind_writes(otherwise, dialogs);
            }
            Stmt::Match { some, none, .. } => {
                bind_writes(&mut some.1, dialogs);
                bind_writes(none, dialogs);
            }
            Stmt::MatchArms { arms, .. } => {
                for arm in arms {
                    bind_writes(&mut arm.body, dialogs);
                }
            }
            _ => {}
        }
    }
}

fn target_parts(value: &Expr) -> (&Expr, Option<&String>) {
    match value {
        Expr::Member(base, field, _) => (base.as_ref(), Some(field)),
        value => (value, None),
    }
}

fn updated_value(base: &Expr, field: Option<&String>, value: Expr, span: crate::Span) -> Expr {
    match field {
        None => value,
        Some(name) => Expr::RecordUpdate {
            base: Box::new(base.clone()),
            fields: vec![Expr::NamedArg(name.clone(), Box::new(value), span)].into(),
            span,
        },
    }
}

impl Bindings<'_> {
    fn dialog(
        &mut self,
        attrs: &mut Vec<Attr>,
        pos: usize,
        children: &mut [Node],
    ) -> Result<(), SyntaxError> {
        let span = attrs[pos].span;
        let invalid = || {
            bind_error(span, "For dialog `bind`, declare an optional state in this component, such as `state pending: string? = none`.")
        };
        let Expr::Ident(slot, _) = &attrs[pos].value else {
            return Err(invalid());
        };
        let Some(Expr::Typed(value, ty @ TypeExpr::Option(..), _)) = self.states.get(slot.as_str())
        else {
            return Err(invalid());
        };
        if !matches!(**value, Expr::None(_)) {
            return Err(invalid());
        }
        // A restored item would sit behind a closed dialog.
        if let Some(p) = self.persist.iter().find(|p| p.name == *slot) {
            let modifier = if p.restore { "restore" } else { "persist" };
            return Err(bind_error(
                span,
                format!(
                    "A dialog `bind` lasts for one opening. Remove `{modifier}` from `{slot}`."
                ),
            ));
        }
        let Some(target @ Expr::Str(id, _)) =
            attrs.iter().find(|a| a.name == "id").map(|a| &a.value)
        else {
            return Err(bind_error(
                span,
                "Give the dialog with `bind` a literal `id`.",
            ));
        };
        if id.is_empty() || attrs.iter().any(|a| a.name == "popover") {
            return Err(bind_error(
                span,
                "Use dialog `bind` on a modal with a nonempty `id` and remove `popover`.",
            ));
        }
        let setter = format!("{}{slot}", super::BOUND_DIALOG_SET);
        if self.dialogs.insert(slot.clone(), setter.clone()).is_some() {
            return Err(bind_error(
                span,
                "Use a separate state for each dialog `bind`.",
            ));
        }
        let choice = self.dialog_choice(attrs, slot, target, children)?;
        let current = Expr::Ident(slot.clone(), span);
        let next = Expr::Ident(Expr::BIND_PARAM.into(), span);
        let different =
            |a: Expr, b: Expr| Expr::Binary(crate::BinOp::Ne, Box::new(a), Box::new(b), span);
        let when = |cond, then| Stmt::If {
            cond,
            then,
            otherwise: vec![],
            span,
        };
        let present = |item, name: &str| {
            when(
                different(item, Expr::None(span)),
                vec![Stmt::Command {
                    name: name.into(),
                    args: vec![Expr::Str(id.clone(), span)],
                    span,
                }],
            )
        };
        let store = |expr| Stmt::Assign {
            target: slot.clone(),
            expr,
            span,
        };
        // Each opening starts without a value, also when the last `close` never arrived.
        let forget = || {
            choice.as_ref().map(|name| Stmt::Assign {
                target: name.clone(),
                expr: Expr::None(span),
                span,
            })
        };
        let mut replace = vec![
            present(current.clone(), "close"),
            present(next.clone(), "showModal"),
            store(next.clone()),
        ];
        replace.extend(forget());
        self.generated.push(crate::Action {
            name: setter,
            params: vec![crate::Param {
                name: Expr::BIND_PARAM.into(),
                ty: Some(ty.clone()),
                span,
            }],
            requires: vec![],
            body: vec![when(different(current.clone(), next), replace)],
            span,
        });

        let name = format!("{}{slot}", super::BOUND_DIALOG_CLOSE);
        // Clear first, so that an item assigned by the authored close action stays.
        let mut finish = vec![store(Expr::None(span))];
        finish.extend(forget());
        if let Some(close) = attrs.iter_mut().find(|a| a.name == "close") {
            let Expr::Ident(action, _) = &close.value else {
                return Err(bind_error(
                    close.span,
                    "For dialog `bind`, use a named close action such as `close=finish`.",
                ));
            };
            finish.push(Stmt::Command {
                name: action.clone(),
                args: choice
                    .map(|name| Expr::Ident(name, span))
                    .into_iter()
                    .collect(),
                span: close.span,
            });
            close.value = Expr::Ident(name.clone(), span);
        } else {
            attrs.push(Attr {
                name: "close".into(),
                value: Expr::Ident(name.clone(), span),
                span,
                written: false,
            });
        }
        self.generated.push(crate::Action {
            name,
            params: vec![],
            requires: vec![],
            body: vec![when(different(current, Expr::None(span)), finish)],
            span,
        });
        Ok(())
    }

    fn invoker_choice(
        &mut self,
        attrs: &mut [Attr],
        children: &mut [Node],
    ) -> Result<(), SyntaxError> {
        let Some(close) = attrs.iter().position(|a| a.name == "close") else {
            return Ok(());
        };
        let Expr::Ident(action, span) = &attrs[close].value else {
            return Ok(());
        };
        let Some([(ty, param)]) = self.actions.get(action).map(Vec::as_slice) else {
            return Ok(());
        };
        if attrs.iter().any(|a| a.name == "popover") {
            return Ok(());
        }
        if ty
            .as_ref()
            .is_some_and(|ty| !matches!(ty, TypeExpr::Named(name, _) if name == "string"))
        {
            return Err(bind_error(*param,
                "Without `bind`, declare `action finish(choice: string)` or remove the parameter. For an optional choice such as `choice: Choice?`, use dialog `bind`."));
        }
        let span = *span;
        let mut buttons = Vec::new();
        if let Some(id) = attrs.iter().find(|a| a.name == "id") {
            closing_values(children, &id.value, &mut buttons)?;
        }
        let empty = Expr::Str(String::new(), span);
        if buttons.is_empty() {
            attrs[close].value = Expr::Call(action.clone(), vec![empty].into(), span);
            return Ok(());
        }
        let state = format!(
            "{}@{}",
            super::BOUND_DIALOG_VALUE,
            self.generated_states.len()
        );
        self.choice_buttons(
            buttons,
            &state,
            TypeExpr::Named("string".into(), span),
            empty.clone(),
        );
        let body = vec![
            Stmt::Command {
                name: action.clone(),
                args: vec![Expr::Ident(state.clone(), span)],
                span,
            },
            Stmt::Assign {
                target: state,
                expr: empty,
                span,
            },
        ];
        let name = format!("@__invoker_close_{}", self.generated.len());
        self.generated.push(crate::Action {
            name: name.clone(),
            params: vec![],
            requires: vec![],
            body,
            span,
        });
        attrs[close].value = Expr::Ident(name, span);
        Ok(())
    }

    /// The state that carries the `value` of the button that closes the dialog to its `close`
    /// action. `None` when no button has one.
    fn dialog_choice(
        &mut self,
        attrs: &[Attr],
        slot: &str,
        id: &Expr,
        children: &mut [Node],
    ) -> Result<Option<String>, SyntaxError> {
        let close = attrs.iter().find(|a| a.name == "close");
        let params = close.and_then(|a| match &a.value {
            Expr::Ident(name, _) => self.actions.get(name),
            _ => None,
        });
        if let Some([_, (_, span), ..]) = params.map(Vec::as_slice) {
            return Err(bind_error(
                *span,
                "The close action of a dialog with `bind` takes one parameter at most, the \
                 `value` of the button that closed it. Remove this one.",
            ));
        }
        let ty = params.and_then(|p| p.first()).cloned();
        let takes_none = close.is_none() || params.is_some_and(Vec::is_empty);
        let mut buttons = Vec::new();
        closing_values(children, id, &mut buttons)?;
        let Some(first) = buttons.first().map(|value| value.span) else {
            return match ty {
                Some((_, span)) => Err(bind_error(
                    span,
                    "The close action of a dialog with `bind` takes the `value` of the button that closed it. \
                     Remove the parameter, or give a button in this dialog a `value` beside \
                     `commandfor` and `command=\"close\"`.",
                )),
                None => Ok(None),
            };
        };
        if takes_none {
            return Err(bind_error(
                first,
                "The `value` of this button goes to the close action of its dialog. Remove it, or \
                 give the dialog a close action that takes it, such as \
                 `action finish(choice: string?)` or a prop `onClose: action(string?)`.",
            ));
        }
        let ty = match ty {
            Some((Some(ty @ TypeExpr::Option(..)), _)) => ty,
            Some((Some(_), span)) => {
                return Err(bind_error(
                    span,
                    "With dialog `bind`, declare this parameter as optional, such as `choice: string?`, or \
                     `action(string?)` in a prop. It is `none` when Cancel, Escape or an action \
                     closes the dialog.",
                ))
            }
            _ => TypeExpr::Option(Box::new(TypeExpr::Named("string".into(), first)), first),
        };
        let state = format!("{}{slot}", super::BOUND_DIALOG_VALUE);
        self.choice_buttons(buttons, &state, ty, Expr::None(first));
        Ok(Some(state))
    }

    fn choice_buttons(
        &mut self,
        buttons: Vec<&mut Attr>,
        state: &str,
        ty: TypeExpr,
        initial: Expr,
    ) {
        let first = buttons[0].span;
        let item = match &ty {
            TypeExpr::Option(item, _) => item.as_ref(),
            _ => &ty,
        };
        let param = crate::Param {
            name: Expr::BIND_PARAM.into(),
            ty: Some(item.clone()),
            span: first,
        };
        let chosen = Expr::Ident(param.name.clone(), first);
        let chosen = if matches!(ty, TypeExpr::Option(..)) {
            Expr::Some(Box::new(chosen), first)
        } else {
            chosen
        };
        let choose = format!("{state}@set");
        self.generated.push(crate::Action {
            name: choose.clone(),
            params: vec![param],
            requires: vec![],
            body: vec![Stmt::Assign {
                target: state.into(),
                expr: chosen,
                span: first,
            }],
            span: first,
        });
        for value in buttons {
            value.name = "press".into();
            let given = std::mem::replace(&mut value.value, Expr::None(value.span));
            value.value = Expr::Call(choose.clone(), vec![given].into(), value.span);
        }
        self.generated_states.push(crate::Binding {
            name: state.into(),
            expr: Expr::Typed(Box::new(initial), ty, first),
            span: first,
        });
    }

    fn decimal_target(&self, tag: &str, attrs: &[Attr], pos: usize) -> bool {
        if tag != "input"
            || !attrs.iter().any(|a| {
                a.name == "inputmode"
                    && matches!(&a.value, Expr::Str(s, _) if s.eq_ignore_ascii_case("decimal"))
            })
            || attrs.iter().any(|a| {
                a.name == "type"
                    && !matches!(&a.value, Expr::Str(s, _) if s.eq_ignore_ascii_case("text"))
            })
        {
            return false;
        }
        let (base, field) = target_parts(&attrs[pos].value);
        let Expr::Ident(slot, _) = base else {
            return false;
        };
        let Some(&state) = self.states.get(slot.as_str()) else {
            return false;
        };
        if let Some(field) = field {
            let record = match state {
                Expr::Typed(_, TypeExpr::Named(name, _), _) | Expr::Call(name, ..) => name,
                _ => return false,
            };
            return self
                .shapes
                .iter()
                .find(|s| s.name == *record)
                .is_some_and(|s| {
                    s.fields.iter().any(|f| {
                        f.name == *field && matches!(&f.ty, TypeExpr::Named(n, _) if n == "number")
                    })
                });
        }
        match state {
            Expr::Typed(_, TypeExpr::Named(name, _), _) => name == "number",
            Expr::Unary(crate::UnOp::Neg, value, _) => matches!(**value, Expr::Number(..)),
            Expr::Number(..) => true,
            _ => false,
        }
    }

    fn decimal(&mut self, attrs: &mut Vec<Attr>, pos: usize) -> Result<(), SyntaxError> {
        if self.repeated {
            return Err(bind_error(
                attrs[pos].span,
                "Inside a `for` loop, keep a separate string draft for each row and use \
                 `value` and `input` instead of decimal `bind`.",
            ));
        }
        if let Some(attr) = attrs
            .iter()
            .find(|a| matches!(a.name.as_str(), "blur" | "submit"))
        {
            return Err(bind_error(attr.span, format!("Decimal `bind` commits on blur and submit. Remove `{}` or use an explicit value and input handler.", attr.name)));
        }
        let bind = &mut attrs[pos];
        let span = bind.span;
        let (base, field) = target_parts(&bind.value);
        let Expr::Ident(slot, _) = base else {
            unreachable!()
        };
        let draft = format!("@__decimal_{}", self.generated_states.len());
        let number = format!("{draft}@number");
        let plain = format!("{draft}@plain");
        let edit = format!("{draft}@edit");
        let commit = format!("{draft}@commit");
        let ident = |name: &str| Expr::Ident(name.into(), span);
        let string = |s: &str| Expr::Str(s.into(), span);
        let call = |name: &str, args: Vec<Expr>| Expr::Call(name.into(), args.into(), span);
        let store = |target: &str, expr| Stmt::Assign {
            target: target.into(),
            expr,
            span,
        };
        let ty = TypeExpr::Named("string".into(), span);
        for name in [&draft, &plain] {
            self.generated_states.push(crate::Binding {
                name: name.clone(),
                expr: Expr::Typed(
                    Box::new(Expr::None(span)),
                    TypeExpr::Option(Box::new(ty.clone()), span),
                    span,
                ),
                span,
            });
        }
        // Compare in the view so ordinary assignments keep their snapshot and record update rules.
        self.generated_states.push(crate::Binding {
            name: number.clone(),
            expr: Expr::Number(0., span),
            span,
        });
        let input = ident(Expr::BIND_PARAM);
        let parsed = ident("@number");
        let update = updated_value(base, field, parsed.clone(), span);

        // Removing whole formatted digits also works for surrogate pairs.
        let format = |n, d| {
            call(
                "formatNumber",
                vec![
                    Expr::Number(n, span),
                    string("decimal"),
                    Expr::Number(d, span),
                ],
            )
        };
        let replace = |value, from, to| call("replaceAll", vec![value, from, to]);
        let point = replace(format(1.1, 1.), format(1., 0.), string(""));
        let choose = |a, b, yes, no| {
            Expr::choice(
                Expr::Binary(crate::BinOp::Eq, Box::new(a), Box::new(b), span),
                yes,
                no,
                span,
            )
        };
        let point = choose(point.clone(), string(""), string("."), point);
        let mut digits = input.clone();
        for digit in 0..10 {
            digits = replace(digits, format(digit as f64, 0.), string(&digit.to_string()));
        }
        let ascii = choose(format(0., 0.), string("0"), input.clone(), digits);
        let localized = replace(ascii, point.clone(), string("."));
        let normalized = replace(localized, string(","), string("."));
        let current = |name| {
            choose(
                ident(&number),
                bind.value.clone(),
                ident(name),
                Expr::None(span),
            )
        };
        let localize = |value| replace(value, string("."), point.clone());
        let some = |value| Expr::Some(Box::new(value), span);
        // Do not turn a typed decimal into scientific notation, even after an invalid edit.
        let exponential = call(
            "includes",
            vec![call("toString", vec![parsed.clone()]), string("e")],
        );
        let keep = Expr::choice(
            exponential,
            some(localize(ident("@decimal"))),
            Expr::None(span),
            span,
        );
        self.generated.push(crate::Action {
            name: edit.clone(),
            params: vec![crate::Param {
                name: Expr::BIND_PARAM.into(),
                ty: Some(ty),
                span,
            }],
            requires: vec![],
            body: vec![
                Stmt::Let {
                    name: "@decimal".into(),
                    expr: normalized,
                    span,
                },
                Stmt::Match {
                    subject: call("parseNumber", vec![ident("@decimal")]),
                    some: (
                        "@number".into(),
                        vec![
                            store(slot, update),
                            store(&number, parsed),
                            store(&plain, keep),
                        ],
                    ),
                    none: vec![
                        store(&plain, current(&plain)),
                        store(&number, bind.value.clone()),
                    ],
                    span,
                },
                store(&draft, some(input)),
            ],
            span,
        });
        self.generated.push(crate::Action {
            name: commit.clone(),
            params: vec![],
            requires: vec![],
            body: vec![store(&draft, current(&plain))],
            span,
        });

        let text = call("toString", vec![bind.value.clone()]);
        bind.name = "value".into();
        bind.value = Expr::Match {
            subject: crate::Part::new(current(&draft)),
            var: "@text".into(),
            some: crate::Part::new(ident("@text")),
            none: crate::Part::new(localize(text)),
            span,
        };
        for (event, handler) in [("input", &edit), ("blur", &commit), ("submit", &commit)] {
            attrs.push(Attr {
                name: event.into(),
                value: ident(handler),
                span,
                written: true,
            });
        }
        Ok(())
    }

    fn expand(
        &mut self,
        attrs: &mut Vec<Attr>,
        pos: usize,
        prop: &str,
        event: &str,
        ty: Option<&TypeExpr>,
    ) -> Result<(), SyntaxError> {
        let bind = &mut attrs[pos];
        let span = bind.span;
        let (base, field) = target_parts(&bind.value);
        let invalid = || {
            bind_error(
                span,
                "`bind=` needs a state of this component or a field of that state. \
                For other values, pass the value and an explicit setter",
            )
        };
        let Expr::Ident(slot, _) = base else {
            return Err(invalid());
        };
        if !self.states.contains_key(slot.as_str()) {
            return Err(invalid());
        }
        let path = field.map_or_else(|| slot.clone(), |name| format!("{slot}.{name}"));
        let next = self.setters.len();
        let setter = self
            .setters
            .entry((
                path.clone(),
                ty.map_or("string".into(), ToString::to_string),
            ))
            .or_insert_with(|| {
                // The update reads its base on dispatch. Its parameter must never hide that base.
                let param = if field.is_some() {
                    Expr::BIND_PARAM
                } else {
                    "v"
                };
                let value = Expr::Ident(param.into(), span);
                let expr = updated_value(base, field, value, span);
                let name = match ty {
                    None => format!("@__bind_{path}_string"),
                    Some(TypeExpr::Named(n, _))
                        if matches!(n.as_str(), "string" | "number" | "bool") =>
                    {
                        format!("@__bind_{path}_{n}")
                    }
                    _ => format!("@__bind_{path}@{next}"),
                };
                crate::Action {
                    name,
                    params: vec![crate::Param {
                        name: param.into(),
                        ty: ty.cloned(),
                        span,
                    }],
                    requires: Vec::new(),
                    body: vec![Stmt::Assign {
                        target: slot.clone(),
                        expr,
                        span,
                    }],
                    span,
                }
            });
        // A text control and a `select` on one state share its setter, which then takes a string.
        if let (Some(ty), [param]) = (ty, setter.params.as_mut_slice()) {
            param.ty.get_or_insert_with(|| ty.clone());
        }
        bind.name = prop.into();
        attrs.insert(
            pos + 1,
            Attr {
                name: event.into(),
                value: Expr::Ident(setter.name.clone(), span),
                span,
                written: true,
            },
        );
        Ok(())
    }

    /// The lowering turns the list's `bind` into its `change` action. Here each row gets
    /// the attributes that expose its selection.
    fn list_row(&mut self, bind: &Attr, children: &mut [Node]) -> Result<(), SyntaxError> {
        let span = bind.span;
        if !matches!(&bind.value, Expr::Ident(name, _) if self.states.contains_key(name.as_str())) {
            return Err(bind_error(
                span,
                "List `bind` needs a state of this component. A field of that state cannot hold the selection",
            ));
        }
        let invalid = || {
            bind_error(
                span,
                "List `bind` needs one keyed loop with one row element.",
            )
        };
        let [Node::Each { body, .. }] = children else {
            return Err(invalid());
        };
        let [Node::Element { attrs: row, .. }] = body.as_mut_slice() else {
            return Err(invalid());
        };
        if let Some(attr) = row.iter().find(|a| a.name == "aria-selected") {
            return Err(bind_error(
                attr.span,
                "List `bind` supplies the row's `aria-selected`. Remove the explicit attribute.",
            ));
        }
        let attr = |name: &str, value| Attr {
            name: name.into(),
            value,
            span,
            written: true,
        };
        // Reserve the accessibility column. Core fills it from the ordered key index.
        row.push(attr("aria-selected", Expr::Bool(false, span)));
        if !row.iter().any(|a| a.name == "role") {
            row.push(attr("role", Expr::Str("option".into(), span)));
        }
        // A row without a navigation handler still needs a press target. Its empty
        // action is shared. The list intercepts the press while selection is active.
        if !row.iter().any(|a| a.name == "press") {
            self.list_press.get_or_insert(span);
            row.push(attr("press", Expr::Ident(LIST_PRESS.into(), span)));
        }
        Ok(())
    }

    fn scoped<'n>(
        &mut self,
        names: impl IntoIterator<Item = &'n String>,
        body: &mut [Node],
    ) -> Result<(), SyntaxError> {
        let hidden: Vec<_> = names
            .into_iter()
            .filter_map(|n| self.states.remove_entry(n.as_str()))
            .collect();
        self.nodes(body)?;
        self.states.extend(hidden);
        Ok(())
    }

    fn nodes(&mut self, nodes: &mut [Node]) -> Result<(), SyntaxError> {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    positional,
                    attrs,
                    children,
                    ..
                } => {
                    if crate::ast::input_control(tag, attrs) == Some("date") {
                        // The attribute decides the type of the value and of the event.
                        if let Some(at) =
                            (positional.iter()).position(|w| crate::ast::is_input_multiple(tag, w))
                        {
                            let span = positional.remove(at).span();
                            if !attrs.iter().any(|a| a.name == "multiple") {
                                attrs.push(Attr {
                                    name: "multiple".into(),
                                    value: Expr::Bool(true, span),
                                    span,
                                    written: true,
                                });
                            }
                        }
                    }
                    let dates = crate::ast::payload_control(tag, attrs) == Some("date multiple");
                    if let Some(pos) = attrs.iter().position(|a| a.name == "bind") {
                        let span = attrs[pos].span;
                        refuse_explicit_pair(tag, attrs, span)?;
                        if tag == "dialog" {
                            self.dialog(attrs, pos, children)?;
                        } else if tag == "list" {
                            self.list_row(&attrs[pos], children)?;
                        } else if attrs.iter().any(|a| {
                            a.name == "role"
                                && matches!(&a.value, Expr::Str(role, _) if role == "menu")
                        }) {
                            // Lowering resolves the list and its menu after component expansion.
                            if !matches!(&attrs[pos].value, Expr::Ident(name, _) if self.states.contains_key(name.as_str()) && !self.persist.iter().any(|p| p.name == *name))
                            {
                                return Err(bind_error(span, "For menu `bind`, declare a separate state such as `state targets: string[] = []` without `restore` or `persist`."));
                            }
                        } else if self.decimal_target(tag, attrs, pos) {
                            self.decimal(attrs, pos)?;
                        } else {
                            let (prop, event, ty) = control_pair(tag, attrs, span)?;
                            let ty = ty.map(|name| {
                                let t = TypeExpr::Named(name.into(), span);
                                if dates {
                                    TypeExpr::List(Box::new(t), span)
                                } else {
                                    t
                                }
                            });
                            self.expand(attrs, pos, prop, event, ty.as_ref())?;
                        }
                    } else if tag == "dialog" {
                        self.invoker_choice(attrs, children)?;
                    }
                    if dates {
                        // ISO day keys contain no commas. Keep the existing scene text column.
                        if let Some(value) = attrs.iter_mut().find(|a| a.name == "value") {
                            let span = value.span;
                            let days = std::mem::replace(&mut value.value, Expr::None(span));
                            value.value = Expr::Call(
                                "join".into(),
                                vec![days, Expr::Str(",".into(), span)].into(),
                                span,
                            );
                        }
                    }
                    self.nodes(children)?;
                }
                Node::Use {
                    name,
                    args,
                    children,
                    ..
                } => {
                    if let Some((prop, event, ty)) = self.pairs.get(name) {
                        if let Some(pos) = args.iter().position(|a| a.name == "bind") {
                            if let Some(second) = args[pos + 1..].iter().find(|a| a.name == "bind")
                            {
                                return Err(SyntaxError {
                                    id: "syntax-duplicate-attr",
                                    message: format!(
                                        "Remove the second `bind` argument to `{name}`"
                                    ),
                                    span: second.span,
                                });
                            }
                            if let Some(arg) =
                                args.iter().find(|a| a.name == *prop || a.name == *event)
                            {
                                return Err(bind_error(arg.span, format!(
                                    "`bind=` supplies both `{prop}` and `{event}`. Remove `{}` or pass both props explicitly", arg.name
                                )));
                            }
                            self.expand(args, pos, prop, event, Some(ty))?;
                            args[pos].written = false;
                            args[pos + 1].written = false;
                        }
                    }
                    self.nodes(children)?;
                }
                Node::When {
                    then, otherwise, ..
                } => {
                    self.nodes(then)?;
                    self.nodes(otherwise)?;
                }
                Node::Each {
                    var, index, body, ..
                } => {
                    let outer = std::mem::replace(&mut self.repeated, true);
                    self.scoped(std::iter::once(&*var).chain(index.iter()), body)?;
                    self.repeated = outer;
                }
                Node::Let { name, body, .. } => self.scoped([&*name], body)?,
                Node::WithStyle { body, .. } | Node::Section { body, .. } => self.nodes(body)?,
                Node::Match { some, none, .. } => {
                    self.scoped([&some.0], &mut some.1)?;
                    self.nodes(none)?;
                }
                Node::MatchArms { arms, .. } => {
                    for arm in arms {
                        self.scoped(arm.pattern.bindings(), &mut arm.body)?;
                    }
                }
                Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
            }
        }
        Ok(())
    }
}

fn same_target(a: &Expr, b: &Expr) -> bool {
    use crate::TemplatePart;
    match (a, b) {
        (Expr::Template(a, _), Expr::Template(b, _)) => {
            a.len() == b.len()
                && a.iter().zip(b).all(|pair| match pair {
                    (TemplatePart::Text(a), TemplatePart::Text(b)) => a == b,
                    (TemplatePart::Expr(a), TemplatePart::Expr(b)) => crate::same::same(a, b),
                    _ => false,
                })
        }
        _ => crate::same::same(a, b),
    }
}

/// The `value` of each button under `nodes` that closes the dialog `id`.
fn closing_values<'n>(
    nodes: &'n mut [Node],
    id: &Expr,
    found: &mut Vec<&'n mut Attr>,
) -> Result<(), SyntaxError> {
    let is = |attrs: &[Attr], name: &str, word: &str| {
        let mut named = attrs.iter().filter(|a| a.name == name);
        named.any(|a| matches!(&a.value, Expr::Str(s, _) if s == word))
    };
    for node in nodes {
        if !matches!(node, Node::Element { tag, attrs, .. }
            if tag == "button" && attrs.iter().any(|a| a.name == "commandfor" && same_target(&a.value, id)))
        {
            for (list, _) in node.scoped_child_lists_mut() {
                closing_values(list, id, found)?;
            }
            continue;
        }
        let Node::Element { attrs, .. } = node else {
            continue;
        };
        let Some(at) = attrs.iter().position(|a| a.name == "value") else {
            continue;
        };
        // A `cancel` action could refuse the request after the button gave its value.
        if !is(attrs, "command", "close") {
            return Err(bind_error(
                attrs[at].span,
                "Only `command=\"close\"` gives a `value` to the close action of a dialog.",
            ));
        }
        if let Some(press) = attrs.iter().find(|a| a.name == "press") {
            return Err(bind_error(
                press.span,
                "Remove `press` from this button. The close action of the dialog takes its `value` and can do the work.",
            ));
        }
        found.push(&mut attrs[at]);
    }
    Ok(())
}

fn bind_error(span: crate::Span, message: impl Into<String>) -> SyntaxError {
    SyntaxError {
        id: "syntax-expected",
        message: message.into(),
        span,
    }
}

/// `bind=` supplies the value and its event, so neither may also be written.
fn refuse_explicit_pair(tag: &str, attrs: &[Attr], span: crate::Span) -> Result<(), SyntaxError> {
    if let Some(conflict) = attrs
        .iter()
        .find(|a| matches!(a.name.as_str(), "value" | "checked" | "input" | "change"))
    {
        return Err(bind_error(
            span,
            format!(
                "Remove `{}` from `{tag}` or replace `bind=` with the value and an explicit setter",
                conflict.name
            ),
        ));
    }
    Ok(())
}

/// The value attribute, its event and the setter's parameter type. A `select` leaves the type
/// to inference: its options carry a string or the state's `Id<T>` (LLP 1196 D2a).
fn control_pair(
    tag: &str,
    attrs: &[Attr],
    span: crate::Span,
) -> Result<(&'static str, &'static str, Option<&'static str>), SyntaxError> {
    Ok(match tag {
        "textarea" => ("value", "input", Some("string")),
        "select" if crate::ast::select_multiple(tag, attrs) => {
            return Err(bind_error(
                span,
                "`bind=` holds one value. On `select multiple`, write `change=` with an action that takes a `string[]`, and `selected=` on each `option`",
            ))
        }
        "select" => ("value", "change", None),
        "input" => {
            let kind = match attrs.iter().find(|a| a.name == "type").map(|a| &a.value) {
                None => "text",
                Some(Expr::Str(s, _)) => s,
                _ => {
                    return Err(bind_error(
                        span,
                        "`bind=` on `input` requires a literal `type` attribute",
                    ))
                }
            };
            match kind.to_ascii_lowercase().as_str() {
                "checkbox" => ("checked", "change", Some("bool")),
                "range" => ("value", "input", Some("number")),
                "date" | "time" | "datetime-local" => ("value", "change", Some("string")),
                "text" | "search" | "email" | "url" | "tel" | "password" => ("value", "input", Some("string")),
                _ => return Err(bind_error(span, format!("`bind=` does not support `input type=\"{kind}\"`. Use `value` or `checked` and an explicit setter"))),
            }
        }
        _ => {
            return Err(bind_error(
                span,
                format!("`bind=` on `{tag}` requires an `input`, `textarea`, `select`, virtualized `list` or `dialog`"),
            ))
        }
    })
}
