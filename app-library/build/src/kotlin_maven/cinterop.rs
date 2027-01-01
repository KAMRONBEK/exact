//! Parses `code.kotlin[.host].cinterop` and `code.kotlin[.host].frameworks` from `app.json` for
//! Kotlin/Native hosts (LLP 1279 D6).

use serde_json::Value;
use std::path::{Path, PathBuf};

/// One Kotlin/Native `cinterop` binding entry declared under `code.kotlin[.host].cinterop`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KotlinCinterop {
    pub(crate) name: String,
    pub(crate) def_file: Option<PathBuf>,
    pub(crate) package: Option<String>,
    pub(crate) headers: Vec<String>,
    pub(crate) header_filter: Vec<String>,
    pub(crate) compiler_opts: Vec<String>,
    pub(crate) linker_opts: Vec<String>,
    pub(crate) sources: Vec<PathBuf>,
}

fn resolve_existing_file(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_file() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which is not a file."
        ));
    }
    Ok(canon)
}

fn string_list(val: &Value, field: &str) -> Result<Vec<String>, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("app.json: `{field}` must be a list of strings."))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("app.json: `{field}` entries must be strings."))?;
        if s.is_empty() || s.contains('\0') {
            return Err(format!(
                "app.json: `{field}` cannot contain empty or NUL strings."
            ));
        }
        out.push(s.to_owned());
    }
    Ok(out)
}

pub(crate) fn parse_cinterop_entries(
    app: &Path,
    ctx: &str,
    val: &Value,
    out: &mut Vec<KotlinCinterop>,
    watch: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let field = format!("code.{ctx}.cinterop");
    let arr = val
        .as_array()
        .ok_or_else(|| format!("app.json: `{field}` must be a list."))?;
    for (idx, item) in arr.iter().enumerate() {
        if let Some(rel) = item.as_str() {
            let def_path = resolve_existing_file(app, rel, &field)?;
            let name = def_path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("cinterop")
                .to_owned();
            watch.push(def_path.clone());
            out.push(KotlinCinterop {
                name,
                def_file: Some(def_path),
                ..KotlinCinterop::default()
            });
            continue;
        }
        let obj = item.as_object().ok_or_else(|| {
            format!("app.json: `{field}[{idx}]` must be a .def path string or an object.")
        })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .ok_or_else(|| format!("app.json: `{field}[{idx}].name` must be an ASCII identifier."))?
            .to_owned();
        let def_file = match obj.get("def") {
            Some(v) => {
                let rel = v.as_str().ok_or_else(|| {
                    format!("app.json: `{field}[{idx}].def` must be a file path string.")
                })?;
                let p = resolve_existing_file(app, rel, &format!("{field}[{idx}].def"))?;
                watch.push(p.clone());
                Some(p)
            }
            None => None,
        };
        let package = obj
            .get("package")
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        format!("app.json: `{field}[{idx}].package` must be a non-empty string.")
                    })
            })
            .transpose()?;
        let headers = match obj.get("headers") {
            Some(v) => string_list(v, &format!("{field}[{idx}].headers"))?,
            None => Vec::new(),
        };
        let header_filter = match obj.get("headerFilter") {
            Some(v) => string_list(v, &format!("{field}[{idx}].headerFilter"))?,
            None => Vec::new(),
        };
        let compiler_opts = match obj.get("compilerOpts") {
            Some(v) => string_list(v, &format!("{field}[{idx}].compilerOpts"))?,
            None => Vec::new(),
        };
        let linker_opts = match obj.get("linkerOpts") {
            Some(v) => string_list(v, &format!("{field}[{idx}].linkerOpts"))?,
            None => Vec::new(),
        };
        let mut sources = Vec::new();
        if let Some(v) = obj.get("sources") {
            for rel in string_list(v, &format!("{field}[{idx}].sources"))? {
                let p = resolve_existing_file(app, &rel, &format!("{field}[{idx}].sources"))?;
                watch.push(p.clone());
                sources.push(p);
            }
        }
        if def_file.is_none() && headers.is_empty() {
            return Err(format!(
                "app.json: `{field}[{idx}]` must specify `def` or at least one header in `headers`."
            ));
        }
        out.push(KotlinCinterop {
            name,
            def_file,
            package,
            headers,
            header_filter,
            compiler_opts,
            linker_opts,
            sources,
        });
    }
    Ok(())
}

pub(crate) fn parse_frameworks(
    ctx: &str,
    val: &Value,
    out: &mut Vec<String>,
) -> Result<(), String> {
    let field = format!("code.{ctx}.frameworks");
    for fw in string_list(val, &field)? {
        if !fw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!(
                "app.json: invalid framework name `{fw}` in `{field}`."
            ));
        }
        if !out.contains(&fw) {
            out.push(fw);
        }
    }
    Ok(())
}
