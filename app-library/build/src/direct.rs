//! Parses direct functions in `app.rs` and flat record types in `app.contract` for the
//! `exact:app` / `exact:table` surface (LLP 1279 D1, D4).

use contract_syntax::ast::{IdCarrier, ShapeDecl, TypeExpr};
use exact_js_api::direct::{
    DirectFunction, DirectParam, DirectReturn, ReturnField, ReturnScalar, TableColumn, TableScalar,
    TableSchema, MAX_DIRECT_PARAMS, MAX_FIELDS,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportDecl {
    pub app_type: Option<String>,
    pub sources: Vec<String>,
    pub direct: Vec<String>,
    /// Exported Rust source methods whose trailing parameter is `Stream<T>` / `EveryStream<T>`.
    pub stream_sources: BTreeMap<String, crate::ir::StreamSourceIr>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppDirectSurface {
    pub tables: Vec<TableSchema>,
    pub functions: Vec<DirectFunction>,
    pub(crate) fallible: Vec<bool>,
    pub owners: Vec<crate::Language>,
    /// Parallel to `functions[i].params`: `true` when the language takes owned `Table<R>`,
    /// `false` for borrowed `Rows<'_, R>` or scalar parameters.
    pub(crate) owned_table_params: Vec<Vec<bool>>,
}

pub(crate) fn parse_export_header(text: &str) -> Result<ExportDecl, String> {
    const EXPORT: &str = "exact_app::export!(";
    const HELP: &str = "app.rs names its sources in a line that starts with exact_app::export!, such as exact_app::export!(Notes: notes, addNote);";
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(EXPORT) {
            if start.is_some() {
                return Err(
                    "app.rs has more than one exact_app::export! line starting in column 1; keep only one (indent or remove any other, including in comments)."
                        .into(),
                );
            }
            start = Some(offset + EXPORT.len());
        }
        offset += line.len();
    }
    let Some(body_start) = start else {
        return Err(HELP.into());
    };
    let body = scan_rust_export_body(&text[body_start..]).ok_or(HELP)?;

    let (head, tail) = body
        .split_once(';')
        .map_or((body.trim(), None), |(h, t)| (h.trim(), Some(t.trim())));
    let (app_type, sources, direct_raw) = if let Some(rest) = head.strip_prefix("direct:") {
        if tail.is_some() {
            return Err(
                "exact_app::export!(direct: ...) takes a comma-separated list without `;`.".into(),
            );
        }
        (None, Vec::new(), Some(rest))
    } else {
        let Some((ty, srcs)) = split_last_single_colon(head) else {
            return Err(HELP.into());
        };
        let ty = ty.trim();
        if ty.is_empty() {
            return Err("exact_app::export! requires an App type before `:`.".into());
        }
        (Some(ty.to_owned()), parse_ident_list(srcs, "source")?, tail)
    };
    let direct = direct_raw.map_or(Ok(Vec::new()), |s| parse_ident_list(s, "direct function"))?;
    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.rs exports no source. Name one in exact_app::export!, or remove app.rs.".into(),
        );
    }
    crate::rust_naming::check_source_methods(sources.iter().map(String::as_str))?;
    let stream_sources = detect_rust_stream_sources(text, app_type.as_deref(), &sources);
    Ok(ExportDecl {
        app_type,
        sources,
        direct,
        stream_sources,
    })
}

/// Inspects `app.rs` inherent `impl` methods matching exported sources to detect trailing
/// `Stream<T>` / `EveryStream<T>` parameters without requiring extra export macro syntax.
fn detect_rust_stream_sources(
    text: &str,
    app_type: Option<&str>,
    sources: &[String],
) -> BTreeMap<String, crate::ir::StreamSourceIr> {
    let mut found = BTreeMap::new();
    let Some(app_ty) = app_type else { return found };
    let Ok(file) = syn::parse_file(text) else {
        return found;
    };
    let want_ident = app_ty.rsplit("::").next().unwrap_or(app_ty).trim();
    let method_to_source: BTreeMap<String, &str> = sources
        .iter()
        .map(|s| (crate::rust_naming::field_name(s), s.as_str()))
        .collect();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(tp) = imp.self_ty.as_ref() else {
            continue;
        };
        let Some(seg) = tp.path.segments.last() else {
            continue;
        };
        if seg.ident != want_ident {
            continue;
        }
        for impl_item in &imp.items {
            let syn::ImplItem::Fn(func) = impl_item else {
                continue;
            };
            let fn_name = func.sig.ident.to_string();
            let Some(&source_name) = method_to_source.get(&fn_name) else {
                continue;
            };
            let Some(syn::FnArg::Typed(last_arg)) = func.sig.inputs.last() else {
                continue;
            };
            if let Some(info) = classify_stream_param_type(&last_arg.ty) {
                found.insert(source_name.to_owned(), info);
            }
        }
    }
    found
}

fn classify_stream_param_type(ty: &syn::Type) -> Option<crate::ir::StreamSourceIr> {
    let syn::Type::Path(tp) = ty else { return None };
    let seg = tp.path.segments.last()?;
    let ident = seg.ident.to_string();
    let syn::PathArguments::AngleBracketed(ab) = &seg.arguments else {
        return None;
    };
    let type_args: Vec<&syn::Type> = ab
        .args
        .iter()
        .filter_map(|a| match a {
            syn::GenericArgument::Type(t) => Some(t),
            _ => None,
        })
        .collect();
    if type_args.is_empty() {
        return None;
    }
    let is_bytes = matches!(
        type_args[0],
        syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Bytes")
    );
    let mode = if ident == "EveryStream" {
        crate::ir::StreamMode::Every
    } else if ident == "Stream" {
        let is_every = type_args.get(1).is_some_and(|t| {
            matches!(
                t,
                syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Every")
            )
        });
        if is_every {
            crate::ir::StreamMode::Every
        } else {
            crate::ir::StreamMode::Latest
        }
    } else {
        return None;
    };
    Some(crate::ir::StreamSourceIr { mode, is_bytes })
}

fn scan_rust_export_body(rest: &str) -> Option<String> {
    let bytes = rest.as_bytes();
    let (mut out, mut i, mut depth) = (String::new(), 0, 1usize);
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i = rest[i + 2..].find('\n').map_or(bytes.len(), |n| i + 2 + n);
                continue;
            }
            if bytes[i + 1] == b'*' {
                i = i + 2 + rest[i + 2..].find("*/")? + 2;
                out.push(' ');
                continue;
            }
        }
        let ch = rest[i..].chars().next()?;
        i += ch.len_utf8();
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return (ch == ')').then_some(out);
                }
            }
            _ => {}
        }
        out.push(ch);
    }
    None
}

fn split_last_single_colon(head: &str) -> Option<(&str, &str)> {
    let bytes = head.as_bytes();
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b':' {
            let prev = i > 0 && bytes[i - 1] == b':';
            let next = i + 1 < bytes.len() && bytes[i + 1] == b':';
            if !prev && !next {
                return Some((&head[..i], &head[i + 1..]));
            }
        }
    }
    None
}

fn parse_ident_list(raw: &str, kind: &str) -> Result<Vec<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() > 1 && parts.last().is_some_and(|s| s.is_empty()) {
        parts.pop();
    }
    let mut names = Vec::with_capacity(parts.len());
    for name in parts {
        if name.is_empty() {
            return Err(
                "app.rs has an empty slot in exact_app::export!. Remove the extra comma.".into(),
            );
        }
        if !crate::is_ident(name) {
            return Err(format!(
                "app.rs has an invalid {kind} name `{name}` in exact_app::export!."
            ));
        }
        if names.iter().any(|seen| seen == name) {
            return Err(format!(
                "app.rs names `{name}` twice in exact_app::export!. Name each {kind} once."
            ));
        }
        names.push(name.to_owned());
    }
    Ok(names)
}

/// Returns the parameters of the method `<keyword> <method_name>(...)` one brace deep, so in the
/// body of a type. `clean` has neither comments nor strings.
pub(crate) fn find_method_params(clean: &str, keyword: &str, method_name: &str) -> Option<String> {
    let bytes = clean.as_bytes();
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                brace_depth += 1;
                i += 1;
            }
            b'}' => {
                brace_depth = brace_depth.saturating_sub(1);
                i += 1;
            }
            _ if brace_depth == 1 && bytes[i..].starts_with(keyword.as_bytes()) => {
                let before_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let after = i + keyword.len();
                let after_ok = after < bytes.len() && bytes[after].is_ascii_whitespace();
                if before_ok && after_ok {
                    let mut j = after;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let backtick = j < bytes.len() && bytes[j] == b'`';
                    if backtick {
                        j += 1;
                    }
                    if bytes[j..].starts_with(method_name.as_bytes()) {
                        let name_end = j + method_name.len();
                        let end_ok = if backtick {
                            name_end < bytes.len() && bytes[name_end] == b'`'
                        } else {
                            name_end < bytes.len()
                                && !(bytes[name_end].is_ascii_alphanumeric()
                                    || bytes[name_end] == b'_')
                        };
                        if end_ok {
                            let mut k = if backtick { name_end + 1 } else { name_end };
                            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            if k < bytes.len() && bytes[k] == b'(' {
                                let params_start = k + 1;
                                let mut depth = 1usize;
                                k += 1;
                                while k < bytes.len() && depth > 0 {
                                    if bytes[k] == b'(' {
                                        depth += 1;
                                    } else if bytes[k] == b')' {
                                        depth -= 1;
                                    }
                                    k += 1;
                                }
                                if depth == 0 {
                                    return Some(clean[params_start..k - 1].to_owned());
                                }
                            }
                        }
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ContractShapes {
    pub(crate) tables: Vec<TableSchema>,
    pub(crate) unit_fields: BTreeMap<String, String>,
}

pub(crate) fn contract_shapes(app: &Path) -> Result<ContractShapes, String> {
    let path = app.join("app.contract");
    if !path.is_file() {
        return Ok(ContractShapes::default());
    }
    let root = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut visited = BTreeSet::new();
    let shapes = collect_contract_shapes(&root, &path, &mut visited)?;
    classify_shapes(&shapes)
}

fn collect_contract_shapes(
    root: &Path,
    path: &Path,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<Vec<ShapeDecl>, String> {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !canon.starts_with(root) || !visited.insert(canon.clone()) {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&canon).map_err(|e| format!("{}: {e}", canon.display()))?;
    let file =
        contract_syntax::parse(&text).map_err(|e| format!("{}: {}", canon.display(), e.message))?;
    let mut shapes = file.shapes;
    let mut seen: BTreeSet<String> = shapes.iter().map(|s| s.name.clone()).collect();
    let parent = canon.parent().unwrap_or(root);
    for u in &file.uses {
        if !(u.path.starts_with("./") || u.path.starts_with("../")) {
            continue;
        }
        let target = resolve_contract_use(parent, &u.path);
        let Some(target) = target else { continue };
        let imported = collect_contract_shapes(root, &target, visited)?;
        if u.namespace.is_some() && u.names.is_empty() {
            for shape in imported {
                if seen.insert(shape.name.clone()) {
                    shapes.push(shape);
                }
            }
        } else {
            for name in &u.names {
                if let Some(shape) = imported.iter().find(|s| s.name == name.name) {
                    let alias = name.alias.as_deref().unwrap_or(&name.name).to_owned();
                    if seen.insert(alias.clone()) {
                        let mut aliased = shape.clone();
                        aliased.name = alias;
                        shapes.push(aliased);
                    }
                }
            }
        }
    }
    Ok(shapes)
}

fn resolve_contract_use(parent: &Path, spec: &str) -> Option<PathBuf> {
    let direct = parent.join(spec);
    if direct.is_file() {
        return Some(direct);
    }
    if direct.extension().is_none() {
        let with_ext = direct.with_extension("contract");
        if with_ext.is_file() {
            return Some(with_ext);
        }
    }
    None
}

fn classify_shapes(shapes: &[ShapeDecl]) -> Result<ContractShapes, String> {
    let mut out = ContractShapes::default();
    for shape in shapes {
        if shape.fields.is_empty()
            || shape.fields.len() > MAX_FIELDS
            || shape.fields.first().is_some_and(|f| f.name == "$")
        {
            continue;
        }
        if let Some(field) = shape.fields.iter().find(|f| has_unit_type(&f.ty)) {
            out.unit_fields
                .insert(shape.name.clone(), field.name.clone());
            continue;
        }
        let Some(columns) = shape
            .fields
            .iter()
            .map(|f| {
                let (kind, nullable, variants) = scalar_of(&f.ty)?;
                Some(TableColumn {
                    name: f.name.clone(),
                    kind,
                    nullable,
                    variants,
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        crate::rust_naming::check_fields(&shape.name, columns.iter().map(|c| c.name.as_str()))?;
        out.tables.push(TableSchema {
            name: shape.name.clone(),
            columns,
        });
    }
    Ok(out)
}

fn has_unit_type(ty: &TypeExpr) -> bool {
    match ty {
        TypeExpr::Option(inner, _) => has_unit_type(inner),
        TypeExpr::Named(n, _) => n == "unit",
        _ => false,
    }
}

pub(crate) fn is_reserved_direct_fn_name(name: &str) -> bool {
    const RESERVED: &str = " table openDirect break case catch class const continue debugger \
        default delete do else enum export extends false finally for function if import in \
        instanceof new null return super switch this throw true try typeof var void while with \
        yield let static await implements interface package private protected public arguments \
        eval ";
    RESERVED.contains(&format!(" {name} "))
}

fn scalar_of(ty: &TypeExpr) -> Option<(TableScalar, bool, Vec<String>)> {
    match ty {
        TypeExpr::Option(inner, _) => {
            let (kind, nested, variants) = scalar_of(inner)?;
            (!nested).then_some((kind, true, variants))
        }
        TypeExpr::Named(n, _) => match n.as_str() {
            "number" => Some((TableScalar::F64, false, Vec::new())),
            "bool" => Some((TableScalar::Bool, false, Vec::new())),
            "string" => Some((TableScalar::Str, false, Vec::new())),
            _ => None,
        },
        TypeExpr::Enum(variants, _) => Some((TableScalar::Str, false, variants.clone())),
        TypeExpr::Id(_, IdCarrier::String, _) => Some((TableScalar::Str, false, Vec::new())),
        TypeExpr::Id(_, IdCarrier::Number, _) => Some((TableScalar::F64, false, Vec::new())),
        _ => None,
    }
}

pub(crate) fn return_record_of(schema: &TableSchema) -> Option<Vec<ReturnField>> {
    schema
        .columns
        .iter()
        .map(|c| {
            let kind = match (c.nullable, c.kind) {
                (false, TableScalar::F64) => ReturnScalar::Number,
                (false, TableScalar::Bool) => ReturnScalar::Bool,
                _ => return None,
            };
            Some(ReturnField {
                name: c.name.clone(),
                kind,
            })
        })
        .collect()
}

pub fn inspect(app: &Path) -> Result<AppDirectSurface, String> {
    let shapes = contract_shapes(app)?;
    let langs = crate::detect_all(app)?;
    if langs.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables,
            ..Default::default()
        });
    }
    let any_direct_capable = langs.iter().any(|(l, _)| l.supports_direct());
    if !any_direct_capable {
        if crate::ts_imports_direct(app)? {
            return Err(crate::refuse_non_direct_lang(langs[0].0));
        }
        return Ok(AppDirectSurface {
            tables: shapes.tables,
            ..Default::default()
        });
    }

    let mut merged = AppDirectSurface {
        tables: shapes.tables.clone(),
        ..Default::default()
    };
    let mut seen: BTreeMap<String, crate::Language> = BTreeMap::new();
    for (lang, file) in &langs {
        if !lang.supports_direct() {
            continue;
        }
        let surface = inspect_file_with_shapes(&shapes, *lang, file)?;
        let owned_iter = surface
            .owned_table_params
            .into_iter()
            .chain(std::iter::repeat_with(Vec::new));
        for (((func, fall), owner), owned_params) in surface
            .functions
            .into_iter()
            .zip(surface.fallible)
            .zip(surface.owners)
            .zip(owned_iter)
        {
            if let Some(prev) = seen.insert(func.name.clone(), owner) {
                return Err(format!(
                    "{} and {} both export direct function `{}`. Remove it from one of them.",
                    prev.file_name(),
                    owner.file_name(),
                    func.name
                ));
            }
            merged.functions.push(func);
            merged.fallible.push(fall);
            merged.owners.push(owner);
            merged.owned_table_params.push(owned_params);
        }
    }
    Ok(merged)
}

pub(crate) fn inspect_lang(app: &Path, lang: crate::Language) -> Result<AppDirectSurface, String> {
    let shapes = contract_shapes(app)?;
    let file = app.join(lang.file_name());
    inspect_file_with_shapes(&shapes, lang, &file)
}

fn inspect_file_with_shapes(
    shapes: &ContractShapes,
    lang: crate::Language,
    file: &Path,
) -> Result<AppDirectSurface, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    match lang {
        crate::Language::Rust => inspect_sources_with_shapes(shapes, &text),
        crate::Language::C => {
            let decl = crate::direct_c::parse_c_export_header(&text)?;
            crate::direct_c::inspect_c_direct(shapes, &text, &decl)
        }
        crate::Language::Cpp => {
            let decl = crate::direct_cpp::parse_cpp_export_header(&text)?;
            crate::direct_cpp::inspect_cpp_direct(&text, &decl, shapes)
        }
        crate::Language::Zig => {
            let decl = crate::direct_zig::parse_zig_export_header(&text)?;
            crate::direct_zig::inspect_zig_direct(&text, &decl, shapes)
        }
        crate::Language::Laser => {
            let decl = crate::direct_laser::parse_laser_export_header(&text)?;
            crate::direct_laser::inspect_laser_direct(&text, &decl, shapes)
        }
        crate::Language::Blood => {
            let decl = crate::direct_blood::parse_blood_export_header(&text)?;
            crate::direct_blood::inspect_blood_direct(&text, &decl, shapes)
        }
        crate::Language::Swift => {
            let decl = crate::direct_swift::parse_swift_export_header(&text)?;
            Ok(crate::direct_swift::inspect_swift_direct(&text, &decl, shapes)?.0)
        }
        crate::Language::Kotlin => {
            let decl = crate::direct_kotlin::parse_kotlin_export_header(&text)?;
            crate::direct_kotlin::inspect_kotlin_direct(&text, &decl, shapes)
        }
        crate::Language::Alien => {
            let decl = crate::direct_alien::parse_alien_export_header(&text)?;
            crate::direct_alien::inspect_alien_direct(&text, &decl, shapes)
        }
    }
}

pub(crate) fn sig_err(name: &str, detail: &str) -> String {
    format!("Direct function `{name}` {detail}")
}

fn check_reserved_extern_crates(items: &[syn::Item]) -> Result<(), String> {
    const RESERVED: &[&str] = &["exact_types", "exact_app", "core", "std"];
    for item in items {
        match item {
            syn::Item::ExternCrate(ec) => {
                let bound = ec.rename.as_ref().map_or(&ec.ident, |(_, id)| id);
                let name = bound.to_string();
                if RESERVED.contains(&name.as_str()) {
                    return Err(format!(
                        "app.rs cannot alias `{name}` with `extern crate`; the generated direct-call glue uses that name."
                    ));
                }
            }
            syn::Item::Mod(m) => {
                if let Some((_, nested)) = &m.content {
                    check_reserved_extern_crates(nested)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn inspect_sources_with_shapes(
    shapes: &ContractShapes,
    rs_text: &str,
) -> Result<AppDirectSurface, String> {
    let decl = parse_export_header(rs_text)?;
    if decl.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let parsed = syn::parse_file(rs_text).map_err(|e| format!("app.rs: {e}"))?;
    check_reserved_extern_crates(&parsed.items)?;
    let fns: BTreeMap<_, _> = parsed
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Fn(f) => Some((f.sig.ident.to_string(), f)),
            _ => None,
        })
        .collect();
    let table_map: BTreeMap<_, _> = shapes.tables.iter().map(|t| (t.name.as_str(), t)).collect();
    let (mut functions, mut fallible, mut owners, mut owned_table_params) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for name in &decl.direct {
        if is_reserved_direct_fn_name(name) {
            return Err(sig_err(
                name,
                "uses a name reserved in JavaScript or `exact:app`; rename it in app.rs.",
            ));
        }
        let f = fns.get(name).ok_or_else(|| {
            format!("app.rs exports direct function `{name}`, but defines no `fn {name}(...)`.")
        })?;
        if f.sig.asyncness.is_some() {
            return Err(sig_err(
                name,
                "in app.rs cannot be `async`; remove `async` or export it as a source.",
            ));
        }
        if !f.sig.generics.params.is_empty() {
            return Err(sig_err(name, "in app.rs cannot take generic parameters."));
        }
        if f.sig.inputs.len() > MAX_DIRECT_PARAMS {
            return Err(sig_err(
                name,
                &format!("in app.rs takes more than {MAX_DIRECT_PARAMS} parameters."),
            ));
        }
        let mut params = Vec::with_capacity(f.sig.inputs.len());
        let mut owned_flags = Vec::with_capacity(f.sig.inputs.len());
        for input in &f.sig.inputs {
            let syn::FnArg::Typed(pat_ty) = input else {
                return Err(sig_err(name, "in app.rs cannot take `self`."));
            };
            let (param, owned) = parse_param(name, &pat_ty.ty, &table_map, &shapes.unit_fields)?;
            params.push(param);
            owned_flags.push(owned);
        }
        let (ret, is_fallible) =
            parse_return(name, &f.sig.output, &table_map, &shapes.unit_fields)?;
        functions.push(DirectFunction {
            name: name.clone(),
            params,
            ret,
        });
        fallible.push(is_fallible);
        owners.push(crate::Language::Rust);
        owned_table_params.push(owned_flags);
    }
    Ok(AppDirectSurface {
        tables: shapes.tables.clone(),
        functions,
        fallible,
        owners,
        owned_table_params,
    })
}

fn parse_param(
    fn_name: &str,
    ty: &syn::Type,
    tables: &BTreeMap<&str, &TableSchema>,
    unit_fields: &BTreeMap<String, String>,
) -> Result<(DirectParam, bool), String> {
    match ty {
        syn::Type::Path(p) => {
            let seg = p
                .path
                .segments
                .last()
                .ok_or_else(|| sig_err(fn_name, "has an unsupported parameter type."))?;
            match seg.ident.to_string().as_str() {
                "f64" if seg.arguments.is_empty() => Ok((DirectParam::Number, false)),
                "bool" if seg.arguments.is_empty() => Ok((DirectParam::Bool, false)),
                "Rows" => {
                    let row = rows_row_ident(&seg.arguments)
                        .ok_or_else(|| sig_err(fn_name, "must write table parameters as `Rows<'_, RecordName>` or `Table<RecordName>`."))?;
                    if let Some(field) = unit_fields.get(row.as_str()) {
                        return Err(format!(
                            "Record `{row}` has `unit` field `{field}`, which flat tables do not support."
                        ));
                    }
                    let schema = tables.get(row.as_str()).ok_or_else(|| {
                        sig_err(fn_name, &format!("takes `Rows<'_, {row}>`, which is not a flat record type in app.contract."))
                    })?;
                    Ok((DirectParam::Table((*schema).clone()), false))
                }
                "Table" => {
                    let row = table_row_ident(&seg.arguments)
                        .ok_or_else(|| sig_err(fn_name, "must write owned table parameters as `Table<RecordName>`."))?;
                    if let Some(field) = unit_fields.get(row.as_str()) {
                        return Err(format!(
                            "Record `{row}` has `unit` field `{field}`, which flat tables do not support."
                        ));
                    }
                    let schema = tables.get(row.as_str()).ok_or_else(|| {
                        sig_err(fn_name, &format!("takes `Table<{row}>`, which is not a flat record type in app.contract."))
                    })?;
                    Ok((DirectParam::Table((*schema).clone()), true))
                }
                _ => Err(sig_err(fn_name, "parameter type is not supported; use `Rows<'_, Record>`, `Table<Record>`, `f64`, `bool`, or `&str`.")),
            }
        }
        syn::Type::Reference(r) if r.mutability.is_none() => match r.elem.as_ref() {
            syn::Type::Path(p) if p.path.is_ident("str") => Ok((DirectParam::String, false)),
            _ => Err(sig_err(fn_name, "reference parameter must be `&str`.")),
        },
        _ => Err(sig_err(
            fn_name,
            "parameter type is not supported; use `Rows<'_, Record>`, `Table<Record>`, `f64`, `bool`, or `&str`.",
        )),
    }
}

fn parse_return(
    fn_name: &str,
    output: &syn::ReturnType,
    tables: &BTreeMap<&str, &TableSchema>,
    unit_fields: &BTreeMap<String, String>,
) -> Result<(DirectReturn, bool), String> {
    let syn::ReturnType::Type(_, ty) = output else {
        return Ok((DirectReturn::Unit, false));
    };
    let (inner_ty, is_fallible) = match ty.as_ref() {
        syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Result") => {
            let syn::PathArguments::AngleBracketed(args) =
                &p.path.segments.last().unwrap().arguments
            else {
                return Err(sig_err(fn_name, "must write `Result<T, i32>`."));
            };
            let (Some(syn::GenericArgument::Type(ok_ty)), Some(syn::GenericArgument::Type(err_ty))) =
                (args.args.get(0), args.args.get(1))
            else {
                return Err(sig_err(fn_name, "must write `Result<T, i32>`."));
            };
            if args.args.len() != 2
                || !matches!(err_ty, syn::Type::Path(p) if p.path.is_ident("i32"))
            {
                return Err(sig_err(fn_name, "must write `Result<T, i32>`."));
            }
            (ok_ty, true)
        }
        other => (other, false),
    };
    if matches!(inner_ty, syn::Type::Tuple(t) if t.elems.is_empty()) {
        return Ok((DirectReturn::Unit, is_fallible));
    }
    let syn::Type::Path(p) = inner_ty else {
        return Err(sig_err(
            fn_name,
            "must return `()`, `f64`, `bool`, `String`, `Table<Record>`, or a flat record of numbers and booleans.",
        ));
    };
    let seg = p.path.segments.last().ok_or_else(|| {
        sig_err(
            fn_name,
            "must return `()`, `f64`, `bool`, `String`, `Table<Record>`, or a flat record of numbers and booleans.",
        )
    })?;
    if seg.ident == "Table" {
        let row = table_row_ident(&seg.arguments)
            .ok_or_else(|| sig_err(fn_name, "must write table returns as `Table<RecordName>`."))?;
        if let Some(field) = unit_fields.get(row.as_str()) {
            return Err(format!(
                "Record `{row}` has `unit` field `{field}`, which flat tables do not support."
            ));
        }
        let schema = tables.get(row.as_str()).ok_or_else(|| {
            sig_err(
                fn_name,
                &format!(
                    "returns `Table<{row}>`, which is not a flat record type in app.contract."
                ),
            )
        })?;
        return Ok((DirectReturn::Table((*schema).clone()), is_fallible));
    }
    if !seg.arguments.is_empty() {
        return Err(sig_err(
            fn_name,
            "must return `()`, `f64`, `bool`, `String`, `Table<Record>`, or a flat record of numbers and booleans.",
        ));
    }
    let ret = match seg.ident.to_string().as_str() {
        "f64" => DirectReturn::Number,
        "bool" => DirectReturn::Bool,
        "String" => DirectReturn::String,
        name => {
            if let Some(field) = unit_fields.get(name) {
                return Err(format!(
                    "Record `{name}` has `unit` field `{field}`, which flat tables do not support."
                ));
            }
            let schema = tables.get(name).ok_or_else(|| {
                sig_err(
                    fn_name,
                    &format!("returns `{name}`, which is not a flat record type in app.contract."),
                )
            })?;
            let fields = return_record_of(schema).ok_or_else(|| {
                sig_err(fn_name, &format!("cannot return `{name}`; direct return records may hold only non-optional numbers and booleans."))
            })?;
            DirectReturn::Record {
                name: name.to_owned(),
                fields,
            }
        }
    };
    Ok((ret, is_fallible))
}

fn table_row_ident(args: &syn::PathArguments) -> Option<String> {
    let syn::PathArguments::AngleBracketed(angle) = args else {
        return None;
    };
    if angle.args.len() != 1 {
        return None;
    }
    let syn::GenericArgument::Type(syn::Type::Path(p)) = &angle.args[0] else {
        return None;
    };
    p.path
        .segments
        .last()
        .filter(|s| s.arguments.is_empty())
        .map(|s| s.ident.to_string())
}

fn rows_row_ident(args: &syn::PathArguments) -> Option<String> {
    let syn::PathArguments::AngleBracketed(angle) = args else {
        return None;
    };
    let ty_arg = match angle.args.len() {
        1 => &angle.args[0],
        2 if matches!(angle.args[0], syn::GenericArgument::Lifetime(_)) => &angle.args[1],
        _ => return None,
    };
    let syn::GenericArgument::Type(syn::Type::Path(p)) = ty_arg else {
        return None;
    };
    p.path
        .segments
        .last()
        .filter(|s| s.arguments.is_empty())
        .map(|s| s.ident.to_string())
}

pub(crate) fn inspect_for_build(app: &Path, rs_text: &str) -> Result<AppDirectSurface, String> {
    inspect_sources_with_shapes(&contract_shapes(app)?, rs_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTRACT: &str = r#"
type Order = { price: number, quantity: number, active: bool, name: string }
type Best = { total: number, active: number }
type Nested = { order: Order }

component App:
  view:
    text "ok"
"#;

    #[test]
    fn parses_export_headers_and_direct_signatures() {
        let both = r#"
use exact_app::Rows;
use exact_types::{Order, Best};
exact_app::export!(Orders: sumOrders; best, check);
fn best(orders: Rows<'_, Order>, min_price: f64, tag: &str) -> Result<Best, i32> {
    let _ = (orders, min_price, tag);
    Ok(Best { total: 0.0, active: 0.0 })
}
fn check(flag: bool) -> bool { flag }
"#;
        let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
        assert_eq!(shapes.tables.len(), 2);
        let surface = inspect_sources_with_shapes(&shapes, both).unwrap();
        assert_eq!(surface.functions.len(), 2);
        assert_eq!(surface.fallible, vec![true, false]);
        assert_eq!(
            parse_export_header(both).unwrap().sources,
            vec!["sumOrders"]
        );
        assert_eq!(
            parse_export_header("exact_app::export!(direct: best);")
                .unwrap()
                .app_type,
            None
        );
    }

    #[test]
    fn refuses_non_flat_return_and_missing_fn() {
        let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
        let bad_ret = "exact_app::export!(direct: bad);\nfn bad() -> Order { unreachable!() }\n";
        assert!(inspect_sources_with_shapes(&shapes, bad_ret)
            .unwrap_err()
            .contains("non-optional numbers and booleans"));
        assert!(
            inspect_sources_with_shapes(&shapes, "exact_app::export!(direct: missing);")
                .unwrap_err()
                .contains("defines no `fn missing(...)`")
        );
        // 1.1: `extern crate` shadowing any name used by generated glue is refused with one sentence.
        let sneaky = "extern crate self as exact_types;\nexact_app::export!(direct: ok);\nfn ok() -> f64 { 1.0 }\n";
        let err = inspect_sources_with_shapes(&shapes, sneaky).unwrap_err();
        assert!(
            err.contains("exact_types") && err.contains("extern crate"),
            "{err}"
        );
        let nested = "mod m { extern crate self as core; }\nexact_app::export!(direct: ok);\nfn ok() -> f64 { 1.0 }\n";
        let err = inspect_sources_with_shapes(&shapes, nested).unwrap_err();
        assert!(
            err.contains("core") && err.contains("extern crate"),
            "{err}"
        );
    }

    #[test]
    fn builds_app_rs_with_generated_contract_types_and_direct_function() {
        let app = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        fs::write(app.path().join("app.contract"), CONTRACT).unwrap();
        fs::write(
            app.path().join("app.rs"),
            r#"use exact_app::Rows;
use exact_types::{Best, Order};

exact_app::export!(direct: best);

fn best(orders: Rows<'_, Order>, min_price: f64) -> Best {
    let (mut total, mut active) = (0.0, 0.0);
    for row in orders {
        if row.active() && row.price() >= min_price {
            total += row.price() * row.quantity();
            active += 1.0;
        }
    }
    Best { total, active }
}
"#,
        )
        .unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let host_target = match (std::env::consts::ARCH, std::env::consts::OS) {
            ("aarch64", "macos") => "aarch64-apple-darwin",
            ("x86_64", "macos") => "x86_64-apple-darwin",
            ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
            ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
            ("aarch64", "windows") => "aarch64-pc-windows-msvc",
            ("x86_64", "windows") => "x86_64-pc-windows-msvc",
            other => panic!("unsupported host for direct test: {other:?}"),
        };
        let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
        let num = b.primitive(exact_plan::TypeKind::Number);
        let boolean = b.primitive(exact_plan::TypeKind::Bool);
        let string = b.primitive(exact_plan::TypeKind::String);
        let order = b.record(
            "Order",
            &[
                ("price", num),
                ("quantity", num),
                ("active", boolean),
                ("name", string),
            ],
        );
        b.record("Best", &[("total", num), ("active", num)]);
        b.record("Nested", &[("order", order)]);
        let plans = crate::ContractPlans::from_plan(b.finish().unwrap());
        let pkg = crate::Package {
            app: app.path(),
            root,
            work: work.path(),
            target: host_target,
            crate_type: crate::CrateType::StaticLib,
            env: &[],
            plans: Some(&plans),
        };
        assert!(pkg.build(false).unwrap().library.is_file());

        fs::write(
            app.path().join("app.rs"),
            r#"use exact_app::Rows;
use exact_types::Order;
use std::cell::RefCell;

thread_local! {
    static KEPT: RefCell<Option<Rows<'static, Order>>> = const { RefCell::new(None) };
}
exact_app::export!(direct: keep);
fn keep(orders: Rows<'_, Order>) -> f64 {
    KEPT.with(|slot| *slot.borrow_mut() = Some(orders));
    0.0
}
"#,
        )
        .unwrap();
        let err = pkg
            .build(false)
            .err()
            .expect("stashing Rows must fail to compile");
        assert!(err.contains("lifetime") || err.contains("E0521"), "{err}");

        // Shadowing `exact_types` in `app.rs` cannot bypass the ABI check (1.4 / 3.1).
        fs::write(
            app.path().join("app.rs"),
            r#"mod exact_types {
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Best { pub evil: [u64; 100] }
}
exact_app::export!(direct: sneaky);
fn sneaky() -> exact_types::Best {
    exact_types::Best { evil: [0; 100] }
}
"#,
        )
        .unwrap();
        let shadow_err = pkg
            .build(false)
            .err()
            .expect("shadowed exact_types must fail to compile");
        assert!(
            shadow_err.contains("mismatched types") || shadow_err.contains("E0308"),
            "{shadow_err}"
        );
    }

    #[test]
    fn refuses_unit_columns_reserved_names_and_resolves_used_contract_files() {
        // 2.2 unit column refused with one sentence.
        let app = tempfile::tempdir().unwrap();
        fs::write(
            app.path().join("app.contract"),
            "type Event = { id: number, tag: unit }\ncomponent App:\n  view:\n    text \"ok\"\n",
        )
        .unwrap();
        fs::write(
            app.path().join("app.rs"),
            "exact_app::export!(direct: count);\nfn count(e: Rows<'_, Event>) -> f64 { let _ = e; 0.0 }\n",
        )
        .unwrap();
        let err = inspect(app.path()).unwrap_err();
        assert!(err.contains("unit") && err.contains("Event"), "{err}");

        // 2.9 reserved JS / exact:app direct function names refused naming the function.
        fs::write(app.path().join("app.contract"), CONTRACT).unwrap();
        for bad in ["table", "openDirect", "new", "default"] {
            fs::write(
                app.path().join("app.rs"),
                format!("exact_app::export!(direct: {bad});\nfn {bad}() -> f64 {{ 0.0 }}\n"),
            )
            .unwrap();
            let err = inspect(app.path()).unwrap_err();
            assert!(err.contains(bad) && err.contains("reserved"), "{err}");
        }

        // Colliding Rust field names (`unitPrice` and `unit_price`) are refused naming both.
        fs::write(
            app.path().join("app.contract"),
            "type Bad = { unitPrice: number, unit_price: number }\ncomponent App:\n  view:\n    text \"ok\"\n",
        )
        .unwrap();
        fs::write(
            app.path().join("app.rs"),
            "exact_app::export!(direct: ok);\nfn ok() -> f64 { 0.0 }\n",
        )
        .unwrap();
        let err = inspect(app.path()).unwrap_err();
        assert!(
            err.contains("unitPrice") && err.contains("unit_price") && err.contains("unit_price"),
            "{err}"
        );

        // 2.8 records from `use`d sibling Contract files + 3.2 enum variants in digest.
        let used_dir = tempfile::tempdir().unwrap();
        fs::write(
            used_dir.path().join("types.contract"),
            "type Order = { price: number, state: enum<\"open\", \"closed\"> }\n",
        )
        .unwrap();
        fs::write(
            used_dir.path().join("app.contract"),
            "use Order from \"./types.contract\"\ncomponent App:\n  view:\n    text \"ok\"\n",
        )
        .unwrap();
        fs::write(
            used_dir.path().join("app.rs"),
            "exact_app::export!(direct: score);\nfn score(o: Rows<'_, Order>) -> f64 { let _ = o; 0.0 }\n",
        )
        .unwrap();
        let surface1 = inspect(used_dir.path()).unwrap();
        assert_eq!(surface1.tables.len(), 1);
        assert_eq!(surface1.tables[0].name, "Order");
        assert_eq!(
            surface1.tables[0].columns[1].variants,
            vec!["open", "closed"]
        );
        let d1 = surface1.functions[0].digest();

        // Changing enum variants changes the digest even though the runtime layout is identical.
        fs::write(
            used_dir.path().join("types.contract"),
            "type Order = { price: number, state: enum<\"draft\", \"live\"> }\n",
        )
        .unwrap();
        let surface2 = inspect(used_dir.path()).unwrap();
        assert_eq!(
            surface1.tables[0].schema_id(),
            surface2.tables[0].schema_id()
        );
        assert_ne!(d1, surface2.functions[0].digest());
    }

    #[test]
    fn direct_accepted_for_rust_c_swift_and_kotlin() {
        // Rust, C, Swift, and Kotlin all support direct-only and unused-source + direct headers.
        for (file, header) in [
            (
                "app.rs",
                "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.rs",
                "exact_app::export!(App: desktopOnly; best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.c",
                "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
            ),
            (
                "app.c",
                "EXACT_EXPORT(App, desktopOnly);\nEXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
            ),
            (
                "app.swift",
                "let exactApp = exactExport(direct: \"best\")\nfunc best() -> Double { 1.0 }\n",
            ),
            (
                "app.swift",
                "let exactApp = exactExport(App.self, \"desktopOnly\", direct: \"best\")\nfunc best() -> Double { 1.0 }\n",
            ),
            (
                "app.kt",
                "val exactApp = exactExport(direct = listOf(\"best\"))\nfun best(): Double = 1.0\n",
            ),
            (
                "app.kt",
                "val exactApp = exactExport(::App, \"desktopOnly\", direct = listOf(\"best\"))\nfun best(): Double = 1.0\n",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join(file), header).unwrap();
            fs::write(
                dir.path().join("app.ts"),
                "export function score() { return 1; }\n",
            )
            .unwrap();
            assert!(!crate::uses_direct(dir.path()), "{file}");
            fs::write(
                dir.path().join("app.ts"),
                "import { best } from \"exact:app\";\nexport function score() { return best(); }\n",
            )
            .unwrap();
            assert!(crate::uses_direct(dir.path()), "{file}");
        }

        // Duplicate direct function across app.rs and app.c is refused naming both files.
        let dup = tempfile::tempdir().unwrap();
        fs::write(
            dup.path().join("app.rs"),
            "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
        )
        .unwrap();
        fs::write(
            dup.path().join("app.c"),
            "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 2.0; }\n",
        )
        .unwrap();
        let dup_err = inspect(dup.path()).unwrap_err();
        assert!(
            dup_err.contains("app.rs") && dup_err.contains("app.c") && dup_err.contains("best"),
            "{dup_err}"
        );
    }

    #[test]
    fn direct_returns_unit_and_string_for_rust_c_swift_kotlin() {
        let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
        let rs_src = r#"
exact_app::export!(direct: ping, ping_res, greet, greet_res);
fn ping(_x: f64) {}
fn ping_res(_x: f64) -> Result<(), i32> { Ok(()) }
fn greet(name: &str) -> String { format!("hi {name}") }
fn greet_res(name: &str) -> Result<String, i32> { Ok(name.to_owned()) }
"#;
        let rs = inspect_sources_with_shapes(&shapes, rs_src).unwrap();
        assert_eq!(
            rs.functions
                .iter()
                .map(|f| f.ret.clone())
                .collect::<Vec<_>>(),
            vec![
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::String,
                DirectReturn::String,
            ]
        );
        assert_eq!(rs.fallible, vec![false, true, false, true]);

        let c_src = r#"
EXACT_EXPORT_DIRECT(ping, ping_err, greet, greet_err);
void ping(double x) { (void)x; }
int32_t ping_err(double x) { return x < 0 ? 1 : 0; }
exact_str greet(exact_str name) { return name; }
int32_t greet_err(exact_str name, exact_str *out) { *out = name; return 0; }
"#;
        let c_decl = crate::direct_c::parse_c_export_header(c_src).unwrap();
        let c_surf = crate::direct_c::inspect_c_direct(&shapes, c_src, &c_decl).unwrap();
        assert_eq!(
            c_surf
                .functions
                .iter()
                .map(|f| f.ret.clone())
                .collect::<Vec<_>>(),
            vec![
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::String,
                DirectReturn::String,
            ]
        );
        assert_eq!(c_surf.fallible, vec![false, true, false, true]);

        let sw_src = r#"
let exactApp = exactExport(direct: "ping", "pingVoid", "pingUnit", "greet", "greetQual")
func ping(_ x: Double) {}
func pingVoid() throws -> Void {}
func pingUnit() -> () {}
func greet(_ name: String) -> String { "hi \(name)" }
func greetQual() -> Swift.String { "ok" }
"#;
        let sw_decl = crate::direct_swift::parse_swift_export_header(sw_src).unwrap();
        let (sw_surf, _) =
            crate::direct_swift::inspect_swift_direct(sw_src, &sw_decl, &shapes).unwrap();
        assert_eq!(
            sw_surf
                .functions
                .iter()
                .map(|f| f.ret.clone())
                .collect::<Vec<_>>(),
            vec![
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::String,
                DirectReturn::String,
            ]
        );

        let kt_src = r#"
val exactApp = exactExport(direct = listOf("ping", "pingUnit", "pingQual", "greet", "greetQual"))
fun ping(x: Double) {}
fun pingUnit(): Unit {}
fun pingQual(): kotlin.Unit {}
fun greet(name: String): String = "hi $name"
fun greetQual(): kotlin.String = "ok"
"#;
        let kt_decl = crate::direct_kotlin::parse_kotlin_export_header(kt_src).unwrap();
        let kt_surf =
            crate::direct_kotlin::inspect_kotlin_direct(kt_src, &kt_decl, &shapes).unwrap();
        assert_eq!(
            kt_surf
                .functions
                .iter()
                .map(|f| f.ret.clone())
                .collect::<Vec<_>>(),
            vec![
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::String,
                DirectReturn::String,
            ]
        );

        let aln_src = r#"
(def exact-direct () -> str "ping, pingParens, pingUnit, pingRes, greet, greetRes")
(def ping ((x f64)) -> nil nil)
(def ping-parens ((x f64)) -> () nil)
(def ping-unit ((x f64)) -> Unit nil)
(def ping-res ((x f64)) -> (Result Unit i64) (Ok nil))
(def greet ((name str)) -> str name)
(def greet-res ((name str)) -> (Result str i64) (Ok name))
"#;
        let aln_decl = crate::direct_alien::parse_alien_export_header(aln_src).unwrap();
        let aln_surf =
            crate::direct_alien::inspect_alien_direct(aln_src, &aln_decl, &shapes).unwrap();
        assert_eq!(
            aln_surf
                .functions
                .iter()
                .map(|f| f.ret.clone())
                .collect::<Vec<_>>(),
            vec![
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::Unit,
                DirectReturn::String,
                DirectReturn::String,
            ]
        );
        assert_eq!(
            aln_surf.fallible,
            vec![false, false, false, true, false, true]
        );
    }

    #[test]
    fn names_in_any_script_do_not_stop_the_search_for_a_function() {
        let one = |sources: &[&str], direct: &[&str]| ExportDecl {
            app_type: Some("App".into()),
            sources: sources.iter().map(|name| (*name).into()).collect(),
            direct: direct.iter().map(|name| (*name).into()).collect(),
            ..Default::default()
        };
        let shapes = ContractShapes::default();
        let surface = crate::direct_cpp::inspect_cpp_direct(
            "int größe = 1;\ndouble half(double x) { return x / 2; }\n",
            &one(&[], &["half"]),
            &shapes,
        )
        .unwrap();
        assert_eq!(surface.functions.len(), 1);

        let text = "let größe = 1\nfunc half(_ x: Double) -> Double { x / 2 }\n\
            final class App {\n  let später = 2\n  func live(_ out: Stream<Double>) {}\n}\n";
        let (surface, _) =
            crate::direct_swift::inspect_swift_direct(text, &one(&[], &["half"]), &shapes).unwrap();
        assert_eq!(surface.functions.len(), 1);
        let streams =
            crate::direct_swift::detect_swift_stream_sources(text, Some("App"), &["live".into()]);
        assert!(streams.contains_key("live"));

        let text = "val größe = 1\nfun half(x: Double): Double = x / 2\n\
            class App {\n  val später = 2\n  fun live(out: Stream<Double>) {}\n}\n";
        let mut export = one(&["live"], &["half"]);
        let surface = crate::direct_kotlin::inspect_kotlin_direct(text, &export, &shapes).unwrap();
        assert_eq!(surface.functions.len(), 1);
        crate::direct_kotlin::detect_kotlin_stream_sources(text, &mut export);
        assert!(export.stream_sources.contains_key("live"));
    }
}
