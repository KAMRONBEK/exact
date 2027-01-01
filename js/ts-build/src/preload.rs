//! `web_module_preload` of app.json: the page downloads the files of a lazy import once it is idle,
//! and runs them at the import as before.
use crate::{bundle_error, BuildError, Metafile};
use std::collections::{BTreeMap, BTreeSet};

type Outputs<'a> = BTreeMap<&'a str, &'a serde_json::Value>;

/// Adds the name of `file` and of the files that it imports statically, or with `lazy` in any way.
fn collect<'a>(outputs: &Outputs<'a>, file: &'a str, lazy: bool, into: &mut BTreeSet<&'a str>) {
    let Some(output) = outputs.get(file).filter(|_| into.insert(file)) else {
        return;
    };
    for import in output["imports"].as_array().into_iter().flatten() {
        if lazy || import["kind"] == "import-statement" {
            if let Some(path) = import["path"].as_str() {
                collect(outputs, name(path), lazy, into);
            }
        }
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `import` as app.ts would spell it. A path in a file of another directory starts there.
fn from_app(importer: &str, import: &str) -> String {
    if !import.starts_with("./") && !import.starts_with("../") {
        return import.to_owned();
    }
    let mut parts: Vec<_> = importer.split('/').collect();
    parts.pop();
    for part in import.split('/') {
        match part {
            "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    match parts.first() {
        Some(&"..") => parts.join("/"),
        _ => format!("./{}", parts.join("/")),
    }
}

/// The end of the entry `index.mjs`, which asks for the files of the lazy `imports`. It bounds the
/// wait, because Chromium can leave an idle page without an idle callback for many seconds.
pub(crate) fn script(meta: &Metafile, imports: &[String]) -> Result<String, BuildError> {
    let outputs = meta.outputs.iter().map(|(path, out)| (name(path), out));
    let outputs: Outputs<'_> = outputs.collect();
    let mut reached = BTreeSet::new();
    collect(&outputs, "index.mjs", true, &mut reached);
    // The bundlers also list, and can write a file for, an import() in code that they removed.
    let file_of = |source: &str| {
        let mut files = reached.iter().copied();
        files.find(|file| outputs[file]["entryPoint"] == source)
    };
    let mut lazy = BTreeMap::new();
    for (importer, input) in &meta.inputs {
        for import in input.imports.iter().filter(|i| i.kind == "dynamic-import") {
            let written = import.original.as_ref().unwrap_or(&import.path);
            let source = import.entry_point.as_ref().unwrap_or(&import.path);
            if let Some(file) = file_of(source) {
                lazy.insert(from_app(importer, written), (source, file));
            }
        }
    }
    let mut files = BTreeSet::new();
    for import in imports {
        let written = from_app("app.ts", import);
        let whole = |(source, _): &&(&String, &str)| written.strip_prefix("./") == Some(source);
        let found = lazy.get(&written).or_else(|| lazy.values().find(whole));
        let (_, file) = found.ok_or_else(|| {
            let known: Vec<_> = lazy.keys().map(|name| format!("{name:?}")).collect();
            let known = match known.is_empty() {
                true => "It loads nothing with import()".to_owned(),
                false => format!("Its lazy imports are {}", known.join(", ")),
            };
            bundle_error(format!(
                "web_module_preload in app.json names {import:?}, which the code of app.ts does not load with import(). {known}"
            ))
        })?;
        collect(&outputs, file, false, &mut files);
    }
    let mut loaded = BTreeSet::new();
    collect(&outputs, "index.mjs", false, &mut loaded);
    let files: Vec<_> = files.difference(&loaded).collect();
    let files = serde_json::json!(files).to_string();
    Ok(include_str!("web-preload.js").replace("__EXACT_FILES__", &files))
}
