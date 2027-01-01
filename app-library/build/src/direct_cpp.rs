//! Parses `EXACT_EXPORT` / `EXACT_EXPORT_DIRECT` headers and C++20 direct function signatures in
//! `app.cpp` (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.cpp names its sources in a line starting with EXACT_EXPORT(App, notes, addNote); (or EXACT_EXPORT_DIRECT(total); for direct functions).";

/// Parses column-0 `EXACT_EXPORT(...)` and/or `EXACT_EXPORT_DIRECT(...)` lines from `app.cpp`.
pub(crate) fn parse_cpp_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut source_call: Option<usize> = None;
    let mut direct_call: Option<usize> = None;
    let mut offset = 0usize;

    for line in text.split_inclusive('\n') {
        if line.starts_with("EXACT_EXPORT(") {
            if source_call.is_some() {
                return Err(
                    "app.cpp has more than one EXACT_EXPORT line starting in column 1; keep only one (indent or remove any other, including in comments)."
                        .into(),
                );
            }
            source_call = Some(offset + "EXACT_EXPORT(".len());
        } else if line.starts_with("EXACT_EXPORT_DIRECT(") {
            if direct_call.is_some() {
                return Err(
                    "app.cpp has more than one EXACT_EXPORT_DIRECT line starting in column 1; keep only one (indent or remove any other, including in comments)."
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
    if let Some(start) = source_call {
        let mut items = scan_macro_items(&text[start..]).ok_or(HELP)?;
        if items.len() > 1 && items.last().is_some_and(String::is_empty) {
            items.pop();
        }
        if items.len() < 2 {
            return Err(HELP.into());
        }
        if items.iter().any(String::is_empty) {
            return Err(
                "app.cpp has an empty slot in EXACT_EXPORT. Remove the extra comma.".into(),
            );
        }
        let app_ty = &items[0];
        if !crate::is_ident(app_ty) {
            return Err(format!(
                "app.cpp must name a valid App struct type as the first argument to EXACT_EXPORT, not `{app_ty}`."
            ));
        }
        app_type = Some(app_ty.clone());
        for item in &items[1..] {
            if !crate::is_ident(item) {
                return Err(format!(
                    "app.cpp has an invalid source name `{item}` in EXACT_EXPORT; write the unquoted source name, such as EXACT_EXPORT(App, notes)."
                ));
            }
            if sources.iter().any(|s| s == item) {
                return Err(format!(
                    "app.cpp names `{item}` twice in EXACT_EXPORT. Name each source once."
                ));
            }
            sources.push(item.clone());
        }
    }

    let mut direct = Vec::new();
    if let Some(start) = direct_call {
        let mut items = scan_macro_items(&text[start..]).ok_or(HELP)?;
        if items.len() == 1 && items[0].is_empty() {
            items.clear();
        } else if items.len() > 1 && items.last().is_some_and(String::is_empty) {
            items.pop();
        }
        if items.is_empty() {
            return Err(
                "app.cpp exports no direct function in EXACT_EXPORT_DIRECT. Name one, or remove the line."
                    .into(),
            );
        }
        if items.iter().any(String::is_empty) {
            return Err(
                "app.cpp has an empty slot in EXACT_EXPORT_DIRECT. Remove the extra comma.".into(),
            );
        }
        for item in items {
            if !crate::is_ident(&item) {
                return Err(format!(
                    "app.cpp has an invalid direct function name `{item}` in EXACT_EXPORT_DIRECT."
                ));
            }
            if is_reserved_direct_fn_name(&item) {
                return Err(format!(
                    "app.cpp cannot name a direct function `{item}` because it is reserved by exact:app."
                ));
            }
            if direct.iter().any(|d| d == &item) {
                return Err(format!(
                    "app.cpp names `{item}` twice in EXACT_EXPORT_DIRECT. Name each function once."
                ));
            }
            direct.push(item);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.cpp exports no source or direct function. Name one in EXACT_EXPORT or EXACT_EXPORT_DIRECT, or remove app.cpp."
                .into(),
        );
    }

    Ok(ExportDecl {
        app_type,
        sources,
        direct,
        // The C++ compiler reads a source's stream from its method's type (`run_source`).
        stream_sources: Default::default(),
    })
}

/// Parses C++20 direct function definitions named in `export.direct` from `app_cpp`.
pub(crate) fn inspect_cpp_direct(
    app_cpp: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<AppDirectSurface, String> {
    if export.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let clean = strip_cpp_comments_and_strings(app_cpp);
    let mut functions = Vec::with_capacity(export.direct.len());
    let mut fallible = Vec::with_capacity(export.direct.len());
    let mut owners = Vec::with_capacity(export.direct.len());
    let mut owned_table_params = Vec::with_capacity(export.direct.len());

    for fn_name in &export.direct {
        let (ret_raw, params_raw) = find_cpp_fn_signature(&clean, fn_name).ok_or_else(|| {
            format!(
                "app.cpp names direct function `{fn_name}` in EXACT_EXPORT_DIRECT, but defines no top-level function `{fn_name}`."
            )
        })?;
        let raw_params = split_top_level(&params_raw, ',');
        let mut params = Vec::new();
        let mut owned_flags = Vec::new();
        for p in raw_params {
            let p = p.trim();
            if p.is_empty() || p == "void" {
                continue;
            }
            let (param, owned) = parse_cpp_param(fn_name, p, shapes)?;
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
        let (ret, is_fallible) = parse_cpp_return(fn_name, &ret_raw, shapes)?;
        functions.push(DirectFunction {
            name: fn_name.clone(),
            params,
            ret,
        });
        fallible.push(is_fallible);
        owners.push(crate::Language::Cpp);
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

fn parse_cpp_param(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectParam, bool), String> {
    let ty = strip_param_name(raw);
    let compact = compact_type(&ty);
    if compact == "double" {
        return Ok((DirectParam::Number, false));
    }
    if compact == "bool" {
        return Ok((DirectParam::Bool, false));
    }
    if matches!(
        compact.as_str(),
        "std::string_view" | "conststd::string_view" | "string_view"
    ) {
        return Ok((DirectParam::String, false));
    }
    if let Some((rec, owned)) = extract_table_param_type(&compact) {
        if let Some(unit_field) = shapes.unit_fields.get(&rec) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec}` whose field `{unit_field}` has unit type"),
            ));
        }
        let Some(schema) = shapes.tables.iter().find(|t| t.name == rec) else {
            return Err(sig_err(
                fn_name,
                &format!("table type `{rec}` is not a flat Contract record"),
            ));
        };
        return Ok((DirectParam::Table(schema.clone()), owned));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported C++ direct parameter `{raw}`; use `double`, `bool`, `std::string_view`, `exact::Rows<Record>`, or `exact::Table<Record>`"
        ),
    ))
}

fn parse_cpp_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectReturn, bool), String> {
    let mut ty = raw.trim();
    for kw in ["static", "inline", "constexpr", "extern"] {
        while let Some(rest) = ty.strip_prefix(kw) {
            if rest.starts_with(char::is_whitespace) {
                ty = rest.trim_start();
            } else {
                break;
            }
        }
    }
    let compact = compact_type(ty);
    if let Some(inner) = strip_wrapper(&compact, &["exact::Result<", "Result<"]) {
        let ret = parse_cpp_return_inner(fn_name, &inner, shapes)?;
        return Ok((ret, true));
    }
    let ret = parse_cpp_return_inner(fn_name, &compact, shapes)?;
    Ok((ret, false))
}

fn parse_cpp_return_inner(
    fn_name: &str,
    compact: &str,
    shapes: &ContractShapes,
) -> Result<DirectReturn, String> {
    if compact == "void" || compact == "exact::Unit" || compact == "Unit" {
        return Ok(DirectReturn::Unit);
    }
    if compact == "std::string" || compact == "std::string_view" {
        return Ok(DirectReturn::String);
    }
    if compact == "double" {
        return Ok(DirectReturn::Number);
    }
    if compact == "bool" {
        return Ok(DirectReturn::Bool);
    }
    if let Some(rec) = extract_owned_table_type(compact) {
        if let Some(unit_field) = shapes.unit_fields.get(&rec) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec}` whose field `{unit_field}` has unit type"),
            ));
        }
        let Some(schema) = shapes.tables.iter().find(|t| t.name == rec) else {
            return Err(sig_err(
                fn_name,
                &format!("table type `{rec}` is not a flat Contract record"),
            ));
        };
        return Ok(DirectReturn::Table(schema.clone()));
    }
    if crate::is_ident(compact) {
        let Some(schema) = shapes.tables.iter().find(|t| t.name == compact) else {
            return Err(sig_err(
                fn_name,
                &format!("return type `{compact}` is not a declared flat Contract record"),
            ));
        };
        let Some(fields) = return_record_of(schema) else {
            return Err(sig_err(
                fn_name,
                &format!(
                    "return record `{compact}` must contain only non-optional numbers and booleans"
                ),
            ));
        };
        return Ok(DirectReturn::Record {
            name: compact.to_owned(),
            fields,
        });
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported C++ direct return type `{compact}`; use `void`, `double`, `bool`, `std::string`, `std::string_view`, a flat Contract record, `exact::Table<Record>`, or `exact::Result<T>`"
        ),
    ))
}

fn extract_owned_table_type(compact: &str) -> Option<String> {
    if let Some(inner) = strip_wrapper(compact, &["exact::Table<", "Table<"]) {
        if crate::is_ident(&inner) {
            return Some(inner);
        }
    }
    if let Some(base) = compact.strip_suffix("Table") {
        if crate::is_ident(base) {
            return Some(base.to_owned());
        }
    }
    None
}

fn extract_table_param_type(compact: &str) -> Option<(String, bool)> {
    if let Some(inner) = strip_wrapper(compact, &["exact::Rows<", "Rows<"]) {
        return Some((inner, false));
    }
    if let Some(base) = compact.strip_suffix("Rows") {
        if crate::is_ident(base) {
            return Some((base.to_owned(), false));
        }
    }
    extract_owned_table_type(compact).map(|rec| (rec, true))
}

fn strip_wrapper(s: &str, prefixes: &[&str]) -> Option<String> {
    for pre in prefixes {
        if let Some(rest) = s.strip_prefix(pre).and_then(|r| r.strip_suffix('>')) {
            return Some(rest.to_owned());
        }
    }
    None
}

fn strip_param_name(raw: &str) -> String {
    let trimmed = raw.trim();
    // Strip trailing identifier (the parameter name), keeping template args like `exact::Rows<Order>`.
    let mut end = trimmed.len();
    while end > 0
        && (trimmed.as_bytes()[end - 1].is_ascii_alphanumeric()
            || trimmed.as_bytes()[end - 1] == b'_')
    {
        end -= 1;
    }
    let before = trimmed[..end].trim_end();
    if before.is_empty() || before.ends_with("::") {
        trimmed.to_owned()
    } else {
        before.to_owned()
    }
}

fn compact_type(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut angle = 0usize;
    let mut paren = 0usize;
    for ch in s.chars() {
        match ch {
            '<' => angle += 1,
            '>' => angle = angle.saturating_sub(1),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            c if c == sep && angle == 0 && paren == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn find_cpp_fn_signature(clean: &str, fn_name: &str) -> Option<(String, String)> {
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
            _ if brace_depth == 0 && bytes[i..].starts_with(fn_name.as_bytes()) => {
                let before_ok = i == 0
                    || !(bytes[i - 1].is_ascii_alphanumeric()
                        || bytes[i - 1] == b'_'
                        || bytes[i - 1] == b':');
                let after = i + fn_name.len();
                let after_ok = after < bytes.len()
                    && !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
                if before_ok && after_ok {
                    let mut j = after;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'(' {
                        let params_start = j + 1;
                        let mut depth = 1usize;
                        j += 1;
                        while j < bytes.len() && depth > 0 {
                            if bytes[j] == b'(' {
                                depth += 1;
                            } else if bytes[j] == b')' {
                                depth -= 1;
                            }
                            j += 1;
                        }
                        if depth == 0 {
                            let params_end = j - 1;
                            let mut k = j;
                            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            // Allow `noexcept` before `{`.
                            if bytes[k..].starts_with(b"noexcept") {
                                k += "noexcept".len();
                                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                                    k += 1;
                                }
                            }
                            if k < bytes.len() && bytes[k] == b'{' {
                                // Walk backwards from `i` to find return type boundary (`;`, `}`, `\n#`).
                                let mut start = i;
                                while start > 0 {
                                    let b = bytes[start - 1];
                                    if b == b';' || b == b'}' || b == b'{' {
                                        break;
                                    }
                                    start -= 1;
                                }
                                let ret_slice = clean[start..i]
                                    .lines()
                                    .filter(|l| !l.trim_start().starts_with('#'))
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                let ret = ret_slice.trim().to_owned();
                                if !ret.is_empty() && !ret.ends_with("return") {
                                    return Some((ret, clean[params_start..params_end].to_owned()));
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

fn strip_cpp_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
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
            out.push(q as char);
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == q {
                    out.push(q as char);
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scan_macro_items(rest: &str) -> Option<Vec<String>> {
    let bytes = rest.as_bytes();
    let (mut items, mut cur, mut i, mut depth, mut in_str) =
        (Vec::new(), String::new(), 0usize, 1usize, false);
    while i < bytes.len() {
        if !in_str && i + 1 < bytes.len() && bytes[i] == b'/' {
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
