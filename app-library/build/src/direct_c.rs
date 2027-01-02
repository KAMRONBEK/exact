//! Parses `EXACT_EXPORT` / `EXACT_EXPORT_APP` / `EXACT_EXPORT_DIRECT` headers and C direct
//! function signatures in `app.c` (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{
    DirectFunction, DirectParam, DirectReturn, TableSchema, MAX_DIRECT_PARAMS,
};
use std::collections::BTreeMap;

const HELP: &str = "app.c names its sources in a line starting with EXACT_EXPORT(App, notes, addNote); (or EXACT_EXPORT_DIRECT(total); for direct functions).";

/// Parses column-0 `EXACT_EXPORT(...)` / `EXACT_EXPORT_APP(...)` and/or `EXACT_EXPORT_DIRECT(...)`
/// lines from `app.c`.
pub(crate) fn parse_c_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut source_call: Option<(usize, usize)> = None; // (body_start, skip_leading)
    let mut direct_call: Option<usize> = None;
    let mut offset = 0usize;

    for line in text.split_inclusive('\n') {
        if let Some(prefix_len) = line
            .starts_with("EXACT_EXPORT_APP(")
            .then_some("EXACT_EXPORT_APP(".len())
            .or_else(|| {
                line.starts_with("EXACT_EXPORT(")
                    .then_some("EXACT_EXPORT(".len())
            })
        {
            if source_call.is_some() {
                return Err(
                    "app.c has more than one EXACT_EXPORT line starting in column 1; keep only one (indent or remove any other, including in comments)."
                        .into(),
                );
            }
            let skip = if prefix_len == "EXACT_EXPORT_APP(".len() {
                3
            } else {
                1
            };
            source_call = Some((offset + prefix_len, skip));
        } else if line.starts_with("EXACT_EXPORT_DIRECT(") {
            if direct_call.is_some() {
                return Err(
                    "app.c has more than one EXACT_EXPORT_DIRECT line starting in column 1; keep only one (indent or remove any other, including in comments)."
                        .into(),
                );
            }
            direct_call = Some(offset + "EXACT_EXPORT_DIRECT(".len());
        }
        offset += line.len();
    }

    if source_call.is_none() && direct_call.is_none() {
        return Err(HELP.into());
    }

    let mut app_type = None;
    let mut sources = Vec::new();
    if let Some((start, skip)) = source_call {
        let mut items = scan_c_macro_items(&text[start..]).ok_or(HELP)?;
        if items.len() > 1 && items.last().is_some_and(String::is_empty) {
            items.pop();
        }
        if items.len() <= skip {
            return Err(HELP.into());
        }
        if items.iter().any(String::is_empty) {
            return Err("app.c has an empty slot in EXACT_EXPORT. Remove the extra comma.".into());
        }
        let app_ty = &items[0];
        if !crate::is_ident(app_ty) {
            return Err(format!(
                "app.c must name a valid App struct type as the first argument to EXACT_EXPORT, not `{app_ty}`."
            ));
        }
        if skip == 3 {
            for hook in &items[1..3] {
                if hook != "NULL" && !crate::is_ident(hook) {
                    return Err(format!(
                        "app.c has invalid lifecycle hook `{hook}` in EXACT_EXPORT_APP; pass a function name or NULL."
                    ));
                }
            }
        }
        app_type = Some(app_ty.clone());
        for item in &items[skip..] {
            if !crate::is_ident(item) {
                return Err(format!(
                    "app.c has an invalid source name `{item}` in EXACT_EXPORT; write the unquoted source name, such as EXACT_EXPORT(App, notes)."
                ));
            }
            if sources.iter().any(|s| s == item) {
                return Err(format!(
                    "app.c names `{item}` twice in EXACT_EXPORT. Name each source once."
                ));
            }
            sources.push(item.clone());
        }
    }

    let mut direct = Vec::new();
    if let Some(start) = direct_call {
        let mut items = scan_c_macro_items(&text[start..]).ok_or(HELP)?;
        if items.len() == 1 && items[0].is_empty() {
            items.clear();
        } else if items.len() > 1 && items.last().is_some_and(String::is_empty) {
            items.pop();
        }
        if items.iter().any(String::is_empty) {
            return Err(
                "app.c has an empty slot in EXACT_EXPORT_DIRECT. Remove the extra comma.".into(),
            );
        }
        for item in items {
            if !crate::is_ident(&item) {
                return Err(format!(
                    "app.c has an invalid direct function name `{item}` in EXACT_EXPORT_DIRECT."
                ));
            }
            if direct.iter().any(|d| d == &item) {
                return Err(format!(
                    "app.c names `{item}` twice in EXACT_EXPORT_DIRECT. Name each direct function once."
                ));
            }
            direct.push(item);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.c exports no source or direct function. Name one in EXACT_EXPORT or EXACT_EXPORT_DIRECT, or remove app.c."
                .into(),
        );
    }

    Ok(ExportDecl {
        package: None,
        app_type,
        sources,
        direct,
        ..Default::default()
    })
}

fn scan_c_macro_items(rest: &str) -> Option<Vec<String>> {
    let bytes = rest.as_bytes();
    let (mut items, mut cur, mut i, mut depth, mut in_str) =
        (Vec::new(), String::new(), 0usize, 1usize, false);
    while i < bytes.len() {
        if !in_str && bytes[i] == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i = rest[i + 2..].find('\n').map_or(bytes.len(), |n| i + 2 + n);
                continue;
            }
            if bytes[i + 1] == b'*' {
                i = i + 2 + rest[i + 2..].find("*/")? + 2;
                cur.push(' ');
                continue;
            }
        }
        let ch = rest[i..].chars().next()?;
        i += ch.len_utf8();
        if in_str {
            cur.push(ch);
            if ch == '\\' && i < bytes.len() {
                let esc = rest[i..].chars().next()?;
                cur.push(esc);
                i += esc.len_utf8();
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    if ch != ')' {
                        return None;
                    }
                    items.push(cur.trim().to_owned());
                    return Some(items);
                }
            }
            ',' if depth == 1 => {
                items.push(cur.trim().to_owned());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    None
}

/// Inspects C direct function signatures named in `decl.direct` from `app.c` against `shapes`.
pub(crate) fn inspect_c_direct(
    shapes: &ContractShapes,
    c_text: &str,
    decl: &ExportDecl,
) -> Result<AppDirectSurface, String> {
    if decl.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let clean = strip_c_comments_and_strings(c_text);
    let table_map: BTreeMap<&str, &TableSchema> =
        shapes.tables.iter().map(|t| (t.name.as_str(), t)).collect();

    let mut functions = Vec::with_capacity(decl.direct.len());
    let mut fallible = Vec::with_capacity(decl.direct.len());
    let mut owned_table_params = Vec::with_capacity(decl.direct.len());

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
                "uses a name reserved in JavaScript or `exact:app`; rename it in app.c.",
            ));
        }
        let (ret_raw, params_raw) = find_c_fn_signature(&clean, name).ok_or_else(|| {
            format!(
                "app.c exports direct function `{name}`, but defines no C function `{name}(...)`."
            )
        })?;
        let ret_tok = clean_c_type(&ret_raw);
        let raw_params = split_c_params(&params_raw);

        let (param_specs, ret, is_fallible) = if ret_tok == "int32_t" {
            if let Some((last, rest)) = raw_params.split_last() {
                if last.contains('*') {
                    let out_ty = parse_c_out_param(name, last, &table_map, &shapes.unit_fields)?;
                    (rest, out_ty, true)
                } else {
                    (raw_params.as_slice(), DirectReturn::Unit, true)
                }
            } else {
                (raw_params.as_slice(), DirectReturn::Unit, true)
            }
        } else {
            let r = parse_c_return_type(name, &ret_tok, &table_map, &shapes.unit_fields)?;
            (raw_params.as_slice(), r, false)
        };

        if param_specs.len() > MAX_DIRECT_PARAMS {
            return Err(sig_err(
                name,
                &format!("in app.c takes more than {MAX_DIRECT_PARAMS} parameters."),
            ));
        }
        let mut params = Vec::with_capacity(param_specs.len());
        let mut owned_flags = Vec::with_capacity(param_specs.len());
        for p in param_specs {
            let (param, owned) = parse_c_param(name, p, &table_map, &shapes.unit_fields)?;
            params.push(param);
            owned_flags.push(owned);
        }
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

fn strip_c_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push('\n');
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < bytes.len() && bytes[i] != q {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < bytes.len() {
                i += 1;
            }
            out.push(' ');
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// Finds a top-level C function definition or declaration `<ret> <name>(<params>) {` (or `;`).
fn find_c_fn_signature(src: &str, name: &str) -> Option<(String, String)> {
    let bytes = src.as_bytes();
    let mut brace_depth = 0usize;
    let mut stmt_start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'#' if brace_depth == 0 => {
                // Skip preprocessor directives (including `\` continuations).
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                        i += 2;
                    } else if bytes[i] == b'\n' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                stmt_start = i;
                continue;
            }
            b'{' => {
                if brace_depth == 0 {
                    let header = src[stmt_start..i].trim();
                    if let Some(found) = match_c_fn_header(header, name) {
                        return Some(found);
                    }
                }
                brace_depth += 1;
            }
            b'}' => {
                brace_depth = brace_depth.saturating_sub(1);
                if brace_depth == 0 {
                    stmt_start = i + 1;
                }
            }
            b';' if brace_depth == 0 => {
                let header = src[stmt_start..i].trim();
                if let Some(found) = match_c_fn_header(header, name) {
                    return Some(found);
                }
                stmt_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn match_c_fn_header(header: &str, name: &str) -> Option<(String, String)> {
    let open = header.find('(')?;
    let close = header.rfind(')')?;
    if close < open {
        return None;
    }
    let after_close = header[close + 1..].trim();
    if !after_close.is_empty() {
        return None;
    }
    let before = header[..open].trim();
    let fn_ident_start = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |idx| idx + 1);
    let found_name = &before[fn_ident_start..];
    if found_name != name {
        return None;
    }
    let ret_part = before[..fn_ident_start].trim();
    if ret_part.is_empty() || ret_part.starts_with("typedef") {
        return None;
    }
    let params_part = header[open + 1..close].trim().to_owned();
    Some((ret_part.to_owned(), params_part))
}

fn clean_c_type(raw: &str) -> String {
    let tokens: Vec<&str> = raw
        .split_whitespace()
        .filter(|t| !matches!(*t, "static" | "inline" | "extern" | "const" | "struct"))
        .collect();
    tokens.join(" ")
}

fn split_c_params(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "void" {
        return Vec::new();
    }
    trimmed
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_c_param(
    fn_name: &str,
    raw: &str,
    tables: &BTreeMap<&str, &TableSchema>,
    unit_fields: &BTreeMap<String, String>,
) -> Result<(DirectParam, bool), String> {
    let tokens: Vec<&str> = raw
        .split_whitespace()
        .filter(|t| !matches!(*t, "const" | "struct" | "restrict"))
        .collect();
    if tokens.is_empty() || raw.contains('*') {
        return Err(sig_err(
            fn_name,
            "parameter type is not supported in app.c; use `<Record>Rows`, `<Record>Table`, `double`, `bool`, or `exact_str`.",
        ));
    }
    // Type name is the first token (optional trailing parameter identifier ignored).
    let ty = tokens[0];
    match ty {
        "double" => Ok((DirectParam::Number, false)),
        "bool" | "_Bool" => Ok((DirectParam::Bool, false)),
        "exact_str" => Ok((DirectParam::String, false)),
        other => {
            let (rec_name, owned) = if let Some(r) = other.strip_suffix("Rows") {
                (r, false)
            } else if let Some(r) = other.strip_suffix("Table") {
                (r, true)
            } else {
                return Err(sig_err(
                    fn_name,
                    &format!("takes unsupported C parameter type `{other}`; use `<Record>Rows`, `<Record>Table`, `double`, `bool`, or `exact_str`."),
                ));
            };
            if let Some(field) = unit_fields.get(rec_name) {
                return Err(format!(
                    "Record `{rec_name}` has `unit` field `{field}`, which flat tables do not support."
                ));
            }
            let schema = tables.get(rec_name).ok_or_else(|| {
                sig_err(
                    fn_name,
                    &format!("takes `{other}`, which is not a flat record type in app.contract."),
                )
            })?;
            Ok((DirectParam::Table((*schema).clone()), owned))
        }
    }
}

fn parse_c_out_param(
    fn_name: &str,
    raw: &str,
    tables: &BTreeMap<&str, &TableSchema>,
    unit_fields: &BTreeMap<String, String>,
) -> Result<DirectReturn, String> {
    let star = raw.find('*').ok_or_else(|| {
        sig_err(
            fn_name,
            "in app.c returning `int32_t` must end with a pointer output parameter such as `double *out`.",
        )
    })?;
    let base = clean_c_type(&raw[..star]);
    parse_c_return_type(fn_name, &base, tables, unit_fields)
}

fn parse_c_return_type(
    fn_name: &str,
    ty: &str,
    tables: &BTreeMap<&str, &TableSchema>,
    unit_fields: &BTreeMap<String, String>,
) -> Result<DirectReturn, String> {
    match ty {
        "void" => Ok(DirectReturn::Unit),
        "double" => Ok(DirectReturn::Number),
        "bool" | "_Bool" => Ok(DirectReturn::Bool),
        "exact_str" => Ok(DirectReturn::String),
        other => {
            if let Some(rec_name) = other.strip_suffix("Table") {
                if let Some(field) = unit_fields.get(rec_name) {
                    return Err(format!(
                        "Record `{rec_name}` has `unit` field `{field}`, which flat tables do not support."
                    ));
                }
                if let Some(schema) = tables.get(rec_name) {
                    return Ok(DirectReturn::Table((*schema).clone()));
                }
            }
            if let Some(field) = unit_fields.get(other) {
                return Err(format!(
                    "Record `{other}` has `unit` field `{field}`, which flat tables do not support."
                ));
            }
            let schema = tables.get(other).ok_or_else(|| {
                sig_err(
                    fn_name,
                    &format!("returns `{other}`, which is not a flat record type or `<Record>Table` in app.contract."),
                )
            })?;
            let fields = return_record_of(schema).ok_or_else(|| {
                sig_err(
                    fn_name,
                    &format!(
                        "cannot return `{other}`; direct return records may hold only non-optional numbers and booleans, or return `{other}Table` for a table."
                    ),
                )
            })?;
            Ok(DirectReturn::Record {
                name: other.to_owned(),
                fields,
            })
        }
    }
}
