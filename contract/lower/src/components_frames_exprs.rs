//! Style-expression tracing for framed component admission.

use contract_syntax::{Attr, Expr};
use contract_types::Ty;
use std::collections::{BTreeMap, BTreeSet};

/// Whether `value` on a `PropSyntax::Symbol` prop (`image(src)` / `tipImage`) is guaranteed
/// to stay non-literal even after inlining (e.g., `card.image` from a shape prop), so
/// `symbols::roles` never rewrites it to a literal role alias (`"symbol:gear"` -> `"symbol:settings"`).
pub(crate) fn is_non_literal_symbol_expr(
    value: &Expr,
    props: &BTreeMap<&str, &Ty>,
    derives: &BTreeMap<&str, &Expr>,
) -> bool {
    match value {
        Expr::Member(base, _, _) => {
            matches!(base.as_ref(), Expr::Ident(name, _) if props.contains_key(name.as_str()) && !derives.contains_key(name.as_str()))
        }
        _ => false,
    }
}

pub(crate) fn style_results(value: &Expr) -> impl Iterator<Item = &Expr> {
    static EMPTY: BTreeSet<&str> = BTreeSet::new();
    scoped_style_results(value, &EMPTY).map(|(result, _)| result)
}

/// Only the result arms supply a style value. Keep their local bindings
/// separate from props and derives with the same name.
pub(crate) fn scoped_style_results<'a, 'b>(
    value: &'a Expr,
    opt_props: &'b BTreeSet<&'b str>,
) -> impl Iterator<Item = (&'a Expr, Vec<(&'a str, Option<&'a str>)>)> + use<'a, 'b> {
    let mut pending = vec![(value, Vec::<(&'a str, Option<&'a str>)>::new())];
    std::iter::from_fn(move || {
        while let Some((value, mut bound)) = pending.pop() {
            match value {
                Expr::Ternary(_, yes, no, _) => {
                    pending.push((no, bound.clone()));
                    pending.push((yes, bound));
                }
                Expr::Match {
                    subject,
                    var,
                    some,
                    none,
                    ..
                } => {
                    pending.push((none, bound.clone()));
                    let mut s = subject.as_ref();
                    while let Expr::Typed(inner, ..) = s {
                        s = inner;
                    }
                    let opt_prop = match s {
                        Expr::Ident(name, _)
                            if opt_props.contains(name.as_str())
                                && !bound.iter().any(|&(b, _)| b == name.as_str()) =>
                        {
                            Some(name.as_str())
                        }
                        _ => None,
                    };
                    bound.push((var.as_str(), opt_prop));
                    pending.push((some, bound));
                }
                Expr::EnumMatch { arms, .. } => {
                    for arm in arms.iter().rev() {
                        let mut arm_bound = bound.clone();
                        if let contract_syntax::MatchPattern::Variant { bindings, .. } =
                            &arm.pattern
                        {
                            arm_bound.extend(bindings.iter().map(|b| (b.as_str(), None)));
                        }
                        pending.push((&arm.body, arm_bound));
                    }
                }
                Expr::Let { name, body, .. } => {
                    bound.push((name.as_str(), None));
                    pending.push((body, bound));
                }
                Expr::Typed(inner, ..) => pending.push((inner, bound)),
                _ => return Some((value, bound)),
            }
        }
        None
    })
}

pub(crate) fn style_prop_reads<'a>(
    value: &'a Expr,
    derives: &BTreeMap<&str, &'a Expr>,
    fns: &BTreeMap<&str, &'a contract_syntax::FnDecl>,
    props: &BTreeMap<&str, &Ty>,
) -> Option<BTreeSet<&'a str>> {
    const MAX_FN_DEPTH: usize = 8;
    let scalar_opt_props: BTreeSet<&str> = props
        .iter()
        .filter_map(|(&name, ty)| {
            matches!(ty, Ty::Option(inner) if matches!(**inner, Ty::Number | Ty::String))
                .then_some(name)
        })
        .collect();
    #[allow(clippy::too_many_arguments)]
    fn visit<'a>(
        expr: &'a Expr,
        derives: &BTreeMap<&str, &'a Expr>,
        fns: &BTreeMap<&str, &'a contract_syntax::FnDecl>,
        caller_opts: &BTreeSet<&str>,
        params: Option<(&BTreeMap<&str, &'a Expr>, &BTreeSet<&str>)>,
        seen_derives: &mut BTreeSet<&'a str>,
        names: &mut BTreeSet<&'a str>,
        depth: usize,
    ) -> Option<()> {
        let opt_props = params.map_or(caller_opts, |(_, opts)| opts);
        for (result, bound) in scoped_style_results(expr, opt_props) {
            let mut stack = vec![result];
            while let Some(cur) = stack.pop() {
                match cur {
                    Expr::Call(fn_name, args, _) if fns.contains_key(fn_name.as_str()) => {
                        let decl = fns[fn_name.as_str()];
                        if depth >= MAX_FN_DEPTH || decl.params.len() != args.len() {
                            return None;
                        }
                        let mut next_env: BTreeMap<&str, &'a Expr> = BTreeMap::new();
                        let mut fn_opt_props: BTreeSet<&str> = BTreeSet::new();
                        let mut mapped_ok = true;
                        for (p, arg) in decl.params.iter().zip(args.iter()) {
                            let mapped = if let Some((env, _)) = params {
                                match arg {
                                    Expr::Ident(id, _) if env.contains_key(id.as_str()) => {
                                        env[id.as_str()]
                                    }
                                    Expr::Number(..)
                                    | Expr::Str(..)
                                    | Expr::Bool(..)
                                    | Expr::None(..) => arg,
                                    _ => {
                                        mapped_ok = false;
                                        break;
                                    }
                                }
                            } else {
                                arg
                            };
                            let mut stripped = mapped;
                            while let Expr::Typed(inner, ..) = stripped {
                                stripped = inner;
                            }
                            if let Expr::Ident(prop_name, _) = stripped {
                                if !bound.iter().any(|&(b, _)| b == prop_name.as_str())
                                    && caller_opts.contains(prop_name.as_str())
                                {
                                    fn_opt_props.insert(p.name.as_str());
                                }
                            }
                            next_env.insert(p.name.as_str(), mapped);
                        }
                        let body_ok = mapped_ok
                            && visit(
                                &decl.body,
                                derives,
                                fns,
                                caller_opts,
                                Some((&next_env, &fn_opt_props)),
                                seen_derives,
                                names,
                                depth + 1,
                            )
                            .is_some();
                        if !body_ok {
                            // Fallback for pure `-> number` fns whose body uses a match payload
                            // (e.g. `skeletonNum(s)` matching `parseNumber(s)`): cannot leak an
                            // unvalidated string, so record the props its arguments read.
                            if matches!(&decl.ret, contract_syntax::TypeExpr::Named(t, _) if t == "number")
                            {
                                for arg in args {
                                    visit(
                                        arg,
                                        derives,
                                        fns,
                                        caller_opts,
                                        params,
                                        seen_derives,
                                        names,
                                        depth + 1,
                                    )?;
                                }
                            } else {
                                return None;
                            }
                        }
                    }
                    // A callback binds its own names, outside the prop environment.
                    Expr::Arrow { .. } => return None,
                    Expr::Ident(name, _) => {
                        if let Some(&(_, opt_prop)) =
                            bound.iter().rev().find(|&&(b, _)| b == name.as_str())
                        {
                            if let Some(prop) = opt_prop {
                                if let Some((env, _)) = params {
                                    let arg = env.get(prop).copied()?;
                                    visit(
                                        arg,
                                        derives,
                                        fns,
                                        caller_opts,
                                        None,
                                        seen_derives,
                                        names,
                                        depth + 1,
                                    )?;
                                } else {
                                    names.insert(prop);
                                }
                                continue;
                            } else {
                                return None;
                            }
                        }
                        if let Some((env, _)) = params {
                            let arg = env.get(name.as_str()).copied()?;
                            visit(
                                arg,
                                derives,
                                fns,
                                caller_opts,
                                None,
                                seen_derives,
                                names,
                                depth + 1,
                            )?;
                        } else if let Some(&derive) = derives.get(name.as_str()) {
                            if seen_derives.insert(name.as_str()) {
                                visit(
                                    derive,
                                    derives,
                                    fns,
                                    caller_opts,
                                    None,
                                    seen_derives,
                                    names,
                                    depth,
                                )?;
                            }
                        } else {
                            names.insert(name.as_str());
                        }
                    }
                    Expr::Ternary(..)
                    | Expr::Match { .. }
                    | Expr::EnumMatch { .. }
                    | Expr::Let { .. } => {
                        visit(
                            cur,
                            derives,
                            fns,
                            caller_opts,
                            params,
                            seen_derives,
                            names,
                            depth,
                        )?;
                    }
                    other => {
                        for child in other.operands() {
                            stack.push(child);
                        }
                    }
                }
            }
        }
        Some(())
    }
    let mut names = BTreeSet::new();
    let mut seen_derives = BTreeSet::new();
    visit(
        value,
        derives,
        fns,
        &scalar_opt_props,
        None,
        &mut seen_derives,
        &mut names,
        0,
    )?;
    Some(names)
}

pub(crate) fn bundled_family(
    file: &contract_syntax::File,
    family_tokens: &BTreeMap<String, Vec<String>>,
    attrs: &[Attr],
) -> bool {
    let class = if attrs.iter().any(|attr| attr.name == "font-family") {
        None
    } else {
        let style = |name: &str| {
            file.styles
                .iter()
                .rfind(|style| style.name == name)
                .map(|style| style.attrs.as_slice())
        };
        match crate::class::rows(attrs, &style, &[]) {
            Ok(class) => class,
            Err(_) => return true,
        }
    };
    let attrs = class.as_ref().map_or(attrs, |(_, rows)| rows.as_slice());
    if attrs
        .iter()
        .find(|attr| attr.name == "font-family")
        .is_some_and(|family| !crate::Lowerer::literal_family_arms(&family.value))
    {
        return true;
    }
    crate::fonts::font_uses(
        attrs,
        |_| None,
        |name| {
            family_tokens
                .get(name.trim())
                .cloned()
                .map(|stacks| (exact_forma::Kind::Family, stacks))
        },
        |name| {
            file.fonts
                .iter()
                .any(|font| font.name.eq_ignore_ascii_case(name))
                .then_some(())
        },
    )
    .map_or(true, |fonts| !fonts.is_empty())
}
