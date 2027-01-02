//! Post-merge normalization for Contract vNext constructs (`LLP 1218.000`, `LLP 1223.001`).
//!
//! Runs once on the merged program (after multi-file `sources.rs` + `scope::rescope`,
//! or at the end of single-file `parse()`):
//! - Orders each component's states after the states their initializers read.
//! - Reorders explicit `app Root uses [...]` to `file.components[0]`.
//! - Resolves inferred `resource`/`mutation` shapes (`TypeExpr::Infer`) from `source_shapes`.
//! - Resolves shorthand string-vocabulary `enum Sort = *"a" | "b"` across all files.
//! - Resolves `style Child = Base with` inheritance (including `media`) across `file.styles`.
//! - Expands local `fragment` calls before checking which styles are applied.
//! - Binds applied media queries to a shared root viewport and folds rows in source order.
//! - Splits a resource with a second source into two requests and their value.
//! - Replaces `style: sizing?` props, and the styles that calls pass for them, by numbers.
//! - Expands `style=[...]`, `list` `@section`s (`@grid`/`@empty`/`@sticky`/`@rows`),
//!   validates `with style(...)` inherited properties (leaving `Node::WithStyle` for post-inlining lowering),
//!   drops `Node::Empty`, and performs lexically hygienic `Outcome` rewriting + gated `when` hoisting.
//!
//! `chrome`, `a11y-merge=true`, `Node::Let`, `Node::WithStyle`, and `Node::MatchArms` stay
//! first-class through `inline::expand` and lower cleanly in `contract/lower`.

use crate::ast::vnext::{FragmentDecl, VNextSyntax, STYLE_LIST_ATTR};
use crate::ast::{
    Action, Attr, Component, Expr, Field, File, MutationDecl, Node, Param, ResourceDecl, ShapeDecl,
    Stmt, StyleDecl, TypeExpr, NOOP,
};
use crate::parser::SyntaxError;
use crate::Nodes;
use std::collections::{BTreeMap, BTreeSet};

mod bind;
pub(crate) mod fallback;
mod outcome;
mod root;
pub(crate) mod sizing;
mod view;
use bind::{desugar_binds, ComponentPairs};
pub(crate) use outcome::hoist_gate;
use outcome::rewrite_component_outcomes;
pub(crate) use root::root_first;
use view::normalize_view_nodes;
pub use view::{STYLE_PROPS, STYLE_SHORTHANDS};

/// Name prefix of a dialog's generated close action, preserved when a component is inlined.
pub const BOUND_DIALOG_CLOSE: &str = "@__dialog_close_";
/// Name prefix of the generated action that an assignment to a bound item calls.
pub const BOUND_DIALOG_SET: &str = "@__present_";
/// Name prefix of the state that holds the `value` of the button that closes a dialog, and of the
/// action that stores it.
pub const BOUND_DIALOG_VALUE: &str = "@__dialog_value_";
/// Synthesized root viewport resource that `@media` rows read (`LLP 1223.001` D2).
pub const EXACT_RM_RESOURCE: &str = "@exact_rm";
/// Synthesized shape for `@exact_rm`, with the fields its rows read (`LLP 1223.001` D2).
pub const EXACT_RM_SHAPE: &str = "@ExactRM";

/// Begins the name of the prop that carries a computed size from a call's style.
pub const COMPUTED_SIZE: &str = "@size:";

/// Marks a guarded width row until its owner's base rows are known.
pub(crate) const WIDTH_PREFIX: &str = "@width ";

/// Normalize all Contract vNext constructs on the merged program in place (`LLP 1223.001` D1).
pub fn normalize_merged(file: &mut File) -> Result<(), SyntaxError> {
    normalize(file, true, true)
}

/// [`normalize_merged`] for a tool that names the declarations as they are written: a resource
/// with a second source stays one resource.
pub fn normalize_authored(file: &mut File) -> Result<(), SyntaxError> {
    normalize(file, true, false)
}

/// Normalize a program that `select_platform` made. An arm that was left out can hold the element
/// of a `localId`.
pub fn normalize_selected(file: &mut File) -> Result<(), SyntaxError> {
    normalize(file, false, true)
}

fn normalize(file: &mut File, whole: bool, split: bool) -> Result<(), SyntaxError> {
    root_first(file)?;
    crate::stores::lift(file)?;
    // While each request still has its own `when`.
    crate::inline::visit_visible::declare(file);
    normalize_syntax(file, whole, split)?;
    if split {
        bind::task_callbacks(file);
    }
    Ok(())
}

/// A default shows the child's view without creating a visit. Resolve it
/// before checking the component and projecting the outlet on each host.
fn resolve_split_defaults(file: &mut File) -> Result<(), SyntaxError> {
    let (Some(routes), Some(root)) = (&file.routes, file.components.first()) else {
        return Ok(());
    };
    let mut defaults = Vec::new();
    for (parent, row) in routes.rows.iter().enumerate() {
        let Some(index) = row.fields.iter().position(|f| f.name == "default") else {
            continue;
        };
        let field = &row.fields[index];
        let refuse = |reason: &str| SyntaxError {
            id: "route-split-field",
            message: format!("`default=` on route `{}` {reason}", row.name),
            span: field.span,
        };
        if !row.split || !crate::inline::routes::has_outlet(&root.view) {
            return Err(refuse(
                "requires a split with an `outlet`. Add both or remove the field.",
            ));
        }
        if row.fields.iter().any(|f| f.name == "empty") {
            return Err(refuse(
                "already supplies the detail. Remove `empty=` or `default=`.",
            ));
        }
        let invalid = || {
            refuse("must name a direct child page with a component. Choose a page without parameters, a guard, a split or a presentation.")
        };
        let Expr::Ident(name, _) = &field.value else {
            return Err(invalid());
        };
        let mut matches = routes.rows.iter().filter(|r| {
            // A fragment prefixes the local name with the route it mounts under.
            r.parent == Some(parent)
                && (r.name == *name
                    || r.mount.is_some()
                        && r.name
                            .rsplit_once('.')
                            .is_some_and(|(_, local)| local == name))
        });
        let child = matches.next().ok_or_else(invalid)?;
        if matches.next().is_some() {
            return Err(refuse(
                "matches more than one child. Give the default page a unique name.",
            ));
        }
        let component = child.component.as_ref().ok_or_else(invalid)?;
        if child.split
            || child.guard.is_some()
            || child.presentation.is_some()
            || child.pattern.split('/').any(|part| part.starts_with(':'))
            || !child.query_params.is_empty()
        {
            return Err(invalid());
        }
        if crate::inline::routes::providing_parent(file, routes, child).is_some() {
            return Err(refuse("needs a view that can mount without its parent page. Provide shared values from the app root."));
        }
        defaults.push((parent, index, component.clone()));
    }
    for (parent, index, component) in defaults {
        let field = &mut file.routes.as_mut().unwrap().rows[parent].fields[index];
        field.written = false;
        field.name = "empty".into();
        field.value = Expr::Ident(component, field.span);
    }
    Ok(())
}

fn normalize_syntax(file: &mut File, whole: bool, split: bool) -> Result<(), SyntaxError> {
    let stores = file.components.iter().any(|c| c.stores.declared);
    file.components
        .iter_mut()
        .for_each(crate::dependencies::order_states);
    let has_vnext = stores
        || file.names.vnext.is_some()
        || file.styles.iter().any(style_needs_normalization)
        || file.components.iter().any(component_needs_normalization);
    if !has_vnext {
        resolve_split_defaults(file)?;
        crate::inline::routes::normalize_stack_splits(file);
        return crate::scope::local_ids::expand(file, whole);
    }

    // 2. Record declared `source` shapes so `resource`/`mutation` can resolve `TypeExpr::Infer`.
    if !file.sources.is_empty() {
        let shapes: Vec<(String, TypeExpr)> = file
            .sources
            .iter()
            .map(|s| (s.name.clone(), s.shape.clone()))
            .collect();
        let vn = file.names.vnext_mut();
        for (name, ty) in shapes {
            vn.source_shapes.entry(name).or_insert(ty);
        }
    }

    // 3. Resolve shorthand `enum Sort = *"a" | "b"` aliases across all TypeExprs.
    let vocabs = file
        .names
        .vnext()
        .map(|v| v.enum_vocabs.clone())
        .unwrap_or_default();
    if !vocabs.is_empty() {
        resolve_enum_vocabs(file, &vocabs);
    }

    // 4. Resolve `style Child = Base with ...` inheritance across unified `file.styles`
    //    (including inherited media rows).
    resolve_style_inheritance(file)?;

    // Only invoked fragments can contribute styles or an outlet.
    expand_local_fragments(file)?;
    resolve_split_defaults(file)?;
    fold_media(file)?;

    let route_comps: BTreeSet<String> = file
        .routes
        .as_ref()
        .map(|r| {
            r.rows
                .iter()
                .filter_map(|row| row.component.clone())
                .collect()
        })
        .unwrap_or_default();
    let styles_map: BTreeMap<String, StyleDecl> = file
        .styles
        .iter()
        .map(|s| (s.name.clone(), s.clone()))
        .collect();
    sizing::apply(file, &styles_map)?;
    let empty = VNextSyntax::default();
    let vnext = file.names.vnext().unwrap_or(&empty);

    // Resolve the payload after module scoping and enum resolution, before any use is shared.
    let mut pairs = ComponentPairs::new();
    for c in &file.components {
        if let Some(pair) = &c.binding {
            let read = &c.props[pair.value];
            let write = &c.props[pair.edit];
            pairs.insert(
                c.name.clone(),
                (
                    read.name.clone(),
                    write.name.clone(),
                    read.ty.clone().expect("binding has a typed value prop"),
                ),
            );
        }
    }

    let operations = outcome::Operations::of(file);

    // 6. Normalize each component: `TypeExpr::Infer`,
    //    view normalization (`style=[...]`, `list` `@section`s, `with style` validation, `Empty`),
    //    pre-inlining `chrome` title/bar binding on single-root route components,
    //    gated resource `when` hoisting, and lexically hygienic `Outcome` lowering.
    let mut optional = BTreeSet::new();
    let declared = fallback::Declared {
        // Without a first source to copy, no resource is split.
        sources: if split { &file.sources } else { &[] },
        shapes: &file.shapes,
        fns: &file.fns,
    };
    let members = crate::stores::injected_members(&file.components);
    for (comp, members) in file.components.iter_mut().zip(members) {
        normalize_component(
            comp,
            members,
            (declared, &mut optional),
            vnext,
            &styles_map,
            &pairs,
            route_comps.contains(&comp.name),
            &operations,
        )?;
    }
    fallback::copy_sources(&mut file.sources, &optional);
    // While the stores are still among the components.
    crate::scope::fill_shape_field_defaults(file);
    if stores {
        crate::stores::settle(file)?;
    }

    declare_noops(file);
    crate::inline::routes::normalize_stack_splits(file);
    crate::scope::local_ids::expand(file, whole)
}

/// Replace each call of a component's own fragment by its body.
pub(crate) fn expand_local_fragments(file: &mut File) -> Result<(), SyntaxError> {
    if let Some(vnext) = file.names.vnext().filter(|v| !v.fragments.is_empty()) {
        for c in &mut file.components {
            let local_frags: BTreeMap<_, _> = vnext
                .fragments
                .iter()
                .filter(|((comp, _), _)| comp == &c.name)
                .map(|((_, name), decl)| (name.as_str(), decl))
                .collect();
            if !local_frags.is_empty() {
                c.view = expand_fragments(&c.view, &local_frags, &mut Vec::new())?;
            }
        }
    }
    Ok(())
}

/// `style=[...]`, whose name differs between an element and a call.
fn is_style_list(attr: &Attr) -> bool {
    attr.name == STYLE_LIST_ATTR || attr.name == "style"
}

fn style_needs_normalization(s: &StyleDecl) -> bool {
    s.base.is_some() || !s.params.is_empty() || !s.media.is_empty()
}

fn component_needs_normalization(c: &Component) -> bool {
    let has_vnext_node = Node::walk(&c.view).any(|n| match n {
        Node::Empty(_) | Node::WithStyle { .. } | Node::Section { .. } | Node::MatchArms { .. } => {
            true
        }
        Node::Element {
            tag,
            positional,
            attrs,
            ..
        } => {
            attrs.iter().any(|a| {
                a.name == STYLE_LIST_ATTR
                    || a.name == "-exact-rotor"
                    || a.name == "bind"
                    || (tag == "dialog" && a.name == "close")
                    || (tag == "input" && a.name == "multiple")
            }) || positional
                .iter()
                .any(|word| crate::ast::is_input_multiple(tag, word))
        }
        _ => false,
    });
    let has_vnext_stmt = c.actions.iter().any(|a| stmts_have_match_arms(&a.body));
    let has_infer = c
        .resources
        .iter()
        .any(|r| matches!(r.shape, TypeExpr::Infer(_)))
        || c.mutations
            .iter()
            .any(|m| matches!(m.shape, TypeExpr::Infer(_)));
    c.binding.is_some()
        || has_vnext_node
        || c.props.iter().any(sizing::is_sizing)
        || has_vnext_stmt
        || has_infer
        || !c.resources.is_empty()
        || !c.mutations.is_empty()
        || outcome::reads_input_status(c)
}

fn stmts_have_match_arms(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::MatchArms { .. } => true,
        Stmt::If {
            then, otherwise, ..
        } => stmts_have_match_arms(then) || stmts_have_match_arms(otherwise),
        Stmt::Match { some, none, .. } => {
            stmts_have_match_arms(&some.1) || stmts_have_match_arms(none)
        }
        Stmt::Call { body, .. } => stmts_have_match_arms(body),
        _ => false,
    })
}

fn resolve_enum_vocabs(file: &mut File, vocabs: &BTreeMap<String, crate::ast::vnext::EnumVocab>) {
    let rewrite = |ty: &mut TypeExpr| rewrite_type_vocabs(ty, vocabs);
    for s in &mut file.shapes {
        for f in &mut s.fields {
            rewrite(&mut f.ty);
        }
    }
    for e in &mut file.enums {
        for v in &mut e.variants {
            for f in &mut v.fields {
                rewrite(&mut f.ty);
            }
        }
    }
    for st in &mut file.styles {
        for p in &mut st.params {
            if let Some(t) = &mut p.ty {
                rewrite(t);
            }
        }
    }
    for f in &mut file.fns {
        for p in &mut f.params {
            if let Some(t) = &mut p.ty {
                rewrite(t);
            }
        }
        rewrite(&mut f.ret);
        rewrite_expr_vocabs(&mut f.body, vocabs);
    }
    for s in &mut file.sources {
        for p in &mut s.params {
            if let Some(t) = &mut p.ty {
                rewrite(t);
            }
        }
        rewrite(&mut s.shape);
    }
    for c in &mut file.components {
        for p in c.props.iter_mut().chain(&mut c.injects) {
            if let Some(t) = &mut p.ty {
                rewrite(t);
            }
        }
        for r in &mut c.resources {
            rewrite(&mut r.shape);
            if let Some(pages) = &mut r.pages {
                rewrite(&mut pages.cursor_ty);
                rewrite_expr_vocabs(&mut pages.next, vocabs);
            }
        }
        for m in &mut c.mutations {
            rewrite(&mut m.shape);
        }
        for a in &mut c.actions {
            for p in &mut a.params {
                if let Some(t) = &mut p.ty {
                    rewrite(t);
                }
            }
            rewrite_stmts_vocabs(&mut a.body, vocabs);
        }
        for st in &mut c.states {
            rewrite_expr_vocabs(&mut st.expr, vocabs);
        }
        for d in &mut c.derives {
            rewrite_expr_vocabs(&mut d.expr, vocabs);
        }
        rewrite_nodes_vocabs(&mut c.view, vocabs);
    }
    if let Some(vn) = file.names.vnext.as_deref_mut() {
        for ty in vn.source_shapes.values_mut() {
            rewrite(ty);
        }
        for d in &mut vn.data_decls {
            rewrite(&mut d.ty);
            if let Some(expr) = &mut d.inline_expr {
                rewrite_expr_vocabs(expr, vocabs);
            }
        }
        for f in vn.fragments.values_mut() {
            for p in &mut f.params {
                if let Some(t) = &mut p.ty {
                    rewrite(t);
                }
            }
            rewrite_nodes_vocabs(&mut f.body, vocabs);
        }
        for a in &mut vn.asserts {
            rewrite_expr_vocabs(&mut a.lhs, vocabs);
            if let Some(rhs) = &mut a.rhs {
                rewrite_expr_vocabs(rhs, vocabs);
            }
        }
        for p in &mut vn.previews {
            for b in &mut p.provides {
                rewrite_expr_vocabs(&mut b.expr, vocabs);
            }
            rewrite_nodes_vocabs(&mut p.body, vocabs);
        }
    }
}

fn rewrite_expr_vocabs(e: &mut Expr, vocabs: &BTreeMap<String, crate::ast::vnext::EnumVocab>) {
    if let Expr::Typed(_, ty, _) = e {
        rewrite_type_vocabs(ty, vocabs);
    }
    for child in e.operands_mut() {
        rewrite_expr_vocabs(child, vocabs);
    }
}

fn rewrite_stmts_vocabs(
    stmts: &mut [Stmt],
    vocabs: &BTreeMap<String, crate::ast::vnext::EnumVocab>,
) {
    for st in stmts {
        if let Stmt::Send { key: Some(key), .. } = st {
            rewrite_expr_vocabs(key, vocabs);
        }
        match st {
            Stmt::Assign { expr, .. } | Stmt::Let { expr, .. } => rewrite_expr_vocabs(expr, vocabs),
            Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                for a in args {
                    rewrite_expr_vocabs(a, vocabs);
                }
            }
            Stmt::Call { args, body, .. } => {
                for a in args {
                    rewrite_expr_vocabs(a, vocabs);
                }
                rewrite_stmts_vocabs(body, vocabs);
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                rewrite_expr_vocabs(cond, vocabs);
                rewrite_stmts_vocabs(then, vocabs);
                rewrite_stmts_vocabs(otherwise, vocabs);
            }
            Stmt::Match {
                subject,
                some,
                none,
                ..
            } => {
                rewrite_expr_vocabs(subject, vocabs);
                rewrite_stmts_vocabs(&mut some.1, vocabs);
                rewrite_stmts_vocabs(none, vocabs);
            }
            Stmt::MatchArms { subject, arms, .. } => {
                rewrite_expr_vocabs(subject, vocabs);
                for arm in arms {
                    rewrite_stmts_vocabs(&mut arm.body, vocabs);
                }
            }
            Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {}
        }
    }
}

fn rewrite_nodes_vocabs(
    nodes: &mut [Node],
    vocabs: &BTreeMap<String, crate::ast::vnext::EnumVocab>,
) {
    for n in nodes {
        match n {
            Node::Element {
                positional,
                attrs,
                children,
                ..
            } => {
                for p in positional {
                    rewrite_expr_vocabs(p, vocabs);
                }
                for a in attrs {
                    rewrite_expr_vocabs(&mut a.value, vocabs);
                }
                rewrite_nodes_vocabs(children, vocabs);
            }
            Node::Use { args, children, .. } => {
                for a in args {
                    rewrite_expr_vocabs(&mut a.value, vocabs);
                }
                rewrite_nodes_vocabs(children, vocabs);
            }
            Node::When {
                cond,
                then,
                otherwise,
                ..
            } => {
                rewrite_expr_vocabs(cond, vocabs);
                rewrite_nodes_vocabs(then, vocabs);
                rewrite_nodes_vocabs(otherwise, vocabs);
            }
            Node::Each {
                list, key, body, ..
            } => {
                rewrite_expr_vocabs(list, vocabs);
                rewrite_expr_vocabs(key, vocabs);
                rewrite_nodes_vocabs(body, vocabs);
            }
            Node::Match {
                subject,
                some,
                none,
                ..
            } => {
                rewrite_expr_vocabs(subject, vocabs);
                rewrite_nodes_vocabs(&mut some.1, vocabs);
                rewrite_nodes_vocabs(none, vocabs);
            }
            Node::MatchArms { subject, arms, .. } => {
                rewrite_expr_vocabs(subject, vocabs);
                for arm in arms {
                    rewrite_nodes_vocabs(&mut arm.body, vocabs);
                }
            }
            Node::Let { value, body, .. } => {
                rewrite_expr_vocabs(value, vocabs);
                rewrite_nodes_vocabs(body, vocabs);
            }
            Node::WithStyle { attrs, body, .. } => {
                for a in attrs {
                    rewrite_expr_vocabs(&mut a.value, vocabs);
                }
                rewrite_nodes_vocabs(body, vocabs);
            }
            Node::Section {
                attrs, when, body, ..
            } => {
                for a in attrs {
                    rewrite_expr_vocabs(&mut a.value, vocabs);
                }
                if let Some(w) = when {
                    rewrite_expr_vocabs(w, vocabs);
                }
                rewrite_nodes_vocabs(body, vocabs);
            }
            Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
}

fn rewrite_type_vocabs(ty: &mut TypeExpr, vocabs: &BTreeMap<String, crate::ast::vnext::EnumVocab>) {
    match ty {
        TypeExpr::Named(name, span) => {
            if let Some(v) = vocabs.get(name.as_str()) {
                *ty = TypeExpr::Enum(v.values.clone(), *span);
            }
        }
        TypeExpr::Option(inner, _)
        | TypeExpr::List(inner, _)
        | TypeExpr::BoundedList(inner, _, _) => rewrite_type_vocabs(inner, vocabs),
        TypeExpr::Action(Some(ps), _) => {
            for p in ps {
                rewrite_type_vocabs(p, vocabs);
            }
        }
        TypeExpr::Action(None, _) | TypeExpr::Enum(..) | TypeExpr::Id(..) | TypeExpr::Infer(_) => {}
    }
}

/// Resolve inherited base rows before applying the parent's and child's media queries.
fn resolve_style_inheritance(file: &mut File) -> Result<(), SyntaxError> {
    if !file.styles.iter().any(|s| s.base.is_some()) {
        return Ok(());
    }
    let map: BTreeMap<String, StyleDecl> = file
        .styles
        .iter()
        .map(|s| (s.name.clone(), s.clone()))
        .collect();
    let mut resolved: BTreeMap<String, StyleDecl> = BTreeMap::new();
    let mut depths: BTreeMap<String, usize> = BTreeMap::new();
    for s in &file.styles {
        if !resolved.contains_key(&s.name) {
            let mut stack = Vec::new();
            resolve_one_style(&s.name, &map, &mut resolved, &mut depths, &mut stack)?;
        }
    }
    for s in &mut file.styles {
        if let Some(r) = resolved.get(&s.name) {
            s.base = None;
            s.attrs = r.attrs.clone();
            s.media = r.media.clone();
        }
    }
    Ok(())
}

const MAX_STYLE_INHERITANCE_DEPTH: usize = 64;

fn resolve_one_style(
    name: &str,
    map: &BTreeMap<String, StyleDecl>,
    resolved: &mut BTreeMap<String, StyleDecl>,
    depths: &mut BTreeMap<String, usize>,
    stack: &mut Vec<String>,
) -> Result<usize, SyntaxError> {
    if let Some(&depth) = depths.get(name) {
        return Ok(depth);
    }
    let decl = map.get(name).expect("style exists").clone();
    let Some(base_name) = &decl.base else {
        resolved.insert(name.to_string(), decl);
        depths.insert(name.to_string(), 0);
        return Ok(0);
    };
    if stack.iter().any(|s| s == name) {
        return Err(SyntaxError {
            id: "syntax-style-cycle",
            message: format!("style `{name}` inherits from itself in a cycle"),
            span: decl.span,
        });
    }
    if stack.len() >= MAX_STYLE_INHERITANCE_DEPTH {
        return Err(SyntaxError {
            id: "syntax-style-depth",
            message: format!(
                "style `{name}` exceeds maximum inheritance depth ({MAX_STYLE_INHERITANCE_DEPTH})"
            ),
            span: decl.span,
        });
    }
    if !map.contains_key(base_name.as_str()) {
        return Err(SyntaxError {
            id: "syntax-unknown-style",
            message: format!("style `{name}` extends unknown style `{base_name}`"),
            span: decl.span,
        });
    }
    stack.push(name.to_string());
    let base_depth = resolve_one_style(base_name, map, resolved, depths, stack)?;
    stack.pop();
    let depth = base_depth + 1;
    if depth > MAX_STYLE_INHERITANCE_DEPTH {
        return Err(SyntaxError {
            id: "syntax-style-depth",
            message: format!(
                "style `{name}` exceeds maximum inheritance depth ({MAX_STYLE_INHERITANCE_DEPTH})"
            ),
            span: decl.span,
        });
    }
    let base_decl = resolved
        .get(base_name.as_str())
        .expect("base style resolved");
    if !base_decl.params.is_empty() {
        return Err(SyntaxError {
            id: "syntax-style-args",
            message: format!(
                "style `{name}` cannot extend parameterized style `{base_name}` with `with`"
            ),
            span: decl.span,
        });
    }
    let merged_attrs = merge_attrs(&base_decl.attrs, &decl.attrs);
    let merged_media = base_decl.media.iter().chain(&decl.media).cloned().collect();
    resolved.insert(
        name.to_string(),
        StyleDecl {
            base: None,
            attrs: merged_attrs,
            media: merged_media,
            ..decl
        },
    );
    depths.insert(name.to_string(), depth);
    Ok(depth)
}

/// Styles and components with element queries that the app draws.
fn media_uses(file: &File) -> (BTreeSet<String>, BTreeSet<String>) {
    fn from_expr(e: &Expr, out: &mut BTreeSet<String>) {
        match e {
            Expr::Ident(n, _) => {
                out.insert(n.clone());
            }
            Expr::Call(n, _, _) => {
                out.insert(n.clone());
            }
            Expr::List(xs, _) => {
                for x in xs {
                    from_expr(x, out);
                }
            }
            Expr::Ternary(_, yes, no, _) => {
                from_expr(yes, out);
                from_expr(no, out);
            }
            _ => {}
        }
    }
    let mut styles = BTreeSet::new();
    let mut elements = BTreeSet::new();
    let sized: BTreeSet<_> = sizing::sized_components(file).map(|c| &c.name).collect();
    reached(file, &mut |component, node| match node {
        Node::Use { name, args, .. } if sized.contains(name) => {
            for a in args.iter().filter(|a| is_style_list(a)) {
                from_expr(&a.value, &mut styles);
            }
        }
        Node::Element { attrs, .. } => {
            for a in attrs {
                if a.name == "class" || a.name == STYLE_LIST_ATTR {
                    from_expr(&a.value, &mut styles);
                } else if a.name.starts_with(WIDTH_PREFIX) {
                    elements.insert(component.to_owned());
                }
            }
        }
        _ => {}
    });
    (styles, elements)
}

/// Visit the nodes that the app draws, with the component of each, and name the components.
fn reached(file: &File, visit: &mut dyn FnMut(&str, &Node)) -> BTreeSet<String> {
    let Some(root) = file.components.first() else {
        return BTreeSet::new();
    };
    // Outlet expansion includes pending components only when a guard reads a resource.
    let expanded = crate::inline::routes::expand_outlets(file, &root.view);
    reached_from(file, expanded.as_deref().unwrap_or(&root.view), visit)
}

pub(crate) fn reached_from(
    file: &File,
    view: &[Node],
    visit: &mut dyn FnMut(&str, &Node),
) -> BTreeSet<String> {
    let root = &file.components[0];
    let mut worklist = vec![(&root.name, view)];
    let mut seen = BTreeSet::from([root.name.clone()]);
    while let Some((component, view)) = worklist.pop() {
        for node in Node::walk(view) {
            visit(component, node);
            if let Node::Use { name, .. } = node {
                if !seen.contains(name) {
                    seen.insert(name.clone());
                    worklist.extend(
                        file.components
                            .iter()
                            .find(|c| c.name == *name)
                            .map(|c| (&c.name, c.view.as_slice())),
                    );
                }
            }
        }
    }
    seen
}

/// Reuse a viewport only if it answers every query even when the app's gates are closed.
fn ensure_media_resource(file: &mut File, needed: &[(&str, &str)]) {
    let root = &file.components[0];
    for r in &root.resources {
        if r.source != "exactViewport" || !crate::inline::reads_device(r) {
            continue;
        }
        let TypeExpr::Named(shape, _) = &r.shape else {
            continue;
        };
        if file.shapes.iter().any(|s| {
            s.name == *shape
                && needed
                    .iter()
                    .all(|(n, _)| s.fields.iter().any(|f| f.name == *n))
        }) {
            file.names.vnext_mut().media_viewport = Some(r.name.clone());
            return;
        }
    }
    file.names.vnext_mut().media_viewport = Some(EXACT_RM_RESOURCE.into());
    let span = root.span;
    if !file.shapes.iter().any(|sh| sh.name == EXACT_RM_SHAPE) {
        file.shapes.push(ShapeDecl {
            name: EXACT_RM_SHAPE.into(),
            fields: needed
                .iter()
                .map(|&(name, ty)| Field {
                    name: name.into(),
                    ty: TypeExpr::Named(ty.into(), span),
                    span,
                })
                .collect(),
            span,
        });
    }
    let root = &mut file.components[0];
    if !root.resources.iter().any(|r| r.name == EXACT_RM_RESOURCE) {
        root.resources.push(ResourceDecl {
            name: EXACT_RM_RESOURCE.into(),
            source: "exactViewport".into(),
            args: Vec::new(),
            identity: None,
            shape: TypeExpr::Named(EXACT_RM_SHAPE.into(), span),
            placeholder: None,
            each: None,
            pages: None,
            transient: false,
            keep: false,
            gate: None,
            span,
        });
    }
}

/// Each later guard falls back to the value selected by preceding rows.
fn fold_media_rows(attrs: &mut Vec<Attr>, rows: Vec<Attr>) -> Result<(), SyntaxError> {
    fn fits(value: &Expr, remaining: usize) -> bool {
        remaining > 0 && value.operands().all(|e| fits(e, remaining - 1))
    }
    for mut row in rows {
        if row.name.starts_with(WIDTH_PREFIX) {
            row.name.drain(..WIDTH_PREFIX.len());
        }
        let folded = if let Some(existing) = attrs.iter_mut().find(|a| a.name == row.name) {
            let base = std::mem::replace(&mut existing.value, row.value);
            let Expr::Ternary(_, _, fallback, _) = &mut existing.value else {
                unreachable!("the parser guards every media row")
            };
            **fallback = base;
            existing
        } else {
            attrs.push_mut(row)
        };
        if !fits(&folded.value, crate::parser::MAX_TREE_DEPTH) {
            return Err(SyntaxError {
                id: "syntax-expression-depth",
                message: format!(
                    "reduce the number of media queries or simplify the values for `{}`",
                    folded.name
                ),
                span: folded.value.span(),
            });
        }
    }
    Ok(())
}

fn fold_media(file: &mut File) -> Result<(), SyntaxError> {
    let has_elements = file.vnext().is_some_and(|v| v.element_media);
    if !has_elements && file.styles.iter().all(|s| s.media.is_empty()) {
        return Ok(());
    }
    let (styles, elements) = media_uses(file);
    let mut width = !elements.is_empty();
    let mut motion = false;
    for style in &mut file.styles {
        if !styles.contains(&style.name) {
            continue;
        }
        let rows = std::mem::take(&mut style.media);
        for row in &rows {
            if row.name.starts_with(WIDTH_PREFIX) {
                width = true;
            } else {
                motion = true;
            }
        }
        fold_media_rows(&mut style.attrs, rows)?;
    }
    if has_elements {
        for c in &mut file.components {
            fold_element_media(&mut c.view, elements.contains(&c.name))?;
        }
    }
    let mut needed = Vec::new();
    if motion {
        needed.push(("prefersReducedMotion", "bool"));
    }
    if width {
        needed.push(("width", "number"));
    }
    if !needed.is_empty() {
        ensure_media_resource(file, &needed);
    }
    Ok(())
}

fn fold_element_media(nodes: &mut [Node], used: bool) -> Result<(), SyntaxError> {
    for node in nodes {
        if let Node::Element { attrs, .. } = node {
            let rows = attrs.extract_if(.., |a| a.name.starts_with(WIDTH_PREFIX));
            if used {
                let rows = rows.collect();
                fold_media_rows(attrs, rows)?;
            } else {
                rows.for_each(drop);
            }
        }
        for list in node.child_lists_mut() {
            fold_element_media(list, used)?;
        }
    }
    Ok(())
}

/// Merge two attribute lists left-to-right (later overrides earlier by name).
pub(super) fn merge_attrs(base: &[Attr], overrides: &[Attr]) -> Vec<Attr> {
    let mut out = Vec::with_capacity(base.len() + overrides.len());
    for a in base {
        if !overrides.iter().any(|o| o.name == a.name) {
            out.push(a.clone());
        }
    }
    out.extend(overrides.iter().cloned().map(|mut row| {
        if let Some(under) = base.iter().rfind(|a| a.name == row.name) {
            crate::media::over(&mut row.value, &under.value);
        }
        row
    }));
    out
}

/// Resolve `TypeExpr::Infer` on resources from `source_shapes` or built-in host shapes (`LLP 1259.004`).
fn infer_shapes(resources: &mut [ResourceDecl], vnext: &VNextSyntax) -> Result<(), SyntaxError> {
    for r in resources {
        if let TypeExpr::Infer(span) = r.shape {
            if let Some(inferred) = vnext.source_shapes.get(&r.source) {
                r.shape = inferred.clone();
            } else if r.source == "exactTime" {
                r.shape = TypeExpr::Named("ExactTime".into(), span);
            } else if r.source == "exactAccount" {
                r.shape = TypeExpr::Named("ExactAccount".into(), span);
            } else {
                // `api.source` is parsed to one name with `__`.
                let source = r.source.replacen("__", ".", 1);
                return Err(SyntaxError {
                    id: "syntax-expected",
                    message: format!(
                        "resource `{}` calls external source `{source}` without `as shape T`: add `as shape <Type>` or declare the source",
                        r.name
                    ),
                    span: r.span,
                });
            }
        }
    }
    Ok(())
}

fn normalize_component(
    c: &mut Component,
    // Those of the stores that the component injects, by the names it reads them by.
    (mut read, sent): (Vec<ResourceDecl>, Vec<MutationDecl>),
    (declared, optional): (fallback::Declared<'_>, &mut BTreeSet<String>),
    vnext: &VNextSyntax,
    styles: &BTreeMap<String, StyleDecl>,
    pairs: &ComponentPairs,
    is_route: bool,
    operations: &outcome::Operations,
) -> Result<(), SyntaxError> {
    infer_shapes(&mut c.resources, vnext)?;
    infer_shapes(&mut read, vnext)?;

    // 2. Normalize view nodes (`style=[...]`, `list` `@section`s, `with style` validation, `Empty`).
    c.view = normalize_view_nodes(&c.view, styles)?;

    desugar_binds(c, pairs, declared.shapes)?;

    // 2b. Attach `chrome` `title`/`bar` on single-element route roots pre-inlining so dynamic
    //     references to props/state/resources get rewritten by `rewrite_component_outcomes` and
    //     `inline::expand`. `scroll-edge = primary`, `tab-bar`, and `lower-chrome-*` checks stay
    //     post-inlining in `contract/lower/src/chrome.rs`.
    if is_route {
        if let Some(chrome) = vnext.chrome.get(&c.name) {
            if c.view.len() == 1 {
                if let Node::Element {
                    attrs, children, ..
                } = &mut c.view[0]
                {
                    if let Some(title) = &chrome.title {
                        let has_head = children
                            .iter()
                            .any(|n| matches!(n, Node::Element { tag, .. } if tag == "head"));
                        if !has_head {
                            children.insert(
                                0,
                                Node::Element {
                                    tag: "head".into(),
                                    positional: Vec::new(),
                                    attrs: vec![Attr {
                                        name: "title".into(),
                                        value: title.clone(),
                                        span: title.span(),
                                        written: true,
                                    }],
                                    children: Nodes::new(),
                                    span: chrome.span,
                                    instance: 0,
                                },
                            );
                        }
                    }
                    if let Some(bar) = &chrome.bar {
                        if !attrs.iter().any(|a| a.name == "navigationBar") {
                            attrs.push(Attr {
                                name: "navigationBar".into(),
                                value: bar.clone(),
                                span: bar.span(),
                                written: true,
                            });
                        }
                    }
                }
            }
        }
    }

    // 3. Hoist gated resource `when cond` into declaring component's `derives` (`__gate_<r>`),
    //    then run lexically hygienic `Outcome` rewriting (`.ok`/`.err`/`is`/match subjects).
    let mut requests = fallback::requests(&c.resources, declared);
    let own = requests.clone();
    requests.extend(fallback::requests(&read, declared));
    rewrite_component_outcomes(c, declared.shapes, &requests, operations, (&read, &sent));
    fallback::split(c, &own, optional);

    Ok(())
}

/// Expand component-local pure `fragment` invocations with cycle detection (`syntax-fragment-cycle`).
fn expand_fragments(
    nodes: &[Node],
    frags: &BTreeMap<&str, &FragmentDecl>,
    stack: &mut Vec<String>,
) -> Result<Vec<Node>, SyntaxError> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                span,
                instance,
            } => {
                if let Some(frag) = frags.get(tag.as_str()) {
                    if stack.iter().any(|s| s == tag) {
                        return Err(SyntaxError {
                            id: "syntax-fragment-cycle",
                            message: format!(
                                "local fragment `{tag}` calls itself recursively; fragments must be acyclic"
                            ),
                            span: *span,
                        });
                    }
                    let mut expanded_body = frag.body.clone();
                    if !children.is_empty() {
                        let fill = expand_fragments(children, frags, stack)?;
                        expanded_body = substitute_fragment_children(&expanded_body, &fill);
                    }
                    // Wrap fragment parameters as `Node::Let` so bindings stay shared and handler-safe!
                    let mut bound_body = expanded_body;
                    for (idx, param) in frag.params.iter().enumerate().rev() {
                        let arg_expr = attrs
                            .iter()
                            .find(|a| a.name == param.name)
                            .map(|a| a.value.clone())
                            .or_else(|| positional.get(idx).cloned())
                            .ok_or_else(|| SyntaxError {
                                id: "syntax-missing-prop",
                                message: format!(
                                    "fragment `{}` requires argument `{}`",
                                    frag.name, param.name
                                ),
                                span: *span,
                            })?;
                        let typed = match &param.ty {
                            Some(ty) => Expr::Typed(Box::new(arg_expr), ty.clone(), *span),
                            None => arg_expr,
                        };
                        bound_body = vec![Node::Let {
                            name: param.name.clone(),
                            value: typed,
                            body: bound_body.into(),
                            span: param.span,
                        }];
                    }
                    stack.push(tag.clone());
                    let final_nodes = expand_fragments(&bound_body, frags, stack)?;
                    stack.pop();
                    out.extend(final_nodes);
                } else {
                    out.push(Node::Element {
                        tag: tag.clone(),
                        positional: positional.clone(),
                        attrs: attrs.clone(),
                        children: expand_fragments(children, frags, stack)?.into(),
                        span: *span,
                        instance: *instance,
                    });
                }
            }
            Node::Use {
                name,
                args,
                children,
                span,
            } => out.push(Node::Use {
                name: name.clone(),
                args: args.clone(),
                children: expand_fragments(children, frags, stack)?.into(),
                span: *span,
            }),
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => out.push(Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: expand_fragments(then, frags, stack)?.into(),
                otherwise: expand_fragments(otherwise, frags, stack)?.into(),
                span: *span,
            }),
            Node::Each {
                tag,
                var,
                index,
                list,
                key,
                body,
                span,
            } => out.push(Node::Each {
                tag: *tag,
                var: var.clone(),
                index: index.clone(),
                list: list.clone(),
                key: key.clone(),
                body: expand_fragments(body, frags, stack)?.into(),
                span: *span,
            }),
            Node::Match {
                tag,
                subject,
                some,
                none,
                span,
            } => out.push(Node::Match {
                tag: *tag,
                subject: subject.clone(),
                some: (
                    some.0.clone(),
                    expand_fragments(&some.1, frags, stack)?.into(),
                ),
                none: expand_fragments(none, frags, stack)?.into(),
                span: *span,
            }),
            Node::MatchArms {
                tag,
                subject,
                outcome,
                arms,
                span,
            } => {
                let mut new_arms = Vec::with_capacity(arms.len());
                for arm in arms {
                    new_arms.push(crate::ast::ViewMatchArm {
                        pattern: arm.pattern.clone(),
                        body: expand_fragments(&arm.body, frags, stack)?.into(),
                        span: arm.span,
                    });
                }
                out.push(Node::MatchArms {
                    tag: *tag,
                    subject: subject.clone(),
                    outcome: outcome.clone(),
                    arms: new_arms,
                    span: *span,
                });
            }
            Node::Let {
                name,
                value,
                body,
                span,
            } => out.push(Node::Let {
                name: name.clone(),
                value: value.clone(),
                body: expand_fragments(body, frags, stack)?.into(),
                span: *span,
            }),
            Node::WithStyle { attrs, body, span } => out.push(Node::WithStyle {
                attrs: attrs.clone(),
                body: expand_fragments(body, frags, stack)?.into(),
                span: *span,
            }),
            Node::Section {
                name,
                attrs,
                when,
                body,
                span,
            } => out.push(Node::Section {
                name: name.clone(),
                attrs: attrs.clone(),
                when: when.clone(),
                body: expand_fragments(body, frags, stack)?.into(),
                span: *span,
            }),
            Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {
                out.push(node.clone());
            }
        }
    }
    Ok(out)
}

fn substitute_fragment_children(nodes: &[Node], fill: &[Node]) -> Vec<Node> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::Children { .. } => out.extend(fill.iter().cloned()),
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                span,
                instance,
            } => out.push(Node::Element {
                tag: tag.clone(),
                positional: positional.clone(),
                attrs: attrs.clone(),
                children: substitute_fragment_children(children, fill).into(),
                span: *span,
                instance: *instance,
            }),
            Node::Use {
                name,
                args,
                children,
                span,
            } => out.push(Node::Use {
                name: name.clone(),
                args: args.clone(),
                children: substitute_fragment_children(children, fill).into(),
                span: *span,
            }),
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => out.push(Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: substitute_fragment_children(then, fill).into(),
                otherwise: substitute_fragment_children(otherwise, fill).into(),
                span: *span,
            }),
            Node::Each {
                tag,
                var,
                index,
                list,
                key,
                body,
                span,
            } => out.push(Node::Each {
                tag: *tag,
                var: var.clone(),
                index: index.clone(),
                list: list.clone(),
                key: key.clone(),
                body: substitute_fragment_children(body, fill).into(),
                span: *span,
            }),
            Node::Match {
                tag,
                subject,
                some,
                none,
                span,
            } => out.push(Node::Match {
                tag: *tag,
                subject: subject.clone(),
                some: (
                    some.0.clone(),
                    substitute_fragment_children(&some.1, fill).into(),
                ),
                none: substitute_fragment_children(none, fill).into(),
                span: *span,
            }),
            Node::MatchArms {
                tag,
                subject,
                outcome,
                arms,
                span,
            } => out.push(Node::MatchArms {
                tag: *tag,
                subject: subject.clone(),
                outcome: outcome.clone(),
                arms: arms
                    .iter()
                    .map(|arm| crate::ast::ViewMatchArm {
                        pattern: arm.pattern.clone(),
                        body: substitute_fragment_children(&arm.body, fill).into(),
                        span: arm.span,
                    })
                    .collect(),
                span: *span,
            }),
            Node::Let {
                name,
                value,
                body,
                span,
            } => out.push(Node::Let {
                name: name.clone(),
                value: value.clone(),
                body: substitute_fragment_children(body, fill).into(),
                span: *span,
            }),
            Node::WithStyle { attrs, body, span } => out.push(Node::WithStyle {
                attrs: attrs.clone(),
                body: substitute_fragment_children(body, fill).into(),
                span: *span,
            }),
            Node::Section {
                name,
                attrs,
                when,
                body,
                span,
            } => out.push(Node::Section {
                name: name.clone(),
                attrs: attrs.clone(),
                when: when.clone(),
                body: substitute_fragment_children(body, fill).into(),
                span: *span,
            }),
            Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => out.push(n.clone()),
        }
    }
    out
}

/// Mark the `noop` that is the default of an `action` prop. Do it as the file is parsed: scoping
/// gives a value of another file its own name, which can be `noop`.
pub(crate) fn mark_noops(file: &mut File) {
    let Some(vn) = file.names.vnext.as_deref_mut() else {
        return;
    };
    for ((owner, prop), default) in &mut vn.prop_defaults {
        let owner = file.components.iter().find(|c| c.name == *owner);
        let prop = owner.and_then(|c| c.props.iter().find(|p| p.name == *prop));
        let ty = prop.and_then(|p| p.ty.as_ref());
        if let Expr::Ident(name, _) = default {
            if name == "noop" && ty.is_some_and(|ty| crate::inline::is_callback(ty, &file.shapes)) {
                *name = NOOP.into();
            }
        }
    }
}

/// `prop: action = noop` lets a use omit a callback. Declare an empty action in each component
/// that omits one. This step can run again when a file gains a component.
fn declare_noops(file: &mut File) {
    let Some(vn) = file.names.vnext.as_deref_mut() else {
        return;
    };
    let mut noops = Vec::new();
    for ((owner, prop), default) in &mut vn.prop_defaults {
        let Expr::Ident(marked, span) = default else {
            continue;
        };
        let owned = file.components.iter_mut().find(|c| c.name == *owner);
        let declared = owned.and_then(|c| c.props.iter_mut().find(|p| p.name == *prop));
        let Some(ty) = declared.and_then(|p| p.ty.as_mut()) else {
            continue;
        };
        if !marked.starts_with(NOOP) {
            continue;
        }
        let types = match ty {
            TypeExpr::Action(Some(types), _) => types.clone(),
            // A bare `action` leaves its arguments open. The empty action takes none.
            _ => {
                *ty = TypeExpr::Action(Some(Vec::new()), ty.span());
                Vec::new()
            }
        };
        let params = types.into_iter().enumerate().map(|(i, ty)| Param {
            name: format!("_p{i}"),
            ty: Some(ty),
            span: *span,
        });
        *marked = format!("{NOOP}{prop}:{owner}");
        let action = Action {
            name: marked.clone(),
            params: params.collect(),
            requires: Vec::new(),
            body: Vec::new(),
            span: *span,
        };
        noops.push((owner.clone(), prop.clone(), action));
    }
    if noops.is_empty() {
        return;
    }
    // The root's outlet uses the components of the routes.
    let root = file.components.first();
    let routed = root.and_then(|c| crate::inline::routes::expand_outlets(file, &c.view));
    for (owner, prop, action) in noops {
        let omits = |n: &Node| {
            matches!(n, Node::Use { name, args, .. }
                if *name == owner && !args.iter().any(|a| a.name == prop))
        };
        for (i, c) in file.components.iter_mut().enumerate() {
            let view = routed.as_ref().filter(|_| i == 0).unwrap_or(&c.view);
            if Node::walk(view).any(omits) && !c.actions.iter().any(|a| a.name == action.name) {
                c.actions.push(action.clone());
            }
        }
    }
}
