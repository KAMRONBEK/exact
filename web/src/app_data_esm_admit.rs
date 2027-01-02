//! Pure top-level and property-access admission helpers for static web `app.ts` modules.
use crate::diagnostic::Refused;
use oxc_ast::{ast, AstKind};
use oxc_span::GetSpan;
use std::collections::BTreeSet;

pub(super) fn iterator_sources(
    semantic: &oxc_semantic::Semantic<'_>,
    sources: &[String],
) -> BTreeSet<String> {
    let mut aliases = std::collections::BTreeMap::new();
    for stmt in &semantic.nodes().program().body {
        if let ast::Statement::ExportNamedDeclaration(decl) = stmt {
            for spec in &decl.specifiers {
                if !decl.export_kind.is_type() && !spec.export_kind.is_type() {
                    aliases.insert(spec.exported.name().as_str(), spec.local.name());
                }
            }
        }
    }
    sources
        .iter()
        .filter(|name| {
            let local = aliases
                .get(name.as_str())
                .map_or(name.as_str(), |id| id.as_str());
            !answers_once(semantic, local)
        })
        .cloned()
        .collect()
}

fn declaration<'a>(
    semantic: &oxc_semantic::Semantic<'a>,
    id: &ast::IdentifierReference<'a>,
) -> Option<AstKind<'a>> {
    let scopes = semantic.scoping();
    let symbol = scopes.get_reference(id.reference_id.get()?).symbol_id()?;
    if scopes.symbol_is_mutated(symbol) || !scopes.symbol_redeclarations(symbol).is_empty() {
        return None;
    }
    Some(semantic.nodes().kind(scopes.symbol_declaration(symbol)))
}

/// An ordinary function can forward an iterator unless its result rules that out.
fn single_result<'a>(
    semantic: &oxc_semantic::Semantic<'a>,
    is_async: bool,
    result: Option<&ast::TSTypeAnnotation<'a>>,
) -> bool {
    use ast::TSType::*;
    fn scalar(ty: &ast::TSType<'_>) -> bool {
        match ty {
            TSNumberKeyword(_) | TSBooleanKeyword(_) | TSStringKeyword(_) | TSNullKeyword(_) => {
                true
            }
            TSUnionType(t) => t.types.iter().all(scalar),
            _ => false,
        }
    }
    if is_async {
        return true;
    }
    let Some(result) = result else { return false };
    let mut ty = &result.type_annotation;
    if let TSTypeReference(reference) = ty {
        let ast::TSTypeName::IdentifierReference(id) = &reference.type_name else {
            return false;
        };
        let Some(AstKind::TSTypeAliasDeclaration(alias)) = declaration(semantic, id) else {
            return false;
        };
        ty = &alias.type_annotation;
    }
    let TSTypeLiteral(record) = ty else {
        return scalar(ty);
    };
    record.members.iter().all(|member| {
        let ast::TSSignature::TSPropertySignature(field) = member else {
            return false;
        };
        if field.computed {
            return false;
        }
        match key_name(&field.key) {
            None => false,
            Some("next" | "then") => field
                .type_annotation
                .as_ref()
                .is_some_and(|ty| scalar(&ty.type_annotation)),
            _ => true,
        }
    })
}

// Follow one local helper. A cycle or a further call leaves the reader in place.
fn returns_record<'a>(
    semantic: &oxc_semantic::Semantic<'a>,
    body: &ast::FunctionBody<'a>,
    follow: bool,
) -> bool {
    fn check<'a>(
        stmt: &ast::Statement<'a>,
        record: &impl Fn(&ast::Expression<'a>) -> bool,
    ) -> bool {
        use ast::Statement::*;
        match stmt {
            ReturnStatement(ret) => ret.argument.as_ref().is_some_and(record),
            IfStatement(s) => {
                check(&s.consequent, record)
                    && s.alternate.as_ref().is_none_or(|a| check(a, record))
            }
            BlockStatement(s) => s.body.iter().all(|s| check(s, record)),
            ThrowStatement(_) | VariableDeclaration(_) | ExpressionStatement(_) => true,
            _ => false,
        }
    }
    let record = |expr: &ast::Expression<'a>| {
        let ast::Expression::CallExpression(call) = expr.get_inner_expression() else {
            return plain_record(expr);
        };
        let ast::Expression::Identifier(id) = call.callee.get_inner_expression() else {
            return false;
        };
        let Some(AstKind::Function(f)) = declaration(semantic, id) else {
            return false;
        };
        follow && function_answers_once(semantic, f, false)
    };
    body.statements.iter().all(|stmt| check(stmt, &record))
}

// The runtime recognizes an iterator by a callable next. A cursor may have the same name.
fn plain_record(expr: &ast::Expression<'_>) -> bool {
    use ast::{Expression, ObjectPropertyKind};
    let Expression::ObjectExpression(obj) = expr.get_inner_expression() else {
        return false;
    };
    obj.properties.iter().all(|prop| {
        let ObjectPropertyKind::ObjectProperty(p) = prop else {
            return false;
        };
        if p.computed {
            return false;
        }
        match p.key.static_name().as_ref().and_then(|key| key.as_str()) {
            None | Some("__proto__") => false,
            Some("next" | "then") => matches!(
                p.value.get_inner_expression(),
                Expression::NullLiteral(_)
                    | Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::ObjectExpression(_)
                    | Expression::ArrayExpression(_)
            ),
            _ => true,
        }
    })
}

fn function_answers_once<'a>(
    semantic: &oxc_semantic::Semantic<'a>,
    f: &ast::Function<'a>,
    follow: bool,
) -> bool {
    !f.generator
        && (single_result(semantic, f.r#async, f.return_type.as_deref())
            || f.body
                .as_deref()
                .is_some_and(|body| returns_record(semantic, body, follow)))
}

fn answers_once(semantic: &oxc_semantic::Semantic<'_>, local: &str) -> bool {
    let scopes = semantic.scoping();
    let Some(&symbol) = scopes.get_bindings(scopes.root_scope_id()).get(local) else {
        return false;
    };
    if scopes.symbol_is_mutated(symbol) || !scopes.symbol_redeclarations(symbol).is_empty() {
        return false;
    }
    match semantic.nodes().kind(scopes.symbol_declaration(symbol)) {
        AstKind::Function(f) => function_answers_once(semantic, f, true),
        AstKind::VariableDeclarator(var) => {
            match var.init.as_ref().map(ast::Expression::get_inner_expression) {
                Some(ast::Expression::ArrowFunctionExpression(f)) => {
                    single_result(semantic, f.r#async, f.return_type.as_deref())
                        || f.get_expression().is_some_and(plain_record)
                        || matches!(&f.body, ast::ArrowFunctionBody::FunctionBody(body) if returns_record(semantic, body, true))
                }
                Some(ast::Expression::FunctionExpression(f)) => {
                    function_answers_once(semantic, f, true)
                }
                _ => false,
            }
        }
        _ => false,
    }
}

pub(super) const FORBIDDEN_GLOBALS: &[&str] = &[
    "__exactNativeCall",
    "__exactDirect",
    "Date",
    "localStorage",
    "sessionStorage",
    "indexedDB",
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "navigator",
    "window",
    "document",
    "location",
    "history",
    "performance",
    "crypto",
    "eval",
    "Function",
    "setTimeout",
    "setInterval",
    "requestAnimationFrame",
    "queueMicrotask",
    "Worker",
    "SharedWorker",
    "BroadcastChannel",
    "process",
    "Bun",
    "Deno",
    "require",
    "globalThis",
    "self",
    "top",
    "parent",
    "frames",
];

/// The names of the consts declared above, each checked already.
pub(super) type Known = BTreeSet<String>;

pub(super) fn check_pure_top_const_init(
    expr: &ast::Expression<'_>,
    known: &Known,
    table_bindings: &Known,
) -> Result<(), String> {
    let expr = expr.get_inner_expression();
    match expr {
        ast::Expression::BooleanLiteral(_)
        | ast::Expression::NullLiteral(_)
        | ast::Expression::NumericLiteral(_)
        | ast::Expression::BigIntLiteral(_)
        | ast::Expression::StringLiteral(_)
        | ast::Expression::RegExpLiteral(_)
        | ast::Expression::ArrowFunctionExpression(_)
        | ast::Expression::FunctionExpression(_) => Ok(()),
        ast::Expression::Identifier(id)
            if id.name == "undefined" || known.contains(id.name.as_str()) =>
        {
            Ok(())
        }
        ast::Expression::Identifier(id) => Err(format!(
            "a top-level const in app.ts reads `{}`, which is not a const declared above it in this file; declare it above, or compute the value inside a function",
            id.name
        )),
        ast::Expression::TemplateLiteral(tpl) => tpl
            .expressions
            .iter()
            .try_for_each(|e| check_pure_top_const_init(e, known, table_bindings)),
        ast::Expression::UnaryExpression(u) => {
            check_pure_top_const_init(&u.argument, known, table_bindings)
        }
        ast::Expression::BinaryExpression(b) => {
            check_pure_top_const_init(&b.left, known, table_bindings)?;
            check_pure_top_const_init(&b.right, known, table_bindings)
        }
        ast::Expression::ConditionalExpression(c) => {
            check_pure_top_const_init(&c.test, known, table_bindings)?;
            check_pure_top_const_init(&c.consequent, known, table_bindings)?;
            check_pure_top_const_init(&c.alternate, known, table_bindings)
        }
        ast::Expression::CallExpression(call) => {
            if let ast::Expression::StaticMemberExpression(m) = call.callee.get_inner_expression() {
                if matches!(m.object.get_inner_expression(), ast::Expression::Identifier(id) if id.name == "Object")
                    && m.property.name == "freeze"
                    && call.arguments.len() == 1
                {
                    if let Some(arg) = call.arguments[0].as_expression() {
                        return check_frozen_literal(arg, known, table_bindings);
                    }
                }
                if matches!(m.object.get_inner_expression(), ast::Expression::Identifier(id) if table_bindings.contains(id.name.as_str()))
                    && call.arguments.len() == 1
                {
                    // A top-level `table.<Record>(rows)` accepts a literal array only; computed
                    // lists belong inside a function.
                    if let Some(arg) = call.arguments[0].as_expression() {
                        if matches!(
                            arg.get_inner_expression(),
                            ast::Expression::ArrayExpression(_)
                        ) {
                            return check_frozen_literal(arg, known, table_bindings);
                        }
                        return Err(
                            "top-level table constructor requires a literal array in app.ts; construct computed tables inside a function".into(),
                        );
                    }
                }
            }
            Err("top-level mutable or stateful initializer is forbidden in app.ts; use primitives, pure functions, or Object.freeze(...) literals".into())
        }
        _ => Err("top-level mutable collection/object is forbidden in app.ts; wrap constant literals in Object.freeze(...) or construct them inside functions".into()),
    }
}

fn check_frozen_literal(
    expr: &ast::Expression<'_>,
    known: &Known,
    table_bindings: &Known,
) -> Result<(), String> {
    const SPREAD: &str = "spread inside top-level Object.freeze literal is forbidden in app.ts";
    match expr.get_inner_expression() {
        ast::Expression::ArrayExpression(arr) => {
            for elem in &arr.elements {
                if matches!(elem, ast::ArrayExpressionElement::SpreadElement(_)) {
                    return Err(SPREAD.into());
                }
                if let Some(e) = elem.as_expression() {
                    check_frozen_literal(e, known, table_bindings)?;
                }
            }
        }
        ast::Expression::ObjectExpression(obj) => {
            for prop in &obj.properties {
                let ast::ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return Err(SPREAD.into());
                };
                if p.computed {
                    return Err(
                        "computed key inside top-level Object.freeze literal is forbidden in app.ts"
                            .into(),
                    );
                }
                if matches!(p.kind, ast::PropertyKind::Get | ast::PropertyKind::Set) {
                    return Err(
                        "accessors inside top-level Object.freeze literal are forbidden in app.ts"
                            .into(),
                    );
                }
                check_frozen_literal(&p.value, known, table_bindings)?;
            }
        }
        other => return check_pure_top_const_init(other, known, table_bindings),
    }
    Ok(())
}

pub(super) fn check_top_const_decls(
    v: &ast::VariableDeclaration<'_>,
    known: &mut Known,
    table_bindings: &Known,
) -> Result<(), String> {
    if v.kind != ast::VariableDeclarationKind::Const {
        return Err("top-level mutable state (`let`/`var`) is forbidden in app.ts".into());
    }
    for d in &v.declarations {
        let init = d
            .init
            .as_ref()
            .ok_or_else(|| "top-level const in app.ts needs an initializer".to_owned())?;
        check_pure_top_const_init(init, known, table_bindings)?;
        if let ast::BindingPattern::BindingIdentifier(id) = &d.id {
            known.insert(id.name.to_string());
        }
    }
    Ok(())
}

pub(super) fn static_string_expr(expr: &ast::Expression<'_>) -> Option<String> {
    match expr.get_inner_expression() {
        ast::Expression::StringLiteral(s) => s.value.as_str().map(ToOwned::to_owned),
        ast::Expression::TemplateLiteral(tpl) if tpl.expressions.is_empty() => tpl
            .quasis
            .first()?
            .value
            .cooked
            .as_ref()?
            .as_str()
            .map(str::to_owned),
        ast::Expression::BinaryExpression(b) if b.operator == ast::BinaryOperator::Addition => {
            Some(static_string_expr(&b.left)? + &static_string_expr(&b.right)?)
        }
        _ => None,
    }
}

pub(super) fn is_forbidden_prop_name(name: &str) -> bool {
    matches!(
        name,
        "constructor"
            | "__proto__"
            | "prototype"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
    )
}

pub(super) fn is_math_ident(expr: &ast::Expression<'_>) -> bool {
    matches!(expr.get_inner_expression(), ast::Expression::Identifier(id) if id.name == "Math")
}

pub(super) fn is_object_or_reflect_ident(expr: &ast::Expression<'_>) -> bool {
    matches!(
        expr.get_inner_expression(),
        ast::Expression::Identifier(id) if matches!(id.name.as_str(), "Object" | "Reflect")
    )
}

pub(super) fn restricted_object(expr: &ast::Expression<'_>) -> bool {
    is_math_ident(expr) || is_object_or_reflect_ident(expr)
}

pub(super) fn key_name<'a>(key: &'a ast::PropertyKey<'_>) -> Option<&'a str> {
    match key {
        ast::PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
        ast::PropertyKey::StringLiteral(s) => s.value.as_str(),
        _ => None,
    }
}

pub(super) fn check_object_pattern_purity(
    pat: &ast::ObjectPattern<'_>,
    rhs_is_math: bool,
) -> Result<(), String> {
    for prop in &pat.properties {
        if prop.computed {
            return Err("computed destructuring key is forbidden in app.ts".into());
        }
        if let Some(name) = key_name(&prop.key) {
            if is_forbidden_prop_name(name) {
                return Err(format!("app.ts cannot destructure property `{name}`"));
            }
            if rhs_is_math && name == "random" {
                return Err("app.ts cannot access `Math.random`".into());
            }
        }
    }
    Ok(())
}

/// Check that all `app.ts` resource rows are supported by the browser ESM carrier.
pub(crate) fn admit_resources(plan: &exact_plan::Plan, names: &[String]) -> Result<(), String> {
    let wrapped = crate::plan::Plan::new(plan);
    for row in &plan.resources {
        let src = plan.str(row.source);
        if !names.iter().any(|n| n == src) {
            continue;
        }
        let member = crate::resource::sources::family_member(&wrapped, row)?;
        crate::resource::sources::resource(&wrapped, &member)?;
    }
    Ok(())
}

/// Refuse an import that the page cannot link, at its place in the file `name`. With `client`, no
/// module calls a package.
pub(super) fn check_imports(
    root: &std::path::Path,
    client: bool,
    program: &ast::Program<'_>,
    name: &str,
    source: &str,
) -> Result<(), Refused> {
    for stmt in &program.body {
        // An empty list still evaluates the module.
        let (literal, runtime) = match stmt {
            ast::Statement::ImportDeclaration(import) => {
                let runtime = import.specifiers.as_ref().is_none_or(|specs| {
                    specs.is_empty()
                        || specs.iter().any(|spec| match spec {
                            ast::ImportDeclarationSpecifier::ImportSpecifier(spec) => {
                                !spec.import_kind.is_type()
                            }
                            _ => true,
                        })
                });
                (&import.source, runtime && !import.import_kind.is_type())
            }
            ast::Statement::ExportFromDeclaration(export) => {
                let specs = &export.specifiers;
                let runtime =
                    specs.is_empty() || specs.iter().any(|spec| !spec.export_kind.is_type());
                (&export.source, runtime && !export.export_kind.is_type())
            }
            ast::Statement::ExportAllDeclaration(export) => {
                (&export.source, !export.export_kind.is_type())
            }
            ast::Statement::TSImportEqualsDeclaration(import) => {
                let ast::TSModuleReference::ExternalModuleReference(module) =
                    &import.module_reference
                else {
                    continue;
                };
                (&module.expression, !import.import_kind.is_type())
            }
            _ => continue,
        };
        if !runtime {
            continue;
        }
        let specifier = literal.value.as_str().unwrap_or_default();
        let span = stmt.span();
        let at = (name, source, span.start as usize..span.end as usize);
        if specifier.starts_with("local/") || specifier.starts_with("@exact/") {
            let hosts = exact_js_ts_build::package_hosts(root, specifier);
            // A compiled entry is the web implementation that the declaration misses.
            let lacks = hosts.1.as_ref().is_some_and(|why| {
                !exact_library_build::supplies_missing(root, "web", specifier, why)
            });
            if client || lacks {
                let bundling = client.then_some("dataActor");
                return Err(Refused::package_import(bundling, specifier, hosts, at));
            }
        }
        if matches!(stmt, ast::Statement::TSImportEqualsDeclaration(_)) {
            let message = format!(
                "TypeScript on the web needs a named import, as in `import {{ name }} from \"{specifier}\"`, in place of `{}`.",
                span.source_text(source)
            );
            return Err(Refused::located(&message, at));
        }
    }
    Ok(())
}
