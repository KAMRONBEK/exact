//! Parses `pub const exact_sources = .{ ... };` / `pub const exact_direct = .{ ... };` and Zig
//! direct function signatures in `app.zig` (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.zig names its sources in a line starting with `pub const exact_sources = .{ \"notes\", \"addNote\" };` (or `pub const exact_direct = .{ \"total\" };` for direct functions).";

/// Parses column-0 `pub const exact_sources = .{ ... };` and/or `pub const exact_direct = .{ ... };`
/// declarations from `app.zig`.
pub(crate) fn parse_zig_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sources_start: Option<usize> = None;
    let mut direct_start: Option<usize> = None;
    let mut offset = 0usize;

    for line in text.split_inclusive('\n') {
        if line.starts_with("pub const exact_sources") {
            if sources_start.is_some() {
                return Err(
                    "app.zig has more than one `pub const exact_sources` line starting in column 1; keep only one."
                        .into(),
                );
            }
            let eq = line.find(".{").ok_or(HELP)?;
            sources_start = Some(offset + eq + 2);
        } else if line.starts_with("pub const exact_direct") {
            if direct_start.is_some() {
                return Err(
                    "app.zig has more than one `pub const exact_direct` line starting in column 1; keep only one."
                        .into(),
                );
            }
            let eq = line.find(".{").ok_or(HELP)?;
            direct_start = Some(offset + eq + 2);
        }
        offset += line.len();
    }

    if sources_start.is_none() && direct_start.is_none() {
        return Err(HELP.into());
    }

    let mut sources = Vec::new();
    if let Some(start) = sources_start {
        let items = parse_zig_string_tuple(&text[start..], "exact_sources")?;
        for name in items {
            if sources.iter().any(|s| s == &name) {
                return Err(format!(
                    "app.zig names `{name}` twice in exact_sources. Name each source once."
                ));
            }
            sources.push(name);
        }
    }

    let mut direct = Vec::new();
    if let Some(start) = direct_start {
        let items = parse_zig_string_tuple(&text[start..], "exact_direct")?;
        for name in items {
            if is_reserved_direct_fn_name(&name) {
                return Err(format!(
                    "app.zig cannot name a direct function `{name}` because it is reserved by exact:app."
                ));
            }
            if direct.iter().any(|d| d == &name) {
                return Err(format!(
                    "app.zig names `{name}` twice in exact_direct. Name each function once."
                ));
            }
            direct.push(name);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.zig exports no source or direct function. Name one in exact_sources or exact_direct, or remove app.zig."
                .into(),
        );
    }

    Ok(ExportDecl {
        package: None,
        app_type: (!sources.is_empty()).then(|| "App".to_owned()),
        sources,
        direct,
        ..Default::default()
    })
}

fn parse_zig_string_tuple(rest: &str, label: &str) -> Result<Vec<String>, String> {
    let bytes = rest.as_bytes();
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    let mut in_str = false;
    let mut depth = 1usize;

    while i < bytes.len() {
        if !in_str && i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let ch = rest[i..].chars().next().ok_or(HELP)?;
        i += ch.len_utf8();
        if in_str {
            cur.push(ch);
            if ch == '\\' && i < bytes.len() {
                let esc = rest[i..].chars().next().ok_or(HELP)?;
                cur.push(esc);
                i += esc.len_utf8();
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                cur.push('"');
            }
            '{' => {
                depth += 1;
                cur.push('{');
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let t = cur.trim();
                    if !t.is_empty() {
                        items.push(t.to_owned());
                    }
                    break;
                }
                cur.push('}');
            }
            ',' if depth == 1 => {
                let t = cur.trim();
                if t.is_empty() {
                    return Err(format!(
                        "app.zig has an empty slot in {label}. Remove the extra comma."
                    ));
                }
                items.push(t.to_owned());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if depth != 0 {
        return Err(HELP.into());
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(inner) = item.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            return Err(format!(
                "app.zig must name each item in {label} as a quoted string, not `{item}`."
            ));
        };
        if !crate::is_ident(inner) {
            return Err(format!(
                "app.zig has an invalid identifier `{inner}` in {label}."
            ));
        }
        out.push(inner.to_owned());
    }
    Ok(out)
}

/// Inspects `pub fn <name>(...) <ret>` direct functions in `app.zig`.
pub(crate) fn inspect_zig_direct(
    app_zig: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<AppDirectSurface, String> {
    if export.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let clean = strip_zig_comments_and_strings(app_zig);
    let mut functions = Vec::with_capacity(export.direct.len());
    let mut fallible = Vec::with_capacity(export.direct.len());
    let mut owned_table_params = Vec::with_capacity(export.direct.len());

    for fn_name in &export.direct {
        if fn_name == exact_library_abi::IMAGE_DECODER {
            functions.push(crate::direct::decoder());
            fallible.push(false);
            owned_table_params.push(vec![false; 3]);
            continue;
        }
        let (params_raw, ret_raw) = find_zig_fn_signature(&clean, fn_name).ok_or_else(|| {
            format!(
                "app.zig names direct function `{fn_name}` in exact_direct, but defines no top-level `pub fn {fn_name}(...)`."
            )
        })?;
        let raw_params = split_top_level(&params_raw, ',');
        let mut params = Vec::new();
        let mut owned_flags = Vec::new();
        for p in raw_params {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            let (param, owned) = parse_zig_param(fn_name, p, shapes)?;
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
        let (ret, is_fallible) = parse_zig_return(fn_name, &ret_raw, shapes)?;
        functions.push(DirectFunction {
            name: fn_name.clone(),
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

fn parse_zig_param(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectParam, bool), String> {
    let Some((_, ty_part)) = raw.split_once(':') else {
        return Err(sig_err(
            fn_name,
            &format!("parameter `{raw}` must have a type annotation"),
        ));
    };
    let compact: String = ty_part.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "f64" {
        return Ok((DirectParam::Number, false));
    }
    if compact == "bool" {
        return Ok((DirectParam::Bool, false));
    }
    if compact == "[]constu8" {
        return Ok((DirectParam::String, false));
    }
    if let Some((rec, owned)) = extract_zig_table_param(&compact) {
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
            "unsupported Zig direct parameter `{raw}`; use `f64`, `bool`, `[]const u8`, `exact.Rows(types.Record)`, or `exact.Table(types.Record)`"
        ),
    ))
}

fn extract_zig_table_param(compact: &str) -> Option<(String, bool)> {
    for pre in ["exact.Rows(", "Rows(", "exact.slab.Rows("] {
        if let Some(inner) = compact.strip_prefix(pre).and_then(|s| s.strip_suffix(')')) {
            let name = inner.rsplit('.').next().unwrap_or(inner);
            if crate::is_ident(name) {
                return Some((name.to_owned(), false));
            }
        }
    }
    extract_zig_owned_table(compact).map(|name| (name, true))
}

fn extract_zig_owned_table(compact: &str) -> Option<String> {
    for pre in ["exact.Table(", "Table("] {
        if let Some(inner) = compact.strip_prefix(pre).and_then(|s| s.strip_suffix(')')) {
            let name = inner.rsplit('.').next().unwrap_or(inner);
            if crate::is_ident(name) {
                return Some(name.to_owned());
            }
        }
    }
    None
}

fn parse_zig_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectReturn, bool), String> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let (inner, fallible) = if let Some((_, rhs)) = compact.split_once('!') {
        (rhs, true)
    } else {
        (compact.as_str(), false)
    };
    if inner == "void" {
        return Ok((DirectReturn::Unit, fallible));
    }
    if matches!(inner, "[]constu8" | "[]u8" | "[:0]constu8" | "[:0]u8") {
        return Ok((DirectReturn::String, fallible));
    }
    if inner == "f64" {
        return Ok((DirectReturn::Number, fallible));
    }
    if inner == "bool" {
        return Ok((DirectReturn::Bool, fallible));
    }
    if let Some(rec) = extract_zig_owned_table(inner) {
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
        return Ok((DirectReturn::Table(schema.clone()), fallible));
    }
    let rec = inner.rsplit('.').next().unwrap_or(inner);
    if crate::is_ident(rec) {
        let Some(schema) = shapes.tables.iter().find(|t| t.name == rec) else {
            return Err(sig_err(
                fn_name,
                &format!("return type `{inner}` is not a declared flat Contract record"),
            ));
        };
        let Some(fields) = return_record_of(schema) else {
            return Err(sig_err(
                fn_name,
                &format!(
                    "return record `{rec}` must contain only non-optional numbers and booleans"
                ),
            ));
        };
        return Ok((
            DirectReturn::Record {
                name: rec.to_owned(),
                fields,
            },
            fallible,
        ));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported Zig direct return type `{raw}`; use `f64`, `bool`, `types.Record`, `exact.Table(types.Record)`, or `!T`"
        ),
    ))
}

fn find_zig_fn_signature(clean: &str, fn_name: &str) -> Option<(String, String)> {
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
            _ if brace_depth == 0 && bytes[i..].starts_with(b"pub fn ") => {
                let mut j = i + "pub fn ".len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if bytes[j..].starts_with(fn_name.as_bytes()) {
                    let after = j + fn_name.len();
                    if after < bytes.len()
                        && !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_')
                    {
                        let mut k = after;
                        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        if k < bytes.len() && bytes[k] == b'(' {
                            let pstart = k + 1;
                            let mut pdepth = 1usize;
                            k += 1;
                            while k < bytes.len() && pdepth > 0 {
                                if bytes[k] == b'(' {
                                    pdepth += 1;
                                } else if bytes[k] == b')' {
                                    pdepth -= 1;
                                }
                                k += 1;
                            }
                            if pdepth == 0 {
                                let pend = k - 1;
                                let rstart = k;
                                while k < bytes.len() && bytes[k] != b'{' {
                                    k += 1;
                                }
                                if k < bytes.len() && bytes[k] == b'{' {
                                    return Some((
                                        clean[pstart..pend].to_owned(),
                                        clean[rstart..k].trim().to_owned(),
                                    ));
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

fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            c if c == sep && paren == 0 => {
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

fn strip_zig_comments_and_strings(src: &str) -> String {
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
