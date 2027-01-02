//! Parses `exactExport(...)` headers and synchronous direct function signatures in `app.kt`
//! (LLP 1279 D1, D4, D6).

use crate::direct::{
    find_method_params, is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface,
    ContractShapes, ExportDecl,
};
use crate::ir::{StreamMode, StreamSourceIr};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.kt names its sources in a line `val exactApp = exactExport(::Notes, \"notes\", \"addNote\")` (or `val exactApp = exactExport(direct = listOf(\"total\"))` for direct functions).";

/// Parses the column-0 `val exactApp = exactExport(...)` declaration from `app.kt`.
///
/// Supported forms:
/// - `val exactApp = exactExport(::Notes, "notes", "addNote")`
/// - `val exactApp = exactExport(::Notes, "notes", direct = listOf("total", "check"))`
/// - `val exactApp = exactExport(direct = listOf("total", "check"))`
pub(crate) fn parse_kotlin_export_header(text: &str) -> Result<ExportDecl, String> {
    const PREFIX: &str = "val exactApp = exactExport(";
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.lines().any(|line| line.starts_with("package ")) {
        return Err("app.kt cannot declare a package; remove the `package` line.".into());
    }
    let mut start: Option<usize> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if line.starts_with(PREFIX) {
            if start.is_some() {
                return Err(
                    "app.kt has more than one exactExport line starting in column 1; keep only one (indent or remove any other, including in comments)."
                        .into(),
                );
            }
            start = Some(offset + PREFIX.len());
        }
        offset += line.len();
    }
    let Some(body_start) = start else {
        return Err(HELP.into());
    };
    let Some(mut items) = scan_kotlin_call_items(&text[body_start..]) else {
        return Err(HELP.into());
    };
    if items.len() == 1 && items[0].is_empty() {
        items.clear();
    } else if items.len() > 1 && items.last().is_some_and(String::is_empty) {
        items.pop();
    }
    if items.is_empty() {
        return Err(
            "app.kt exports no source or direct function. Name one in exactExport, or remove app.kt."
                .into(),
        );
    }
    if items.iter().any(String::is_empty) {
        return Err("app.kt has an empty slot in exactExport. Remove the extra comma.".into());
    }

    let mut app_type: Option<String> = None;
    let mut sources: Vec<String> = Vec::new();
    let mut direct: Vec<String> = Vec::new();
    let mut saw_direct = false;

    for (idx, raw) in items.iter().enumerate() {
        if let Some(rest) = strip_named_arg(raw, "direct") {
            if saw_direct {
                return Err(
                    "app.kt repeats `direct =` in exactExport; list all direct functions in one `direct = listOf(...)`."
                        .into(),
                );
            }
            saw_direct = true;
            let list_body = rest
                .strip_prefix("listOf(")
                .or_else(|| rest.strip_prefix("arrayOf("))
                .and_then(|s| s.strip_suffix(')'))
                .ok_or_else(|| {
                    "app.kt must write direct functions as `direct = listOf(\"name\", ...)` in exactExport."
                        .to_owned()
                })?;
            let list_items = scan_kotlin_call_items(&format!("{list_body})")).ok_or_else(|| {
                "app.kt has malformed `direct = listOf(...)` in exactExport.".to_owned()
            })?;
            for entry in list_items {
                if entry.is_empty() {
                    continue;
                }
                let name = parse_quoted_name(&entry, "direct function")?;
                push_unique_direct(&mut direct, name)?;
            }
            continue;
        }
        if idx == 0 {
            let Some(ty) = raw.strip_prefix("::").map(str::trim) else {
                return Err(HELP.into());
            };
            if !crate::is_ident(ty) {
                return Err(format!(
                    "app.kt must name a valid App class constructor `::ClassName` in exactExport, not `{raw}`."
                ));
            }
            app_type = Some(ty.to_owned());
            continue;
        }
        let name = parse_quoted_name(raw, "source")?;
        if sources.iter().any(|s| s == &name) {
            return Err(format!(
                "app.kt names `{name}` twice in exactExport. Name each source once."
            ));
        }
        sources.push(name);
    }

    if sources.is_empty() && direct.is_empty() {
        return Err("app.kt exports no source. Name one in exactExport, or remove app.kt.".into());
    }
    Ok(ExportDecl {
        package: None,
        app_type,
        sources,
        direct,
        stream_sources: std::collections::BTreeMap::new(),
    })
}

fn strip_named_arg<'a>(item: &'a str, label: &str) -> Option<&'a str> {
    let rest = item.strip_prefix(label)?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?;
    Some(rest.trim())
}

fn parse_quoted_name(item: &str, kind: &str) -> Result<String, String> {
    let Some(inner) = item.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return Err(format!(
            "app.kt must name each {kind} in exactExport as a plain quoted string, not `{item}`."
        ));
    };
    if inner.is_empty() || inner.contains(['\\', '"']) {
        return Err(format!(
            "app.kt has an invalid {kind} name {item} in exactExport."
        ));
    }
    Ok(inner.to_owned())
}

fn push_unique_direct(direct: &mut Vec<String>, name: String) -> Result<(), String> {
    if !crate::is_ident(&name) {
        return Err(format!(
            "app.kt has an invalid direct function name `{name}` in exactExport."
        ));
    }
    if is_reserved_direct_fn_name(&name) {
        return Err(format!(
            "app.kt cannot name a direct function `{name}` because it is reserved by exact:app."
        ));
    }
    if direct.iter().any(|d| d == &name) {
        return Err(format!(
            "app.kt names `{name}` twice in exactExport. Name each direct function once."
        ));
    }
    direct.push(name);
    Ok(())
}

/// Parses top-level Kotlin direct function signatures from `app.kt` (and any sibling `.kt`
/// sources concatenated if needed).
pub(crate) fn inspect_kotlin_direct(
    sources_text: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<AppDirectSurface, String> {
    if export.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
    let clean = strip_kotlin_comments_and_strings(sources_text);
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
        let sig = find_kotlin_fn_signature(&clean, fn_name).ok_or_else(|| {
            format!(
                "app.kt names direct function `{fn_name}` in exactExport, but defines no top-level `fun {fn_name}(...): ReturnType`."
            )
        })?;
        if sig.is_suspend {
            return Err(sig_err(
                fn_name,
                "in app.kt cannot be `suspend`; remove `suspend` or export it as a source.",
            ));
        }
        let raw_params = split_top_level(&sig.params_raw, ',');
        let mut params = Vec::new();
        let mut owned_flags = Vec::new();
        for p in raw_params {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            let (param, owned) = parse_kotlin_param(fn_name, p, shapes)?;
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
        let ret = parse_kotlin_return(fn_name, &sig.ret_raw, shapes)?;
        functions.push(DirectFunction {
            name: fn_name.clone(),
            params,
            ret,
        });
        // Kotlin exceptions are unchecked; generated trampolines always catch Throwable.
        fallible.push(true);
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

/// Scans `app.kt` (and sibling `.kt` sources) for exported source methods whose last parameter
/// is a `Stream<T>` (latest-value) or `EveryStream<T>` (every-value) sender.
pub(crate) fn detect_kotlin_stream_sources(sources_text: &str, export: &mut ExportDecl) {
    if export.sources.is_empty() {
        return;
    }
    let clean = strip_kotlin_comments_and_strings(sources_text);
    let bodies = crate::direct::type_bodies(&clean);
    for source_name in &export.sources {
        let own = bodies
            .iter()
            .filter(|(name, _, _)| Some(*name) == export.app_type.as_deref())
            .find_map(|(_, _, body)| find_method_params(body, "fun", source_name));
        if own.as_ref().is_some_and(|params| params.trim().is_empty()) {
            export.stream_sources.insert(source_name.clone(), None);
            continue;
        }
        let resolved = own.is_some();
        let Some(params_raw) = own.or_else(|| find_method_params(&clean, "fun", source_name))
        else {
            continue;
        };
        let params = split_top_level(&params_raw, ',');
        let Some(last) = params.last() else {
            continue;
        };
        let Some((_, ty_part)) = last.split_once(':') else {
            continue;
        };
        let ty_no_default = ty_part.split('=').next().unwrap_or(ty_part).trim();
        let compact: String = ty_no_default
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if resolved && matches!(compact.as_str(), "String" | "Boolean" | "Double") {
            export.stream_sources.insert(source_name.clone(), None);
        } else if let Some(inner) = strip_generic(&compact, &["exact.app.Stream<", "Stream<"]) {
            let is_bytes = matches!(inner.as_str(), "Bytes" | "exact.app.Bytes");
            export.stream_sources.insert(
                source_name.clone(),
                Some(StreamSourceIr {
                    mode: StreamMode::Latest,
                    is_bytes,
                }),
            );
        } else if let Some(inner) =
            strip_generic(&compact, &["exact.app.EveryStream<", "EveryStream<"])
        {
            let is_bytes = matches!(inner.as_str(), "Bytes" | "exact.app.Bytes");
            export.stream_sources.insert(
                source_name.clone(),
                Some(StreamSourceIr {
                    mode: StreamMode::Every,
                    is_bytes,
                }),
            );
        }
    }
}

struct KotlinFnSig {
    params_raw: String,
    is_suspend: bool,
    ret_raw: String,
}

fn parse_kotlin_param(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectParam, bool), String> {
    let Some((_, ty_part)) = raw.split_once(':') else {
        return Err(sig_err(
            fn_name,
            &format!("has malformed Kotlin parameter `{raw}`"),
        ));
    };
    let ty_no_default = ty_part.split('=').next().unwrap_or(ty_part).trim();
    let compact: String = ty_no_default
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if compact == "Double" {
        return Ok((DirectParam::Number, false));
    }
    if compact == "Boolean" {
        return Ok((DirectParam::Bool, false));
    }
    if compact == "String" {
        return Ok((DirectParam::String, false));
    }
    if let Some(rec) = strip_generic(&compact, &["exact.app.Rows<", "Rows<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok((DirectParam::Table(schema), false));
    }
    if let Some(rec) = strip_generic(&compact, &["exact.app.Table<", "Table<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok((DirectParam::Table(schema), true));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported Kotlin direct parameter `{raw}`; use `Double`, `Boolean`, `String`, `Rows<Record>`, or `Table<Record>`"
        ),
    ))
}

fn parse_kotlin_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<DirectReturn, String> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() || matches!(compact.as_str(), "Unit" | "kotlin.Unit") {
        return Ok(DirectReturn::Unit);
    }
    if matches!(compact.as_str(), "String" | "kotlin.String") {
        return Ok(DirectReturn::String);
    }
    if matches!(compact.as_str(), "Double" | "kotlin.Double") {
        return Ok(DirectReturn::Number);
    }
    if matches!(compact.as_str(), "Boolean" | "kotlin.Boolean") {
        return Ok(DirectReturn::Bool);
    }
    if let Some(rec) = strip_generic(&compact, &["exact.app.Table<", "Table<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok(DirectReturn::Table(schema));
    }
    let base = compact.strip_prefix("exact.types.").unwrap_or(&compact);
    if crate::is_ident(base) {
        if let Some(unit_field) = shapes.unit_fields.get(base) {
            return Err(format!(
                "Record `{base}` has `unit` field `{unit_field}`, which flat tables do not support."
            ));
        }
        let Some(schema) = shapes.tables.iter().find(|t| t.name == base) else {
            return Err(sig_err(
                fn_name,
                &format!("returns `{base}`, which is not a flat Contract record"),
            ));
        };
        let Some(fields) = return_record_of(schema) else {
            return Err(sig_err(
                fn_name,
                &format!(
                    "cannot return `{base}`; direct return records may hold only non-optional numbers and booleans"
                ),
            ));
        };
        return Ok(DirectReturn::Record {
            name: base.to_owned(),
            fields,
        });
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported Kotlin direct return type `{raw}`; declare an explicit return type (`Double`, `Boolean`, a flat Contract record, or `Table<Record>`)"
        ),
    ))
}

fn lookup_table(
    fn_name: &str,
    rec: &str,
    shapes: &ContractShapes,
) -> Result<exact_js_api::direct::TableSchema, String> {
    let base = rec.strip_prefix("exact.types.").unwrap_or(rec);
    if let Some(unit_field) = shapes.unit_fields.get(base) {
        return Err(format!(
            "Record `{base}` has `unit` field `{unit_field}`, which flat tables do not support."
        ));
    }
    shapes
        .tables
        .iter()
        .find(|t| t.name == base)
        .cloned()
        .ok_or_else(|| {
            sig_err(
                fn_name,
                &format!("table type `{base}` is not a flat Contract record"),
            )
        })
}

fn strip_generic(s: &str, prefixes: &[&str]) -> Option<String> {
    for pre in prefixes {
        if let Some(rest) = s.strip_prefix(pre).and_then(|r| r.strip_suffix('>')) {
            return Some(rest.to_owned());
        }
    }
    None
}

fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut angle = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    for ch in s.chars() {
        match ch {
            '<' => angle += 1,
            '>' => angle = angle.saturating_sub(1),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            c if c == sep && angle == 0 && paren == 0 && bracket == 0 => {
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

fn find_kotlin_fn_signature(clean: &str, fn_name: &str) -> Option<KotlinFnSig> {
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
            _ if brace_depth == 0 && bytes[i..].starts_with(b"fun") => {
                let before_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let after = i + 3;
                let after_ok = after < bytes.len() && bytes[after].is_ascii_whitespace();
                if before_ok && after_ok {
                    // Check preceding tokens on the same declaration line for `suspend`.
                    let line_start = clean[..i].rfind('\n').map_or(0, |p| p + 1);
                    let prefix_words: Vec<&str> = clean[line_start..i].split_whitespace().collect();
                    let is_suspend = prefix_words.contains(&"suspend");

                    let mut j = after;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let backtick = j < bytes.len() && bytes[j] == b'`';
                    if backtick {
                        j += 1;
                    }
                    if bytes[j..].starts_with(fn_name.as_bytes()) {
                        let name_end = j + fn_name.len();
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
                                    let params_end = k - 1;
                                    // Scan return type up to `{` or `=`.
                                    let mut end_idx = k;
                                    let mut angle = 0usize;
                                    while end_idx < bytes.len() {
                                        match bytes[end_idx] {
                                            b'<' => angle += 1,
                                            b'>' => angle = angle.saturating_sub(1),
                                            b'{' | b'=' if angle == 0 => break,
                                            _ => {}
                                        }
                                        end_idx += 1;
                                    }
                                    let tail = clean[k..end_idx].trim();
                                    let ret_raw = tail
                                        .strip_prefix(':')
                                        .map(|s| s.trim().to_owned())
                                        .unwrap_or_default();
                                    return Some(KotlinFnSig {
                                        params_raw: clean[params_start..params_end].to_owned(),
                                        is_suspend,
                                        ret_raw,
                                    });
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

fn strip_kotlin_comments_and_strings(src: &str) -> String {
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
            let mut nest = 1usize;
            while i + 1 < bytes.len() && nest > 0 {
                if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    nest += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    nest -= 1;
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' {
            if i + 2 < bytes.len() && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
                i += 3;
                while i + 2 < bytes.len() {
                    if bytes[i] == b'"' && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
                        i += 3;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                out.push_str("\"\"");
                continue;
            }
            out.push('"');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    out.push('"');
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

fn scan_kotlin_call_items(rest: &str) -> Option<Vec<String>> {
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
