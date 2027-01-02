//! Expression codegen: one assembler, every construct. Each construct
//! returns the type of the value it leaves, built from the checked types of
//! the names it reads, so no expression is inferred again while lowering
//! (a re-inference at every node made deep expressions quadratic).

use crate::{err, LowerError, Lowerer};
use contract_syntax::{BinOp, Expr, Span, TemplatePart, UnOp};
use contract_types::{Ref, Scope, Ty};
use exact_plan::asm::Asm;
use exact_plan::{Opcode, Stdlib};

mod records;
pub(crate) use records::field_operand;
use records::{compile_record_update, record};

pub(crate) struct LocalScope<'a> {
    pub(crate) scope: &'a Scope,
    pub(crate) locals: &'a mut u16,
}

#[derive(Clone, Copy)]
pub(super) enum ResultMode {
    Plain,
    Motion,
    Family,
}

struct ValueScope<'a>(&'a Scope, &'a mut u16, ResultMode);

/// The action that a command names with `then=`, and the values to pass it before the result.
pub fn command_then(args: &[Expr]) -> Option<(&str, &[Expr], Span)> {
    args.iter().find_map(|a| match a {
        Expr::NamedArg(n, callee, at) if n == "then" => {
            let (action, held) = crate::components_frames::split_action_arg(callee)?;
            Some((action, held, *at))
        }
        _ => None,
    })
}

/// A host command's arguments in the order its hosts read them. `share`'s
/// are named (LLP 1069.003 D1) and lower as `(title, text, url, files)`,
/// `None` for an absent one, so the plan's `Command` op stays positional.
pub fn command_args<'e>(name: &str, args: &'e [Expr]) -> Vec<Option<&'e Expr>> {
    let named = |want: &str| {
        args.iter().find_map(|a| match a {
            Expr::NamedArg(n, value, _) if n == want => Some(value.as_ref()),
            _ => None,
        })
    };
    if name == "setSelectionRange" {
        let positional = |a: &&Expr| !matches!(a, Expr::NamedArg(..));
        let mut values: Vec<_> = args.iter().filter(positional).map(Some).collect();
        if let Some(side) = named("affinity") {
            values.extend([None, Some(side)]);
        }
        return values;
    }
    if name == "openURL" {
        let positional = args.iter().filter(|a| !matches!(a, Expr::NamedArg(..)));
        return positional.map(Some).collect();
    }
    if let ("motion", [id, Expr::NamedArg(then, ..)]) = (name, args) {
        if then == "then" {
            return vec![Some(id)];
        }
    }
    // @ref LLP 1070.000 §1: the list, the key, then the options in a fixed
    // order, `none` where the author left the web's default: six, the
    // runner's own. An element's  is four, the id and the
    // options, which the runner leaves to its host.
    if name == "scrollIntoView" {
        let mut out: Vec<_> = args
            .iter()
            .filter(|a| !matches!(a, Expr::NamedArg(..)))
            .map(Some)
            .collect();
        let element = out.len() == 1;
        out.extend(["block", "inline", "behavior"].map(named));
        if !element {
            out.push(named("row"));
            out.push(named("offset"));
        }
        return out;
    }
    // @ref LLP 1212.000 D3 — `openWindow(location[, reuse=bool])` lowers as `(url, reuse_or_none)`.
    if name == "openWindow" {
        let url = args.iter().find(|a| !matches!(a, Expr::NamedArg(..)));
        return vec![url, named("reuse")];
    }
    // @ref LLP 1020.002 D3 — a frame's `reload(id, ignoreCache=)`: the id,
    // then the flag (`none` for a plain reload). Bare `reload()` stays empty.
    if name == "reload" && !args.is_empty() {
        return vec![args.first(), named("ignoreCache")];
    }
    // @ref LLP 1020.002 D7 — the id, the `app:/` path, then the clip (`none`
    // for the whole viewport).
    if name == "captureScreenshot" {
        let mut positional = args.iter().filter(|a| !matches!(a, Expr::NamedArg(..)));
        return vec![positional.next(), positional.next(), named("clip")];
    }
    // @ref LLP 1042 §9.1 — the image, then Exact's window and how it opens:
    // `(id, presentation, title, width, height)`, `none` for an absent one.
    // A plain request stays `(id)`.
    if name == "requestPictureInPicture" && args.iter().any(|a| matches!(a, Expr::NamedArg(..))) {
        let id = args.iter().find(|a| !matches!(a, Expr::NamedArg(..)));
        return std::iter::once(id)
            .chain(["presentation", "title", "width", "height"].map(named))
            .collect();
    }
    if matches!(name, "showPopover" | "togglePopover") {
        // Keep the two ids next to the command so UIKit can prove both are
        // literal even when the rectangle depends on an action argument.
        let mut out = vec![args.first(), named("source")];
        if let Some(rect) = named("sourceRect") {
            out.insert(0, Some(rect));
        }
        if let Some(start) = named("selectionStart") {
            out.splice(..0, [Some(start), named("selectionEnd")]);
        }
        return out;
    }
    // `saveFile(id, text=, suggestedName=)` lowers as `(id, none,
    // suggestedName, text)`: four, where the copy of a file is three.
    if name == "saveFile" && args.iter().any(|a| matches!(a, Expr::NamedArg(..))) {
        return vec![args.first(), None, named("suggestedName"), named("text")];
    }
    if name == "showFile" {
        return vec![args.first(), named("title")];
    }
    // @ref LLP 1096 D2, LLP 1125 D10 — the sound first, then `at`, `gain`,
    // `group`, `playbackRate` and `pan`, `none` where the author left the
    // default (now, 1, no group, 1, centred), then optional `loop` and `session`.
    if name == "playSound" {
        let src = args.iter().find(|a| !matches!(a, Expr::NamedArg(..)));
        let mut values: Vec<_> = std::iter::once(src)
            .chain(["at", "gain", "group", "playbackRate", "pan"].map(named))
            .collect();
        let session = named("session");
        let repeat = named("loop");
        if repeat.is_some() || session.is_some() {
            values.push(repeat);
        }
        values.extend(session.map(Some));
        return values;
    }
    // @ref LLP 1125 D7 — the output and the data, then `at` (`none` for now).
    if name == "sendMIDI" {
        let mut positional = args.iter().filter(|a| !matches!(a, Expr::NamedArg(..)));
        return vec![positional.next(), positional.next(), named("at")];
    }
    // The Web Share API's members, `stopSounds`' group and `setSounds`'
    // options, in a fixed order, `none` where the author gave none.
    let order: &[&str] = match name {
        "share" if named("preview").is_some() => {
            &["title", "text", "url", "files", "html", "preview"]
        }
        "share" if named("html").is_some() => &["title", "text", "url", "files", "html"],
        "share" => &["title", "text", "url", "files"],
        "motion" => &["transition"],
        // One source has one signature, so a send always has the place of `html`.
        exact_plan::SHARE_SEND => &["title", "text", "url", "files", "html"],
        "stopSounds" => &["group"],
        "setSounds" => &["group", "gain", "playbackRate", "pan", "ramp"],
        _ => return args.iter().map(Some).collect(),
    };
    order
        .iter()
        .map(|want| {
            args.iter().find_map(|a| match a {
                Expr::NamedArg(n, value, _) if n == want => Some(value.as_ref()),
                _ => None,
            })
        })
        .collect()
}

/// [`compile`] an argument, or push `none` for an absent one.
pub(crate) fn compile_or_none(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: Option<&Expr>,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    match e {
        Some(e) => compile(l, asm, e, scope, locals),
        None => {
            asm.simple(Opcode::None);
            Ok(Ty::Option(Box::new(Ty::String)))
        }
    }
}

/// Emit `e` onto `asm` in `scope` and return its type. `locals` counts
/// inline-`match` bindings in force, so nested ones index the VM's locals
/// stack correctly.
pub(crate) fn compile(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    compile_result(l, asm, e, scope, locals, ResultMode::Plain)
}

pub(crate) fn compile_value(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    scope: &Scope,
    locals: &mut u16,
    motion: bool,
) -> Result<Ty, LowerError> {
    let mode = if motion {
        ResultMode::Motion
    } else {
        ResultMode::Plain
    };
    compile_result(l, asm, e, scope, locals, mode)
}

/// Only result arms inherit a style's representation. Conditions, match
/// subjects and arguments keep their ordinary values.
pub(super) fn compile_result(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    scope: &Scope,
    locals: &mut u16,
    mode: ResultMode,
) -> Result<Ty, LowerError> {
    if let Some(ty) = prepare_value(l, asm, e, scope, mode)? {
        return Ok(ty);
    }
    // A chain of derives recurses through its operators, so they do without the emitter's frame.
    if let Expr::Binary(op, a, b, _) = e {
        return compile_binary(l, asm, *op, a, b, ValueScope(scope, locals, mode));
    }
    emit(l, asm, e, scope, locals, mode)
}

// Charge every expression, including an argument that can reuse a local.
// A shared read already leaves its value on the operand stack.
fn prepare_value(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    scope: &Scope,
    mode: ResultMode,
) -> Result<Option<Ty>, LowerError> {
    if !l.fn_budget.chain.is_empty() {
        l.fn_budget.charge(1, e.span())?;
    }
    // A shared argument or derive returns the original string, not a stack id.
    if !matches!(mode, ResultMode::Family) && !scope.in_action() {
        if let Some((row, ty)) = l.shared_expression(e, scope)? {
            asm.load_derive(row);
            return Ok(Some(ty));
        }
    }
    Ok(None)
}

/// Bounds inline `fn` expansion: its depth, and the calls expanded and
/// expressions emitted for one call outside every `fn` body. A body that
/// calls another `fn` several times expands each call, so without a bound a
/// chain of such `fn`s grows exponentially in its length.
#[derive(Default)]
pub(crate) struct FnBudget {
    /// The `fn`s being expanded, from the call in the view to the innermost.
    chain: Vec<String>,
    expansions: u32,
    steps: u32,
    /// The most `fn`s inside one another since the innermost shared body began.
    deepest: usize,
    /// What each `fn` expanded for that call: its own steps, and its calls.
    spent: std::collections::BTreeMap<String, (u32, u32)>,
    shared: std::collections::HashMap<String, functions::Shared>,
    /// Whether the body being compiled can call a body on evaluator steps
    /// ([`Lowerer::sharing_general`]).
    general: bool,
    ternary_types: std::collections::HashMap<*const Expr, Option<Ty>>,
}

/// Counted from the call outside every `fn`, so one `fn` more is inside another.
const MAX_FN_DEPTH: usize = exact_plan::MAX_FUNCTION_DEPTH - 1;
const MAX_FN_EXPANSIONS: u32 = 4096;
const MAX_FN_STEPS: u32 = 32_768;

#[path = "functions.rs"]
mod functions;
pub(crate) use functions::reads_paste_html;

// A shared read can compile its own body. Reserve the emitter's frame only
// once the expression will be emitted here.
#[inline(never)]
fn emit(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    scope: &Scope,
    locals: &mut u16,
    mode: ResultMode,
) -> Result<Ty, LowerError> {
    // A shared helper may also supply plain text. Substitute at the literal
    // of this expansion only, without copying or walking the whole function.
    let timed = if matches!(mode, ResultMode::Motion) && !l.fn_budget.chain.is_empty() {
        crate::motion::helper_literal(e, crate::theme::motion_tokens(&l.cx))
    } else {
        None
    };
    let e = timed.as_ref().unwrap_or(e);
    if matches!(mode, ResultMode::Family) {
        if let Some(name) = crate::fonts::literal(e) {
            if let Some(stack) = l.family_stack(&name, e.span())? {
                // An enclosing prop still checks the authored string type.
                asm.number(stack.0 as f64);
                return Ok(Ty::String);
            }
        }
    }
    Ok(match e {
        Expr::Number(n, _) => {
            asm.number(*n);
            Ty::Number
        }
        Expr::Str(s, _) => {
            let id = l.b.str(s);
            asm.str(id);
            Ty::String
        }
        Expr::Bool(b, _) => {
            asm.bool(*b);
            Ty::Bool
        }
        Expr::NamedArg(_, _, span) => {
            return err(
                "lower-named-argument",
                "named arguments go to a component use, a shape's call (`Row(title=…)`), `empty(…)`, `t(…)`, a canvas `surface=` binding and `share`, `scrollIntoView`, `setSelectionRange`; another call's arguments are positional",
                *span,
            )
        }
        Expr::None(_) => {
            asm.simple(Opcode::None);
            Ty::Option(Box::new(Ty::Unknown))
        }
        Expr::List(items, span) => compile_list(l, asm, items, *span, scope, locals)?,
        Expr::Some(inner, _) => {
            if let Some(chain) = l.types.shapes.expand_optional_chain(inner) {
                return compile(l, asm, &chain, scope, locals);
            }
            let t = compile(l, asm, inner, scope, locals)?;
            asm.simple(Opcode::Some);
            Ty::Option(Box::new(t))
        }
        Expr::Template(parts, _) => compile_template(l, asm, parts, scope, locals)?,
        Expr::Ident(name, span) => return compile_name(l, asm, name, *span, scope),
        Expr::Member(obj, field, span) => {
            compile_member(l, asm, e, obj, field, *span, ValueScope(scope, locals, mode))?
        }
        Expr::Call(name, args, span) => return compile_call(l, asm, name, args, *span, ValueScope(scope, locals, mode)),
        Expr::RecordUpdate { base, fields, span } => {
            return compile_record_update(l, asm, base, fields, *span, scope, locals)
        }
        Expr::Unary(op, inner, _) => {
            compile(l, asm, inner, scope, locals)?;
            match op {
                UnOp::Neg => {
                    asm.simple(Opcode::Neg);
                    Ty::Number
                }
                UnOp::Not => {
                    asm.simple(Opcode::Not);
                    Ty::Bool
                }
            }
        }
        Expr::Binary(op, a, b, _) => compile_binary(l, asm, *op, a, b, ValueScope(scope, locals, mode))?,
        Expr::Ternary(_, a, _, _) => {
            let paths = (matches!(a.as_ref(), Expr::Call(name, ..) if name == "path")
                && !l.fns.contains_key("path")).then(|| l.path_choice(e, scope));
            compile_ternary(l, asm, e, paths.as_ref(), ValueScope(scope, locals, mode))?
        }
        Expr::ParseId {
            entity,
            carrier,
            expr,
            ..
        } => {
            compile(l, asm, expr, scope, locals)?;
            Ty::Id(entity.clone(), *carrier)
        }
        Expr::EnumVariant {
            enum_name,
            variant,
            args,
            span,
        } => crate::tagged_enums::compile_variant(
            l, asm, enum_name, variant, args, *span, LocalScope { scope, locals },
        )?,
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => crate::tagged_enums::compile_match(
            l,
            asm,
            e,
            subject,
            outcome.as_deref(),
            arms,
            *span,
            LocalScope { scope, locals },
            mode,
        )?,
        Expr::Hole(span) => {
            return err(
                "lower-typed-hole",
                "typed hole `?` cannot be lowered into a plan",
                *span,
            )
        }
        Expr::OutcomeIs { span, .. } => {
            return err(
                "lower-unexpanded-outcome",
                "`is` outcome test survived into lowering",
                *span,
            )
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => compile_opt_match(l, asm, subject, var, some, none, ValueScope(scope, locals, mode))?,
        Expr::Let {
            name, value, body, ..
        } => compile_let(l, asm, name, value, body, ValueScope(scope, locals, mode))?,
        Expr::Typed(value, ty, span) => {
            compile_typed(l, asm, value, ty, *span, ValueScope(scope, locals, mode))?
        }
        Expr::Arrow { span, .. } => {
            return err(
                "lower-arrow-position",
                "an arrow function is only the argument of `xs.map(…)` or `xs.filter(…)`",
                *span,
            )
        }
    })
}

/// `[a, b]` (LLP 1088 §9.1): the items, then `List n`.
#[inline(never)]
fn compile_list(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    items: &[Expr],
    span: Span,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let mut item = Ty::Unknown;
    let mut joined = false;
    for x in items {
        let t = compile(l, asm, x, scope, locals)?;
        joined |= matches!((&item, &t), (Ty::Enum(a), Ty::Enum(b)) if a != b);
        item = item.unify(&t).unwrap_or(Ty::Unknown);
    }
    // A derive declares its item type. An inline list has only the constructor in bytecode.
    if joined && matches!(item, Ty::Enum(_)) {
        l.ty_id(&item)?;
    }
    asm.list(members(items.len(), span)?);
    Ok(Ty::List(Box::new(item)))
}

#[inline(never)]
fn compile_member(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    obj: &Expr,
    field: &str,
    span: Span,
    ValueScope(scope, locals, _): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    if let Some(site) = l.types.shapes.write_id_site(e) {
        let Some(local) = scope.write_id(site) else {
            return err(
                "lower-unknown-name",
                "read a write result's `id` after a named origin `add` in the same action block",
                obj.span(),
            );
        };
        asm.load_local(local as u16);
        return Ok(Ty::String);
    }
    if field == "name" {
        if let Some(id) = l.components.tab_name_prop(obj, scope) {
            asm.load_derive(id);
            return Ok(Ty::String);
        }
    }
    let t = compile(l, asm, obj, scope, locals)?;
    if let (Ty::Record(shape), Some(sites)) = (&t, &mut l.sites) {
        sites.read_event_field(shape, field, span, Some((obj, scope)));
    }
    let Some((index, ty)) = l.types.shapes.member(&t, field) else {
        let Ty::Record(shape) = t else {
            return err("lower-not-a-record", format!("`{t}` has no fields"), span);
        };
        return err(
            "lower-unknown-field",
            format!("`{shape}` has no field `{field}`"),
            span,
        );
    };
    let ty = ty.clone();
    asm.field(field_operand(index, field, span)?);
    Ok(ty)
}

#[inline(never)]
fn compile_typed(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    value: &Expr,
    ty: &contract_syntax::TypeExpr,
    span: Span,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    let t = compile_result(l, asm, value, scope, locals, mode)?;
    contract_types::ascribe(&t, value, ty, &l.types.shapes, span, scope).map_err(|e| LowerError {
        id: e.id,
        message: e.message,
        span: e.span,
    })
}

// Keep name diagnostics off the recursive path through binary expressions and derives.
#[inline(never)]
fn compile_name(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    name: &str,
    span: Span,
    scope: &Scope,
) -> Result<Ty, LowerError> {
    let Some((reference, ty)) = scope.lookup(name) else {
        if l.types.shapes.data(name).is_some() {
            return l.emit_static_data_ref(asm, name, span);
        }
        return err("lower-unknown-name", format!("unknown name `{name}`"), span);
    };
    match reference {
        Ref::Slot(i) => asm.load_slot(l.slots[i as usize]),
        Ref::Derive(i) => asm.load_derive(l.derives[i as usize]),
        Ref::Resource(i) => asm.load_resource(l.resources[i as usize]),
        Ref::Mutation(i) => asm.load_slot(l.mutation_slots[i as usize]),
        Ref::Param(i) => asm.load_param(crate::operand(i as usize, span, |most| {
            format!("`{name}` is parameter {i}, past the {most} an instruction reads: give the action fewer parameters, or pass a record")
        })?),
        Ref::Item(d) => asm.load_item(d as u16),
        Ref::Index(d) => asm.load_index(d as u16),
        Ref::Bound(d) => asm.load_bound(d as u16),
        Ref::Local(i) => asm.load_local(i as u16),
        Ref::Prop(i) => {
            let Some(id) = l.components.active_props.get(i as usize).copied().flatten() else {
                return err("lower-prop-in-root", format!("`{name}` is a prop; props are inlined away"), span);
            };
            asm.load_derive(id)
        }
        Ref::Action(_) => return err("lower-action-as-value", format!("`{}` is an action, not a value", contract_syntax::inline::calls::shown(name)), span),
    };
    Ok(ty.clone())
}

// Keep `compile`'s stack frame small for deeply nested expression trees in debug builds.
#[inline(never)]
fn compile_template(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    parts: &[TemplatePart],
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    // Expanded component props can leave a wholly literal template. Use
    // the evaluator's number spelling so it links as the same static text.
    if parts.iter().all(|part| match part {
        TemplatePart::Text(_) | TemplatePart::Expr(Expr::Str(..)) => true,
        TemplatePart::Expr(Expr::Number(n, _)) => n.is_finite(),
        _ => false,
    }) {
        let mut text = String::new();
        for part in parts {
            match part {
                TemplatePart::Text(s) | TemplatePart::Expr(Expr::Str(s, _)) => text.push_str(s),
                TemplatePart::Expr(Expr::Number(n, _)) => exact_num::push_js(*n, &mut text),
                _ => unreachable!(),
            }
        }
        asm.str(l.b.str(&text));
        return Ok(Ty::String);
    }
    let mut first = true;
    for p in parts {
        match p {
            TemplatePart::Text(t) => {
                let id = l.b.str(t);
                asm.str(id);
            }
            TemplatePart::Expr(x) => {
                let ty = compile(l, asm, x, scope, locals)?;
                if let (Ty::Option(inner), [_]) = (&ty, parts) {
                    // An optional number of a control, which leaves the attribute out at `none`.
                    let (none, end) = (asm.label(), asm.label());
                    asm.jump_if_none(none).simple(Opcode::Unwrap);
                    if !inner.is_string() {
                        asm.call(Stdlib::ToString);
                    }
                    asm.jump(end).place(none);
                    asm.simple(Opcode::Pop).simple(Opcode::None).place(end);
                    return Ok(Ty::String);
                }
                if !ty.is_string() {
                    asm.call(Stdlib::ToString);
                }
            }
        }
        if !first {
            asm.simple(Opcode::Concat);
        }
        first = false;
    }
    if parts.is_empty() {
        let id = l.b.str("");
        asm.str(id);
    }
    Ok(Ty::String)
}

pub(crate) fn immutable_binding<'a>(
    l: &Lowerer<'_>,
    arg: &Expr,
    scope: &'a Scope,
    locals: u16,
) -> Option<(Ref, &'a Ty)> {
    let Expr::Ident(name, _) = arg else {
        return None;
    };
    let binding = scope.lookup(name)?;
    match binding.0 {
        Ref::Param(i) if l.origin.is_none() && u16::try_from(i).is_ok() => Some(binding),
        Ref::Local(i) if i < u32::from(locals) => Some(binding),
        _ => None,
    }
}

fn argument_local(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    arg: &Expr,
    want: &Ty,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ref, LowerError> {
    let have = if let Some(ty) = prepare_value(l, asm, arg, scope, ResultMode::Plain)? {
        ty
    } else {
        // Reading a slot or changing an ID carrier still needs a binding.
        if let Some((source, ty)) = immutable_binding(l, arg, scope, *locals) {
            if ty == want {
                return Ok(source);
            }
        }
        emit(l, asm, arg, scope, locals, ResultMode::Plain)?
    };
    crate::tagged_enums::coerce_id(asm, &have, want);
    asm.bind_local();
    let i = crate::next_local(locals, arg.span())?;
    Ok(Ref::Local(u32::from(i)))
}

// Calls keep their argument and diagnostic temporaries off other expression frames.
#[inline(never)]
fn compile_call(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    name: &str,
    args: &[Expr],
    span: contract_syntax::Span,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    if let ("$shortcut", [Expr::Str(text, _)]) = (name, args) {
        if !l.directional_shortcut(asm, text, None, scope, locals)? {
            asm.str(l.b.str(text));
        }
        return Ok(Ty::String);
    }
    if let (contract_syntax::ARRAY_FROM_LENGTH, [text]) = (name, args) {
        compile(l, asm, text, scope, locals)?;
        l.b.count_scalars(asm);
        return Ok(Ty::Number);
    }
    if let (contract_syntax::LOCAL_ID_KEY, [key]) = (name, args) {
        if compile(l, asm, key, scope, locals)? != Ty::String {
            asm.call(Stdlib::ToString);
        }
        // Keep authored keys containing ':' or '%' inside their own segment.
        asm.call(Stdlib::EncodeURIComponent);
        return Ok(Ty::String);
    }
    if let (crate::list_actions::PENDING, [Expr::Number(id, _)]) = (name, args) {
        l.mutation_read(
            asm,
            exact_plan::MutationsId(*id as u32),
            Opcode::PendingMutation,
        );
        return Ok(Ty::Bool);
    }
    if let (crate::collection::GRIP_NAME, [label, fallback]) = (name, args) {
        if !compile(l, asm, label, scope, locals)?.is_string() {
            return err(
                "lower-attr-type",
                "Give the grip a string `aria-label` or omit it to name the row by its key.",
                span,
            );
        }
        let blank = asm.label();
        let end = asm.label();
        asm.bind_local();
        let written = crate::next_local(locals, span)?;
        asm.load_local(written).call(Stdlib::Trim);
        asm.str(l.b.str("")).simple(Opcode::Ne).jump_if_false(blank);
        asm.load_local(written).jump(end);
        asm.place(blank);
        compile(l, asm, fallback, scope, locals)?;
        asm.place(end).drop_local();
        *locals -= 1;
        return Ok(Ty::String);
    }
    if let (contract_syntax::COMPOSITE_KEY, [first, second]) = (name, args) {
        let colon = l.b.str(":");
        let fields = [first, second];
        exact_plan::collection::composite_key(asm, colon, |asm, part| {
            Ok(compile(l, asm, fields[part], scope, locals)? == Ty::String)
        })?;
        return Ok(Ty::String);
    }
    if name == "formatId" && !l.fns.contains_key(name) {
        return crate::tagged_enums::compile_format_id(l, asm, args, span, scope, locals);
    }
    if matches!(name, "@sidebarSmall" | "@sidebarLarge") {
        let plan = l.b.plan();
        let key = exact_plan::Plan::SIDEBAR_SIZE;
        let id = if let Some(index) = plan.resources.iter().position(|r| plan.str(r.name) == key) {
            exact_plan::ResourcesId(index as u32)
        } else {
            let declared = plan
                .sources
                .iter()
                .any(|s| plan.str(s.name) == "exactViewport");
            let flag = l.ty_id(&Ty::Bool)?;
            let ty =
                l.b.record(key, &[("@sidebarSmall", flag), ("@sidebarLarge", flag)]);
            if !declared {
                l.b.source("exactViewport", &[], ty);
            }
            l.b.resource(key, "exactViewport", &[], ty, None)
        };
        asm.load_resource(id);
        asm.field(if name == "@sidebarSmall" { 0 } else { 1 });
        return Ok(Ty::Bool);
    }
    if name == "splitCollapsed" && !l.fns.contains_key(name) {
        let [_, Expr::Str(route, _)] = args else {
            return err(
                "type-argument",
                "splitCollapsed needs a literal split name",
                span,
            );
        };
        // Share a synchronous source across components and visits. The reader is
        // qualified by its record shape even when a host loads a plan directly.
        let Some(&index) = l.types.shapes.route_splits.get(route) else {
            return err(
                "type-argument",
                "splitCollapsed needs a declared split",
                span,
            );
        };
        if let Some(sites) = &mut l.sites {
            sites.split_read.get_or_insert(span);
        }
        let name = format!("{}:{index}", exact_plan::Plan::SPLIT_READ);
        let plan = l.b.plan();
        let existing = plan.resources.iter().position(|r| plan.str(r.name) == name);
        let id = if let Some(i) = existing {
            exact_plan::ResourcesId(i as u32)
        } else {
            let has_source = plan
                .sources
                .iter()
                .any(|s| plan.str(s.name) == "exactViewport");
            let boolean = l.ty_id(&Ty::Bool)?;
            let ty = l.b.record(
                exact_plan::Plan::SPLIT_READ,
                &[(&index.to_string(), boolean)],
            );
            if !has_source {
                l.b.source("exactViewport", &[], ty);
            }
            l.b.resource(&name, "exactViewport", &[], ty, None)
        };
        asm.load_resource(id);
        asm.field(0);
        return Ok(Ty::Bool);
    }
    if let ("paneHidden", false, [_, split]) = (name, l.fns.contains_key(name), args) {
        asm.load_slot(l.pane_slot(name, split, span)?);
        return Ok(Ty::Bool);
    }
    if name == "path" && !l.fns.contains_key(name) {
        let path = l.path_parts(args, span, scope)?;
        return l.emit_path(asm, &path, scope, locals, span);
    }
    if contract_types::strings::is_text_call(name, span, scope, &l.types.shapes) {
        return l.text_call(asm, args, span, scope, locals);
    }
    if let Some(ty) = l.origin_status(asm, name, args, scope) {
        return Ok(ty);
    }
    if let (Some(Expr::Ident(target, _)), "pending" | "failed" | "failure" | "current") =
        (args.first(), name)
    {
        if let Some((Ref::Resource(i), _)) = scope.lookup(target) {
            // Typed already: one name, and the visit on a route's screen.
            let visit = args.get(1).and_then(contract_syntax::ast::visit_id);
            return l.resource_read(asm, name, i as usize, visit, scope, locals);
        }
    }
    if name == "failed" || name == "failure" {
        let [Expr::Ident(target, _)] = args else {
            return err(
                "lower-failed",
                format!("`{name}(x)` names one resource"),
                span,
            );
        };
        match scope.lookup(target) {
            Some((Ref::Mutation(i), _)) => {
                let m = l.mutations[i as usize];
                if name == "failed" {
                    l.mutation_read(asm, m, Opcode::FailedMutation);
                } else {
                    l.mutation_read(asm, m, Opcode::FailureMutation);
                }
            }
            _ => {
                return err(
                    "lower-failed",
                    format!("`{target}` is not a resource or mutation"),
                    span,
                )
            }
        }
        if name == "failed" {
            return Ok(Ty::Bool);
        }
        return Ok(Ty::Option(Box::new(Ty::Record("Failure".into()))));
    }
    if let Some(op) = contract_types::page_status(name) {
        let [Expr::Ident(target, _)] = args else {
            return err("lower-pages-status", "name one paginated resource", span);
        };
        let Some((Ref::Resource(i), _)) = scope.lookup(target) else {
            return err("lower-pages-status", "name a paginated resource", span);
        };
        asm.op(op, &[exact_plan::asm::Arg::Idx(l.resources[i as usize].0)]);
        return Ok(if op == Opcode::FailureMoreResource {
            Ty::Option(Box::new(Ty::Record("Failure".into())))
        } else {
            Ty::Bool
        });
    }
    if name == "current" {
        return err("lower-current", "`current(x)` names one resource", span);
    }
    if name == "pending" {
        let Some(Expr::Ident(target, _)) = args.first() else {
            return err(
                "lower-pending",
                "`pending(x)` names one resource or mutation",
                span,
            );
        };
        match scope.lookup(target) {
            Some((Ref::Mutation(i), _)) => {
                let mutation = l.mutations[i as usize];
                if let Some(key) = args.get(1) {
                    let owned = l.b.plan().mutation_status(i as usize);
                    if let Some([slot, _]) = owned {
                        asm.load_slot(slot);
                    }
                    compile(l, asm, key, scope, locals)?;
                    match owned {
                        Some(_) => asm.call(Stdlib::Includes),
                        None => {
                            asm.op(Opcode::PendingKey, &[exact_plan::asm::Arg::Idx(mutation.0)])
                        }
                    }
                } else {
                    l.mutation_read(asm, mutation, Opcode::PendingMutation)
                }
            }
            _ => {
                return err(
                    "lower-pending",
                    format!("`{target}` is not a resource or a mutation"),
                    span,
                )
            }
        };
        return Ok(Ty::Bool);
    }
    if contract_types::records::builds_record(name, args, span, scope, &l.types.shapes) {
        return record(l, asm, name, args, scope, locals);
    }
    if let (contract_types::BUILTIN_SOME, [value]) = (name, args) {
        if let Some(choice) = contract_types::optional_choice(value, scope, &l.types.shapes) {
            return compile(l, asm, &choice, scope, locals);
        }
        let held = compile(l, asm, value, scope, locals)?;
        if matches!(held, Ty::Option(_)) {
            return Ok(held);
        }
        asm.simple(Opcode::Some);
        return Ok(Ty::Option(Box::new(held)));
    }
    if let Some((f, shared)) = l.fns.get(name).copied() {
        let result = &l.types.shapes.fns[name].1;
        let ordinary = matches!(mode, ResultMode::Plain);
        if ordinary && matches!(result, Ty::Bool | Ty::Number | Ty::String) {
            if let Some(value) =
                contract_syntax::constant_call(name, args, span, |n| Some(l.fns.get(n)?.0))
            {
                return compile_result(l, asm, &value, scope, locals, mode);
            }
        }
        let share = ordinary && l.fn_budget.shares(name);
        let base = *locals;
        let param_tys = l.types.shapes.fns[name].0.clone();
        let mut params = Vec::new();
        for ((param, arg), want) in f.params.iter().zip(args).zip(param_tys) {
            if share {
                let have = compile(l, asm, arg, scope, locals)?;
                crate::tagged_enums::coerce_id(asm, &have, &want);
            } else {
                let local = argument_local(l, asm, arg, &want, scope, locals)?;
                params.push((param.name.clone(), local, want));
            }
        }
        l.fn_budget.enter(name, span)?;
        let body = if share {
            functions::call(l, asm, (f, shared), span)
        } else {
            // Inline bodies see only their own parameters (LLP 1017 P5).
            let note = exact_plan::asm::Expansion {
                start: asm.position(),
                end: 0,
                locals: *locals,
                params: params
                    .iter()
                    .map(|(_, at, ty)| functions::read_at(at, ty))
                    .collect(),
                result: functions::kind(&l.types.shapes.fns[name].1),
            };
            let mut inner = Scope::default();
            inner.push(params);
            let body = compile_result(l, asm, shared, &inner, locals, mode);
            let end = asm.position();
            // A stack id cannot share the function that returns the original text.
            if !matches!(mode, ResultMode::Family) {
                asm.expansions
                    .push(exact_plan::asm::Expansion { end, ..note });
            }
            body
        };
        l.fn_budget.chain.pop();
        body?;
        while *locals > base {
            *locals -= 1;
            asm.drop_local();
        }
        return Ok(l.types.shapes.fns[name].1.clone());
    }
    let op = contract_types::resolve_stdlib(name);
    if let (Some(f @ (Stdlib::Map | Stdlib::Filter)), [list, callback]) = (op, args) {
        return callback_call(l, asm, f, list, callback, scope, locals);
    }
    if let (Some(Stdlib::SortBy), [list, callback, rest @ ..]) = (op, args) {
        return sort_by(l, asm, list, callback, rest, scope, locals);
    }
    let Some(f) = op else {
        return err(
            "lower-unknown-function",
            format!("`{name}` is not in the stdlib roster"),
            span,
        );
    };
    // `x.length` of a record reads its `length` field, as the checker
    // resolved it (contract_types `infer_length`).
    if let (Stdlib::Length, [obj]) = (f, args) {
        let t = compile(l, asm, obj, scope, locals)?;
        if let Ty::Record(shape) = &t {
            let Some((index, ty)) = l.types.shapes.field(shape, "length") else {
                return err(
                    "lower-unknown-field",
                    format!("`{shape}` has no field `length`"),
                    span,
                );
            };
            let ty = ty.clone();
            asm.field(field_operand(index, "length", span)?);
            return Ok(ty);
        }
        asm.call(f);
        return Ok(Ty::Number);
    }
    if let (Stdlib::FormatShortcut, [Expr::Str(chord, _)], Some(host)) = (
        f,
        args,
        l.cx.shortcut_platform.filter(|host| *host != "web"),
    ) {
        if !matches!(host, "ios" | "macos")
            || !l.directional_shortcut(asm, chord, Some(host), scope, locals)?
        {
            let key = chord.strip_prefix("Physical+").unwrap_or(chord);
            asm.str(l.b.str(&exact_stdlib::shortcut::label(key, host)));
        }
        return Ok(Ty::String);
    }
    let base = *locals;
    let mut given = Vec::with_capacity(args.len());
    let zoned = crate::formats::zoned(l, asm, f, args, scope, locals)?;
    for a in &args[zoned..] {
        if let (Stdlib::FormatShortcut, Expr::Str(chord, _)) = (f, a) {
            asm.str(l.b.str(chord.strip_prefix("Physical+").unwrap_or(chord)));
            given.push(Ty::String);
            continue;
        }
        given.push(compile(l, asm, a, scope, locals)?);
    }
    // The defaults of trailing optional parameters the call omitted
    // (LLP 1088 D2): the plan's call always carries the full arity.
    for &d in f.omitted(args.len()) {
        match d {
            exact_plan::StdlibDefault::Number(n) => {
                asm.number(n);
            }
            exact_plan::StdlibDefault::Str(s) => {
                let id = l.b.str(s);
                asm.str(id);
            }
        }
    }
    if matches!(f, Stdlib::UtcOffsetAt | Stdlib::TimestampAt) {
        crate::formats::time_zones(&mut l.b, &args[f.arity() - 1]);
    }
    if f.platform() {
        let platform = match l.cx.shortcut_platform {
            Some("web") if !l.cx.hostless => None,
            Some("web") | None if l.cx.hostless => Some(crate::HOSTLESS_KEYBOARD),
            host => Some(host.unwrap_or(exact_plan::page::HOST_PLATFORM)),
        };
        match platform {
            Some(name) => asm.str(l.b.str(name)),
            None => asm.load_resource(l.keyboard()?).field(0),
        };
    }
    if f.paged() {
        l.push_page_language(asm)?;
    }
    if f.localized() {
        if let (Stdlib::FormatDate, Some(Expr::Str(style, _))) = (f, args.get(2)) {
            l.format_fields.select(style);
        }
        l.format_fields.ranges |= f == Stdlib::FormatDateRange;
        l.format_fields.durations |= f == Stdlib::FormatDuration;
        l.format_fields.relative_times |= f == Stdlib::RelativeTime;
        l.format_fields.file_sizes |= f == Stdlib::FormatNumber
            && matches!(args.get(1), Some(Expr::Str(style, _)) if style == "file");
        l.push_format_locale(asm)?;
    }
    if f == Stdlib::Graphemes {
        // The plan's check of the call reads this row.
        l.ty_id(&Ty::from_roster(f.returns()))?;
    }
    asm.call(f);
    while *locals > base {
        *locals -= 1;
        asm.drop_local();
    }
    Ok(match (f, given.first(), given.get(1)) {
        // `first(T[])` is `option<T>` (LLP 1054.000 C4).
        (Stdlib::First | Stdlib::At, Some(Ty::List(item) | Ty::BoundedList(item, _)), _) => {
            Ty::Option(item.clone())
        }
        // A list's own type, or text's (LLP 1088 §9.1).
        (Stdlib::Concat, Some(a), Some(b)) => {
            concat_type(a, b, l.types.shapes.tracks_list_maxima())
        }
        (Stdlib::Slice, Some(Ty::Enum(_)), _) => Ty::String,
        (Stdlib::Slice, Some(t @ (Ty::String | Ty::List(_) | Ty::BoundedList(_, _))), _) => {
            t.clone()
        }
        (Stdlib::Flat, Some(t), _) => t.flattened().unwrap_or(Ty::Unknown),
        (Stdlib::Concat | Stdlib::Slice | Stdlib::Flat, ..) => Ty::Unknown,
        _ => Ty::from_roster(f.returns()),
    })
}

#[inline(never)]
fn compile_binary(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    op: BinOp,
    a: &Expr,
    b: &Expr,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    match op {
        BinOp::And | BinOp::Or => {
            compile(l, asm, a, scope, locals)?;
            let other = asm.label();
            let end = asm.label();
            // The deciding branch already knows the left operand's value.
            asm.jump_if_false(other);
            if op == BinOp::And {
                compile(l, asm, b, scope, locals)?;
                asm.jump(end).place(other).bool(false);
            } else {
                asm.bool(true).jump(end).place(other);
                compile(l, asm, b, scope, locals)?;
            }
            asm.place(end);
            Ok(Ty::Bool)
        }
        _ => {
            let operand = match (op, mode) {
                (BinOp::Add, ResultMode::Motion) => ResultMode::Motion,
                _ => ResultMode::Plain,
            };
            let ta = compile_result(l, asm, a, scope, locals, operand)?;
            let cross_a_to_str = matches!(op, BinOp::Eq | BinOp::Ne)
                && matches!(ta, Ty::Id(_, contract_syntax::IdCarrier::Number))
                && matches!(
                    contract_types::infer(b, scope, &l.types.shapes),
                    Ok(Ty::Id(_, contract_syntax::IdCarrier::String))
                );
            if cross_a_to_str {
                asm.call(Stdlib::ToString);
            }
            let tb = compile_result(l, asm, b, scope, locals, operand)?;
            if matches!(op, BinOp::Eq | BinOp::Ne) {
                if let Some(sites) = &mut l.sites {
                    sites.compare_events(&ta, &tb, &l.types.shapes, a.span());
                }
            }
            if matches!(op, BinOp::Eq | BinOp::Ne)
                && matches!(ta, Ty::Id(_, contract_syntax::IdCarrier::String))
                && matches!(tb, Ty::Id(_, contract_syntax::IdCarrier::Number))
            {
                asm.call(Stdlib::ToString);
            }
            asm.simple(match op {
                BinOp::Add if ta.is_string() => Opcode::Concat,
                BinOp::Add => Opcode::Add,
                BinOp::Sub => Opcode::Sub,
                BinOp::Mul => Opcode::Mul,
                BinOp::Div => Opcode::Div,
                BinOp::Rem => Opcode::Rem,
                BinOp::Eq => Opcode::Eq,
                BinOp::Ne => Opcode::Ne,
                BinOp::Lt => Opcode::Lt,
                BinOp::Le => Opcode::Le,
                BinOp::Gt => Opcode::Gt,
                BinOp::Ge => Opcode::Ge,
                BinOp::And | BinOp::Or => unreachable!(),
            });
            Ok(match op {
                BinOp::Add if ta.is_string() && tb.is_string() => Ty::String,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
                    if ta == Ty::Number && tb == Ty::Number =>
                {
                    Ty::Number
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => Ty::Unknown,
                _ => Ty::Bool,
            })
        }
    }
}

#[inline(never)]
fn compile_ternary(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    paths: Option<&crate::routes::PathChoice<'_>>,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    let Expr::Ternary(c, a, b, _) = e else {
        unreachable!()
    };
    if let Some(choice) = paths.filter(|p| p.starts_at(e)) {
        return l.emit_path(asm, choice, scope, locals, e.span());
    }
    compile(l, asm, c, scope, locals)?;
    let key = e as *const Expr;
    let is_outer = !l.fn_budget.ternary_types.contains_key(&key);
    let want = if is_outer {
        let inferred = contract_types::infer_recording_ternaries(
            e,
            scope,
            &l.types.shapes,
            &mut l.fn_budget.ternary_types,
        )
        .ok();
        l.fn_budget.ternary_types.insert(key, inferred.clone());
        inferred
    } else {
        l.fn_budget.ternary_types.get(&key).cloned().flatten()
    };
    let otherwise = asm.label();
    let end = asm.label();
    asm.jump_if_false(otherwise);
    let ta_res = compile_result(l, asm, a, scope, locals, mode);
    let ta = match ta_res {
        Ok(ta) => ta,
        Err(err) => {
            if is_outer {
                l.fn_budget.ternary_types.clear();
            }
            return Err(err);
        }
    };
    if let Some(w) = &want {
        crate::tagged_enums::coerce_id(asm, &ta, w);
    }
    asm.jump(end);
    asm.place(otherwise);
    let tb_res = if paths.is_some() && matches!(b.as_ref(), Expr::Ternary(..)) {
        prepare_value(l, asm, b, scope, mode).and_then(|ty| match ty {
            Some(ty) => Ok(ty),
            None => compile_ternary(l, asm, b, paths, ValueScope(scope, locals, mode)),
        })
    } else {
        compile_result(l, asm, b, scope, locals, mode)
    };
    let tb = match tb_res {
        Ok(tb) => tb,
        Err(err) => {
            if is_outer {
                l.fn_budget.ternary_types.clear();
            }
            return Err(err);
        }
    };
    if let Some(w) = &want {
        crate::tagged_enums::coerce_id(asm, &tb, w);
    }
    asm.place(end);
    if is_outer {
        l.fn_budget.ternary_types.clear();
    }
    Ok(want.unwrap_or_else(|| ta.unify(&tb).unwrap_or(Ty::Unknown)))
}

#[inline(never)]
fn compile_opt_match(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    subject: &Expr,
    var: &str,
    some: &Expr,
    none: &Expr,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    let bound_ty = match compile(l, asm, subject, scope, locals)? {
        Ty::Option(t) => *t,
        _ => Ty::Unknown,
    };
    let is_none = asm.label();
    let end = asm.label();
    asm.jump_if_none(is_none);
    asm.simple(Opcode::Unwrap);
    asm.bind_local();
    let index = crate::next_local(locals, subject.span())?;
    let mut inner = scope.clone();
    inner.push(vec![(
        var.to_owned(),
        Ref::Local(u32::from(index)),
        bound_ty,
    )]);
    let ta = compile_result(l, asm, some, &inner, locals, mode)?;
    *locals -= 1;
    asm.drop_local();
    asm.jump(end);
    asm.place(is_none);
    asm.simple(Opcode::Pop);
    let tb = compile_result(l, asm, none, scope, locals, mode)?;
    asm.place(end);
    Ok(ta.unify(&tb).unwrap_or(Ty::Unknown))
}

#[inline(never)]
fn compile_let(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    name: &str,
    value: &Expr,
    body: &Expr,
    ValueScope(scope, locals, mode): ValueScope<'_>,
) -> Result<Ty, LowerError> {
    // Evaluated once, then read from the locals stack, as an inline
    // `match` binds its value.
    let ty = compile(l, asm, value, scope, locals)?;
    asm.bind_local();
    let index = crate::next_local(locals, value.span())?;
    let mut inner = scope.clone();
    inner.push_let(name, u32::from(index), ty);
    let ty = compile_result(l, asm, body, &inner, locals, mode)?;
    *locals -= 1;
    asm.drop_local();
    Ok(ty)
}

/// `sortBy(list, callback, direction?)` (@ref LLP 1116.016 §5): the list
/// bound as the next local, then the roster's `sortBy` on that list, its keys
/// (a `Map` of the callback over it) and whether it is descending:
///
/// ```text
/// <list> BindLocal; LoadLocal n; LoadLocal n; Map end <key> end:
/// Bool desc; Call sortBy; DropLocal
/// ```
///
/// So each key is computed once, on the `Map`'s list step, and the call
/// orders the items without running code.
fn sort_by(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    list: &Expr,
    callback: &Expr,
    rest: &[Expr],
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let descending = match rest {
        [] => false,
        [Expr::Str(d, _)] if d == "asc" => false,
        [Expr::Str(d, _)] if d == "desc" => true,
        _ => {
            return err(
                "lower-sort-direction",
                "the direction of `sortBy` is `\"asc\"` or `\"desc\"`",
                callback.span(),
            )
        }
    };
    let listed = compile(l, asm, list, scope, locals)?;
    asm.bind_local();
    let at = crate::next_local(locals, list.span())?;
    asm.load_local(at);
    asm.load_local(at);
    let keys = callback_body(l, asm, Opcode::Map, listed.clone(), callback, scope, locals);
    *locals -= 1;
    keys?;
    asm.bool(descending);
    asm.call(Stdlib::SortBy);
    asm.drop_local();
    Ok(listed)
}

/// `map(list, callback)` or `filter(list, callback)` (LLP 1017.003 D5):
/// the list, then `Map`/`Filter` with the callback's body inline, the item
/// and its index the next two locals, which the VM binds for each run.
fn callback_call(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    f: Stdlib,
    list: &Expr,
    callback: &Expr,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let listed = compile(l, asm, list, scope, locals)?;
    let op = if f == Stdlib::Map {
        Opcode::Map
    } else {
        Opcode::Filter
    };
    let result = callback_body(l, asm, op, listed.clone(), callback, scope, locals)?;
    Ok(if f == Stdlib::Map {
        Ty::List(Box::new(result))
    } else {
        listed
    })
}

/// `op` (`Map` or `Filter`) over the list on the stack, of type `listed`,
/// with `callback`'s body inline: the type of what the body leaves.
fn callback_body(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    op: Opcode,
    listed: Ty,
    callback: &Expr,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let Expr::Arrow { params, body, span } = callback else {
        return err(
            "lower-arrow-position",
            "a callback is an arrow function",
            callback.span(),
        );
    };
    let item = match &listed {
        Ty::List(item) | Ty::BoundedList(item, _) => (**item).clone(),
        _ => Ty::Unknown,
    };
    if params.len() > 2 {
        return err(
            "lower-arrow-parameters",
            "a callback takes the item and its index",
            *span,
        );
    }
    let end = asm.label();
    asm.each_item(op, end);
    let base = crate::next_local(locals, *span)?;
    crate::next_local(locals, *span)?;
    let mut inner = scope.clone();
    inner.push(
        params
            .iter()
            .zip([item, Ty::Number])
            .enumerate()
            .map(|(i, (p, t))| (p.clone(), Ref::Local(u32::from(base) + i as u32), t))
            .collect(),
    );
    let result = compile(l, asm, body, &inner, locals);
    *locals -= 2;
    let result = result?;
    asm.place(end);
    Ok(result)
}

fn concat_type(a: &Ty, b: &Ty, track_maxima: bool) -> Ty {
    if track_maxima {
        a.concatenated(b)
    } else {
        a.unify(b)
    }
    .unwrap_or(Ty::Unknown)
}

#[test]
fn concat_keeps_legacy_list_tracking_without_declared_maxima() {
    let list = Ty::List(Box::new(Ty::Number));
    for (left, right) in [(&Ty::Unknown, &list), (&list, &Ty::Unknown)] {
        assert_eq!(concat_type(left, right, false), list);
        assert_eq!(concat_type(left, right, true), Ty::Unknown);
    }
}

/// A list's or a site's member count as its operand, refused at `span`.
pub(crate) fn members(count: usize, span: Span) -> Result<u32, LowerError> {
    crate::operand(count, span, |most| {
        format!("this lists {count} members, past the {most} one instruction carries: build the list from data instead")
    })
}
