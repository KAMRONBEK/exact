//! Parses `const EXACT_SOURCES = "..."` / `const EXACT_DIRECT = "..."`, optional callback hooks
//! (`on_http`, `on_drop`, `app_init`), and Laser S direct function signatures in `app.lsr`
//! (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.lsr names its sources in a line starting with `const EXACT_SOURCES = \"notes, addNote\"` (or `const EXACT_DIRECT = \"total\"` for direct functions).";

/// Parsed Laser S callback hooks present in `app.lsr`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LaserHooks {
    pub has_on_http: bool,
    pub has_on_drop: bool,
    pub has_app_init: bool,
    pub has_app_init_rt: bool,
    pub has_on_timer: bool,
    pub has_on_life: bool,
    pub has_on_service: bool,
    pub has_on_file_change: bool,
    pub has_on_http_stream: bool,
    pub has_on_transfer: bool,
    pub has_on_ws: bool,
    pub has_on_package: bool,
    pub has_on_main: bool,
    pub has_on_platform: bool,
    pub has_on_stream_demand: bool,
    pub has_on_wake: bool,
}

/// Scans `app.lsr` for optional lifecycle/callback functions at column 0.
pub(crate) fn scan_laser_hooks(text: &str) -> LaserHooks {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut h = LaserHooks::default();
    for line in text.lines() {
        let l = line.trim_end();
        if l.starts_with("fn on_http(") {
            h.has_on_http = true;
        } else if l.starts_with("fn on_drop(") {
            h.has_on_drop = true;
        } else if let Some(rest) = l.strip_prefix("fn app_init(") {
            h.has_app_init = true;
            if rest
                .split(')')
                .next()
                .is_some_and(|args| args.contains(','))
            {
                h.has_app_init_rt = true;
            }
        } else if l.starts_with("fn on_timer(") {
            h.has_on_timer = true;
        } else if l.starts_with("fn on_life(") {
            h.has_on_life = true;
        } else if l.starts_with("fn on_service(") {
            h.has_on_service = true;
        } else if l.starts_with("fn on_file_change(") {
            h.has_on_file_change = true;
        } else if l.starts_with("fn on_http_stream(") {
            h.has_on_http_stream = true;
        } else if l.starts_with("fn on_transfer(") {
            h.has_on_transfer = true;
        } else if l.starts_with("fn on_ws(") {
            h.has_on_ws = true;
        } else if l.starts_with("fn on_package(") {
            h.has_on_package = true;
        } else if l.starts_with("fn on_main(") {
            h.has_on_main = true;
        } else if l.starts_with("fn on_platform(") {
            h.has_on_platform = true;
        } else if l.starts_with("fn on_stream_demand(") {
            h.has_on_stream_demand = true;
        } else if l.starts_with("fn on_wake(") {
            h.has_on_wake = true;
        }
    }
    h
}

/// Parses column-0 `const EXACT_SOURCES = "..."` and/or `const EXACT_DIRECT = "..."` lines from
/// `app.lsr`.
pub(crate) fn parse_laser_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sources_line: Option<&str> = None;
    let mut direct_line: Option<&str> = None;

    for raw in text.lines() {
        let line = strip_line_comment(raw).trim_end();
        if line.starts_with("const EXACT_SOURCES") {
            if sources_line.is_some() {
                return Err(
                    "app.lsr has more than one `const EXACT_SOURCES` line starting in column 1; keep only one."
                        .into(),
                );
            }
            sources_line = Some(line);
        } else if line.starts_with("const EXACT_DIRECT") {
            if direct_line.is_some() {
                return Err(
                    "app.lsr has more than one `const EXACT_DIRECT` line starting in column 1; keep only one."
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
        let list = extract_quoted_csv(line, "EXACT_SOURCES")?;
        for name in list {
            if sources.iter().any(|s| s == &name) {
                return Err(format!(
                    "app.lsr names `{name}` twice in EXACT_SOURCES. Name each source once."
                ));
            }
            sources.push(name);
        }
    }

    let mut direct = Vec::new();
    if let Some(line) = direct_line {
        let list = extract_quoted_csv(line, "EXACT_DIRECT")?;
        for name in list {
            if is_reserved_direct_fn_name(&name) {
                return Err(format!(
                    "app.lsr cannot name a direct function `{name}` because it is reserved by exact:app."
                ));
            }
            if direct.iter().any(|d| d == &name) {
                return Err(format!(
                    "app.lsr names `{name}` twice in EXACT_DIRECT. Name each function once."
                ));
            }
            direct.push(name);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.lsr exports no source or direct function. Name one in EXACT_SOURCES or EXACT_DIRECT, or remove app.lsr."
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

fn strip_line_comment(line: &str) -> &str {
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
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn extract_quoted_csv(line: &str, label: &str) -> Result<Vec<String>, String> {
    let Some((_, rhs)) = line.split_once('=') else {
        return Err(HELP.into());
    };
    let rhs = rhs.trim();
    let Some(inner) = rhs.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return Err(format!(
            "app.lsr `{label}` must be a plain quoted string like `const {label} = \"notes, addNote\"`."
        ));
    };
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in inner.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return Err(format!(
                "app.lsr has an empty slot in {label}. Remove the extra comma."
            ));
        }
        if !crate::is_ident(item) {
            return Err(format!(
                "app.lsr has an invalid identifier `{item}` in {label}."
            ));
        }
        out.push(item.to_owned());
    }
    Ok(out)
}

/// Inspects top-level `fn <name>(...) -> <ret>:` direct functions in `app.lsr`.
pub(crate) fn inspect_laser_direct(
    app_lsr: &str,
    export: &ExportDecl,
    shapes: &ContractShapes,
) -> Result<AppDirectSurface, String> {
    if export.direct.is_empty() {
        return Ok(AppDirectSurface {
            tables: shapes.tables.clone(),
            ..Default::default()
        });
    }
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
        let (params_raw, ret_raw) = find_laser_fn_signature(app_lsr, fn_name).ok_or_else(|| {
            format!(
                "app.lsr names direct function `{fn_name}` in EXACT_DIRECT, but defines no top-level `fn {fn_name}(...) -> ...:`."
            )
        })?;
        let (params, owned_flags) = parse_laser_params(fn_name, &params_raw, shapes)?;
        if params.len() > MAX_DIRECT_PARAMS {
            return Err(sig_err(
                fn_name,
                &format!(
                    "takes {} parameters, at most {MAX_DIRECT_PARAMS} are supported",
                    params.len()
                ),
            ));
        }
        let (ret, is_fallible) = parse_laser_return(fn_name, &ret_raw, shapes)?;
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

fn find_laser_fn_signature(src: &str, fn_name: &str) -> Option<(String, String)> {
    let prefix = format!("fn {fn_name}(");
    let text = src.strip_prefix('\u{feff}').unwrap_or(src);
    for raw in text.lines() {
        let line = strip_line_comment(raw).trim_end();
        let Some(after) = line.strip_prefix(&prefix) else {
            continue;
        };
        let close = after.find(')')?;
        let params = after[..close].trim().to_owned();
        let rest = after[close + 1..].trim();
        let body = rest.strip_suffix(':')?.trim();
        let ret = if let Some(after_arrow) = body.strip_prefix("->") {
            after_arrow.trim().to_owned()
        } else if body.is_empty() || body.starts_with("or ") {
            body.to_owned()
        } else {
            continue;
        };
        return Some((params, ret));
    }
    None
}

fn parse_laser_params(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(Vec<DirectParam>, Vec<bool>), String> {
    if raw.trim().is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // Support Laser S grouped parameters `a, b: f64` as well as `a: f64, b: bool`.
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    let mut pending = 0usize;
    let mut out = Vec::new();
    let mut owned_flags = Vec::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        if let Some((_, ty_part)) = part.split_once(':') {
            let (p, owned) = parse_laser_param_type(fn_name, ty_part.trim(), shapes)?;
            for _ in 0..=pending {
                out.push(p.clone());
                owned_flags.push(owned);
            }
            pending = 0;
        } else {
            pending += 1;
        }
    }
    if pending > 0 {
        return Err(sig_err(
            fn_name,
            "has a parameter without a type annotation",
        ));
    }
    Ok((out, owned_flags))
}

fn parse_laser_param_type(
    fn_name: &str,
    ty: &str,
    shapes: &ContractShapes,
) -> Result<(DirectParam, bool), String> {
    let compact: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "f64" {
        return Ok((DirectParam::Number, false));
    }
    if compact == "bool" {
        return Ok((DirectParam::Bool, false));
    }
    if compact == "u8[]" {
        return Ok((DirectParam::String, false));
    }
    if let Some(rec_name) = compact.strip_suffix("Rows") {
        if let Some(schema) = shapes.tables.iter().find(|t| t.name == rec_name) {
            return Ok((DirectParam::Table(schema.clone()), false));
        }
    }
    if let Some(rec_name) = compact.strip_suffix("Table") {
        if let Some(unit_field) = shapes.unit_fields.get(rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes.tables.iter().find(|t| t.name == rec_name) {
            return Ok((DirectParam::Table(schema.clone()), true));
        }
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported parameter type `{ty}` (expected `f64`, `bool`, `u8[]`, `<Record>Rows`, or `<Record>Table`)"
        ),
    ))
}

fn parse_laser_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<(DirectReturn, bool), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok((DirectReturn::Unit, false));
    }
    if let Some(err_ty) = trimmed.strip_prefix("or ") {
        if err_ty.trim() != "ExactErr" {
            return Err(sig_err(
                fn_name,
                &format!("fallible direct functions must return `or ExactErr`, not `{trimmed}`"),
            ));
        }
        return Ok((DirectReturn::Unit, true));
    }
    let (inner, fallible) = if let Some((ok_ty, err_ty)) = trimmed.split_once(" or ") {
        if err_ty.trim() != "ExactErr" {
            return Err(sig_err(
                fn_name,
                &format!(
                    "fallible direct functions must return `<T> or ExactErr`, not `{trimmed}`"
                ),
            ));
        }
        (ok_ty.trim(), true)
    } else {
        (trimmed, false)
    };
    if inner == "f64" {
        return Ok((DirectReturn::Number, fallible));
    }
    if inner == "bool" {
        return Ok((DirectReturn::Bool, fallible));
    }
    if inner == "u8[+]" || inner == "u8[]" {
        return Ok((DirectReturn::String, fallible));
    }
    if let Some(rec_name) = inner.strip_suffix("Table") {
        if let Some(unit_field) = shapes.unit_fields.get(rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes.tables.iter().find(|t| t.name == rec_name) {
            return Ok((DirectReturn::Table(schema.clone()), fallible));
        }
    }
    if let Some(schema) = shapes.tables.iter().find(|t| t.name == inner) {
        if let Some(fields) = return_record_of(schema) {
            return Ok((
                DirectReturn::Record {
                    name: schema.name.clone(),
                    fields,
                },
                fallible,
            ));
        }
        return Err(sig_err(
            fn_name,
            &format!(
                "return record `{inner}` must contain only non-optional number and bool fields"
            ),
        ));
    }
    Err(sig_err(
        fn_name,
        &format!(
            "unsupported return type `{raw}` (expected unit, `f64`, `bool`, `u8[+]`/`u8[]`, `<Record>Table`, a flat numeric/bool Contract record, or `<T> or ExactErr`)"
        ),
    ))
}
