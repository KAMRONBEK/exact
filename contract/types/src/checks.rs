//! Type diagnostics and component checks that require recursive traversal.

use super::{err, infer, ComponentTypes, Ref, Scope, Shapes, Sink, Ty, TypeError, Types};
use crate::visits::{Repeats, Visits};
use contract_syntax::{
    class, Attr, Component, Expr, File, Node, Owner, Span, TypeExpr, UnOp, HOST_COMMANDS,
};
use std::collections::BTreeMap;

pub(crate) mod commands;
use commands::{
    into_view_args, picker_args, root_font_size_args, save_file_args, share_args, show_file_args,
};
mod midi;
pub(crate) mod models;
mod observe;
mod open_url;
pub(crate) mod permission;
mod sounds;

/// Whether a roster parameter admits `t`. The roster table spells three
/// parameters `any`; each is held to the values its runner entry reads, so a
/// call that would fail at runtime (`isEmpty(5)`) is refused here instead.
/// (`length` is `lists::infer_length`'s.)
pub(super) fn roster_accepts(f: exact_plan::Stdlib, spec: &str, t: &Ty) -> bool {
    use exact_plan::Stdlib;
    match (f, spec) {
        (Stdlib::IsEmpty, "any") => matches!(
            t,
            Ty::String | Ty::Enum(_) | Ty::List(_) | Ty::BoundedList(_, _)
        ),
        (Stdlib::ToString, "any") => matches!(t, Ty::Number | Ty::String | Ty::Enum(_) | Ty::Bool),
        (Stdlib::First | Stdlib::At, "any") => matches!(t, Ty::List(_) | Ty::BoundedList(_, _)),
        _ => t.matches_roster(spec),
    }
}

/// The parameter of `f` that takes minutes east of UTC, or the name of an IANA zone.
pub fn offset_param(f: exact_plan::Stdlib) -> Option<usize> {
    use exact_plan::Stdlib;
    match f {
        Stdlib::FormatTime | Stdlib::FormatDate => Some(1),
        Stdlib::FormatDay => Some(2),
        _ => None,
    }
}

/// Whether text is a language tag such as `en-US`, `ja` or `zh-Hans`, the web's
/// first argument for a format. Zone names match in any case, and no zone but
/// `gb`, `nz` and their longer forms starts as a tag does. Three letters alone
/// may be a zone, such as `utc`.
pub(super) fn names_a_language(arg: &Expr) -> bool {
    let Expr::Str(text, _) = arg else {
        return false;
    };
    let language = text.split('-').next().unwrap_or_default();
    language.bytes().all(|b| b.is_ascii_lowercase())
        && (language.len() == 2 || language.len() == 3 && language.len() < text.len())
        && !["gb", "nz"].contains(&language)
}

/// Parameter `i` of `f`, which the roster spells `spec`, as a refusal spells it.
pub(super) fn roster_spelling(f: exact_plan::Stdlib, i: usize, spec: &str) -> &str {
    use exact_plan::Stdlib;
    match (f, spec) {
        _ if offset_param(f) == Some(i) => "number | string",
        (Stdlib::Length | Stdlib::IsEmpty, "any") => "string | list",
        (Stdlib::ToString, "any") => "number | string | bool",
        (Stdlib::First | Stdlib::At, "any") => "list",
        // The ISO 4217 codes `"currency"` takes (LLP 1116 D8), too many to spell here.
        (Stdlib::FormatNumber, code) if code.starts_with("\"USD\"") => {
            "\"USD\" | \"EUR\" | … | 0..=100"
        }
        _ => spec,
    }
}

/// Reject recursive functions without revisiting completed subgraphs.
pub(super) fn check_function_cycles(file: &File) -> Result<(), TypeError> {
    let indices: BTreeMap<&str, usize> = file
        .fns
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.as_str(), i))
        .collect();
    let graph: Vec<Vec<usize>> = file
        .fns
        .iter()
        .map(|f| {
            let mut out = Vec::new();
            calls_in(&f.body, &indices, &mut out);
            out
        })
        .collect();
    fn visit(
        index: usize,
        graph: &[Vec<usize>],
        states: &mut [u8],
        path: &mut Vec<usize>,
    ) -> Option<Vec<usize>> {
        match states[index] {
            2 => return None,
            1 => {
                path.push(index);
                return Some(path.clone());
            }
            _ => {}
        }
        states[index] = 1;
        path.push(index);
        for &callee in &graph[index] {
            if let Some(cycle) = visit(callee, graph, states, path) {
                return Some(cycle);
            }
        }
        path.pop();
        states[index] = 2;
        None
    }
    // Keep completed subgraphs across roots: repeated shared helpers otherwise
    // take exponential work even when no helper is expanded into the app.
    let mut states = vec![0; file.fns.len()];
    let mut path = Vec::new();
    for (i, f) in file.fns.iter().enumerate() {
        if let Some(cycle) = visit(i, &graph, &mut states, &mut path) {
            let names: Vec<_> = cycle.iter().map(|&i| file.fns[i].name.as_str()).collect();
            return err(
                "type-fn-recursive",
                format!(
                    "`fn {}` calls itself ({}): a fn is expanded where it is called, so it cannot recurse — a traversal is the data crate's",
                    f.name,
                    names.join(" → ")
                ),
                f.span,
            );
        }
    }
    Ok(())
}

/// Function calls in expression order, excluding calls outside the authored graph.
fn calls_in(e: &Expr, indices: &BTreeMap<&str, usize>, out: &mut Vec<usize>) {
    out.extend(e.walk().filter_map(|e| match e {
        Expr::Call(n, _, _) => indices.get(n.as_str()).copied(),
        _ => None,
    }));
}

pub(super) use super::enums::accepts_expr;

/// Check compatibility without constructing a discarded merged type.
pub fn can_unify(a: &Ty, b: &Ty) -> bool {
    match (a, b) {
        (Ty::String, Ty::Enum(_)) => true,
        (
            Ty::Id(x, contract_syntax::IdCarrier::String),
            Ty::Id(y, contract_syntax::IdCarrier::Number),
        ) if x == y => true,
        (Ty::Enum(a), Ty::Enum(b)) => b.iter().all(|value| a.contains(value)),
        (Ty::Unknown, _) | (_, Ty::Unknown) => true,
        (Ty::Option(a), Ty::Option(b)) | (Ty::List(a), Ty::List(b) | Ty::BoundedList(b, _)) => {
            can_unify(a, b)
        }
        (Ty::BoundedList(a, max), Ty::BoundedList(b, actual)) => actual <= max && can_unify(a, b),
        (Ty::Action(None), Ty::Action(_)) | (Ty::Action(_), Ty::Action(None)) => true,
        (Ty::Action(Some(a)), Ty::Action(Some(b))) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| can_unify(a, b))
        }
        (a, b) => a == b,
    }
}

/// Format the already-resolved signature only after an arity refusal.
pub(super) fn call_arity<P: std::fmt::Display>(
    name: &str,
    given: usize,
    params: impl IntoIterator<Item = P>,
) -> String {
    let params: Vec<_> = params.into_iter().map(|p| p.to_string()).collect();
    // A trailing optional parameter is spelled `number?` (LLP 1088 D2).
    let required = params.iter().filter(|p| !p.ends_with('?')).count();
    let count = if required == params.len() {
        params.len().to_string()
    } else {
        format!("{required} to {}", params.len())
    };
    if contract_syntax::idioms::is_method(name) && !params.is_empty() {
        // `x.slice(…)` counts what is in its parentheses (LLP 1116.015 D2).
        let rest = &params[1..];
        let required = required.saturating_sub(1);
        let count = if required == rest.len() {
            rest.len().to_string()
        } else {
            format!("{required} to {}", rest.len())
        };
        return format!(
            "`.{name}(…)` takes {count} argument(s), given {}; expected `{}.{name}({})`",
            given.saturating_sub(1),
            match params[0].contains(' ') {
                true => format!("({})", params[0]),
                false => params[0].clone(),
            },
            rest.join(", ")
        );
    }
    format!(
        "`{name}` takes {count} argument(s), given {given}; expected `{name}({})`",
        params.join(", ")
    )
}

impl Shapes {
    pub(super) fn unknown_type(&self, name: &str, span: Span) -> TypeError {
        let primitives = ["number", "string", "bool", "unit", "action"];
        let names = primitives
            .into_iter()
            .chain(
                self.map
                    .keys()
                    .map(String::as_str)
                    // No source can write a name with `@`: the checker made that type.
                    .filter(|name| !primitives.contains(name) && !name.starts_with('@')),
            )
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let message = match name {
            "boolean" => {
                format!("unknown type `boolean`: write `bool` instead; known named types: {names}")
            }
            "sizing" => {
                "`sizing` is the type of one prop, `style: sizing?`, which lets a call size the component"
                    .into()
            }
            _ => format!("unknown type `{name}`; known named types: {names}"),
        };
        TypeError::new("type-unknown", message, span)
    }

    pub(super) fn unknown_field(
        &self,
        shape: &str,
        field: &str,
        span: Span,
        scope: &Scope,
    ) -> TypeError {
        if scope.probing {
            return TypeError::new("type-unknown-field", String::new(), span);
        }
        let fields = self.map.get(shape).map(Vec::as_slice).unwrap_or_default();
        let names = fields
            .iter()
            .map(|(name, _)| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let hint = if crate::selection::is_character(shape, field) {
            "its type is the built-in `CharacterRange`: rename the app's type of that name"
                .to_owned()
        } else if shape == "PointerEvent" && field == "samples" {
            "rename the app's type `PointerSample` to use the built-in sample type".to_owned()
        } else if fields.is_empty() {
            "this shape declares no fields".to_owned()
        } else {
            format!("available fields: {names}")
        };
        let guess = contract_syntax::suggestion(field, fields.iter().map(|(n, _)| n.as_str()))
            .map(|name| format!("; did you mean `{name}`?"))
            .unwrap_or_default();
        TypeError::new(
            "type-unknown-field",
            format!("`{shape}` has no field `{field}`; {hint}{guess}"),
            span,
        )
    }
}

/// Reject shape cycles before lowering recursively materializes plan types.
/// The walk keeps its own stack, so a long acyclic chain of shapes reaches
/// the depth refusal instead of exhausting the native one.
pub(super) fn check_shape_cycles(file: &File, shapes: &Shapes) -> Result<(), TypeError> {
    let indices: BTreeMap<&str, usize> = file
        .shapes
        .iter()
        .enumerate()
        .map(|(i, shape)| (shape.name.as_str(), i))
        .collect();
    // 0: unvisited, 1: on the path, 2: done.
    let mut states = vec![0u8; file.shapes.len()];
    for root in 0..file.shapes.len() {
        if states[root] != 0 {
            continue;
        }
        // The path from `root`, each shape with the next field to follow.
        let mut path: Vec<(usize, usize)> = vec![(root, 0)];
        states[root] = 1;
        while let Some(top) = path.last_mut() {
            let (index, cursor) = *top;
            top.1 += 1;
            let Some(field) = file.shapes[index].fields.get(cursor) else {
                states[index] = 2;
                path.pop();
                continue;
            };
            // Wrapper types still depend on their leaf shape. Ask the same
            // resolver as field typing: primitive names take precedence even if
            // an authored shape has that spelling.
            let mut leaf = &field.ty;
            while let TypeExpr::Option(inner, _)
            | TypeExpr::List(inner, _)
            | TypeExpr::BoundedList(inner, _, _) = leaf
            {
                leaf = inner;
            }
            let Ty::Record(name) = shapes.resolve(leaf)? else {
                continue;
            };
            let Some(&next) = indices.get(name.as_str()) else {
                continue;
            };
            match states[next] {
                0 => {
                    states[next] = 1;
                    path.push((next, 0));
                }
                1 => {
                    let start = path.iter().position(|&(i, _)| i == next).unwrap_or(0);
                    let mut cycle: Vec<&str> = path[start..]
                        .iter()
                        .map(|&(i, _)| file.shapes[i].name.as_str())
                        .collect();
                    cycle.push(&name);
                    return err(
                        "type-shape-recursive",
                        format!(
                            "shape field `{}` makes a recursive type cycle ({}); plan values are finite trees",
                            field.name,
                            cycle.join(" -> ")
                        ),
                        field.span,
                    );
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The lexical scope at each expanded region arm, by tag and arm, whose
/// subject types now, and whether every region's subject typed. A region
/// over a list a later write completes (`state items = []`) is skipped,
/// with all it holds: the view check refuses a list that never types
/// (@ref LLP 1088 D6's two repros, without its fixed point).
fn owner_scopes(
    c: &Component,
    ct: &ComponentTypes,
    types: &Types,
    repeats: &Repeats,
) -> (BTreeMap<(u32, u8), Scope>, bool) {
    let mut scopes = BTreeMap::new();
    let complete = collect_owner_scopes(
        &c.view,
        &types.component_scope(c, ct),
        &types.shapes,
        &mut scopes,
        &mut Visits::new(repeats),
    );
    (scopes, complete)
}

/// The scopes of the arms owning lifted bindings that evaluate inside regions.
pub(super) fn owned_scopes(
    c: &Component,
    ct: &ComponentTypes,
    types: &Types,
    owners: &[Owner],
    repeats: &Repeats,
) -> BTreeMap<(u32, u8), Scope> {
    if !owners.iter().any(|o| matches!(o, Owner::Arm { .. })) {
        return BTreeMap::new();
    }
    owner_scopes(c, ct, types, repeats).0
}

/// Infer each lifted child state's initializer where its instance is
/// created: in its use site's scope, after derives and resources have
/// types, so it may read them, a row's item, a `match` binding, and every
/// earlier state (LLP 1017 P4c).
pub(super) fn infer_owned_state_initializers(
    c: &Component,
    ct: &mut ComponentTypes,
    types: &Types,
    expansion: &crate::component::Expansion,
) -> Result<(), TypeError> {
    let Some(owners) = expansion.owners else {
        return Ok(());
    };
    if owners.iter().all(|o| *o == Owner::Root) {
        return Ok(());
    }
    let (scopes, complete) = owner_scopes(c, ct, types, &expansion.repeats);
    let mut names = Vec::with_capacity(c.props.len() + c.injects.len());
    for (i, p) in c.props.iter().enumerate() {
        names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
    }
    for (j, p) in c.injects.iter().enumerate() {
        let i = c.props.len() + j;
        names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
    }
    // What settled before any instance renders: derives and resources.
    let mut settled = Vec::with_capacity(c.derives.len() + c.resources.len() + c.mutations.len());
    for (i, d) in c.derives.iter().enumerate() {
        settled.push((d.name.clone(), Ref::Derive(i as u32), ct.derives[i].clone()));
    }
    for (i, r) in c.resources.iter().enumerate() {
        settled.push((
            r.name.clone(),
            Ref::Resource(i as u32),
            ct.resources[i].clone(),
        ));
    }
    for (i, m) in c.mutations.iter().enumerate() {
        let t = Ty::Option(Box::new(ct.mutations[i].clone()));
        settled.push((m.name.clone(), Ref::Mutation(i as u32), t));
    }
    // One scope for every initializer, its second frame grown as each state
    // settles: copying the names for each state is quadratic in a large root.
    let mut base = Scope {
        paginated: crate::pages::indices(c),
        send_keys: ct.send_keys.clone(),
        ..Scope::default()
    };
    base.push(settled);
    base.push(names);
    // The first pass can settle independent siblings while a derive is unresolved.
    let mut first_error = None;
    for (i, state) in c.states.iter().enumerate() {
        let regions = match owners.get(i).copied().unwrap_or(Owner::Root) {
            Owner::Root => None,
            Owner::Instance => Some(Vec::new()),
            Owner::Arm { tag, arm } => match scopes.get(&(tag, arm)) {
                Some(owner_scope) => Some(
                    owner_scope
                        .frames
                        .iter()
                        .filter(|frame| frame.region)
                        .cloned()
                        .collect(),
                ),
                // The view check diagnoses a skipped region.
                None if !complete => None,
                None => {
                    return err(
                        "type-row-slot",
                        format!("child state `{}` has no owning region", state.name),
                        state.span,
                    )
                }
            },
        };
        if let Some(regions) = regions {
            let mut scope = base.clone();
            scope.frames.extend(regions);
            let ty = match super::component::initializer_scope(c, i, &scope, &types.shapes) {
                Some(e) => Err(e),
                None => super::component::state_type(state, &scope, &types.shapes),
            };
            match ty {
                Ok(t) => ct.slots[i] = t,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        base.push_name_at(
            1,
            (state.name.clone(), Ref::Slot(i as u32), ct.slots[i].clone()),
        );
    }
    first_error.map_or(Ok(()), Err)
}

fn collect_owner_scopes(
    nodes: &[Node],
    scope: &Scope,
    shapes: &Shapes,
    scopes: &mut BTreeMap<(u32, u8), Scope>,
    visits: &mut Visits,
) -> bool {
    if !visits.first(nodes, scope) {
        return true;
    }
    let mut complete = true;
    for node in nodes {
        match node {
            Node::Element { children, .. } | Node::Use { children, .. } => {
                complete &= collect_owner_scopes(children, scope, shapes, scopes, visits);
            }
            Node::Children { .. } => {}
            Node::When {
                tag,
                then,
                otherwise,
                ..
            } => {
                scopes.insert((*tag, 0), scope.clone());
                scopes.insert((*tag, 1), scope.clone());
                complete &= collect_owner_scopes(then, scope, shapes, scopes, visits);
                complete &= collect_owner_scopes(otherwise, scope, shapes, scopes, visits);
            }
            Node::Each {
                tag,
                var,
                index,
                list,
                body,
                ..
            } => {
                complete &= super::match_arms::collect_owner_each(
                    *tag,
                    var,
                    index.as_deref(),
                    list,
                    body,
                    scope,
                    shapes,
                    scopes,
                    &mut |body, inner, shapes, scopes| {
                        collect_owner_scopes(body, inner, shapes, scopes, visits)
                    },
                );
            }
            Node::Match {
                tag,
                subject,
                some,
                none,
                ..
            } => {
                let Some((inner, none_scope)) = super::match_arms::prepare_owner_match(
                    *tag, subject, &some.0, scope, shapes, scopes,
                ) else {
                    complete = false;
                    continue;
                };
                complete &= collect_owner_scopes(&some.1, &inner, shapes, scopes, visits);
                complete &= collect_owner_scopes(none, &none_scope, shapes, scopes, visits);
            }
            Node::MatchArms {
                tag,
                subject,
                outcome,
                arms,
                ..
            } => {
                complete &= super::match_arms::collect_owner_match_arms(
                    *tag,
                    subject,
                    outcome.as_deref(),
                    arms,
                    scope,
                    shapes,
                    scopes,
                    &mut |body, inner, shapes, scopes| {
                        collect_owner_scopes(body, inner, shapes, scopes, visits)
                    },
                );
            }
            Node::Let {
                name, value, body, ..
            } => {
                let ty = scope.probe(value, shapes).unwrap_or(Ty::Unknown);
                let mut inner = scope.clone();
                inner.push(vec![(name.clone(), Ref::Local(0), ty)]);
                complete &= collect_owner_scopes(body, &inner, shapes, scopes, visits);
            }
            Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                complete &= collect_owner_scopes(body, scope, shapes, scopes, visits);
            }
            Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
    complete
}

/// A host command's name and arguments (`name(args)` in an action body).
pub(super) fn check_command(
    name: &str,
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    component: &str,
    span: Span,
) -> Result<(), TypeError> {
    // Expansion made this command from a `forget` it accepted.
    if name == contract_syntax::inline::forget::FORGET {
        return Ok(());
    }
    if !HOST_COMMANDS.contains(&name) {
        // A name some component declares as an action is told where it is
        // (LLP 1089 D10): this component's own and its action props and
        // injects are calls, which never reach here.
        let message = match shapes.actions.get(name) {
            Some(owner) if owner != component => format!(
                "`{name}` is an action of `{owner}`, not in `{component}`'s scope; pass it as an `action` prop or `provide` it"
            ),
            None if matches!(name, "setAppBadge" | "clearAppBadge") => format!(
                "`{name}` is an operation of a package; add `use {name} from \"@exact/notifications\"`"
            ),
            None if matches!(name, "showNotification" | "closeNotification") => format!(
                "`{name}` is not a built-in host command; Exact's `@exact/notifications` package provides `scheduleLocal`, `subscribePush`, and `unsubscribePush` (`modules/registry/declarations/notifications.json`)"
            ),
            _ => format!(
                "`{name}` is not a host command; the hosts answer {}; add a module's operation to its `use` line",
                HOST_COMMANDS.join(", ")
            ),
        };
        return crate::err_dependent(name == "?", "type-unknown-command", message, span);
    }
    if super::frame_commands::is(name) {
        return super::frame_commands::command_args(name, args, scope, shapes, span);
    }
    if name == "copyImage"
        && !matches!(args, [Expr::Str(id, _)] if id.starts_with('#') && id.len() > 1)
    {
        return err(
            "type-argument",
            r##"Use one literal element reference such as `copyImage("#chart")` for a view with `id="chart"`"##,
            span,
        );
    }
    if name == "copyText" && args.len() != 1 {
        return err("type-arity", "`copyText(value)` takes one argument", span);
    }
    if name == "motion" {
        let fits = match args {
            [Expr::NamedArg(option, value, _)] => {
                option == "transition" && matches!(&**value, Expr::Str(s, _) if s == "none")
            }
            [Expr::NamedArg(..), _] => false,
            [id, Expr::NamedArg(option, action, at)] if option == "then" => {
                commands::then_option("type-motion", action, *at, scope, shapes)?;
                infer(id, scope, shapes)?.is_string()
            }
            _ => false,
        };
        if fits {
            return Ok(());
        }
        return err(
            "type-motion",
            "`motion` has two forms: `motion(transition=\"none\")` shows the changes of this action at once, and `motion(\"card\", then=advance)` runs `action advance` when the element with that `id` has finished the motion that this action starts",
            span,
        );
    }
    if name == "relaunch" && !args.is_empty() {
        return err("type-relaunch", "`relaunch()` takes no arguments", span);
    }
    if name == "preventDefault" && !args.is_empty() {
        return err(
            "type-prevent-default",
            "`preventDefault()` takes no arguments: it prevents the default action of the event that ran this action (a key's, a wheel's scroll, a `beforeunload`'s close)",
            span,
        );
    }
    if matches!(name, "showPopover" | "hidePopover" | "togglePopover") {
        return super::selection::popover_args(name, args, scope, shapes, span);
    }
    if name == "exitFullscreen" && !args.is_empty() {
        return err(
            "type-exit-fullscreen",
            "`exitFullscreen()` takes no arguments: the page or window leaves full screen",
            span,
        );
    }
    if matches!(name, "setWindowAlwaysOnTop" | "setWindowIgnoreMouseEvents") {
        if matches!(args, [flag] if infer(flag, scope, shapes)? == Ty::Bool) {
            return Ok(());
        }
        return err(
            "type-argument",
            format!("`{name}(flag)` takes one boolean"),
            span,
        );
    }
    if name == "setWindowOpacity" {
        if (1..=2).contains(&args.len()) {
            let mut valid = true;
            for (index, arg) in args.iter().enumerate() {
                valid &= match arg {
                    Expr::Number(n, _) => *n >= 0.0 && (index == 1 || *n <= 1.0),
                    Expr::Unary(UnOp::Neg, inner, _) if matches!(**inner, Expr::Number(..)) => {
                        matches!(**inner, Expr::Number(0.0, _))
                    }
                    _ => infer(arg, scope, shapes)? == Ty::Number,
                };
            }
            if valid {
                return Ok(());
            }
        }
        return err(
            "type-window-opacity",
            "`setWindowOpacity(opacity[, durationMs])` takes an opacity from 0 to 1 and an optional nonnegative duration in milliseconds",
            span,
        );
    }
    if name == "openWindow" {
        return super::routes::check_open_window(args, scope, shapes, span);
    }
    if matches!(name, "showPane" | "hidePane") {
        let [route] = args else {
            return err(
                "type-argument",
                format!(
                    "{name} takes the literal name of a declared split, as in {name}(\"home\")"
                ),
                span,
            );
        };
        return super::calls::split_name(route, name, shapes);
    }
    if name == "cancelClose" && !args.is_empty() {
        return err(
            "type-close",
            "`cancelClose()` takes no arguments. It declines a pending quit.",
            span,
        );
    }
    if name == "hideWindow" && !args.is_empty() {
        return err(
            "type-hide-window",
            "`hideWindow()` takes no arguments: the session's window is put away and the app keeps running, as when the person closes it under `keepRunning`; bare `focus()` shows it again",
            span,
        );
    }
    if name == "close" && args.len() > 1 {
        return err(
            "type-close",
            "`close()` closes the window this session shows, without asking its `beforeunload` again; `close(id)` closes the dialog with that `id`, or on iOS the search of a header whose field has it; nothing else",
            span,
        );
    }
    if name == "stopPropagation" && !args.is_empty() {
        return err(
            "type-stop-propagation",
            "`stopPropagation()` takes no arguments: it stops the event that ran this action (a key, focus, the pointer's down or up, a wheel) at this handler, so no ancestor's handler hears it",
            span,
        );
    }
    if name == "share" {
        return share_args(args, scope, shapes, span);
    }
    if name == "showFile" {
        return show_file_args(args, scope, shapes, span);
    }
    if name == "saveFile" {
        return save_file_args(args, scope, shapes, span);
    }
    if name == "requestPermission" {
        return permission::args(args, scope, shapes, span);
    }
    if name == "restartSession" {
        if let [Expr::Call(function, params, at)] = args {
            if function == "path" && !shapes.fns.contains_key(function) {
                return crate::routes::check_path(params, *at, scope, shapes);
            }
        }
        return err(
            "type-restart-session",
            "Give restartSession a local route, such as restartSession(path(\"login\"))",
            span,
        );
    }
    if matches!(name, "openURL" | "canOpenURL") {
        return open_url::args(name, args, scope, shapes, span);
    }
    if name.starts_with("show") && name.ends_with("Picker") && name != "showPicker" {
        return picker_args(name, args, scope, shapes, span);
    }
    if name == "flashScrollIndicators" {
        if let [id] = args {
            if infer(id, scope, shapes)?.is_string() {
                return Ok(());
            }
        }
        return err(
            "type-argument",
            r#"`flashScrollIndicators("details")` takes one scroll view id as a string"#,
            span,
        );
    }
    if name == "scrollIntoView" {
        return into_view_args(args, scope, shapes, span);
    }
    // `Element.scrollBy(x, y)` by the element's `id`: pixels, as the web's
    // (in a terminal a row is 16, a column 8). Without an `id` it is `window.scrollBy(x, y)`.
    if name == "scrollBy" {
        const USAGE: &str =
            "`scrollBy(\"element-id\", x, y)`, or `scrollBy(x, y)` for the page, pixels to move by";
        let ok = match args {
            [x, y] => {
                infer(x, scope, shapes)? == Ty::Number && infer(y, scope, shapes)? == Ty::Number
            }
            [id, x, y] => {
                infer(id, scope, shapes)?.is_string()
                    && infer(x, scope, shapes)? == Ty::Number
                    && infer(y, scope, shapes)? == Ty::Number
            }
            _ => false,
        };
        if !ok {
            return err(
                "type-scroll-by",
                format!("{USAGE}: an `id` string if a box scrolls, and two numbers"),
                span,
            );
        }
        return Ok(());
    }
    if [
        "fastSeek",
        "load",
        "requestFullscreen",
        "requestPictureInPicture",
        "exitPictureInPicture",
    ]
    .contains(&name)
    {
        return super::media::command_args(name, args, scope, shapes, span);
    }
    if name == "removeAllRanges" && !args.is_empty() {
        return err(
            "type-remove-all-ranges",
            "`removeAllRanges()` takes no arguments",
            span,
        );
    }
    if name == "setSelectionRange" {
        return crate::selection::selection_range_args(args, scope, shapes, span);
    }
    if name == "setRangeText" {
        return crate::selection::range_text_args(args, scope, shapes, span);
    }
    if name == "setRootFontSize" {
        return root_font_size_args(args, scope, shapes, span);
    }
    if name == "setLocale" {
        return super::strings::set_locale_args(args, scope, shapes, span);
    }
    // @ref LLP 1021 §5.3.1 — one factor, CSS px per device-independent
    // pixel: 1 is Actual Size.
    if name == "setPageZoom" {
        let fits = match args {
            [Expr::Number(n, _)] => *n > 0.0,
            [arg] => matches!(infer(arg, scope, shapes)?, Ty::Number),
            _ => false,
        };
        if fits {
            return Ok(());
        }
        return err(
            "type-page-zoom",
            "`setPageZoom(factor)` takes the page zoom as a number above 0: `setPageZoom(1.25)` is 125%, `setPageZoom(1)` Actual Size",
            span,
        );
    }
    // @ref LLP 1121 D5 — an axis and its value; lowering checks literal
    // ones against the design's axes.
    if name == "setMode" {
        let [axis, value] = args else {
            return err("type-set-mode", "`setMode(axis, value)` takes an axis of the app's design and one of its values: `setMode(\"dark-style\", \"dim\")`", span);
        };
        for a in [axis, value] {
            if !infer(a, scope, shapes)?.is_string() {
                return err(
                    "type-set-mode",
                    "`setMode(axis, value)` takes two strings: `setMode(\"dark-style\", \"dim\")`",
                    a.span(),
                );
            }
        }
        return Ok(());
    }
    if matches!(
        name,
        "playSound" | "playSounds" | "stopSounds" | "setSounds" | "haptic"
    ) {
        return sounds::args(name, args, scope, shapes, span);
    }
    if matches!(name, "requestMIDIAccess" | "sendMIDI") {
        return midi::args(name, args, scope, shapes, span);
    }
    if name.starts_with("observe") {
        return observe::args(name, args, scope, shapes, span);
    }
    if name == "postMessage" {
        // The web's argument order, `postMessage(message, target)`: the target
        // is a surface name or the id of an iframe.
        const USAGE: &str = "`postMessage(text, \"world\")`";
        let [text, surface] = args else {
            return err(
                "type-post-message",
                format!("{USAGE}: the message, then a canvas surface name or iframe id"),
                span,
            );
        };
        if !infer(text, scope, shapes)?.is_string() {
            return err(
                "type-post-message",
                format!("the message is a string: {USAGE}"),
                text.span(),
            );
        }
        if !infer(surface, scope, shapes)?.is_string() {
            return err(
                "type-post-message",
                format!("the target is a string naming a canvas surface or iframe id: {USAGE}"),
                surface.span(),
            );
        }
        return Ok(());
    }
    for arg in args {
        infer(arg, scope, shapes)?;
    }
    Ok(())
}

#[inline(never)]
fn check_view_element(
    tag: &str,
    positional: &[Expr],
    attrs: &[Attr],
    instance: u32,
    scope: &Scope,
    shapes: &Shapes,
    sink: &mut Sink,
) {
    for p in positional {
        if !contract_syntax::is_positional_keyword(tag, p) {
            sink.keep(infer(p, scope, shapes));
        }
    }
    let dates = contract_syntax::payload_control(tag, attrs) == Some("date multiple");
    for a in attrs {
        if dates && a.name == "value" {
            sink.keep_unit(check_days(&a.value, scope, shapes));
        } else if a.name == "surface" {
            match check_surface(a, scope, shapes) {
                Ok(checked) => sink.surface_arguments(instance, a.span, checked),
                Err(error) => sink.push(error),
            }
        } else {
            sink.keep_unit(check_attr(a, scope, shapes));
        }
    }
}

/// Normalization joins the days of a date input with `multiple`. The author wrote the list.
fn check_days(value: &Expr, scope: &Scope, shapes: &Shapes) -> Result<(), TypeError> {
    let days = match value {
        Expr::Call(_, args, _) => &args[0],
        other => other,
    };
    let given = infer(days, scope, shapes)?;
    if accepts_expr(&Ty::List(Box::new(Ty::String)), days, &given, scope, shapes) {
        return Ok(());
    }
    err(
        "type-argument",
        format!("`value` of a date input with `multiple` is a `string[]` of days, given `{given}`"),
        days.span(),
    )
}

#[inline(never)]
fn check_view_cond(cond: &Expr, scope: &Scope, shapes: &Shapes, sink: &mut Sink) {
    match infer(cond, scope, shapes) {
        Ok(Ty::Bool) => {}
        Ok(t) => sink.push(
            TypeError::new("type-condition", "`if` needs a bool".into(), cond.span())
                .dependent_if(matches!(t, crate::Ty::Unknown)),
        ),
        Err(e) => sink.push(e),
    }
}

/// Check a view, recording each attribute's refusal and moving on. A
/// region whose subject does not type has no scope for its body, which is
/// then left to the next run.
pub(super) fn check_view(nodes: &[Node], scope: &Scope, shapes: &Shapes, sink: &mut Sink) {
    if !sink.visits.first(nodes, scope) {
        return;
    }
    #[cfg(test)]
    {
        sink.view_nodes += nodes.len();
    }
    for n in nodes {
        match n {
            Node::Children { .. } => {}
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                instance,
                span,
                ..
            } => {
                check_view_element(tag, positional, attrs, *instance, scope, shapes, sink);
                if tag == "list" {
                    check_rotor_key(attrs, children, scope, shapes, sink);
                }
                match tag.as_str() {
                    "select" => crate::ids::check_select(attrs, children, scope, shapes, sink),
                    "option" => {
                        sink.keep_unit(crate::ids::check_option(attrs, *span, scope, shapes));
                        check_view(children, scope, shapes, sink);
                    }
                    _ => check_view(children, scope, shapes, sink),
                }
            }
            Node::Use { args, children, .. } => {
                check_view(children, scope, shapes, sink);
                for a in args {
                    sink.keep(infer(&a.value, scope, shapes));
                }
            }
            Node::When {
                cond,
                then,
                otherwise,
                ..
            } => {
                check_view_cond(cond, scope, shapes, sink);
                check_view(then, scope, shapes, sink);
                check_view(otherwise, scope, shapes, sink);
            }
            Node::Each {
                var,
                index,
                list,
                key,
                body,
                ..
            } => super::match_arms::check_view_each(
                var,
                index.as_deref(),
                list,
                key,
                body,
                scope,
                shapes,
                sink,
            ),
            Node::Match {
                subject,
                some,
                none,
                ..
            } => {
                let (some_scope, none_scope) = super::match_arms::prepare_view_option_match(
                    subject, &some.0, scope, shapes, sink,
                );
                if let Some(inner) = some_scope {
                    check_view(&some.1, &inner, shapes, sink);
                }
                check_view(none, &none_scope, shapes, sink);
            }
            Node::MatchArms {
                subject,
                outcome,
                arms,
                span,
                ..
            } => super::match_arms::check_view_match(
                subject,
                outcome.as_deref(),
                arms,
                *span,
                scope,
                shapes,
                sink,
            ),
            Node::Let {
                name,
                value,
                body,
                span,
            } => super::match_arms::check_view_let(name, value, body, *span, scope, shapes, sink),
            Node::WithStyle { attrs, body, .. } => {
                super::match_arms::check_view_with_style(attrs, body, scope, shapes, sink)
            }
            Node::Section {
                attrs, when, body, ..
            } => super::match_arms::check_view_section(
                attrs,
                when.as_ref(),
                body,
                scope,
                shapes,
                sink,
            ),
            Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
}

/// The surface name belongs to the drawer; only its arguments are expressions.
fn check_surface(a: &Attr, scope: &Scope, shapes: &Shapes) -> Result<Vec<Ty>, TypeError> {
    let mut checked = Vec::new();
    if let Expr::Call(_, args, _) = &a.value {
        let named = args.iter().any(|arg| matches!(arg, Expr::NamedArg(..)));
        let mut names = std::collections::BTreeSet::new();
        for arg in args {
            let value = match arg {
                Expr::NamedArg(name, value, span) => {
                    if !names.insert(name) {
                        return err(
                            "type-surface-argument",
                            format!("duplicate surface argument `{name}`"),
                            *span,
                        );
                    }
                    value.as_ref()
                }
                _ if named => {
                    return err(
                        "type-surface-argument",
                        format!(
                            "use either named or positional surface arguments (`{}` is named)",
                            args.iter()
                                .find_map(|arg| match arg {
                                    Expr::NamedArg(name, _, _) => Some(name),
                                    _ => None,
                                })
                                .unwrap()
                        ),
                        arg.span(),
                    )
                }
                _ => arg,
            };
            checked.push(match surface_color(value, shapes) {
                Some(text) => text.map(|_| Ty::String)?,
                None => infer(value, scope, shapes)?,
            });
        }
    }
    Ok(checked)
}

/// The text of `color("…")` as an argument of a surface (LLP 1009 D3). An app's own `fn color`
/// keeps its meaning.
pub fn surface_color<'a>(
    value: &'a Expr,
    shapes: &Shapes,
) -> Option<Result<(&'a str, Span), TypeError>> {
    match value {
        Expr::Call(name, args, span) if name == "color" && !shapes.fns.contains_key(name) => {
            Some(match args.as_slice() {
                [Expr::Str(text, span)] => Ok((text, *span)),
                _ => err(
                    "type-surface-argument",
                    "`color(…)` takes one literal, as in `color(\"board.dot\")`. To choose while the app runs, pass each colour and a value that says which one to draw",
                    *span,
                ),
            })
        }
        _ => None,
    }
}

const ROTOR_KEYS: &str =
    "Give `-exact-rotor` a list of strings in `keys` and use a stable string key for each row.";

// The virtualized rotor is on the list. Its key expression belongs to the loop.
fn check_rotor_key(
    attrs: &[Attr],
    children: &[Node],
    scope: &Scope,
    shapes: &Shapes,
    sink: &mut Sink,
) {
    let Some(rotor) = attrs.iter().find(|a| {
        a.name == "-exact-rotor" && matches!(&a.value, Expr::Call(op, ..) if op == "Rotor")
    }) else {
        return;
    };
    let [Node::Each {
        var,
        index,
        list,
        key,
        ..
    }] = children
    else {
        return;
    };
    let Ok(rows) = infer(list, scope, shapes) else {
        return;
    };
    let mut inner = scope.clone();
    inner.push_each_of(var, index.as_deref(), rows);
    if infer(key, &inner, shapes).is_ok_and(|ty| !ty.is_string()) {
        sink.push(TypeError::new(
            "type-argument",
            ROTOR_KEYS.into(),
            rotor.span,
        ));
    }
}

/// One element attribute's value.
pub(super) fn check_attr(a: &Attr, scope: &Scope, shapes: &Shapes) -> Result<(), TypeError> {
    if a.name == "-exact-rotor" {
        // Mounted rows test includes(keys, key). A window carries the keys on the list.
        let keys = match &a.value {
            Expr::Call(op, args, _) if !a.written && op == "Rotor" => args.get(1),
            Expr::Ternary(test, ..) if !a.written => match test.as_ref() {
                Expr::Call(op, args, _)
                    if op == "includes"
                        && args.len() == 2
                        && infer(&args[1], scope, shapes)?.is_string() =>
                {
                    args.first()
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(keys) = keys {
            let ty = infer(keys, scope, shapes)?;
            if accepts_expr(&Ty::List(Box::new(Ty::String)), keys, &ty, scope, shapes) {
                return Ok(());
            }
        }
        return err("type-argument", ROTOR_KEYS, a.span);
    }
    if matches!(a.name.as_str(), "swipeLeading" | "swipeTrailing")
        && matches!(&a.value, Expr::Call(name, ..) if name == "SwipeActions")
    {
        return Ok(());
    }
    if let ("dataTransfer", Expr::Call(name, args, _)) = (a.name.as_str(), &a.value) {
        if name == "DataTransfer" {
            for field in args {
                if let Expr::NamedArg(_, value, _) = field {
                    infer(value, scope, shapes)?;
                }
            }
            return Ok(());
        }
    }
    if a.name == "class" {
        if let Err(error) = class::validate(&a.value) {
            let id = match error {
                class::ClassError::Invalid(_) => "type-class-name",
                class::ClassError::TooManyLeaves(..) => "type-class-limit",
            };
            return err(id, error.message(), error.span());
        }
        let mut conds = Vec::new();
        class::for_each_cond(&a.value, &mut |cond| conds.push(cond));
        for cond in conds {
            condition(cond, scope, shapes)?;
        }
        return Ok(());
    }
    // A hint can mix lengths and numbers without setting an editor style row.
    if a.name == "::placeholder font-size" || shapes.style_attr.is_some_and(|style| style(&a.name))
    {
        return style_value(&a.value, scope, shapes).map(|_| ());
    }
    // @ref LLP 1053.000.000.000 D1 — `glassGroup` alone may put the literal
    // `"auto"` beside numbers in a choice; lowering rewrites it to `-1`.
    if a.name == "glassGroup" {
        return glass_group_value(&a.value, scope, shapes).map(|_| ());
    }
    if super::component::handler_attr(&a.name) {
        let (action, switch) = contract_syntax::switched_handler(&a.name, &a.value);
        if let Some(switch) = switch {
            condition(switch.condition, scope, shapes)?;
        }
        let checked = handler_action(&a.name, action, scope, shapes)
            .unwrap_or_else(|| infer(action, scope, shapes).map(|_| ()));
        return checked.map_err(|error| only_a_pan_takes_none(a, error));
    }
    infer(&a.value, scope, shapes).map(|_| ())
}

/// `press=(off ? none : tap)`, which only `pan=` can have (LLP 1215.003 D1).
fn only_a_pan_takes_none(a: &Attr, mut error: TypeError) -> TypeError {
    if let (true, Expr::Ternary(_, yes, no, _)) = (a.name != "pan", &a.value) {
        let none = |e: &Expr| matches!(e, Expr::None(_));
        if error.id == "type-branches" && error.span == a.value.span() && none(yes) != none(no) {
            error.message = format!(
                "Only `pan=` takes `none`. Write one action that checks the condition, and name it in `{}=`",
                a.name
            );
        }
    }
    error
}

fn condition(cond: &Expr, scope: &Scope, shapes: &Shapes) -> Result<(), TypeError> {
    let tc = infer(cond, scope, shapes)?;
    if tc != Ty::Bool {
        return crate::err_for_type(
            &tc,
            "type-condition",
            format!("a condition must be a bool, given `{tc}`"),
            cond.span(),
        );
    }
    Ok(())
}

/// A handler's value where `infer` would read it as something else. A
/// handler names an action of its own component or an action prop, as
/// lowering binds it (and analyze's `check_handler` holds it to): a call
/// is the action's even where an app `fn` shares the name, which a call in
/// an expression reaches first; a name that is only a `fn`, or another
/// component's action, is refused as a handler's, not typed as the fn or
/// left to the roster's refusal. `None` leaves the value to `infer`.
fn handler_action(
    attr: &str,
    value: &Expr,
    scope: &Scope,
    shapes: &Shapes,
) -> Option<Result<(), TypeError>> {
    let (name, args, span) = match value {
        Expr::Ident(n, span) => (n, &[][..], *span),
        Expr::Call(n, args, span) => (n, args.as_slice(), *span),
        _ => return None,
    };
    match scope.lookup(name) {
        Some((target @ (Ref::Action(_) | Ref::Prop(_)), Ty::Action(params))) => {
            // A call with any count of arguments, `pick()` too: `infer`
            // would type it as the fn.
            if matches!(value, Expr::Call(..)) && shapes.fns.contains_key(name) {
                let checked = super::component::action_call(
                    name,
                    target,
                    params.as_deref(),
                    args,
                    span,
                    scope,
                    shapes,
                );
                return Some(checked.map(|_| ()));
            }
            None
        }
        Some(_) => None,
        None => {
            let names =
                format!("`{attr}=` names an action of its own component or an `action` prop");
            let message = match shapes.actions.get(name) {
                Some(owner) => format!(
                    "`{name}` is an action of `{owner}`, not in `{}`'s scope: {names}; pass it as one (`{name}: action` under `props`, `{name}={name}` at the use) or `provide` it",
                    scope.component()
                ),
                None if shapes.fns.contains_key(name) => {
                    format!("`{name}` is a `fn`, not an action: {names}")
                }
                None => return None,
            };
            Some(err("type-handler-action", message, span))
        }
    }
}

#[path = "checks/values.rs"]
mod values;
use values::glass_group_value;
pub use values::style_value;

#[cfg(test)]
#[path = "checks/list_maximum_tests.rs"]
mod list_maximum_tests;

pub(crate) fn option_field_error(
    opt_ty: &Ty,
    inner: &Ty,
    field: &str,
    shapes: &Shapes,
    span: Span,
) -> TypeError {
    let fix = match inner {
        Ty::Record(shape) if shapes.field(shape, field).is_some() => format!(
            "; read it with `<expr>?.{field}`, which gives an option, or unwrap the optional value first with `match <expr>:` / `case some(v): v.{field}` / `case none:` (or `match` on a mutation reply)"
        ),
        _ => String::new(),
    };
    TypeError::new(
        "type-not-a-record",
        format!("`{opt_ty}` has no fields{fix}"),
        span,
    )
}

pub(crate) fn option_compare_error(ta: &Ty, tb: &Ty, span: Span) -> TypeError {
    let hint = match (ta, tb) {
        (Ty::Option(inner), other) if inner.unify(other).is_some() => {
            "; compare as options (`opt == some(val)`) or handle absence explicitly with `match opt:` / `case some(v): ...` / `case none: ...`"
        }
        (other, Ty::Option(inner)) if inner.unify(other).is_some() => {
            "; compare as options (`some(val) == opt`) or handle absence explicitly with `match opt:` / `case some(v): ...` / `case none: ...`"
        }
        _ => "",
    };
    TypeError::new(
        "type-operand",
        format!("cannot compare `{ta}` with `{tb}`{hint}"),
        span,
    )
}
