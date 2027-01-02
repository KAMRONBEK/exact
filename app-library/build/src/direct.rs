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
    pub(crate) package: Option<String>,
    pub app_type: Option<String>,
    pub sources: Vec<String>,
    pub direct: Vec<String>,
    /// A complete signature gives a sender or a single answer. Missing keys are unknown.
    pub stream_sources: BTreeMap<String, Option<crate::ir::StreamSourceIr>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppDirectSurface {
    pub tables: Vec<TableSchema>,
    pub functions: Vec<DirectFunction>,
    pub(crate) fallible: Vec<bool>,
    /// Index in manifest build order for each direct function.
    pub owners: Vec<usize>,
    /// Parallel to `functions[i].params`: `true` when the language takes owned `Table<R>`,
    /// `false` for borrowed `Rows<'_, R>` or scalar parameters.
    pub(crate) owned_table_params: Vec<Vec<bool>>,
}

impl ExportDecl {
    pub(crate) fn for_entry(mut self, file: &Path) -> Self {
        if let Some(package) = crate::provider_package(file) {
            self.package = Some(package.clone());
            for name in &mut self.sources {
                *name = crate::qualified_source(&package, name);
            }
            self.stream_sources = self
                .stream_sources
                .into_iter()
                .map(|(name, mode)| (crate::qualified_source(&package, &name), mode))
                .collect();
        }
        self
    }
}

pub(crate) fn parse_export_header(text: &str) -> Result<ExportDecl, String> {
    rust_exports(text, None, &crate::host_target())
}

pub(crate) fn rust_exports(
    text: &str,
    app: Option<&Path>,
    target: &str,
) -> Result<ExportDecl, String> {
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
    let stream_sources =
        crate::rust_streams::detect(text, app_type.as_deref(), &sources, app, target);
    Ok(ExportDecl {
        package: None,
        app_type,
        sources,
        direct,
        stream_sources,
    })
}

pub(crate) fn classify_stream_param_type(ty: &syn::Type) -> Option<crate::ir::StreamSourceIr> {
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
    let refused = |e: &contract_syntax::SyntaxError| format!("{}: {}", canon.display(), e.message);
    let mut file = contract_syntax::parse_source_partial_raw(&text, 0)
        .map_err(|partial| partial.errors.first().map(refused).unwrap_or_default())?;
    // These can name a source or a style of another file, which this one does not know.
    file.components.clear();
    file.styles.clear();
    file.routes = None;
    contract_syntax::normalize_merged(&mut file).map_err(|e| refused(&e))?;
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

// A decoder has one fixed signature. The compilers check the generated
// call against the definition. Its byte spans occupy the same argument and
// result slots as strings, with a distinct digest and no UTF-8 conversion.
pub(crate) fn decoder() -> DirectFunction {
    DirectFunction {
        name: exact_library_abi::IMAGE_DECODER.into(),
        params: vec![
            DirectParam::String,
            DirectParam::Number,
            DirectParam::Number,
        ],
        ret: DirectReturn::String,
    }
}

pub use exact_library_abi::IMAGE_DIGEST;

/// Decoder exports are local to a library. Only the image worker calls them.
pub fn image_decoders(
    app: &Path,
    host: crate::Host,
) -> Result<Vec<(crate::Language, PathBuf)>, String> {
    let mut result = Vec::new();
    for (lang, file) in crate::detect_all_for(app, host)? {
        if !lang.supports_direct()
            || !fs::read_to_string(&file)
                .map_err(|e| e.to_string())?
                .contains(exact_library_abi::IMAGE_DECODER)
        {
            continue;
        }
        let surface = inspect_lang(file.parent().unwrap(), lang)?;
        if surface
            .functions
            .iter()
            .any(|f| f.name == exact_library_abi::IMAGE_DECODER)
        {
            result.push((lang, file));
        }
    }
    Ok(result)
}

pub fn inspect(app: &Path, host: crate::Host) -> Result<AppDirectSurface, String> {
    let shapes = contract_shapes(app)?;
    let langs = crate::providers::detect(app, host)?;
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
    for (index, (lang, file)) in langs.iter().enumerate() {
        if !lang.supports_direct() {
            continue;
        }
        let surface = inspect_file_with_shapes(&shapes, *lang, file)?;
        let owned_iter = surface
            .owned_table_params
            .into_iter()
            .chain(std::iter::repeat_with(Vec::new));
        for ((mut func, fall), owned_params) in surface
            .functions
            .into_iter()
            .zip(surface.fallible)
            .zip(owned_iter)
        {
            if func.name == exact_library_abi::IMAGE_DECODER {
                continue;
            }
            if let Some(package) = crate::provider_package(file) {
                func.name = exact_js_api::direct::module_function(&package, &func.name);
            }
            if let Some(prev) = seen.insert(func.name.clone(), *lang) {
                return Err(format!(
                    "{} and {} both export direct function `{}`. Remove it from one of them.",
                    prev.file_name(),
                    lang.file_name(),
                    func.name
                ));
            }
            merged.functions.push(func);
            merged.fallible.push(fall);
            merged.owners.push(index);
            merged.owned_table_params.push(owned_params);
        }
    }
    Ok(merged)
}

pub(crate) fn inspect_lang(app: &Path, lang: crate::Language) -> Result<AppDirectSurface, String> {
    let shapes = contract_shapes(app)?;
    let file = crate::entry_path(app, lang);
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
    let (mut functions, mut fallible, mut owned_table_params) =
        (Vec::new(), Vec::new(), Vec::new());

    for name in &decl.direct {
        if name == exact_library_abi::IMAGE_DECODER {
            functions.push(crate::direct::decoder());
            fallible.push(false);
            owned_table_params.push(vec![false; 3]);
            continue;
        }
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
        owned_table_params.push(owned_flags);
    }
    Ok(AppDirectSurface {
        tables: shapes.tables.clone(),
        functions,
        fallible,
        owners: Vec::new(),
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

/// Top-level type declarations in comment- and string-free C++ or Swift.
/// Keep the braces so method lookup can distinguish members from local functions.
pub(crate) fn type_bodies(clean: &str) -> Vec<(&str, &str, &str)> {
    let mut bodies = Vec::new();
    let mut depth = 0usize;
    let (mut start, mut open) = (0, 0);
    for (i, c) in clean.match_indices(['{', '}', ';']) {
        match c {
            "{" => {
                if depth == 0 {
                    open = i;
                }
                depth += 1;
            }
            "}" if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let header = &clean[start..open];
                    start = i + 1;
                    let header = if let Some((_, args)) = header.rsplit_once("template") {
                        args.split_once('>').map_or(header, |(_, tail)| tail)
                    } else {
                        header
                    };
                    let mut words = header
                        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .filter(|s| !s.is_empty());
                    let Some(kind) = words.find(|w| {
                        matches!(*w, "class" | "struct" | "extension" | "actor" | "namespace")
                    }) else {
                        continue;
                    };
                    if kind == "namespace" {
                        let namespace = words.next().unwrap_or("");
                        for (owner, base, body) in type_bodies(&clean[open + 1..i]) {
                            if namespace.is_empty()
                                || clean.contains(&format!("using {namespace}::{owner};"))
                                || clean.contains(&format!("using namespace {namespace};"))
                            {
                                bodies.push((owner, base, body));
                            }
                        }
                    } else if let Some(name) = words.next() {
                        let after_name = &header
                            [name.as_ptr() as usize - header.as_ptr() as usize + name.len()..];
                        let base = if kind == "extension" {
                            ""
                        } else {
                            base_type(after_name)
                        };
                        bodies.push((name, base, &clean[open..=i]));
                    }
                }
            }
            ";" if depth == 0 => start = i + 1,
            _ => {}
        }
    }
    bodies
}

// A generic constraint can contain a colon before the inheritance list.
fn base_type(header: &str) -> &str {
    let mut angles = 0usize;
    for (at, ch) in header.char_indices() {
        match ch {
            '<' => angles += 1,
            '>' => angles = angles.saturating_sub(1),
            ':' if angles == 0 => {
                return header[at + 1..]
                    .split(['<', ','])
                    .next()
                    .and_then(|base| base.split_whitespace().last())
                    .and_then(|base| base.rsplit('.').next())
                    .unwrap_or("");
            }
            _ => {}
        }
    }
    ""
}

#[cfg(test)]
#[path = "direct_tests.rs"]
mod tests;
