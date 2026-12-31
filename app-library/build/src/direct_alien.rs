//! Parses `(def exact-sources () -> str "...")` / `(def exact-direct () -> str "...")`,
//! optional `(def app-init () ...)`, and Alien v0.1.1 direct function signatures in `app.aln`
//! (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};
use std::collections::BTreeMap;

const HELP: &str = "app.aln names its sources in a column-1 line like `(def exact-sources () -> str \"notes, addNote\")` (or `(def exact-direct () -> str \"total\")` for direct functions).";

/// Converts a Contract camelCase/snake_case identifier to idiomatic Alien kebab-case.
pub(crate) fn alien_kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !out.ends_with('-') {
                out.push('-');
            }
            continue;
        }
        if c.is_ascii_uppercase() {
            let prev_lower_or_digit =
                i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase();
            let prev_upper = i > 0 && chars[i - 1].is_ascii_uppercase();
            if (prev_lower_or_digit || (prev_upper && next_lower)) && !out.ends_with('-') {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Optional lifecycle hooks and declared function spellings discovered in `app.aln`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AlienHooks {
    pub has_app_init: bool,
    /// Optional main-thread handler names declared by `(def exact-main () -> str "...")`.
    pub main_handlers: Vec<String>,
    /// Maps lowercased top-level `(def <name> ...)` names in `app.aln` to their written spelling.
    pub defined_fns: BTreeMap<String, String>,
}

/// Scans `app.aln` for top-level `(def <name> ...)` definitions and optional `(def exact-main ...)`.
pub(crate) fn scan_alien_hooks(text: &str) -> AlienHooks {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut hooks = AlienHooks::default();
    for raw in text.lines() {
        let line = strip_semicolon_comment(raw).trim_end();
        if starts_with_def(line, "exact-main") {
            if let Ok(names) = extract_quoted_csv(line, "exact-main") {
                for n in names {
                    if !hooks.main_handlers.iter().any(|x| x == &n) {
                        hooks.main_handlers.push(n);
                    }
                }
            }
        }
        if let Some(rest) = line.strip_prefix("(def ") {
            let name = rest
                .trim_start()
                .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
                .next()
                .unwrap_or("");
            if !name.is_empty() {
                let lower = name.to_ascii_lowercase();
                if lower == "app-init" {
                    hooks.has_app_init = true;
                }
                hooks
                    .defined_fns
                    .entry(lower)
                    .or_insert_with(|| name.to_owned());
            }
        }
    }
    hooks
}

/// Resolves the Alien function symbol name defined in `app.aln` for a Contract source or direct
/// function name (`addTrip` -> prefers `add-trip`, falls back to `addtrip`).
pub(crate) fn resolve_alien_fn_name(contract_name: &str, hooks: &AlienHooks) -> String {
    let kebab = alien_kebab(contract_name);
    if let Some(found) = hooks.defined_fns.get(&kebab) {
        return found.clone();
    }
    let lower = contract_name.to_ascii_lowercase();
    if let Some(found) = hooks.defined_fns.get(&lower) {
        return found.clone();
    }
    kebab
}

/// Parses column-0 `(def exact-sources () -> str "...")` and/or `(def exact-direct () -> str "...")`
/// from `app.aln`.
pub(crate) fn parse_alien_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sources_line: Option<&str> = None;
    let mut direct_line: Option<&str> = None;

    for raw in text.lines() {
        let line = strip_semicolon_comment(raw).trim_end();
        if starts_with_def(line, "exact-sources") {
            if sources_line.is_some() {
                return Err(
                    "app.aln has more than one `(def exact-sources ...)` line starting in column 1; keep only one."
                        .into(),
                );
            }
            sources_line = Some(line);
        } else if starts_with_def(line, "exact-direct") {
            if direct_line.is_some() {
                return Err(
                    "app.aln has more than one `(def exact-direct ...)` line starting in column 1; keep only one."
                        .into(),
                );
            }
            direct_line = Some(line);
        }
    }

    if sources_line.is_none() && direct_line.is_none() {
        return Err(HELP.into());
    }

    let mut sources = Vec::new();
    if let Some(line) = sources_line {
        for name in extract_quoted_csv(line, "exact-sources")? {
            if sources.iter().any(|s| s == &name) {
                return Err(format!(
                    "app.aln names `{name}` twice in exact-sources. Name each source once."
                ));
            }
            sources.push(name);
        }
    }

    let mut direct = Vec::new();
    if let Some(line) = direct_line {
        for name in extract_quoted_csv(line, "exact-direct")? {
            if is_reserved_direct_fn_name(&name) {
                return Err(format!(
                    "app.aln cannot name a direct function `{name}` because it is reserved by exact:app."
                ));
            }
            if direct.iter().any(|d| d == &name) {
                return Err(format!(
                    "app.aln names `{name}` twice in exact-direct. Name each function once."
                ));
            }
            direct.push(name);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.aln exports no source or direct function. Name one in exact-sources or exact-direct, or remove app.aln."
                .into(),
        );
    }

    Ok(ExportDecl {
        app_type: (!sources.is_empty()).then(|| "App".to_owned()),
        sources,
        direct,
        ..Default::default()
    })
}

fn starts_with_def(line: &str, name: &str) -> bool {
    let Some(rest) = line.strip_prefix("(def ") else {
        return false;
    };
    let rest = rest.trim_start();
    if rest.len() < name.len() || !rest[..name.len()].eq_ignore_ascii_case(name) {
        return false;
    }
    let next = rest.as_bytes().get(name.len()).copied();
    matches!(next, Some(b' ' | b'\t' | b'('))
}

fn strip_semicolon_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut i = 0;
    while i < bytes.len() {
        if in_str {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_str = false;
            }
        } else if bytes[i] == b'"' {
            in_str = true;
        } else if bytes[i] == b';' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn extract_quoted_csv(line: &str, label: &str) -> Result<Vec<String>, String> {
    let Some(first_q) = line.find('"') else {
        return Err(format!(
            "app.aln `{label}` must return a plain quoted string like `(def {label} () -> str \"notes, addNote\")`."
        ));
    };
    let rest = &line[first_q + 1..];
    let Some(end_q) = rest.find('"') else {
        return Err(format!(
            "app.aln `{label}` has an unterminated string literal."
        ));
    };
    let inner = &rest[..end_q];
    if rest[end_q + 1..].trim() != ")" {
        return Err(format!(
            "app.aln `{label}` must be a single-line string literal like `(def {label} () -> str \"notes, addNote\")`."
        ));
    }
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in inner.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return Err(format!(
                "app.aln has an empty slot in {label}. Remove the extra comma."
            ));
        }
        if !crate::is_ident(item) {
            return Err(format!(
                "app.aln has an invalid identifier `{item}` in {label}."
            ));
        }
        out.push(item.to_owned());
    }
    Ok(out)
}

/// Inspects top-level `(def <name> ((p1 T1) ...) -> Ret ...)` direct functions in `app.aln`.
pub(crate) fn inspect_alien_direct(
    app_aln: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<AppDirectSurface, String> {
    if export.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let hooks = scan_alien_hooks(app_aln);
    let mut functions = Vec::with_capacity(export.direct.len());
    let mut fallible = Vec::with_capacity(export.direct.len());
    let mut owners = Vec::with_capacity(export.direct.len());
    let mut owned_table_params = Vec::with_capacity(export.direct.len());

    for fn_name in &export.direct {
        let alien_name = resolve_alien_fn_name(fn_name, &hooks);
        let (raw_params, ret_raw) =
            find_alien_fn_signature(app_aln, &alien_name).ok_or_else(|| {
                format!(
                    "app.aln names direct function `{fn_name}` in exact-direct, but defines no top-level `(def {alien_name} (...) -> ...)`."
                )
            })?;
        let mut params = Vec::with_capacity(raw_params.len());
        let mut owned_flags = Vec::with_capacity(raw_params.len());
        for raw_ty in &raw_params {
            let (param, owned) = parse_alien_param(fn_name, raw_ty, shapes)?;
            params.push(param);
            owned_flags.push(owned);
        }
        if params.len() > MAX_DIRECT_PARAMS {
            return Err(sig_err(
                fn_name,
                &format!(
                    "takes {} parameters, at most {MAX_DIRECT_PARAMS} are supported",
                    params.len()
                ),
            ));
        }
        let (ret, is_fallible) = parse_alien_return(fn_name, &ret_raw, shapes)?;
        functions.push(DirectFunction {
            name: fn_name.clone(),
            params,
            ret,
        });
        fallible.push(is_fallible);
        owners.push(crate::Language::Alien);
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

/// Finds `(def <alien_name> ((p1 T1) ...) -> <RetType> ...)` starting at column 0 and extracts
/// each parameter's type string plus the return type expression.
fn find_alien_fn_signature(src: &str, alien_name: &str) -> Option<(Vec<String>, String)> {
    let text = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut offset = 0usize;
    for raw in text.split_inclusive('\n') {
        let trimmed_line = strip_semicolon_comment(raw).trim_end();
        if starts_with_def(trimmed_line, alien_name) {
            let start = offset + "(def ".len();
            let rest = text[start..].trim_start();
            let after_name = rest[alien_name.len()..].trim_start();
            if !after_name.starts_with('(') {
                offset += raw.len();
                continue;
            }
            let (params_form, after_params) = take_balanced_sexp(after_name)?;
            let param_types = parse_param_list_types(params_form)?;
            let after_params = skip_ws_and_comments(after_params);
            let after_arrow = after_params.strip_prefix("->")?;
            let after_arrow = skip_ws_and_comments(after_arrow);
            let (ret_form, _) = take_sexp_atom_or_list(after_arrow)?;
            return Some((param_types, ret_form.trim().to_owned()));
        }
        offset += raw.len();
    }
    None
}

fn skip_ws_and_comments(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if s.starts_with(';') {
            s = s.find('\n').map_or("", |i| &s[i + 1..]);
        } else {
            return s;
        }
    }
}

fn take_balanced_sexp(s: &str) -> Option<(&str, &str)> {
    if !s.starts_with('(') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut in_comment = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_comment {
            if b == b'\n' {
                in_comment = false;
            }
            i += 1;
            continue;
        }
        if in_str {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b';' => in_comment = true,
            b'"' => in_str = true,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[..=i], &s[i + 1..]));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn take_sexp_atom_or_list(s: &str) -> Option<(&str, &str)> {
    let s = skip_ws_and_comments(s);
    if s.is_empty() {
        return None;
    }
    if s.starts_with('(') {
        return take_balanced_sexp(s);
    }
    let end = s
        .find(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ';')
        .unwrap_or(s.len());
    (end > 0).then_some((&s[..end], &s[end..]))
}

/// Parses `((p1 T1) (p2 T2) ...)` into `vec!["T1", "T2", ...]`.
fn parse_param_list_types(params_form: &str) -> Option<Vec<String>> {
    let mut inner = params_form.strip_prefix('(')?.strip_suffix(')')?;
    let mut types = Vec::new();
    loop {
        inner = skip_ws_and_comments(inner);
        if inner.is_empty() {
            break;
        }
        let (param_pair, rest) = take_balanced_sexp(inner)?;
        let pair_inner = param_pair.strip_prefix('(')?.strip_suffix(')')?;
        let (_pname, after_pname) = take_sexp_atom_or_list(pair_inner)?;
        let (pty, _) = take_sexp_atom_or_list(after_pname)?;
        types.push(pty.trim().to_owned());
        inner = rest;
    }
    Some(types)
}

fn strip_exact_types_prefix(raw: &str) -> &str {
    for pfx in ["exact_types/", "types/", "et/"] {
        if raw.len() > pfx.len() && raw[..pfx.len()].eq_ignore_ascii_case(pfx) {
            return &raw[pfx.len()..];
        }
    }
    raw
}

fn parse_alien_param(
    fn_name: &str,
    raw_ty: &str,
    shapes: &ContractShapes,
) -> Result<(DirectParam, bool), String> {
    let ty = raw_ty.trim();
    if ty.eq_ignore_ascii_case("f64") {
        return Ok((DirectParam::Number, false));
    }
    if ty.eq_ignore_ascii_case("bool") {
        return Ok((DirectParam::Bool, false));
    }
    if ty.eq_ignore_ascii_case("str") {
        return Ok((DirectParam::String, false));
    }
    let stripped = strip_exact_types_prefix(ty);
    if let Some(rec_name) = strip_suffix_ci(stripped, "Rows") {
        if let Some(unit_field) = find_unit_field_ci(&shapes.unit_fields, rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(rec_name))
        {
            return Ok((DirectParam::Table(schema.clone()), false));
        }
    }
    if let Some(rec_name) = strip_suffix_ci(stripped, "Table") {
        if let Some(unit_field) = find_unit_field_ci(&shapes.unit_fields, rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(rec_name))
        {
            return Ok((DirectParam::Table(schema.clone()), true));
        }
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported parameter type `{ty}` (expected `f64`, `bool`, `str`, `<Record>Rows`, or `<Record>Table`)"
        ),
    ))
}

fn parse_alien_return(
    fn_name: &str,
    raw_ret: &str,
    shapes: &ContractShapes,
) -> Result<(DirectReturn, bool), String> {
    let ret = raw_ret.trim();
    if let Some(inner) = ret.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        if skip_ws_and_comments(inner).is_empty() {
            return Ok((DirectReturn::Unit, false));
        }
        let (head, rest) = take_sexp_atom_or_list(inner).ok_or_else(|| {
            sig_err(
                fn_name,
                &format!("unsupported return type `{ret}`; use `(Result <T> i64)` for fallible direct functions"),
            )
        })?;
        let head_clean = strip_exact_types_prefix(head);
        let head_clean = head_clean.strip_prefix("exact_app/").unwrap_or(head_clean);
        if head_clean.eq_ignore_ascii_case("Result") {
            let (ok_ty, rest2) = take_sexp_atom_or_list(rest).ok_or_else(|| {
                sig_err(fn_name, "must write fallible returns as `(Result <T> i64)`")
            })?;
            let (err_ty, rest3) = take_sexp_atom_or_list(rest2).ok_or_else(|| {
                sig_err(fn_name, "must write fallible returns as `(Result <T> i64)`")
            })?;
            if !skip_ws_and_comments(rest3).is_empty()
                || !(err_ty.eq_ignore_ascii_case("i64") || err_ty.eq_ignore_ascii_case("int"))
            {
                return Err(sig_err(
                    fn_name,
                    "must write fallible returns as `(Result <T> i64)`",
                ));
            }
            let inner_ret = parse_alien_return_inner(fn_name, ok_ty, shapes)?;
            return Ok((inner_ret, true));
        }
    }
    Ok((parse_alien_return_inner(fn_name, ret, shapes)?, false))
}

fn parse_alien_return_inner(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<DirectReturn, String> {
    let ty = raw.trim();
    if ty == "()"
        || ty.eq_ignore_ascii_case("nil")
        || ty.eq_ignore_ascii_case("Unit")
        || ty.eq_ignore_ascii_case("exact_app/Unit")
    {
        return Ok(DirectReturn::Unit);
    }
    if ty.eq_ignore_ascii_case("str") {
        return Ok(DirectReturn::String);
    }
    if ty.eq_ignore_ascii_case("f64") {
        return Ok(DirectReturn::Number);
    }
    if ty.eq_ignore_ascii_case("bool") {
        return Ok(DirectReturn::Bool);
    }
    let stripped = strip_exact_types_prefix(ty);
    if let Some(rec_name) = strip_suffix_ci(stripped, "Table") {
        if let Some(unit_field) = find_unit_field_ci(&shapes.unit_fields, rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(rec_name))
        {
            return Ok(DirectReturn::Table(schema.clone()));
        }
    }
    if let Some(schema) = shapes
        .tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(stripped))
    {
        if let Some(fields) = return_record_of(schema) {
            return Ok(DirectReturn::Record {
                name: schema.name.clone(),
                fields,
            });
        }
        return Err(sig_err(
            fn_name,
            &format!(
                "return record `{stripped}` must contain only non-optional number and bool fields"
            ),
        ));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported return type `{raw}` (expected `nil`, `()`, `Unit`, `str`, `f64`, `bool`, `<Record>Table`, a flat numeric/bool Contract record, or `(Result <T> i64)`)"
        ),
    ))
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() > suffix.len() && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
        Some(&s[..s.len() - suffix.len()])
    } else {
        None
    }
}

fn find_unit_field_ci<'a>(
    unit_fields: &'a BTreeMap<String, String>,
    name: &str,
) -> Option<&'a str> {
    unit_fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}
