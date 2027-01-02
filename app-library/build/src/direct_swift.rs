//! Parses `exactExport(...)` headers and synchronous direct function signatures in `app.swift`
//! (LLP 1279 D1, D4, D6).

use crate::direct::{
    find_method_params, is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface,
    ContractShapes, ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.swift names its sources in a line `let exactApp = exactExport(Notes.self, \"notes\", \"addNote\")` (or `let exactApp = exactExport(direct: \"total\")` for direct functions).";

/// Parses the column-0 `let exactApp = exactExport(...)` declaration from `app.swift`.
///
/// Supported forms:
/// - `let exactApp = exactExport(App.self, "trips", "addTrip")`
/// - `let exactApp = exactExport(App.self, "trips", direct: "total", "check")`
/// - `let exactApp = exactExport(direct: "total", "check")`
pub(crate) fn parse_swift_export_header(text: &str) -> Result<ExportDecl, String> {
    const PREFIX: &str = "let exactApp = exactExport(";
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut start: Option<usize> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if line.starts_with(PREFIX) {
            if start.is_some() {
                return Err(
                    "app.swift has more than one exactExport line starting in column 1; keep only one (indent or remove any other, including in comments)."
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
    let Some(mut items) = scan_swift_call_items(&text[body_start..]) else {
        return Err(HELP.into());
    };
    if items.len() == 1 && items[0].is_empty() {
        items.clear();
    } else if items.len() > 1 && items.last().is_some_and(String::is_empty) {
        items.pop();
    }
    if items.is_empty() {
        return Err(
            "app.swift exports no source or direct function. Name one in exactExport, or remove app.swift."
                .into(),
        );
    }
    if items.iter().any(String::is_empty) {
        return Err("app.swift has an empty slot in exactExport. Remove the extra comma.".into());
    }

    let mut app_type: Option<String> = None;
    let mut sources: Vec<String> = Vec::new();
    let mut direct: Vec<String> = Vec::new();
    let mut in_direct = false;

    for (idx, raw) in items.iter().enumerate() {
        if let Some(rest) = strip_label(raw, "direct") {
            if in_direct {
                return Err(
                    "app.swift repeats `direct:` in exactExport; list direct functions after one `direct:` label."
                        .into(),
                );
            }
            in_direct = true;
            let name = parse_quoted_name(rest, "direct function")?;
            push_unique_direct(&mut direct, name)?;
            continue;
        }
        if idx == 0 {
            let Some(ty) = raw.strip_suffix(".self").map(str::trim) else {
                return Err(HELP.into());
            };
            if !crate::is_ident(ty) {
                return Err(format!(
                    "app.swift must name a valid App class type before `.self` in exactExport, not `{raw}`."
                ));
            }
            app_type = Some(ty.to_owned());
            continue;
        }
        if in_direct {
            let name = parse_quoted_name(raw, "direct function")?;
            push_unique_direct(&mut direct, name)?;
        } else {
            let name = parse_quoted_name(raw, "source")?;
            if sources.iter().any(|s| s == &name) {
                return Err(format!(
                    "app.swift names `{name}` twice in exactExport. Name each source once."
                ));
            }
            sources.push(name);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.swift exports no source. Name one in exactExport, or remove app.swift.".into(),
        );
    }
    let stream_sources = detect_swift_stream_sources(text, app_type.as_deref(), &sources);
    Ok(ExportDecl {
        package: None,
        app_type,
        sources,
        direct,
        stream_sources,
    })
}

/// Inspects `app.swift` (and sibling Swift files) for methods matching exported sources whose
/// trailing parameter is `Stream<T>` or `EveryStream<T>`.
pub(crate) fn detect_swift_stream_sources(
    text: &str,
    app_type: Option<&str>,
    sources: &[String],
) -> std::collections::BTreeMap<String, Option<crate::ir::StreamSourceIr>> {
    let mut found = std::collections::BTreeMap::new();
    let Some(app_type) = app_type else {
        return found;
    };
    if sources.is_empty() {
        return found;
    }
    let clean = strip_swift_comments_and_strings(text);
    let bodies = crate::direct::type_bodies(&clean);
    let mut lineage = Vec::new();
    let mut owner = app_type;
    while !owner.is_empty() && !lineage.contains(&owner) {
        lineage.push(owner);
        owner = bodies
            .iter()
            .find(|(name, base, _)| *name == owner && !base.is_empty())
            .map_or("", |(_, base, _)| *base);
    }
    for source_name in sources {
        let params = lineage.iter().find_map(|owner| {
            bodies
                .iter()
                .filter(|(name, _, _)| name == owner)
                .find_map(|(_, _, body)| find_method_params(body, "func", source_name))
        });
        if params.as_ref().is_some_and(|p| p.trim().is_empty()) {
            found.insert(source_name.clone(), None);
            continue;
        }
        let resolved = params.is_some();
        if let Some(params_raw) = params.or_else(|| find_method_params(&clean, "func", source_name))
        {
            let params = split_top_level(&params_raw, ',');
            if let Some(last) = params.last().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                if let Some((_, ty_part)) = last.split_once(':') {
                    if let Some(info) = classify_swift_stream_param(ty_part) {
                        found.insert(source_name.clone(), Some(info));
                    } else if resolved && matches!(ty_part.trim(), "String" | "Bool" | "Double") {
                        found.insert(source_name.clone(), None);
                    }
                }
            }
        }
    }
    found
}

fn classify_swift_stream_param(ty_part: &str) -> Option<crate::ir::StreamSourceIr> {
    let ty_no_default = ty_part.split('=').next().unwrap_or(ty_part).trim();
    let mut ty_trimmed = ty_no_default;
    for kw in ["borrowing", "consuming", "sending"] {
        if let Some(rest) = ty_trimmed.strip_prefix(kw) {
            if rest.starts_with(char::is_whitespace) {
                ty_trimmed = rest.trim_start();
            }
        }
    }
    let compact: String = ty_trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(inner) = strip_generic(&compact, &["ExactApp.EveryStream<", "EveryStream<"]) {
        let is_bytes = matches!(inner.as_str(), "Bytes" | "ExactApp.Bytes");
        return Some(crate::ir::StreamSourceIr {
            mode: crate::ir::StreamMode::Every,
            is_bytes,
        });
    }
    if let Some(inner) = strip_generic(&compact, &["ExactApp.Stream<", "Stream<"]) {
        let is_bytes = matches!(inner.as_str(), "Bytes" | "ExactApp.Bytes");
        return Some(crate::ir::StreamSourceIr {
            mode: crate::ir::StreamMode::Latest,
            is_bytes,
        });
    }
    None
}

fn strip_label<'a>(item: &'a str, label: &str) -> Option<&'a str> {
    let rest = item.strip_prefix(label)?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':')?;
    Some(rest.trim())
}

fn parse_quoted_name(item: &str, kind: &str) -> Result<String, String> {
    let Some(inner) = item.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return Err(format!(
            "app.swift must name each {kind} in exactExport as a plain quoted string, not `{item}`."
        ));
    };
    if inner.is_empty() || inner.contains(['\\', '"']) {
        return Err(format!(
            "app.swift has an invalid {kind} name {item} in exactExport."
        ));
    }
    Ok(inner.to_owned())
}

fn push_unique_direct(direct: &mut Vec<String>, name: String) -> Result<(), String> {
    if !crate::is_ident(&name) {
        return Err(format!(
            "app.swift has an invalid direct function name `{name}` in exactExport."
        ));
    }
    if is_reserved_direct_fn_name(&name) {
        return Err(format!(
            "app.swift cannot name a direct function `{name}` because it is reserved by exact:app."
        ));
    }
    if direct.iter().any(|d| d == &name) {
        return Err(format!(
            "app.swift names `{name}` twice in exactExport. Name each direct function once."
        ));
    }
    direct.push(name);
    Ok(())
}

/// External argument labels for each direct function parameter (`None` means `_` unlabeled).
pub(crate) type SwiftDirectLabels = Vec<Vec<Option<String>>>;

/// Parses top-level Swift direct function signatures from `app_swift` (and any sibling `.swift`
/// sources concatenated if needed).
pub(crate) fn inspect_swift_direct(
    sources_text: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<(AppDirectSurface, SwiftDirectLabels), String> {
    if export.direct.is_empty() {
        return Ok((
            AppDirectSurface {
                tables: shapes.tables.clone(),
                ..Default::default()
            },
            Vec::new(),
        ));
    }
    let clean = strip_swift_comments_and_strings(sources_text);
    let mut functions = Vec::with_capacity(export.direct.len());
    let mut fallible = Vec::with_capacity(export.direct.len());
    let mut owned_table_params = Vec::with_capacity(export.direct.len());
    let mut all_labels = Vec::with_capacity(export.direct.len());

    for fn_name in &export.direct {
        if fn_name == exact_library_abi::IMAGE_DECODER {
            functions.push(crate::direct::decoder());
            fallible.push(false);
            owned_table_params.push(vec![false; 3]);
            all_labels.push(vec![None; 3]);
            continue;
        }
        let sig = find_swift_fn_signature(&clean, fn_name).ok_or_else(|| {
            format!(
                "app.swift names direct function `{fn_name}` in exactExport, but defines no top-level `func {fn_name}(...)`."
            )
        })?;
        if sig.is_async {
            return Err(sig_err(
                fn_name,
                "in app.swift cannot be `async`; remove `async` or export it as a source.",
            ));
        }
        let raw_params = split_top_level(&sig.params_raw, ',');
        let mut params = Vec::new();
        let mut owned_flags = Vec::new();
        let mut labels = Vec::new();
        for p in raw_params {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            let (label, param, owned) = parse_swift_param(fn_name, p, shapes)?;
            labels.push(label);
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
        let ret = parse_swift_return(fn_name, &sig.ret_raw, shapes)?;
        functions.push(DirectFunction {
            name: fn_name.clone(),
            params,
            ret,
        });
        fallible.push(sig.is_throws);
        owned_table_params.push(owned_flags);
        all_labels.push(labels);
    }

    Ok((
        AppDirectSurface {
            tables: shapes.tables.clone(),
            functions,
            fallible,
            owners: Vec::new(),
            owned_table_params,
        },
        all_labels,
    ))
}

struct SwiftFnSig {
    params_raw: String,
    is_async: bool,
    is_throws: bool,
    ret_raw: String,
}

fn parse_swift_param(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(Option<String>, DirectParam, bool), String> {
    let Some((names_part, ty_part)) = raw.split_once(':') else {
        return Err(sig_err(
            fn_name,
            &format!("has malformed Swift parameter `{raw}`"),
        ));
    };
    let name_tokens: Vec<&str> = names_part.split_whitespace().collect();
    let external = match name_tokens.as_slice() {
        [first, ..] => {
            if *first == "_" {
                None
            } else {
                Some((*first).trim_matches('`').to_owned())
            }
        }
        [] => None,
    };
    // Strip default value (`= ...`) if any, and ownership modifiers (`borrowing`/`consuming`).
    let ty_no_default = ty_part.split('=').next().unwrap_or(ty_part).trim();
    let mut ty_trimmed = ty_no_default;
    for kw in ["borrowing", "consuming", "sending"] {
        if let Some(rest) = ty_trimmed.strip_prefix(kw) {
            if rest.starts_with(char::is_whitespace) {
                ty_trimmed = rest.trim_start();
            }
        }
    }
    let compact: String = ty_trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "Double" {
        return Ok((external, DirectParam::Number, false));
    }
    if compact == "Bool" {
        return Ok((external, DirectParam::Bool, false));
    }
    if compact == "String" {
        return Ok((external, DirectParam::String, false));
    }
    if let Some(rec) = strip_generic(&compact, &["ExactApp.Rows<", "Rows<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok((external, DirectParam::Table(schema), false));
    }
    if let Some(rec) = strip_generic(&compact, &["ExactApp.Table<", "Table<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok((external, DirectParam::Table(schema), true));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported Swift direct parameter `{raw}`; use `Double`, `Bool`, `String`, `Rows<Record>`, or `Table<Record>`"
        ),
    ))
}

fn parse_swift_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<DirectReturn, String> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() || matches!(compact.as_str(), "()" | "Void" | "Swift.Void") {
        return Ok(DirectReturn::Unit);
    }
    if matches!(compact.as_str(), "String" | "Swift.String") {
        return Ok(DirectReturn::String);
    }
    if matches!(compact.as_str(), "Double" | "Swift.Double") {
        return Ok(DirectReturn::Number);
    }
    if matches!(compact.as_str(), "Bool" | "Swift.Bool") {
        return Ok(DirectReturn::Bool);
    }
    if let Some(rec) = strip_generic(&compact, &["ExactApp.Table<", "Table<"]) {
        let schema = lookup_table(fn_name, &rec, shapes)?;
        return Ok(DirectReturn::Table(schema));
    }
    let base = compact.strip_prefix("ExactTypes.").unwrap_or(&compact);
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
            "unsupported Swift direct return type `{raw}`; use `Double`, `Bool`, a flat Contract record, or `Table<Record>`"
        ),
    ))
}

fn lookup_table(
    fn_name: &str,
    rec: &str,
    shapes: &ContractShapes,
) -> Result<exact_js_api::direct::TableSchema, String> {
    let base = rec.strip_prefix("ExactTypes.").unwrap_or(rec);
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

fn find_swift_fn_signature(clean: &str, fn_name: &str) -> Option<SwiftFnSig> {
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
            _ if brace_depth == 0 && bytes[i..].starts_with(b"func") => {
                let before_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let after = i + 4;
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
                                    let body_brace = clean[k..].find('{')?;
                                    let tail = clean[k..k + body_brace].trim();
                                    let (effects, ret_raw) = match tail.split_once("->") {
                                        Some((e, r)) => (e.trim(), r.trim().to_owned()),
                                        None => (tail, String::new()),
                                    };
                                    let words: Vec<&str> = effects.split_whitespace().collect();
                                    let is_async = words.contains(&"async");
                                    let is_throws = words
                                        .iter()
                                        .any(|w| *w == "throws" || w.starts_with("throws("));
                                    return Some(SwiftFnSig {
                                        params_raw: clean[params_start..params_end].to_owned(),
                                        is_async,
                                        is_throws,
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

fn strip_swift_comments_and_strings(src: &str) -> String {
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
            // Skip multiline `"""..."""` or single-line `"..."`.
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

fn scan_swift_call_items(rest: &str) -> Option<Vec<String>> {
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
