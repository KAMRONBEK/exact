//! Parses `pub const EXACT_SOURCES: str = "..."` / `pub const EXACT_DIRECT: str = "..."`,
//! optional callback hooks (`on_http`, `on_drop`), and Blood 0.0.28 direct
//! function signatures in `app.blood` (LLP 1279 D1, D4, D6).

use crate::direct::{
    is_reserved_direct_fn_name, return_record_of, sig_err, AppDirectSurface, ContractShapes,
    ExportDecl,
};
use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, MAX_DIRECT_PARAMS};

const HELP: &str = "app.blood names its sources in a line starting with `pub const EXACT_SOURCES: str = \"notes, addNote\"` (or `pub const EXACT_DIRECT: str = \"total\"` for direct functions).";

/// Optional callback/lifecycle hooks declared in `app.blood`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BloodHooks {
    pub has_app_init_rt: bool,
    pub has_on_http: bool,
    pub has_on_drop: bool,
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
    /// Author `pub extern service <Name>` declarations in `app.blood` / sibling files.
    pub extern_services: Vec<String>,
}

/// Scans `app.blood` for optional callback hooks at column 0.
pub(crate) fn scan_blood_hooks(text: &str) -> BloodHooks {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut h = BloodHooks::default();
    for line in text.lines() {
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("pub fn app_init(") {
            if let Some(args) = rest.split(')').next() {
                if !args.trim().is_empty() {
                    h.has_app_init_rt = true;
                }
            }
        } else if l.starts_with("pub fn on_http(") {
            h.has_on_http = true;
        } else if l.starts_with("pub fn on_drop(") {
            h.has_on_drop = true;
        } else if l.starts_with("pub fn on_timer(") {
            h.has_on_timer = true;
        } else if l.starts_with("pub fn on_life(") {
            h.has_on_life = true;
        } else if l.starts_with("pub fn on_service(") {
            h.has_on_service = true;
        } else if l.starts_with("pub fn on_file_change(") {
            h.has_on_file_change = true;
        } else if l.starts_with("pub fn on_http_stream(") {
            h.has_on_http_stream = true;
        } else if l.starts_with("pub fn on_transfer(") {
            h.has_on_transfer = true;
        } else if l.starts_with("pub fn on_ws(") {
            h.has_on_ws = true;
        } else if l.starts_with("pub fn on_package(") {
            h.has_on_package = true;
        } else if l.starts_with("pub fn on_main(") {
            h.has_on_main = true;
        } else if l.starts_with("pub fn on_platform(") {
            h.has_on_platform = true;
        } else if l.starts_with("pub fn on_stream_demand(") {
            h.has_on_stream_demand = true;
        } else if l.starts_with("pub fn on_wake(") {
            h.has_on_wake = true;
        } else if let Some(rest) = l.strip_prefix("pub extern service ") {
            let name = rest
                .trim_start()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if !name.is_empty() && !h.extern_services.iter().any(|s| s == name) {
                h.extern_services.push(name.to_owned());
            }
        }
    }
    h
}

/// Parses column-0 `pub const EXACT_SOURCES: str = "..."` and/or `pub const EXACT_DIRECT: str = "..."`
/// lines from `app.blood`.
pub(crate) fn parse_blood_export_header(text: &str) -> Result<ExportDecl, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sources_line: Option<&str> = None;
    let mut direct_line: Option<&str> = None;

    for raw in text.lines() {
        let line = strip_line_comment(raw).trim_end();
        if line.starts_with("pub const EXACT_SOURCES") {
            if sources_line.is_some() {
                return Err(
                    "app.blood has more than one `pub const EXACT_SOURCES` line starting in column 1; keep only one."
                        .into(),
                );
            }
            sources_line = Some(line);
        } else if line.starts_with("pub const EXACT_DIRECT") {
            if direct_line.is_some() {
                return Err(
                    "app.blood has more than one `pub const EXACT_DIRECT` line starting in column 1; keep only one."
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
                    "app.blood names `{name}` twice in EXACT_SOURCES. Name each source once."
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
                    "app.blood cannot name a direct function `{name}` because it is reserved by exact:app."
                ));
            }
            if direct.iter().any(|d| d == &name) {
                return Err(format!(
                    "app.blood names `{name}` twice in EXACT_DIRECT. Name each function once."
                ));
            }
            direct.push(name);
        }
    }

    if sources.is_empty() && direct.is_empty() {
        return Err(
            "app.blood exports no source or direct function. Name one in EXACT_SOURCES or EXACT_DIRECT, or remove app.blood."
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
            "app.blood `{label}` must be a plain quoted string like `pub const {label}: str = \"notes, addNote\"`."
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
                "app.blood has an empty slot in {label}. Remove the extra comma."
            ));
        }
        if !crate::is_ident(item) {
            return Err(format!(
                "app.blood has an invalid identifier `{item}` in {label}."
            ));
        }
        out.push(item.to_owned());
    }
    Ok(out)
}

/// Inspects top-level `pub fn <name>(...) -> <ret> ... {` direct functions in `app.blood`.
pub(crate) fn inspect_blood_direct(
    app_blood: &str,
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
        let (params_raw, ret_raw, is_fallible) =
            find_blood_fn_signature(app_blood, fn_name).ok_or_else(|| {
                format!(
                    "app.blood names direct function `{fn_name}` in EXACT_DIRECT, but defines no top-level `pub fn {fn_name}(...) -> ...`."
                )
            })?;
        let mut params = Vec::new();
        let mut owned_flags = Vec::new();
        for raw_p in params_raw.split(',') {
            let p = raw_p.trim();
            if p.is_empty() {
                continue;
            }
            let (param, owned) = parse_blood_param(fn_name, p, shapes)?;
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
        let ret = parse_blood_return(fn_name, &ret_raw, shapes)?;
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

fn find_blood_fn_signature(src: &str, fn_name: &str) -> Option<(String, String, bool)> {
    let prefix = format!("pub fn {fn_name}(");
    let text = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut offset = 0usize;
    for raw in text.split_inclusive('\n') {
        if raw.starts_with(&prefix) {
            let start = offset + prefix.len();
            let rest = &text[start..];
            let close = rest.find(')')?;
            let params = rest[..close].trim().to_owned();
            let after = rest[close + 1..].trim_start();
            let (ret, mut cursor) = if let Some(after_arrow) = after.strip_prefix("->") {
                let after_arrow = after_arrow.trim_start();
                // Return type ends before `needs`, `fails`, or `{`; skip effect/failure braces.
                let ret_end = [
                    after_arrow.find("needs"),
                    after_arrow.find("fails"),
                    after_arrow.find('{'),
                ]
                .into_iter()
                .flatten()
                .min()?;
                (
                    after_arrow[..ret_end].trim().to_owned(),
                    after_arrow[ret_end..].trim_start(),
                )
            } else {
                (String::new(), after)
            };
            let mut is_fallible = false;
            loop {
                if let Some(rest) = cursor.strip_prefix("needs") {
                    let open = rest.find('{')?;
                    let close = rest[open + 1..].find('}')?;
                    cursor = rest[open + 1 + close + 1..].trim_start();
                } else if let Some(rest) = cursor.strip_prefix("fails") {
                    is_fallible = true;
                    let open = rest.find('{')?;
                    let close = rest[open + 1..].find('}')?;
                    cursor = rest[open + 1 + close + 1..].trim_start();
                } else {
                    break;
                }
            }
            return Some((params, ret, is_fallible));
        }
        offset += raw.len();
    }
    None
}

fn parse_blood_param(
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
    if compact == "str" {
        return Ok((DirectParam::String, false));
    }
    let stripped = compact.strip_prefix("exact_types.").unwrap_or(&compact);
    if let Some(rec_name) = stripped.strip_suffix("Rows") {
        if let Some(schema) = shapes.tables.iter().find(|t| t.name == rec_name) {
            return Ok((DirectParam::Table(schema.clone()), false));
        }
    }
    if let Some(rec_name) = stripped.strip_suffix("Table") {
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
            "unsupported parameter type `{ty_part}` (expected `f64`, `bool`, `str`, `exact_types.<Record>Rows`, or `exact_types.<Record>Table`)"
        ),
    ))
}

fn parse_blood_return(
    fn_name: &str,
    raw: &str,
    shapes: &ContractShapes,
) -> Result<DirectReturn, String> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() || compact == "()" {
        return Ok(DirectReturn::Unit);
    }
    if compact == "str" {
        return Ok(DirectReturn::String);
    }
    if compact == "f64" {
        return Ok(DirectReturn::Number);
    }
    if compact == "bool" {
        return Ok(DirectReturn::Bool);
    }
    let stripped = compact.strip_prefix("exact_types.").unwrap_or(&compact);
    if let Some(rec_name) = stripped.strip_suffix("Table") {
        if let Some(unit_field) = shapes.unit_fields.get(rec_name) {
            return Err(sig_err(
                fn_name,
                &format!("uses table `{rec_name}` whose field `{unit_field}` has unit type"),
            ));
        }
        if let Some(schema) = shapes.tables.iter().find(|t| t.name == rec_name) {
            return Ok(DirectReturn::Table(schema.clone()));
        }
    }
    if let Some(schema) = shapes.tables.iter().find(|t| t.name == stripped) {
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
            "unsupported return type `{raw}` (expected `()`, `f64`, `bool`, `str`, `exact_types.<Record>Table`, or a flat numeric/bool Contract record)"
        ),
    ))
}
